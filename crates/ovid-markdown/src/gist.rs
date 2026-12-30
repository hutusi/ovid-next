//! What a list shows of a piece: its title, and how it goes on.

use crate::front_matter::{after_key, front_matter, FrontMatterKind};
use crate::tags::only_tags;
use pulldown_cmark::{CowStr, Event, Parser, Tag, TagEnd};
use std::ops::Range;

/// How much of a piece is read for this, in bytes.
const HEAD: usize = 2000;
/// How long a preview gets, in characters. A list has room for less.
const PREVIEW: usize = 160;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Gist {
    /// What front matter calls the piece, or else its first line. Empty if
    /// there is neither.
    pub title: String,
    /// The text after that, on one line.
    pub preview: String,
}

/// The gist of `text`, without Markdown's marks. Lines that aren't there to be
/// read, such as tags and code, are left out.
pub fn gist(text: &str) -> Gist {
    let front = front_matter(text);
    let body = front.as_ref().map_or(0, |f| f.range.end);
    let body = text.get(body..).unwrap_or_default();
    let head = body.get(..body.floor_char_boundary(HEAD));
    let mut lines = lines(head.unwrap_or_default()).into_iter();
    let named = front.and_then(|f| title_in(text.get(f.range)?, f.kind));
    let title = named.or_else(|| lines.next()).unwrap_or_default();
    let preview = lines.collect::<Vec<_>>().join(" ");
    Gist {
        title,
        preview: preview.chars().take(PREVIEW).collect(),
    }
}

/// A line as it is read, without Markdown's marks.
#[derive(Default)]
pub struct Plain {
    pub text: String,
    /// The parts of the text, and where in the line each of them comes from.
    parts: Vec<(Range<usize>, Range<usize>)>,
}

impl Plain {
    pub fn of(line: &str) -> Self {
        // Indented this far, it would be code.
        let markdown = line.trim_start();
        let indent = line.len() - markdown.len();
        let mut plain = Self::default();
        for (text, at) in parts(markdown) {
            let Some(text) = text else { continue };
            let start = plain.text.len();
            plain.text.push_str(&text);
            let at = indent + at.start..indent + at.end;
            plain.parts.push((start..plain.text.len(), at));
        }
        plain
    }

    /// Where in the line `at` in the text comes from: all of `&amp;` for a `&`. If
    /// there is something in the middle that isn't read, such as an address, it is
    /// only where that begins, so that nobody writes over what they can't see.
    pub fn source(&self, at: Range<usize>) -> Option<Range<usize>> {
        let part = |at| self.parts.iter().find(|(text, _)| text.contains(&at));
        let first = part(at.start)?;
        let last = part(at.end.checked_sub(1)?)?;
        let start = first.1.start + at.start - first.0.start;
        let end = last.1.end - (last.0.end - at.end);
        // Some signs in mathematics are no shorter than their entities, such as
        // `&acE;`. A part of one is not told apart here: nobody writes them.
        let is_whole = at == first.0 || end - start == at.len();
        Some(start..if is_whole { end } else { start })
    }
}

/// The lines of `markdown` as they are read, without empty ones.
fn lines(markdown: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    for (text, _) in parts(markdown) {
        match (text, lines.last_mut()) {
            (Some(text), Some(line)) => line.push_str(&text),
            _ => lines.push(String::new()),
        }
    }
    let lines = lines.iter().map(|line| line.trim());
    lines
        .filter(|line| !line.is_empty() && !only_tags(line))
        .map(str::to_owned)
        .collect()
}

