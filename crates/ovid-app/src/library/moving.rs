//! What the writer does with the file of a piece: giving it another name, moving it
//! to another folder, or to the Trash. All of it can be taken back.

use super::{LIST, LibraryView, Row, shows_list};
use crate::EarlierVersions;
use crate::ask::{About, Answer, Ask};
use crate::piece::PieceView;
use crate::settings::{self, Settings};
use crate::shelves;
use crate::theme::Theme;
use crate::trash::Trash;
use crate::versions::{Store, tell};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, DismissEvent, Div, Entity, FontWeight, InteractiveElement as _,
    ParentElement as _, Pixels, Point, SharedString, StatefulInteractiveElement as _, Styled as _,
    Task, Window, div, point, px,
};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use ovid_library::name::{is_one, move_file, stem};
use ovid_library::picture::Along;
use rust_i18n::t;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long one can take something back.
const UNDO_WITHIN: Duration = Duration::from_secs(10);

/// What Ovid has just done, or why it couldn't.
pub(super) struct Notice {
    says: SharedString,
    undo: Option<Undo>,
    _until: Task<()>,
}

struct Undo {
    now: PathBuf,
    before: PathBuf,
    /// Its pictures stay when it goes to the Trash.
    with_pictures: bool,
    /// What was on the page until then.
    piece: Option<Entity<PieceView>>,
}

type Command = fn(&mut LibraryView, &Row, Point<Pixels>, &mut Window, &mut Context<LibraryView>);

impl LibraryView {
    /// The menu of a row, which is marked for as long as that is open.
    pub(super) fn menu(
        &mut self,
        row: &Row,
        menu: PopupMenu,
        shown: &Entity<PopupMenu>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PopupMenu {
        if matches!(row, Row::Open(piece) if piece.read(cx).is_blank(cx)) {
            return menu;
        }
        self.end_word(window, cx);
        self.marked = Some(row.clone());
        cx.subscribe(shown, |this, _, _: &DismissEvent, cx| {
            this.marked = None;
            cx.notify();
        })
        .detach();
        Theme::of(window, cx).lend_to_kit(cx);
        let (view, at) = (cx.entity(), window.mouse_position());
        let item = |name: &'static str, run: Command| {
            let (view, row) = (view.clone(), row.clone());
            // An item has the name its text has in `locales`.
            let says = t!(format!("pieces.{name}")).into_owned();
            let item = PopupMenuItem::element(move |_, _| {
                let selector = name.to_owned();
                div()
                    .debug_selector(|| selector)
                    .px(px(4.))
                    .py(px(1.))
                    .text_size(px(14.))
                    .line_height(px(22.))
                    .child(says.clone())
            });
            item.on_click(move |_, window, cx| {
                view.update(cx, |view, cx| run(view, &row, at, window, cx));
            })
        };
        menu.min_w(px(236.))
            .item(item("focus", |view, row, _, window, cx| {
                settings::change(cx, |s| s.focus = true);
                view.open_row(row, window, cx);
            }))
            .item(item("move", Self::ask_folder))
            .separator()
            .item(item("rename", Self::ask_name))
            .item(item("finder", |view, row, _, window, cx| {
                if let Some((file, _)) = view.file_of(row, window, cx) {
                    cx.reveal_path(&file);
                }
            }))
            .item(item("versions", |view, row, _, window, cx| {
                view.open_row(row, window, cx);
                window.dispatch_action(Box::new(EarlierVersions), cx);
            }))
            .separator()
            .item(item("trash", |view, row, _, window, cx| {
                view.trash(row, window, cx);
            }))
    }

