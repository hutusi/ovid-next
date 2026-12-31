//! One line of the file, shaped and wrapped into rows.
//!
//! A line is laid out from a `LineSpec` alone, so an unchanged line is never
//! laid out twice, wherever it moves to (see `cache`). Offsets in the file
//! ("source") and in what is drawn ("shown") differ when Markdown syntax is
//! hidden; everything outside this module speaks source offsets, relative
//! to the start of the line.

use crate::breaks::{Advances, wrap};
use crate::pictures::Picture;
use crate::script::{self, Script};
use crate::style::{Colors, LineKind, Metrics, PageStyle};
use gpui::{
    App, Bounds, Corners, Font, FontStyle, FontWeight, Hsla, Pixels, Point, ShapedLine,
    SharedString, StrikethroughStyle, TextAlign, TextRun, UnderlineStyle, Window, WindowTextSystem,
    fill, font, point, px, size,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// How a stretch of text is set, as a set of flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Look(u16);

impl Look {
    pub const STRONG: Look = Look(1);
    pub const EMPHASIS: Look = Look(1 << 1);
    pub const STRIKE: Look = Look(1 << 2);
    pub const CODE: Look = Look(1 << 3);
    pub const LINK: Look = Look(1 << 4);
    /// Markdown syntax, shown faint.
    pub const MARK: Look = Look(1 << 5);
    pub const TAG: Look = Look(1 << 6);
    /// Only in the earlier one of two versions.
    pub const REMOVED: Look = Look(1 << 7);
    /// Words that were found, on a ground that takes another colour.
    pub const FOUND: Look = Look(1 << 8);

    pub fn has(self, other: Look) -> bool {
        self.0 & other.0 == other.0
    }

    fn with(self, other: Look) -> Look {
        Look(self.0 | other.0)
    }
}

/// Everything a line's layout depends on, besides the page's style.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LineSpec {
    pub text: String,
    pub kind: LineKind,
    /// May overlap.
    pub looks: Vec<(Range<usize>, Look)>,
    /// Syntax that is not drawn. In order, not overlapping.
    pub hidden: Vec<Range<usize>>,
    /// What an input method is composing.
    pub marked: Option<Range<usize>>,
    /// The caret or the selection is on this line.
    pub active: bool,
    /// The writer is in another paragraph.
    pub dim: bool,
    /// What is drawn below the text, or in its place if all of that is hidden.
    pub picture: Option<Picture>,
    /// The column's width in pixels, as bits so that it can be hashed.
    pub width: u32,
}

/// The Markdown before a line's text: `## `, `> `, `- `.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prefix {
    pub len: usize,
    /// Drawn in the margin, rather than at the start of the column.
    pub in_margin: bool,
}

/// The prefix of `text`, a line of `kind`.
pub fn prefix(text: &str, kind: LineKind) -> Option<Prefix> {
    let blank = |c: char| c == ' ' || c == '\t';
    let after_blanks = |s: &str| s.len() - s.trim_start_matches(blank).len();
    match kind {
        LineKind::Heading(_) => heading_prefix(text).map(|len| Prefix {
            len,
            in_margin: true,
        }),
        LineKind::Quote => {
            let mut len = 0;
            loop {
                let rest = text.get(len..)?;
                let marker = after_blanks(rest);
                if !rest.get(marker..)?.starts_with('>') {
                    break;
                }
                len += marker + 1;
                len += usize::from(text.get(len..)?.starts_with(blank));
            }
            (len > 0).then_some(Prefix {
                len,
                in_margin: true,
            })
        }
        LineKind::List => {
            let indent = after_blanks(text);
            let rest = text.get(indent..)?;
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let marker = match rest.get(digits..)?.chars().next() {
                Some('-' | '*' | '+') if digits == 0 => 1,
                Some('.' | ')') if (1..=9).contains(&digits) => digits + 1,
                _ => 0,
            };
            let mut len = indent + marker;
            if marker > 0 {
                let space = after_blanks(text.get(len..)?);
                if space == 0 {
                    return None;
                }
                len += space;
                let task = text.get(len..)?;
                if ["[ ] ", "[x] ", "[X] "].iter().any(|t| task.starts_with(t)) {
                    len += 4;
                }
            }
            (len > 0).then_some(Prefix {
                len,
                in_margin: false,
            })
        }
        _ => None,
    }
}

