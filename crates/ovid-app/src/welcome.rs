//! The first window ever: it asks where the writer's pieces are to be.

use crate::settings::Settings;
use crate::theme::{Theme, title_bar};
use crate::windows::{choose_folder, use_folder};
use gpui::{
    App, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px, svg,
};
use rust_i18n::t;
use std::path::PathBuf;

pub struct WelcomeView {
    /// Why there is no folder, if there should be one.
    trouble: Option<SharedString>,
}

impl WelcomeView {
    pub fn new(missing: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_global::<Settings>(|_, cx| cx.notify()).detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        let missing = missing.map(|folder| {
            let folder = folder.to_string_lossy();
            t!("welcome.missing", folder = folder).into_owned().into()
        });
        Self { trouble: missing }
    }

    /// Make a folder in Documents, or use the one that is there.
    fn start_fresh(&mut self, cx: &mut Context<Self>) {
        let home = std::env::home_dir().unwrap_or_default();
        let folder = home.join("Documents/Writing");
        match std::fs::create_dir_all(&folder) {
            Ok(()) => use_folder(folder, cx),
            Err(e) => {
                self.trouble = Some(t!("welcome.failed", why = e).into_owned().into());
                cx.notify();
            }
        }
    }
}

/// One of the ways to begin: what it is, and a button for it.
fn way(
    name: &'static str,
    stands_out: bool,
    theme: Theme,
) -> (gpui::Div, gpui::Stateful<gpui::Div>) {
    let says = div()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_size(px(15.))
                .line_height(px(22.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(t!(format!("welcome.{name}")).into_owned()),
        )
        .child(
            div()
                .mt(px(2.))
                .text_size(px(14.))
                .line_height(px(21.))
                .text_color(theme.muted)
                .child(t!(format!("welcome.{name}_what")).into_owned()),
        );
    let button = div()
        .id(name)
        .debug_selector(|| name.into())
        .flex_none()
        .px(px(16.))
        .py(px(8.))
        .rounded(px(8.))
        .border_1()
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .child(t!(format!("welcome.{name}_do")).into_owned());
    let button = match stands_out {
        true => button
            .bg(theme.button)
            .border_color(theme.button)
            .text_color(theme.on_button),
        false => button
            .border_color(theme.outline)
            .hover(|d| d.bg(theme.pick)),
    };
    (says, button)
}

impl Render for WelcomeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window, cx);
        let row = |(says, button)| {
            div()
                .flex()
                .items_center()
                .gap(px(24.))
                .py(px(18.))
                .border_t_1()
                .border_color(theme.line)
                .child(says)
                .child(button)
        };
        let (says, button) = way("fresh", true, theme);
        let fresh = button.on_click(cx.listener(|this, _, _, cx| this.start_fresh(cx)));
        let fresh = row((says, fresh));
        let (says, button) = way("folder", false, theme);
        let folder = row((
            says,
            button.on_click(|_, _, cx: &mut App| choose_folder(cx)),
        ));
        let question = t!("welcome.where").into_owned();
        // A fallback has to be a font of the Mac's own.
        let serif = match question.is_ascii() {
            true => "Source Serif 4",
            false => "Noto Serif SC",
        };
        let words = div()
            .w(px(500.))
            .min_w_0()
            .child(
                div()
                    .font_family(serif)
                    .text_size(px(40.))
                    .line_height(px(50.))
                    .font_weight(FontWeight::BOLD)
                    .child(question),
            )
            .child(
                div()
                    .mt(px(12.))
                    .mb(px(32.))
                    .text_size(px(15.))
                    .line_height(px(24.))
                    .text_color(theme.muted)
                    .child(t!("welcome.files").into_owned()),
            )
            .child(fresh)
            .child(folder)
            .children(
                self.trouble
                    .clone()
                    .map(|trouble| div().text_color(theme.link).child(trouble)),
            );
        let picture = svg()
            .data(include_bytes!("../../../assets/images/ovid.svg"))
            .flex_none()
            .w(px(300.))
            .h(px(288.))
            .text_color(theme.ink);
        theme.base().flex().flex_col().child(title_bar()).child(
            div()
                .id("welcome")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(48.))
                .pb(px(56.))
                .flex()
                .flex_wrap()
                .items_center()
                .content_center()
                .justify_center()
                .gap_x(px(96.))
                .gap_y(px(48.))
                .child(picture)
                .child(words),
        )
    }
}
