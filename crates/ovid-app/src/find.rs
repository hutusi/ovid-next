//! Find: one field over the page that leads to a piece, to words in one, to a
//! folder or a tag, or to something Ovid can do.

use crate::library::day;
use crate::settings::{Bigger, Dark, Focus, FoldersAndTags, Light, Smaller};
use crate::shelves;
use crate::theme::Theme;
use crate::{EarlierVersions, FindInPiece, MoveToFolder, New, Open, Rename};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AppContext as _, BoxShadow, Context, Div, Entity, EventEmitter, FontWeight,
    HighlightStyle, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Render,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, StyledText,
    Subscription, Window, div, point, px, rgba,
};
use gpui_kit::component::input::{Enter, Escape, Input, InputState, MoveDown, MoveUp};
use ovid_library::find::{Line, Query};
use ovid_library::folder::Entry;
use ovid_library::shelf::Shelf;
use rust_i18n::t;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

/// How many of each there is room for.
const PIECES: usize = 5;
const LINES: usize = 20;
const SHELVES: usize = 5;

/// What the writer can choose.
#[derive(Clone)]
pub enum Choice {
    Piece(PathBuf),
    Line(Line),
    Shelf(Shelf),
    /// A new piece that begins with these words.
    Write(String),
    Do(Rc<dyn Action>),
}

impl PartialEq for Choice {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Piece(a), Self::Piece(b)) => a == b,
            (Self::Line(a), Self::Line(b)) => a.entry.path == b.entry.path && a.at == b.at,
            (Self::Shelf(a), Self::Shelf(b)) => a == b,
            (Self::Write(a), Self::Write(b)) => a == b,
            (Self::Do(a), Self::Do(b)) => a.partial_eq(&**b),
            _ => false,
        }
    }
}

/// The writer has chosen something, or wants nothing.
pub struct Done(pub Option<Choice>);

struct Row {
    /// What this and the rows after it are, if the one before is something else.
    heading: Option<String>,
    name: SharedString,
    marks: Vec<Range<usize>>,
    /// What stands at the end of the row.
    beside: String,
    choice: Choice,
}

pub struct Find {
    field: Entity<InputState>,
    /// What is looked for.
    typed: SharedString,
    entries: Vec<Arc<Entry>>,
    shelves: Vec<Shelf>,
    rows: Vec<Row>,
    picked: usize,
    scroll: ScrollHandle,
    _typing: Subscription,
}

impl EventEmitter<Done> for Find {}

