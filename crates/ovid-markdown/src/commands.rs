//! The format bar's Home commands as minimal text edits: each
//! command touches only the delimiters and line prefixes it adds or
//! removes, never re-serializes, and never adds or removes a line break, so
//! CRLF files stay CRLF.
//!
//! Every command works on `region`: the whole lines (without the last
//! line's terminator) that the selection touches, starting at Document
//! offset `base`. It returns the edits in Document offsets, and where the
//! selection goes afterwards.

use crate::dialect_options;
use crate::outline::defined_elsewhere;
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Bold,
    Italic,
    Strikethrough,
    InlineCode,
    ClearFormatting,
    /// Make the words a link, with the caret where its address goes. If they
    /// are in one, select its address.
    Link,
    /// Give the selected lines this heading level, or make them paragraphs if
    /// it is 0 or they all have it.
    Heading(u8),
    /// Quote all of `region`, or take the marks away if all of it is quoted.
    /// Only a part of a paragraph or of code would fall out of it.
    Blockquote,
    BulletedList,
    NumberedList,
    TaskList,
    Indent,
    Outdent,
}

/// Replace `range` (Document offsets) with `text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    pub range: Range<usize>,
    pub text: String,
}

/// What a command does: edits sorted by position, not overlapping and no two
/// at one place, and the selection afterwards (offsets in the edited text).
/// With no edits, only the caret moves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub edits: Vec<TextEdit>,
    pub anchor: usize,
    pub caret: usize,
}

impl Outcome {
    /// The smallest range of the old text covering every edit, and what
    /// replaces it, so a caller can apply the command as one replacement.
    /// Bytes between the edits are copied from `region` unchanged.
    pub fn splice(&self, region: &str, base: usize) -> Option<(Range<usize>, String)> {
        let first = self.edits.first()?;
        let last = self.edits.last()?;
        let (start, end) = (first.range.start, last.range.end);
        // Edits must be in order, not inverted, and inside the region.
        if end.checked_sub(base)? > region.len() {
            return None;
        }
        let mut out = String::new();
        let mut at = start;
        for e in &self.edits {
            if e.range.start < at || e.range.end < e.range.start {
                return None;
            }
            out.push_str(region.get(at.checked_sub(base)?..e.range.start - base)?);
            out.push_str(&e.text);
            at = e.range.end;
        }
        Some((start..end, out))
    }
}

/// Run `cmd` on the selection `anchor`/`caret`, but not on the lines that
/// start at `untouched` (Document offsets, in order), such as those of a code
/// block. `region` is whole blocks, as a line alone doesn't say what the marks
/// in it are. `None` when the command changes nothing, or the offsets do not
/// fit `region` (out of bounds or not on a char boundary).
pub fn apply(
    cmd: Command,
    region: &str,
    base: usize,
    anchor: usize,
    caret: usize,
    untouched: &[usize],
) -> Option<Outcome> {
    let sel = anchor.min(caret)..anchor.max(caret);
    let ok = |o: usize| o >= base && region.is_char_boundary(o - base);
    // Offsets past `region` must not overflow (`lines` steps one past it).
    if base.checked_add(region.len() + 1).is_none() || !ok(sel.start) || !ok(sel.end) {
        return None;
    }
    let mut lines = lines(region, base, &sel);
    lines.retain(|l| untouched.binary_search(&l.start).is_err());
    if lines.is_empty() {
        return None;
    }
    let edits = match cmd {
        Command::Bold => return toggle_inline(Inline::Bold, region, base, &lines, &sel, caret),
        Command::Italic => return toggle_inline(Inline::Italic, region, base, &lines, &sel, caret),
        Command::Strikethrough => {
            return toggle_inline(Inline::Strike, region, base, &lines, &sel, caret)
        }
        Command::InlineCode => {
            return toggle_inline(Inline::Code, region, base, &lines, &sel, caret)
        }
        Command::Link => return link(region, base, &lines, &sel),
        Command::ClearFormatting => clear_formatting(region, base, &sel),
        Command::Heading(level) => set_heading(&lines, level.min(6)),
        Command::Blockquote => {
            let all = base..base + region.len();
            toggle_quote(&self::lines(region, base, &all))
        }
        Command::BulletedList => toggle_list(&lines, ListKind::Bullet),
        Command::NumberedList => toggle_list(&lines, ListKind::Numbered),
        Command::TaskList => toggle_list(&lines, ListKind::Task),
        Command::Indent => indent(&lines, true),
        Command::Outdent => indent(&lines, false),
    };
    if edits.is_empty() {
        return None;
    }
    // A caret at an insertion point moves past what was inserted there.
    let (anchor, caret) = if anchor == caret {
        let c = map(&edits, caret, true);
        (c, c)
    } else {
        // A selection keeps what was inserted at its start inside it.
        let at = |p: usize| map(&edits, p, p != sel.start);
        (at(anchor), at(caret))
    };
    Some(Outcome {
        edits,
        anchor,
        caret,
    })
}

/// Where `pos` lands after `edits`. A position inside a replaced range
/// moves into the replacement; one at a pure insertion moves past it if
/// `after`.
pub fn map(edits: &[TextEdit], pos: usize, after: bool) -> usize {
    let mut delta: isize = 0;
    for ed in edits {
        let (s, e, n) = (ed.range.start, ed.range.end, ed.text.len());
        if e < pos || (e == pos && (s < e || after)) {
            delta += n as isize - (e - s) as isize;
        } else if s < pos {
            return (s as isize + delta) as usize + (pos - s).min(n);
        } else {
            break;
        }
    }
    (pos as isize + delta) as usize
}

/// One line of the region: its Document offset and text without the
/// terminator.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Line<'a> {
    pub(crate) start: usize,
    pub(crate) text: &'a str,
}

impl Line<'_> {
    pub(crate) fn end(&self) -> usize {
        self.start + self.text.len()
    }

    pub(crate) fn is_blank(&self) -> bool {
        self.text.bytes().all(|b| b == b' ' || b == b'\t')
    }
}

/// The region's lines that the selection touches. A non-empty selection
/// ending at the very start of a line (a triple-click) leaves that line out.
pub(crate) fn lines<'a>(region: &'a str, base: usize, sel: &Range<usize>) -> Vec<Line<'a>> {
    let mut out = vec![];
    let mut start = base;
    for raw in region.split('\n') {
        let text = raw.strip_suffix('\r').unwrap_or(raw);
        let line = Line { start, text };
        let touches = line.start <= sel.end
            && sel.start <= line.end()
            && !(sel.start < sel.end && sel.end == line.start);
        if touches {
            out.push(line);
        }
        start += raw.len() + 1;
    }
    out
}

/// A line's Markdown prefixes, as byte offsets within the line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Anatomy {
    /// After the block quote markers (and the one space each may take).
    pub(crate) quote_end: usize,
    /// After the indentation that follows the quote markers.
    pub(crate) indent_end: usize,
    /// A list marker: its range, and whether it is ordered.
    pub(crate) marker: Option<(Range<usize>, bool)>,
    /// After the marker and the spaces following it.
    pub(crate) marker_end: usize,
    /// A task box `[ ]` plus the space after it.
    pub(crate) task: Option<Range<usize>>,
    /// An ATX heading's `#`s plus the spaces after them.
    pub(crate) heading: Option<Range<usize>>,
    /// Where the line's inline content starts.
    pub(crate) content: usize,
}

fn spaces(b: &[u8], from: usize) -> usize {
    b.get(from..).map_or(0, |t| {
        t.iter().take_while(|&&c| c == b' ' || c == b'\t').count()
    })
}

/// A thematic break such as `---` or `* * *`, which is not a list item.
fn is_rule(rest: &[u8]) -> bool {
    let mut kind = None;
    let mut n = 0;
    for &c in rest {
        match c {
            b' ' | b'\t' => {}
            b'-' | b'*' | b'_' if kind.is_none_or(|k| k == c) => {
                kind = Some(c);
                n += 1;
            }
            _ => return false,
        }
    }
    n >= 3
}

