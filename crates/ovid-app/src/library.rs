//! The library: the pieces in the writer's folder, and one of them on its page.

mod moving;

use crate::ask::Ask;
use crate::find::{Choice, Done, Find};
use crate::piece::{PieceView, Saved};
use crate::settings::{self, Settings};
use crate::shelves::{self, Shelves};
use crate::theme::{Theme, title_bar};
use crate::windows;
use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Div, Entity, EntityInputHandler as _,
    Focusable as _, FontWeight, InteractiveElement as _, IntoElement, ListAlignment, ListOffset,
    ListState, MouseButton, ParentElement as _, Render, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Task, Window, div, list, px, svg,
};
use gpui_kit::component::menu::ContextMenuExt as _;
use jiff::civil::Date;
use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};
use moving::Notice;
use ovid_library::folder::{self, Entry};
use ovid_library::name::is_same;
use ovid_library::shelf::Shelf;
use ovid_markdown::gist::{Gist, gist};
use ovid_text::journal::{Journal, Unsaved};
use rust_i18n::t;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// The width that a window needs to show the list too.
const ROOM: f32 = 820.;
/// How wide the list is.
pub(crate) const LIST: f32 = 292.;
/// How far from the left of the list a button has room beside the Mac's three.
const BESIDE_MAC_BUTTONS: f32 = 70.;
/// How long changes in the folder are gathered before Ovid looks at them.
const GATHER: Duration = Duration::from_millis(250);

/// Whether the list is beside the page: the writer wants it, and it fits.
pub fn shows_list(window: &Window, cx: &App) -> bool {
    !cx.global::<Settings>().focus && window.viewport_size().width > px(ROOM)
}

/// A row of the list.
#[derive(Clone, PartialEq)]
enum Row {
    /// An open piece that isn't in the folder, or not yet.
    Open(Entity<PieceView>),
    File(Arc<Entry>),
}

impl Row {
    fn gist(&self, cx: &App) -> Gist {
        match self {
            Self::Open(piece) => gist(&piece.read(cx).editor().read(cx).snapshot().text()),
            Self::File(entry) => entry.gist.clone(),
        }
    }

    fn name(&self, cx: &App) -> String {
        match self {
            Self::File(entry) => entry.name().to_owned(),
            Self::Open(_) => match self.gist(cx).title {
                title if title.is_empty() => t!("page.untitled").into_owned(),
                title => title,
            },
        }
    }
}

pub struct LibraryView {
    folder: PathBuf,
    /// What is in the folder, as of the last look.
    entries: Vec<Arc<Entry>>,
    shelves: Shelves,
    /// The piece on the page.
    shown: Entity<PieceView>,
    /// That one, and those that were edited: they may have unsaved words, and
    /// have a way back to earlier ones.
    open: Vec<Entity<PieceView>>,
    rows: Vec<Row>,
    list: ListState,
    /// While it is open. The keys go to it then, and not to the page.
    find: Option<Entity<Find>>,
    /// The same for the panel that asks where a file is to be.
    ask: Option<Entity<Ask>>,
    /// The row that has a menu open.
    marked: Option<Row>,
    notice: Option<Notice>,
    looking: bool,
    look_again: bool,
    /// What the window is called.
    name: SharedString,
    /// Where new journals go.
    journals: PathBuf,
    watching: Option<Task<()>>,
}

