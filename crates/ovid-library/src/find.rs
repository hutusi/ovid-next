//! Finding pieces by the words in them.

use crate::folder::Entry;
use ovid_markdown::front_matter::front_matter;
use ovid_markdown::gist::Plain;
use ovid_markdown::tags::only_tags;
use regex::{Error, Regex, RegexBuilder};
use std::ops::Range;
use std::sync::Arc;

/// How many lines of one piece are shown, so that the others have room.
const IN_ONE: usize = 3;
/// How much of a line is shown before the words, and in all, in characters.
const BEFORE: usize = 16;
const SHOWN: usize = 160;
/// What Markdown may have between two characters that are read as one word.
const MARKS: &str = r"(?:[*_~`$\\\[]|\](?:\([^\n]*?\))?)*";

/// The words to find, which can be in any order. Capital letters are the same as
/// small ones.
pub struct Query {
    words: Vec<Regex>,
    any: Regex,
    /// The words as they may be in Markdown.
    marked: Vec<Regex>,
}

/// A line with the words in it.
#[derive(Debug, Clone)]
pub struct Line {
    pub entry: Arc<Entry>,
    /// Where the first of them is in the text of the piece.
    pub at: Range<usize>,
    /// What to show: the part with the words, without Markdown's marks.
    pub text: String,
}

impl Line {
    /// Where the words are in `text`, which is what the piece says now: in the
    /// same line, wherever that is. None if it is gone.
    pub fn place_in(&self, text: &str) -> Option<Range<usize>> {
        let before = self.entry.text.get(..self.at.start)?;
        let start = before.rfind('\n').map_or(0, |at| at + 1);
        let line = self.entry.text.get(start..)?.lines().next()?;
        let mut end = 0;
        let lines = text.split_inclusive('\n').map(|line| {
            end += line.len();
            (end - line.len(), line)
        });
        let same = lines.filter(|(_, now)| now.trim_end() == line.trim_end());
        let (now, _) = same.min_by_key(|(at, _)| at.abs_diff(start))?;
        Some(now + self.at.start - start..now + self.at.end - start)
    }
}