pub(crate) fn anatomy(line: &str) -> Anatomy {
    let b = line.as_bytes();
    let mut a = Anatomy::default();
    // Quote markers: up to three spaces, `>`, and one optional space.
    loop {
        let lead = b
            .get(a.quote_end..)
            .map_or(0, |t| t.iter().take(3).take_while(|&&c| c == b' ').count());
        if b.get(a.quote_end + lead) != Some(&b'>') {
            break;
        }
        a.quote_end += lead + 1;
        if matches!(b.get(a.quote_end), Some(b' ' | b'\t')) {
            a.quote_end += 1;
        }
    }
    a.indent_end = a.quote_end + spaces(b, a.quote_end);
    let mut at = a.indent_end;
    let rest = b.get(at..).unwrap_or_default();
    let ends_marker = |i: usize| matches!(b.get(i), None | Some(b' ' | b'\t'));
    if !is_rule(rest) {
        let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
        if matches!(rest.first(), Some(b'-' | b'*' | b'+')) && ends_marker(at + 1) {
            a.marker = Some((at..at + 1, false));
        } else if (1..=9).contains(&digits)
            && matches!(rest.get(digits), Some(b'.' | b')'))
            && ends_marker(at + digits + 1)
        {
            a.marker = Some((at..at + digits + 1, true));
        }
    }
    if let Some((m, _)) = &a.marker {
        at = m.end + spaces(b, m.end).min(4);
        let task = b.get(at..at + 3);
        if matches!(task, Some(b"[ ]" | b"[x]" | b"[X]")) && ends_marker(at + 3) {
            let end = at + 3 + usize::from(b.get(at + 3).is_some());
            a.task = Some(at..end);
            at = end;
        }
    }
    a.marker_end = at;
    let hashes = b
        .get(at..)
        .map_or(0, |t| t.iter().take_while(|&&c| c == b'#').count());
    // An ATX heading may be indented by up to three spaces on its own.
    if (1..=6).contains(&hashes)
        && ends_marker(at + hashes)
        && (a.marker.is_some() || at - a.quote_end <= 3)
    {
        let end = at + hashes + spaces(b, at + hashes);
        a.heading = Some(at..end);
        at = end;
    }
    a.content = at;
    a
}

fn edit(line: &Line, range: Range<usize>, text: impl Into<String>) -> TextEdit {
    TextEdit {
        range: line.start + range.start..line.start + range.end,
        text: text.into(),
    }
}

/// The non-blank lines from the first to the last one selected, blank
/// lines between them included.
pub(crate) fn span<'a, 'b>(lines: &'b [Line<'a>]) -> &'b [Line<'a>] {
    let first = lines.iter().position(|l| !l.is_blank());
    let last = lines.iter().rposition(|l| !l.is_blank());
    match (first, last) {
        (Some(f), Some(l)) => &lines[f..=l],
        _ => &[],
    }
}

fn set_heading(lines: &[Line], level: u8) -> Vec<TextEdit> {
    let has_it = |l: &Line| {
        let marks = anatomy(l.text).heading.and_then(|h| l.text.get(h));
        marks.is_some_and(|m| m.trim_end().len() == level as usize)
    };
    let level = match lines.iter().filter(|l| !l.is_blank()).all(has_it) {
        true => 0,
        false => level,
    };
    let want = if level == 0 {
        String::new()
    } else {
        format!("{} ", "#".repeat(level as usize))
    };
    let mut edits = vec![];
    for l in lines.iter().filter(|l| !l.is_blank()) {
        let a = anatomy(l.text);
        match a.heading {
            Some(h) => {
                let hashes = l.text.get(h.clone()).map_or(0, |t| t.trim_end().len());
                if hashes != level as usize {
                    // Keep the user's spacing after the `#`s when the
                    // level changes; drop it with them when they go.
                    let keep = if level == 0 { h.end } else { h.start + hashes };
                    let text = if level == 0 {
                        String::new()
                    } else {
                        "#".repeat(level as usize)
                    };
                    edits.push(edit(l, h.start..keep, text));
                }
            }
            None if level > 0 => edits.push(edit(l, a.content..a.content, want.clone())),
            None => {}
        }
    }
    edits
}

fn toggle_quote(lines: &[Line]) -> Vec<TextEdit> {
    let lines = span(lines);
    let quoted = lines
        .iter()
        .filter(|l| !l.is_blank())
        .all(|l| anatomy(l.text).quote_end > 0);
    let mut edits = vec![];
    for l in lines {
        if quoted {
            // Remove the outermost `>` and the space after it.
            let b = l.text.as_bytes();
            if let Some(gt) = b.iter().take(4).position(|&c| c == b'>') {
                let sp = usize::from(matches!(b.get(gt + 1), Some(b' ' | b'\t')));
                edits.push(edit(l, gt..gt + 1 + sp, ""));
            }
        } else {
            // With a space of its own, so that taking it away leaves any others.
            let mark = if l.text.is_empty() { ">" } else { "> " };
            edits.push(edit(l, 0..0, mark));
        }
    }
    edits
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Bullet,
    Numbered,
    Task,
}

fn toggle_list(lines: &[Line], kind: ListKind) -> Vec<TextEdit> {
    let targets: Vec<(Line, Anatomy)> = lines
        .iter()
        .filter(|l| !l.is_blank())
        .map(|l| (*l, anatomy(l.text)))
        .collect();
    let is = |a: &Anatomy| match kind {
        ListKind::Bullet => matches!(a.marker, Some((_, false))) && a.task.is_none(),
        ListKind::Numbered => matches!(a.marker, Some((_, true))) && a.task.is_none(),
        ListKind::Task => a.task.is_some(),
    };
    let mut edits = vec![];
    if !targets.is_empty() && targets.iter().all(|(_, a)| is(a)) {
        // Off: back to plain paragraphs.
        for (l, a) in &targets {
            if let Some((m, _)) = &a.marker {
                edits.push(edit(l, m.start..a.marker_end, ""));
            }
        }
        return edits;
    }
    let mut n = 0usize;
    for (l, a) in &targets {
        n += 1;
        match (kind, &a.marker) {
            (ListKind::Bullet, Some((m, ordered))) => {
                if *ordered {
                    edits.push(edit(l, m.clone(), "-"));
                }
                if let Some(t) = &a.task {
                    edits.push(edit(l, t.clone(), ""));
                }
            }
            (ListKind::Numbered, Some((m, ordered))) => {
                if !*ordered {
                    edits.push(edit(l, m.clone(), format!("{n}.")));
                }
                if let Some(t) = &a.task {
                    edits.push(edit(l, t.clone(), ""));
                }
            }
            (ListKind::Task, Some((m, _))) => {
                if a.task.is_none() {
                    // A marker at the end of the line has no space after it.
                    let at = a.marker_end;
                    let text = if at == m.end { " [ ] " } else { "[ ] " };
                    edits.push(edit(l, at..at, text));
                }
            }
            (kind, None) => {
                let text = match kind {
                    ListKind::Bullet => "- ".to_string(),
                    ListKind::Numbered => format!("{n}. "),
                    ListKind::Task => "- [ ] ".to_string(),
                };
                edits.push(edit(l, a.indent_end..a.indent_end, text));
            }
        }
    }
    edits
}

