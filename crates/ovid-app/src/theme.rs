//! Porcelain: the colours of the design, light and dark.

use crate::settings::Settings;
use gpui::{
    App, BoxShadow, Div, FontFallbacks, Hsla, InteractiveElement as _, MouseButton,
    ParentElement as _, Pixels, Point, Styled as _, Window, WindowAppearance, black, div, font,
    point, px, rgb, rgba,
};
use gpui_kit::component::input::CursorBlink;
use ovid_editor::Colors;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// Around the page, behind the list.
    pub window: Hsla,
    /// The page itself.
    pub sheet: Hsla,
    pub ink: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    /// Under the pointer, on the sheet.
    pub pick: Hsla,
    /// Under the pointer, beside the sheet.
    pub hover: Hsla,
    /// Behind the folders and tags. There, the chosen one or one under the
    /// pointer, and buttons under the pointer beside the sheet.
    pub side: Hsla,
    pub side_pick: Hsla,
    /// The piece that is on the page, in the list.
    pub chosen: Hsla,
    /// A button that stands out, and what it says.
    pub button: Hsla,
    pub on_button: Hsla,
    /// Around a button that doesn't.
    pub outline: Hsla,
    /// Around the page and the chosen piece, and how dark their shadows are.
    pub ring: Hsla,
    pub shadow: f32,
    /// The same for what is in front of the page.
    pub deep_shadow: f32,
    pub line: Hsla,
    pub link: Hsla,
    pub page: Colors,
}

impl Theme {
    pub fn light() -> Self {
        Self {
            window: rgb(0xf7f8f8).into(),
            sheet: rgb(0xffffff).into(),
            ink: rgb(0x17191a).into(),
            muted: rgb(0x5d6467).into(),
            faint: rgb(0x6b7275).into(),
            pick: rgb(0xf2f4f4).into(),
            hover: rgb(0xedefef).into(),
            side: rgb(0xf0f2f2).into(),
            side_pick: rgb(0xe2e6e6).into(),
            chosen: rgb(0xffffff).into(),
            button: rgb(0x17191a).into(),
            on_button: rgb(0xffffff).into(),
            outline: rgb(0xd8dbdc).into(),
            ring: rgba(0x17191a10).into(),
            shadow: 0.05,
            deep_shadow: 0.14,
            line: rgb(0xeaecec).into(),
            link: rgb(0x1b6a88).into(),
            page: Colors::light(),
        }
    }

    pub fn dark() -> Self {
        Self {
            window: rgb(0x141617).into(),
            sheet: rgb(0x191b1c).into(),
            ink: rgb(0xecedee).into(),
            muted: rgb(0xa5aaad).into(),
            faint: rgb(0x8c9295).into(),
            pick: rgb(0x232627).into(),
            hover: rgb(0x1e2021).into(),
            side: rgb(0x0f1011).into(),
            side_pick: rgb(0x24282a).into(),
            chosen: rgb(0x242728).into(),
            button: rgb(0xecedee).into(),
            on_button: rgb(0x111213).into(),
            outline: rgb(0x33373a).into(),
            ring: rgba(0xffffff0d).into(),
            shadow: 0.0,
            deep_shadow: 0.5,
            line: rgb(0x292c2e).into(),
            link: rgb(0xa9d3e1).into(),
            page: Colors::dark(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Appearance {
    #[default]
    MatchMac,
    Light,
    Dark,
}

impl Theme {
    /// The one the writer has chosen for `window`.
    pub fn of(window: &Window, cx: &App) -> Self {
        let dark = match cx.global::<Settings>().appearance {
            Appearance::MatchMac => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
            Appearance::Light => false,
            Appearance::Dark => true,
        };
        if dark { Self::dark() } else { Self::light() }
    }

    /// The bottom of a window, with the font of everything but the page.
    pub fn base(&self) -> Div {
        let mut ui = font("Inter");
        ui.fallbacks = Some(FontFallbacks::from_fonts(vec!["PingFang SC".into()]));
        div()
            .size_full()
            .bg(self.sheet)
            .text_color(self.ink)
            .font(ui)
            .text_size(px(13.))
            .line_height(px(20.))
    }

    /// Have GPUI Kit's menus and text fields look like Ovid's. The caret stops
    /// blinking after a while, as on the page.
    pub fn lend_to_kit(&self, cx: &mut App) {
        gpui_kit::component::Theme::update(cx, |kit| {
            kit.foreground = self.ink;
            kit.muted_foreground = self.faint;
            kit.caret = self.page.link;
            kit.selection = self.page.selection;
            kit.popover = self.sheet;
            kit.popover_foreground = self.ink;
            kit.border = self.line;
            kit.accent = self.pick;
            kit.accent_foreground = self.ink;
            kit.radius = px(12.);
            kit.cursor_blink = CursorBlink::default().with_idle_timeout(Duration::from_secs(20));
        });
    }

    /// `page` as a sheet beside a list.
    pub fn beside(&self, page: Div) -> Div {
        let page = page.rounded(CORNER).shadow(self.raised(6.));
        div().flex_1().min_w_0().p(px(8.)).pl_0().child(page)
    }

    /// A line around something, and a shadow this deep below it.
    pub fn raised(&self, by: f32) -> Vec<BoxShadow> {
        vec![
            shadow(0., 0., 1., self.ring),
            shadow(by, 4.5 * by, 0., black().opacity(self.shadow)),
        ]
    }

    /// The same for what is in front of the page.
    pub fn floating(&self) -> Vec<BoxShadow> {
        vec![
            shadow(0., 0., 1., self.ring),
            shadow(18., 48., 0., black().opacity(self.deep_shadow)),
        ]
    }
}

fn shadow(y: f32, blur: f32, spread: f32, color: Hsla) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset: false,
    }
}

/// How round the corners of the page are, beside the list.
pub const CORNER: Pixels = px(10.);

/// The top of a window or a part of one, by which it can be moved.
pub fn title_bar() -> Div {
    div()
        .flex_none()
        .h(px(48.))
        .flex()
        .items_center()
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        })
}

/// Where the Mac's three buttons are, and how far they reach into a title bar.
pub const MAC_BUTTONS_AT: Point<Pixels> = point(px(20.), px(18.));
pub const MAC_BUTTONS: f32 = 92.;
