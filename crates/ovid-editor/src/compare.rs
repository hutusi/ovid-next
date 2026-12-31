//! What is different between two versions of a piece, as one text with both in it:
//! what was taken out, followed by what has come in its place.

use crate::words;
use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};
use std::ops::Range;
use std::time::{Duration, Instant};

/// How long to look for the smallest difference. What is found by then is right,
/// too, but may take out more than it needs to and put it back.
const LONGEST: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Comparison {
    pub text: String,
    /// Where in `text` something is that only the old version has.
    pub removed: Vec<Range<usize>>,
    /// The same for the new one.
    pub added: Vec<Range<usize>>,
}

enum Part {
    Same(String),
    /// What each has at a place where they differ.
    Changed(String, String),
}

impl Comparison {
    pub fn of(old: &str, new: &str) -> Self {
        let until = Instant::now() + LONGEST;
        // Other line breaks are no difference to a writer.
        let (old, new) = (old.replace("\r\n", "\n"), new.replace("\r\n", "\n"));
        let mut all = Self::default();
        for part in differences(&paragraphs(&old), &paragraphs(&new), until) {
            match part {
                Part::Changed(old, new) if !old.is_empty() && !new.is_empty() => {
                    let words = differences(&words::divide(&old), &words::divide(&new), until);
                    smooth(words).iter().for_each(|part| all.push(part));
                }
                part => all.push(&part),
            }
        }
        all
    }

    fn push(&mut self, part: &Part) {
        let mut add = |text: &str| {
            let from = self.text.len();
            self.text.push_str(text);
            (!text.is_empty()).then_some(from..self.text.len())
        };
        match part {
            Part::Same(text) => drop(add(text)),
            Part::Changed(old, new) => {
                self.removed.extend(add(old));
                self.added.extend(add(new));
            }
        }
    }

    /// Whether something in `range` is only in one of them.
    pub fn is_changed(&self, range: &Range<usize>) -> bool {
        [&self.removed, &self.added]
            .iter()
            .any(|list| !touching(list, range).is_empty())
    }
}

/// Those of `ranges` that are in `here`, at least in part. There can be thousands on
/// a page, and they are in order.
pub(crate) fn touching<'a>(ranges: &'a [Range<usize>], here: &Range<usize>) -> &'a [Range<usize>] {
    let from = ranges.partition_point(|r| r.end <= here.start);
    let to = ranges.partition_point(|r| r.start < here.end);
    ranges.get(from..to).unwrap_or_default()
}

/// The lines of `text`, each with the blank ones after it. Those are all alike, and
/// would be taken for what a page written anew still has of the old one.
fn paragraphs(text: &str) -> Vec<&str> {
    let mut starts = vec![];
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if at == 0 || !line.trim().is_empty() {
            starts.push(at);
        }
        at += line.len();
    }
    let ends = starts.iter().copied().skip(1).chain([at]);
    let ranges = starts.iter().copied().zip(ends);
    ranges.filter_map(|(a, b)| text.get(a..b)).collect()
}

fn differences(old: &[&str], new: &[&str], until: Instant) -> Vec<Part> {
    let text = |all: &[&str], range| all.get::<Range<_>>(range).unwrap_or_default().concat();
    let found = capture_diff_slices_deadline(Algorithm::Myers, old, new, Some(until));
    let part = |op: DiffOp| match op {
        DiffOp::Equal { .. } => Part::Same(text(old, op.old_range())),
        _ => Part::Changed(text(old, op.old_range()), text(new, op.new_range())),
    };
    found.into_iter().map(part).collect()
}

