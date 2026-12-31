//! Which parts of a piece are words that can be replaced.

use crate::{dialect_options, front_matter};
use pulldown_cmark::{Event, LinkType, Parser, Tag, TagEnd};
use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

/// What the parser takes for words, and isn't: a web address with nothing around it, and a
/// link to another piece. In Chinese the next word can follow without a space, and can't
/// be told from the end of the address. It counts as that, as does a `*` with what follows
/// it.
static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    // Chinese punctuation ends an address, and so do some signs.
    let part = r"[[^\s\p{P}<>`|]!#%&'*,./:;?@_-]";
    regex(&format!(
        r"(?i)(?:https?://|www\.)(?:{part}|\({part}*\)|\[{part}*\])+|\[\[[^\]\n]+\]\]"
    ))
});

/// A comment or a tag, in a block of HTML.
static TAG: LazyLock<Regex> =
    LazyLock::new(|| regex(r#"<!--(?s:.*?)-->|<(?:"[^"]*"|'[^']*'|[^<>"'])+>"#));

#[allow(clippy::expect_used)]
fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern of ours")
}

/// The parts of `text`, a whole piece, that aren't words, in order. That is all that the
/// parser doesn't take for text: marks, addresses, the number of a list, the line below
/// the head of a table. Front matter is data for a website, so nothing in it is.
pub fn not_words(text: &str) -> Vec<Range<usize>> {
    let find = |regex: &Regex, within: Range<usize>| -> Vec<_> {
        let text = text.get(within.clone()).unwrap_or_default();
        let found = regex.find_iter(text).map(|found| found.range());
        let moved = found.map(|at| at.start + within.start..at.end + within.start);
        moved.collect()
    };
    let front = front_matter(text).map_or(0, |front| front.range.end);
    let body = text.get(front..).unwrap_or_default();
    let mut all = find(&ADDRESS, 0..text.len());
    // Where the last words end, and for each link and picture we are in, whether its words
    // are what it leads to, or the name of that.
    let (mut end, mut is_name) = (0, vec![]);
    for (event, range) in Parser::new_ext(body, dialect_options()).into_offset_iter() {
        let range = range.start + front..range.end + front;
        let words = match event {
            Event::Start(Tag::Link { link_type, .. } | Tag::Image { link_type, .. }) => {
                is_name.push(!matches!(link_type, LinkType::Inline | LinkType::Reference));
                continue;
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                is_name.pop();
                continue;
            }
            Event::Start(Tag::HtmlBlock) => {
                all.extend(find(&TAG, range));
                continue;
            }
            // It says `&` where the piece has `&amp;`.
            Event::Text(words) if text.get(range.clone()) == Some(&words) => range,
            Event::Code(_) | Event::Html(_) => range,
            Event::InlineMath(_) => range.start + 1..range.end - 1,
            Event::DisplayMath(_) => range.start + 2..range.end - 2,
            _ => continue,
        };
        if !is_name.contains(&true) {
            all.push(end..words.start);
            end = words.end;
        }
    }
    all.push(end..text.len());
    all.retain(|part| !part.is_empty());
    all.sort_by_key(|part| part.start);
    all.dedup_by(|next, last| {
        let is_one = next.start <= last.end;
        if is_one {
            last.end = last.end.max(next.end);
        }
        is_one
    });
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// `text` with `with` in the place of `from`, where that is in words.
    #[allow(clippy::string_slice)]
    fn replaced(text: &str, from: &str, with: &str) -> String {
        let not_words = not_words(text);
        let (mut out, mut end) = (String::new(), 0);
        for (at, _) in text.match_indices(from) {
            let is_word = |part: &Range<usize>| part.end <= at || at + from.len() <= part.start;
            if not_words.iter().all(is_word) {
                out.push_str(&text[end..at]);
                out.push_str(with);
                end = at + from.len();
            }
        }
        out + &text[end..]
    }

    #[test]
    fn only_words_are_replaced() {
        for (text, left) in [
            (
                "看[写作](写.md \"写\")和![写](写.png)吧",
                "看[画作](写.md \"写\")和![画](写.png)吧",
            ),
            ("[**写**`写`](写.md) $写$", "[**画**`画`](写.md) $画$"),
            ("[![写](写.png)写](写.md)", "[![画](写.png)画](写.md)"),
            // The words are the address, or the name of one.
            (
                "写<https://a.org/写><HTTPS://写.org>",
                "画<https://a.org/写><HTTPS://写.org>",
            ),
            ("[](写.md)![](写.png)写", "[](写.md)![](写.png)画"),
            (
                "[写]和![写][]和[写][写]和[写吧]\n\n[写]: 写.md \"写\"",
                "[写]和![写][]和[画][写]和[画吧]\n\n[写]: 写.md \"写\"",
            ),
            // The parser takes these for words.
            (
                "见https://a.org/写（写），写",
                "见https://a.org/写（画），画",
            ),
            (
                "https://a.org/w_(x)?a[写]=写&b 写",
                "https://a.org/w_(x)?a[写]=写&b 画",
            ),
            (
                "https://a.org/O'写/写 WWW.写.org 写",
                "https://a.org/O'写/写 WWW.写.org 画",
            ),
            (
                "https://a.org/?a=*写 https://a.org/🍎/e\u{301}/写",
                "https://a.org/?a=*写 https://a.org/🍎/e\u{301}/写",
            ),
            (
                "**https://a.org**，写 `https://a.org`写",
                "**https://a.org**，画 `https://a.org`画",
            ),
            ("[[写作]]和[[写作|写]]写", "[[写作]]和[[写作|写]]画"),
            // A tag isn't words, but what is in it, and code is.
            ("写<img src='写.png'>写", "画<img src='写.png'>画"),
            (
                "<div>\n<a\n  title='1 > 0' href=写.md>写</a>\n</div>\n\n1 < 写 > 0",
                "<div>\n<a\n  title='1 > 0' href=写.md>画</a>\n</div>\n\n1 < 画 > 0",
            ),
            ("```写\n<a href=写.md>\n```", "```写\n<a href=画.md>\n```"),
            (
                "---\ntitle: 写\ntags: [写]\n---\n写",
                "---\ntitle: 写\ntags: [写]\n---\n画",
            ),
            (
                "+++\ntitle = \"写\"\n+++\n写",
                "+++\ntitle = \"写\"\n+++\n画",
            ),
        ] {
            assert_eq!(replaced(text, "写", "画"), left);
        }
        // Nor is a comment, whatever is in it.
        for text in [
            "<!-- it's 写 -->",
            "<!-- 1 > 0\n\n写 -->\n",
            "a <!-- it's > 写 -->",
        ] {
            assert_eq!(replaced(text, "写", "画"), text);
            assert_eq!(replaced(text, "--", "—"), text);
        }
        // Nor are signs that say how it is built.
        let text = "---\na: \"b, c\"\n---\n1. a: \"b, c\" - 1.\n\n[^1]: x\n\n|a|\n|:-|\n|-|\n\n- [x] x &amp; $9\n\n$x$ $$x$$";
        for (from, with, left) in [
            (":", "：", text.replace("1. a:", "1. a：")),
            (",", "，", text.replace("1. a: \"b,", "1. a: \"b，")),
            ("1", "一", text.replace("- 1.", "- 一.")),
            (".", "。", text.replace("- 1.", "- 1。")),
            (
                "-",
                "–",
                text.replace("\" - 1", "\" – 1").replace("\n|-|", "\n|–|"),
            ),
            (
                "x",
                "y",
                text.replace(": x", ": y")
                    .replace("] x", "] y")
                    .replace("$x", "$y"),
            ),
            ("$", "¥", text.replace("$9", "¥9")),
            ("a", "e", text.replace("1. a", "1. e").replace("|a|", "|e|")),
        ] {
            assert_eq!(replaced(text, from, with), left);
        }
    }

    /// What `text` is made of, but for its words.
    fn build(text: &str) -> Vec<String> {
        let front = front_matter(text).map_or(0, |front| front.range.end);
        let (front, body) = text.split_at(front);
        let mut all = vec![front.to_owned()];
        for event in Parser::new_ext(body, dialect_options()) {
            all.push(match event {
                Event::Text(_) => "text".into(),
                Event::Code(_) => "code".into(),
                Event::InlineMath(_) | Event::DisplayMath(_) => "math".into(),
                Event::Html(html) => TAG.find_iter(&html).map(|tag| tag.as_str()).collect(),
                other => format!("{other:?}"),
            });
        }
        all.dedup();
        all.extend(ADDRESS.find_iter(body).map(|a| a.as_str().to_owned()));
        all
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        /// Nothing is indented here, and no table is broken. There the parser lets signs
        /// decide that it then takes for text.
        #[test]
        fn a_piece_is_built_as_before(
            parts in prop::collection::vec(prop::sample::select(vec![
                "写", "x", "1", "1. ", "2) ", ": ", ", ", ".", "-", "- ", "\"", " ", "\n", "\n\n",
                "\r\n", "# ", "> ", "**", "*", "`", "~~", "$", "$x$", "$$x$$", "\\", "&amp;", "|",
                "\n\n|x|\n|:-|\n|1-|\n", "---\n", "+++\n", "\na: x, \"1\"\n", "\n```x\nx: 1\n```\n",
                "[", "]", "[x] ", "[x][x]", "![x][]", "](x-1.md \"x\")", "\n[x]: x.md \"x\"\n",
                "[^1]", "\n[^1]: ", "[!NOTE]", "[[x]]", "<x-1.org:1>", "<https://a.org/x>",
                "https://a.org/x-1:1,x ", "<b x=\"1: x\">", "\n<div x='1, x'>x</div>\n",
                "\n<!-- x's: 1 -> \"x\" -->\n",
            ]), 0..20),
            (from, with) in prop::sample::select(vec![
                ("写", "画"), ("x", "y"), ("1", "一"), (":", "："), (",", "，"), (".", "。"),
                ("-", "–"), ("\"", "“"), ("$", "¥"),
            ]),
        ) {
            let text = parts.concat();
            prop_assert_eq!(build(&replaced(&text, from, with)), build(&text));
        }
    }
}
