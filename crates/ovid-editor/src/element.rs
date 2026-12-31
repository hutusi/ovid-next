//! Drawing the page, and the mouse.

use crate::compare::touching;
use crate::editor::{Editor, Unit, View};
use crate::line::LaidLine;
use crate::script::{self, Script};
use crate::style::LineKind;
use gpui::{
    App, Bounds, ContentMask, CursorStyle, Element, ElementId, ElementInputHandler, Entity,
    GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollEvent, Style, TextAlign,
    TextRun, Window, fill, font, point, px, relative, size,
};
use std::ops::Range;
use std::rc::Rc;

/// The least space beside the column, where the marks hang.
const MARGIN: f32 = 64.0;

pub struct EditorElement {
    editor: Entity<Editor>,
}

impl EditorElement {
    pub fn new(editor: Entity<Editor>) -> Self {
        Self { editor }
    }
}

impl Editor {
    /// A point on screen, from the column's left edge and the view's top.
    pub(crate) fn local(&self, at: Point<Pixels>) -> (f32, f32) {
        let at = at - self.view.origin;
        (f32::from(at.x) - self.view.left, f32::from(at.y))
    }

    fn measure(&mut self, bounds: Bounds<Pixels>) {
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let column = (width - MARGIN * 2.0)
            .clamp(80.0, self.style.column)
            .floor();
        self.reflowed |= self.view.width != column;
        self.view = View {
            origin: bounds.origin,
            height,
            left: ((width - column) / 2.0).max(0.0).floor(),
            width: column,
        };
    }

    /// The rows in view that `range` is on. `shows_breaks`: with a little space for a
    /// line break in it.
    fn rows(
        &self,
        range: &Range<usize>,
        lines: &[Placed],
        shows_breaks: bool,
    ) -> Vec<Bounds<Pixels>> {
        let mut rows = vec![];
        for placed in lines {
            let Some(laid) = &placed.laid else { continue };
            let start = self.buffer.line_start(placed.line);
            let end = self.buffer.line_end(placed.line);
            if range.is_empty() || range.start > end || range.end <= start {
                continue;
            }
            let part = range.start.max(start) - start..range.end.min(end) - start;
            let height = laid.metrics.row;
            for (row, x0, x1) in laid.selected(part, shows_breaks && range.end > end) {
                let y = placed.y + row as f32 * height;
                if y + height > 0.0 && y < self.view.height {
                    let at = self.view.origin + point(px(self.view.left + x0), px(y));
                    rows.push(Bounds::new(at, size(px(x1 - x0), px(height))));
                }
            }
        }
        rows
    }
}

/// A line that is in view.
struct Placed {
    laid: Option<Rc<LaidLine>>,
    line: usize,
    /// The top of its first row, from the view's top.
    y: f32,
    kind: LineKind,
}