impl Find {
    pub fn new(
        entries: Vec<Arc<Entry>>,
        shelves: Vec<Shelf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Theme::of(window, cx).lend_to_kit(cx);
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(t!("find.what")));
        field.update(cx, |field, cx| field.focus(window, cx));
        let mut this = Self {
            _typing: cx.observe(&field, |this, field, cx| {
                let field = field.read(cx);
                // What an input method shows isn't text yet, and may never be.
                if !field.is_composing() && field.value() != this.typed {
                    this.typed = field.value();
                    this.picked = 0;
                    this.look(cx);
                }
            }),
            field,
            typed: SharedString::default(),
            entries,
            shelves,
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

    pub fn is_composing(&self, cx: &gpui::App) -> bool {
        self.field.read(cx).is_composing()
    }

    /// Take in what is in the library now.
    pub fn take_in(
        &mut self,
        entries: Vec<Arc<Entry>>,
        shelves: Vec<Shelf>,
        cx: &mut Context<Self>,
    ) {
        let mut picked = self.rows.get(self.picked).map(|row| row.choice.clone());
        // That comes first only if nothing was found.
        if let (0, Some(Choice::Write(_) | Choice::Do(_))) = (self.picked, &picked) {
            picked = None;
        }
        (self.entries, self.shelves) = (entries, shelves);
        self.look(cx);
        let is_it = |row: &Row| Some(&row.choice) == picked.as_ref();
        self.pick(self.rows.iter().position(is_it).unwrap_or(0), cx);
    }

    /// Work out what the words that were typed lead to.
    fn look(&mut self, cx: &mut Context<Self>) {
        let typed = self.typed.trim();
        self.rows.clear();
        self.scroll.scroll_to_item(self.picked);
        cx.notify();
        let Ok(query) = Query::new(typed) else {
            return;
        };
        let row = |name: &str, beside: String, choice| Row {
            heading: None,
            marks: query.marks(name),
            name: name.to_owned().into(),
            beside,
            choice,
        };

        let pieces = query.pieces(&self.entries, PIECES).into_iter().map(|e| {
            let choice = Choice::Piece(e.path.clone());
            row(e.name(), day(e.modified), choice)
        });
        let heading = match query.is_empty() {
            true => t!("find.recent"),
            false => t!("find.pieces"),
        };
        add(&mut self.rows, &heading, pieces);

        if !query.is_empty() {
            let lines = query.lines(&self.entries, LINES).into_iter().map(|line| {
                let beside = line.entry.name().to_owned();
                row(&line.text, beside, Choice::Line(line.clone()))
            });
            add(&mut self.rows, &t!("find.lines"), lines);

            let shelves = self.shelves.iter().filter_map(|shelf| {
                let name = shelves::name(shelf);
                let kind = match shelf {
                    Shelf::Tag(_) => t!("find.tag"),
                    _ => t!("find.folder"),
                };
                // One writes them without the spaces.
                let found = query.is_in(&name) || query.is_in(&name.replace(" / ", "/"));
                found.then(|| row(&name, kind.into_owned(), Choice::Shelf(shelf.clone())))
            });
            add(&mut self.rows, &t!("find.shelves"), shelves.take(SHELVES));
        }

        let todo = commands().into_iter().filter_map(|(name, action)| {
            let keys = keys(&*action, cx);
            query
                .is_in(&name)
                .then(|| row(&name, keys, Choice::Do(action)))
        });
        let mut todo: Vec<_> = todo.collect();
        if !query.is_empty() {
            let name = t!("find.write", words = typed);
            let mut write = row(&name, String::new(), Choice::Write(typed.to_owned()));
            write.marks.clear();
            todo.push(write);
        }
        add(&mut self.rows, &t!("find.do"), todo.into_iter());
    }

    fn pick(&mut self, n: usize, cx: &mut Context<Self>) {
        self.picked = n.min(self.rows.len().saturating_sub(1));
        self.scroll.scroll_to_item(self.picked);
        cx.notify();
    }

    fn choose(&mut self, n: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get(n) {
            cx.emit(Done(Some(row.choice.clone())));
        }
    }

    // How it looks.

    fn row(&self, n: usize, row: &Row, theme: Theme, cx: &mut Context<Self>) -> Div {
        let mark = HighlightStyle {
            color: Some(theme.link),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..HighlightStyle::default()
        };
        let marks = row.marks.iter().map(|range| (range.clone(), mark));
        let name = StyledText::new(row.name.clone()).with_highlights(marks);
        let selector = format!("found {}", row.name);
        let line = div()
            .id(n)
            .debug_selector(|| selector)
            .px(px(14.))
            .py(px(9.))
            .rounded(px(8.))
            .flex()
            .items_baseline()
            .gap(px(16.))
            .text_size(px(14.))
            .line_height(px(22.))
            .hover(|d| d.bg(theme.pick))
            .when(n == self.picked, |d| d.bg(theme.pick))
            .on_click(cx.listener(move |this, _, _, cx| this.choose(n, cx)))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(
                div()
                    .flex_none()
                    .max_w(px(220.))
                    .truncate()
                    .text_size(px(13.))
                    .text_color(theme.faint)
                    .child(row.beside.clone()),
            );
        let heading = row.heading.clone().map(|heading| {
            div()
                .mx(px(14.))
                .mt(px(10.))
                .mb(px(4.))
                .text_color(theme.faint)
                .child(heading)
        });
        div().flex_none().children(heading).child(line)
    }
}

/// Put `more` below `rows`, with a heading if there are any.
fn add(rows: &mut Vec<Row>, heading: &str, more: impl Iterator<Item = Row>) {
    let first = rows.len();
    rows.extend(more);
    if let Some(row) = rows.get_mut(first) {
        row.heading = Some(heading.to_owned());
    }
}

/// What Ovid can do for a writer who has forgotten where that is. Nothing that
/// takes a piece away: Return does the first of these when nothing else is found.
fn commands() -> Vec<(String, Rc<dyn Action>)> {
    vec![
        (t!("menu.new").into(), Rc::new(New)),
        (t!("menu.open").into(), Rc::new(Open)),
        (t!("menu.rename").into(), Rc::new(Rename)),
        (t!("menu.move").into(), Rc::new(MoveToFolder)),
        (t!("menu.versions").into(), Rc::new(EarlierVersions)),
        (t!("menu.find_in_piece").into(), Rc::new(FindInPiece)),
        (t!("menu.focus").into(), Rc::new(Focus)),
        (t!("menu.shelves").into(), Rc::new(FoldersAndTags)),
        (t!("find.light").into(), Rc::new(Light)),
        (t!("find.dark").into(), Rc::new(Dark)),
        (t!("menu.bigger").into(), Rc::new(Bigger)),
        (t!("menu.smaller").into(), Rc::new(Smaller)),
    ]
}

/// The keys that do `action` too, as the menus show them.
fn keys(action: &dyn Action, cx: &gpui::App) -> String {
    let (keymap, os) = (cx.key_bindings(), cx.platform_info().os);
    let keymap = keymap.borrow();
    let binding = keymap.bindings_for_action(action).next();
    let keys = binding.map_or(&[][..], |binding| binding.keystrokes());
    let keys: String = keys.iter().map(|key| key.display(os).to_string()).collect();
    // As the Mac's menus write it.
    keys.replace('^', "⌃")
}

/// Have `panel` do something for a key before `field` in it does. As on the page,
/// nothing happens in the middle of a word.
pub(crate) fn on<A: Action, V: 'static>(
    panel: Div,
    field: &Entity<InputState>,
    cx: &mut Context<V>,
    run: fn(&mut V, &mut Context<V>),
) -> Div {
    let field = field.clone();
    panel.capture_action(cx.listener(move |this, _: &A, _, cx| {
        cx.stop_propagation();
        if !field.read(cx).is_composing() {
            run(this, cx);
        }
    }))
}

