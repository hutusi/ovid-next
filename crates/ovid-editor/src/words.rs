//! Words, for double-click, for moving with Option and the arrow keys, and for telling
//! two versions apart.
//!
//! Chinese has no spaces between words, so a run of characters is divided
//! with Unicode's dictionary. It is a small one (文件夹 is 文件 and 夹 to it);
//! the Mac's own tokenizer knows more, if this turns out to matter.

use icu_segmenter::options::WordBreakInvariantOptions;
use icu_segmenter::{WordSegmenter, WordSegmenterBorrowed};
use std::ops::Range;
use std::sync::OnceLock;

fn segmenter() -> &'static WordSegmenterBorrowed<'static> {
    static SEGMENTER: OnceLock<WordSegmenterBorrowed<'static>> = OnceLock::new();
    SEGMENTER.get_or_init(|| WordSegmenter::new_dictionary(WordBreakInvariantOptions::default()))
}

/// The pieces of `line`, and whether each is a word (not space or
/// punctuation).
fn pieces(line: &str) -> Vec<(Range<usize>, bool)> {
    let mut from = 0;
    let mut out = vec![];
    for (to, kind) in segmenter().segment_str(line).iter_with_word_type() {
        if to > from {
            out.push((from..to, kind.is_word_like()));
            from = to;
        }
    }
    out
}

/// All of `text`, divided into words and what is between them.
pub fn divide(text: &str) -> Vec<&str> {
    let pieces = pieces(text).into_iter();
    pieces.filter_map(|(range, _)| text.get(range)).collect()
}

/// What a double-click at `offset` selects: the word there, or the space
/// or mark if there is none.
pub fn word_at(line: &str, offset: usize) -> Range<usize> {
    let pieces = pieces(line);
    let at = pieces
        .iter()
        .find(|(r, _)| r.contains(&offset))
        .or(pieces.last());
    at.map_or(0..0, |(r, _)| r.clone())
}

/// The end of the word after `offset`; `None` when the line has no more.
pub fn next_end(line: &str, offset: usize) -> Option<usize> {
    pieces(line)
        .into_iter()
        .find(|(r, word)| *word && r.end > offset)
        .map(|(r, _)| r.end)
}

/// The start of the word before `offset`; `None` when there is none.
pub fn prev_start(line: &str, offset: usize) -> Option<usize> {
    pieces(line)
        .into_iter()
        .rfind(|(r, word)| *word && r.start < offset)
        .map(|(r, _)| r.start)
}

#[cfg(test)]
#[allow(clippy::string_slice)]
mod tests {
    use super::*;

    #[test]
    fn chinese_is_divided_into_words() {
        let line = "打开软件，整理文件";
        assert_eq!(&line[word_at(line, 0)], "打开");
        assert_eq!(&line[word_at(line, line.find('件').unwrap())], "软件");
        assert_eq!(&line[word_at(line, line.find('，').unwrap())], "，");
    }

    #[test]
    fn moving_skips_space_and_marks() {
        let line = "写作, then rest";
        assert_eq!(next_end(line, 0), Some("写作".len()));
        assert_eq!(next_end(line, "写作".len()), Some("写作, then".len()));
        assert_eq!(prev_start(line, line.len()), Some("写作, then ".len()));
        assert_eq!(prev_start(line, "写作, ".len()), Some(0));
        assert_eq!(prev_start(line, 0), None);
        assert_eq!(next_end("。", 0), None);
    }

    #[test]
    fn an_empty_line_has_no_word() {
        assert_eq!(word_at("", 0), 0..0);
        assert_eq!(word_at("a", 1), 0..1);
    }
}