/// Nest list items one level deeper, or bring them one level out. The step
/// is the width of the first selected item's marker and its spacing, which
/// is how far a child item must be indented under a sibling like it. Lines
/// with no list item among them are left alone.
pub(crate) fn indent(lines: &[Line], deeper: bool) -> Vec<TextEdit> {
    let targets: Vec<(Line, Anatomy)> = lines
        .iter()
        .filter(|l| !l.is_blank())
        .map(|l| (*l, anatomy(l.text)))
        .collect();
    let Some(step) = targets.iter().find_map(|(_, a)| {
        let (m, _) = a.marker.as_ref()?;
        let after = a.task.as_ref().map_or(a.marker_end, |t| t.start);
        // At least the marker and one space; a 3+ digit marker needs more
        // than 4 (`100. ` is 5), so no upper clamp.
        Some((after - m.start).max(m.len() + 1))
    }) else {
        return vec![];
    };
    let mut edits = vec![];
    for (l, a) in &targets {
        let at = a.quote_end;
        if deeper {
            edits.push(edit(l, at..at, " ".repeat(step)));
        } else {
            let b = l.text.as_bytes();
            let n = if b.get(at) == Some(&b'\t') {
                1
            } else {
                b.get(at..).map_or(0, |t| {
                    t.iter().take(step).take_while(|&&c| c == b' ').count()
                })
            };
            if n > 0 {
                edits.push(edit(l, at..at + n, ""));
            }
        }
    }
    edits
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Inline {
    Bold,
    Italic,
    Strike,
    Link,
    Code,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// An inline styled span in the region: its whole range and its content,
/// in region offsets. The delimiters are the two ranges between them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Styled {
    style: Inline,
    outer: Range<usize>,
    inner: Range<usize>,
}

impl Styled {
    fn delimiters(&self) -> [Range<usize>; 2] {
        [
            self.outer.start..self.inner.start,
            self.inner.end..self.outer.end,
        ]
    }
}

/// An open container while walking the parse: the styled span it starts
/// (if any), and the extent of its content so far.
type Open = (Option<(Inline, Range<usize>)>, Option<Range<usize>>);

/// Every bold, italic, strikethrough and inline code span in `region`, as
/// pulldown-cmark parses it, so a command and the format bar's
/// flags agree on what is styled.
fn styled_spans(region: &str) -> Vec<Styled> {
    // Open containers: the styled span they start (if any), and the
    // extent of their content so far.
    let mut stack: Vec<Open> = vec![];
    let mut out = vec![];
    let widen = |stack: &mut Vec<Open>, r: &Range<usize>| {
        if let Some((_, inner)) = stack.last_mut() {
            *inner = Some(match inner.take() {
                Some(i) => i.start.min(r.start)..i.end.max(r.end),
                None => r.clone(),
            });
        }
    };
    for (ev, r) in Parser::new_ext(region, dialect_options()).into_offset_iter() {
        match ev {
            Event::Start(tag) => {
                widen(&mut stack, &r);
                let style = match tag {
                    Tag::Strong => Some(Inline::Bold),
                    Tag::Emphasis => Some(Inline::Italic),
                    Tag::Strikethrough => Some(Inline::Strike),
                    _ => None,
                };
                stack.push((style.map(|s| (s, r.clone())), None));
            }
            Event::End(_) => {
                if let Some((Some((style, outer)), Some(inner))) = stack.pop() {
                    out.push(Styled {
                        style,
                        outer,
                        inner,
                    });
                }
            }
            Event::Code(_) => {
                widen(&mut stack, &r);
                let t = region.as_bytes().get(r.clone()).unwrap_or_default();
                let n = t.iter().take_while(|&&c| c == b'`').count();
                let body = t.get(n..t.len().saturating_sub(n)).unwrap_or_default();
                // One space of padding each side is part of the syntax.
                let pad = usize::from(
                    body.len() >= 2
                        && body.first() == Some(&b' ')
                        && body.last() == Some(&b' ')
                        && body.iter().any(|&c| c != b' '),
                );
                if n > 0 && t.len() >= 2 * (n + pad) {
                    out.push(Styled {
                        style: Inline::Code,
                        outer: r.clone(),
                        inner: r.start + n + pad..r.end - n - pad,
                    });
                }
            }
            _ => widen(&mut stack, &r),
        }
    }
    out
}

/// For each segment (sorted, from the selected lines in order), the
/// innermost span holding it, in one sweep: spans of one style are nested
/// or apart, never crossing, so the open spans at a point form a stack.
/// `spans` is sorted by start, outermost first on ties.
fn holders<'a>(spans: &'a [Styled], segs: &[Range<usize>]) -> Vec<Option<&'a Styled>> {
    let holds = |sp: &Styled, seg: &Range<usize>| {
        if seg.is_empty() {
            sp.outer.start < seg.start && seg.start < sp.outer.end
        } else {
            sp.outer.start <= seg.start && seg.end <= sp.outer.end
        }
    };
    let mut stack: Vec<&Styled> = vec![];
    let mut next = 0;
    let mut out = vec![];
    for seg in segs {
        while let Some(sp) = spans.get(next).filter(|sp| sp.outer.start <= seg.start) {
            // Spans that ended before this one starts can hold nothing
            // further on.
            while stack.last().is_some_and(|t| t.outer.end <= sp.outer.start) {
                stack.pop();
            }
            stack.push(sp);
            next += 1;
        }
        while stack.last().is_some_and(|t| t.outer.end < seg.start) {
            stack.pop();
        }
        out.push(stack.iter().rev().copied().find(|sp| holds(sp, seg)));
    }
    out
}

/// Deletions of `ranges` (region offsets), merged where they touch.
fn deletions(mut ranges: Vec<Range<usize>>, base: usize) -> Vec<TextEdit> {
    ranges.retain(|r| !r.is_empty());
    ranges.sort_by_key(|r| (r.start, r.end));
    let mut edits: Vec<TextEdit> = vec![];
    for r in ranges {
        let r = r.start + base..r.end + base;
        match edits.last_mut() {
            Some(last) if r.start <= last.range.end => {
                last.range.end = last.range.end.max(r.end);
            }
            _ => edits.push(TextEdit {
                range: r,
                text: String::new(),
            }),
        }
    }
    edits
}

/// Where a caret at `c`, in the closing run of text both bold and italic
/// (`***word***`), goes to end `style`, or to go back to it once ended. In
/// one run, which delimiter closes what is settled by what is typed
/// between, whichever span the parse puts outside: with one `*` behind the
/// caret it is out of the italic, with two out of the bold, with three out
/// of both.
fn in_shared_run(style: Inline, spans: &[Styled], region: &str, c: usize) -> Option<usize> {
    let n = match style {
        Inline::Bold => 2,
        Inline::Italic => 1,
        _ => return None,
    };
    let both = |sp: &&Styled| matches!(sp.style, Inline::Bold | Inline::Italic);
    let mark = |sp: &Styled| region.as_bytes().get(sp.inner.end);
    spans.iter().filter(both).find_map(|inner| {
        let closed = c.checked_sub(inner.inner.end).filter(|&k| k <= 3)?;
        spans.iter().filter(both).find(|sp| {
            sp.style != inner.style && sp.inner == inner.outer && mark(sp) == mark(inner)
        })?;
        let on = match style {
            Inline::Bold => closed < 2,
            _ => closed % 2 == 0,
        };
        if on {
            return Some(c + n);
        }
        // After all of it, a word that follows is the one meant.
        let word = region.get(c..)?.chars().next().is_some_and(is_word);
        (closed < 3 || !word).then(|| c - n)
    })
}

/// Where a caret at `c` goes to end `style`: past the closing delimiter of
/// the span whose text it is at the end of. `None` when it is not at the
/// end of one.
fn past_end(style: Inline, spans: &[Styled], c: usize) -> Option<usize> {
    let sp = spans
        .iter()
        .filter(|sp| sp.style == style && sp.inner.start < c && c < sp.outer.end)
        .min_by_key(|sp| sp.outer.len())?;
    // Only the closing delimiters of spans inside it may be in between.
    let mut at = c;
    while at < sp.inner.end {
        at = spans
            .iter()
            .filter(|t| t.inner.end == at && t.outer.end <= sp.inner.end)
            .map(|t| t.outer.end)
            .find(|&end| end > at)?;
    }
    Some(sp.outer.end)
}

/// A caret at the end of styled text: the text stays styled, and what is
/// typed next is not. Just after the span it goes back in, to continue it.
/// `None` elsewhere, where the command wraps or unwraps a word. `spans` are
/// `region`'s.
fn step_over_end(
    style: Inline,
    spans: &[Styled],
    region: &str,
    base: usize,
    caret: usize,
) -> Option<Outcome> {
    let c = caret.checked_sub(base)?;
    let outcome = |edits, to: usize| Outcome {
        edits,
        anchor: to + base,
        caret: to + base,
    };
    let step = |spans: &[Styled], region: &str, c: usize| {
        in_shared_run(style, spans, region, c).or_else(|| past_end(style, spans, c))
    };
    if let Some(to) = step(spans, region, c) {
        return Some(outcome(vec![], to));
    }
    let (before, after) = region.split_at_checked(c)?;
    if !after.chars().next().is_some_and(is_word) {
        if let Some(sp) = spans
            .iter()
            .find(|sp| sp.style == style && sp.outer.end == c)
        {
            return Some(outcome(vec![], sp.inner.end));
        }
    }
    // `**word |**` is not bold: a closing delimiter can't follow a space.
    // The space typed goes outside. Not where the space is code, or the
    // text at the caret, or starting there, has the style as it is.
    if !after.starts_with(['*', '_', '~'])
        || spans.iter().any(|sp| {
            (sp.style == style || sp.style == Inline::Code)
                && sp.outer.start <= c
                && c < sp.outer.end
        })
    {
        return None;
    }
    let text = before.trim_end_matches([' ', '\t']);
    let space = before.get(text.len()..).filter(|s| !s.is_empty())?;
    let trimmed = format!("{text}{after}");
    let to = step(&styled_spans(&trimmed), &trimmed, text.len()).filter(|&to| to > text.len())?
        + space.len();
    let edits = vec![
        TextEdit {
            range: text.len() + base..c + base,
            text: String::new(),
        },
        TextEdit {
            range: to + base..to + base,
            text: space.to_string(),
        },
    ];
    Some(outcome(edits, to))
}

/// The part of `range` from `content` on, without the spaces around it
/// (region offsets).
fn words_in(region: &str, content: usize, range: Range<usize>) -> Range<usize> {
    let start = range.start.max(content);
    let text = region.get(start..range.end).unwrap_or_default();
    let start = start + text.len() - text.trim_start().len();
    start..start + text.trim().len()
}

/// What puts `open` and `close` around `range`.
fn around(range: Range<usize>, open: &str, close: &str) -> Vec<TextEdit> {
    let insert = |at: usize, text: String| TextEdit {
        range: at..at,
        text,
    };
    match range.is_empty() {
        true => vec![insert(range.start, format!("{open}{close}"))],
        false => vec![
            insert(range.start, open.into()),
            insert(range.end, close.into()),
        ],
    }
}

/// `range` together with all of those `spans` that it overlaps.
///
/// This looks at every span for each line, which only takes long with thousands
/// of lines that all have some.
fn with_all<'a>(spans: impl Iterator<Item = &'a Styled>, mut range: Range<usize>) -> Range<usize> {
    for Styled { outer, .. } in spans {
        if outer.start < range.end && range.start < outer.end {
            range = range.start.min(outer.start)..range.end.max(outer.end);
        }
    }
    range
}

