//! Which parts of a piece say where something leads, or what it is, and aren't words.

use crate::dialect_options;
use crate::front_matter::{front_matter, names};
use pulldown_cmark::{Event, LinkType, Parser, Tag, TagEnd};
use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

/// What the parser takes for words: a web address with nothing around it, and a link to
/// another piece. In Chinese the next word can follow without a space, and can't be told
/// from the end of the address. It counts as that, as does a `*` with what follows it.
static IN_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    // Chinese punctuation ends an address, and so do some signs.
    let part = r"[[^\s\p{P}<>`|]!#%&'*,./:;?@_-]";
    regex(&format!(
        r"(?i)(?:https?://|www\.)(?:{part}|\({part}*\)|\[{part}*\])+|\[\[[^\]\n]+\]\]"
    ))
});

/// A tag of HTML, in a block of it.
static TAG: LazyLock<Regex> = LazyLock::new(|| regex(r#"<(?:"[^"]*"|'[^']*'|[^<>"'])+>"#));

/// A path in front matter, and a picture without one, such as a cover. There can be a
/// space in it if it is in quotes.
static PATH: LazyLock<Regex> = LazyLock::new(|| {
    let picture = r#"[^\s"']+\.(?:png|jpe?g|gif|webp|svg|avif)[^\s"']*"#;
    regex(&format!(
        r#"(?i)["']\.{{0,2}}/[^"'\n]+|\s\.{{0,2}}/[^\s"']+|{picture}"#
    ))
});

#[allow(clippy::expect_used)]
fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern of ours")
}

/// The parts of `text`, a whole piece, that lead somewhere: all of a link or a picture but
/// the words that are shown for it, and all of it if those are its address or its name.
/// So do the names of the fields in front matter: they say what something is.
pub fn addresses(text: &str) -> Vec<Range<usize>> {
    let find = |regex: &Regex, within: Range<usize>| -> Vec<_> {
        let text = text.get(within.clone()).unwrap_or_default();
        let found = regex.find_iter(text).map(|found| found.range());
        let moved = found.map(|at| at.start + within.start..at.end + within.start);
        moved.collect()
    };
    let mut all = find(&IN_WORDS, 0..text.len());
    let front = front_matter(text).map_or(0, |front| {
        let fields = text.get(front.range.clone()).unwrap_or_default();
        all.extend(names(fields, front.kind));
        all.extend(find(&PATH, front.range.clone()));
        front.range.end
    });

    let body = text.get(front..).unwrap_or_default();
    let events = Parser::new_ext(body, dialect_options()).into_offset_iter();
    let definitions = events.reference_definitions().iter();
    all.extend(definitions.map(|(_, given)| given.span.start + front..given.span.end + front));
    // The links and pictures we are in, and whether their words are what they lead to.
    // What is before `at` is dealt with.
    let (mut within, mut at) = (vec![], 0);
    for (event, range) in events {
        let range = range.start + front..range.end + front;
        match event {
            Event::Start(Tag::Link { link_type, .. } | Tag::Image { link_type, .. }) => {
                if within.is_empty() {
                    at = range.start;
                }
                within.push(!matches!(link_type, LinkType::Inline | LinkType::Reference));
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                within.pop();
                if within.is_empty() {
                    all.push(at..range.end);
                }
            }
            Event::Text(_) | Event::Code(_) if !within.is_empty() && !within.contains(&true) => {
                all.push(at..range.start);
                at = range.end;
            }
            Event::InlineHtml(_) => all.push(range),
            Event::Start(Tag::HtmlBlock) => all.extend(find(&TAG, range)),
            _ => {}
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` without what leads somewhere.
    fn words(text: &str) -> String {
        let all = addresses(text);
        let is_word = |at: &usize| !all.iter().any(|range| range.contains(at));
        let words = text.char_indices().filter(|(at, _)| is_word(at));
        words.map(|(_, c)| c).collect()
    }

    #[test]
    fn only_the_words_of_a_link_are_words() {
        for (text, left) in [
            ("看[写作](写.md \"写\")和![图](写.png)吧", "看写作和图吧"),
            ("[**写**作`w`](写.md)", "写作`w`"),
            ("[![图](写.png)写](写.md)", "图写"),
            // The words are the address, or the name of one.
            (
                "a <https://a.org/写作> b <HTTPS://a.org> <a@b.org>",
                "a  b  ",
            ),
            ("a[](写.md)![](写.png)b", "ab"),
            (
                "[写]和![写][]和[作][写]和[没有]\n\n[写]: 写.md \"写\"",
                "和[]和作和[没有]\n\n",
            ),
        ] {
            assert_eq!(words(text), left, "{text}");
        }
    }

    #[test]
    fn what_the_parser_takes_for_words_can_lead_somewhere() {
        for (text, left) in [
            ("见https://a.org/写（作），再写", "见（作），再写"),
            ("https://a.org/w_(x)?a[写]=写&b 写", " 写"),
            ("https://a.org/O'写/写", ""),
            ("[见](https://a.org/w_(x))写 WWW.写.org 写", "见写  写"),
            ("**https://a.org**，写 `https://a.org`写", "**，写 ``写"),
            // Nothing but a space or Chinese punctuation ends most of them.
            ("https://a.org/?a=*写 https://a.org/🍎/cafe\u{301}/写", " "),
            ("见[[写作]]和[[写作|写]]", "见和"),
        ] {
            assert_eq!(words(text), left, "{text}");
        }
    }

    #[test]
    fn a_tag_leads_somewhere_and_what_is_in_it_does_not() {
        for (text, left) in [
            ("写<img src='写.png'>作", "写作"),
            ("<div>\n<img alt='1 > 0' src='写.png'>\n</div>", "\n\n"),
            // Code is only text.
            ("`<a href=写.md>`", "`<a href=写.md>`"),
            (
                "<div>\n<a\n  href=写.md>写</a>\n</div>\n\n1 < 2 > 写",
                "\n写\n\n\n1 < 2 > 写",
            ),
        ] {
            assert_eq!(words(text), left, "{text}");
        }
    }

    #[test]
    fn front_matter_has_words_too() {
        for (text, left) in [
            ("title: 写/作 / 写", ": 写/作 / 写"),
            (
                "tags: [写/作]\n\"写\" : 写\n  - 写",
                ": [写/作]\n: 写\n  - 写",
            ),
            // Paths, and pictures without one. A space can only be in quotes.
            ("a: \"/写 作.md\"\nb: ../写/作 写", ": \"\n: 写"),
            ("a: 图/写.JPG\nb: /写.jpg?写", ": \n:"),
            ("a: 写在写.png里写", ": "),
            ("a: 写在 写.png 里写", ": 写在  里写"),
        ] {
            let yaml = format!("---\n{text}\n---\n[写]\n\n[写]: /写");
            assert_eq!(words(&yaml), format!("---\n{left}\n---\n\n\n"), "{text}");
        }
        assert_eq!(
            words("+++\n写 = \"写: 写\"\n+++\n写"),
            "+++\n= \"写: 写\"\n+++\n写"
        );
    }
}
