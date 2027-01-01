//! One piece: its page, and getting it into its file.

mod pictures;

use crate::format;
use crate::library;
use crate::replace::{self, Replace};
use crate::settings::{self, Settings};
use crate::theme::{CORNER, MAC_BUTTONS, Theme, title_bar};
use crate::versions::{Done, Store, VersionsView, tell};
use futures::FutureExt as _;
use futures::future::Shared;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, ClickEvent, Context, Entity, EventEmitter, Focusable as _,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, px,
};
use ovid_editor::{Editor, EditorEvent, PageStyle};
use ovid_library::file::{self, Expected, SaveError, Version};
use ovid_library::versions::Versions;
use ovid_library::{name, picture};
use ovid_markdown::count::{Count, count};
use ovid_markdown::front_matter;
use ovid_text::journal::{Journal, Unsaved};
use ovid_text::{Buffer, State};
use rust_i18n::t;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

gpui::actions!(ovid, [Save]);

/// How long after the last key a piece is saved.
const SAVE_AFTER: Duration = Duration::from_millis(1000);
/// How long it goes unsaved at most, when there is no such pause.
const SAVE_WITHIN: Duration = Duration::from_secs(5);

/// Why the piece isn't saved, when that needs the writer. What they agree to
/// replace is the version named here and no other: if there is a newer one by
/// then, they are asked again.
#[derive(Debug, Clone, PartialEq)]
enum Trouble {
    /// The piece's file has come to hold something else.
    Changed(Version),
    /// There is a file already at the place chosen for the piece.
    Taken(Version),
    Missing,
    Failed(SharedString),
    /// Nothing that keeps the page from being saved: a file or a picture that
    /// isn't there as the writer wanted it.
    Other(SharedString),
}

impl Trouble {
    /// What `error` means for a save that found something else than
    /// `expected`.
    fn of(error: SaveError, expected: Expected) -> Self {
        match error {
            SaveError::Changed(there) if expected == Expected::Nothing => Self::Taken(there),
            SaveError::Changed(there) => Self::Changed(there),
            SaveError::Missing => Self::Missing,
            SaveError::Io(e) => Self::Failed(e.to_string().into()),
        }
    }
}

/// Where the piece is kept.
#[derive(Clone)]
struct Place {
    path: PathBuf,
    /// What Ovid last read or wrote there.
    expected: Expected,
}

/// The piece's file is not what it was: Ovid has written or moved it.
pub struct Saved;

impl EventEmitter<Saved> for PieceView {}

/// How a save ends: with what the file holds now, and which state of the page
/// that is.
type Saving = Shared<Task<Result<(Version, State), Trouble>>>;

type Answer = fn(&mut PieceView, &ClickEvent, &mut Window, &mut Context<PieceView>);

