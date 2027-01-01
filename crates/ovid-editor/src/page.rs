//! What each line of the file is, and how much space it takes.
//!
//! Everything here is worked out from the text on demand and kept until the
//! text changes; laid-out lines are kept for as long as they are in use.

use crate::compare::{Comparison, touching};
use crate::line::{LaidLine, LineSpec, Look, heading_prefix, prefix};
use crate::pictures::Pictures;
use crate::style::{LineKind, PageStyle};
use gpui::WindowTextSystem;
use ovid_markdown::decorate::{Decorations, Mark, Reveal, Style, decorate};
use ovid_markdown::{Block, BlockIndex, BlockKind, tags, tree};
use ovid_text::Buffer;
use std::collections::HashMap;
use std::ops::{Range, RangeInclusive};
use std::rc::Rc;

/// How far a run of blank lines is followed to see what it separates.
const BLANK_SCAN: usize = 32;

/// How many laid-out lines are kept before unused ones are dropped.
const KEPT_LINES: usize = 256;

/// How many bytes of text decorations are kept for. Every edit of a block adds
/// all of it again, and a pasted chapter can be a single block.
const KEPT_TEXT: usize = 1 << 20;

/// The selection and the composition, which decide what syntax shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Focus {
    pub caret: usize,
    pub selection: Range<usize>,
    pub marked: Option<Range<usize>>,
    /// Words that were found, and are drawn in the colour for that.
    pub found: Option<Range<usize>>,
    /// The page is only read, so no syntax has to show.
    pub is_reading: bool,
    /// The lines that aren't dimmed, if the others are.
    pub lit: Option<RangeInclusive<usize>>,
}

impl Focus {
    fn touches(&self, range: &Range<usize>) -> bool {
        let s = &self.selection;
        !self.is_reading
            && ((range.start <= self.caret && self.caret <= range.end)
                || (s.start < range.end && s.end > range.start))
    }
}

/// A block's decorations, as if the block started at `base`.
struct Decorated {
    base: usize,
    decorations: Decorations,
}

#[derive(Default)]
struct Revision {
    of: u64,
    kinds: HashMap<usize, LineKind>,
    decorated: HashMap<usize, Rc<Decorated>>,
}

#[derive(Default)]
pub struct Page {
    pub blocks: BlockIndex,
    /// What differs, on a page that shows two versions.
    pub compared: Rc<Comparison>,
    pub pictures: Pictures,
    revision: Revision,
    /// Decorations by the text of the block, so an edit costs one block.
    decorated: HashMap<String, Rc<Decorated>>,
    lines: HashMap<LineSpec, (Rc<LaidLine>, u64)>,
    frame: u64,
}

impl Page {
    pub fn new(buffer: &Buffer) -> Self {
        Self {
            blocks: BlockIndex::parse(&buffer.text()),
            ..Self::default()
        }
    }

    /// Forget every layout: the style has changed.
    pub fn restyle(&mut self) {
        self.lines.clear();
    }

    /// Drop the layouts that were not used lately.
    pub fn end_frame(&mut self) {
        self.frame += 1;
        if self.lines.len() > KEPT_LINES {
            let recent = self.frame.saturating_sub(2);
            self.lines.retain(|_, (_, used)| *used >= recent);
        }
        if self.decorated.keys().map(String::len).sum::<usize>() > KEPT_TEXT {
            self.decorated.clear();
        }
    }

    fn refresh(&mut self, buffer: &Buffer) {
        if self.revision.of != buffer.revision() {
            self.revision = Revision {
                of: buffer.revision(),
                ..Revision::default()
            };
        }
    }

    /// The block that `line` is in.
    fn block(&self, buffer: &Buffer, line: usize) -> Option<(usize, &Block)> {
        let (start, end) = (buffer.line_start(line), buffer.line_end(line));
        let blocks = self.blocks.blocks();
        let i = blocks.partition_point(|b| b.range.end <= start);
        let block = blocks.get(i)?;
        (block.range.start < end || block.range.start == start).then_some((i, block))
    }

    /// `lines` and the rest of the blocks they are in. Markdown is only sure
    /// of what a line is, or a mark in it, from the top of its block.
    pub fn whole_blocks(&self, buffer: &Buffer, lines: &RangeInclusive<usize>) -> Range<usize> {
        let mut from = buffer.line_start(*lines.start());
        let mut to = buffer.line_end(*lines.end());
        if let Some((_, block)) = self.block(buffer, *lines.start()) {
            from = from.min(buffer.line_start(buffer.line_of(block.range.start)));
        }
        if let Some((_, block)) = self.block(buffer, *lines.end()) {
            to = to.max(block.range.end);
        }
        from..to
    }