/// The length of `### `, when the line starts with one. The space is asked
/// for: a `#` alone may be the start of a tag.
pub fn heading_prefix(text: &str) -> Option<usize> {
    let indent = text.len() - text.trim_start_matches(' ').len();
    let rest = text.get(indent..).filter(|_| indent <= 3)?;
    let level = rest.len() - rest.trim_start_matches('#').len();
    let after = rest.get(level..)?;
    let space = after.len() - after.trim_start_matches([' ', '\t']).len();
    ((1..=6).contains(&level) && space > 0).then_some(indent + level + space)
}

/// The prefix as drawn.
struct Label {
    shaped: ShapedLine,
    /// From the column's left edge.
    x: f32,
    /// How far in from `x` it is drawn: a nested item's indent.
    indent: f32,
    /// The x of each source offset in the prefix, from `x`.
    stops: Vec<(usize, f32)>,
    shown: bool,
}

struct Row {
    /// In shown offsets.
    range: Range<usize>,
    /// The x of the row's start on the unwrapped line.
    from: f32,
    pieces: Vec<(f32, ShapedLine)>,
}

/// A stretch of source text that is drawn, and where in the shown text.
#[derive(Debug, Clone, Copy)]
struct Shown {
    source: usize,
    shown: usize,
    len: usize,
}

pub struct LaidLine {
    pub metrics: Metrics,
    text: String,
    shown: Vec<Shown>,
    prefix: usize,
    label: Option<Label>,
    /// Where the text starts, from the column's left edge.
    inset: f32,
    width: f32,
    at: Advances,
    rows: Vec<Row>,
    /// Inline code, in shown offsets.
    chips: Vec<Range<usize>>,
    rule: bool,
    /// With the size it is drawn in.
    picture: Option<(Picture, [f32; 2])>,
    dim: bool,
}

/// How far the glyphs' baseline is below the middle of a row, in ems: a
/// Chinese character's square is then centred in the row.
const BASELINE: f32 = 0.36;

impl LaidLine {
    pub fn new(spec: &LineSpec, style: &PageStyle, text_system: &WindowTextSystem) -> Self {
        let metrics = spec.kind.metrics(style.text_size);
        let scale = style.text_size / 18.0;
        let width = f32::from_bits(spec.width);
        let setter = Setter {
            style,
            colors: match spec.dim {
                true => style.colors.dimmed(),
                false => style.colors,
            },
            text_system,
            kind: spec.kind,
            size: metrics.size,
        };

        let prefix = prefix(&spec.text, spec.kind);
        let prefix_len = prefix.as_ref().map_or(0, |p| p.len);
        let label = prefix.map(|p| label(&spec.text, &p, spec, &setter, scale));
        let inset = match (&label, spec.kind) {
            (Some(l), _) if l.x >= 0.0 => l.stops.last().map_or(0.0, |s| s.1),
            (_, LineKind::Code) => (18.0 * scale).round(),
            _ => 0.0,
        };

        // A rule is drawn as a line, until the caret is on it.
        let rule = spec.kind == LineKind::Rule && !spec.active;
        let (text, shown) = visible(
            &spec.text,
            prefix_len,
            if rule { None } else { Some(&spec.hidden) },
        );
        let spans = spans(spec, &shown, text.len());
        let mut fragments = vec![];
        let mut x = 0.0;
        let mut stops = vec![];
        for (range, shaped) in setter.shape(&text, &spans) {
            for run in &shaped.runs {
                for glyph in run.glyphs.iter() {
                    stops.push((range.start + glyph.index, x + f32::from(glyph.position.x)));
                }
            }
            let next = x + f32::from(shaped.width());
            fragments.push((range, x, shaped));
            x = next;
        }
        let at = Advances::new(stops, text.len(), x);
        let breaks = wrap(&text, &at, (width - inset).max(metrics.size));
        let rows = rows(&text, &at, &breaks, &fragments);
        let chips = spans
            .iter()
            .filter(|(_, look, _)| look.has(Look::CODE))
            .map(|(r, ..)| r.clone())
            .fold(vec![], |mut chips: Vec<Range<usize>>, r| {
                match chips.last_mut() {
                    Some(last) if last.end == r.start => last.end = r.end,
                    _ => chips.push(r),
                }
                chips
            });
        let picture = spec.picture.as_ref();
        Self {
            metrics,
            text,
            shown,
            prefix: prefix_len,
            label,
            inset,
            width,
            at,
            rows,
            chips,
            rule,
            picture: picture.map(|picture| (picture.clone(), picture.fit(width - inset))),
            dim: spec.dim,
        }
    }