    /// Ask for a new name for the piece on the page.
    pub fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (row, at) = (Row::Open(self.shown.clone()), self.top_of_page(window, cx));
        self.ask_name(&row, at, window, cx);
    }

    /// Ask for another folder for the piece on the page.
    pub fn move_piece(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (row, at) = (Row::Open(self.shown.clone()), self.top_of_page(window, cx));
        self.ask_folder(&row, at, window, cx);
    }

    /// Put the piece on the page in the Trash.
    pub fn trash_piece(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.trash(&Row::Open(self.shown.clone()), window, cx);
    }

    fn top_of_page(&self, window: &Window, cx: &Context<Self>) -> Point<Pixels> {
        let left = match (shows_list(window, cx), cx.global::<Settings>().shelves) {
            (false, _) => 0.,
            (true, false) => LIST,
            (true, true) => shelves::WIDTH + LIST,
        };
        point(px(left + 14.), px(46.))
    }

    fn ask_name(
        &mut self,
        row: &Row,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ask(row, About::Name, at, window, cx);
    }

    fn ask_folder(
        &mut self,
        row: &Row,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let about = About::Folder(self.folder.clone(), self.shelves.all());
        self.ask(row, about, at, window, cx);
    }

    fn ask(
        &mut self,
        row: &Row,
        about: About,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((file, _)) = self.file_of(row, window, cx) else {
            return;
        };
        // From another folder it would lead to another file, or to none.
        let needs_folder = file.read_link().is_ok_and(|to| to.is_relative());
        if needs_folder && matches!(about, About::Folder(..)) {
            let says = t!("pieces.link", name = stem(&file));
            return self.say(says.into_owned(), None, cx);
        }
        let title = row.name(cx);
        let ask = cx.new(|cx| Ask::new(file.clone(), about, at, window, cx));
        cx.subscribe_in(&ask, window, move |this, _, Answer(to), window, cx| {
            this.focus(window, cx);
            if let Some(to) = to
                && let Some(to) = this.put(&file, to, true, window, cx)
                && to != file
            {
                let says = match to.parent() == file.parent() {
                    true => t!("pieces.renamed", name = stem(&to)),
                    false => {
                        let folder = to.parent().map(shelves::last).unwrap_or_default();
                        t!("pieces.moved", name = title, folder = folder)
                    }
                };
                let undo = Undo {
                    now: to,
                    before: file.clone(),
                    with_pictures: true,
                    piece: None,
                };
                this.say(says.into_owned(), Some(undo), cx);
            }
        })
        .detach();
        self.find = None;
        self.ask = Some(ask);
        cx.notify();
    }

    fn trash(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        let Some((file, piece)) = self.file_of(row, window, cx) else {
            return;
        };
        let name = row.name(cx);
        let now = match cx.global::<Trash>().put(&file) {
            Ok(now) => now,
            Err(e) => return self.say_failed(&name, &e, cx),
        };
        tell(cx.global::<Store>().0.move_along(&file, &now));
        let shown = piece.clone().filter(|piece| *piece == self.shown);
        if shown.is_some() {
            let new = self.new_piece(window, cx);
            self.show(new, window, cx);
        }
        self.open.retain(|open| Some(open) != piece.as_ref());
        self.look(cx);
        let undo = Undo {
            now,
            before: file,
            with_pictures: false,
            piece: shown,
        };
        let says = t!("pieces.trashed", name = name);
        self.say(says.into_owned(), Some(undo), cx);
    }

    /// The piece that is open as `path`, and not by a link to it, or from it.
    fn open_as(&self, path: &Path, cx: &App) -> Option<Entity<PieceView>> {
        let is_it = |p: &&Entity<PieceView>| p.read(cx).path().is_some_and(|p| is_one(p, path));
        self.open.iter().find(is_it).cloned()
    }

    /// The file of a row, with everything in it, and the piece if that is open. None
    /// if there is no file, or if the writer has to say something about it first.
    fn file_of(
        &mut self,
        row: &Row,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(PathBuf, Option<Entity<PieceView>>)> {
        let piece = match row {
            Row::Open(piece) => piece.clone(),
            Row::File(entry) => match self.open_as(&entry.path, cx) {
                Some(piece) => piece,
                None => return Some((entry.path.clone(), None)),
            },
        };
        if !self.save_piece(&piece, window, cx) {
            return None;
        }
        let file = piece.read(cx).path()?.to_owned();
        Some((file, Some(piece)))
    }

    /// Save a piece before going on. If that needs the writer, show it, and say no.
    fn save_piece(
        &mut self,
        piece: &Entity<PieceView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_saved = piece.update(cx, |piece, cx| piece.save_now(window, cx));
        if !is_saved {
            self.show(piece.clone(), window, cx);
        }
        is_saved
    }

    /// Have the file that is at `from` at `to`, or beside it if that is taken.
    fn put(
        &mut self,
        from: &Path,
        to: &Path,
        with_pictures: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<PathBuf> {
        let piece = self.open_as(from, cx);
        // A save under way would look for the file where it was.
        if let Some(piece) = &piece
            && !self.save_piece(piece, window, cx)
        {
            return None;
        }
        let mut along = match with_pictures {
            true => Along::new(from, to),
            false => Along::default(),
        };
        if let Some(picture) = along.clash() {
            let folder = to.parent().map(shelves::last).unwrap_or_default();
            let picture = picture.display();
            let says = t!(
                "pieces.picture",
                name = stem(from),
                folder = folder,
                picture = picture
            );
            self.say(says.into_owned(), None, cx);
            return None;
        }
        match along.copy().and_then(|()| move_file(from, to)) {
            Ok(to) => {
                tell(cx.global::<Store>().0.move_along(from, &to));
                let files = self.entries.iter().filter(|entry| entry.path != from);
                let pages = self
                    .open
                    .iter()
                    .filter(|page| Some(*page) != piece.as_ref());
                let on_pages = pages.flat_map(|page| page.read(cx).pictures(cx));
                along.finish(files.flat_map(|entry| entry.pictures()).chain(on_pages));
                match piece {
                    Some(piece) => piece.update(cx, |piece, cx| {
                        // Those on screen are where the piece was.
                        piece.leave_versions(window, cx);
                        piece.moved_to(to.clone(), cx);
                    }),
                    None => {
                        self.has_come(&to, None, cx);
                        self.look(cx);
                    }
                }
                Some(to)
            }
            Err(e) => {
                self.say_failed(&stem(from), &e, cx);
                None
            }
        }
    }

    fn say_failed(&mut self, name: &str, why: &io::Error, cx: &mut Context<Self>) {
        let says = t!("pieces.failed", name = name, why = why);
        self.say(says.into_owned(), None, cx);
    }

    fn say(&mut self, says: String, undo: Option<Undo>, cx: &mut Context<Self>) {
        self.notice = Some(Notice {
            says: says.into(),
            undo,
            _until: cx.spawn(async move |this, cx| {
                cx.background_executor().timer(UNDO_WITHIN).await;
                let _ = this.update(cx, |this, cx| {
                    this.notice = None;
                    cx.notify();
                });
            }),
        });
        cx.notify();
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        if let Some(undo) = self.notice.take().and_then(|notice| notice.undo)
            && let Some(back) = self.put(&undo.now, &undo.before, undo.with_pictures, window, cx)
            && let Some(piece) = undo.piece
        {
            piece.update(cx, |piece, cx| piece.moved_to(back, cx));
            self.show(piece, window, cx);
        }
    }

    pub(super) fn notice(&self, theme: Theme, cx: &mut Context<Self>) -> Option<Div> {
        let notice = self.notice.as_ref()?;
        let undo = div()
            .id("undo")
            .debug_selector(|| "undo".into())
            .px(px(10.))
            .py(px(4.))
            .rounded(px(7.))
            .font_weight(FontWeight::SEMIBOLD)
            .underline()
            .hover(|d| d.bg(theme.on_button.opacity(0.15)))
            .on_click(cx.listener(|this, _, window, cx| this.undo(window, cx)))
            .child(t!("pieces.undo").into_owned());
        let says = div()
            .debug_selector(|| "notice".into())
            .occlude()
            .max_w_full()
            .pl(px(18.))
            .pr(px(12.))
            .py(px(10.))
            .rounded(px(11.))
            .bg(theme.button)
            .text_color(theme.on_button)
            .text_size(px(14.))
            .shadow(theme.floating())
            .flex()
            .items_center()
            .gap(px(20.))
            .child(div().min_w_0().truncate().child(notice.says.clone()))
            .when(notice.undo.is_some(), |d| d.child(undo));
        let across = div().absolute().left_0().right_0().bottom(px(32.));
        Some(across.px(px(16.)).flex().justify_center().child(says))
    }
}