pub struct Painted {
    lines: Vec<Placed>,
    hitbox: Hitbox,
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = Painted;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Painted {
        let ts = window.text_system().clone();
        let lines = self.editor.update(cx, |e, _| {
            e.measure(bounds);
            if std::mem::take(&mut e.reflowed) {
                e.hold_caret(&ts);
            }
            if std::mem::take(&mut e.follow) {
                e.follow_caret(&ts);
            } else {
                e.settle(&ts);
            }
            let (caret_line, caret_y, row) = e.caret_row(&ts);
            e.caret_y = None;
            let mut lines = vec![];
            let mut y = -e.top.y;
            let mut line = e.top.line;
            while y < e.view.height && line < e.buffer.len_lines() {
                if line == caret_line {
                    let y = y + caret_y;
                    e.caret_y = (y > -row && y < e.view.height).then_some(y);
                }
                let is_gap = line != caret_line && e.page.is_gap(&e.buffer, &e.style, line);
                let height = e.height(line, &ts);
                let above = if is_gap { 0.0 } else { e.above(line) };
                lines.push(Placed {
                    laid: (!is_gap).then(|| e.laid(line, &ts)),
                    line,
                    y: y + above,
                    kind: e.page.kind(&e.buffer, line),
                });
                y += height;
                line += 1;
            }
            e.page.end_frame();
            let end = lines.last().map_or(0, |last| e.buffer.line_end(last.line));
            let seen = e.buffer.line_start(e.top.line)..end;
            let added = touching(&e.page.compared.added, &seen).iter();
            e.added = added.flat_map(|r| e.rows(r, &lines, false)).collect();
            let here = e.found_here();
            (e.selected, e.found_here) = match &here {
                Some(here) => (vec![], e.rows(here, &lines, false)),
                None => (e.rows(&e.selection(), &lines, true), vec![]),
            };
            let found = e.search.iter().flat_map(|search| &search.found);
            let found = found
                .map(|found| &found.range)
                .filter(|r| r.start < seen.end && seen.start < r.end && here.as_ref() != Some(*r));
            e.found = found.flat_map(|r| e.rows(r, &lines, false)).collect();
            lines
        });
        Painted {
            lines,
            hitbox: window.insert_hitbox(bounds, HitboxBehavior::Normal),
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        painted: &mut Painted,
        window: &mut Window,
        cx: &mut App,
    ) {
        let editor = self.editor.clone();
        let focus = editor.read(cx).focus.clone();
        window.set_cursor_style(CursorStyle::IBeam, &painted.hitbox);
        if !editor.read(cx).is_comparison {
            window.handle_input(&focus, ElementInputHandler::new(bounds, editor.clone()), cx);
        }
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            paint_page(&editor, &painted.lines, window, cx);
        });
        listen(&editor, &painted.hitbox, window);
    }
}