impl LibraryView {
    /// The library in `folder`, with the pieces a crash has left there. One of
    /// those is on the page, or else `file`, or an empty page.
    pub fn new(
        folder: PathBuf,
        file: Option<PathBuf>,
        left: Vec<(Journal, Unsaved)>,
        journals: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_global::<Settings>(|_, cx| cx.notify()).detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        let mut open = vec![];
        for (journal, unsaved) in left {
            let piece = piece(unsaved.file.clone(), folder.clone(), journal, window, cx);
            piece.update(cx, |piece, cx| piece.bring_back(&unsaved, cx));
            open.push(piece);
        }
        let shown = open.last().cloned().unwrap_or_else(|| {
            let new = piece(file, folder.clone(), Journal::new(&journals), window, cx);
            open.push(new.clone());
            new
        });
        let mut this = Self {
            folder,
            entries: vec![],
            shelves: Shelves::new(),
            shown,
            open,
            rows: vec![],
            list: ListState::new(0, ListAlignment::Top, px(300.)),
            find: None,
            ask: None,
            marked: None,
            notice: None,
            looking: false,
            look_again: false,
            name: SharedString::default(),
            journals,
            watching: None,
        };
        this.set_rows(cx);
        this.look(cx);
        this
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub(crate) fn shelves(&mut self) -> &mut Shelves {
        &mut self.shelves
    }

    pub fn shown(&self) -> &Entity<PieceView> {
        &self.shown
    }

    /// Every piece that is open, on the page or behind it.
    pub fn open(&self) -> &[Entity<PieceView>] {
        &self.open
    }

    // What is in the folder.

    /// See what is in the folder now.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        if self.looking {
            self.look_again = true;
            return;
        }
        self.looking = true;
        let (folder, before) = (self.folder.clone(), self.entries.clone());
        let looked = cx.background_spawn(async move {
            let there = folder::look(&folder, &before);
            (there.entries, shelves::in_order(there.folders, there.tags))
        });
        cx.spawn(async move |this, cx| {
            let (entries, shelves) = looked.await;
            let _ = this.update(cx, |this, cx| {
                this.looking = false;
                this.take_in(entries, shelves, cx);
                if std::mem::take(&mut this.look_again) {
                    this.look(cx);
                }
            });
        })
        .detach();
    }

    fn take_in(
        &mut self,
        entries: Vec<Arc<Entry>>,
        shelves: [Vec<Shelf>; 2],
        cx: &mut Context<Self>,
    ) {
        self.shelves.take_in(shelves);
        self.entries = entries;
        for piece in &self.open {
            piece.update(cx, PieceView::catch_up);
            let editor = piece.read(cx).editor().clone();
            editor.update(cx, |e, cx| e.look_at_pictures(cx));
        }
        match self.shelves.has_chosen() {
            true => self.set_rows(cx),
            false => self.choose(Shelf::Everything, cx),
        }
        if let Some(find) = &self.find {
            let (entries, shelves) = (self.entries.clone(), self.shelves.all());
            find.update(cx, |find, cx| find.take_in(entries, shelves, cx));
        }
    }

    /// Show only what is on `shelf`.
    pub fn choose(&mut self, shelf: Shelf, cx: &mut Context<Self>) {
        self.shelves.choose(shelf);
        if self.shown.read(cx).is_blank(cx) {
            let home = self.home();
            self.shown.update(cx, |piece, cx| piece.move_to(home, cx));
        }
        self.set_rows(cx);
        self.list.scroll_to(ListOffset::default());
    }

    /// Where a new piece gets its file.
    fn home(&self) -> PathBuf {
        match self.shelves.chosen() {
            Shelf::Folder(folder) => self.folder.join(folder),
            _ => self.folder.clone(),
        }
    }

    /// Look again whenever something changes in the folder.
    pub fn watch(&mut self, cx: &mut Context<Self>) {
        let (told, mut changes) = mpsc::unbounded();
        let folder = self.folder.clone();
        let watch = cx.background_spawn(async move {
            folder::watch(&folder, move || drop(told.unbounded_send(())))
        });
        self.watching = Some(cx.spawn(async move |this, cx| {
            let _watch = match watch.await {
                Ok(watch) => watch,
                // The list is then right after each save, and at the start. (So it
                // is with what is written between the first look and this.)
                Err(e) => return eprintln!("ovid: can’t see changes in the folder: {e}"),
            };
            while changes.next().await.is_some() {
                cx.background_executor().timer(GATHER).await;
                while changes.try_recv().is_ok() {}
                if this.update(cx, |this, cx| this.look(cx)).is_err() {
                    return;
                }
            }
        }));
    }

    /// Work out the rows again. A piece that isn't in the folder, or not yet, is
    /// on every shelf, so that it can't be overlooked. So is a new one for as long
    /// as it is on the page.
    fn set_rows(&mut self, cx: &mut Context<Self>) {
        let listed: HashSet<_> = self.entries.iter().map(|e| e.path.as_path()).collect();
        let is_extra = |view: &&Entity<PieceView>| {
            let piece = view.read(cx);
            let matters = **view == self.shown || piece.editor().read(cx).is_dirty();
            matters && piece.path().is_none_or(|path| !listed.contains(path))
        };
        let extra = self.open.iter().filter(is_extra).cloned().map(Row::Open);
        let shown = self.shown.read(cx);
        let new = shown.path().filter(|_| shown.is_new());
        let shelf = self.shelves.chosen();
        let is_here =
            |e: &&Arc<Entry>| shelf.holds(e, &self.folder) || new == Some(e.path.as_path());
        let files = self.entries.iter().filter(is_here);
        let rows = extra.chain(files.cloned().map(Row::File)).collect();
        change_rows(&self.list, &mut self.rows, rows);
        cx.notify();
    }

    // What is on the page.

    /// Show the piece at `path`.
    pub fn show_file(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let piece = self.open_at(path, cx).unwrap_or_else(|| {
            let journal = Journal::new(&self.journals);
            piece(Some(path.into()), self.folder.clone(), journal, window, cx)
        });
        self.show(piece, window, cx);
    }

    /// The piece at `path`, if it is open.
    fn open_at(&self, path: &Path, cx: &App) -> Option<Entity<PieceView>> {
        let is_there = |there: &Path| is_same(there, path);
        let is_it = |p: &&Entity<PieceView>| p.read(cx).path().is_some_and(is_there);
        self.open.iter().find(is_it).cloned()
    }

    /// Ovid has put a piece at `path`, the one on `page` if that is open. A page that
    /// still has the name would take it for its own, changed by another app, and undo
    /// there would write over it.
    fn has_come(&self, path: &Path, page: Option<&Entity<PieceView>>, cx: &mut App) {
        // A link there leads to a file that has a name already.
        let is_there = |its: &Path| its == path || !path.is_symlink() && is_same(its, path);
        for open in self.open.iter().filter(|open| Some(*open) != page) {
            if open.read(cx).path().is_some_and(is_there) {
                open.update(cx, PieceView::lose_name);
            }
        }
    }

    /// Show an empty page, unless there is one already.
    pub fn show_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shelf = match self.shelves.chosen() {
            // It has no tag yet, and would be out of sight.
            Shelf::Tag(_) => Shelf::Everything,
            shelf => shelf.clone(),
        };
        // An empty page may have been somewhere else.
        self.choose(shelf, cx);
        let piece = match self.shown.read(cx).is_blank(cx) {
            true => self.shown.clone(),
            false => self.new_piece(window, cx),
        };
        self.show(piece, window, cx);
    }

    fn new_piece(&self, window: &mut Window, cx: &mut Context<Self>) -> Entity<PieceView> {
        let journal = Journal::new(&self.journals);
        piece(None, self.home(), journal, window, cx)
    }

    fn show(&mut self, piece: Entity<PieceView>, window: &mut Window, cx: &mut Context<Self>) {
        if piece != self.shown {
            self.end_word(window, cx);
            self.shown.update(cx, |shown, cx| {
                shown.leave_versions(window, cx);
                shown.stop_finding(window, cx);
            });
            self.shown = piece.clone();
            if !self.open.contains(&piece) {
                self.open.push(piece);
            }
            let shown = &self.shown;
            self.open
                .retain(|piece| piece == shown || piece.read(cx).is_needed(cx));
            self.remember(cx);
            self.set_rows(cx);
        }
        self.focus(window, cx);
    }

    /// The input method goes on somewhere else, so what it is showing on the page
    /// stays as it is.
    fn end_word(&self, window: &mut Window, cx: &mut App) {
        let editor = self.shown.read(cx).editor().clone();
        editor.update(cx, |e, cx| e.unmark_text(window, cx));
    }

    /// Have the keys go to the page.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.find, self.ask) = (None, None);
        cx.notify();
        let shown = self.shown.clone();
        shown.update(cx, |shown, cx| shown.leave_versions(window, cx));
        window.focus(&shown.read(cx).editor().focus_handle(cx), cx);
    }

    /// The same if a panel has them now.
    pub fn leave_panels(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_some() || self.ask.is_some() {
            self.focus(window, cx);
        }
    }

    /// Show what the piece on the page said before.
    pub fn show_versions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window, cx);
        let shown = self.shown.clone();
        shown.update(cx, |shown, cx| shown.show_versions(window, cx));
    }

    /// Whether an input method is in the middle of a word, wherever the keys go.
    pub fn is_composing(&self, cx: &App) -> bool {
        match (&self.find, &self.ask) {
            (Some(find), _) => find.read(cx).is_composing(cx),
            (_, Some(ask)) => ask.read(cx).is_composing(cx),
            _ => self.shown.read(cx).is_composing(cx),
        }
    }

    // Find.

    /// Find, while it is open.
    pub fn finding(&self) -> Option<&Entity<Find>> {
        self.find.as_ref()
    }

    /// The panel that asks where a file is to be, while it is open.
    pub fn asking(&self) -> Option<&Entity<Ask>> {
        self.ask.as_ref()
    }

    /// Open Find, or close it.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_some() {
            return self.focus(window, cx);
        }
        self.end_word(window, cx);
        // Find looks at files. A new piece gets its own now, and its name.
        for piece in &self.open {
            piece.update(cx, PieceView::save_waiting);
        }
        let (entries, shelves) = (self.entries.clone(), self.shelves.all());
        let find = cx.new(|cx| Find::new(entries, shelves, window, cx));
        cx.subscribe_in(&find, window, |this, _, done: &Done, window, cx| {
            this.focus(window, cx);
            if let Done(Some(choice)) = done {
                this.go_to(choice.clone(), window, cx);
            }
        })
        .detach();
        self.ask = None;
        self.find = Some(find);
        cx.notify();
    }

    fn go_to(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        match choice {
            Choice::Piece(path) => open(path, cx),
            Choice::Line(line) => cx.defer(move |cx| windows::open_at(&line, cx)),
            Choice::Shelf(shelf) => {
                settings::change(cx, |s| s.focus = false);
                self.choose(shelf, cx);
            }
            Choice::Write(words) => {
                self.show_new(window, cx);
                let editor = self.shown.read(cx).editor().clone();
                editor.update(cx, |e, cx| {
                    e.replace_text_in_range(None, &words, window, cx);
                });
            }
            Choice::Do(action) => window.dispatch_action(action.boxed_clone(), cx),
        }
    }

    /// Have the next start show what is on the page now.
    fn remember(&self, cx: &mut Context<Self>) {
        let last = self.shown.read(cx).path().map(Path::to_owned);
        if last.is_some() && last != cx.global::<Settings>().last {
            settings::change(cx, |settings| settings.last = last);
        }
    }

    /// Save everything before going on. If something can't be saved without the
    /// writer, show it, and say no.
    pub fn save_now(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let mut unsaved = None;
        for piece in &self.open {
            if !piece.update(cx, |piece, cx| piece.save_now(window, cx)) {
                unsaved = Some(piece.clone());
            }
        }
        if let Some(piece) = unsaved {
            self.show(piece, window, cx);
            return false;
        }
        true
    }

    /// The app is ending, and nobody can be asked.
    pub fn end(&mut self, cx: &mut Context<Self>) {
        for piece in &self.open {
            piece.update(cx, PieceView::end);
        }
    }

    fn open_row(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        match row {
            Row::Open(piece) => self.show(piece.clone(), window, cx),
            Row::File(entry) => open(entry.path.clone(), cx),
        }
    }

    // How it looks.

    fn row(&self, n: usize, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = self.rows.get(n) else {
            return div().into_any_element();
        };
        let shown = self.shown.read(cx);
        let (when, is_shown) = match row {
            Row::Open(piece) => (String::new(), *piece == self.shown),
            Row::File(entry) => (day(entry.modified), shown.path() == Some(&entry.path)),
        };
        let (name, preview) = (row.name(cx), row.gist(cx).preview);
        let is_marked = self.marked.as_ref() == Some(row);
        let (row, asked) = (row.clone(), row.clone());
        let view = cx.entity();
        let selector = name.clone();
        let piece = div()
            .id(n)
            .debug_selector(|| selector)
            .px(px(13.))
            .py(px(11.))
            .rounded(px(10.))
            .map(|d| match is_shown {
                true => d.bg(theme.chosen).shadow(theme.raised(1.)),
                false if is_marked => d.bg(theme.side_pick),
                false => d.hover(|d| d.bg(theme.hover)),
            })
            .on_click(cx.listener(move |this, _, window, cx| this.open_row(&row, window, cx)))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(14.))
                            .line_height(px(21.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(name),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(theme.faint)
                            .child(when),
                    ),
            )
            .when(!preview.is_empty(), |d| {
                d.child(
                    div()
                        .mt(px(2.))
                        .text_color(theme.muted)
                        .line_clamp(2)
                        .text_ellipsis()
                        .child(preview),
                )
            })
            .context_menu(move |menu, window, cx| {
                let shown = cx.entity();
                view.update(cx, |view, cx| view.menu(&asked, menu, &shown, window, cx))
            })
            .occlude(true);
        // Room for the line around it, and between it and the next.
        div().px(px(1.)).pb(px(2.)).child(piece).into_any_element()
    }

    fn pieces(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let new = tool(
            "new_piece",
            include_bytes!("../../../assets/images/new-piece.svg"),
            theme,
        )
        .on_click(cx.listener(|this, _, window, cx| this.show_new(window, cx)));
        let heading = div()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .child(shelves::name(self.shelves.chosen()));
        let find = tool(
            "open_find",
            include_bytes!("../../../assets/images/find.svg"),
            theme,
        )
        .on_click(cx.listener(|this, _, window, cx| this.find(window, cx)));
        let (left, beside, below) = match cx.global::<Settings>().shelves {
            true => {
                let heading = heading.text_size(px(15.)).line_height(px(22.));
                (13., heading.into_any_element(), None)
            }
            false => {
                let show = tool(
                    "show_shelves",
                    include_bytes!("../../../assets/images/shelves.svg"),
                    theme,
                )
                .on_click(|_, _, cx| settings::change(cx, |s| s.shelves = true));
                let heading = heading.text_size(px(18.)).line_height(px(28.));
                let heading = heading.flex_none().mx(px(12.)).mt(px(6.)).mb(px(8.));
                (BESIDE_MAC_BUTTONS, show.into_any_element(), Some(heading))
            }
        };
        let rows = list(
            self.list.clone(),
            cx.processor(move |this, n, _, cx| this.row(n, theme, cx)),
        );
        div()
            .flex_none()
            .w(px(LIST))
            .px(px(10.))
            .flex()
            .flex_col()
            .child(
                title_bar()
                    .pl(px(left))
                    .justify_between()
                    .gap(px(8.))
                    .child(beside)
                    .child(div().flex().child(find).child(new)),
            )
            .children(below)
            .child(rows.flex_1().min_h_0().pt(px(6.)).pb(px(12.)))
    }
}

