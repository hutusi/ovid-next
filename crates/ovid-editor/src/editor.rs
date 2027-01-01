//! The selection, editing, moving and scrolling.

use crate::compare::Comparison;
use crate::page::{Focus, Page};
use crate::search::Search;
use crate::style::{LineKind, PageStyle};
use crate::{element::EditorElement, pictures, pictures::NewPicture, words};
use actions::*;
use gpui::{
    App, AppContext as _, Bounds, ClipboardEntry, ClipboardItem, Context, EventEmitter,
    ExternalPaths, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyBinding,
    ParentElement, Pixels, Point, Render, SharedString, Styled, Task, Window, WindowTextSystem,
    div,
};
use ovid_markdown::BlockIndex;
use ovid_markdown::commands::{self, Command, Outcome};
use ovid_markdown::continuation::{self, Lines};
use ovid_markdown::paragraph;
use ovid_text::{Buffer, OpenError, Reverted, Snapshot, State, TextChange};
use std::ops::{Range, RangeInclusive};
use std::path::Path;
use std::time::{Duration, Instant};

#[allow(missing_docs)]
pub mod actions {
    gpui::actions!(
        editor,
        [
            Backspace,
            Delete,
            DeleteWordLeft,
            DeleteWordRight,
            DeleteToLineStart,
            Left,
            Right,
            Up,
            Down,
            WordLeft,
            WordRight,
            LineStart,
            LineEnd,
            PageUp,
            PageDown,
            DocumentStart,
            DocumentEnd,
            SelectLeft,
            SelectRight,
            SelectUp,
            SelectDown,
            SelectWordLeft,
            SelectWordRight,
            SelectLineStart,
            SelectLineEnd,
            SelectDocumentStart,
            SelectDocumentEnd,
            SelectAll,
            Newline,
            LineBreak,
            Undo,
            Redo,
            Cut,
            Copy,
            Paste,
            Bold,
            Italic,
            Link,
            Heading,
            Quote,
        ]
    );
}

/// The keys of the page, as in other Mac apps.
pub fn key_bindings() -> Vec<KeyBinding> {
    let on = Some("Editor");
    vec![
        KeyBinding::new("backspace", Backspace, on),
        KeyBinding::new("shift-backspace", Backspace, on),
        KeyBinding::new("delete", Delete, on),
        KeyBinding::new("alt-backspace", DeleteWordLeft, on),
        KeyBinding::new("alt-delete", DeleteWordRight, on),
        KeyBinding::new("cmd-backspace", DeleteToLineStart, on),
        KeyBinding::new("left", Left, on),
        KeyBinding::new("right", Right, on),
        KeyBinding::new("up", Up, on),
        KeyBinding::new("down", Down, on),
        KeyBinding::new("ctrl-b", Left, on),
        KeyBinding::new("ctrl-f", Right, on),
        KeyBinding::new("ctrl-p", Up, on),
        KeyBinding::new("ctrl-n", Down, on),
        KeyBinding::new("ctrl-a", LineStart, on),
        KeyBinding::new("ctrl-e", LineEnd, on),
        KeyBinding::new("ctrl-h", Backspace, on),
        KeyBinding::new("ctrl-d", Delete, on),
        KeyBinding::new("alt-left", WordLeft, on),
        KeyBinding::new("alt-right", WordRight, on),
        KeyBinding::new("cmd-left", LineStart, on),
        KeyBinding::new("cmd-right", LineEnd, on),
        KeyBinding::new("home", LineStart, on),
        KeyBinding::new("end", LineEnd, on),
        KeyBinding::new("pageup", PageUp, on),
        KeyBinding::new("pagedown", PageDown, on),
        KeyBinding::new("cmd-up", DocumentStart, on),
        KeyBinding::new("cmd-down", DocumentEnd, on),
        KeyBinding::new("shift-left", SelectLeft, on),
        KeyBinding::new("shift-right", SelectRight, on),
        KeyBinding::new("shift-up", SelectUp, on),
        KeyBinding::new("shift-down", SelectDown, on),
        KeyBinding::new("alt-shift-left", SelectWordLeft, on),
        KeyBinding::new("alt-shift-right", SelectWordRight, on),
        KeyBinding::new("cmd-shift-left", SelectLineStart, on),
        KeyBinding::new("cmd-shift-right", SelectLineEnd, on),
        KeyBinding::new("cmd-shift-up", SelectDocumentStart, on),
        KeyBinding::new("cmd-shift-down", SelectDocumentEnd, on),
        KeyBinding::new("cmd-a", SelectAll, on),
        KeyBinding::new("enter", Newline, on),
        KeyBinding::new("shift-enter", LineBreak, on),
        KeyBinding::new("cmd-z", Undo, on),
        KeyBinding::new("cmd-shift-z", Redo, on),
        KeyBinding::new("cmd-x", Cut, on),
        KeyBinding::new("cmd-c", Copy, on),
        KeyBinding::new("cmd-v", Paste, on),
        KeyBinding::new("cmd-b", Bold, on),
        KeyBinding::new("cmd-i", Italic, on),
        KeyBinding::new("cmd-k", Link, on),
    ]
}

#[derive(Debug, Clone)]
pub enum EditorEvent {
    /// The text changed, or a composition ended and what it left is text.
    Changed,
    /// These were pasted or dropped. They need files, and then [`Editor::put_pictures`].
    Pictures(Vec<NewPicture>),
}

/// The top edge of the view: this many pixels below the top of a line.
/// Tied to a line, not to the start of the document, so text above can
/// change height without moving what is being read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Top {
    pub line: usize,
    pub y: f32,
}

/// Where the page was drawn last.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct View {
    pub origin: Point<Pixels>,
    pub height: f32,
    /// The column's left edge, from the origin, and its width.
    pub left: f32,
    pub width: f32,
}

