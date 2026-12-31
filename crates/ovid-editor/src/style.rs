//! What a page looks like: its fonts, colours and measurements.

use gpui::{Hsla, SharedString, rgb};

/// The fonts of a page. Chinese and Latin text are set in separate fonts
/// (see `script`), so each has its own name here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fonts {
    pub latin: SharedString,
    pub han: SharedString,
    pub ui_latin: SharedString,
    pub ui_han: SharedString,
    pub mono: SharedString,
}

impl Default for Fonts {
    fn default() -> Self {
        Self {
            latin: "Source Serif 4".into(),
            han: "Noto Serif SC".into(),
            ui_latin: "Inter".into(),
            ui_han: "PingFang SC".into(),
            mono: "Menlo".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    /// Behind the page.
    pub sheet: Hsla,
    pub ink: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub link: Hsla,
    pub selection: Hsla,
    pub code: Hsla,
    pub line: Hsla,
}

impl Colors {
    pub fn light() -> Self {
        Self {
            sheet: rgb(0xffffff).into(),
            ink: rgb(0x17191a).into(),
            muted: rgb(0x5d6467).into(),
            faint: rgb(0x6b7275).into(),
            link: rgb(0x1b6a88).into(),
            selection: rgb(0xd1e9ef).into(),
            code: rgb(0xf2f4f4).into(),
            line: rgb(0xeaecec).into(),
        }
    }

    pub fn dark() -> Self {
        Self {
            sheet: rgb(0x191b1c).into(),
            ink: rgb(0xecedee).into(),
            muted: rgb(0xa5aaad).into(),
            faint: rgb(0x8c9295).into(),
            link: rgb(0xa9d3e1).into(),
            selection: rgb(0x2c4852).into(),
            code: rgb(0x232627).into(),
            line: rgb(0x292c2e).into(),
        }
    }

    /// The same for a paragraph that the writer isn't in.
    pub fn dimmed(self) -> Self {
        Self {
            ink: self.faint,
            muted: self.faint,
            link: self.faint,
            ..self
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PageStyle {
    pub fonts: Fonts,
    pub colors: Colors,
    /// The size of body text; everything else is in proportion to it.
    pub text_size: f32,
    /// The widest a line of text gets.
    pub column: f32,
    /// Whether only the paragraph that the writer is in has its full colour.
    pub dims_others: bool,
}

impl Default for PageStyle {
    fn default() -> Self {
        Self {
            fonts: Fonts::default(),
            colors: Colors::light(),
            text_size: 18.0,
            column: 648.0,
            dims_others: false,
        }
    }
}

/// What a line of the file is drawn as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineKind {
    /// A blank line between blocks: only the space between them.
    Gap,
    /// A blank line with a row of its own, for words to come.
    Blank,
    Text,
    Heading(u8),
    Quote,
    List,
    /// A line of nothing but tags.
    Tags,
    Code,
    /// Tables, HTML and formulas, edited as text.
    Source,
    FrontMatter,
    Rule,
}

/// Measurements of a kind of line, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub size: f32,
    pub row: f32,
    /// The space between this block and the ones before and after it. The
    /// larger of two that meet is used.
    pub before: f32,
    pub after: f32,
}

impl LineKind {
    pub fn metrics(self, text_size: f32) -> Metrics {
        let (size, row, before, after) = match self {
            LineKind::Gap | LineKind::Blank | LineKind::Text => (18.0, 34.0, 0.0, 20.0),
            LineKind::Heading(1) => (40.0, 54.0, 38.0, 24.0),
            LineKind::Heading(2) => (24.0, 36.0, 38.0, 12.0),
            LineKind::Heading(3) => (20.0, 34.0, 32.0, 10.0),
            LineKind::Heading(_) => (18.0, 34.0, 28.0, 8.0),
            LineKind::Quote => (21.0, 38.0, 28.0, 28.0),
            LineKind::List => (18.0, 34.0, 0.0, 20.0),
            LineKind::Tags => (15.0, 24.0, 0.0, 20.0),
            LineKind::Code => (14.0, 24.0, 32.0, 32.0),
            LineKind::Source => (14.0, 24.0, 20.0, 20.0),
            LineKind::FrontMatter => (13.0, 22.0, 20.0, 32.0),
            LineKind::Rule => (18.0, 34.0, 20.0, 20.0),
        };
        let k = text_size / 18.0;
        Metrics {
            size: size * k,
            row: (row * k).round(),
            before: (before * k).round(),
            after: (after * k).round(),
        }
    }

    /// Where a blank line is part of what is written, not space between
    /// blocks.
    pub fn is_literal(self) -> bool {
        matches!(
            self,
            LineKind::Code | LineKind::Source | LineKind::FrontMatter
        )
    }
}
