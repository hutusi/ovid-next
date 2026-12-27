//! Typed text, and input methods.
//!
//! All typing comes through here, as macOS sends it: plain text, or text
//! being composed that is replaced until it is committed. macOS counts in
//! UTF-16 units and the buffer in bytes, so each range is converted on the
//! way in and out; one that does not name whole characters is refused.
//!
//! A composition is one undo step. What the input method puts here is text
//! and only text: it never starts a list, closes a quote or runs a command,
//! because a Chinese input method commits punctuation as part of a phrase.

use crate::editor::{Editor, EditorEvent, is_control};
use gpui::{
    Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window, point, px, size,
};
use std::ops::Range;
use std::time::{Duration, Instant};

/// A pause this long ends an undo step.
const PAUSE: Duration = Duration::from_millis(900);

impl Editor {
    fn bytes_of(&self, range: &Range<usize>) -> Option<Range<usize>> {
        let start = self.buffer.utf16_to_byte_exact(range.start)?;
        let end = self.buffer.utf16_to_byte_exact(range.end)?;
        (start <= end).then_some(start..end)
    }

    fn to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.buffer.byte_to_utf16(range.start)..self.buffer.byte_to_utf16(range.end)
    }

    /// What new text replaces: the range asked for, the composition, or the
    /// selection.
    fn target(&self, range: Option<Range<usize>>) -> Option<Range<usize>> {
        match range {
            Some(r) => self.bytes_of(&r),
            None => Some(self.marked.clone().unwrap_or_else(|| self.selection())),
        }
    }

    pub(crate) fn cancel_composition(&mut self, cx: &mut Context<Self>) {
        self.marked = None;
        let undone = self.buffer.cancel_open_group();
        self.reverted(undone, cx);
        cx.emit(EditorEvent::Changed);
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let len = self.buffer.byte_to_utf16(self.buffer.len_bytes());
        if range.start > range.end || range.start > len {
            return None;
        }
        // Widened to whole characters.
        let start = self.buffer.utf16_to_byte(range.start);
        let mut end = self.buffer.utf16_to_byte(range.end);
        if self.buffer.byte_to_utf16(end) < range.end.min(len) {
            end = self.buffer.next_char(end);
        }
        let whole = start..end.max(start);
        *adjusted = Some(self.to_utf16(&whole));
        self.buffer.slice(whole)
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.to_utf16(&self.selection()),
            reversed: self.caret < self.anchor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.to_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.end_composition(cx);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text.contains(is_control) {
            self.end_composition(cx);
            return;
        }
        let Some(range) = self.target(range) else {
            return;
        };
        if self.marked.is_some() {
            if text.is_empty() && self.marked.as_ref() == Some(&range) {
                self.cancel_composition(cx);
                return;
            }
            self.splice(range, text, cx);
            self.end_composition(cx);
            return;
        }
        let now = Instant::now();
        let paused = self.typed.is_none_or(|t| now.duration_since(t) > PAUSE);
        if paused || !range.is_empty() {
            self.buffer.commit_group();
        }
        self.typed = Some(now);
        self.splice(range, text, cx);
        if text.chars().any(char::is_whitespace) {
            self.buffer.commit_group();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(range) = self.target(range) else {
            return;
        };
        if self.marked.is_none() {
            if text.is_empty() {
                return;
            }
            self.buffer.commit_group();
        } else if text.is_empty() && self.marked.as_ref() == Some(&range) {
            self.cancel_composition(cx);
            return;
        }
        let start = range.start;
        // Moving through candidates sends the same text with another
        // selection.
        let same = self.marked.as_ref() == Some(&range)
            && self.buffer.slice(range.clone()).as_deref() == Some(text);
        if !same && !self.splice(range, text, cx) {
            return;
        }
        if text.is_empty() {
            self.end_composition(cx);
        } else {
            self.marked = Some(start..start + text.len());
        }
        // The selection is in UTF-16 units from the start of the new text.
        let byte = |units: usize| {
            let mut seen = 0;
            text.char_indices()
                .find(|(_, c)| {
                    let here = seen >= units;
                    seen += c.len_utf16();
                    here
                })
                .map_or(text.len(), |(i, _)| i)
        };
        let end = text.len();
        let (anchor, caret) = selected.map_or((end, end), |s| (byte(s.start), byte(s.end)));
        self.select(start + anchor, start + caret);
        self.touched(cx);
    }

    /// Where `range` is on screen, which is where the candidates appear: as
    /// tall as the text itself, not as its row, so they sit close to it.
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let start = self.buffer.utf16_to_byte(range.start);
        let end = self.buffer.utf16_to_byte(range.end).max(start);
        let ts = window.text_system().clone();
        let line = self.buffer.line_of(start);
        // For a word scrolled off the top this is the top edge, which is as
        // good a place as any.
        let mut y = -self.top.y;
        for l in self.top.line..line {
            y += self.height(l, &ts);
            if y > self.view.height {
                break;
            }
        }
        let from = self.buffer.line_start(line);
        let laid = self.laid(line, &ts);
        // A range inside the composition is about its first character; the
        // caret alone may be at the end of a wrapped row.
        let (row, x0) = laid.caret(start - from, start == end && self.upstream);
        let to = end.min(self.buffer.line_end(line)) - from;
        let (last, x1) = laid.caret(to, true);
        let x1 = if last == row {
            x1.max(x0)
        } else {
            self.view.width
        };
        let (top, height) = laid.caret_box();
        let y = y + self.above(line) + row as f32 * laid.metrics.row + top;
        let origin = self.view.origin + point(px(self.view.left + x0), px(y));
        Some(Bounds::new(
            origin,
            size(px((x1 - x0).max(1.0)), px(height)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let (x, y) = self.local(at);
        let ts = window.text_system().clone();
        let (offset, _) = self.hit(x, y, &ts);
        Some(self.buffer.byte_to_utf16(offset))
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.buffer.byte_to_utf16(self.buffer.len_bytes()))
    }
}
