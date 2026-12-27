//! A window with one piece in it.

use crate::theme::{Appearance, Theme};
use futures::FutureExt as _;
use futures::future::Shared;
use gpui::{
    AppContext as _, ClickEvent, Context, Entity, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Task, Window, div, font, px,
};
use ovid_editor::{Editor, EditorEvent, PageStyle};
use ovid_library::file::{self, Expected, SaveError, Version};
use ovid_markdown::count::{Count, count};
use ovid_markdown::front_matter;
use ovid_text::journal::{Journal, Unsaved};
use ovid_text::{Buffer, State};
use rust_i18n::t;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

gpui::actions!(ovid, [Save, MatchMac, Light, Dark, Bigger, Smaller]);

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
    /// The file asked for could not be opened; the page is not that file.
    NotOpened(SharedString),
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

/// How a save ends: with what the file holds now, and which state of the page
/// that is.
type Saving = Shared<Task<Result<(Version, State), Trouble>>>;

type Answer = fn(&mut PieceWindow, &ClickEvent, &mut Window, &mut Context<PieceWindow>);

pub struct PieceWindow {
    editor: Entity<Editor>,
    place: Option<Place>,
    /// The panel that asks for a place is open.
    asking: bool,
    trouble: Option<Trouble>,
    /// Holds whatever isn't in the file.
    journal: Journal,
    /// The save under way. There is never more than one.
    saving: Option<Saving>,
    save_later: Option<Task<()>>,
    /// The first change since the last save began.
    unsaved_since: Option<Instant>,
    count: Count,
    count_later: Option<Task<()>>,
    appearance: Appearance,
    text_size: f32,
    _subscriptions: Vec<Subscription>,
}

impl PieceWindow {
    pub fn new(
        path: Option<PathBuf>,
        journal: Journal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (buffer, place, trouble) = match path.map(open) {
            Some(Ok((buffer, place))) => (buffer, Some(place), None),
            Some(Err(trouble)) => (Buffer::new(), None, Some(trouble)),
            None => (Buffer::new(), None, None),
        };
        let count = length(&buffer.text());
        let editor = cx.new(|cx| {
            let mut editor = Editor::new(buffer, PageStyle::default(), cx);
            editor.set_placeholder(t!("page.empty").into_owned());
            editor
        });
        let subscriptions = vec![
            cx.subscribe(&editor, |this, _, event, cx| match event {
                EditorEvent::Changed => this.changed(cx),
            }),
            cx.observe_window_appearance(window, Self::restyle),
        ];
        let mut this = Self {
            editor,
            place,
            asking: false,
            trouble,
            journal,
            saving: None,
            save_later: None,
            unsaved_since: None,
            count,
            count_later: None,
            appearance: Appearance::default(),
            text_size: 18.0,
            _subscriptions: subscriptions,
        };
        this.restyle(window, cx);
        window.set_window_title(&this.title());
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
        self.editor.update(cx, |e, cx| {
            // It was a page before, so it can't fail to be one now.
            let _ = e.reload(&unsaved.text.bytes(), cx);
            e.begin_save();
        });
        self.save_soon(cx);
    }

    pub fn editor(&self) -> &Entity<Editor> {
        &self.editor
    }

    pub fn journal(&self) -> &Journal {
        &self.journal
    }

    pub fn path(&self) -> Option<&Path> {
        self.place.as_ref().map(|place| place.path.as_path())
    }

    fn title(&self) -> SharedString {
        match self.path().and_then(Path::file_stem) {
            Some(name) => name.to_string_lossy().into_owned().into(),
            None => t!("page.untitled").into_owned().into(),
        }
    }

    // Saving.