impl Render for Find {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window, cx);
        let rows = (0..).zip(&self.rows);
        let rows: Vec<_> = rows.map(|(n, row)| self.row(n, row, theme, cx)).collect();
        let field = Input::new(&self.field)
            .appearance(false)
            .px(px(22.))
            .text_size(px(19.))
            .line_height(px(28.))
            .text_color(theme.ink);
        let panel = div()
            .occlude()
            .w_full()
            .max_w(px(640.))
            .max_h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(12.))
            .bg(theme.sheet)
            .shadow(vec![BoxShadow {
                color: rgba(0x0d141847).into(),
                offset: point(px(0.), px(24.)),
                blur_radius: px(64.),
                spread_radius: px(0.),
                inset: false,
            }])
            .child(
                div()
                    .flex_none()
                    .h(px(60.))
                    .flex()
                    .items_center()
                    .child(field),
            )
            .child(
                div()
                    .id("found")
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(px(8.))
                    .pt(px(6.))
                    .pb(px(10.))
                    .border_t_1()
                    .border_color(theme.line)
                    .children(rows),
            );
        let field = &self.field;
        let panel = on::<MoveUp, _>(panel, field, cx, |this, cx| {
            this.pick(this.picked.saturating_sub(1), cx);
        });
        let panel = on::<MoveDown, _>(panel, field, cx, |this, cx| this.pick(this.picked + 1, cx));
        let panel = on::<Enter, _>(panel, field, cx, |this, cx| this.choose(this.picked, cx));
        let panel = on::<Escape, _>(panel, field, cx, |_, cx| cx.emit(Done(None)));
        div()
            .id("find")
            .debug_selector(|| "find".into())
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x0d141847))
            .pt(px(92.))
            .pb(px(40.))
            .px(px(16.))
            .flex()
            .flex_col()
            .items_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(Done(None))),
            )
            .child(panel)
    }
}
