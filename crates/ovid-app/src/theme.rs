//! Porcelain: the colours of the design, light and dark.

use crate::settings::Settings;
use gpui::{App, Hsla, Window, WindowAppearance, rgb};
use ovid_editor::Colors;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// The page itself.
    pub sheet: Hsla,
    pub ink: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    /// Under the pointer, on the sheet.
    pub pick: Hsla,
    pub line: Hsla,
    pub link: Hsla,
    pub page: Colors,
}

impl Theme {
    pub fn light() -> Self {
        Self {
            sheet: rgb(0xffffff).into(),
            ink: rgb(0x17191a).into(),
            muted: rgb(0x5d6467).into(),
            faint: rgb(0x6b7275).into(),
            pick: rgb(0xf2f4f4).into(),
            line: rgb(0xeaecec).into(),
            link: rgb(0x1b6a88).into(),
            page: Colors::light(),
        }
    }

    pub fn dark() -> Self {
        Self {
            sheet: rgb(0x191b1c).into(),
            ink: rgb(0xecedee).into(),
            muted: rgb(0xa5aaad).into(),
            faint: rgb(0x8c9295).into(),
            pick: rgb(0x232627).into(),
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
}