/// The parts of `markdown` that are read, and where they are. There is no text
/// where a new line begins.
fn parts(markdown: &str) -> impl Iterator<Item = (Option<CowStr<'_>>, Range<usize>)> {
    // How many things we are in that aren't read as text.
    let mut hidden = 0;
    let events = Parser::new_ext(markdown, crate::dialect_options()).into_offset_iter();
    events.filter_map(move |(event, at)| {
        let text = match event {
            Event::Start(Tag::Image { .. } | Tag::CodeBlock(_) | Tag::HtmlBlock) => {
                hidden += 1;
                return None;
            }
            Event::End(TagEnd::Image | TagEnd::CodeBlock | TagEnd::HtmlBlock) => {
                hidden -= 1;
                return None;
            }
            Event::Start(Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. }) => {
                return None;
            }
            Event::Start(_) | Event::SoftBreak | Event::HardBreak => None,
            Event::Text(t) if hidden == 0 => Some(t),
            Event::Code(t) | Event::InlineMath(t) if hidden == 0 => {
                // Without the marks on both sides.
                let marks = (at.len() - t.len()) / 2;
                return Some((Some(t), at.start + marks..at.end - marks));
            }
            _ => return None,
        };
        Some((text, at))
    })
}

/// The title that front matter gives, if it is on one line.
fn title_in(front: &str, kind: FrontMatterKind) -> Option<String> {
    let value = after_key(front, kind, "title")?.lines().next()?.trim();
    let quoted = |quote: char| value.strip_prefix(quote)?.strip_suffix(quote);
    let title = match (quoted('"'), quoted('\'')) {
        (Some(title), _) => title.replace("\\\"", "\""),
        (_, Some(title)) => title.replace("''", "'"),
        // The rest is on the lines below.
        _ if value.starts_with(['|', '>']) => return None,
        _ => value.to_owned(),
    };
    (!title.is_empty()).then_some(title)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str) -> (String, String) {
        let gist = gist(text);
        (gist.title, gist.preview)
    }

    fn is(title: &str, preview: &str) -> (String, String) {
        (title.into(), preview.into())
    }

    #[test]
    fn the_first_line_is_the_title() {
        assert_eq!(of(""), is("", ""));
        assert_eq!(of("\n\n写给自己看"), is("写给自己看", ""));
        assert_eq!(
            of("# 写给自己看\n\n写作最难的部分，\n往往不是**开头**。\n\n## 先写\n\n- 一\n- 二"),
            is("写给自己看", "写作最难的部分， 往往不是开头。 先写 一 二")
        );
        assert_eq!(of("一行\n又一行"), is("一行", "又一行"));
        assert_eq!(
            of("> *Voice* is a [thing](http://a.b) with `code`"),
            is("Voice is a thing with code", "")
        );
    }

    #[test]
    fn what_is_not_read_is_left_out() {
        assert_eq!(
            of("#写作 #编程/AI\n\n![一张图](a.png)\n\n# 标题\n\n```rust\nfn a() {}\n```\n\n---\n\n正文\n\n#写作"),
            is("标题", "正文")
        );
        assert_eq!(of("```\ncode\n```"), is("", ""));
    }

    #[test]
    fn front_matter_can_name_a_piece() {
        assert_eq!(
            of("---\ndate: 2026-01-01\ntitle: \"The \\\"Pragmatic\\\" Writer: a note\"\n---\n\nVoice"),
            is("The \"Pragmatic\" Writer: a note", "Voice")
        );
        assert_eq!(of("---\ntitle: 'It''s'\n---\n# H"), is("It's", "H"));
        assert_eq!(of("+++\ntitle = \"好\"\n+++\n正文"), is("好", "正文"));
        assert_eq!(of("---\ntitle: 好\n---\n"), is("好", ""));
        assert_eq!(of("---\ntitle: >\n  long\n---\n# H\n\nx"), is("H", "x"));
        assert_eq!(of("---\ndate: 1\n---\n# H"), is("H", ""));
    }

    #[test]
    fn a_long_piece_is_cut_between_characters() {
        let gist = gist(&"字".repeat(5000));
        assert_eq!(gist.title.chars().count(), HEAD / 3);
        let long = format!("题\n\n{}", "字".repeat(5000));
        assert_eq!(super::gist(&long).preview.chars().count(), PREVIEW);
    }
}