    /// The starts of those of `lines` with something other than prose in
    /// them, such as code, however deep in lists and quotes.
    pub fn literal_lines(&self, buffer: &Buffer, lines: RangeInclusive<usize>) -> Vec<usize> {
        let blocks = self.whole_blocks(buffer, &lines);
        let text = buffer.slice(blocks.clone()).unwrap_or_default();
        let literal = tree::literal_ranges(&text, blocks.start);
        lines
            .map(|l| buffer.line_start(l)..buffer.line_end(l))
            .filter(|line| {
                literal
                    .iter()
                    .any(|r| r.start <= line.end && line.start < r.end)
            })
            .map(|line| line.start)
            .collect()
    }

    /// What `line` is by itself: a blank line is `Blank`, never `Gap`.
    pub fn kind(&mut self, buffer: &Buffer, line: usize) -> LineKind {
        self.refresh(buffer);
        if let Some(kind) = self.revision.kinds.get(&line) {
            return *kind;
        }
        let kind = self.find_kind(buffer, line);
        self.revision.kinds.insert(line, kind);
        kind
    }

    fn find_kind(&self, buffer: &Buffer, line: usize) -> LineKind {
        let text = buffer.line_text(line);
        let block = self.block(buffer, line).map(|(_, b)| b.kind);
        let kind = match block {
            Some(BlockKind::CodeBlock) => LineKind::Code,
            Some(BlockKind::FrontMatter(_)) => LineKind::FrontMatter,
            Some(BlockKind::Html | BlockKind::Table | BlockKind::MathBlock) => LineKind::Source,
            Some(BlockKind::BlockQuote | BlockKind::Alert) => LineKind::Quote,
            Some(BlockKind::List) => LineKind::List,
            Some(BlockKind::Rule) => LineKind::Rule,
            Some(BlockKind::Heading(level)) => {
                let underline = text
                    .trim_end()
                    .chars()
                    .all(|c| matches!(c, '=' | '-' | ' '));
                if text.trim_start().starts_with('#') {
                    match heading_prefix(&text) {
                        Some(_) => LineKind::Heading(level),
                        None => LineKind::Text,
                    }
                } else if underline {
                    LineKind::Text
                } else {
                    LineKind::Heading(level)
                }
            }
            _ if tags::only_tags(&text) => LineKind::Tags,
            _ => LineKind::Text,
        };
        if !kind.is_literal() && text.bytes().all(|b| matches!(b, b' ' | b'\t')) {
            return LineKind::Blank;
        }
        kind
    }

    /// The space between two blocks that meet.
    fn between(&self, style: &PageStyle, before: LineKind, after: LineKind) -> f32 {
        if before == LineKind::List && after == LineKind::List {
            return (style.text_size * 0.5).round();
        }
        let before = before.metrics(style.text_size).after;
        before.max(after.metrics(style.text_size).before)
    }

    /// The height of `line` when it is only the space between two blocks.
    ///
    /// The first blank line after a block, and the last before the next, are
    /// such space. Any others have a row of their own, so Enter, which adds
    /// two line breaks, gives a new paragraph a row at its final place.
    fn gap(&mut self, buffer: &Buffer, style: &PageStyle, line: usize) -> Option<f32> {
        if self.kind(buffer, line) != LineKind::Blank {
            return None;
        }
        let count = buffer.len_lines();
        let mut first = line;
        while first > 0 && self.kind(buffer, first - 1) == LineKind::Blank {
            first -= 1;
            if line - first > BLANK_SCAN {
                return None;
            }
        }
        let mut last = line;
        while last + 1 < count && self.kind(buffer, last + 1) == LineKind::Blank {
            last += 1;
            if last - line > BLANK_SCAN {
                return None;
            }
        }
        let before = first.checked_sub(1).map(|l| self.kind(buffer, l));
        let after = (last + 1 < count).then(|| self.kind(buffer, last + 1));
        match (before, after) {
            (Some(b), Some(a)) if first == last => Some(self.between(style, b, a)),
            (Some(b), _) if line == first => Some(self.between(style, b, LineKind::Text)),
            (_, Some(a)) if line == last && last - first >= 2 => {
                Some(self.between(style, LineKind::Text, a))
            }
            _ => None,
        }
    }

    /// Whether `line` is only the space between two blocks, where a caret
    /// has no reason to stop.
    pub fn is_gap(&mut self, buffer: &Buffer, style: &PageStyle, line: usize) -> bool {
        self.gap(buffer, style, line).is_some()
    }