/// What a drag selects by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unit {
    Character,
    Word,
    Line,
}

pub struct Editor {
    pub(crate) buffer: Buffer,
    pub(crate) page: Page,
    /// It shows two versions, and nothing can be written on it.
    pub(crate) is_comparison: bool,
    pub(crate) style: PageStyle,
    pub(crate) focus: FocusHandle,
    pub(crate) anchor: usize,
    pub(crate) caret: usize,
    /// The caret is at the end of a wrapped row, not the start of the next.
    pub(crate) upstream: bool,
    /// Where Up and Down aim, from the column's left edge.
    goal: Option<f32>,
    /// What an input method is composing.
    pub(crate) marked: Option<Range<usize>>,
    pub(crate) top: Top,
    /// Where `top`'s line starts, and in which revision of the text.
    top_start: (u64, usize),
    pub(crate) view: View,
    /// Bring the caret into view when next drawn.
    pub(crate) follow: bool,
    /// How far below the view's top the caret's row is, if it is in view.
    pub(crate) caret_y: Option<f32>,
    /// The rows are other ones than those last drawn: the column has got
    /// another width, or the text another size.
    pub(crate) reflowed: bool,
    /// What the mouse pressed on, while it is down.
    pub(crate) drag: Option<(Range<usize>, Unit)>,
    /// The rows of the selection that are in view, where they are drawn.
    pub(crate) selected: Vec<Bounds<Pixels>>,
    /// The same for what was added, if it shows two versions.
    pub(crate) added: Vec<Bounds<Pixels>>,
    /// The same for the words found, and for those of them that are selected.
    pub(crate) found: Vec<Bounds<Pixels>>,
    pub(crate) found_here: Vec<Bounds<Pixels>>,
    pub(crate) search: Option<Search>,
    pub(crate) caret_on: bool,
    pub(crate) placeholder: Option<SharedString>,
    blink: Option<Task<()>>,
    /// When something was last typed: a pause ends an undo step.
    pub(crate) typed: Option<Instant>,
}

/// The space above the first line.
pub(crate) const PAD_TOP: f32 = 36.0;

/// How far from the edges of the view the caret stays while something is looked
/// for: the panel for that is in front of the top of the page. That much is above
/// the first line then, too, or nothing could bring it out from behind the panel.
const BELOW_PANEL: f32 = 120.0;

/// How much of what comes before the first difference is in view.
const BEFORE_CHANGE: f32 = 160.0;

impl EventEmitter<EditorEvent> for Editor {}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

struct BufferLines<'a>(&'a Buffer);

impl Lines for BufferLines<'_> {
    fn line_of(&self, offset: usize) -> usize {
        self.0.line_of(offset)
    }
    fn line_start(&self, line: usize) -> usize {
        self.0.line_start(line)
    }
    fn line_text(&self, line: usize) -> String {
        self.0.line_text(line)
    }
    fn slice(&self, range: Range<usize>) -> Option<String> {
        self.0.slice(range)
    }
}

/// Whether `c` is a control character, which has no place in a piece.
pub(crate) fn is_control(c: char) -> bool {
    c.is_control() && !matches!(c, '\n' | '\t')
}

impl Editor {
    pub fn new(buffer: Buffer, style: PageStyle, cx: &mut Context<Self>) -> Self {
        Self {
            page: Page::new(&buffer),
            is_comparison: false,
            top_start: (buffer.revision(), 0),
            buffer,
            style,
            focus: cx.focus_handle(),
            anchor: 0,
            caret: 0,
            upstream: false,
            goal: None,
            marked: None,
            top: Top {
                line: 0,
                y: -PAD_TOP,
            },
            view: View::default(),
            follow: false,
            caret_y: None,
            reflowed: false,
            drag: None,
            selected: vec![],
            added: vec![],
            found: vec![],
            found_here: vec![],
            search: None,
            caret_on: true,
            placeholder: None,
            blink: None,
            typed: None,
        }
    }

    /// A page that shows what differs between two versions, from the first difference
    /// on. It can be read and copied from, but not written on. There is no caret to be
    /// seen, so the up and down keys are left to what it is a part of.
    pub fn comparing(compared: Comparison, style: PageStyle, cx: &mut Context<Self>) -> Self {
        let (buffer, compared) = match Buffer::open(compared.text.as_bytes()) {
            Ok(buffer) => (buffer, compared),
            Err(_) => (Buffer::new(), Comparison::default()),
        };
        let mut this = Self::new(buffer, style, cx);
        let lists = [&compared.removed, &compared.added];
        let changes = lists.iter().filter_map(|list| Some(list.first()?.start));
        if let Some(first) = changes.min() {
            // The page is held by the caret, now and when it gets another width.
            this.select(first, first);
            this.caret_y = Some(BEFORE_CHANGE);
        }
        this.page.compared = compared.into();
        this.is_comparison = true;
        this
    }

    pub fn set_placeholder(&mut self, text: impl Into<SharedString>) {
        self.placeholder = Some(text.into());
    }

    pub fn style(&self) -> &PageStyle {
        &self.style
    }

    pub fn set_style(&mut self, style: PageStyle, cx: &mut Context<Self>) {
        self.style = style;
        self.page.restyle();
        self.reflowed = true;
        cx.notify();
    }

    /// The piece is in `folder`, which is where the addresses of its pictures start.
    /// Without one, no picture is shown.
    pub fn set_folder(&mut self, folder: Option<&Path>, cx: &mut Context<Self>) {
        if self.page.pictures.set_folder(folder) {
            self.look_at_pictures(cx);
        }
    }

    /// Another app may have changed the pictures, or made one that wasn't there.
    pub fn look_at_pictures(&mut self, cx: &mut Context<Self>) {
        self.page.pictures.look_again();
        self.read_pictures(cx);
    }