/// Show a piece of the library. It may have a window of its own, from before this
/// was the library's folder.
fn open(path: PathBuf, cx: &mut App) {
    cx.defer(|cx| windows::open(path, cx).detach());
}

/// Give a list new rows, and have it measure only those that differ.
pub(crate) fn change_rows<R: PartialEq>(list: &ListState, rows: &mut Vec<R>, to: Vec<R>) {
    let (old, new) = (rows.len(), to.len());
    let same = |(a, b): &(&R, &R)| a == b;
    let top = rows.iter().zip(&to).take_while(same).count();
    let bottom = rows.iter().rev().zip(to.iter().rev());
    let bottom = bottom.take(old.min(new) - top).take_while(same).count();
    list.splice(top..old - bottom, new - bottom - top);
    *rows = to;
}

/// A button with only a picture, in the title bar.
pub(crate) fn tool(name: &'static str, icon: &[u8], theme: Theme) -> Stateful<Div> {
    let icon = svg().data(icon).size(px(16.)).text_color(theme.muted);
    div()
        .id(name)
        .debug_selector(|| name.into())
        .flex_none()
        .p(px(7.))
        .rounded(px(8.))
        .hover(|d| d.bg(theme.side_pick))
        // This part of the title bar doesn't move the window.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(icon)
}