pub struct PieceView {
    editor: Entity<Editor>,
    place: Option<Place>,
    /// The library's folder, for a piece in it. A new one gets a file there by
    /// itself.
    home: Option<PathBuf>,
    /// Ovid has named the file, so the name follows the first line. It does so
    /// until the piece is closed: from then on others may know the file by its
    /// name.
    follows: bool,
    /// Something was written here since the piece was opened.
    edited: bool,
    /// The panel that asks for a place is open.
    asking: bool,
    trouble: Option<Trouble>,
    /// Holds whatever isn't in the file.
    journal: Journal,
    /// Hold what the file doesn't say any more.
    versions: Versions,
    /// They are shown instead of the page.
    looking_back: Option<Entity<VersionsView>>,
    /// The panel to find words with, while it is open.
    replace: Option<Entity<Replace>>,
    /// The save under way. There is never more than one.
    saving: Option<Saving>,
    save_later: Option<Task<()>>,
    /// The first change since the last save began.
    unsaved_since: Option<Instant>,
    count: Count,
    count_later: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl PieceView {
    pub fn new(
        path: Option<PathBuf>,
        home: Option<PathBuf>,
        journal: Journal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (buffer, place, trouble) = match path.map(open) {
            Some(Ok((buffer, place))) => (buffer, Some(place), None),
            Some(Err(trouble)) => (Buffer::new(), None, Some(trouble)),
            None => (Buffer::new(), None, None),
        };
        cx.default_global::<Settings>();
        let versions = cx.global::<Store>().0.clone();
        let count = length(&buffer.text());
        let editor = cx.new(|cx| {
            let mut editor = Editor::new(buffer, PageStyle::default(), cx);
            editor.set_placeholder(t!("page.empty").into_owned());
            editor
        });
        let subscriptions = vec![
            cx.subscribe(&editor, |this, _, event, cx| match event {
                EditorEvent::Changed => this.changed(cx),
                EditorEvent::Pictures(pictures) => this.add_pictures(pictures, cx),
            }),
            cx.observe_window_appearance(window, Self::restyle),
            cx.observe_global_in::<Settings>(window, Self::restyle),
        ];
        let mut this = Self {
            editor,
            place,
            home,
            follows: false,
            edited: false,
            asking: false,
            trouble,
            journal,
            versions,
            looking_back: None,
            replace: None,
            saving: None,
            save_later: None,
            unsaved_since: None,
            count,
            count_later: None,
            _subscriptions: subscriptions,
        };
        this.restyle(window, cx);
        this.show_pictures(cx);
        this.name_window(window);
        this
    }

    /// Put back the words that were in the journal, as one undoable step. The
    /// page is unsaved, undone or not, until a save has looked at the file: it
    /// may have changed since.
    pub fn bring_back(&mut self, unsaved: &Unsaved, cx: &mut Context<Self>) {
        if let Some(place) = &mut self.place {
            place.expected = match unsaved.version {
                Some(version) => Expected::Version(Version(version)),
                None => Expected::Nothing,
            };
        }
        self.put_back(&unsaved.text.bytes(), cx);
    }

    /// Have the page say what it did before. It was a page then, so it can't fail to
    /// be one now.
    fn put_back(&mut self, text: &[u8], cx: &mut Context<Self>) {
        self.editor.update(cx, |e, cx| {
            let _ = e.reload(text, cx);
            e.begin_save();
        });
        // If it says the very same, nobody hears of a change.
        self.keep(cx);
        self.save_soon(cx);
    }

    pub fn editor(&self) -> &Entity<Editor> {
        &self.editor
    }

    /// Whether an input method is in the middle of a word, on the page or in front
    /// of it.
    pub fn is_composing(&self, cx: &App) -> bool {
        let panel = self.replace.as_ref();
        self.editor.read(cx).is_composing() || panel.is_some_and(|p| p.read(cx).is_composing(cx))
    }

    pub fn journal(&self) -> &Journal {
        &self.journal
    }

    pub fn path(&self) -> Option<&Path> {
        self.place.as_ref().map(|place| place.path.as_path())
    }

    /// Whether something would be lost with this view: unsaved words, or the way
    /// back to earlier ones.
    pub fn is_needed(&self, cx: &App) -> bool {
        (self.edited || self.editor.read(cx).is_dirty()) && !self.is_blank(cx)
    }

    /// Have a new piece get its file in `home`.
    pub fn move_to(&mut self, home: PathBuf, cx: &mut Context<Self>) {
        self.home = Some(home);
        self.show_pictures(cx);
    }

    /// The folder that the piece is in, or will be. None if only the writer knows.
    fn folder(&self) -> Option<&Path> {
        self.path().and_then(Path::parent).or(self.home.as_deref())
    }

    /// The files of the pictures on the page.
    pub(crate) fn pictures(&self, cx: &App) -> Vec<PathBuf> {
        let text = self.editor.read(cx).snapshot().text();
        let shown = |folder| picture::shown(folder, &text);
        self.folder().map(shown).unwrap_or_default()
    }

    /// Have the page show the pictures that are beside the piece.
    fn show_pictures(&self, cx: &mut Context<Self>) {
        let folder = self.folder();
        self.editor.update(cx, |e, cx| e.set_folder(folder, cx));
    }

    /// A new page with nothing on it.
    pub fn is_blank(&self, cx: &App) -> bool {
        let editor = self.editor.read(cx);
        self.place.is_none() && editor.snapshot().text().trim().is_empty()
    }

    /// Whether it was begun on this page, and Ovid has made its file.
    pub fn is_new(&self) -> bool {
        self.follows
    }

    pub fn title(&self) -> SharedString {
        match self.path().and_then(Path::file_stem) {
            Some(name) => name.to_string_lossy().into_owned().into(),
            None => t!("page.untitled").into_owned().into(),
        }
    }

    /// In the library, the window has a name for as long as its piece is shown.
    fn name_window(&self, window: &mut Window) {
        if self.home.is_none() {
            window.set_window_title(&self.title());
        }
    }

    // Saving.

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.edited = true;
        self.count_later = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let Ok(text) = this.update(cx, |this, cx| this.editor.read(cx).snapshot()) else {
                return;
            };
            let count = cx
                .background_spawn(async move { length(&text.text()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.count = count;
                cx.notify();
            });
        }));
        self.keep(cx);
        self.save_soon(cx);
        if self.home.is_some() {
            // Undoing may have left nothing to lose.
            self.catch_up(cx);
        }
    }

    /// Have the journal hold what the file doesn't.
    fn keep(&self, cx: &Context<Self>) {
        let editor = self.editor.read(cx);
        let expected = self.place.as_ref().map(|place| place.expected);
        self.journal.keep(editor.is_dirty().then(|| Unsaved {
            file: self.path().map(Path::to_owned),
            version: match expected {
                Some(Expected::Version(version)) => Some(version.0),
                _ => None,
            },
            text: editor.snapshot(),
        }));
    }

    /// Whether the window tells the writer that the piece isn't saved.
    pub fn has_trouble(&self) -> bool {
        self.trouble.is_some()
    }

    /// What the writer would replace by saying so.
    pub fn asks_about(&self) -> Option<Version> {
        match self.trouble {
            Some(Trouble::Changed(there) | Trouble::Taken(there)) => Some(there),
            _ => None,
        }
    }

    /// Whether saving has to wait until the writer has chosen a version.
    fn must_choose(&self) -> bool {
        self.asks_about().is_some() || self.trouble == Some(Trouble::Missing)
    }

    /// Save at the next pause, or before long without one. Only a change
    /// calls for this: a save that failed is not tried again by itself.
    fn save_soon(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let since = *self.unsaved_since.get_or_insert(now);
        if self.has_nowhere_to_go() || self.must_choose() {
            return;
        }
        let left = (since + SAVE_WITHIN).saturating_duration_since(now);
        self.save_later = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_AFTER.min(left)).await;
            let _ = this.update(cx, Self::save_waiting);
        }));
    }

    /// Save what only waits for the writer to pause.
    pub fn save_waiting(&mut self, cx: &mut Context<Self>) {
        if self.save_later.is_some() && self.editor.read(cx).is_dirty() {
            self.save(cx);
        }
    }

    /// Whether only the writer can say where the piece is to be kept.
    fn has_nowhere_to_go(&self) -> bool {
        self.place.is_none() && self.home.is_none()
    }

    /// Where the piece is kept. A new one in the library gets its place now, if
    /// there are any words in it.
    fn find_place(&mut self, cx: &Context<Self>) -> Option<Place> {
        if self.place.is_none()
            && let Some(home) = &self.home
        {
            let text = self.editor.read(cx).snapshot().text();
            if text.trim().is_empty() {
                return None;
            }
            let name = name_for(&text);
            self.place = Some(Place {
                path: name::place(home, &name, None),
                expected: Expected::Nothing,
            });
            self.follows = true;
            self.keep(cx);
        }
        self.place.clone()
    }

    /// The writer has put the file at `path`.
    pub fn moved_to(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Some(place) = &mut self.place {
            place.path = path;
        }
        self.follows = false;
        self.keep(cx);
        self.show_pictures(cx);
        cx.emit(Saved);
    }

    /// Another piece has got the name of this one, whose own file is gone. So this is
    /// a new piece now, and gets a file of its own if there is something to save.
    pub fn lose_name(&mut self, cx: &mut Context<Self>) {
        self.finish_save(cx);
        let Some(place) = self.place.take() else {
            return;
        };
        self.home = place.path.parent().map(Path::to_owned);
        self.trouble = None;
        self.keep(cx);
        if self.editor.read(cx).is_dirty() {
            self.save_soon(cx);
        }
        cx.notify();
    }

    /// Have the file's name say what the first line does, if Ovid has named it.
    fn follow_first_line(&mut self, cx: &Context<Self>) {
        let editor = self.editor.read(cx);
        let Some(Place { path, .. }) = &mut self.place else {
            return;
        };
        // The next save is soon enough, and does this again.
        if !self.follows || editor.is_dirty() {
            return;
        }
        let (Some(folder), Some(name)) = (path.parent(), name::of(&editor.text())) else {
            return;
        };
        let to = name::place(folder, &name, Some(path));
        if to != *path && std::fs::rename(&*path, &to).is_ok() {
            tell(self.versions.move_along(path, &to));
            *path = to;
        }
    }

    /// Write the page as it is now, without making the writer wait. During a
    /// save this does nothing.
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving.is_some() {
            return;
        }
        let Some(Place { path, expected }) = self.find_place(cx) else {
            return;
        };
        self.unsaved_since = None;
        self.save_later = None;
        let (text, state) = self.editor.update(cx, |e, _| e.begin_save());
        let (journal, versions) = (self.journal.clone(), self.versions.clone());
        let saving = cx.background_spawn(async move {
            // It has to name the right file first, or after a crash the words
            // could go to one that they were kept out of.
            journal.finish();
            if let Expected::Version(known) = expected {
                tell(versions.before_save(&path, known));
            }
            match file::save(&path, &text.bytes(), expected) {
                Ok(version) => Ok((version, state)),
                Err(e) => Err(Trouble::of(e, expected)),
            }
        });
        let saving = saving.shared();
        self.saving = Some(saving.clone());
        cx.spawn(async move |this, cx| {
            let _ = saving.await;
            let _ = this.update(cx, |this, cx| this.finish_save(cx));
        })
        .detach();
    }

    /// Take in how the save under way ended, waiting for its end if need be.
    fn finish_save(&mut self, cx: &mut Context<Self>) {
        let Some(saving) = self.saving.take() else {
            return;
        };
        self.trouble = match cx.foreground_executor().block_on(saving) {
            Ok((version, state)) => {
                self.editor.update(cx, |e, _| e.mark_saved(state));
                if let Some(place) = &mut self.place {
                    place.expected = Expected::Version(version);
                }
                self.follow_first_line(cx);
                cx.emit(Saved);
                None
            }
            Err(trouble) => Some(trouble),
        };
        self.keep(cx);
        // Written during a save so slow that the next one was due before its
        // end, as on a disk that has to wake up.
        if self.unsaved_since.is_some() {
            self.save_soon(cx);
        }
        cx.notify();
    }

    /// Save before going on, asking for a place if the piece has none. False
    /// when words would be lost: the window is then not to close.
    pub fn save_now(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let saved = self.write_now(cx);
        if saved {
            // The window closes now, and the app may end with it.
            self.journal.finish();
        } else {
            // What Ovid asks is on the page.
            self.leave_versions(window, cx);
            if self.has_nowhere_to_go() {
                self.ask_where(window, cx);
            }
        }
        saved
    }

    /// Have everything in the file before returning. False when some words
    /// are not, which nothing but the writer can change.
    fn write_now(&mut self, cx: &mut Context<Self>) -> bool {
        self.finish_save(cx);
        if !self.editor.read(cx).is_dirty() {
            return true;
        }
        if self.find_place(cx).is_none() {
            let text = self.editor.read(cx).snapshot().text();
            return text.trim().is_empty();
        }
        if self.must_choose() {
            return false;
        }
        self.save(cx);
        self.finish_save(cx);
        self.trouble.is_none()
    }

    /// The app is ending, and nobody can be asked. What can't be saved comes
    /// back with the next start.
    pub fn end(&mut self, cx: &mut Context<Self>) {
        self.write_now(cx);
        self.journal.finish();
    }

    /// Ask for a place for the piece.
    fn ask_where(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.asking, true) {
            return;
        }
        let folder = match self.path().and_then(Path::parent) {
            Some(folder) => folder.to_owned(),
            None => std::env::home_dir().unwrap_or_default().join("Documents"),
        };
        let name = name_for(&self.editor.read(cx).snapshot().text());
        let answer = cx.prompt_for_new_path(&folder, Some(&format!("{name}.md")));
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.asking = false;
                if let Ok(Ok(Some(path))) = answer {
                    // The panel has asked about replacing a file there, but
                    // not said which version. If there is one, Ovid asks.
                    this.save_to(path, Expected::Nothing, window, cx);
                }
            });
        })
        .detach();
    }

    fn on_save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_nowhere_to_go() {
            self.ask_where(window, cx);
        } else if self.editor.read(cx).is_dirty() && !self.must_choose() {
            self.save(cx);
        }
    }

    /// Save now that the writer has decided where, and over what. Even an
    /// empty page: they expect a file.
    fn save_to(
        &mut self,
        path: PathBuf,
        expected: Expected,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_save(cx);
        self.place = Some(Place { path, expected });
        self.follows = false;
        self.name_window(window);
        self.trouble = None;
        self.keep(cx);
        self.show_pictures(cx);
        self.save(cx);
        cx.notify();
    }

    fn replace(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let (Some(path), Some(there)) = (self.path(), self.asks_about()) {
            tell(self.versions.keep_file(path, there));
            self.save_to(path.to_owned(), Expected::Version(there), window, cx);
        }
    }

    /// Make the file again. If another one has come in its place, the writer
    /// hasn't seen it, and is asked.
    fn write_again(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.path() {
            self.save_to(path.to_owned(), Expected::Nothing, window, cx);
        }
    }

    fn save_elsewhere(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_where(window, cx);
    }

    /// Keep what the page says now as an earlier version.
    fn keep_page(&self, cx: &App) {
        if let Some(path) = self.path() {
            let text = self.editor.read(cx).snapshot().bytes();
            tell(self.versions.keep(path, &text, SystemTime::now()));
        }
    }

    /// Take the file as it is now, even if it has changed again: the writer
    /// sees it at once, and their own words are one undo away.
    fn use_other(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.keep_page(cx);
        self.trouble = self.read_again(cx).err();
        self.keep(cx);
        cx.notify();
    }

    fn read_again(&mut self, cx: &mut Context<Self>) -> Result<(), Trouble> {
        let title = self.title();
        let Some(place) = &mut self.place else {
            return Ok(());
        };
        let failed = |why: String| Trouble::Failed(why.into());
        let (bytes, version) = file::read(&place.path).map_err(|e| failed(e.to_string()))?;
        let read = self.editor.update(cx, |e, cx| e.reload(&bytes, cx));
        read.map_err(|_| failed(t!("open.not_text", name = title).into_owned()))?;
        place.expected = Expected::Version(version);
        Ok(())
    }

    /// Another app may have changed the file. If nothing here is lost by it,
    /// show what is there now. Otherwise the next save asks.
    pub fn catch_up(&mut self, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        if editor.is_dirty() || editor.is_composing() || self.saving.is_some() {
            return;
        }
        let is_new = |place: &Place| {
            let there = file::read(&place.path);
            there.is_ok_and(|(_, there)| place.expected != Expected::Version(there))
        };
        if self.place.as_ref().is_some_and(is_new) {
            // If it can't be shown, the page stays as it is, and is asked about
            // once there is something to save.
            let _ = self.read_again(cx);
            cx.notify();
        }
    }

    // Earlier versions.

    /// Show what the piece said before instead of its page, if it has a file.
    pub fn show_versions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // What this replaces is one of them.
        self.write_now(cx);
        self.stop_finding(window, cx);
        let Some(path) = self.path() else {
            return;
        };
        let (name, now) = (self.title(), self.editor.read(cx).text());
        let earlier = self.versions.of(path);
        let view = cx.new(|cx| VersionsView::new(name, now, earlier, window, cx));
        cx.subscribe_in(&view, window, |this, _, Done(wanted), window, cx| {
            this.leave_versions(window, cx);
            if let Some(text) = wanted {
                this.keep_page(cx);
                this.put_back(text, cx);
            }
        })
        .detach();
        self.looking_back = Some(view);
        cx.notify();
    }

    pub fn shows_versions(&self) -> bool {
        self.looking_back.is_some()
    }

    /// Have the page again, if there is something else in its place.
    pub fn leave_versions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.looking_back.take().is_some() {
            window.focus(&self.editor.focus_handle(cx), cx);
            cx.notify();
        }
    }

    // Finding words, and putting others in their place.

    /// The panel for that, while it is open.
    pub fn finding(&self) -> Option<&Entity<Replace>> {
        self.replace.as_ref()
    }

    /// Ask which words to look for.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_versions(window, cx);
        let panel = self.replace.take().unwrap_or_else(|| {
            let panel = cx.new(|cx| Replace::new(self.editor.clone(), window, cx));
            cx.subscribe_in(&panel, window, |this, _, _: &replace::Done, window, cx| {
                this.stop_finding(window, cx);
            })
            .detach();
            panel
        });
        panel.update(cx, |panel, cx| panel.ask(window, cx));
        self.replace = Some(panel);
        cx.notify();
    }

    pub fn find_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.step(Replace::next, window, cx);
    }

    pub fn find_previous(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.step(Replace::previous, window, cx);
    }

    fn step(
        &mut self,
        step: fn(&mut Replace, &mut Context<Replace>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.replace.is_none() {
            self.find(window, cx);
        }
        if let Some(panel) = &self.replace {
            panel.update(cx, step);
        }
    }

    /// Close the panel, with the words that were found still selected.
    pub fn stop_finding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.replace.take().is_some() {
            self.editor.update(cx, |e, cx| e.look_for(None, cx));
            window.focus(&self.editor.focus_handle(cx), cx);
            cx.notify();
        }
    }

    // How it looks.

    fn restyle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = cx.global::<Settings>();
        let style = PageStyle {
            dims_others: settings.focus && settings.dim,
            ..page_style(window, cx)
        };
        self.editor.update(cx, |e, cx| e.set_style(style, cx));
        if self.replace.is_some() {
            Theme::of(window, cx).lend_to_kit(cx);
        }
        cx.notify();
    }

    fn header(&self, beside_list: bool, theme: Theme, cx: &Context<Self>) -> impl IntoElement {
        // In the library the list says which piece this is.
        let title = self.home.is_none().then(|| self.title());
        let button = |name: &'static str| {
            div()
                .id(name)
                .debug_selector(|| name.into())
                .flex_none()
                .px(px(10.))
                .py(px(5.))
                .rounded(px(7.))
                .hover(|d| d.bg(theme.pick))
                // This part of the title bar doesn't move the window.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let Settings { focus, dim, .. } = *cx.global::<Settings>();
        let track = div()
            .w(px(26.))
            .h(px(16.))
            .p(px(2.))
            .rounded_full()
            .flex()
            .when(dim, |d| d.justify_end())
            .bg(if dim { theme.link } else { theme.faint })
            .child(div().size(px(12.)).rounded_full().bg(theme.sheet));
        let dims = button("dim")
            .flex()
            .items_center()
            .gap(px(8.))
            .child(track)
            .child(t!("page.dim").into_owned())
            .on_click(|_, _, cx| settings::change(cx, |s| s.dim = !s.dim));
        let says = if focus {
            t!("page.leave_focus")
        } else {
            t!("menu.focus")
        };
        title_bar()
            .pl(if beside_list {
                px(20.)
            } else {
                px(MAC_BUTTONS)
            })
            .pr(px(12.))
            .gap(px(4.))
            .text_color(theme.muted)
            .child(div().flex_1().min_w_0().truncate().children(title))
            .when(focus, |d| d.child(dims))
            .child(
                button("focus")
                    .child(says.into_owned())
                    .on_click(|_, _, cx| settings::change(cx, |s| s.focus = !s.focus)),
            )
    }

    fn footer(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        // An answer has the name its text has in `locales`.
        let answer = |name: &'static str, on_click: Answer| {
            div()
                .id(name)
                .debug_selector(|| name.into())
                .px(px(8.))
                .py(px(2.))
                .rounded(px(6.))
                .text_color(theme.link)
                .hover(|d| d.bg(theme.pick))
                .on_click(cx.listener(on_click))
                .child(t!(format!("save.{name}")).into_owned())
        };
        let elsewhere = || answer("elsewhere", Self::save_elsewhere);
        let trouble = self.trouble.as_ref().map(|trouble| {
            let (says, answers) = match trouble {
                Trouble::Changed(_) => (
                    t!("save.changed"),
                    vec![
                        answer("keep_mine", Self::replace),
                        answer("use_other", Self::use_other),
                    ],
                ),
                Trouble::Taken(_) => (
                    t!("save.taken", name = self.title()),
                    vec![answer("replace", Self::replace), elsewhere()],
                ),
                Trouble::Missing => (
                    t!("save.missing"),
                    vec![answer("write_again", Self::write_again), elsewhere()],
                ),
                Trouble::Failed(why) => (t!("save.failed", why = why), vec![elsewhere()]),
                Trouble::Other(why) => (why.to_string().into(), vec![]),
            };
            // In a narrow window the answers go below what they answer.
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .text_color(theme.ink)
                .child(div().max_w_full().child(says.into_owned()))
                .children(answers)
        });
        div()
            .flex_none()
            .min_h(px(34.))
            .px(px(20.))
            .py(px(5.))
            .gap(px(12.))
            .flex()
            .items_center()
            .justify_between()
            .text_color(theme.faint)
            .child(div().flex_1().min_w_0().children(trouble))
            .child(div().flex_none().child(say_length(self.count)))
    }
}

