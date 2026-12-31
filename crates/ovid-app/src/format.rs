//! The buttons at words that are selected.

use crate::theme::Theme;
use gpui::{
    Action, AvailableSpace, Div, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Stateful, StatefulInteractiveElement as _, Styled as _, canvas, div, point,
    px, size,
};
use ovid_editor::{Editor, PageStyle, actions};
use rust_i18n::t;

/// Between the bar and the words.
const GAP: f32 = 4.;
/// Between the bar and the sides of the page, at least.
const EDGE: f32 = 8.;
/// From the left edge of the bar to what the first button says.
const INSET: f32 = 16.;

/// The buttons, below the words or, without room there, above them. When all
/// that is in view is selected they would only be in the way.
pub fn buttons_at_words(editor: Entity<Editor>, theme: Theme) -> impl IntoElement {
    // Only once the page is laid out is it known where the words are.
    let place = canvas(
        move |area, window, cx| {
            let [first, last] = editor.update(cx, |e, _| e.selected_words(window))?;
            let mut bar = bar(theme).into_any_element();
            let any = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
            let size = bar.layout_as_root(any, window, cx);
            let below = last.bottom() + px(GAP);
            let above = first.top() - px(GAP) - size.height;
            let (words, y) = if below + size.height <= area.bottom() {
                (last, below)
            } else if above >= area.top() {
                (first, above)
            } else {
                return None;
            };
            let x = (words.left() - px(INSET)).min(area.right() - size.width - px(EDGE));
            bar.prepaint_at(point(x.max(area.left() + px(EDGE)), y), window, cx);
            Some(bar)
        },
        |_, bar, window, cx| {
            if let Some(mut bar) = bar {
                bar.paint(window, cx);
            }
        },
    );
    place.absolute().inset_0()
}

fn bar(theme: Theme) -> Div {
    // A button has the name its text has in `locales`.
    let button = |name: &'static str, action: &dyn Action| -> Stateful<Div> {
        let action = action.boxed_clone();
        div()
            .id(name)
            .debug_selector(|| name.into())
            .h(px(32.))
            .px(px(12.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .hover(|d| d.bg(theme.on_button.opacity(0.15)))
            .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
            .child(t!(format!("format.{name}")).into_owned())
    };
    div()
        .occlude()
        .p(px(4.))
        .rounded(px(11.))
        .bg(theme.button)
        .text_color(theme.on_button)
        .text_size(px(14.))
        .line_height(px(20.))
        .shadow(theme.raised(6.))
        .flex()
        .gap(px(2.))
        .child(button("bold", &actions::Bold).font_weight(FontWeight::SEMIBOLD))
        // The font of the other buttons has no italic.
        .child(
            button("italic", &actions::Italic)
                .font_family(PageStyle::default().fonts.latin)
                .italic(),
        )
        .child(button("link", &actions::Link))
        .child(button("heading", &actions::Heading))
        .child(button("quote", &actions::Quote))
}
