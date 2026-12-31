//! How long a key takes in a long piece in a big library, from the key to a
//! painted page:
//! `cargo run --release -p ovid-app --example speed`.

use anyhow::Context as _;
use gpui::{
    AppContext as _, EntityInputHandler as _, Focusable as _, HeadlessAppContext, PlatformInput,
    ScrollDelta, ScrollEvent, point, px, size,
};
use ovid_app::fonts;
use ovid_app::library::LibraryView;
use ovid_app::settings;
use ovid_app::versions::Store;
use ovid_library::versions::Versions;
use std::sync::Arc;
use std::time::{Duration, Instant};

const LENGTH: usize = 100_000;
const PIECES: usize = 5_000;
const FOLDERS: usize = 300;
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
    let (folder, kept) = (tempfile::tempdir()?, tempfile::tempdir()?);
    let path = folder.path().join("long.md");
    std::fs::write(&path, &text)?;
    for n in 1..PIECES {
        // As many folders as a website has that gives posts one each.
        let folder = folder.path().join(format!("{}", n % FOLDERS));
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join(format!("{n}.md")), format!("{sample} #{n}号"))?;
    }

    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_kit::init(cx);
        fonts::load(cx);
        cx.set_global(Store(Versions::new(kept.path().to_owned())));
        settings::change(cx, |s| s.shelves = true);
    });
    let started = Instant::now();
    let home = folder.path().to_owned();
    let window = cx.open_window(size(px(1280.), px(832.)), |window, cx| {
        let journals = home.join("journals");
        let view = cx.new(|cx| LibraryView::new(home, Some(path), vec![], journals, window, cx));
        view.update(cx, |view, cx| view.focus(window, cx));
        view
    })?;
    println!(
        "{length} 字, {} KB, among {PIECES} pieces",
        text.len() / 1024
    );
    let since = |started: Instant| started.elapsed().as_secs_f64() * 1e3;
    println!("the page was there after {:.1} ms", since(started));
    cx.run_until_parked();
    println!("the list was there after {:.1} ms", since(started));
    let library = cx.update_window(window.into(), |view, _, _| view.downcast::<LibraryView>())?;
    let library = library.ok().context("not the library")?;
    let again = Instant::now();
    cx.update(|cx| library.update(cx, |view, cx| view.look(cx)));
    cx.run_until_parked();
    println!("another look took {:.1} ms", since(again));
    let editor = cx.update(|cx| library.read(cx).shown().read(cx).editor().clone());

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
    // Words that are in every piece, in one, in none, and never on one line.
    for words in ["写", "4999号", "没有这句话", "桌子 初稿"] {
        let mut times = vec![];
        for _ in 0..TIMES / 10 {
            let field = cx.update_window(window.into(), |_, window, cx| {
                library.update(cx, |view, cx| view.find(window, cx));
                let find = library.read(cx).finding();
                find.map(|find| find.read(cx).field().clone())
            })?;
            let field = field.context("Find isn’t open")?;
            let key = Instant::now();
            cx.update_window(window.into(), |_, window, cx| {
                field.update(cx, |f, cx| f.replace_text_in_range(None, words, window, cx));
            })?;
            times.push(key.elapsed());
            cx.update_window(window.into(), |_, window, cx| {
                library.update(cx, |view, cx| view.find(window, cx));
            })?;
        }
        report(&format!("finding {words}"), times);
    }
    // The same in the long piece.
    let piece = cx.update(|cx| library.read(cx).shown().clone());
    let field = cx.update_window(window.into(), |_, window, cx| {
        library.update(cx, |view, cx| view.leave_panels(window, cx));
        piece.update(cx, |piece, cx| piece.find(window, cx));
        let panel = piece.read(cx).finding();
        panel.map(|panel| panel.read(cx).fields()[0].clone())
    })?;
    let field = field.context("nothing to find words with")?;
    let mut times: [Vec<Duration>; 4] = Default::default();
    for n in 0..TIMES / 10 {
        for (step, times) in times.iter_mut().enumerate() {
            let key = Instant::now();
            cx.update_window(window.into(), |_, window, cx| match step {
                0 => field.update(cx, |f, cx| {
                    let words = if n % 2 == 0 { "写" } else { "一" };
                    f.set_value(words, window, cx);
                }),
                1 => piece.update(cx, |piece, cx| piece.find_next(window, cx)),
                2 => editor.update(cx, |e, cx| {
                    e.place_caret(middle, cx);
                    e.replace_text_in_range(None, "字", window, cx);
                }),
                _ => editor.update(cx, |e, cx| {
                    e.replace_all_found("画", cx);
                }),
            })?;
            times.push(key.elapsed());
        }
        // So that they are there again.
        cx.update_window(window.into(), |_, window, cx| {
            window.focus(&editor.read(cx).focus_handle(cx), cx);
            window.dispatch_action(Box::new(ovid_editor::actions::Undo), cx);
        })?;
        cx.run_until_parked();
        let left = cx.update(|cx| editor.read(cx).count_found().1);
        anyhow::ensure!(left > 0, "Undo brought nothing back");
    }
    for (what, times) in [
        "what to find",
        "the next one",
        "a character meanwhile",
        "all",
    ]
    .into_iter()
    .zip(times)
    {
        report(what, times);
    }
    cx.update_window(window.into(), |_, window, cx| {
        piece.update(cx, |piece, cx| piece.stop_finding(window, cx));
    })?;
    // Down from the start, and back before the end is reached.
    for (what, step) in [("scrolling", 60.), ("scrolling fast", 900.)] {
        let mut times = vec![];
        for n in 0..TIMES {
            let down = (n as f32 * step / 36_000.) as usize % 2 == 0;
            let by = if down { -step } else { step };
            let event = PlatformInput::Scroll(ScrollEvent {
                position: point(px(760.), px(400.)),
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