fn paint_page(editor: &Entity<Editor>, lines: &[Placed], window: &mut Window, cx: &mut App) {
    let e = editor.read(cx);
    let (style, view) = (e.style.clone(), e.view);
    let (selected, caret, upstream) = (e.selected.clone(), e.caret, e.upstream);
    let (added, compares) = (e.added.clone(), e.is_comparison);
    let (found, found_here) = (e.found.clone(), e.found_here.clone());
    let focused = e.focus.is_focused(window) && window.is_window_active();
    let show_caret = focused && e.caret_on && e.selection().is_empty() && !compares;
    let placeholder = e.placeholder.clone().filter(|_| e.buffer.len_bytes() == 0);
    let origin = |y: f32| view.origin + point(px(view.left), px(y));

    // The ground under each stretch of code.
    let mut code: Option<(f32, f32)> = None;
    let ground = |code: &mut Option<(f32, f32)>, window: &mut Window| {
        if let Some((top, bottom)) = code.take() {
            let pad = 12.0;
            let bounds = Bounds::new(
                origin(top - pad),
                size(px(view.width), px(bottom - top + pad * 2.0)),
            );
            window.paint_quad(fill(bounds, style.colors.code).corner_radii(px(9.0)));
        }
    };
    for placed in lines {
        match (&placed.laid, placed.kind) {
            (Some(laid), LineKind::Code) => {
                let bottom = placed.y + laid.height();
                code = Some((code.map_or(placed.y, |c| c.0), bottom));
            }
            _ => ground(&mut code, window),
        }
    }
    ground(&mut code, window);
    for placed in lines {
        if let Some(laid) = &placed.laid {
            laid.paint_ground(origin(placed.y), &style, window);
        }
    }

    let mut caret_at = None;
    for placed in lines {
        let Some(laid) = &placed.laid else { continue };
        let start = e.buffer.line_start(placed.line);
        let end = e.buffer.line_end(placed.line);
        if show_caret && (start..=end).contains(&caret) {
            let (row, x) = laid.caret(caret - start, upstream);
            let (top, height) = laid.caret_box();
            let y = placed.y + row as f32 * laid.metrics.row + top;
            let at = origin(y) + point(px((x - 1.0).round()), px(0.0));
            caret_at = Some(Bounds::new(at, size(px(2.0), px(height.round()))));
        }
    }
    for bounds in added {
        window.paint_quad(fill(bounds, style.colors.selection));
    }
    let selection = match compares {
        // It has to be told apart from what was added.
        true => style.colors.link.opacity(0.3),
        false => style.colors.selection,
    };
    for bounds in selected {
        window.paint_quad(fill(bounds, selection));
    }
    let found = found.into_iter().map(|r| (r, style.colors.selection));
    let here = found_here.into_iter().map(|r| (r, style.colors.link));
    for (bounds, color) in found.chain(here) {
        window.paint_quad(fill(bounds, color).corner_radii(px(3.0)));
    }
    for placed in lines {
        if let Some(laid) = &placed.laid {
            laid.paint(origin(placed.y), &style, window, cx);
        }
    }
    if let (Some(text), Some(first)) = (placeholder, lines.first()) {
        let metrics = LineKind::Text.metrics(style.text_size);
        let runs: Vec<TextRun> = script::runs(&text)
            .into_iter()
            .map(|(r, script)| TextRun {
                len: r.len(),
                font: font(match script {
                    Script::Latin => style.fonts.latin.clone(),
                    Script::Han => style.fonts.han.clone(),
                }),
                color: style.colors.faint.opacity(0.7),
                background_color: None,
                underline: None,
                strikethrough: None,
            })
            .collect();
        let shaped = window
            .text_system()
            .shape_line(text, px(metrics.size), &runs, None);
        let _ = shaped.paint(
            origin(first.y),
            px(metrics.row),
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }
    if let Some(bounds) = caret_at {
        window.paint_quad(fill(bounds, style.colors.link).corner_radii(px(1.0)));
    }
}

fn listen(editor: &Entity<Editor>, hitbox: &Hitbox, window: &mut Window) {
    let (e, area) = (editor.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if !phase.bubble() || event.button != MouseButton::Left || !area.is_hovered(window) {
            return;
        }
        let ts = window.text_system().clone();
        let focus = e.read(cx).focus.clone();
        window.focus(&focus, cx);
        e.update(cx, |e, cx| {
            let (x, y) = e.local(event.position);
            let at = e.hit(x, y, &ts);
            let unit = match event.click_count {
                1 => Unit::Character,
                2 => Unit::Word,
                _ => Unit::Line,
            };
            e.press(at, unit, event.modifiers.shift, cx);
        });
    });

    let e = editor.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if !phase.bubble() || !event.dragging() || e.read(cx).drag.is_none() {
            return;
        }
        let ts = window.text_system().clone();
        e.update(cx, |e, cx| {
            let (x, y) = e.local(event.position);
            // Beyond an edge the page follows; macOS repeats the event for
            // as long as the button is held there.
            let past = if y < 0.0 {
                y
            } else {
                (y - e.view.height).max(0.0)
            };
            if past != 0.0 {
                e.scroll_by((past / 4.0).clamp(-24.0, 24.0), &ts);
            }
            let at = e.hit(x, y.clamp(0.0, e.view.height - 1.0), &ts);
            e.drag_to(at, cx);
        });
    });

    let e = editor.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, _, _, cx| {
        if event.button == MouseButton::Left && e.read(cx).drag.is_some() {
            e.update(cx, |e, cx| {
                e.drag = None;
                cx.notify();
            });
        }
    });

    let (e, area) = (editor.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
        if !phase.bubble() || !area.should_handle_scroll(window) {
            return;
        }
        let ts = window.text_system().clone();
        e.update(cx, |e, cx| {
            let row = LineKind::Text.metrics(e.style.text_size).row;
            let before = e.top;
            e.scroll_by(-f32::from(event.delta.pixel_delta(px(row)).y), &ts);
            if e.top != before {
                cx.notify();
            }
        });
    });
}