    /// The space above `line`, when it starts a block with no blank line
    /// before it.
    pub fn above(&mut self, buffer: &Buffer, style: &PageStyle, line: usize) -> f32 {
        let Some(before) = line.checked_sub(1) else {
            return 0.0;
        };
        let (a, b) = (self.kind(buffer, before), self.kind(buffer, line));
        if a == LineKind::Blank || b == LineKind::Blank {
            return 0.0;
        }
        let block = |l: usize| self.block(buffer, l).map(|(i, _)| i);
        if block(before) == block(line) {
            return 0.0;
        }
        self.between(style, a, b)
    }

    /// How tall `line` is, with the space above it. A gap the caret is in
    /// has a full row, or there would be no room to write.
    pub fn height(
        &mut self,
        buffer: &Buffer,
        style: &PageStyle,
        focus: &Focus,
        line: usize,
        width: f32,
        text_system: &WindowTextSystem,
    ) -> f32 {
        if buffer.line_of(focus.caret) != line
            && let Some(gap) = self.gap(buffer, style, line)
        {
            return gap;
        }
        let above = self.above(buffer, style, line);
        above
            + self
                .laid(buffer, style, focus, line, width, text_system)
                .height()
    }

    pub fn laid(
        &mut self,
        buffer: &Buffer,
        style: &PageStyle,
        focus: &Focus,
        line: usize,
        width: f32,
        text_system: &WindowTextSystem,
    ) -> Rc<LaidLine> {
        let spec = self.spec(buffer, focus, line, width);
        if let Some((laid, used)) = self.lines.get_mut(&spec) {
            *used = self.frame;
            return laid.clone();
        }
        let laid = Rc::new(LaidLine::new(&spec, style, text_system));
        self.lines.insert(spec, (laid.clone(), self.frame));
        laid
    }

    fn decorated(&mut self, buffer: &Buffer, line: usize) -> Option<(usize, Rc<Decorated>)> {
        self.refresh(buffer);
        let (i, block) = self.block(buffer, line)?;
        let range = block.range.clone();
        if let Some(d) = self.revision.decorated.get(&i) {
            return Some((range.start, d.clone()));
        }
        let text = buffer.slice(range.clone())?;
        // Only at offset 0 may a block be read as front matter.
        let base = usize::from(range.start > 0);
        let d = match self.decorated.get(&text) {
            Some(d) if d.base == base => d.clone(),
            _ => {
                let d = Rc::new(Decorated {
                    base,
                    decorations: decorate(&text, base),
                });
                self.decorated.insert(text, d.clone());
                d
            }
        };
        self.revision.decorated.insert(i, d.clone());
        Some((range.start, d))
    }

    /// `line`, and Markdown's marks in it, such as the address of a link.
    pub fn read(&mut self, buffer: &Buffer, line: usize) -> (String, Vec<Range<usize>>) {
        let text = buffer.line_text(line);
        let start = buffer.line_start(line);
        let mut marks: Vec<Range<usize>> = vec![];
        if let Some((block, d)) = self.decorated(buffer, line) {
            let all = &d.decorations.marks;
            let here = start..start + text.len();
            let moved = |mark: &Mark| {
                let r = &mark.range;
                r.start - d.base + block..r.end - d.base + block
            };
            // No mark goes on to another line, but one can be in another.
            let from = all.partition_point(|mark| moved(mark).start < here.start);
            let to = all.partition_point(|mark| moved(mark).start < here.end);
            for mark in all.get(from..to).unwrap_or_default() {
                let end = marks.last().map_or(0, |mark| mark.end);
                if let Some(mark) = within(&moved(mark), &here).filter(|mark| mark.end > end) {
                    marks.push(mark.start.max(end)..mark.end);
                }
            }
        }
        (text, marks)
    }

