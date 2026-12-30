//! Tags in running text: `#写作`, nested as `#编程/Rust`.
//!
//! Not Markdown, so the parser knows nothing of them. A tag starts at a `#`
//! that begins the line or follows a space, and runs to the next character
//! a tag cannot hold. Digits alone are not a tag (`#12` is an issue).

use crate::front_matter::{after_key, front_matter};
use pulldown_cmark::{Event, Parser, Tag};
use std::collections::BTreeSet;
use std::ops::Range;

/// The names of the tags that a piece has, in its front matter and in its text.
/// The page shows the same ones as tags: none in code or in links.
pub fn of(text: &str) -> BTreeSet<String> {
    let front = front_matter(text);
    let body = front.as_ref().map_or(0, |f| f.range.end);
    let body = text.get(body..).unwrap_or_default();
    let listed = front.and_then(|f| after_key(text.get(f.range)?, f.kind, "tags"));
    let mut names: BTreeSet<_> = listed.map(in_list).unwrap_or_default();

    let mut start = 0;
    let mut found = vec![];
    for line in body.split_inclusive('\n') {
        let here = tags(line).into_iter();
        found.extend(here.map(|tag| start + tag.start..start + tag.end));
        start += line.len();
    }
    // Most pieces are done here, and need no parsing.
    if !found.is_empty() {
        let hidden = not_text(body);
        found.retain(|tag| {
            !hidden
                .iter()
                .any(|h| h.start < tag.end && tag.start < h.end)
        });
    }
    let named = |tag: Range<usize>| body.get(tag.start + 1..tag.end).map(str::to_owned);
    names.extend(found.into_iter().filter_map(named));
    names
}

/// The names in a list like `[a, b]`, or with one on each line, as YAML and TOML
/// write it. A comma in a name, or a comment after the list, gives names that
/// aren't there, and in TOML the lines have to be indented: nobody has been seen
/// to write anything else.
fn in_list(value: &str) -> BTreeSet<String> {
    let mut lines = value.lines();
    let first = lines.next();
    let below = lines.take_while(|line| line.starts_with([' ', '\t', '-', ']']));
    let items = first.into_iter().chain(below).flat_map(|l| l.split(','));
    items
        .map(|item| item.trim_matches([' ', '\t', '-', '[', ']', '"', '\'', '/']))
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The parts of `markdown` where a `#` is just that.
fn not_text(markdown: &str) -> Vec<Range<usize>> {
    let events = Parser::new_ext(markdown, crate::dialect_options()).into_offset_iter();
    let is_hidden = |event: &Event| {
        matches!(
            event,
            Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::Link { .. } | Tag::Image { .. })
                | Event::Code(_)
                | Event::InlineHtml(_)
                | Event::InlineMath(_)
                | Event::DisplayMath(_)
        )
    };
    let hidden = events.filter(|(event, _)| is_hidden(event));
    hidden.map(|(_, range)| range).collect()
}

fn in_tag(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

/// The tags in `line`, each with its `#`.
pub fn tags(line: &str) -> Vec<Range<usize>> {
    let mut out = vec![];
    let mut before = None;
    let mut chars = line.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        let opens = c == '#' && before.is_none_or(char::is_whitespace);
        before = Some(c);
        if !opens {
            continue;
        }
        let mut end = start + 1;
        while let Some((i, c)) = chars.next_if(|&(_, c)| in_tag(c)) {
            end = i + c.len_utf8();
            before = Some(c);
        }
        let name = line.get(start + 1..end).unwrap_or_default();
        let trimmed = name.trim_end_matches('/');
        if trimmed.chars().any(char::is_alphabetic) && !trimmed.starts_with('/') {
            out.push(start..start + 1 + trimmed.len());
        }
    }
    out
}

/// Whether `line` holds tags and nothing else.
pub fn only_tags(line: &str) -> bool {
    let tags = tags(line);
    let named: usize = tags.iter().map(|t| t.len()).sum();
    let spaces: usize = line
        .chars()
        .filter(|c| c.is_whitespace())
        .map(char::len_utf8)
        .sum();
    !tags.is_empty() && named + spaces == line.len()
}

#[cfg(test)]
#[allow(clippy::string_slice)]
mod tests {
    use super::*;

    fn names(line: &str) -> Vec<&str> {
        tags(line).into_iter().map(|r| &line[r]).collect()
    }

    #[test]
    fn finds_tags_at_the_start_and_after_spaces() {
        assert_eq!(names("#写作 和 #编程/Rust，完"), ["#写作", "#编程/Rust"]);
        assert_eq!(names("C# 不是，a#b 也不是"), Vec::<&str>::new());
        assert_eq!(names("#a#b"), ["#a"]);
    }

    #[test]
    fn headings_and_numbers_are_not_tags() {
        assert_eq!(names("# 标题"), Vec::<&str>::new());
        assert_eq!(names("## 标题"), Vec::<&str>::new());
        assert_eq!(names("#12 and #3d"), ["#3d"]);
        assert_eq!(names("#/ #a/"), ["#a"]);
    }

    fn all(text: &str) -> Vec<String> {
        of(text).into_iter().collect()
    }

    #[test]
    fn a_piece_has_the_tags_in_its_text() {
        assert_eq!(
            all("# 标题 #在标题里\n\n正文 #写作\n\n#编程/AI #写作\n"),
            ["写作", "在标题里", "编程/AI"]
        );
        assert_eq!(all("没有"), Vec::<String>::new());
        let hidden = "```c\n#include <a>\n```\n\n`a #code`, [a #link](b) 和 #真的\n\n    #缩进\n\n<!-- #注释 -->\n\n$$\n#公式\n$$";
        assert_eq!(all(hidden), ["真的"]);
    }

    #[test]
    fn a_piece_has_the_tags_in_its_front_matter() {
        let yaml = |tags: &str| all(&format!("---\ntitle: a\n{tags}\ndate: 2026-01-01\n---\n#b"));
        assert_eq!(
            yaml("tags: [\"ai-updates\", 'knowledge management', 写作/诗]"),
            ["ai-updates", "b", "knowledge management", "写作/诗"]
        );
        assert_eq!(yaml("tags:\n  - 中文\n  - \"C#\""), ["C#", "b", "中文"]);
        assert_eq!(yaml("tags:\n- 中文"), ["b", "中文"]);
        assert_eq!(yaml("tags: a, c"), ["a", "b", "c"]);
        assert_eq!(yaml("tags:"), ["b"]);
        assert_eq!(yaml("tags: []"), ["b"]);
        assert_eq!(yaml("hashtags: [a]"), ["b"]);
        assert_eq!(all("---\ntags:\n  - 最后\n---\n"), ["最后"]);
        assert_eq!(
            all("+++\ntags = [\n  \"a\",\n  \"b\",\n]\nother = 1\n+++\n"),
            ["a", "b"]
        );
    }

    #[test]
    fn a_line_of_only_tags() {
        assert!(only_tags("#写作 #编程/AI "));
        assert!(!only_tags("#写作。"));
        assert!(!only_tags("写作"));
        assert!(!only_tags(""));
    }
}
