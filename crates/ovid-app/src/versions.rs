//! Earlier versions of a piece: a list of them, and what has changed since the one
//! that is chosen.

use crate::library::{LIST, say_date, say_day};
use crate::piece::{length, page_style, say_length};
use crate::settings::Settings;
use crate::theme::{MAC_BUTTONS, Theme, title_bar};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, Div, Entity, EventEmitter, FocusHandle, Focusable as _,
    FontWeight, Global, InteractiveElement as _, IntoElement, ListAlignment, ListState,
    MouseButton, ParentElement as _, Render, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, list, px, svg,
};
use jiff::civil::Date;
use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};
use ovid_editor::{Comparison, Editor};
use ovid_library::versions::{Earlier, Versions};
use ovid_markdown::count::count;
use ovid_text::Buffer;
use rust_i18n::t;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

gpui::actions!(versions, [Newer, Older, Leave]);

/// The width that a window needs to show the list too.
const ROOM: f32 = 640.;

/// Where Ovid keeps them.
pub struct Store(pub Versions);

impl Global for Store {}

/// Go on without a version that couldn't be kept: what is being written matters more.
pub(crate) fn tell(kept: io::Result<()>) {
    if let Err(e) = kept {
        eprintln!("ovid: couldn’t keep an earlier version: {e}");
    }
}

/// The writer is through, and wants this back, if anything.
pub struct Done(pub Option<Vec<u8>>);

impl EventEmitter<Done> for VersionsView {}

pub struct VersionsView {
    /// What the piece is called, and what it says now.
    name: SharedString,
    now: Arc<str>,
    earlier: Vec<Earlier>,
    /// How long those are, as far as that is known.
    lengths: Vec<String>,
    /// The first row is the piece as it is now, and the others are the earlier ones.
    chosen: usize,
    /// What the file of the chosen one holds, once it is read.
    held: Option<Vec<u8>>,
    /// How much has changed since then.
    changes: String,
    page: Entity<Editor>,
    list: ListState,
    focus: FocusHandle,
    _reading: Task<()>,
    _measuring: Task<()>,
    _subscriptions: [Subscription; 2],
}

impl VersionsView {
    pub fn new(
        name: SharedString,
        now: String,
        earlier: Vec<Earlier>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let page =
            cx.new(|cx| Editor::comparing(Comparison::default(), page_style(window, cx), cx));
        let mut this = Self {
            name,
            now: now.into(),
            lengths: vec![],
            chosen: 0,
            held: None,
            changes: String::new(),
            page,
            list: ListState::new(earlier.len() + 1, ListAlignment::Top, px(300.)),
            focus: cx.focus_handle(),
            _reading: Task::ready(()),
            _measuring: Self::measure(&earlier, cx),
            _subscriptions: [
                cx.observe_window_appearance(window, Self::restyle),
                cx.observe_global_in::<Settings>(window, Self::restyle),
            ],
            earlier,
        };
        window.focus(&this.focus, cx);
        this.choose(this.earlier.len().min(1), window, cx);
        this
    }