/// `words` without the punctuation at an end that has a letter right outside:
/// marks between the two don't work, as in `说**“好”**吧`, but `说“**好**”吧` does.
fn off_punctuation(region: &str, words: Range<usize>) -> Range<usize> {
    let is_letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    // An accent that is stored apart is neither, and stays with its letter.
    let is_punctuation = |c: char| {
        let is_wide = matches!(c, '\u{2010}'..='\u{303f}' | '\u{ff00}'..='\u{ffef}');
        c.is_ascii_punctuation() || is_wide && !c.is_alphanumeric()
    };
    let (before, rest) = region.split_at(words.start);
    let (text, after) = rest.split_at(words.len());
    let mut inner = text;
    if is_letter(before.chars().next_back()) {
        inner = inner.strip_prefix(is_punctuation).unwrap_or(inner);
        inner = inner.trim_start();
    }
    let start = words.start + text.len() - inner.len();
    if is_letter(after.chars().next()) {
        inner = inner.strip_suffix(is_punctuation).unwrap_or(inner);
        inner = inner.trim_end();
    }
    start..start + inner.len()
}

/// What one reads of `text`: each character, and whatever else there is, with
/// its place and whether it is bold, italic, struck out, and in a link that has
/// no address yet.
fn reading(text: &str) -> Vec<(usize, String, [bool; 4])> {
    let mut on = vec![];
    let mut out = vec![];
    for (event, r) in Parser::new_ext(text, dialect_options()).into_offset_iter() {
        let styles = [Inline::Bold, Inline::Italic, Inline::Strike, Inline::Link];
        let styles = styles.map(|s| on.contains(&s));
        match event {
            Event::Start(Tag::Strong) => on.push(Inline::Bold),
            Event::Start(Tag::Emphasis) => on.push(Inline::Italic),
            Event::Start(Tag::Strikethrough) => on.push(Inline::Strike),
            Event::Start(Tag::Link { dest_url, .. }) if dest_url.is_empty() => {
                on.push(Inline::Link);
            }
            Event::End(TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough) => {
                on.pop();
            }
            Event::End(TagEnd::Link) if on.last() == Some(&Inline::Link) => {
                on.pop();
            }
            Event::Text(t) => {
                let chars = t.char_indices();
                out.extend(chars.map(|(i, c)| (r.start + i, c.to_string(), styles)));
            }
            _ => out.push((r.start, format!("{event:?}"), styles)),
        }
    }
    out
}

/// What gives `words` the style, if it does that and nothing else. Marks that
/// don't work, as between a letter and the backtick of code, are only more text,
/// and others would break an image, a link or marks that are there already.
fn marks(
    style: Inline,
    region: &str,
    base: usize,
    spans: &[Styled],
    words: &Range<usize>,
) -> Option<Vec<TextEdit>> {
    let (before, rest) = region.split_at(words.start);
    let (text, after) = rest.split_at(words.len());
    let (open, close) = delimiters(style, text);
    let mut edits = around(words.start + base..words.end + base, &open, &close);
    // In code, all marks are text: that is what it is for.
    if style == Inline::Code {
        return Some(edits);
    }
    // One pair does for all of the words.
    let same = spans.iter().filter(|s| s.style == style);
    let inside = same.filter(|s| words.start <= s.outer.start && s.outer.end <= words.end);
    let inside = deletions(inside.flat_map(Styled::delimiters).collect(), base);
    edits.splice(1..1, inside);
    let out = Outcome {
        edits,
        anchor: 0,
        caret: 0,
    };
    let (_, marked) = out.splice(region, base)?;

    // Their line is enough to see what the marks do, with whatever goes on in
    // it from another one. If it is indented, it would be code by itself.
    let line = before.rfind('\n').map_or(0, |i| i + 1)
        ..after.find('\n').map_or(region.len(), |i| words.end + i);
    let line = with_all(spans.iter(), line);
    let before = region.get(line.start..words.start)?.trim_start();
    let after = region.get(words.end..line.end)?;
    let was = reading(&format!("{before}{text}{after}"));
    let is = reading(&format!("{before}{marked}{after}"));
    let marked = before.len() + open.len()..before.len() + marked.len() - close.len();
    let only_that = was.len() == is.len()
        && was.iter().zip(&is).all(|((_, what, had), (at, now, has))| {
            let mut wanted = *had;
            wanted[style as usize] |= marked.contains(at);
            what == now && wanted == *has
        });
    only_that.then_some(out.edits)
}

fn link(region: &str, base: usize, lines: &[Line], sel: &Range<usize>) -> Option<Outcome> {
    // The words of a link are in one block, and here in one line of it.
    let [line] = lines else { return None };
    let content = line.start - base + anatomy(line.text).content;
    let mut words = words_in(
        region,
        content,
        sel.start - base..sel.end.min(line.end()) - base,
    );
    let parser =
        Parser::new_with_broken_link_callback(region, dialect_options(), Some(defined_elsewhere));
    // The link that is open, and the end of what is in it so far.
    let mut open: Option<(Range<usize>, usize)> = None;
    for (event, r) in parser.into_offset_iter() {
        match (event, &mut open) {
            (Event::Start(Tag::Link { .. }), _) => open = Some((r.clone(), r.start + 1)),
            (Event::End(TagEnd::Link), Some((link, end))) => {
                if link.start < words.end && words.start < link.end {
                    let address = region.get(*end..link.end)?;
                    let address = address.strip_prefix("](")?.strip_suffix(')')?;
                    let start = base + *end + 2;
                    return Some(Outcome {
                        edits: vec![],
                        anchor: start,
                        caret: start + address.len(),
                    });
                }
                open = None;
            }
            (_, Some((_, end))) => *end = r.end.max(*end),
            _ => {}
        }
    }
    let spans = styled_spans(region);
    // Marks in inline code would be code too, so all of it is taken.
    words = with_all(spans.iter().filter(|s| s.style == Inline::Code), words);
    if words.start < line.start - base || line.end() - base < words.end {
        return None;
    }
    // One doesn't see whether the marks around the words are selected.
    for span in &spans {
        if words.start <= span.inner.start && span.inner.end <= words.end {
            words = words.start.min(span.outer.start)..words.end.max(span.outer.end);
        }
    }
    let (start, end) = (base + words.start, base + words.end);
    let (edits, caret) = match words.is_empty() {
        true => (around(start..end, "[", "]()"), start + 1),
        false => (marks(Inline::Link, region, base, &spans, &words)?, end + 3),
    };
    Some(Outcome {
        edits,
        anchor: caret,
        caret,
    })
}

