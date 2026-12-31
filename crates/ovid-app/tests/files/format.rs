//! The buttons at words that are selected.

use super::library::is_listed;
use super::*;
use gpui::{Modifiers, MouseButton, MouseMoveEvent, ScrollDelta, ScrollEvent, point, px};
use ovid_app::bind_keys;

fn is_shown(cx: &mut VisualTestContext) -> bool {
    is_listed("bold", cx)
}

#[gpui::test]
fn selected_words_are_formatted(cx: &mut TestAppContext) {
    let (_folder, path) = piece("先写下来");
    cx.update(bind_keys);
    let (view, cx) = open(&path, cx);
    assert!(!is_shown(cx));
    cx.simulate_keystrokes("shift-cmd-right");
    // They stay selected, for the next button or for the same one again.
    for (button, text) in [
        ("bold", "**先写下来**"),
        ("italic", "***先写下来***"),
        ("bold", "*先写下来*"),
        ("italic", "先写下来"),
        ("quote", "> 先写下来"),
        ("quote", "先写下来"),
        ("heading", "## 先写下来"),
    ] {
        press(button, cx);
        assert_eq!(page(&view, cx), text, "{button}");
        assert!(is_shown(cx), "{button}");
    }
    // Then the address is typed, and that goes to the page.
    press("link", cx);
    assert!(!is_shown(cx));
    cx.simulate_input("a.b");
    assert_eq!(page(&view, cx), "## [先写下来](a.b)");
    wait(cx);
    assert_eq!(on_disk(&path), "## [先写下来](a.b)");
}

#[gpui::test]
fn the_buttons_wait_for_the_mouse(cx: &mut TestAppContext) {
    let (_folder, path) = piece("先写下来");
    cx.update(bind_keys);
    let (view, cx) = open(&path, cx);
    cx.simulate_keystrokes("shift-cmd-right");
    cx.run_until_parked();
    let at = cx.debug_bounds("bold").unwrap();
    cx.simulate_keystrokes("left");
    assert!(!is_shown(cx));
    // Along the row that is above the buttons.
    let row = at.origin - point(px(-20.), px(25.));
    cx.simulate_mouse_down(row, MouseButton::Left, Modifiers::default());
    cx.simulate_event(MouseMoveEvent {
        position: row + point(px(300.), px(0.)),
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::default(),
    });
    let editor = view.read_with(cx, |v, _| v.editor().clone());
    assert!(editor.read_with(cx, |e, _| !e.selection().is_empty()));
    assert!(!is_shown(cx));
    cx.simulate_mouse_up(row, MouseButton::Left, Modifiers::default());
    assert!(is_shown(cx));
    // A word takes the place of what is selected.
    compose(&view, "xie", cx);
    assert!(!is_shown(cx));
}

fn scroll(by: f32, cx: &mut VisualTestContext) {
    cx.simulate_event(ScrollEvent {
        position: point(px(300.), px(300.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(by))),
        ..ScrollEvent::default()
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_buttons_are_in_view_beside_the_words(cx: &mut TestAppContext) {
    let (_folder, path) = piece(&["先写下来"; 100].join("\n\n"));
    cx.update(bind_keys);
    let (view, cx) = open(&path, cx);
    let editor = view.read_with(cx, |v, _| v.editor().clone());
    let height = cx.update(|window, _| window.viewport_size().height);
    for _ in 0..50 {
        cx.simulate_keystrokes("down");
    }
    cx.simulate_keystrokes("shift-right");
    // From below the view to above it.
    scroll(2. * f32::from(height), cx);
    let (mut above, mut below) = (0, 0);
    for _ in 0..200 {
        scroll(-f32::from(height) / 50., cx);
        let words = editor.update_in(cx, |e, window, _| e.selected_words(window));
        assert_eq!(is_shown(cx), words.is_some());
        let Some([words, _]) = words else { continue };
        let button = cx.debug_bounds("bold").unwrap();
        assert!(button.top() > px(0.) && button.bottom() < height);
        if button.top() > words.bottom() {
            below += 1;
        } else {
            assert!(button.bottom() < words.top());
            above += 1;
        }
    }
    assert!(above > 0 && below > above, "{above} above, {below} below");
    // All that is in view is selected, and where that ends isn't.
    cx.simulate_keystrokes("cmd-a");
    scroll(2. * f32::from(height), cx);
    assert!(!is_shown(cx));
}