    fn restyle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let style = page_style(window, cx);
        self.page.update(cx, |page, cx| page.set_style(style, cx));
        cx.notify();
    }

    /// Find out how long the versions are, one after the other.
    fn measure(earlier: &[Earlier], cx: &Context<Self>) -> Task<()> {
        let files: Vec<_> = earlier.iter().map(|version| version.file.clone()).collect();
        cx.spawn(async move |this, cx| {
            for file in files {
                let says = cx.background_spawn(async move {
                    let (_, text) = read(&file)?;
                    Some(say_length(length(&text)))
                });
                let says = says.await.unwrap_or_default();
                let add = |this: &mut Self, cx: &mut Context<Self>| {
                    this.lengths.push(says);
                    cx.notify();
                };
                if this.update(cx, add).is_err() {
                    return;
                }
            }
        })
    }

    /// Show what has changed since the version in that row.
    fn choose(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = row;
        self.held = None;
        self.changes.clear();
        self.list.scroll_to_reveal_item(row);
        let version = row.checked_sub(1).and_then(|n| self.earlier.get(n));
        let (file, now) = (
            version.map(|version| version.file.clone()),
            self.now.clone(),
        );
        let compared = cx.background_spawn(async move { compare(file.as_deref(), &now) });
        self._reading = cx.spawn_in(window, async move |this, cx| {
            let (held, compared, changes) = compared.await;
            let _ = this.update_in(cx, |this, window, cx| {
                // After a click on the text, the keys went to a page that is gone now.
                if this.page.focus_handle(cx).is_focused(window) {
                    window.focus(&this.focus, cx);
                }
                let style = page_style(window, cx);
                this.page = cx.new(|cx| Editor::comparing(compared, style, cx));
                (this.held, this.changes) = (held, changes);
                cx.notify();
            });
        });
        cx.notify();
    }

    fn step(&mut self, to: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = to.filter(|row| *row <= self.earlier.len()) {
            self.choose(row, window, cx);
        }
    }

    // How it looks.

    fn back(&self, theme: Theme, cx: &Context<Self>) -> Stateful<Div> {
        let arrow = include_bytes!("../../../assets/images/back.svg");
        let arrow = svg().data(arrow).size(px(12.)).text_color(theme.muted);
        div()
            .id("back")
            .debug_selector(|| "back".into())
            .min_w_0()
            .px(px(12.))
            .py(px(5.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .text_color(theme.muted)
            .hover(|d| d.bg(theme.hover))
            // In a title bar, this part doesn't move the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Done(None))))
            .child(arrow.flex_none())
            .child(div().min_w_0().truncate().child(self.name.clone()))
    }

    fn row(&self, n: usize, theme: Theme, cx: &Context<Self>) -> AnyElement {
        let version = n.checked_sub(1).and_then(|n| self.earlier.get(n));
        let (when, about) = match version {
            None => (t!("versions.now").into_owned(), ""),
            Some(version) if n == self.chosen => (say_when(version.when), &*self.changes),
            Some(version) => {
                let length = self.lengths.get(n - 1);
                (say_when(version.when), length.map_or("", |length| length))
            }
        };
        let row = div()
            .id(n)
            .debug_selector(|| format!("version {n}"))
            .px(px(13.))
            .py(px(10.))
            .rounded(px(10.))
            .map(|d| match n == self.chosen {
                true => d.bg(theme.chosen).shadow(theme.raised(1.)),
                false => d.hover(|d| d.bg(theme.hover)),
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                window.focus(&this.focus, cx);
                this.choose(n, window, cx);
            }))
            .child(
                div()
                    .text_size(px(14.))
                    .line_height(px(21.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(when),
            )
            .when(version.is_some(), |d| {
                // The row is as high before that is known.
                let about = div().min_h(px(20.)).child(about.to_owned());
                d.child(about.text_color(theme.muted))
            });
        div().px(px(1.)).pb(px(2.)).child(row).into_any_element()
    }

    fn column(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = list(
            self.list.clone(),
            cx.processor(move |this, n, _, cx| this.row(n, theme, cx)),
        );
        div()
            .flex_none()
            .w(px(LIST))
            .px(px(10.))
            .pb(px(12.))
            .flex()
            .flex_col()
            .child(title_bar())
            .child(div().flex().child(self.back(theme, cx)))
            .child(
                div()
                    .mx(px(12.))
                    .mt(px(2.))
                    .mb(px(10.))
                    .text_size(px(18.))
                    .line_height(px(28.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t!("versions.title").into_owned()),
            )
            .child(rows.flex_1().min_h_0())
            .child(
                div()
                    .mx(px(12.))
                    .mt(px(12.))
                    .text_color(theme.muted)
                    .child(t!("versions.note").into_owned()),
            )
    }

    fn header(&self, beside_list: bool, theme: Theme, cx: &Context<Self>) -> impl IntoElement {
        let version = self.chosen.checked_sub(1).and_then(|n| self.earlier.get(n));
        let says = match (version, beside_list) {
            (None, true) => String::new(),
            (Some(v), true) => t!("versions.between", when = say_since(v.when)).into_owned(),
            // There is less room, and nothing else that says which one it is.
            (None, false) => t!("versions.now").into_owned(),
            (Some(v), false) => say_when(v.when),
        };
        let go_back = div()
            .id("go_back")
            .debug_selector(|| "go_back".into())
            .flex_none()
            .px(px(13.))
            .py(px(4.))
            .rounded(px(7.))
            .border_1()
            .border_color(theme.outline)
            .font_weight(FontWeight::MEDIUM)
            .hover(|d| d.bg(theme.pick))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(held) = this.held.take() {
                    cx.emit(Done(Some(held)));
                }
            }))
            .child(t!("versions.go_back").into_owned());
        title_bar()
            .pl(px(if beside_list { 20. } else { MAC_BUTTONS }))
            .pr(px(12.))
            .gap(px(12.))
            .when(!beside_list, |d| d.child(self.back(theme, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.muted)
                    .child(says),
            )
            .when(self.held.is_some(), |d| d.child(go_back))
    }
}

/// What `file` holds, and as text, if a page can show it.
fn read(file: &Path) -> Option<(Vec<u8>, String)> {
    let held = std::fs::read(file).ok()?;
    let text = Buffer::open(&held).ok()?.text();
    Some((held, text))
}

/// What the version in `file` holds, what has changed since then, and how to say it.
/// Without a file it is the piece as it is now.
fn compare(file: Option<&Path>, now: &str) -> (Option<Vec<u8>>, Comparison, String) {
    let (held, then) = match file.map(read) {
        None => (None, now.to_owned()),
        Some(Some((held, then))) => (Some(held), then),
        Some(None) => {
            let says = t!("versions.unreadable").into_owned();
            return (None, Comparison::default(), says);
        }
    };
    let compared = Comparison::of(&then, now);
    let changes = say_changes(&compared);
    (held, compared, changes)
}

fn say_changes(compared: &Comparison) -> String {
    let words = |ranges: &[_]| {
        let words = ranges
            .iter()
            .filter_map(|range| compared.text.get(Clone::clone(range)));
        words.map(|words: &str| count(words).total()).sum::<usize>()
    };
    match (words(&compared.added), words(&compared.removed)) {
        (0, 0) => t!("versions.no_changes").into_owned(),
        (added, removed) => t!("versions.changes", added = added, removed = removed).into_owned(),
    }
}

/// When a version is from, for the list.
fn say_when(when: SystemTime) -> String {
    say(when, |time, day, today| {
        let day = say_day(day, today);
        t!("versions.at", day = day, time = time).into_owned()
    })
}

/// The same within a sentence.
fn say_since(when: SystemTime) -> String {
    say(when, |time, day, today| match day == today {
        true => time,
        false => {
            let day = say_date(day, today);
            t!("versions.at", day = day, time = time).into_owned()
        }
    })
}

fn say(when: SystemTime, how: impl Fn(String, Date, Date) -> String) -> String {
    let Ok(when) = Timestamp::try_from(when) else {
        return String::new();
    };
    let when = when.to_zoned_datetime(TimeZone::system());
    let time = when.strftime("%H:%M").to_string();
    how(time, when.date(), ZonedDateTime::now().date())
}

impl Render for VersionsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window, cx);
        let shows_list = window.viewport_size().width > px(ROOM);
        let page = theme
            .base()
            .flex()
            .flex_col()
            .child(self.header(shows_list, theme, cx))
            .child(div().flex_1().min_h_0().child(self.page.clone()));
        theme
            .base()
            .bg(theme.window)
            .key_context("Versions")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Newer, window, cx| {
                this.step(this.chosen.checked_sub(1), window, cx);
            }))
            .on_action(cx.listener(|this, _: &Older, window, cx| {
                this.step(Some(this.chosen + 1), window, cx);
            }))
            .on_action(cx.listener(|_, _: &Leave, _, cx| cx.emit(Done(None))))
            .flex()
            .map(|d| match shows_list {
                true => d.child(self.column(theme, cx)).child(theme.beside(page)),
                false => d.child(page),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Another app may have written it in an old encoding, or it is gone since.
    #[test]
    fn a_version_that_cant_be_shown_isnt_said_to_be_the_same() {
        let folder = tempfile::TempDir::new().unwrap();
        let file = folder.path().join("a.md");
        for text in [Some("昨天".as_bytes()), Some(&[0xD7, 0xF2]), None] {
            match text {
                Some(text) => std::fs::write(&file, text).unwrap(),
                None => std::fs::remove_file(&file).unwrap(),
            }
            let (held, compared, changes) = compare(Some(&file), "今天");
            let can_be_shown = held.is_some();
            assert_eq!(can_be_shown, text == Some("昨天".as_bytes()));
            assert_eq!(can_be_shown, compared.text.contains("今天"));
            assert_eq!(can_be_shown, changes == "2 added and 2 removed since then");
            assert_ne!(changes, "No words changed since then");
        }
        assert_eq!(compare(None, "今天").1.text, "今天");
    }
}
