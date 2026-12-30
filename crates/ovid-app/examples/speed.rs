//! How long a key takes in a long piece, from the key to a painted page:
//! `cargo run --release -p ovid-app --example speed`.

use anyhow::Context as _;
use gpui::{
    AppContext as _, EntityInputHandler as _, Focusable as _, HeadlessAppContext, PlatformInput,
    ScrollDelta, ScrollEvent, point, px, size,
};
use ovid_app::fonts;
use ovid_app::piece::PieceView;
use ovid_text::journal::Journal;
use std::sync::Arc;
use std::time::{Duration, Instant};

const LENGTH: usize = 100_000;
const TIMES: usize = 400;

fn report(what: &str, mut times: Vec<Duration>) {
    times.sort();
    let at = |part: f32| times[((times.len() - 1) as f32 * part) as usize].as_secs_f64() * 1e3;
    println!(
        "{what:<34} median {:>6.2} ms   99% {:>6.2} ms   worst {:>6.2} ms",
        at(0.5),
        at(0.99),
        at(1.0)
    );
}

fn main() -> anyhow::Result<()> {
    let sample = include_str!("../samples/写给自己看.md");
    let mut text = String::new();
    let mut length = 0;
    while length < LENGTH {
        text.push_str(sample);
        text.push('\n');
        length += ovid_markdown::count::count(sample).total();
    }
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("long.md");
    let journal = Journal::new(folder.path());
    std::fs::write(&path, &text)?;

    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_kit::init(cx);
        fonts::load(cx);
    });
    let started = Instant::now();
    let window = cx.open_window(size(px(960.), px(900.)), |window, cx| {
        let view = cx.new(|cx| PieceView::new(Some(path), None, journal, window, cx));
        let focus = view.read(cx).editor().focus_handle(cx);
        window.focus(&focus, cx);
        view
    })?;
    println!("{length} 字, {} KB", text.len() / 1024);
    println!(
        "opened and painted in {:.1} ms",
        started.elapsed().as_secs_f64() * 1e3
    );
    let editor = cx
        .update_window(window.into(), |view, _, cx| {
            let view = view.downcast::<PieceView>().ok()?;
            Some(view.read(cx).editor().clone())
        })?
        .context("not a piece’s window")?;

    let middle = text
        .match_indices("初稿里")
        .nth(200)
        .context("too short")?
        .0;
    let end = text.trim_end().len();
    // From the end, so that what is written moves none of the other places.
    for (place, at) in [("end", end), ("middle", middle), ("start", 30)] {
        let at = text.floor_char_boundary(at);
        cx.update_window(window.into(), |_, _, cx| {
            editor.update(cx, |e, cx| e.place_caret(at, cx))
        })?;
        let (mut composing, mut typing) = (vec![], vec![]);
        for _ in 0..TIMES {
            for (times, marked) in [(&mut composing, true), (&mut typing, false)] {
                // A page that has changed is painted before this returns.
                let key = Instant::now();
                cx.update_window(window.into(), |_, window, cx| {
                    editor.update(cx, |e, cx| match marked {
                        true => e.replace_and_mark_text_in_range(None, "zi", None, window, cx),
                        false => e.replace_text_in_range(None, "字", window, cx),
                    })
                })?;
                times.push(key.elapsed());
            }
        }
        report(&format!("composing at the {place}"), composing);
        report(&format!("a character at the {place}"), typing);
    }
    // Down from the start, and back before the end is reached.
    for (what, step) in [("scrolling", 60.), ("scrolling fast", 900.)] {
        let mut times = vec![];
        for n in 0..TIMES {
            let down = (n as f32 * step / 36_000.) as usize % 2 == 0;
            let by = if down { -step } else { step };
            let event = PlatformInput::Scroll(ScrollEvent {
                position: point(px(480.), px(400.)),
                delta: ScrollDelta::Pixels(point(px(0.), px(by))),
                ..ScrollEvent::default()
            });
            let start = Instant::now();
            cx.update_window(window.into(), |_, window, cx| {
                window.dispatch_event(event, cx);
            })?;
            times.push(start.elapsed());
        }
        report(what, times);
    }
    Ok(())
}