    pub fn height(&self) -> f32 {
        match &self.picture {
            Some((_, [_, height])) => self.above_picture() + height,
            None => self.rows.len() as f32 * self.metrics.row,
        }
    }

    /// How far below the top of the line its picture is.
    fn above_picture(&self) -> f32 {
        match self.text.is_empty() {
            true => 0.0,
            false => self.rows.len() as f32 * self.metrics.row + 8.0,
        }
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn to_shown(&self, source: usize) -> usize {
        let i = self.shown.partition_point(|s| s.source <= source);
        match i.checked_sub(1).and_then(|i| self.shown.get(i)) {
            Some(s) => s.shown + (source - s.source).min(s.len),
            None => 0,
        }
    }

    /// Where hidden syntax lies at `shown`, the offset before it.
    fn to_source(&self, shown: usize) -> usize {
        self.shown
            .iter()
            .find(|s| shown <= s.shown + s.len)
            .map_or(self.prefix, |s| s.source + shown.saturating_sub(s.shown))
    }

    fn row_at(&self, shown: usize, upstream: bool) -> usize {
        let after = self.rows.partition_point(|r| r.range.start <= shown);
        let row = after.saturating_sub(1);
        let starts = self.rows.get(row).is_some_and(|r| r.range.start == shown);
        if upstream && starts {
            row.saturating_sub(1)
        } else {
            row
        }
    }

    fn x_in(&self, row: usize, shown: usize) -> f32 {
        let from = self.rows.get(row).map_or(0.0, |r| r.from);
        // Spaces at the end of a row lie past the column's edge.
        (self.inset + self.at.x(shown) - from).min(self.width + self.metrics.size)
    }

    /// The row and x, from the column's left edge, of a caret at `source`.
    /// Where a row wraps, the offset is both the end of one row and the
    /// start of the next: `upstream` asks for the first.
    pub fn caret(&self, source: usize, upstream: bool) -> (usize, f32) {
        if source < self.prefix
            && let Some(label) = &self.label
        {
            let x = label
                .stops
                .iter()
                .rfind(|s| s.0 <= source)
                .map_or(0.0, |s| s.1);
            return (0, label.x + x);
        }
        let shown = self.to_shown(source);
        let row = self.row_at(shown, upstream);
        (row, self.x_in(row, shown))
    }

    /// The caret position nearest to `x` in `row`, and whether it is at the
    /// end of a wrapped row.
    pub fn hit(&self, row: usize, x: f32) -> (usize, bool) {
        if row == 0
            && let Some(label) = self.label.as_ref().filter(|l| l.shown)
        {
            let edge = if label.x < 0.0 {
                label.x / 3.0
            } else {
                self.inset * 0.6
            };
            if x < edge {
                let near = label
                    .stops
                    .iter()
                    .filter(|s| s.0 < self.prefix)
                    .min_by(|a, b| {
                        (label.x + a.1 - x)
                            .abs()
                            .total_cmp(&(label.x + b.1 - x).abs())
                    });
                return (near.map_or(0, |s| s.0), false);
            }
        }
        let Some(r) = self.rows.get(row) else {
            return (self.prefix, false);
        };
        let text = self.text.get(r.range.clone()).unwrap_or_default();
        let ends = text.grapheme_indices(true).map(|(i, _)| r.range.start + i);
        let best = ends
            .chain([r.range.end])
            .map(|o| (o, (self.x_in(row, o) - x).abs()))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(r.range.start, |b| b.0);
        let wraps = row + 1 < self.rows.len() && best == r.range.end;
        (self.to_source(best), wraps)
    }

    /// The start or the end of `row`.
    pub fn row_edge(&self, row: usize, end: bool) -> (usize, bool) {
        let Some(r) = self.rows.get(row) else {
            return (self.prefix, false);
        };
        if !end {
            return (
                if row == 0 {
                    self.prefix
                } else {
                    self.to_source(r.range.start)
                },
                false,
            );
        }
        let last = row + 1 == self.rows.len();
        let source = if last {
            self.shown.last().map_or(self.prefix, |s| s.source + s.len)
        } else {
            self.to_source(r.range.end)
        };
        (source, !last)
    }

    /// The left and right edges of the selected part of each row.
    pub fn selected(&self, range: Range<usize>, past_end: bool) -> Vec<(usize, f32, f32)> {
        let (first, x0) = self.caret(range.start, false);
        let (last, x1) = self.caret(range.end, range.end > range.start);
        // The line break itself, as a little space after the text.
        let tail = if past_end {
            self.metrics.size * 0.4
        } else {
            0.0
        };
        (first..=last)
            .map(|row| {
                let from = if row == first { x0 } else { self.inset };
                let end = self.rows.get(row).map_or(0, |r| r.range.end);
                let to = if row == last {
                    x1 + tail
                } else {
                    self.x_in(row, end).min(self.width)
                };
                (row, from, to.max(from))
            })
            .collect()
    }

    /// The top and height of the caret in its row.
    pub fn caret_box(&self) -> (f32, f32) {
        let height = self.metrics.size * 1.25;
        let baseline = self.metrics.row / 2.0 + self.metrics.size * BASELINE;
        (baseline - self.metrics.size * 0.98, height)
    }

    /// Draw what is under the line's code. It comes before what shows that something is
    /// selected, or that would be hidden there.
    pub fn paint_ground(&self, origin: Point<Pixels>, style: &PageStyle, window: &mut Window) {
        for (i, row) in self.rows.iter().enumerate() {
            let y = origin.y + px(self.metrics.row) * i as f32;
            for chip in &self.chips {
                let (a, b) = (chip.start.max(row.range.start), chip.end.min(row.range.end));
                if a < b {
                    let (x0, x1) = (self.x_in(i, a), self.x_in(i, b));
                    let height = self.metrics.size * 1.35;
                    let bounds = Bounds::new(
                        point(
                            origin.x + px(x0 - 3.0),
                            y + px((self.metrics.row - height) / 2.0),
                        ),
                        size(px(x1 - x0 + 6.0), px(height)),
                    );
                    window.paint_quad(fill(bounds, style.colors.code).corner_radii(px(4.0)));
                }
            }
        }
    }

    /// Draw the line with the column's left edge and the first row's top at
    /// `origin`.
    pub fn paint(
        &self,
        origin: Point<Pixels>,
        style: &PageStyle,
        window: &mut Window,
        cx: &mut App,
    ) {
        let row_height = px(self.metrics.row);
        let baseline = self.metrics.row / 2.0 + self.metrics.size * BASELINE;
        // GPUI centres a line by its own fonts' heights, which differ from
        // row to row in mixed text; this undoes that.
        let top = |shaped: &ShapedLine| {
            let (ascent, descent) = (f32::from(shaped.ascent), f32::from(shaped.descent));
            baseline - ((self.metrics.row - ascent - descent) / 2.0 + ascent)
        };
        if self.rule {
            let y = origin.y + px((self.metrics.row / 2.0).round());
            window.paint_quad(fill(
                Bounds::new(point(origin.x, y), size(px(self.width), px(1.0))),
                style.colors.line,
            ));
            return;
        }
        if let Some((picture, [width, height])) = &self.picture {
            let at = origin + point(px(self.inset), px(self.above_picture()));
            let bounds = Bounds::new(at, size(px(*width), px(*height)));
            let corners = Corners::all(px(8.0));
            let _ = window.paint_image(bounds, bounds, corners, picture.image.clone(), 0, false);
            if self.dim {
                let veil = style.colors.sheet.opacity(0.6);
                window.paint_quad(fill(bounds, veil).corner_radii(corners));
            }
        }
        if let Some(label) = self.label.as_ref().filter(|l| l.shown) {
            let at = origin + point(px(label.x + label.indent), px(top(&label.shaped)));
            let _ = label
                .shaped
                .paint(at, row_height, TextAlign::Left, None, window, cx);
        }
        for (i, row) in self.rows.iter().enumerate() {
            let y = origin.y + row_height * i as f32;
            for (x, shaped) in &row.pieces {
                let at = point(origin.x + px(self.inset + x), y + px(top(shaped)));
                let _ = shaped.paint(at, row_height, TextAlign::Left, None, window, cx);
            }
        }
    }
}

/// The line's text without its prefix and `hidden` parts, and where its
/// parts come from. Nothing at all without `hidden`.
fn visible(text: &str, prefix: usize, hidden: Option<&[Range<usize>]>) -> (String, Vec<Shown>) {
    let mut out = String::with_capacity(text.len());
    let mut shown = vec![];
    let mut push = |range: Range<usize>| {
        if let Some(s) = text.get(range.clone()).filter(|s| !s.is_empty()) {
            shown.push(Shown {
                source: range.start,
                shown: out.len(),
                len: s.len(),
            });
            out.push_str(s);
        }
    };
    if let Some(hidden) = hidden {
        let mut at = prefix;
        for h in hidden {
            if h.start >= at {
                push(at..h.start);
                at = h.end;
            }
        }
        push(at..text.len());
    }
    (out, shown)
}

/// The shown text in stretches of one look, and whether each is being
/// composed.
fn spans(spec: &LineSpec, shown: &[Shown], len: usize) -> Vec<(Range<usize>, Look, bool)> {
    let map = |source: usize| {
        let i = shown.partition_point(|s| s.source <= source);
        match i.checked_sub(1).and_then(|i| shown.get(i)) {
            Some(s) => s.shown + (source - s.source).min(s.len),
            None => 0,
        }
    };
    let map = |r: &Range<usize>| map(r.start)..map(r.end);
    let looks: Vec<(Range<usize>, Look)> = spec.looks.iter().map(|(r, l)| (map(r), *l)).collect();
    let marked = spec.marked.as_ref().map(map);
    let mut edges: Vec<usize> = looks
        .iter()
        .flat_map(|(r, _)| [r.start, r.end])
        .chain(marked.iter().flat_map(|r| [r.start, r.end]))
        .chain([0, len])
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let covers = |r: &Range<usize>, a: usize| r.start <= a && a < r.end;
    edges
        .windows(2)
        .filter_map(|w| match w {
            [a, b] => Some(*a..*b),
            _ => None,
        })
        .map(|r| {
            let look = looks
                .iter()
                .filter(|(l, _)| covers(l, r.start))
                .fold(Look::default(), |all, (_, l)| all.with(*l));
            let marked = marked.as_ref().is_some_and(|m| covers(m, r.start));
            (r, look, marked)
        })
        .collect()
}

/// Divide the shaped fragments into rows.
fn rows(
    text: &str,
    at: &Advances,
    breaks: &[usize],
    fragments: &[(Range<usize>, f32, ShapedLine)],
) -> Vec<Row> {
    let starts = [0].into_iter().chain(breaks.iter().copied());
    let ends = breaks.iter().copied().chain([text.len()]);
    let mut rows: Vec<Row> = starts
        .zip(ends)
        .map(|(a, b)| Row {
            range: a..b,
            from: at.x(a),
            pieces: vec![],
        })
        .collect();
    for (range, x, shaped) in fragments {
        let mut cursor = shaped.cursor();
        for row in rows
            .iter_mut()
            .skip_while(|r| r.range.end <= range.start)
            .take_while(|r| r.range.start < range.end)
        {
            let from = row.range.start.max(range.start);
            let to = row.range.end.min(range.end);
            let piece = cursor.take_until(to - range.start);
            let start = if from == range.start { *x } else { at.x(from) };
            row.pieces.push((start - row.from, piece));
        }
    }
    rows
}

/// From an item's marker to its text, in ems.
const ITEM_INDENT: f32 = 1.3;

fn label(text: &str, prefix: &Prefix, spec: &LineSpec, setter: &Setter, scale: f32) -> Label {
    let source = text.get(..prefix.len).unwrap_or_default();
    let blank = |c: char| c == ' ' || c == '\t';
    let marker = source.trim_start_matches(blank);
    let blanks = source.len() - marker.len();
    // The box of something to do stands in for its bullet.
    let skipped = match marker.starts_with(['-', '*', '+']) && !prefix.in_margin {
        true => marker.find('[').unwrap_or(0),
        false => 0,
    };
    let marker = marker.get(skipped..).unwrap_or_default();
    // A nested item starts where the text of the one around it does: two
    // spaces are as wide as a bullet and what follows it.
    let step = match prefix.in_margin {
        true => 0.0,
        false => setter.size * ITEM_INDENT / 2.0,
    };
    let indent = blanks as f32 * step;
    // As many characters as the source has, so that offsets match one to one.
    let drawn: String = match prefix.in_margin {
        true => marker.trim_end_matches(blank).to_owned(),
        false => marker
            .chars()
            .map(|c| {
                if matches!(c, '-' | '*' | '+') {
                    '•'
                } else {
                    c
                }
            })
            .collect(),
    };
    let size = if prefix.in_margin {
        17.0 * scale
    } else {
        setter.size
    };
    let color = setter.colors.faint;
    let is_removed =
        |(r, look): &(Range<usize>, Look)| look.has(Look::REMOVED) && r.start < prefix.len;
    let is_removed = spec.looks.iter().any(is_removed);
    let shaped = setter.plain(&drawn, size, color, is_removed);
    let ends = drawn.char_indices().map(|(i, _)| i).chain([drawn.len()]);
    let marks = marker
        .char_indices()
        .map(|(i, _)| blanks + skipped + i)
        .chain([source.len()])
        .zip(ends.map(|i| indent + f32::from(shaped.x_for_index(i))));
    let mut stops: Vec<(usize, f32)> = (0..blanks)
        .map(|i| (i, i as f32 * step))
        .chain((blanks..blanks + skipped).map(|i| (i, indent)))
        .chain(marks)
        .collect();
    let width = f32::from(shaped.width());
    let x = if prefix.in_margin {
        -(width + 12.0 * scale).round()
    } else {
        // The items of a list line up, whatever their markers' widths.
        if !marker.is_empty()
            && let Some(last) = stops.last_mut()
        {
            last.1 = last.1.max(indent + ITEM_INDENT * setter.size);
        }
        0.0
    };
    Label {
        shaped,
        x,
        indent,
        stops,
        // A title needs no mark to be known as one.
        shown: spec.kind != LineKind::Heading(1) || spec.active,
    }
}

fn struck(color: Hsla) -> StrikethroughStyle {
    StrikethroughStyle {
        thickness: px(1.0),
        color: Some(color),
    }
}

/// Sets text in the page's fonts.
struct Setter<'a> {
    style: &'a PageStyle,
    colors: Colors,
    text_system: &'a WindowTextSystem,
    kind: LineKind,
    size: f32,
}

