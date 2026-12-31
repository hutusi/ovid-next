//! Finding words on the page, and putting others in their place.
//!
//! Markdown's marks are left out, whether the page shows them or not. So the
//! address of a link or a picture isn't found. Where one is there to be read, as in
//! `<https://a.org>`, it is found, but never changed with the rest.

use crate::editor::{Editor, is_control};
use crate::page::Page;
use gpui::Context;
use ovid_text::{Buffer, TextChange};
use regex::{Regex, RegexBuilder};
use std::ops::Range;
use std::sync::LazyLock;

/// Where something leads: a name for an address, where it is given and where it is
/// used, a web address, and what a tag of HTML has. Other letters than those of
/// English end an address, because Chinese goes on after it without a space. There is
/// no `\b` in it, which would make all of it slow on Chinese text.
static ADDRESS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    let address = r#"^ {0,3}\[[^\]^][^\]]*\]:.*|\]\[[^\]]+\]|https?://[!-~]+|(?:src|href)="[^"]*""#;
    Regex::new(address).ok()
});

/// What is looked for, while something is.
pub(crate) struct Search {
    /// None if nothing has been typed yet.
    words: Option<Regex>,
    /// The first letter of them, which a line has to have.
    first: Option<Regex>,
    /// Where the words are, in order.
    pub found: Vec<Found>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    pub range: Range<usize>,
    /// It can be replaced: there is no mark in the middle, such as where something
    /// bold ends, and it isn't in an address.
    is_plain: bool,
}

impl Found {
    /// What is selected of it. If it can't be replaced that is only where it begins, so
    /// that nobody writes over a mark which the page may hide.
    fn selection(&self) -> Range<usize> {
        match self.is_plain {
            true => self.range.clone(),
            false => self.range.start..self.range.start,
        }
    }
}

impl Search {
    /// Capital letters are the same as small ones.
    fn new(words: &str) -> Self {
        let regex = |words: &str| {
            let regex = RegexBuilder::new(&regex::escape(words))
                .case_insensitive(true)
                .build();
            // It fails only if they are far too long.
            regex.ok().filter(|_| !words.is_empty())
        };
        Self {
            words: regex(words),
            first: regex(&words.chars().take(1).collect::<String>()),
            found: vec![],
        }
    }

    fn look(&mut self, buffer: &Buffer, page: &mut Page) {
        self.found.clear();
        let (Some(words), Some(first)) = (&self.words, &self.first) else {
            return;
        };
        // Reading a line takes far longer than seeing that it can't have them.
        let text = buffer.text();
        let mut lines: Vec<_> = first
            .find_iter(&text)
            .map(|letter| buffer.line_of(letter.start()))
            .collect();
        lines.dedup();
        for line in lines {
            let (mut text, marks) = page.read(buffer, line);
            for mark in marks.iter().rev() {
                text.replace_range(mark.clone(), "");
            }
            let start = buffer.line_start(line);
            // Where a byte that is read is in the piece.
            let place = |at| {
                let skip = |at, mark: &Range<usize>| match mark.start <= at {
                    true => at + mark.len(),
                    false => at,
                };
                start + marks.iter().fold(at, skip)
            };
            let addresses = ADDRESS.iter().flat_map(|address| address.find_iter(&text));
            let addresses: Vec<_> = addresses.map(|address| address.range()).collect();
            for words in words.find_iter(&text) {
                let range = place(words.start())..place(words.end() - 1) + 1;
                // Half of a letter with an accent, or of an emoji, isn't it.
                let is_half = |at| !buffer.is_grapheme_boundary(at);
                if !is_half(range.start) && !is_half(range.end) {
                    let leads =
                        |at: &Range<usize>| at.start < words.end() && words.start() < at.end;
                    let is_plain = range.len() == words.len() && !addresses.iter().any(leads);
                    self.found.push(Found { range, is_plain });
                }
            }
        }
    }
}

impl Editor {
    /// Look for `words` from now on, or for nothing any more.
    pub fn look_for(&mut self, words: Option<&str>, cx: &mut Context<Self>) {
        self.search = words.map(Search::new);
        self.look_again();
        cx.notify();
    }

    /// The text has changed.
    pub(crate) fn look_again(&mut self) {
        if let Some(search) = &mut self.search {
            search.look(&self.buffer, &mut self.page);
        }
    }

    /// The words that are selected, without marks, unless they are what was found or
    /// go on to another line.
    pub fn words_to_find(&mut self) -> Option<String> {
        let selection = self.selection();
        let line = self.buffer.line_of(selection.start);
        if self.at_found().is_some() || self.buffer.line_of(selection.end) != line {
            return None;
        }
        let start = self.buffer.line_start(line);
        let (text, marks) = self.page.read(&self.buffer, line);
        let is_read = |at: &usize| !marks.iter().any(|mark| mark.contains(at));
        let words = text
            .char_indices()
            .filter(|(at, _)| selection.contains(&(start + at)) && is_read(at));
        let words: String = words.map(|(_, c)| c).collect();
        Some(words).filter(|words| !words.is_empty())
    }

    fn all_found(&self) -> &[Found] {
        self.search.as_ref().map_or(&[], |search| &search.found)
    }

    /// Which of the places found is selected, from 0.
    fn at_found(&self) -> Option<usize> {
        let (all, selection) = (self.all_found(), self.selection());
        let at = all.partition_point(|found| found.range.start < selection.start);
        (all.get(at)?.selection() == selection).then_some(at)
    }

    /// Where the words are that were found and are selected now.
    pub(crate) fn found_here(&self) -> Option<Range<usize>> {
        Some(self.all_found().get(self.at_found()?)?.range.clone())
    }