    /// Everything `line`'s layout depends on.
    pub(crate) fn spec(
        &mut self,
        buffer: &Buffer,
        focus: &Focus,
        line: usize,
        width: f32,
    ) -> LineSpec {
        let kind = self.kind(buffer, line);
        let text = buffer.line_text(line);
        let start = buffer.line_start(line);
        let here = start..start + text.len();
        let active = focus.touches(&here);
        let prefix = prefix(&text, kind).map_or(0, |p| p.len);
        let compared = self.compared.clone();
        let is_mark_changed = compared.is_changed(&match kind {
            LineKind::Rule => here.clone(),
            _ => start..start + prefix,
        });
        let mut spec = LineSpec {
            kind,
            looks: vec![],
            hidden: vec![],
            marked: focus.marked.as_ref().and_then(|m| within(m, &here)),
            // Only these are drawn differently when the caret is on them.
            active: (active || is_mark_changed)
                && matches!(kind, LineKind::Heading(1) | LineKind::Rule),
            dim: focus.lit.as_ref().is_some_and(|lit| !lit.contains(&line)),
            width: width.to_bits(),
            picture: None,
            text,
        };
        if kind == LineKind::Blank {
            return spec;
        }
        let found = focus.found.as_ref().and_then(|r| within(r, &here));
        spec.looks.extend(found.map(|r| (r, Look::FOUND)));
        let removed = touching(&compared.removed, &here).iter();
        let removed = removed.filter_map(|r| within(r, &here));
        spec.looks.extend(removed.map(|r| (r, Look::REMOVED)));
        if let Some((block, d)) = self.decorated(buffer, line) {
            let moved = |r: &Range<usize>| r.start - d.base + block..r.end - d.base + block;
            looks(&d.decorations, moved, &here, &mut spec.looks);
            let mut images = d.decorations.images.iter().filter(|image| image.block);
            if let Some(image) = images.find(|i| within(&moved(&i.range), &here).is_some()) {
                spec.picture = self.pictures.get(&image.dest);
            }
            if !matches!(kind, LineKind::FrontMatter | LineKind::Rule) {
                let is_shown = |mark: &Mark| match &mark.reveal {
                    _ if compared.is_changed(&moved(&mark.range)) => true,
                    Reveal::Token(t) | Reveal::Block(t) => focus.touches(&moved(t)),
                    Reveal::Line => active,
                };
                marks(&d.decorations, moved, &here, prefix, is_shown, &mut spec);
            }
        }
        if !kind.is_literal() {
            let is_text = |t: &Range<usize>| {
                !spec.looks.iter().any(|(r, look)| {
                    (look.has(Look::CODE) || look.has(Look::LINK))
                        && r.start < t.end
                        && t.start < r.end
                })
            };
            let tags: Vec<_> = tags::tags(&spec.text).into_iter().filter(is_text).collect();
            spec.looks.extend(tags.into_iter().map(|t| (t, Look::TAG)));
        }
        spec
    }
}

/// The part of `range` on the line `here`, from the line's start.
fn within(range: &Range<usize>, here: &Range<usize>) -> Option<Range<usize>> {
    let (a, b) = (range.start.max(here.start), range.end.min(here.end));
    (a < b).then(|| a - here.start..b - here.start)
}

fn looks(
    d: &Decorations,
    moved: impl Fn(&Range<usize>) -> Range<usize>,
    here: &Range<usize>,
    out: &mut Vec<(Range<usize>, Look)>,
) {
    let until = d
        .spans
        .partition_point(|s| moved(&s.range).start < here.end);
    for span in d.spans.iter().take(until) {
        let look = match span.style {
            Style::Strong => Look::STRONG,
            Style::Emphasis => Look::EMPHASIS,
            Style::Strikethrough => Look::STRIKE,
            Style::Code | Style::Math => Look::CODE,
            Style::Link | Style::Note => Look::LINK,
            _ => continue,
        };
        if let Some(r) = within(&moved(&span.range), here) {
            out.push((r, look));
        }
    }
}