/// Join changes that have less between them than they change themselves. A word that
/// a sentence written anew happens to have, too, only makes it harder to read.
fn smooth(parts: Vec<Part>) -> Vec<Part> {
    let mut out: Vec<Part> = vec![];
    for part in parts {
        if let Part::Changed(old, new) = &part
            && let [.., Part::Changed(before, after), Part::Same(same)] = &mut out[..]
            && !same.contains('\n')
            && same.len() <= old.len().max(new.len())
            && same.len() <= before.len().max(after.len())
            // What was only added isn't shown as taken out, or the other way round.
            && before.len() + old.len() > 0
            && after.len() + new.len() > 0
        {
            before.extend([same.as_str(), old]);
            after.extend([same.as_str(), new]);
            out.pop();
        } else {
            out.push(part);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The comparison, with `[-…-]` around what was taken out and `{…}` around what
    /// was added.
    fn compare(old: &str, new: &str) -> String {
        let all = Comparison::of(old, new);
        let marks = |list: &[Range<usize>], from: &'static str, to: &'static str| {
            let marks = list
                .iter()
                .flat_map(|r| [(r.end, 0, to), (r.start, 1, from)]);
            marks.collect::<Vec<_>>()
        };
        let mut marks = [marks(&all.removed, "[-", "-]"), marks(&all.added, "{", "}")].concat();
        marks.sort_unstable();
        let mut text = all.text;
        for (at, _, mark) in marks.into_iter().rev() {
            text.insert_str(at, mark);
        }
        text
    }

    #[test]
    fn a_change_is_shown_by_the_word() {
        for (old, new, both) in [
            ("甲\n\n乙", "甲\n\n乙", "甲\n\n乙"),
            (
                "多半会把它吓走。\n\n隔一天再读，它们大多要删掉。",
                "多半会把它问跑。\n\n隔一天再读，留下来的通常是那些不起眼的句子。",
                "多半会把它[-吓走-]{问跑}。\n\n隔一天再读，[-它们大多要删掉-]{留下来的通常是那些不起眼的句子}。",
            ),
            (
                "the quick fox",
                "a quick dog",
                "[-the-]{a} quick [-fox-]{dog}",
            ),
            ("", "新的", "{新的}"),
            ("旧的", "", "[-旧的-]"),
        ] {
            assert_eq!(compare(old, new), both);
        }
    }

    #[test]
    fn a_paragraph_comes_and_goes_as_a_whole() {
        let (one, two) = ("一段话。\n\n又一段。\n", "一段话。\n\n中间。\n\n又一段。\n");
        assert_eq!(compare(one, two), "一段话。\n\n{中间。\n\n}又一段。\n");
        assert_eq!(compare(two, one), "一段话。\n\n[-中间。\n\n-]又一段。\n");
        // The one that stays is found, though it has changed.
        assert_eq!(
            compare("先删掉这个。\n\n然后改了一点。", "然后改了很多。"),
            "[-先删掉这个。\n\n-]然后改了[-一点-]{很多}。"
        );
        // At the end of the file, without a line break.
        assert_eq!(compare("甲", "甲\n\n乙"), "甲{\n\n乙}");
    }

    #[test]
    fn a_sentence_written_anew_isnt_a_patchwork() {
        assert_eq!(
            compare("他昨天去了学校上课", "我们明天去公园里玩"),
            "[-他昨天去了学校上课-]{我们明天去公园里玩}"
        );
        // But nothing that stayed is said to be new.
        assert_eq!(compare("去", "明天去上课"), "{明天}去{上课}");
    }

    #[test]
    fn line_breaks_of_another_kind_are_no_change() {
        assert_eq!(compare("甲\r\n\r\n乙\r\n", "甲\n\n乙\n"), "甲\n\n乙\n");
    }

    #[test]
    fn it_is_known_what_has_changed() {
        let all = Comparison::of("甲乙丙丁", "甲乙丙丁，戊");
        let at = "甲乙丙丁".len();
        assert!(!all.is_changed(&(0..at)) && all.is_changed(&(at - 3..at + 1)));
        assert!(!all.is_changed(&(at..at)));
    }

    proptest! {
        #[test]
        fn both_versions_are_in_it(
            old in prop::collection::vec("[写作a。，# \n]{0,4}", 0..12),
            new in prop::collection::vec("[写作a。，# \n]{0,4}", 0..12),
        ) {
            let (old, new) = (old.concat(), new.concat());
            let all = Comparison::of(&old, &new);
            let without = |ranges: &[Range<usize>]| {
                let mut text = all.text.clone();
                for range in ranges.iter().rev() {
                    text.replace_range(range.clone(), "");
                }
                text
            };
            prop_assert_eq!(without(&all.added), old);
            prop_assert_eq!(without(&all.removed), new);
        }
    }
}
