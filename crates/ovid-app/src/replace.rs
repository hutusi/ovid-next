//! The panel that finds words in a piece, and puts others in their place.

use crate::theme::Theme;
use gpui::{
    Action, App, AppContext as _, Context, Div, Entity, EntityInputHandler as _, EventEmitter,
    Focusable as _, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    Stateful, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px, svg,
};
use gpui_kit::component::input::{
    self, Enter, Escape, IndentInline, Input, InputEvent, InputState, OutdentInline,
};
use ovid_editor::{Editor, actions};
use rust_i18n::t;

gpui::actions!(replace, [Leave]);

/// The writer is done with it.
pub struct Done;

impl EventEmitter<Done> for Replace {}

pub struct Replace {
    editor: Entity<Editor>,
    words: Entity<InputState>,
    with: Entity<InputState>,
    /// What is looked for.
    typed: SharedString,
    /// The page's revision when words were replaced, if nothing was typed here since.
    /// While the page is still at that, it is what Undo is for.
    replaced: Option<u64>,
    _subscriptions: Vec<Subscription>,
}

impl Replace {
    pub fn new(editor: Entity<Editor>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Theme::of(window, cx).lend_to_kit(cx);
        let words = cx.new(|cx| InputState::new(window, cx).placeholder(t!("replace.what")));
        let with = cx.new(|cx| InputState::new(window, cx).placeholder(t!("replace.with")));
        let mut subscriptions = vec![
            cx.observe(&editor, |_, _, cx| cx.notify()),
            cx.observe_in(&words, window, |this, _, window, cx| this.look(window, cx)),
            // A click elsewhere ends a word while the window is drawn, and then
            // nobody is told of the change itself.
            cx.subscribe_in(&words, window, |this, _, event, window, cx| {
                if let InputEvent::Blur = event {
                    this.look(window, cx);
                }
            }),
            cx.subscribe(&with, |this, _, event, _| {
                if let InputEvent::Change = event {
                    this.replaced = None;
                }
            }),
        ];
        for field in [&words, &with] {
            let focus = field.focus_handle(cx);
            // The input method goes on here, so what it is showing on the page stays
            // as it is.
            subscriptions.push(cx.on_focus(&focus, window, |this, window, cx| {
                this.editor.update(cx, |e, cx| e.unmark_text(window, cx));
            }));
        }
        Self {
            editor,
            words,
            with,
            typed: SharedString::default(),
            replaced: None,
            _subscriptions: subscriptions,
        }
    }

    /// What is looked for, and what is to take its place.
    pub fn fields(&self) -> [&Entity<InputState>; 2] {
        [&self.words, &self.with]
    }

    pub fn is_composing(&self, cx: &App) -> bool {
        let mut fields = self.fields().into_iter();
        fields.any(|field| field.read(cx).is_composing())
    }