/// What to call a piece with this text that has no name yet.
fn name_for(text: &str) -> String {
    name::of(text).unwrap_or_else(|| t!("page.untitled").into_owned())
}

/// The text of `path`, or why the page isn't that.
fn open(path: PathBuf) -> Result<(Buffer, Place), Trouble> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let (buffer, expected) = match file::read(&path) {
        Ok((bytes, version)) => match Buffer::open(&bytes) {
            Ok(buffer) => (buffer, Expected::Version(version)),
            Err(_) => {
                let why = t!("open.not_text", name = name);
                return Err(Trouble::Other(why.into_owned().into()));
            }
        },
        // A name given on the command line for a piece still to write.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Buffer::new(), Expected::Nothing),
        Err(e) => {
            let why = t!("open.failed", name = name, why = e);
            return Err(Trouble::Other(why.into_owned().into()));
        }
    };
    Ok((buffer, Place { path, expected }))
}

/// How long a piece is, without what is about it rather than in it.
pub(crate) fn length(text: &str) -> Count {
    let body = front_matter(text).map_or(0, |f| f.range.end);
    count(text.get(body..).unwrap_or_default())
}

pub(crate) fn say_length(count: Count) -> String {
    let n = count.total();
    let says = match count.is_chinese() {
        true => t!("page.characters", n = n),
        false => t!("page.words", n = n),
    };
    says.into_owned()
}

/// How pages look, with what the writer has chosen.
pub(crate) fn page_style(window: &Window, cx: &App) -> PageStyle {
    PageStyle {
        colors: Theme::of(window, cx).page,
        text_size: cx.global::<Settings>().text_size,
        ..PageStyle::default()
    }
}

impl Render for PieceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window, cx);
        if let Some(versions) = &self.looking_back {
            return theme.base().child(versions.clone());
        }
        let panel = self.replace.clone();
        let panel = panel.map(|panel| div().absolute().top(px(4.)).right(px(20.)).child(panel));
        let beside_list = self.home.is_some() && library::shows_list(window, cx);
        theme
            .base()
            .when(beside_list, |d| d.rounded(CORNER))
            .flex()
            .flex_col()
            .on_action(cx.listener(Self::on_save))
            .when(self.replace.is_some(), |d| d.key_context("Replace"))
            .child(self.header(beside_list, theme, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(self.editor.clone())
                    .child(format::buttons_at_words(self.editor.clone(), theme))
                    .children(panel),
            )
            .child(self.footer(theme, cx))
    }
}