    fn changed(&mut self, cx: &mut Context<Self>) {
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
        if self.place.is_none() || self.must_choose() {
            return;
        }
        let left = (since + SAVE_WITHIN).saturating_duration_since(now);
        self.save_later = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_AFTER.min(left)).await;
            let _ = this.update(cx, |this, cx| {
                if this.editor.read(cx).is_dirty() {
                    this.save(cx);
                }
            });
        }));
    }

    /// Write the page as it is now, without making the writer wait. During a
    /// save this does nothing.
    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(Place { path, expected }) = self.place.clone() else {
            return;
        };
        if self.saving.is_some() {
            return;
        }
        self.unsaved_since = None;
        self.save_later = None;
        let (text, state) = self.editor.update(cx, |e, _| e.begin_save());
        let saving = cx.background_spawn(async move {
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
        } else if self.place.is_none() {
            self.ask_where(window, cx);
        }
        saved
    }

    /// Have everything in the file before returning. False when some words
    /// are not, which nothing but the writer can change.
    fn write_now(&mut self, cx: &mut Context<Self>) -> bool {
        self.finish_save(cx);
        let editor = self.editor.read(cx);
        if !editor.is_dirty() {
            return true;
        }
        if self.place.is_none() {
            return editor.snapshot().text().trim().is_empty();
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
        let text = self.editor.read(cx).snapshot().text();
        let first = text
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or_default();
        let name: String = first
            .trim_start_matches(['#', ' '])
            .chars()
            .filter(|c| !matches!(c, '/' | ':' | '\\'))
            .take(40)
            .collect();
        let answer = cx.prompt_for_new_path(&folder, Some(&format!("{}.md", name.trim())));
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
        if self.place.is_none() {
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
        window.set_window_title(&self.title());
        self.trouble = None;
        // First of all, or a crash could still bring the words back to the
        // file they were kept out of.
        self.keep(cx);
        self.journal.finish();
        self.save(cx);
        cx.notify();
    }

    fn replace(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let (Some(path), Some(there)) = (self.path(), self.asks_about()) {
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

    /// Take the file as it is now, even if it has changed again: the writer
    /// sees it at once, and their own words are one undo away.
    fn use_other(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let title = self.title();
        let Some(place) = &mut self.place else { return };
        self.trouble = match file::read(&place.path) {
            Ok((bytes, version)) => match self.editor.update(cx, |e, cx| e.reload(&bytes, cx)) {
                Ok(()) => {
                    place.expected = Expected::Version(version);
                    None
                }
                Err(_) => {
                    let why = t!("open.not_text", name = title);
                    Some(Trouble::Failed(why.into_owned().into()))
                }
            },
            Err(e) => Some(Trouble::Failed(e.to_string().into())),
        };
        self.keep(cx);
        cx.notify();
    }

    // How it looks.

    fn theme(&self, window: &Window) -> Theme {
        self.appearance.theme(window.appearance())
    }

    fn style(&self, window: &Window) -> PageStyle {
        PageStyle {
            colors: self.theme(window).page,
            text_size: self.text_size,
            ..PageStyle::default()
        }
    }

    fn restyle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let style = self.style(window);
        self.editor.update(cx, |e, cx| e.set_style(style, cx));
        cx.notify();
    }

    pub fn set_appearance(&mut self, to: Appearance, window: &mut Window, cx: &mut Context<Self>) {
        self.appearance = to;
        self.restyle(window, cx);
    }

    fn resize_text(&mut self, by: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.text_size = (self.text_size + by).clamp(15.0, 22.0);
        self.restyle(window, cx);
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
                Trouble::NotOpened(why) => (why.to_string().into(), vec![]),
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
        let length = if self.count.is_chinese() {
            t!("page.characters", n = self.count.total())
        } else {
            t!("page.words", n = self.count.total())
        };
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
            .child(div().flex_none().child(length.into_owned()))
    }
}

/// The text of `path`, or why the page isn't that.
fn open(path: PathBuf) -> Result<(Buffer, Place), Trouble> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let (buffer, expected) = match file::read(&path) {
        Ok((bytes, version)) => match Buffer::open(&bytes) {
            Ok(buffer) => (buffer, Expected::Version(version)),
            Err(_) => {
                let why = t!("open.not_text", name = name);
                return Err(Trouble::NotOpened(why.into_owned().into()));
            }
        },
        // A name given on the command line for a piece still to write.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Buffer::new(), Expected::Nothing),
        Err(e) => {
            let why = t!("open.failed", name = name, why = e);
            return Err(Trouble::NotOpened(why.into_owned().into()));
        }
    };
    Ok((buffer, Place { path, expected }))
}

/// How long a piece is, without what is about it rather than in it.
fn length(text: &str) -> Count {
    let body = front_matter(text).map_or(0, |f| f.range.end);
    count(text.get(body..).unwrap_or_default())
}

impl Render for PieceWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme(window);
        let mut ui = font("Inter");
        ui.fallbacks = Some(gpui::FontFallbacks::from_fonts(vec!["PingFang SC".into()]));
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.sheet)
            .text_color(theme.ink)
            .font(ui)
            .text_size(px(13.))
            .line_height(px(20.))
            .on_action(cx.listener(Self::on_save))
            .on_action(cx.listener(|this, _: &MatchMac, window, cx| {
                this.set_appearance(Appearance::MatchMac, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Light, window, cx| {
                this.set_appearance(Appearance::Light, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Dark, window, cx| {
                this.set_appearance(Appearance::Dark, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &Bigger, window, cx| this.resize_text(1.0, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Smaller, window, cx| this.resize_text(-1.0, window, cx)),
            )
            .child(
                div()
                    .id("header")
                    .flex_none()
                    .h(px(48.))
                    .pl(px(92.))
                    .pr(px(12.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .on_mouse_down(MouseButton::Left, |event, window, _| {
                        if event.click_count == 2 {
                            window.titlebar_double_click();
                        } else {
                            window.start_window_move();
                        }
                    })
                    .child(div().text_color(theme.muted).child(self.title())),
            )
            .child(div().flex_1().min_h_0().child(self.editor.clone()))
            .child(self.footer(theme, cx))
    }
}