/// A view of the piece at `path` in the library, or of a new one, which gets its
/// file in `home`.
fn piece(
    path: Option<PathBuf>,
    home: PathBuf,
    journal: Journal,
    window: &mut Window,
    cx: &mut Context<LibraryView>,
) -> Entity<PieceView> {
    let piece = cx.new(|cx| PieceView::new(path, Some(home), journal, window, cx));
    cx.subscribe(&piece, |this, piece, _: &Saved, cx| {
        if let Some(path) = piece.read(cx).path().map(Path::to_owned) {
            this.has_come(&path, Some(&piece), cx);
        }
        this.remember(cx);
        this.look(cx);
    })
    .detach();
    piece
}

/// The day of `time`, as short as it can be.
pub(crate) fn day(time: SystemTime) -> String {
    let Ok(time) = Timestamp::try_from(time) else {
        return String::new();
    };
    let day = time.to_zoned_datetime(TimeZone::system()).date();
    say_day(day, ZonedDateTime::now().date())
}

pub(crate) fn say_day(day: Date, today: Date) -> String {
    match day {
        _ if day == today => t!("library.today").into_owned(),
        _ if day.tomorrow().is_ok_and(|next| next == today) => t!("library.yesterday").into_owned(),
        _ => say_date(day, today),
    }
}