    /// Which of the places found is selected, from 1, and how many there are.
    pub fn count_found(&self) -> (Option<usize>, usize) {
        (self.at_found().map(|at| at + 1), self.all_found().len())
    }

    /// Select the first of the places found from the selection on.
    pub fn go_to_found(&mut self, cx: &mut Context<Self>) {
        let from = self.selection().start;
        let all = self.all_found();
        self.select_found(all.partition_point(|found| found.range.start < from), cx);
    }

    pub fn go_to_next(&mut self, cx: &mut Context<Self>) {
        let from = self.selection().end;
        let next = |found: &Found| found.range.start < from;
        let all = self.all_found();
        let at = self.at_found().map(|at| at + 1);
        self.select_found(at.unwrap_or_else(|| all.partition_point(next)), cx);
    }

    pub fn go_to_previous(&mut self, cx: &mut Context<Self>) {
        let from = self.selection().start;
        let all = self.all_found();
        let at = all.partition_point(|found| found.range.start < from);
        let last = all.len().saturating_sub(1);
        self.select_found(at.checked_sub(1).unwrap_or(last), cx);
    }

    /// Select one of the places found. After the last comes the first, and before
    /// that the last.
    fn select_found(&mut self, at: usize, cx: &mut Context<Self>) {
        let all = self.all_found();
        let found = all.get(at).or(all.first()).map(Found::selection);
        if let Some(found) = found.filter(|_| !self.is_composing()) {
            self.select_range(found, cx);
        }
    }

    /// Put `with` in the place of the words found that are selected, and go on to
    /// the next. True if anything was replaced.
    pub fn replace_found(&mut self, with: &str, cx: &mut Context<Self>) -> bool {
        if self.is_composing() {
            return false;
        }
        let here = self.at_found().and_then(|at| self.all_found().get(at));
        let Some(found) = here.filter(|found| found.is_plain).cloned() else {
            self.go_to_next(cx);
            return false;
        };
        // As with a paste, nothing that can't be typed.
        self.replace(found.range, &with.replace(is_control, ""), cx);
        self.go_to_found(cx);
        true
    }

    /// Put `with` in the place of all words found, as one undo step, except for those
    /// that can't be replaced. True if anything was replaced.
    pub fn replace_all_found(&mut self, with: &str, cx: &mut Context<Self>) -> bool {
        if self.is_composing() {
            return false;
        }
        let with = with.replace(is_control, "");
        let plain = self.all_found().iter().filter(|found| found.is_plain);
        let edits: Vec<_> = plain.map(|found| (found.range.clone(), &*with)).collect();
        let (before, mut caret) = (self.buffer.revision(), [self.selection().start]);
        let change = self.buffer.replace_all(&edits);
        debug_assert!(change.is_ok(), "{edits:?}");
        let change = change.unwrap_or(TextChange::None);
        let replaced = change != TextChange::None;
        self.buffer.map_offsets_before(before, &mut caret);
        self.text_changed(change, cx);
        // The page stays where the writer is reading.
        self.select(caret[0], caret[0]);
        cx.notify();
        replaced
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovid_markdown::decorate::decorate;
    use proptest::prelude::*;

    /// Markdown in which the words can be anywhere: read or hidden, whole or with
    /// marks in them.
    fn markdown() -> impl Strategy<Value = String> {
        let part = prop::sample::select(vec![
            "写",
            "作",
            "写作",
            "W",
            "**",
            "*",
            "`",
            "~~",
            "[",
            "](写作)",
            "![写](写)",
            "[写][写] ",
            "![写][写] ",
            "\n\n[写]: https://写.org \"写\"\n\n",
            "\n\n[作]: 写.md\n\n",
            "<https://a.org/W>",
            "https://a.org/W ",
            "#写 ",
            "# ",
            "> ",
            "- ",
            "&amp;",
            "\\*",
            "<b>",
            "| ",
            "|-|\n",
            "\n\n```\n写\n```\n\n",
            "---\n",
            "$",
            "写 写",
            "\n",
            "\r\n",
            "\n\n",
            "e\u{301}",
        ]);
        prop::collection::vec(part, 0..24).prop_map(|parts| parts.concat())
    }

    /// Where the links and pictures in `text` lead. A link without words is there to
    /// be read as it is.
    fn addresses(text: &str) -> Vec<String> {
        let all = decorate(text, 0);
        let has_words = |at: &Range<usize>| !text.get(at.clone()).unwrap().starts_with("[](");
        let links = all.links.into_iter().filter(|link| has_words(&link.range));
        let links = links.map(|link| link.dest);
        links
            .chain(all.images.into_iter().map(|i| i.dest))
            .collect()
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        #[test]
        fn only_words_that_can_be_read_are_replaced(
            text in markdown(),
            words in prop::sample::select(vec!["写", "写作", "作写", "作", "W"]),
        ) {
            let mut buffer = Buffer::open(text.as_bytes()).unwrap();
            let mut search = Search::new(words);
            search.look(&buffer, &mut Page::new(&buffer));
            let plain = || search.found.iter().filter(|found| found.is_plain);
            for found in plain() {
                prop_assert_eq!(buffer.slice(found.range.clone()), Some(words.to_owned()));
            }
            let edits: Vec<_> = plain().map(|found| (found.range.clone(), "画")).collect();
            buffer.replace_all(&edits).unwrap();
            prop_assert_eq!(addresses(&buffer.text()), addresses(&text));
            buffer.undo();
            prop_assert_eq!(buffer.text(), text);
        }
    }
}
