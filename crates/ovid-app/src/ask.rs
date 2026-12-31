//! A small panel that asks what a file is to be called, or which folder it is to
//! be in.

use crate::find::on;
use crate::shelves;
use crate::theme::Theme;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Pixels, Point, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window, anchored,
    div, px, svg,
};
use gpui_kit::component::input::{Enter, Escape, Input, InputState, MoveDown, MoveUp};
use ovid_library::find::Query;
use ovid_library::name;
use ovid_library::shelf::Shelf;
use rust_i18n::t;
use std::path::{Path, PathBuf};

/// What the panel asks for.
pub enum About {
    Name,
    /// One of these in the library's folder, or a new one.
    Folder(PathBuf, Vec<Shelf>),
}

/// Where the file is to be. None if the writer has changed their mind.
pub struct Answer(pub Option<PathBuf>);

struct Row {
    name: String,
    /// How many folders this one is in, where they are shown above it.
    above: usize,
    /// As a path from the library's folder.
    folder: PathBuf,
    is_new: bool,
}

pub struct Ask {
    /// As it is now.
    file: PathBuf,
    about: About,
    /// Where the panel is in the window.
    at: Point<Pixels>,
    field: Entity<InputState>,
    typed: SharedString,
    rows: Vec<Row>,
    picked: usize,
    scroll: ScrollHandle,
    _typing: Subscription,
}

impl EventEmitter<Answer> for Ask {}

impl Ask {
    pub fn new(
        file: PathBuf,
        about: About,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Theme::of(window, cx).lend_to_kit(cx);
        let field = cx.new(|cx| {
            let field = InputState::new(window, cx);
            match about {
                About::Name => field.default_value(name::stem(&file)),
                About::Folder(..) => field.placeholder(t!("ask.folder")),
            }
        });
        field.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
        let mut this = Self {
            typed: field.read(cx).value(),
            _typing: cx.observe(&field, |this, field, cx| {
                let field = field.read(cx);
                if !field.is_composing() && field.value() != this.typed {
                    this.typed = field.value();
                    this.look(cx);
                }
            }),
            field,
            file,
            about,
            at,
            rows: vec![],
            picked: 0,
            scroll: ScrollHandle::new(),
        };
        this.look(cx);
        this
    }

    pub fn field(&self) -> &Entity<InputState> {
        &self.field
    }

    pub fn is_composing(&self, cx: &App) -> bool {
        self.field.read(cx).is_composing()
    }

    /// Work out which folders there are to choose from.
    fn look(&mut self, cx: &mut Context<Self>) {
        let (About::Folder(root, shelves), Ok(query)) = (&self.about, Query::new(&self.typed))
        else {
            return;
        };
        let folders = shelves.iter().filter(|s| matches!(s, Shelf::Folder(_)));
        let folders = folders.map(|shelf| (shelf.path(), shelves::name(shelf)));
        let all = std::iter::once((Path::new(""), shelves::last(root))).chain(folders);
        let found = all.filter(|(_, name)| query.is_in(name));
        self.rows = found
            .map(|(folder, name)| match folder.file_name() {
                Some(_) if query.is_empty() => Row {
                    name: shelves::last(folder),
                    above: folder.iter().count(),
                    folder: folder.into(),
                    is_new: false,
                },
                _ => Row {
                    name,
                    above: 0,
                    folder: folder.into(),
                    is_new: false,
                },
            })
            .collect();
        let new: PathBuf = self.typed.split('/').filter_map(name::clean).collect();
        let has_name = !new.as_os_str().is_empty();
        if has_name && self.rows.iter().all(|row| row.folder != new) {
            self.rows.push(Row {
                name: t!("ask.new_folder", name = new.display()).into_owned(),
                above: 0,
                folder: new,
                is_new: true,
            });
        }
        let now = self
            .file
            .parent()
            .and_then(|now| now.strip_prefix(root).ok());
        let is_now = |row: &Row| query.is_empty() && Some(row.folder.as_path()) == now;
        self.pick(self.rows.iter().position(is_now).unwrap_or(0), cx);
    }

    fn pick(&mut self, n: usize, cx: &mut Context<Self>) {
        self.picked = n.min(self.rows.len().saturating_sub(1));
        self.scroll.scroll_to_item(self.picked);
        cx.notify();
    }

    fn answer(&mut self, cx: &mut Context<Self>) {
        let to = match &self.about {
            About::Name => name::clean(&self.typed).map(|name| {
                let kind = self.file.extension().unwrap_or_default().to_string_lossy();
                self.file.with_file_name(format!("{name}.{kind}"))
            }),
            About::Folder(root, _) => {
                let row = self.rows.get(self.picked);
                let name = self.file.file_name().unwrap_or_default();
                row.map(|row| root.join(&row.folder).join(name))
            }
        };
        cx.emit(Answer(to));
    }

    // How it looks.

    fn row(&self, n: usize, row: &Row, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let icon = svg()
            .data(include_bytes!("../../../assets/images/folder.svg"))
            .size(px(16.))
            .flex_none()
            .text_color(theme.muted);
        let selector = format!("to {}", row.name);
        div()
            .id(n)
            .debug_selector(|| selector)
            .flex_none()
            .pl(px(12. + 20. * row.above as f32))
            .pr(px(12.))
            .py(px(7.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .hover(|d| d.bg(theme.pick))
            .when(n == self.picked, |d| d.bg(theme.pick))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.picked = n;
                this.answer(cx);
            }))
            .children((!row.is_new).then_some(icon))
            .child(div().min_w_0().truncate().child(row.name.clone()))
            .into_any_element()
    }
}

impl Render for Ask {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window, cx);
        let rows = (0..).zip(&self.rows);
        let rows: Vec<_> = rows.map(|(n, row)| self.row(n, row, theme, cx)).collect();
        let note = match self.about {
            About::Name => t!("ask.name_note"),
            About::Folder(..) => t!("ask.folder_note", name = name::stem(&self.file)),
        };
        let field = Input::new(&self.field)
            .appearance(false)
            .h(px(38.))
            .px(px(12.))
            .rounded(px(8.))
            .bg(theme.pick)
            .text_size(px(14.))
            .text_color(theme.ink);
        let panel = div()
            .debug_selector(|| "ask".into())
            .occlude()
            .w(px(300.))
            .p(px(8.))
            .rounded(px(12.))
            .bg(theme.sheet)
            .shadow(theme.floating())
            .text_size(px(14.))
            .child(field)
            .when(!rows.is_empty(), |d| {
                d.child(
                    div()
                        .id("folders")
                        .mt(px(6.))
                        .max_h(px(320.))
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .flex()
                        .flex_col()
                        .children(rows),
                )
            })
            .child(
                div()
                    .mt(px(6.))
                    .px(px(12.))
                    .py(px(6.))
                    .text_size(px(13.))
                    .text_color(theme.muted)
                    .child(note.into_owned()),
            );
        let field = &self.field;
        let panel = on::<MoveUp, _>(panel, field, cx, |this, cx| {
            this.pick(this.picked.saturating_sub(1), cx);
        });
        let panel = on::<MoveDown, _>(panel, field, cx, |this, cx| this.pick(this.picked + 1, cx));
        let panel = on::<Enter, _>(panel, field, cx, Self::answer);
        let panel = on::<Escape, _>(panel, field, cx, |_, cx| cx.emit(Answer(None)));
        div()
            .id("around_ask")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(Answer(None))),
            )
            .child(
                anchored()
                    .position(self.at)
                    .snap_to_window_with_margin(px(8.))
                    .child(panel),
            )
    }
}