impl Query {
    /// The words in `text`. It fails only if they are far too long.
    pub fn new(text: &str) -> Result<Self, Error> {
        let mut words: Vec<_> = text.split_whitespace().collect();
        // Of two that begin the same, the longer one is marked.
        words.sort_by_key(|word| std::cmp::Reverse(word.len()));
        let regex = |word: &str| RegexBuilder::new(word).case_insensitive(true).build();
        let plain: Vec<_> = words.iter().map(|word| regex::escape(word)).collect();
        let marked = words.iter().map(|word| {
            let characters = word.chars().map(|c| regex::escape(&c.to_string()));
            characters.collect::<Vec<_>>().join(MARKS)
        });
        Ok(Self {
            any: regex(&plain.join("|"))?,
            words: plain.iter().map(|w| regex(w)).collect::<Result<_, _>>()?,
            marked: marked.map(|w| regex(&w)).collect::<Result<_, _>>()?,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// Whether `text` has all the words.
    pub fn is_in(&self, text: &str) -> bool {
        self.words.iter().all(|word| word.is_match(text))
    }

    /// Whether `markdown` can have all the words once it is read.
    fn may_be_in(&self, markdown: &str) -> bool {
        self.marked.iter().all(|word| word.is_match(markdown))
    }

    /// Where any of the words are in `text`.
    pub fn marks(&self, text: &str) -> Vec<Range<usize>> {
        let marks = self.any.find_iter(text).map(|found| found.range());
        marks.filter(|mark| !mark.is_empty()).collect()
    }

    /// The first `most` pieces with the words in their name. Those that begin
    /// with one come first.
    pub fn pieces(&self, entries: &[Arc<Entry>], most: usize) -> Vec<Arc<Entry>> {
        let mut found: Vec<_> = entries.iter().filter(|e| self.is_in(e.name())).collect();
        found.sort_by_key(|e| self.any.find(e.name()).is_none_or(|word| word.start() > 0));
        found.into_iter().take(most).cloned().collect()
    }

    /// The first `most` lines with the words in them. Names and front matter are
    /// left out, and so is what isn't there to be read, such as tags.
    pub fn lines(&self, entries: &[Arc<Entry>], most: usize) -> Vec<Line> {
        let entries = entries.iter().filter(|entry| self.may_be_in(&entry.text));
        let lines = entries.flat_map(|entry| self.lines_of(entry).take(IN_ONE));
        lines.take(most).collect()
    }

    fn lines_of(&self, entry: &Arc<Entry>) -> impl Iterator<Item = Line> {
        let text = entry.text.as_str();
        // Up to where the text has been looked at.
        let mut end = front_matter(text).map_or(0, |front| front.range.end);
        let mut named = false;
        // Lines without the longest word need no look at all.
        let longest = self.marked.iter().take(1);
        let found = longest.flat_map(move |word| word.find_iter(text));
        found.filter_map(move |word| {
            if word.start() < end {
                return None;
            }
            let start = text.get(..word.start())?.rfind('\n').map_or(0, |at| at + 1);
            let line = text.get(start..)?.lines().next()?;
            end = start + line.len();
            if !self.may_be_in(line) {
                return None;
            }
            let plain = Plain::of(line);
            let read = plain.text.trim();
            let is_name = read == entry.gist.title && !std::mem::replace(&mut named, true);
            if is_name || only_tags(read) || !self.is_in(read) {
                return None;
            }
            let first = plain.source(self.any.find(&plain.text)?.range())?;
            Some(Line {
                entry: entry.clone(),
                at: start + first.start..start + first.end,
                text: self.part_of(read),
            })
        })
    }

    /// As much of `line` as there is room for, from just before the first word.
    fn part_of(&self, line: &str) -> String {
        let first = self.any.find(line).map_or(0, |word| word.start());
        let before = line.char_indices().take_while(|(at, _)| *at < first);
        let skipped = before.count().saturating_sub(BEFORE);
        let shown = line.chars().skip(skipped).take(SHOWN);
        let dots = if skipped > 0 { "…" } else { "" };
        dots.chars().chain(shown).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::look;
    use proptest::prelude::*;
    use std::fs;
    use std::time::{Duration, SystemTime};
    use tempfile::TempDir;

    /// Pieces with these texts, the latest first.
    fn pieces(texts: &[&str]) -> Vec<Arc<Entry>> {
        let folder = TempDir::new().unwrap();
        for (n, text) in texts.iter().enumerate() {
            let path = folder.path().join(format!("piece {n}.md"));
            fs::write(&path, text).unwrap();
            let file = fs::File::options().write(true).open(&path).unwrap();
            let ago = Duration::from_secs(60 * n as u64);
            file.set_modified(SystemTime::now() - ago).unwrap();
        }
        look(folder.path(), &[]).entries
    }

    fn names(words: &str, entries: &[Arc<Entry>]) -> Vec<String> {
        let found = Query::new(words).unwrap().pieces(entries, 9);
        found.iter().map(|e| e.name().to_owned()).collect()
    }

    fn lines(words: &str, entries: &[Arc<Entry>]) -> Vec<String> {
        let found = Query::new(words).unwrap().lines(entries, 9);
        found.into_iter().map(|line| line.text).collect()
    }

    #[test]
    fn a_piece_is_found_by_its_name() {
        let entries = pieces(&["# 写给自己看", "Using Claude Code", "", "Code, in Rust"]);
        assert_eq!(names("自己", &entries), ["写给自己看"]);
        assert_eq!(names("CODE claude", &entries), ["Using Claude Code"]);
        // One that begins with it comes first.
        assert_eq!(
            names("code", &entries),
            ["Code, in Rust", "Using Claude Code"]
        );
        // This one has only a file name.
        assert_eq!(names("piece", &entries), ["piece 2"]);
        assert_eq!(names(" ", &entries).len(), 4);
        assert!(names("a.c", &entries).is_empty());
    }

    #[test]
    fn a_line_is_found_by_its_words() {
        let text = "---\ntitle: 甲\nnote: 写作\n---\n# 甲\n\n**写作**最难。\n\n#写作\n\n\
                    ![写作](a.png)\n\n再说[写作](http://a.b)。\n";
        let entries = pieces(&[text, "# 写作\n\nI Write, and write."]);
        assert_eq!(lines("写作", &entries), ["写作最难。", "再说写作。"]);
        assert_eq!(lines("难 写作", &entries), ["写作最难。"]);
        assert_eq!(lines("write", &entries), ["I Write, and write."]);
        let found = Query::new("写作").unwrap().lines(&entries, 9);
        let at = |n: usize| entries[0].text.get(found[n].at.clone());
        assert_eq!((at(0), at(1)), (Some("写作"), Some("写作")));
        assert_eq!(found[0].at.start, text.find("写作**").unwrap());
        // Only the first line with the name is the name.
        assert_eq!(lines("写作", &pieces(&["写作\n\n写作\n"])), ["写作"]);
    }

    #[test]
    fn the_place_is_that_of_the_word_one_reads() {
        for (before, after) in [
            ("[site](http://needle.org) and ", "."),
            ("![needle](a) <!-- needle --> a_", "_b"),
            ("  - **a** `x", "`"),
            ("`` ` ", " ``"),
            ("&amp; \\* ", " "),
        ] {
            let text = format!("一\n\n{before}needle{after}\n");
            let found = Query::new("needle").unwrap().lines(&pieces(&[&text]), 9);
            let [line] = &found[..] else {
                panic!("{} lines in {text}", found.len());
            };
            assert_eq!(Some(line.at.start), text.rfind("needle"), "{text}");
        }
    }

    /// Some characters can be written as others, which aren't read.
    #[test]
    fn the_place_is_right_after_an_entity() {
        for (line, words, there) in [
            ("Salt &amp; camp.", "amp", "amp."),
            ("&copy; copy", "copy", "copy"),
            ("&#65;65", "65", "65"),
            ("a &amp; b", "&", "&amp; b"),
        ] {
            let text = format!("一\n\n{line}");
            let found = Query::new(words).unwrap().lines(&pieces(&[&text]), 9);
            assert_eq!(Some(found[0].at.start), text.rfind(there), "{text}");
        }
        let found = Query::new("&")
            .unwrap()
            .lines(&pieces(&["一\n\na &amp; b"]), 9);
        assert_eq!(found[0].at.len(), "&amp;".len());
    }

    #[test]
    fn words_are_found_across_marks() {
        let line = "这是**写作**的[难处](http://a.b)和`代码`，*也*是~~乐趣~~。";
        let entries = pieces(&[&format!("一\n\n{line}")]);
        for words in ["写作的难处", "难处和代码", "是乐趣。", "也是 这是写作"] {
            assert_eq!(lines(words, &entries).len(), 1, "{words}");
        }
        assert!(lines("**写作**的", &entries).is_empty());
        // Wikipedia has addresses like these.
        for address in ["http://a.b/c_(d)", "<http://a.b/c_(d)>"] {
            let entries = pieces(&[&format!("一\n\n[加盐]({address})再哈希")]);
            assert_eq!(lines("加盐再", &entries), ["加盐再哈希"], "{address}");
        }
    }

    /// What is in the middle isn't seen, and would be gone with the next key.
    #[test]
    fn words_with_marks_in_them_are_not_a_place_to_write_over() {
        for (line, words, there) in [
            ("[Open](https://openai.com)AI", "openai", "Open]"),
            ("foo![pic](figure.png)bar foobar", "foobar", "foo!"),
            ("**写**作和写作", "写作", "写**"),
            // One character that is written as two.
            ("&fjlig; j", "j", "fjlig"),
        ] {
            let text = format!("一\n\n{line}");
            let found = Query::new(words).unwrap().lines(&pieces(&[&text]), 9);
            let start = text.find(there).unwrap();
            assert_eq!(found[0].at, start..start, "{line}");
        }
    }

    /// Whatever the Markdown is, and even if it is none.
    #[test]
    fn exactly_the_words_are_selected_or_nothing() {
        let bits = [
            "ab", "a", "b", " ", "*", "**", "_", "`", "$", "- ", "[", "](ab)", "![", "<ab>",
            "&amp;", "\\", "\n",
        ];
        let text = prop::collection::vec(prop::sample::select(bits.to_vec()), 1..15);
        let piece = &pieces(&["一"])[0];
        // One in some hundred of these has the words in several parts.
        proptest!(ProptestConfig::with_cases(5000), |(text in text)| {
            let mut entry = Entry::clone(piece);
            entry.text = text.concat();
            let now = format!("新\n{}\n", entry.text);
            for line in Query::new("ab").unwrap().lines(&[Arc::new(entry.clone())], 9) {
                let there = line.place_in(&now).unwrap();
                for (text, at) in [(&entry.text, line.at), (&now, there)] {
                    prop_assert!(matches!(text.get(at), Some("" | "ab")));
                }
            }
        });
    }

    #[test]
    fn the_place_goes_where_its_line_goes() {
        let text = "一\n\n写作\n\n再写作\n\n写作";
        let found = Query::new("写作").unwrap().lines(&pieces(&[text]), 9);
        let last = &found[2];
        for (now, there) in [
            (text.to_owned(), Some(last.at.clone())),
            (
                format!("新{text}"),
                Some(last.at.start + 3..last.at.end + 3),
            ),
            ("写作".to_owned(), Some(0..6)),
            ("写".to_owned(), None),
            ("[a](http://写作.org)".to_owned(), None),
        ] {
            assert_eq!(last.place_in(&now), there, "{now}");
        }
    }

    #[test]
    fn a_long_line_is_shown_from_before_the_words() {
        let entries = pieces(&[&format!(
            "一\n\n{}写作{}",
            "前".repeat(500),
            "后".repeat(500)
        )]);
        let [line] = &lines("写作", &entries)[..] else {
            panic!("one line has it");
        };
        assert!(line.starts_with(&format!("…{}写作后", "前".repeat(BEFORE))));
        assert_eq!(line.chars().count(), SHOWN + 1);
    }

    #[test]
    fn one_piece_does_not_take_all_the_room() {
        let many = format!("一\n\n{}", "写作\n\n".repeat(20));
        let entries = pieces(&[&many, "二\n\n也写作"]);
        assert_eq!(lines("写作", &entries), ["写作", "写作", "写作", "也写作"]);
        assert_eq!(Query::new("写作").unwrap().lines(&entries, 2).len(), 2);
    }

    #[test]
    fn all_the_words_are_marked() {
        let marks = |words: &str, text: &str| Query::new(words).unwrap().marks(text);
        assert_eq!(marks("a b", "A cab"), [0..1, 3..4, 4..5]);
        assert_eq!(marks("写 写作", "写作和写"), [0..6, 9..12]);
        assert!(marks("", "写作").is_empty());
    }
}