fn toggle_inline(
    style: Inline,
    region: &str,
    base: usize,
    lines: &[Line],
    sel: &Range<usize>,
    caret: usize,
) -> Option<Outcome> {
    // Segments in region offsets: the selected text of each line, without
    // the line's Markdown prefixes and surrounding whitespace. With no
    // selection, the word around the caret (possibly empty).
    let mut segs: Vec<Range<usize>> = vec![];
    let empty = sel.is_empty();
    let spans = styled_spans(region);
    if empty {
        if let Some(out) = step_over_end(style, &spans, region, base, caret) {
            return Some(out);
        }
    }
    for l in lines {
        let a = anatomy(l.text);
        let (ls, le) = (l.start - base, l.end() - base);
        let (s, e) = if empty {
            // A caret in the line's prefixes (`# `, `- `) works on the
            // first word of its content.
            let at = (sel.start - base)
                .max(ls + a.content)
                .min(le.max(ls + a.content));
            let left: usize = region
                .get(ls..at)
                .unwrap_or_default()
                .chars()
                .rev()
                .take_while(|&c| is_word(c))
                .map(char::len_utf8)
                .sum();
            let right: usize = region
                .get(at..le)
                .unwrap_or_default()
                .chars()
                .take_while(|&c| is_word(c))
                .map(char::len_utf8)
                .sum();
            (at - left, at + right)
        } else {
            (sel.start.max(l.start) - base, sel.end.min(l.end()) - base)
        };
        let mut words = words_in(region, ls + a.content, s..e);
        if style != Inline::Code {
            // Marks in inline code would be code too, so all of it is taken, and
            // so is all of what has the style already in a part of the words.
            let holds = |s: &Styled| s.outer.start <= words.start && words.end <= s.outer.end;
            let is_taken = |s: &&Styled| s.style == Inline::Code || s.style == style && !holds(s);
            let all = with_all(spans.iter().filter(is_taken), words.clone());
            // Each line has its own marks.
            if all.start < ls || le < all.end {
                continue;
            }
            words = off_punctuation(region, all);
        }
        if empty || !words.is_empty() {
            segs.push(words);
        }
    }
    let seg0 = segs.first().cloned()?;
    let mut same = spans.clone();
    same.retain(|sp| sp.style == style);
    same.sort_by_key(|sp| (sp.outer.start, std::cmp::Reverse(sp.outer.end)));
    let held = holders(&same, &segs);
    let (open0, _) = delimiters(style, region.get(seg0.clone()).unwrap_or_default());
    // A pair just inserted with nothing typed in it (`**|**`): the runs of
    // the delimiter character on each side say whether it holds the style.
    let empty_pair = seg0
        .is_empty()
        .then(|| {
            let b = region.as_bytes();
            let c = *open0.as_bytes().first()?;
            let l = b
                .get(..seg0.start)?
                .iter()
                .rev()
                .take_while(|&&x| x == c)
                .count();
            let r = b.get(seg0.start..)?.iter().take_while(|&&x| x == c).count();
            let n = match style {
                Inline::Bold | Inline::Strike => (l >= 2 && r >= 2).then_some(2),
                Inline::Italic => (l % 2 == 1 && r % 2 == 1).then_some(1),
                Inline::Code => (l >= 1 && l == r).then_some(l),
                Inline::Link => None,
            }?;
            Some(n)
        })
        .flatten();
    let mut edits = match (empty_pair, held[0]) {
        (Some(n), None) => {
            let pair = vec![seg0.start - n..seg0.start, seg0.start..seg0.start + n];
            deletions(pair, base)
        }
        // For what is typed next.
        (None, None) if seg0.is_empty() => {
            let (open, close) = delimiters(style, "");
            around(seg0.start + base..seg0.end + base, &open, &close)
        }
        _ => {
            let without = segs.iter().zip(&held).filter(|(_, by)| by.is_none());
            let new = without.filter_map(|(words, _)| marks(style, region, base, &spans, words));
            new.flatten().collect()
        }
    };
    // All that can have the style has it.
    if edits.is_empty() {
        let mut cut: Vec<_> = held
            .iter()
            .flatten()
            .flat_map(|sp| sp.delimiters())
            .collect();
        cut.dedup();
        edits = deletions(cut, base);
    }
    if edits.is_empty() {
        return None;
    }
    let wrapping = edits.iter().all(|e| e.range.is_empty());
    let (anchor, caret) = if empty {
        let c = sel.start.max(seg0.start + base);
        if wrapping && seg0.is_empty() {
            // A new empty pair: the caret goes between the delimiters.
            let c = seg0.start + base + open0.len();
            (c, c)
        } else {
            // At the word's start, follow the opening delimiter; elsewhere
            // stay before anything inserted at the caret (the closing one).
            let c = map(&edits, c, c == seg0.start + base);
            (c, c)
        }
    } else {
        let first = seg0.start + base;
        let last = segs.last().map_or(seg0.end, |s| s.end) + base;
        let (s, e) = (map(&edits, first, true), map(&edits, last, false));
        if caret >= sel.end {
            (s, e)
        } else {
            (e, s)
        }
    };
    Some(Outcome {
        edits,
        anchor,
        caret,
    })
}

/// The delimiters that give `text` the style.
fn delimiters(style: Inline, text: &str) -> (String, String) {
    match style {
        Inline::Bold => ("**".into(), "**".into()),
        Inline::Italic => ("*".into(), "*".into()),
        Inline::Strike => ("~~".into(), "~~".into()),
        Inline::Link => ("[".into(), "]()".into()),
        Inline::Code => {
            // A fence longer than any backtick run inside, padded when the
            // text starts or ends with a backtick.
            let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
            let fence = "`".repeat(longest + 1);
            let pad = if text.starts_with('`') || text.ends_with('`') {
                " "
            } else {
                ""
            };
            (format!("{fence}{pad}"), format!("{pad}{fence}"))
        }
    }
}

/// Remove the delimiters of bold, italic, strikethrough and inline code
/// spans that the selection overlaps (or that hold the caret), keeping
/// their text.
fn clear_formatting(region: &str, base: usize, sel: &Range<usize>) -> Vec<TextEdit> {
    let (ss, se) = (sel.start - base, sel.end - base);
    let hit = |r: &Range<usize>| {
        if ss == se {
            r.start < ss && ss < r.end
        } else {
            r.start < se && ss < r.end
        }
    };
    let mut cut = vec![];
    for sp in styled_spans(region) {
        if hit(&sp.outer) {
            cut.extend(sp.delimiters());
        }
    }
    deletions(cut, base)
}