pub(crate) fn say_date(day: Date, today: Date) -> String {
    let format = match day.year() == today.year() {
        true => t!("library.day"),
        false => t!("library.day_of_year"),
    };
    day.strftime(format.as_ref()).to_string()
}

impl Render for LibraryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window, cx);
        let name = self.shown.read(cx).title();
        if name != self.name {
            window.set_window_title(&name);
            self.name = name;
        }
        // Earlier versions take up the whole window.
        let shows_list = shows_list(window, cx) && !self.shown.read(cx).shows_versions();
        let page = div().size_full().child(self.shown.clone());
        theme
            .base()
            .bg(theme.window)
            .flex()
            .when(shows_list && cx.global::<Settings>().shelves, |d| {
                d.child(self.shelves.column(theme, cx))
            })
            .when(shows_list, |d| d.child(self.pieces(theme, cx)))
            .child(match shows_list {
                true => theme.beside(page),
                false => page,
            })
            .children(self.notice(theme, cx))
            .children(self.find.clone())
            .children(self.ask.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn a_day_is_said_as_shortly_as_can_be() {
        let today = date(2026, 12, 30);
        assert_eq!(say_day(today, today), "Today");
        assert_eq!(say_day(date(2026, 12, 29), today), "Yesterday");
        assert_eq!(say_day(date(2026, 12, 9), today), "Dec 9");
        assert_eq!(say_day(date(2025, 12, 30), today), "Dec 30, 2025");
    }
}