    /// Read the pictures that are needed, on another thread.
    pub(crate) fn read_pictures(&mut self, cx: &mut Context<Self>) {
        for (address, path) in self.page.pictures.take_wanted() {
            let svg = cx.svg_renderer();
            cx.spawn(async move |this, cx| {
                let file = path.clone();
                let read = cx.background_spawn(async move { pictures::read(&file, &svg) });
                let read = read.await;
                let _ = this.update(cx, |this, cx| {
                    this.page.pictures.has_come(address, &path, read);
                    // What is being read or written stays where it is.
                    this.reflowed = true;
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub fn text(&self) -> String {
        self.buffer.text()
    }

    /// What is written so far, without a word still being composed.
    pub fn snapshot(&self) -> Snapshot {
        match self.is_composing() {
            true => self.buffer.settled().0,
            false => self.buffer.snapshot(),
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.buffer.is_dirty()
    }

    /// Whether an input method is in the middle of a word. What it shows is
    /// not text yet: it may still take it all back.
    pub fn is_composing(&self) -> bool {
        self.marked.is_some()
    }

    /// Another number after every change of the text, undo included.
    pub fn revision(&self) -> u64 {
        self.buffer.revision()
    }

    /// The text to put in the file, and which state of the page it is. What
    /// the file holds isn't known from here on, and the page is unsaved.
    pub fn begin_save(&mut self) -> (Snapshot, State) {
        // What is typed after this is not part of it. A word being composed
        // isn't either, but goes on.
        if !self.is_composing() {
            self.buffer.commit_group();
        }
        self.buffer.mark_unsaved();
        self.buffer.settled()
    }

    /// The file now holds `state`. The page is saved if it is at that very
    /// state, and will be if undo or redo takes it there.
    pub fn mark_saved(&mut self, state: State) {
        self.buffer.mark_saved_as(state);
    }

    /// Take in the file as another app left it, as one undoable step. A word
    /// still being composed is taken back first, as it isn't text yet. If the
    /// file can't be taken in, nothing changes, and the word goes on.
    pub fn reload(&mut self, bytes: &[u8], cx: &mut Context<Self>) -> Result<(), OpenError> {
        if self.is_composing() {
            Buffer::open(bytes)?;
            self.cancel_composition(cx);
        }
        let change = self.buffer.reload(bytes)?;
        let caret = match &change {
            TextChange::Span(r) => r.carry(self.caret),
            _ => self.caret,
        };
        self.text_changed(change, cx);
        self.select(caret, caret);
        cx.notify();
        Ok(())
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    /// The first and the last row in view of the words that are selected, once
    /// the page is drawn. None as long as the mouse is still selecting them,
    /// or if they are code or the like, where marks would be part of it.
    pub fn selected_words(&self, window: &Window) -> Option<[Bounds<Pixels>; 2]> {
        let rows = [*self.selected.first()?, *self.selected.last()?];
        let is_done = self.drag.is_none() && !self.is_composing();
        let line = self.buffer.line_of(self.selection().start);
        let is_prose = || {
            let literal = self.page.literal_lines(&self.buffer, line..=line);
            literal.is_empty()
        };
        (is_done && self.focus.is_focused(window) && is_prose()).then_some(rows)
    }

    /// Put the caret at `offset`, or as near as a caret can be.
    pub fn place_caret(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.select_range(offset..offset, cx);
    }

    /// Select `range`, or as near to it as a caret can be.
    pub fn select_range(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        self.end_composition(cx);
        let at = |offset| self.buffer.grapheme_floor(offset);
        self.select(at(range.start), at(range.end));
        self.touched(cx);
    }

    pub(crate) fn focus_state(&self) -> Focus {
        Focus {
            caret: self.caret,
            selection: self.selection(),
            marked: self.marked.clone(),
            found: self.found_here(),
            is_reading: self.is_comparison,
            lit: self.style.dims_others.then(|| self.paragraphs()),
        }
    }

    /// The line that the caret is in, or those with something selected in them.
    /// One that the selection only gets to the start of isn't one of them.
    fn selected_lines(&self) -> RangeInclusive<usize> {
        let selection = self.selection();
        let first = self.buffer.line_of(selection.start);
        let last = self.buffer.line_of(selection.end);
        match last > first && selection.end == self.buffer.line_start(last) {
            true => first..=last - 1,
            false => first..=last,
        }
    }

    /// The lines of all paragraphs that these are in.
    pub(crate) fn paragraphs(&self) -> RangeInclusive<usize> {
        let lines = self.selected_lines();
        let blocks = self.page.whole_blocks(&self.buffer, &lines);
        // A block has the line break at its end, too.
        let last = self.buffer.line_of(blocks.end.saturating_sub(1));
        self.buffer.line_of(blocks.start)..=last.max(*lines.end())
    }

    // Changing the text.

    /// Follow a change the buffer has made.
    pub(crate) fn text_changed(&mut self, change: TextChange, cx: &mut Context<Self>) {
        let buffer = &self.buffer;
        // A drag started at a place in the old text.
        self.drag = None;
        match change {
            TextChange::None => return,
            TextChange::Span(r) => {
                self.page.blocks.reparse_with(
                    |range| buffer.slice(range),
                    || buffer.text(),
                    buffer.len_bytes(),
                    r.start,
                    &r.removed,
                    r.inserted_len,
                );
            }
            TextChange::Wide => self.page.blocks = BlockIndex::parse(&buffer.text()),
        }
        let (revision, start) = self.top_start;
        let mut start = [start];
        buffer.map_offsets_before(revision, &mut start);
        self.top.line = buffer.line_of(start[0]);
        self.pin_top();
        self.look_again();
        cx.emit(EditorEvent::Changed);
    }

    /// Replace `range`, without closing the undo step, and leave the caret
    /// after what was put there.
    pub(crate) fn splice(
        &mut self,
        range: Range<usize>,
        with: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let with = match self.buffer.line_ending() {
            ovid_text::LineEnding::CrLf if with.contains('\n') => {
                with.replace("\r\n", "\n").replace('\n', "\r\n")
            }
            _ => with.to_owned(),
        };
        let Ok(replaced) = self.buffer.replace(range.clone(), &with) else {
            return false;
        };
        self.text_changed(TextChange::Span(replaced), cx);
        let caret = range.start + with.len();
        self.select(caret, caret);
        self.touched(cx);
        true
    }

    /// Replace `range` as an undo step of its own.
    pub(crate) fn replace(&mut self, range: Range<usize>, with: &str, cx: &mut Context<Self>) {
        self.buffer.commit_group();
        self.splice(range, with, cx);
        self.buffer.commit_group();
    }

    /// Do what a command has worked out, as one change and one undo step.
    fn apply(&mut self, outcome: &Outcome, cx: &mut Context<Self>) {
        let edits = outcome.edits.iter();
        let edits: Vec<_> = edits.map(|e| (e.range.clone(), e.text.as_str())).collect();
        let change = self.buffer.replace_all(&edits);
        debug_assert!(change.is_ok(), "{edits:?}");
        self.text_changed(change.unwrap_or(TextChange::None), cx);
        self.select(outcome.anchor, outcome.caret);
        self.touched(cx);
    }

    pub(crate) fn select(&mut self, anchor: usize, caret: usize) {
        let end = self.buffer.len_bytes();
        (self.anchor, self.caret) = (anchor.min(end), caret.min(end));
        self.upstream = false;
        self.goal = None;
    }

    /// After anything the writer does: show the caret, and keep it in view.
    pub(crate) fn touched(&mut self, cx: &mut Context<Self>) {
        self.follow = true;
        self.start_blinking(cx);
        cx.notify();
    }

    /// Blink for a while, then stay on: a page left alone uses no power.
    pub(crate) fn start_blinking(&mut self, cx: &mut Context<Self>) {
        self.caret_on = true;
        self.blink = Some(cx.spawn(async move |this, cx| {
            for _ in 0..40 {
                cx.background_executor()
                    .timer(Duration::from_millis(530))
                    .await;
                let toggled = this.update(cx, |this, cx| {
                    this.caret_on = !this.caret_on;
                    cx.notify();
                });
                if toggled.is_err() {
                    return;
                }
            }
        }));
    }

    /// Something the writer asks for by a key or a menu.
    ///
    /// In the middle of a word it does nothing. The word belongs to the input
    /// method, which has its own idea of where it is: it would go on with it
    /// after the page had changed underneath, over whatever was there. GPUI
    /// has no way to tell it to stop, except by a click.
    fn command<A: gpui::Action>(
        run: fn(&mut Self, &A, &mut Window, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        cx.listener(move |this, action, window, cx| {
            if !this.is_composing() {
                run(this, action, window, cx);
            }
        })
    }

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        let mut range = self.selection();
        if range.is_empty() {
            range = self.before_caret(range.start);
        }
        self.erase(range, cx);
    }

    /// What Backspace takes: a character, the Markdown that made the line a
    /// heading, quote or item, or the space between two paragraphs.
    fn before_caret(&mut self, at: usize) -> Range<usize> {
        let line = self.buffer.line_of(at);
        let start = self.buffer.line_start(line);
        let kind = self.page.kind(&self.buffer, line);
        let text = self.buffer.line_text(line);
        let prefix = crate::line::prefix(&text, kind).map_or(0, |p| p.len);
        if prefix > 0 && at == start + prefix {
            return start..at;
        }
        if at == start && !kind.is_literal() {
            let mut blank = line;
            while blank > 0 && self.page.kind(&self.buffer, blank - 1) == LineKind::Blank {
                blank -= 1;
            }
            let joins = match line - blank {
                0 => 1,
                // The lone blank line goes with the break: one press undoes
                // one Enter.
                1 if blank > 0 => 2,
                1 | 2 => 1,
                _ => 2,
            };
            if let Some(to) = line.checked_sub(joins) {
                return self.buffer.line_end(to)..at;
            }
        }
        self.buffer.prev_grapheme(at)..at
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        let mut range = self.selection();
        if range.is_empty() {
            let line = self.buffer.line_of(range.start);
            let at_end = range.start == self.buffer.line_end(line);
            let next_is_gap = at_end
                && line + 2 < self.buffer.len_lines()
                && self.page.is_gap(&self.buffer, &self.style, line + 1);
            range.end = if next_is_gap {
                self.buffer.line_start(line + 2)
            } else {
                self.buffer.next_grapheme(range.start)
            };
        }
        self.erase(range, cx);
    }

    fn erase(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        if !range.is_empty() {
            self.splice(range, "", cx);
        }
    }

    fn delete_word_left(&mut self, _: &DeleteWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let mut range = self.selection();
        if range.is_empty() {
            range.start = self.word_left(range.end);
        }
        self.buffer.commit_group();
        self.erase(range, cx);
    }

    fn delete_word_right(&mut self, _: &DeleteWordRight, _: &mut Window, cx: &mut Context<Self>) {
        let mut range = self.selection();
        if range.is_empty() {
            range.end = self.word_right(range.start);
        }
        self.buffer.commit_group();
        self.erase(range, cx);
    }

    fn delete_to_line_start(
        &mut self,
        _: &DeleteToLineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut range = self.selection();
        if range.is_empty() {
            range.start = self.row_edge(false, window).0;
            if range.is_empty() {
                range = self.before_caret(range.end);
            }
        }
        self.buffer.commit_group();
        self.erase(range, cx);
    }

    /// Enter: a new paragraph in prose, a new item in a list, a new line in
    /// code.
    fn newline(&mut self, _: &Newline, _: &mut Window, cx: &mut Context<Self>) {
        let sel = self.selection();
        let line = self.buffer.line_of(sel.start);
        let kind = self.page.kind(&self.buffer, line);
        let one_line = self.buffer.line_of(sel.end) == line;
        if one_line && matches!(kind, LineKind::List | LineKind::Quote) {
            let lines = BufferLines(&self.buffer);
            let text = self.buffer.line_text(line);
            let above = line.checked_sub(1).map(|l| self.buffer.line_text(l));
            let outcome = continuation::role(&self.page.blocks, &lines, line).and_then(|role| {
                let start = self.buffer.line_start(line);
                let eol = self.buffer.line_ending().as_str();
                continuation::enter(
                    &text,
                    start,
                    self.anchor,
                    self.caret,
                    eol,
                    role,
                    above.as_deref(),
                )
            });
            if let Some(outcome) = outcome {
                self.apply(&outcome, cx);
                return;
            }
            if !self
                .page
                .literal_lines(&self.buffer, line..=line)
                .is_empty()
            {
                // Code in a list or quote needs what is before it on each line.
                let before: String = text
                    .char_indices()
                    .take_while(|&(i, c)| {
                        i < sel.start - self.buffer.line_start(line)
                            && matches!(c, ' ' | '\t' | '>')
                    })
                    .map(|(_, c)| c)
                    .collect();
                self.replace(sel, &format!("\n{before}"), cx);
                return;
            }
        }
        let prose = !kind.is_literal() && kind != LineKind::Blank;
        self.replace(sel, if prose { "\n\n" } else { "\n" }, cx);
    }

    fn line_break(&mut self, _: &LineBreak, _: &mut Window, cx: &mut Context<Self>) {
        self.replace(self.selection(), "\n", cx);
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        let done = self.buffer.undo();
        self.reverted(done, cx);
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        let done = self.buffer.redo();
        self.reverted(done, cx);
    }

    pub(crate) fn reverted(&mut self, done: Option<Reverted>, cx: &mut Context<Self>) {
        if let Some(Reverted { caret, change }) = done {
            self.text_changed(change, cx);
            self.select(caret, caret);
            self.touched(cx);
        }
    }

    /// Keep what was composed, as one undo step.
    pub(crate) fn end_composition(&mut self, cx: &mut Context<Self>) {
        if self.marked.take().is_some() {
            self.buffer.commit_group();
            cx.emit(EditorEvent::Changed);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self
            .buffer
            .slice(self.selection())
            .filter(|t| !t.is_empty())
        {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        self.copy(&Copy, window, cx);
        let range = self.selection();
        if !range.is_empty() {
            self.replace(range, "", cx);
        }
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        let Some(copied) = cx.read_from_clipboard() else {
            return;
        };
        let pictures = NewPicture::all_in(copied.entries());
        if !pictures.is_empty() {
            cx.emit(EditorEvent::Pictures(pictures));
        } else if let Some(text) = copied.text() {
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            // Nothing that can't be typed. A file with a NUL in it isn't
            // text, and Ovid would refuse to open it again.
            let text = text.replace(is_control, "");
            // Nor is there anything to put in the selection's place then.
            if !text.is_empty() {
                self.replace(self.selection(), &text, cx);
            }
        }
    }

    /// Put the pictures at `addresses` in the place of the selection, each in a
    /// paragraph of its own, with the caret in a new one below.
    pub fn put_pictures(&mut self, addresses: &[String], cx: &mut Context<Self>) {
        let selection = self.selection();
        let line = self.buffer.line_of(selection.start);
        let pictures = addresses.iter().map(|address| format!("![]({address})"));
        let (range, with) = match self.page.kind(&self.buffer, line) {
            // A field such as `cover:`.
            LineKind::FrontMatter => (selection, addresses.join(" ")),
            kind if kind.is_literal() => (selection, pictures.collect::<Vec<_>>().join(" ")),
            _ => {
                let lines = BufferLines(&self.buffer);
                let pictures: Vec<_> = pictures.collect();
                paragraph::insert(&self.page.blocks, &lines, selection, &pictures)
            }
        };
        self.replace(range, &with, cx);
    }

    /// Files were dropped on the page. Pictures go below the line they were dropped on.
    fn drop_files(&mut self, files: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        let pictures = NewPicture::all_in(&[ClipboardEntry::ExternalPaths(files.clone())]);
        if pictures.is_empty() || self.is_composing() {
            return;
        }
        let (x, y) = self.local(window.mouse_position());
        let (at, _) = self.hit(x, y, &window.text_system().clone());
        let end = self.buffer.line_end(self.buffer.line_of(at));
        self.select(end, end);
        window.focus(&self.focus, cx);
        cx.emit(EditorEvent::Pictures(pictures));
    }

    fn bold(&mut self, _: &Bold, _: &mut Window, cx: &mut Context<Self>) {
        self.format(Command::Bold, cx);
    }

    fn italic(&mut self, _: &Italic, _: &mut Window, cx: &mut Context<Self>) {
        self.format(Command::Italic, cx);
    }

    fn link(&mut self, _: &Link, _: &mut Window, cx: &mut Context<Self>) {
        self.format(Command::Link, cx);
    }

    fn heading(&mut self, _: &Heading, _: &mut Window, cx: &mut Context<Self>) {
        // The first level is the title's.
        self.format(Command::Heading(2), cx);
    }

    fn quote(&mut self, _: &Quote, _: &mut Window, cx: &mut Context<Self>) {
        // Front matter is only that with nothing before it.
        let line = self.buffer.line_of(self.selection().start);
        if self.page.kind(&self.buffer, line) != LineKind::FrontMatter {
            self.format(Command::Blockquote, cx);
        }
    }

    fn format(&mut self, command: Command, cx: &mut Context<Self>) {
        let lines = self.selected_lines();
        let blocks = self.page.whole_blocks(&self.buffer, &lines);
        // The selection may end at the start of the line after.
        let range = blocks.start..blocks.end.max(self.selection().end);
        // Marks inside code would be part of the code. A quote is around it.
        let literal = match command {
            Command::Blockquote => vec![],
            _ => self.page.literal_lines(&self.buffer, lines),
        };
        let Some(region) = self.buffer.slice(range.clone()) else {
            return;
        };
        if let Some(outcome) = commands::apply(
            command,
            &region,
            range.start,
            self.anchor,
            self.caret,
            &literal,
        ) {
            self.apply(&outcome, cx);
        }
    }

    // Moving.

    fn go(&mut self, to: usize, select: bool, cx: &mut Context<Self>) {
        self.buffer.commit_group();
        self.select(if select { self.anchor } else { to }, to);
        self.touched(cx);
    }

    /// `offset`, or the nearest place past a gap, where a caret can write.
    fn past_gap(&mut self, offset: usize, forward: bool) -> usize {
        let line = self.buffer.line_of(offset);
        if !self.page.is_gap(&self.buffer, &self.style, line) {
            return offset;
        }
        if forward && line + 1 < self.buffer.len_lines() {
            self.buffer.line_start(line + 1)
        } else if line > 0 {
            self.buffer.line_end(line - 1)
        } else {
            offset
        }
    }

    fn step(&mut self, forward: bool, select: bool, cx: &mut Context<Self>) {
        let sel = self.selection();
        if !select && !sel.is_empty() {
            self.go(if forward { sel.end } else { sel.start }, false, cx);
            return;
        }
        let to = if forward {
            self.buffer.next_grapheme(self.caret)
        } else {
            self.buffer.prev_grapheme(self.caret)
        };
        let to = self.past_gap(to, forward);
        self.go(to, select, cx);
    }

    fn word_left(&mut self, from: usize) -> usize {
        let mut line = self.buffer.line_of(from);
        let mut column = from - self.buffer.line_start(line);
        loop {
            let text = self.buffer.line_text(line);
            if let Some(start) = words::prev_start(&text, column) {
                return self.buffer.line_start(line) + start;
            }
            if line == 0 {
                return 0;
            }
            line -= 1;
            column = usize::MAX;
        }
    }

    fn word_right(&mut self, from: usize) -> usize {
        let mut line = self.buffer.line_of(from);
        let mut column = from - self.buffer.line_start(line);
        loop {
            let text = self.buffer.line_text(line);
            if let Some(end) = words::next_end(&text, column) {
                return self.buffer.line_start(line) + end;
            }
            line += 1;
            column = 0;
            if line == self.buffer.len_lines() {
                return self.buffer.len_bytes();
            }
        }
    }

    /// The start or end of the caret's row.
    fn row_edge(&mut self, end: bool, window: &Window) -> (usize, bool) {
        let line = self.buffer.line_of(self.caret);
        let start = self.buffer.line_start(line);
        let laid = self.laid(line, window.text_system());
        let (row, _) = laid.caret(self.caret - start, self.upstream);
        let (offset, upstream) = laid.row_edge(row, end);
        // From the start of a heading's text, go on to its marks.
        if !end && start + offset == self.caret && self.anchor == self.caret && row == 0 {
            return (start, false);
        }
        (start + offset, upstream)
    }

    fn go_to_row_edge(&mut self, end: bool, select: bool, window: &Window, cx: &mut Context<Self>) {
        let (to, upstream) = self.row_edge(end, window);
        self.go(to, select, cx);
        self.upstream = upstream;
    }

    /// Move up or down by `rows`, or a page.
    fn vertical(
        &mut self,
        down: bool,
        by: Option<f32>,
        select: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let sel = self.selection();
        if !select && !sel.is_empty() && by.is_none() {
            let edge = if down { sel.end } else { sel.start };
            self.select(edge, edge);
        }
        let ts = window.text_system().clone();
        let mut line = self.buffer.line_of(self.caret);
        let laid = self.laid(line, &ts);
        let at = self.caret - self.buffer.line_start(line);
        let (mut row, x) = laid.caret(at, self.upstream);
        let goal = self.goal.unwrap_or(x);
        let mut left = by.unwrap_or(0.0);
        let mut row_height = laid.metrics.row;
        let mut rows = laid.row_count();
        let edge = loop {
            if down && row + 1 < rows {
                row += 1;
            } else if !down && row > 0 {
                row -= 1;
            } else {
                let next = if down { line + 1 } else { line.wrapping_sub(1) };
                if next >= self.buffer.len_lines() {
                    break true;
                }
                line = next;
                if self.page.is_gap(&self.buffer, &self.style, line) {
                    // The last line of the file may be such a gap.
                    if down && line + 1 == self.buffer.len_lines() {
                        line -= 1;
                        break true;
                    }
                    continue;
                }
                let laid = self.laid(line, &ts);
                rows = laid.row_count();
                row_height = laid.metrics.row;
                row = if down { 0 } else { rows - 1 };
            }
            left -= row_height;
            if left <= 0.0 {
                break false;
            }
        };
        let start = self.buffer.line_start(line);
        let (to, upstream) = match (edge, down) {
            (true, true) => (self.buffer.line_end(line), false),
            (true, false) => (0, false),
            _ => {
                let (o, upstream) = self.laid(line, &ts).hit(row, goal);
                (start + o, upstream)
            }
        };
        self.go(to, select, cx);
        self.upstream = upstream;
        self.goal = Some(goal);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select(0, self.buffer.len_bytes());
        // What is being read stays where it is.
        self.touched(cx);
        self.follow = false;
    }

    // Laying out and scrolling.

    pub(crate) fn laid(
        &mut self,
        line: usize,
        ts: &WindowTextSystem,
    ) -> std::rc::Rc<crate::line::LaidLine> {
        let focus = self.focus_state();
        self.page
            .laid(&self.buffer, &self.style, &focus, line, self.view.width, ts)
    }

    pub(crate) fn height(&mut self, line: usize, ts: &WindowTextSystem) -> f32 {
        let focus = self.focus_state();
        self.page
            .height(&self.buffer, &self.style, &focus, line, self.view.width, ts)
    }

    /// The space above `line`'s first row.
    pub(crate) fn above(&mut self, line: usize) -> f32 {
        self.page.above(&self.buffer, &self.style, line)
    }

    /// The space kept under the last line, so that the end of a piece need
    /// not be written at the bottom of the window.
    fn pad_bottom(&self) -> f32 {
        (self.view.height * 0.4).max(56.0)
    }

    pub(crate) fn scroll_by(&mut self, dy: f32, ts: &WindowTextSystem) {
        self.top.y += dy;
        self.settle(ts);
    }

    /// Bring `top` back to a line that the view's top edge is in, and stop
    /// at both ends of the document.
    pub(crate) fn settle(&mut self, ts: &WindowTextSystem) {
        let count = self.buffer.len_lines();
        self.top.line = self.top.line.min(count - 1);
        while self.top.y < 0.0 && self.top.line > 0 {
            self.top.line -= 1;
            self.top.y += self.height(self.top.line, ts);
        }
        while self.top.line + 1 < count {
            let height = self.height(self.top.line, ts);
            if self.top.y < height {
                break;
            }
            self.top.y -= height;
            self.top.line += 1;
        }
        // Past the end: come back by what is missing.
        let mut below = self.pad_bottom() - self.top.y;
        let mut line = self.top.line;
        while line < count && below < self.view.height {
            below += self.height(line, ts);
            line += 1;
        }
        if line == count && below < self.view.height {
            self.top.y -= self.view.height - below;
            while self.top.y < 0.0 && self.top.line > 0 {
                self.top.line -= 1;
                self.top.y += self.height(self.top.line, ts);
            }
        }
        if self.top.line == 0 {
            let above = match self.search {
                Some(_) => BELOW_PANEL,
                None => PAD_TOP,
            };
            self.top.y = self.top.y.max(-above);
        }
        self.pin_top();
    }

    fn pin_top(&mut self) {
        let start = self.buffer.line_start(self.top.line);
        self.top_start = (self.buffer.revision(), start);
    }

    /// The caret's line, how far down in it the caret's row is, and how high. Where
    /// something found is selected it is the row that this begins in: the caret is
    /// at the end of it, and that can be the start of the next row.
    pub(crate) fn caret_row(&mut self, ts: &WindowTextSystem) -> (usize, f32, f32) {
        let caret = self.found_here().map_or(self.caret, |found| found.start);
        let line = self.buffer.line_of(caret);
        let laid = self.laid(line, ts);
        let start = self.buffer.line_start(line);
        let (row, _) = laid.caret(caret - start, self.upstream);
        let height = laid.metrics.row;
        (line, self.above(line) + row as f32 * height, height)
    }

    /// Have the caret's row where it was, now that there are other rows above
    /// it. If it wasn't in view, the top line stays instead.
    pub(crate) fn hold_caret(&mut self, ts: &WindowTextSystem) {
        if let Some(y) = self.caret_y {
            let (line, from, _) = self.caret_row(ts);
            self.top = Top { line, y: from - y };
        }
    }

    /// Scroll no further than needed for the caret's row to be in view.
    pub(crate) fn follow_caret(&mut self, ts: &WindowTextSystem) {
        self.settle(ts);
        let (line, from, height) = self.caret_row(ts);
        let margin = match self.search {
            Some(_) => BELOW_PANEL,
            None => height,
        };
        // Where the row is from the view's top. A caret far down is reached from its
        // own line, not by measuring all between.
        let limit = self.view.height - margin.min(self.view.height / 4.0) - height;
        let mut y = from - self.top.y;
        let mut above = self.top.line;
        while above < line && y <= limit {
            y += self.height(above, ts);
            above += 1;
        }
        let y = if line < self.top.line || y < margin {
            margin
        } else if y > limit {
            limit
        } else {
            return;
        };
        self.top = Top { line, y: from - y };
        self.settle(ts);
    }

    /// The caret position nearest to a point, `x` from the column's left
    /// edge and `y` from the view's top.
    pub(crate) fn hit(&mut self, x: f32, y: f32, ts: &WindowTextSystem) -> (usize, bool) {
        let count = self.buffer.len_lines();
        let mut line = self.top.line;
        let mut top = -self.top.y;
        loop {
            let height = self.height(line, ts);
            if y < top + height || line + 1 == count {
                break;
            }
            top += height;
            line += 1;
        }
        let caret_line = self.buffer.line_of(self.caret);
        if line != caret_line && self.page.is_gap(&self.buffer, &self.style, line) {
            let below = y > top + self.height(line, ts) / 2.0;
            return (self.past_gap(self.buffer.line_start(line), below), false);
        }
        let laid = self.laid(line, ts);
        let row = ((y - top - self.above(line)) / laid.metrics.row).max(0.0) as usize;
        let start = self.buffer.line_start(line);
        let (offset, upstream) = laid.hit(row.min(laid.row_count() - 1), x);
        (start + offset, upstream)
    }

    /// The word or line at `offset`.
    fn unit_at(&self, offset: usize, unit: Unit) -> Range<usize> {
        let line = self.buffer.line_of(offset);
        let start = self.buffer.line_start(line);
        match unit {
            Unit::Character => offset..offset,
            Unit::Word => {
                let word = words::word_at(&self.buffer.line_text(line), offset - start);
                start + word.start..start + word.end
            }
            Unit::Line => start..self.buffer.line_end(line),
        }
    }

    pub(crate) fn press(
        &mut self,
        at: (usize, bool),
        unit: Unit,
        extend: bool,
        cx: &mut Context<Self>,
    ) {
        self.end_composition(cx);
        self.buffer.commit_group();
        let range = if extend {
            self.anchor..self.anchor
        } else {
            self.unit_at(at.0, unit)
        };
        self.drag = Some((range, unit));
        self.drag_to(at, cx);
        self.follow = false;
    }

    pub(crate) fn drag_to(&mut self, at: (usize, bool), cx: &mut Context<Self>) {
        let Some((from, unit)) = self.drag.clone() else {
            return;
        };
        let to = self.unit_at(at.0, unit);
        if to.start < from.start {
            self.select(from.end, to.start);
        } else {
            self.select(from.start, to.end.max(from.end));
        }
        self.upstream = at.1 && self.caret == at.0;
        self.start_blinking(cx);
        cx.notify();
    }
}

/// Movement actions differ only in where they go and whether they select.
macro_rules! moves {
    ($($action:ident, $name:ident => |$this:ident, $window:ident, $cx:ident| $body:expr;)*) => {
        impl Editor {
            $(fn $name(&mut self, _: &$action, $window: &mut Window, $cx: &mut Context<Self>) {
                let $this = self;
                $body;
            })*
        }
    };
}

moves! {
    Left, left => |e, _w, cx| e.step(false, false, cx);
    Right, right => |e, _w, cx| e.step(true, false, cx);
    SelectLeft, select_left => |e, _w, cx| e.step(false, true, cx);
    SelectRight, select_right => |e, _w, cx| e.step(true, true, cx);
    Up, up => |e, w, cx| e.vertical(false, None, false, w, cx);
    Down, down => |e, w, cx| e.vertical(true, None, false, w, cx);
    SelectUp, select_up => |e, w, cx| e.vertical(false, None, true, w, cx);
    SelectDown, select_down => |e, w, cx| e.vertical(true, None, true, w, cx);
    PageUp, page_up => |e, w, cx| e.vertical(false, Some(e.view.height * 0.85), false, w, cx);
    PageDown, page_down => |e, w, cx| e.vertical(true, Some(e.view.height * 0.85), false, w, cx);
    WordLeft, move_word_left => |e, _w, cx| { let to = e.word_left(e.caret); e.go(to, false, cx) };
    WordRight, move_word_right => |e, _w, cx| { let to = e.word_right(e.caret); e.go(to, false, cx) };
    SelectWordLeft, select_word_left => |e, _w, cx| { let to = e.word_left(e.caret); e.go(to, true, cx) };
    SelectWordRight, select_word_right => |e, _w, cx| { let to = e.word_right(e.caret); e.go(to, true, cx) };
    LineStart, line_start => |e, w, cx| e.go_to_row_edge(false, false, w, cx);
    LineEnd, line_end => |e, w, cx| e.go_to_row_edge(true, false, w, cx);
    SelectLineStart, select_line_start => |e, w, cx| e.go_to_row_edge(false, true, w, cx);
    SelectLineEnd, select_line_end => |e, w, cx| e.go_to_row_edge(true, true, w, cx);
    DocumentStart, document_start => |e, _w, cx| e.go(0, false, cx);
    DocumentEnd, document_end => |e, _w, cx| { let end = e.buffer.len_bytes(); e.go(end, false, cx) };
    SelectDocumentStart, select_document_start => |e, _w, cx| e.go(0, true, cx);
    SelectDocumentEnd, select_document_end => |e, _w, cx| { let end = e.buffer.len_bytes(); e.go(end, true, cx) };
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div()
            .size_full()
            .key_context("Editor")
            .track_focus(&self.focus)
            .on_action(Self::command(Self::left, cx))
            .on_action(Self::command(Self::right, cx))
            .on_action(Self::command(Self::move_word_left, cx))
            .on_action(Self::command(Self::move_word_right, cx))
            .on_action(Self::command(Self::line_start, cx))
            .on_action(Self::command(Self::line_end, cx))
            .on_action(Self::command(Self::page_up, cx))
            .on_action(Self::command(Self::page_down, cx))
            .on_action(Self::command(Self::document_start, cx))
            .on_action(Self::command(Self::document_end, cx))
            .on_action(Self::command(Self::select_left, cx))
            .on_action(Self::command(Self::select_right, cx))
            .on_action(Self::command(Self::select_up, cx))
            .on_action(Self::command(Self::select_down, cx))
            .on_action(Self::command(Self::select_word_left, cx))
            .on_action(Self::command(Self::select_word_right, cx))
            .on_action(Self::command(Self::select_line_start, cx))
            .on_action(Self::command(Self::select_line_end, cx))
            .on_action(Self::command(Self::select_document_start, cx))
            .on_action(Self::command(Self::select_document_end, cx))
            .on_action(Self::command(Self::select_all, cx))
            .on_action(Self::command(Self::copy, cx))
            .child(EditorElement::new(cx.entity()));
        if self.is_comparison {
            return page;
        }
        page.on_action(Self::command(Self::up, cx))
            .on_action(Self::command(Self::down, cx))
            .on_action(Self::command(Self::backspace, cx))
            .on_action(Self::command(Self::delete, cx))
            .on_action(Self::command(Self::delete_word_left, cx))
            .on_action(Self::command(Self::delete_word_right, cx))
            .on_action(Self::command(Self::delete_to_line_start, cx))
            .on_action(Self::command(Self::newline, cx))
            .on_action(Self::command(Self::line_break, cx))
            .on_action(Self::command(Self::undo, cx))
            .on_action(Self::command(Self::redo, cx))
            .on_action(Self::command(Self::cut, cx))
            .on_action(Self::command(Self::paste, cx))
            .on_action(Self::command(Self::bold, cx))
            .on_action(Self::command(Self::italic, cx))
            .on_action(Self::command(Self::link, cx))
            .on_action(Self::command(Self::heading, cx))
            .on_action(Self::command(Self::quote, cx))
            .on_drop(cx.listener(Self::drop_files))
    }
}