#[cfg(test)]
#[allow(clippy::string_slice)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Apply `cmd` to `text` with the selection marked by `{` and `}` (or
    /// a caret `|`), returning the result marked the same way.
    fn run(cmd: Command, marked: &str) -> String {
        let (text, anchor, caret) = unmark(marked);
        run_on(cmd, &text, anchor, caret)
            .map(|(t, a, c)| mark(&t, a, c))
            .unwrap_or_else(|| marked.to_string())
    }

    fn unmark(marked: &str) -> (String, usize, usize) {
        if let Some(c) = marked.find('|') {
            let text = marked.replacen('|', "", 1);
            return (text, c, c);
        }
        let a = marked.find('{').expect("{");
        let text = marked.replacen('{', "", 1);
        let c = text.find('}').expect("}");
        (text.replacen('}', "", 1), a, c)
    }

    fn mark(text: &str, anchor: usize, caret: usize) -> String {
        let mut t = text.to_string();
        if anchor == caret {
            t.insert(caret, '|');
        } else {
            let (s, e) = (anchor.min(caret), anchor.max(caret));
            t.insert(e, '}');
            t.insert(s, '{');
        }
        t
    }

    /// Run on the whole lines the selection touches, as the app does.
    fn run_on(
        cmd: Command,
        text: &str,
        anchor: usize,
        caret: usize,
    ) -> Option<(String, usize, usize)> {
        let (s, e) = (anchor.min(caret), anchor.max(caret));
        let rs = text[..s].rfind('\n').map_or(0, |i| i + 1);
        let re = text[e..].find('\n').map_or(text.len(), |i| e + i);
        let re = if text[..re].ends_with('\r') {
            re - 1
        } else {
            re
        };
        let re = re.max(rs);
        let region = &text[rs..re];
        let out = apply(cmd, region, rs, anchor, caret, &[])?;
        if out.edits.is_empty() {
            return Some((text.to_string(), out.anchor, out.caret));
        }
        let (range, with) = out.splice(region, rs)?;
        let mut t = text.to_string();
        t.replace_range(range, &with);
        Some((t, out.anchor, out.caret))
    }

    #[test]
    fn a_link_waits_for_its_address() {
        for (before, after) in [
            ("我想{先写}下来", "我想[先写](|)下来"),
            ("a {word }b", "a [word](|) b"),
            ("{## Title}", "## [Title](|)"),
            ("- |x", "- [|]()x"),
            // The marks go along, whichever of them are selected.
            ("更愿意**{先写}**。", "更愿意[**先写**](|)。"),
            ("更愿意{**先写}**。", "更愿意[**先写**](|)。"),
            ("更愿意***{先写***}。", "更愿意[***先写***](|)。"),
            ("看{`code`}", "看[`code`](|)"),
            ("看`{abc} def`", "看[`abc def`](|)"),
            ("{看`abc} def`", "[看`abc def`](|)"),
            ("**更愿意{先写}**", "**更愿意[先写](|)**"),
            // One that is there already.
            ("看[这{里}](https://a.b)。", "看[这里]({https://a.b})。"),
            ("看[**这|里**](a \"b\")。", "看[**这里**]({a \"b\"})。"),
            ("看[这里](|)。", "看[这里](|)。"),
            // Not across paragraphs, nor where the address is elsewhere.
            ("{a\n\nb}", "{a\n\nb}"),
            ("<https://{a}.b>", "<https://{a}.b>"),
            ("看[{这里}][a]。", "看[{这里}][a]。"),
            // This is no link.
            ("看[{这里}]。", "看[[这里](|)]。"),
            // It would take the bold off, or be no link.
            ("**重{点**：说明}", "**重{点**：说明}"),
            ("{看] 这里}", "{看] 这里}"),
        ] {
            assert_eq!(run(Command::Link, before), after, "{before}");
        }
    }

    #[test]
    fn marks_go_around_code_and_not_into_it() {
        for (before, after) in [
            ("看 `{code}`。", "看 **{`code`}**。"),
            ("看 `a {b} c`。", "看 **{`a b c`}**。"),
            ("{看`a} b`。", "**{看`a b`}**。"),
            ("看 `co|de`。", "看 **`co|de`**。"),
            // They wouldn't work here.
            ("看`{code}`。", "看`{code}`。"),
            ("看`co|de`。", "看`co|de`。"),
        ] {
            assert_eq!(run(Command::Bold, before), after);
        }
        assert_eq!(run(Command::Bold, "**`{code}`**。"), "{`code`}。");
        assert_eq!(run(Command::InlineCode, "看`{code}`。"), "看{code}。");
    }

    #[test]
    fn marks_beside_chinese_letters_work() {
        for (before, after) in [
            ("他说{“你好”}吧", "他说“**{你好}**”吧"),
            ("他说{你好。}然后", "他说**{你好}**。然后"),
            ("他说{你好。}", "他说**{你好。}**"),
            ("{《书》}里", "**{《书}**》里"),
            ("他{“‘好’”}说", "他“**{‘好’}**”说"),
            ("用{C#}写", "用**{C}**#写"),
            ("他说{\"你好\"}吧", "他说\"**{你好}**\"吧"),
        ] {
            assert_eq!(run(Command::Bold, before), after);
        }
        assert_eq!(run(Command::Bold, "他说{“**你好**”}吧"), "他说“{你好}”吧");
    }

    #[test]
    fn a_style_breaks_nothing_around_it() {
        for text in [
            "看{[这里](a)}。",
            "看{![图](a)}。",
            "看{<https://a.b>}。",
            "看{&amp;}。",
            "{看[这}里](a)。",
        ] {
            assert_eq!(run(Command::Bold, text), text);
        }
        assert_eq!(
            run(Command::Italic, "**bold {words** after}"),
            "**bold {words** after}"
        );
        // Next to spaces, all of this works.
        assert_eq!(run(Command::Bold, "看 {![图](a)}。"), "看 **{![图](a)}**。");
    }

    #[test]
    fn what_is_bold_in_part_becomes_one() {
        for (before, after) in [
            ("用{你**好**吧}了", "用**{你好吧}**了"),
            ("- {**重点**：说明}", "- **{重点：说明}**"),
            ("**bold {words** after}", "**{bold words after}**"),
            ("{a __b__ **c** d}", "**{a b c d}**"),
        ] {
            assert_eq!(run(Command::Bold, before), after);
        }
        assert_eq!(run(Command::Bold, "用**{你好吧}**了"), "用{你好吧}了");
    }

    /// With all of the paragraph, as the page gives it.
    #[test]
    fn what_goes_on_in_the_next_line_is_left_alone() {
        let made = |command, text: &str, words: &str| {
            let at = text.find(words).unwrap();
            apply(command, text, 0, at, at + words.len(), &[]).map(|out| out.edits)
        };
        for words in ["一", "二", "`一\n二`"] {
            for command in [Command::Link, Command::Bold, Command::Italic] {
                assert_eq!(
                    made(command, "看`一\n二`。", words),
                    None,
                    "{command:?} of {words}"
                );
            }
        }
        // This isn't in the code, but by itself its line looks as if it were.
        assert_eq!(made(Command::Bold, "`一\n二`看`三`吧", "三"), None);
        assert_eq!(made(Command::Bold, "**一\n二** 三", "二** 三"), None);
        let italic = made(Command::Italic, "**一\n二三** 四", "三").unwrap();
        assert_eq!(italic.len(), 2);
    }

    #[test]
    fn a_quote_is_all_of_its_blocks() {
        let text = "a\nb\n\n```\nc\n```";
        let quoted = "> a\n> b\n>\n> ```\n> c\n> ```";
        for (from, to) in [(text, quoted), (quoted, text)] {
            let at = from.find('b').unwrap();
            let out = apply(Command::Blockquote, from, 0, at, at + 1, &[]).unwrap();
            let (range, with) = out.splice(from, 0).unwrap();
            let mut now = from.to_string();
            now.replace_range(range, &with);
            assert_eq!(now, to);
        }
    }

    #[test]
    fn bold_wraps_and_unwraps() {
        assert_eq!(run(Command::Bold, "a {word} b"), "a **{word}** b");
        assert_eq!(run(Command::Bold, "a **{word}** b"), "a {word} b");
        assert_eq!(run(Command::Bold, "a {**word**} b"), "a {word} b");
        assert_eq!(run(Command::Bold, "a wo|rd b"), "a **wo|rd** b");
        assert_eq!(run(Command::Bold, "a **wo|rd** b"), "a wo|rd b");
        assert_eq!(run(Command::Bold, "a |word b"), "a **|word** b");
        assert_eq!(run(Command::Bold, "a word| b"), "a **word|** b");
        assert_eq!(run(Command::Bold, "a | b"), "a **|** b");
        assert_eq!(run(Command::Bold, "a **|** b"), "a | b");
        // Found by the Neon review: Italic in an empty Bold pair nests.
        assert_eq!(run(Command::Italic, "a **|** b"), "a ***|*** b");
        assert_eq!(run(Command::Italic, "a ***|*** b"), "a **|** b");
        assert_eq!(run(Command::Bold, "a ***|*** b"), "a *|* b");
        assert_eq!(run(Command::Bold, "a __{word}__ b"), "a {word} b");
        // Found in the app: a caret before a heading's `# ` works on the
        // first word, never inside the prefix.
        assert_eq!(run(Command::InlineCode, "|# Title"), "# `|Title`");
        assert_eq!(run(Command::Bold, "|# "), "# **|**");
        assert_eq!(run(Command::Bold, "- |"), "- **|**");
    }

    /// Issue #134: the command that starts bold text and the one that ends
    /// it are the same key, so at the end of the text it must not take the
    /// bold away.
    #[test]
    fn a_caret_at_the_end_of_styled_text_steps_out_of_it() {
        for (cmd, inside, after) in [
            (Command::Bold, "a **word|** b", "a **word**| b"),
            (Command::Bold, "a **two words!|**", "a **two words!**|"),
            (Command::Bold, "a __word|__ b", "a __word__| b"),
            (Command::Italic, "*word|*", "*word*|"),
            (Command::Strikethrough, "~~word|~~", "~~word~~|"),
            (Command::InlineCode, "`word|`", "`word`|"),
            (Command::InlineCode, "`` a`b`| ``", "`` a`b` ``|"),
            // Through the end of what is inside it.
            (Command::Bold, "**a `b|`**", "**a `b`**|"),
            (Command::Strikethrough, "~~**b|**~~", "~~**b**~~|"),
        ] {
            assert_eq!(run(cmd, inside), after);
        }
        // And back in, to go on with it.
        assert_eq!(run(Command::Bold, "a **word**| b"), "a **word|** b");
        assert_eq!(run(Command::InlineCode, "`word`|"), "`word|`");
        // Not at the end: the word loses it, or gets its own.
        assert_eq!(run(Command::Bold, "**|word**"), "|word");
        assert_eq!(run(Command::Bold, "**one| two**"), "one| two");
        assert_eq!(run(Command::Bold, "**one `x|` two**"), "one `x|` two");
    }

    #[test]
    fn leaving_one_of_two_styles_keeps_the_other() {
        assert_eq!(run(Command::Italic, "***word|***"), "***word*|**");
        assert_eq!(run(Command::Bold, "***word*|**"), "***word***|");
        assert_eq!(run(Command::Bold, "***word|***"), "***word**|*");
        assert_eq!(run(Command::Italic, "***word**|*"), "***word***|");
        // Two runs beside each other: each ends with marks of its own.
        assert_eq!(run(Command::Bold, "**_word|_**"), "**_word_**|");
        assert_eq!(run(Command::Italic, "_**word|**_"), "_**word**_|");
        // The same key goes back, wherever in the run the caret is.
        for text in ["***word***", "___word___"] {
            for cmd in [Command::Bold, Command::Italic] {
                for at in 7..=10 {
                    let (t, _, there) = run_on(cmd, text, at, at).unwrap();
                    assert_ne!(there, at);
                    let (t, _, back) = run_on(cmd, &t, there, there).unwrap();
                    assert_eq!((t.as_str(), back), (text, at), "{cmd:?}");
                }
            }
        }
        // Neon: two spans that only end together are left whole, so what
        // is typed next breaks neither.
        assert_eq!(run(Command::Bold, "**a *b|***"), "**a *b***|");
        assert_eq!(run(Command::Italic, "*a **b|***"), "*a **b***|");
        assert_eq!(run(Command::Italic, "**a *b|***"), "**a *b*|**");
        assert_eq!(run(Command::Bold, "*a **b|***"), "*a **b**|*");
        // What is typed there has the style that was not left.
        let styles = |t: &str, at: &str| {
            let at = t.find(at).unwrap();
            let mut s: Vec<_> = styled_spans(t)
                .into_iter()
                .filter(|sp| sp.inner.contains(&at))
                .map(|sp| format!("{:?}", sp.style))
                .collect();
            s.sort();
            s.join(" ")
        };
        assert_eq!(styles("***word* more**", "word"), "Bold Italic");
        assert_eq!(styles("***word* more**", "more"), "Bold");
        assert_eq!(styles("***word** more*", "word"), "Bold Italic");
        assert_eq!(styles("***word** more*", "more"), "Italic");
    }

    #[test]
    fn a_space_typed_before_leaving_goes_outside() {
        assert_eq!(run(Command::Bold, "a **word |**"), "a **word** |");
        assert_eq!(run(Command::Italic, "*a b  |* c"), "*a b*  | c");
        assert_eq!(run(Command::Bold, "***word |***"), "***word** |*");
        // Neon: a space that is code's, or in text that is bold with it,
        // is not one typed before leaving.
        for text in ["**`` a |``**", "**a |**b**"] {
            let at = text.find('|').unwrap();
            let t = text.replace('|', "");
            let spaces = |t: &str| t.matches(' ').count();
            if let Some((new, ..)) = run_on(Command::Bold, &t, at, at) {
                assert_eq!(spaces(&new), spaces(&t), "{new}");
                assert!(!new.contains("a`` ") && !new.contains("a** "), "{new}");
            }
        }
        // In code it is text.
        assert_eq!(run(Command::InlineCode, "`word |`"), "`word `|");
        assert_eq!(run(Command::Bold, "**a** |"), "**a** **|**");
    }

    #[test]
    fn whitespace_around_a_selection_stays_outside() {
        assert_eq!(run(Command::Bold, "a{ word }b"), "a **{word}** b");
    }

    #[test]
    fn italic_and_bold_nest() {
        assert_eq!(run(Command::Italic, "**{x}**"), "***{x}***");
        assert_eq!(run(Command::Italic, "***{x}***"), "**{x}**");
        assert_eq!(run(Command::Bold, "***{x}***"), "*{x}*");
        assert_eq!(run(Command::Bold, "*{x}*"), "***{x}***");
        assert_eq!(run(Command::Italic, "_{x}_"), "{x}");
    }

    #[test]
    fn strike_and_code() {
        assert_eq!(run(Command::Strikethrough, "{x}"), "~~{x}~~");
        assert_eq!(run(Command::Strikethrough, "~~{x}~~"), "{x}");
        assert_eq!(run(Command::Strikethrough, "~{x}~"), "{x}");
        assert_eq!(run(Command::InlineCode, "{a`b}"), "``{a`b}``");
        assert_eq!(run(Command::InlineCode, "{`a}"), "`` {`a} ``");
        assert_eq!(run(Command::InlineCode, "``{a`b}``"), "{a`b}");
    }

    #[test]
    fn multi_line_selection_wraps_each_line_after_its_prefix() {
        assert_eq!(
            run(Command::Bold, "- {one\n- two}\n"),
            "- **{one**\n- **two}**\n"
        );
        assert_eq!(
            run(Command::Bold, "- **{one**\n- **two}**\n"),
            "- {one\n- two}\n"
        );
        // Mixed: wrap the plain line only.
        assert_eq!(
            run(Command::Bold, "{**one**\ntwo}\n"),
            "{**one**\n**two}**\n"
        );
    }

    #[test]
    fn clear_formatting_removes_inline_delimiters() {
        assert_eq!(
            run(Command::ClearFormatting, "{a **b** *c* ~~d~~ `e` [l](u)}"),
            "{a b c d e [l](u)}"
        );
        assert_eq!(run(Command::ClearFormatting, "x **b|old** y"), "x b|old y");
        assert_eq!(run(Command::ClearFormatting, "x ` |a ` y"), "x |a y");
        assert_eq!(run(Command::ClearFormatting, "***{x}***"), "{x}");
        assert_eq!(run(Command::ClearFormatting, "pl|ain"), "pl|ain");
    }

    #[test]
    fn headings() {
        assert_eq!(run(Command::Heading(2), "Ti|tle"), "## Ti|tle");
        assert_eq!(run(Command::Heading(3), "#  Ti|tle"), "###  Ti|tle");
        assert_eq!(run(Command::Heading(0), "## Ti|tle"), "Ti|tle");
        assert_eq!(run(Command::Heading(2), "## Ti|tle"), "Ti|tle");
        assert_eq!(run(Command::Heading(2), "> ## Ti|tle"), "> Ti|tle");
        assert_eq!(run(Command::Heading(2), "{## a\n\nb}"), "{## a\n\n## b}");
        assert_eq!(run(Command::Heading(1), "- it|em"), "- # it|em");
        assert_eq!(run(Command::Heading(1), "> |"), "> # |");
        assert_eq!(run(Command::Heading(1), "|"), "|");
        assert_eq!(run(Command::Heading(1), "|x"), "# |x");
        // `#hashtag` is not a heading.
        assert_eq!(run(Command::Heading(1), "#ta|g"), "# #ta|g");
    }

    #[test]
    fn blockquote_toggles() {
        assert_eq!(run(Command::Blockquote, "{a\n\nb}\n"), "{> a\n>\n> b}\n");
        assert_eq!(run(Command::Blockquote, "{> a\n>\n> b}\n"), "{a\n\nb}\n");
        assert_eq!(run(Command::Blockquote, "|"), "|");
        assert_eq!(run(Command::Blockquote, "{a\n  \nb}"), "{> a\n>   \n> b}");
        assert_eq!(run(Command::Blockquote, "{> a\n>   \n> b}"), "{a\n  \nb}");
    }

    #[test]
    fn lists_toggle_and_convert() {
        assert_eq!(run(Command::BulletedList, "{a\nb}"), "{- a\n- b}");
        assert_eq!(run(Command::BulletedList, "{- a\n* b}"), "{a\nb}");
        assert_eq!(run(Command::NumberedList, "{a\nb}"), "{1. a\n2. b}");
        assert_eq!(run(Command::NumberedList, "{- a\n- b}"), "{1. a\n2. b}");
        assert_eq!(run(Command::BulletedList, "{1. a\n2) b}"), "{- a\n- b}");
        assert_eq!(run(Command::TaskList, "{a\n- b}"), "{- [ ] a\n- [ ] b}");
        assert_eq!(run(Command::TaskList, "{- [ ] a\n- [x] b}"), "{a\nb}");
        assert_eq!(run(Command::BulletedList, "- [x] a|"), "- a|");
        assert_eq!(run(Command::TaskList, "-|"), "- [ ] |");
        assert_eq!(run(Command::BulletedList, "  > |x"), "  > - |x");
        assert_eq!(run(Command::BulletedList, "|"), "|");
        // A thematic break is not a list item.
        assert_eq!(run(Command::BulletedList, "--|-"), "- --|-");
    }

    #[test]
    fn indent_and_outdent_list_items() {
        assert_eq!(run(Command::Indent, "- a\n- |b"), "- a\n  - |b");
        assert_eq!(run(Command::Indent, "1. a\n2. |b"), "1. a\n   2. |b");
        assert_eq!(run(Command::Outdent, "- a\n  - |b"), "- a\n- |b");
        assert_eq!(run(Command::Outdent, "- a\n\t- |b"), "- a\n- |b");
        assert_eq!(run(Command::Outdent, "- |b"), "- |b");
        // Found by the Neon review: a 3+ digit marker made `clamp` panic.
        assert_eq!(
            run(Command::Indent, "100. a\n101. |b"),
            "100. a\n     101. |b"
        );
        assert_eq!(
            run(Command::Outdent, "100. a\n     101. |b"),
            "100. a\n101. |b"
        );
        assert_eq!(run(Command::Indent, "plain|"), "plain|");
        assert_eq!(run(Command::Indent, "> - |a"), ">   - |a");
    }

    #[test]
    fn crlf_lines_keep_their_terminators() {
        assert_eq!(
            run(Command::BulletedList, "{a\r\nb}\r\nc\r\n"),
            "{- a\r\n- b}\r\nc\r\n"
        );
        assert_eq!(run(Command::Bold, "{a\r\nb}\r\n"), "**{a**\r\n**b}**\r\n");
    }

    #[test]
    fn bad_offsets_are_refused() {
        // Found by the Neon review: offsets near usize::MAX overflowed.
        let m = usize::MAX - 2;
        assert_eq!(apply(Command::Bold, "hello", m, m, m, &[]), None);
        let out = Outcome {
            edits: vec![TextEdit {
                range: 1..2,
                text: String::new(),
            }],
            anchor: 0,
            caret: 0,
        };
        assert_eq!(out.splice("abc", 5), None);
        assert_eq!(out.splice("a", 0), None);
        let r = "é x";
        assert_eq!(apply(Command::Bold, r, 0, 1, 1, &[]), None);
        assert_eq!(apply(Command::Bold, r, 10, 0, 0, &[]), None);
        assert_eq!(apply(Command::Bold, r, 0, 0, 99, &[]), None);
    }

    fn piece() -> impl Strategy<Value = &'static str> {
        prop::sample::select(vec![
            "word", " ", "é", "日本", "\n", "\r\n", "\n\n", "- ", "* ", "1. ", "100. ", "> ", "# ",
            "### ", "[ ] ", "[x] ", "**", "*", "_", "~~", "`", "``", "\t", "  ", "---",
        ])
    }

    fn command() -> impl Strategy<Value = Command> {
        prop::sample::select(vec![
            Command::Bold,
            Command::Italic,
            Command::Strikethrough,
            Command::InlineCode,
            Command::ClearFormatting,
            Command::Heading(0),
            Command::Heading(1),
            Command::Heading(4),
            Command::Blockquote,
            Command::BulletedList,
            Command::NumberedList,
            Command::TaskList,
            Command::Indent,
            Command::Outdent,
        ])
    }

    fn snap(t: &str, mut o: usize) -> usize {
        o = o.min(t.len());
        while !t.is_char_boundary(o) {
            o -= 1;
        }
        o
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(
            std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(4000)
        ))]
        /// Every command is a set of small edits inside the selected lines
        /// that never touch a line break: everything else, CRLFs included,
        /// is untouched and stays byte for byte. The new
        /// selection is valid in the new text.
        #[test]
        fn edits_stay_in_the_selected_lines(
            parts in prop::collection::vec(piece(), 0..24),
            a in 0usize..200, b in 0usize..200, cmd in command(),
        ) {
            let text: String = parts.concat();
            let (anchor, caret) = (snap(&text, a), snap(&text, b));
            let (s, e) = (anchor.min(caret), anchor.max(caret));
            let rs = text[..s].rfind('\n').map_or(0, |i| i + 1);
            let re = text[e..].find('\n').map_or(text.len(), |i| e + i);
            let re = if text[..re].ends_with('\r') && re > e { re - 1 } else { re };
            let region = &text[rs..re];
            let Some(out) = apply(cmd, region, rs, anchor, caret, &[]) else {
                return Ok(());
            };
            let mut prev_end = rs;
            for ed in &out.edits {
                prop_assert!(prev_end <= ed.range.start && ed.range.start <= ed.range.end);
                prop_assert!(ed.range.end <= re);
                prop_assert!(text.is_char_boundary(ed.range.start) && text.is_char_boundary(ed.range.end));
                let removed = &text[ed.range.clone()];
                prop_assert!(!removed.contains(['\n', '\r']), "{:?} removes a line break", cmd);
                prop_assert!(!ed.text.contains(['\n', '\r']));
                prev_end = ed.range.end;
            }
            if out.edits.is_empty() {
                // Only the caret moves.
                prop_assert!(out.anchor == out.caret && (rs..=re).contains(&out.caret));
                prop_assert!(text.is_char_boundary(out.caret));
                return Ok(());
            }
            let (range, with) = out.splice(region, rs).unwrap();
            let mut new = text.clone();
            new.replace_range(range.clone(), &with);
            // Outside the edits, the bytes are the old ones in order.
            let mut kept = String::new();
            let mut at = 0;
            for ed in &out.edits {
                kept.push_str(&text[at..ed.range.start]);
                kept.push_str(&ed.text);
                at = ed.range.end;
            }
            kept.push_str(&text[at..]);
            prop_assert_eq!(&new, &kept);
            prop_assert_eq!(new.matches('\n').count(), text.matches('\n').count());
            prop_assert_eq!(new.matches("\r\n").count(), text.matches("\r\n").count());
            prop_assert!(new.is_char_boundary(out.anchor) && out.anchor <= new.len());
            prop_assert!(new.is_char_boundary(out.caret) && out.caret <= new.len());
        }

        /// The one-sweep `holders` finds the same span as trying every
        /// span for every segment.
        #[test]
        fn holders_match_a_full_search(
            parts in prop::collection::vec(prop::sample::select(vec![
                "**", "*", "_", "a", " ", "~~", "`", "\n",
            ]), 0..30),
            cuts in prop::collection::vec((0usize..60, 0usize..6), 0..6),
            style in prop::sample::select(vec![Inline::Bold, Inline::Italic, Inline::Strike, Inline::Code]),
        ) {
            let text: String = parts.concat();
            let mut spans: Vec<Styled> = styled_spans(&text)
                .into_iter()
                .filter(|sp| sp.style == style)
                .collect();
            spans.sort_by_key(|sp| (sp.outer.start, std::cmp::Reverse(sp.outer.end)));
            let mut segs: Vec<Range<usize>> = cuts
                .iter()
                .map(|&(a, n)| {
                    let a = a.min(text.len());
                    a..(a + n).min(text.len())
                })
                .collect();
            segs.sort_by_key(|r| (r.start, r.end));
            let fast = holders(&spans, &segs);
            for (seg, got) in segs.iter().zip(fast) {
                let want = spans
                    .iter()
                    .filter(|sp| {
                        if seg.is_empty() {
                            sp.outer.start < seg.start && seg.start < sp.outer.end
                        } else {
                            sp.outer.start <= seg.start && seg.end <= sp.outer.end
                        }
                    })
                    .min_by_key(|sp| sp.outer.len());
                prop_assert_eq!(got, want, "{:?} in {:?}", seg, text);
            }
        }

        /// A style changes how the selected words look, and nothing else that
        /// one reads. Without any others there, the second time it is gone again.
        #[test]
        fn a_style_changes_only_the_selected_words(
            parts in prop::collection::vec(prop::sample::select(vec![
                "好", "写|作", "word", "é", "7", "，", "。", "“", "”", "《", "》", "(", ")", "#", "\"",
                "7-8", " ", "\n", "`|code|`", "`|a\nb|`", "[|这里|](a)", "&amp;", "😀", "**|粗|字|**",
                "*|斜|体|*", "~~|删|~~", "![|图|](b)", "<|https://a.b|>",
            ]), 1..10),
            a in any::<prop::sample::Index>(), b in any::<prop::sample::Index>(),
            (style, cmd) in prop::sample::select(vec![
                (Inline::Bold, Command::Bold),
                (Inline::Italic, Command::Italic),
                (Inline::Strike, Command::Strikethrough),
                (Inline::Link, Command::Link),
            ]),
        ) {
            // The selection doesn't begin or end in the middle of any marks.
            let atoms: Vec<&str> = parts.iter().flat_map(|p| p.split('|')).collect();
            let text = atoms.concat();
            let place = |i: prop::sample::Index| atoms[..i.index(atoms.len() + 1)].concat().len();
            let (a, b) = (place(a), place(b));
            // Four spaces make code, which the page leaves out.
            if a == b || text.contains("    ") {
                return Ok(());
            }
            // With all of the text, as the page gives it.
            let run = |text: &str, a, b| {
                let out = apply(cmd, text, 0, a, b, &[])?;
                let (range, with) = out.splice(text, 0)?;
                let mut text = text.to_string();
                text.replace_range(range, &with);
                Some((text, out.anchor, out.caret))
            };
            // An empty link has no words yet.
            let is_marked = |t: &str| t.len() > text.len() && !t.contains("[]()");
            let Some((once, a, b)) = run(&text, a, b).filter(|(t, ..)| is_marked(t)) else {
                return Ok(());
            };
            let (before, after) = (reading(&text), reading(&once));
            prop_assert_eq!(before.len(), after.len(), "{:?} became {:?}", text, once);
            for ((_, what, had), (at, now, has)) in before.iter().zip(&after) {
                prop_assert_eq!(what, now, "{:?} became {:?}", text, once);
                let mut wanted = *had;
                // Where they don't work, nothing changes.
                // After a link, it is the address that is selected.
                let is_selected = style == Inline::Link || (a.min(b)..a.max(b)).contains(at);
                wanted[style as usize] |= has[style as usize] && is_selected;
                prop_assert_eq!(&wanted, has, "{} in {:?}, which became {:?}", now, text, once);
            }
            if style != Inline::Link && !before.iter().any(|(.., had)| had.contains(&true)) {
                prop_assert_eq!(run(&once, a, b).map(|(t, ..)| t), Some(text));
            }
        }

        /// On plain words, an inline or line toggle applied twice gives the
        /// original text back.
        #[test]
        fn toggles_undo_themselves_on_plain_text(
            words in prop::collection::vec(prop::sample::select(vec!["alpha", "b", "é", "日本"]), 1..4),
            lines in 1usize..4,
            a in 0usize..60, b in 0usize..60,
            cmd in prop::sample::select(vec![
                Command::Bold, Command::Italic, Command::Strikethrough, Command::InlineCode,
                Command::Heading(2),
                Command::Blockquote, Command::BulletedList, Command::NumberedList,
                Command::TaskList,
            ]),
            crlf in any::<bool>(),
        ) {
            let nl = if crlf { "\r\n" } else { "\n" };
            let line = words.join(" ");
            let text = vec![line; lines].join(nl);
            let (anchor, caret) = (snap(&text, a), snap(&text, b));
            // A caret between two words has no word to wrap.
            prop_assume!(anchor != caret || {
                let c = text[..anchor].chars().next_back();
                let d = text[anchor..].chars().next();
                c.is_some_and(is_word) || d.is_some_and(is_word)
            });
            // At the end of a word, the second one leaves the style.
            let leaves = anchor == caret
                && !text[caret..].chars().next().is_some_and(is_word)
                && !matches!(cmd, Command::Heading(_) | Command::Blockquote
                    | Command::BulletedList | Command::NumberedList | Command::TaskList);
            // Inline toggles must select something on the line they touch.
            if let Some((once, a1, c1)) = run_on(cmd, &text, anchor, caret) {
                let (twice, _, _) = run_on(cmd, &once, a1, c1).expect("second toggle");
                prop_assert_eq!(twice, if leaves { once } else { text });
            }
        }
    }
}
