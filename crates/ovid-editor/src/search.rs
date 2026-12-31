//! Finding words on the page, and putting others in their place.
//!
//! Markdown's marks are left out, whether the page shows them or not. So the
//! address of a link or a picture isn't found. Where one is there to be read, as in
//! `<https://a.org>`, it is found, but never replaced.

use crate::editor::{Editor, is_control};
use crate::page::Page;
use gpui::Context;
use ovid_markdown::addresses::addresses;
use ovid_text::{Buffer, TextChange};
use regex::{Regex, RegexBuilder};
use std::ops::Range;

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
    /// There is no mark in the middle of it, such as where something bold ends.
    is_whole: bool,
}

impl Found {
    /// What is selected of it. If there is a mark in it that is only where it begins,
    /// so that nobody writes over what the page may hide.
    fn selection(&self) -> Range<usize> {
        match self.is_whole {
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
            for words in words.find_iter(&text) {
                let range = place(words.start())..place(words.end() - 1) + 1;
                // Half of a letter with an accent, or of an emoji, isn't it.
                let is_half = |at| !buffer.is_grapheme_boundary(at);
                if !is_half(range.start) && !is_half(range.end) {
                    let is_whole = range.len() == words.len();
                    self.found.push(Found { range, is_whole });
                }
            }
        }
    }

    /// Those of the places found that can be replaced: there is no mark in them, and
    /// they aren't part of an address. All of the piece is asked, because the name of
    /// one can be far from where it is given. Each place is compared with each address,
    /// which takes long only if there are thousands: 102 is the most in a real piece.
    fn replaceable(&self, buffer: &Buffer) -> Vec<Range<usize>> {
        let addresses = addresses(&buffer.text());
        let is_word = |found: &Range<usize>| {
            let mut addresses = addresses.iter();
            !addresses.any(|at| at.start < found.end && found.start < at.end)
        };
        let whole = self.found.iter().filter(|found| found.is_whole);
        let whole = whole.map(|found| found.range.clone());
        whole.filter(is_word).collect()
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

    fn replaceable(&self) -> Vec<Range<usize>> {
        let search = self.search.as_ref();
        search.map_or(vec![], |search| search.replaceable(&self.buffer))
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
        let here = self.found_here();
        let Some(here) = here.filter(|here| self.replaceable().contains(here)) else {
            self.go_to_next(cx);
            return false;
        };
        // As with a paste, nothing that can't be typed.
        self.replace(here, &with.replace(is_control, ""), cx);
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
        let replaceable = self.replaceable().into_iter();
        let edits: Vec<_> = replaceable.map(|found| (found, &*with)).collect();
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
            "[写]",
            "[写][写]",
            "![作][]",
            "[](写作)",
            "\n[写]: https://写.org \"写\"\n",
            "\n[作]: 写.md\n",
            "<https://a.org/写>",
            "https://a.org/O'写 ",
            "https://a.org/🍎/?a=*写 ",
            "#写 ",
            "# ",
            "> ",
            "- ",
            "&amp;",
            "\\",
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

    /// Where the links and pictures in `text` lead, and the web addresses in it.
    fn destinations(text: &str) -> Vec<String> {
        let all = decorate(text, 0);
        let links = all.links.into_iter().map(|link| link.dest);
        let images = all.images.into_iter().map(|image| image.dest);
        let web = ["https://a.org/O'写", "https://a.org/🍎/?a=*写"];
        let web = web.into_iter().flat_map(|web| text.matches(web));
        links.chain(images).chain(web.map(str::to_owned)).collect()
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
            let replaceable = search.replaceable(&buffer);
            for found in &replaceable {
                prop_assert_eq!(buffer.slice(found.clone()), Some(words.to_owned()));
            }
            let edits: Vec<_> = replaceable.into_iter().map(|found| (found, "画")).collect();
            buffer.replace_all(&edits).unwrap();
            prop_assert_eq!(destinations(&buffer.text()), destinations(&text));
            buffer.undo();
            prop_assert_eq!(buffer.text(), text);
        }
    }
}