fn marks(
    d: &Decorations,
    moved: impl Fn(&Range<usize>) -> Range<usize>,
    here: &Range<usize>,
    prefix: usize,
    is_shown: impl Fn(&Mark) -> bool,
    spec: &mut LineSpec,
) {
    for mark in &d.marks {
        let range = moved(&mark.range);
        if range.start >= here.end {
            break;
        }
        let Some(r) = within(&range, here).filter(|r| r.start >= prefix) else {
            continue;
        };
        // The syntax of a picture that isn't drawn must stay readable.
        let in_image = spec.picture.is_none()
            && d.images.iter().any(|i| {
                let i = moved(&i.range);
                i.start < range.end && range.start < i.end
            });
        // Hiding a fence would leave an empty row where it was.
        let hide = mark.hide && spec.kind != LineKind::Code;
        if hide && !is_shown(mark) && !in_image && mark.glyph.is_none() {
            // Nested tokens can share a mark's bytes.
            let from = spec.hidden.last().map_or(0, |h| h.end).max(r.start);
            if from < r.end {
                spec.hidden.push(from..r.end);
            }
        } else {
            spec.looks.push((r, Look::MARK));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<LineKind> {
        let buffer = Buffer::open(text.as_bytes()).unwrap();
        let mut page = Page::new(&buffer);
        let style = PageStyle::default();
        (0..buffer.len_lines())
            .map(|l| match page.is_gap(&buffer, &style, l) {
                true => LineKind::Gap,
                false => page.kind(&buffer, l),
            })
            .collect()
    }

    #[test]
    fn one_blank_line_is_only_space() {
        use LineKind::*;
        assert_eq!(
            kinds("# 题\n\n文\n\n> 引"),
            [Heading(1), Gap, Text, Gap, Quote]
        );
    }

    #[test]
    fn a_new_paragraph_has_a_row_at_its_final_place() {
        use LineKind::*;
        // After Enter at the end, and then with the first word typed.
        assert_eq!(kinds("文\n\n"), [Text, Gap, Blank]);
        assert_eq!(kinds("文\n\n字"), [Text, Gap, Text]);
        // After Enter between two paragraphs.
        assert_eq!(kinds("文\n\n\n\n文"), [Text, Gap, Blank, Gap, Text]);
        assert_eq!(kinds("文\n\n字\n\n文"), [Text, Gap, Text, Gap, Text]);
        assert_eq!(kinds("文\n"), [Text, Gap]);
        assert_eq!(kinds(""), [Blank]);
    }

    #[test]
    fn blank_lines_in_code_are_kept() {
        use LineKind::*;
        assert_eq!(kinds("```\na\n\nb\n```"), [Code; 5]);
        assert_eq!(kinds("---\na: 1\n\nb: 2\n---\n文")[..5], [FrontMatter; 5]);
    }

    #[test]
    fn a_heading_waits_for_its_space() {
        use LineKind::*;
        assert_eq!(kinds("#"), [Text]);
        assert_eq!(kinds("#写作"), [Tags]);
        assert_eq!(kinds("# "), [Heading(1)]);
        assert_eq!(kinds("标题\n==="), [Heading(1), Text]);
    }

    fn spec(text: &str, caret: usize) -> LineSpec {
        let buffer = Buffer::open(text.as_bytes()).unwrap();
        spec_in(&mut Page::new(&buffer), &buffer, caret)
    }

    fn spec_in(page: &mut Page, buffer: &Buffer, caret: usize) -> LineSpec {
        let focus = Focus {
            caret,
            selection: caret..caret,
            marked: None,
            found: None,
            is_reading: false,
            lit: Some(0..=0),
        };
        page.spec(buffer, &focus, buffer.len_lines() - 1, 100.0)
    }

    #[test]
    fn marks_show_when_the_caret_touches_them() {
        let text = "x\n\n先**写**下";
        let at = text.find("**").unwrap() - "x\n\n".len();
        let away = spec(text, 0);
        assert_eq!(away.hidden, [at..at + 2, at + 5..at + 7]);
        let near = spec(text, text.find("写").unwrap());
        assert!(near.hidden.is_empty());
        assert!(near.looks.contains(&(at..at + 2, Look::MARK)));
    }

    #[test]
    fn marks_show_when_they_have_changed() {
        let of = |old: &str, new: &str| {
            let compared = Comparison::of(old, new);
            let buffer = Buffer::open(compared.text.as_bytes()).unwrap();
            let mut page = Page::new(&buffer);
            page.compared = compared.into();
            spec_in(&mut page, &buffer, 0)
        };
        let bold = of("x\n\n先 **写** 下", "x\n\n先 写 下");
        assert_eq!(
            (bold.text.as_str(), &bold.hidden[..]),
            ("先 **写** 下", &[][..])
        );
        let removed = |spec: &LineSpec, r: Range<usize>| spec.looks.contains(&(r, Look::REMOVED));
        assert!(removed(&bold, 4..6) && removed(&bold, 9..11));
        // What is around a change stays as it is.
        assert_eq!(of("x\n\n先 **写** 下", "x\n\n再 **写** 下").hidden.len(), 2);

        assert!(
            of("x\n\n题", "x\n\n# 题").active,
            "a title shows no mark by itself"
        );
        assert!(!of("x\n\n# 题", "x\n\n# 目").active);
        assert!(of("x\n\n---", "x").active);
    }

    #[test]
    fn lines_that_are_not_lit_are_dim() {
        assert!(!spec("甲", 0).dim);
        assert!(spec("甲\n\n乙", 0).dim);
    }

    #[test]
    fn a_heading_or_quote_prefix_is_not_hidden_text() {
        assert!(spec("x\n\n## 标题", 0).hidden.is_empty());
        assert!(spec("x\n\n> 引", 0).hidden.is_empty());
        assert!(spec("x\n\n![图](a.png)", 0).hidden.is_empty());
    }

    #[test]
    fn a_rule_after_other_text_is_not_front_matter() {
        let s = spec("x\n\n---", 0);
        assert_eq!((s.kind, s.active), (LineKind::Rule, false));
        assert!(spec("x\n\n---", 5).active);
    }
}