    /// Have the writer say what to look for: what is selected on the page, if that
    /// is on one line, or what they type now.
    pub fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.editor.update(cx, |e, _| e.words_to_find());
        self.words.update(cx, |field, cx| {
            if let Some(words) = selected {
                field.set_value(words, window, cx);
            }
            field.focus(window, cx);
            field.select_all(window, cx);
        });
        self.look(window, cx);
    }

    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.words.read(cx);
        // What an input method shows isn't text yet, and may never be.
        if field.is_composing() || field.value() == self.typed {
            return;
        }
        self.typed = field.value();
        self.replaced = None;
        // A click on the page ends the word too, and the caret stays there.
        let is_typing = field.focus_handle(cx).is_focused(window);
        self.editor.update(cx, |e, cx| {
            e.look_for(Some(&self.typed), cx);
            if is_typing {
                e.go_to_found(cx);
            }
        });
    }

    pub fn next(&mut self, cx: &mut Context<Self>) {
        self.editor.update(cx, Editor::go_to_next);
    }

    pub fn previous(&mut self, cx: &mut Context<Self>) {
        self.editor.update(cx, Editor::go_to_previous);
    }

    fn replace(&mut self, cx: &mut Context<Self>) {
        self.replace_with(Editor::replace_found, cx);
    }

    fn replace_all(&mut self, cx: &mut Context<Self>) {
        self.replace_with(Editor::replace_all_found, cx);
    }

    fn replace_with(
        &mut self,
        replace: fn(&mut Editor, &str, &mut Context<Editor>) -> bool,
        cx: &mut Context<Self>,
    ) {
        let with = self.with.read(cx).value();
        if self.editor.update(cx, |e, cx| replace(e, &with, cx)) {
            self.replaced = Some(self.editor.read(cx).revision());
        }
    }

    fn enter(&mut self, enter: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if self.with.focus_handle(cx).is_focused(window) {
            self.replace(cx);
        } else if enter.shift {
            self.previous(cx);
        } else {
            self.next(cx);
        }
    }

    fn go_to_other_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_first = self.words.focus_handle(cx).is_focused(window);
        let other = if is_first { &self.with } else { &self.words };
        other.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
    }

    /// Take back what was replaced, on the page. Otherwise it is about what was
    /// typed here.
    fn undo<A: Action>(&mut self, _: &A, window: &mut Window, cx: &mut Context<Self>) {
        let replaced = self.replaced == Some(self.editor.read(cx).revision());
        if replaced && !self.is_composing(cx) {
            cx.stop_propagation();
            window.focus(&self.editor.focus_handle(cx), cx);
            window.dispatch_action(Box::new(actions::Undo), cx);
        }
    }

    // How it looks.

    /// Do something for a key before the fields do. As on the page, nothing happens
    /// in the middle of a word.
    fn on<A: Action>(
        panel: Div,
        cx: &mut Context<Self>,
        run: fn(&mut Self, &A, &mut Window, &mut Context<Self>),
    ) -> Div {
        panel.capture_action(cx.listener(move |this, action, window, cx| {
            cx.stop_propagation();
            if !this.is_composing(cx) {
                run(this, action, window, cx);
            }
        }))
    }

    /// The same for a click.
    fn button(
        name: &'static str,
        theme: Theme,
        cx: &mut Context<Self>,
        run: fn(&mut Self, &mut Context<Self>),
    ) -> Stateful<Div> {
        div()
            .id(name)
            .debug_selector(|| name.into())
            .flex_none()
            .rounded(px(7.))
            .text_color(theme.muted)
            .hover(|d| d.bg(theme.pick))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.is_composing(cx) {
                    run(this, cx);
                }
            }))
    }

    /// Which one is selected, and how many there are.
    fn says(&self, cx: &App) -> Option<String> {
        let says = match self.editor.read(cx).count_found() {
            _ if self.typed.is_empty() => return None,
            (_, 0) => t!("replace.none"),
            (None, all) => t!("replace.found", all = all),
            (Some(n), all) => t!("replace.at", n = n, all = all),
        };
        Some(says.into_owned())
    }
}

impl Render for Replace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window, cx);
        let field = |state: &Entity<InputState>| {
            let field = Input::new(state)
                .appearance(false)
                .h(px(34.))
                .px(px(12.))
                .rounded(px(8.))
                .bg(theme.pick)
                .text_size(px(14.))
                .text_color(theme.ink);
            div().flex_1().min_w_0().child(field)
        };
        let icon =
            |svg_data: &'static [u8]| svg().data(svg_data).size(px(12.)).text_color(theme.muted);
        let row = || div().flex().items_center().gap(px(4.));
        let find = row()
            .child(field(&self.words))
            .children(self.says(cx).map(|says| {
                div()
                    .flex_none()
                    .px(px(8.))
                    .text_color(theme.muted)
                    .child(says)
            }))
            .child(
                Self::button("find_previous", theme, cx, Self::previous)
                    .p(px(9.))
                    .child(icon(include_bytes!("../../../assets/images/up.svg"))),
            )
            .child(
                Self::button("find_next", theme, cx, Self::next)
                    .p(px(9.))
                    .child(icon(include_bytes!("../../../assets/images/open.svg"))),
            )
            .child(
                Self::button("leave_replace", theme, cx, |_, cx| cx.emit(Done))
                    .p(px(9.))
                    .child(icon(include_bytes!("../../../assets/images/close.svg"))),
            );
        let mut words = |name, run| Self::button(name, theme, cx, run).px(px(10.)).py(px(7.));
        let replace = row()
            .mt(px(6.))
            .child(field(&self.with))
            .child(words("replace_one", Self::replace).child(t!("replace.one").into_owned()))
            .child(words("replace_all", Self::replace_all).child(t!("replace.all").into_owned()));
        let panel = div()
            .debug_selector(|| "replace_panel".into())
            .occlude()
            .w(px(344.))
            .p(px(8.))
            .rounded(px(12.))
            .bg(theme.sheet)
            .shadow(theme.floating())
            .child(find)
            .child(replace)
            .capture_action(cx.listener(Self::undo::<input::Undo>))
            .on_action(cx.listener(Self::undo::<actions::Undo>));
        let panel = Self::on(panel, cx, Self::enter);
        let panel = Self::on(panel, cx, |_, _: &Escape, _, cx| cx.emit(Done));
        let panel = Self::on(panel, cx, |this, _: &IndentInline, window, cx| {
            this.go_to_other_field(window, cx);
        });
        Self::on(panel, cx, |this, _: &OutdentInline, window, cx| {
            this.go_to_other_field(window, cx);
        })
    }
}