impl Setter<'_> {
    fn font(&self, script: Script, look: Look) -> Font {
        let fonts = &self.style.fonts;
        let is_mono = matches!(
            self.kind,
            LineKind::Code | LineKind::Source | LineKind::FrontMatter
        ) || look.has(Look::CODE);
        let family: &SharedString = match script {
            Script::Latin if is_mono => &fonts.mono,
            Script::Latin if self.kind == LineKind::Tags => &fonts.ui_latin,
            Script::Latin => &fonts.latin,
            Script::Han if is_mono || self.kind == LineKind::Tags => &fonts.ui_han,
            Script::Han => &fonts.han,
        };
        let mut font = font(family.clone());
        let is_heading = matches!(self.kind, LineKind::Heading(_));
        if (is_heading && !look.has(Look::MARK)) || look.has(Look::STRONG) {
            font.weight = FontWeight::BOLD;
        }
        // Chinese has no italic; slanting it by machine only looks broken.
        if look.has(Look::EMPHASIS) && script == Script::Latin {
            font.style = FontStyle::Italic;
        }
        font
    }

    fn color(&self, look: Look) -> Hsla {
        let colors = &self.colors;
        match self.kind {
            _ if look.has(Look::FOUND) => colors.sheet,
            _ if look.has(Look::MARK) || look.has(Look::REMOVED) => colors.faint,
            _ if look.has(Look::LINK) || look.has(Look::TAG) => colors.link,
            LineKind::Quote => colors.muted,
            LineKind::FrontMatter | LineKind::Rule => colors.faint,
            _ => colors.ink,
        }
    }

    /// `text` shaped in stretches of one font size each.
    fn shape(
        &self,
        text: &str,
        spans: &[(Range<usize>, Look, bool)],
    ) -> Vec<(Range<usize>, ShapedLine)> {
        let scripts = script::runs(text);
        // The runs of each stretch, its size and its range.
        let mut stretches: Vec<(Range<usize>, f32, Vec<TextRun>)> = vec![];
        for (span, look, marked) in spans {
            let size = if look.has(Look::CODE) {
                self.size * 0.86
            } else {
                self.size
            };
            let color = self.color(*look);
            for (r, script) in &scripts {
                let (a, b) = (r.start.max(span.start), r.end.min(span.end));
                if a >= b {
                    continue;
                }
                let run = TextRun {
                    len: b - a,
                    font: self.font(*script, *look),
                    color,
                    background_color: None,
                    underline: marked.then(|| UnderlineStyle {
                        thickness: px(1.0),
                        color: Some(self.colors.faint),
                        wavy: false,
                    }),
                    strikethrough: (look.has(Look::STRIKE) || look.has(Look::REMOVED))
                        .then(|| struck(color)),
                };
                match stretches.last_mut() {
                    Some((range, s, runs)) if *s == size => {
                        range.end = b;
                        runs.push(run);
                    }
                    _ => stretches.push((a..b, size, vec![run])),
                }
            }
        }
        stretches
            .into_iter()
            .map(|(range, size, runs)| {
                let part = text.get(range.clone()).unwrap_or_default().to_owned();
                let shaped = self
                    .text_system
                    .shape_line(part.into(), px(size), &runs, None);
                (range, shaped)
            })
            .collect()
    }

    /// Unstyled text, for labels.
    fn plain(&self, text: &str, size: f32, color: Hsla, is_removed: bool) -> ShapedLine {
        let runs: Vec<TextRun> = script::runs(text)
            .into_iter()
            .map(|(r, script)| {
                let fonts = &self.style.fonts;
                let family = match script {
                    Script::Latin => &fonts.latin,
                    Script::Han => &fonts.han,
                };
                TextRun {
                    len: r.len(),
                    font: font(family.clone()),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: is_removed.then(|| struck(color)),
                }
            })
            .collect();
        self.text_system
            .shape_line(text.to_owned().into(), px(size), &runs, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn len(text: &str, kind: LineKind) -> usize {
        prefix(text, kind).map_or(0, |p| p.len)
    }

    #[test]
    fn prefixes() {
        assert_eq!(len("## 先写", LineKind::Heading(2)), 3);
        assert_eq!(len("  # a", LineKind::Heading(1)), 4);
        assert_eq!(len("> 工具", LineKind::Quote), 2);
        assert_eq!(len(">> a", LineKind::Quote), 3);
        assert_eq!(len(">", LineKind::Quote), 1);
        assert_eq!(len("lazy", LineKind::Quote), 0);
        assert_eq!(len("- a", LineKind::List), 2);
        assert_eq!(len("  12. a", LineKind::List), 6);
        assert_eq!(len("- [x] a", LineKind::List), 6);
        assert_eq!(len("  more", LineKind::List), 2);
        assert_eq!(len("-a", LineKind::List), 0);
        assert_eq!(len("- a", LineKind::Text), 0);
    }

    #[test]
    fn a_hash_alone_is_not_yet_a_heading() {
        assert_eq!(heading_prefix("#"), None);
        assert_eq!(heading_prefix("##"), None);
        assert_eq!(heading_prefix("#写作"), None);
        assert_eq!(heading_prefix("# "), Some(2));
        assert_eq!(heading_prefix("####### a"), None);
        assert_eq!(heading_prefix("    # a"), None);
    }

    #[test]
    fn hidden_syntax_is_left_out_and_offsets_follow() {
        let text = "a **b** c";
        let (shown, parts) = visible(text, 0, Some(&[2..4, 5..7]));
        assert_eq!(shown, "a b c");
        let parts: Vec<_> = parts.iter().map(|s| (s.source, s.shown, s.len)).collect();
        assert_eq!(parts, [(0, 0, 2), (4, 2, 1), (7, 3, 2)]);
        assert_eq!(visible(text, 2, None).0, "");
    }
}
