//! Finding words in a piece, and putting others in their place.

use super::library::{folder_with, is_listed, library, shown};
use super::*;
use gpui::{Bounds, Focusable as _, Pixels, px, size};
use gpui_kit::component::input::InputState;
use ovid_app::{Find, FindInPiece, bind_keys, settings, windows};

type Window<'a> = (Entity<PieceView>, &'a mut VisualTestContext);

fn set_up(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        bind_keys(cx);
        settings::handle_changes(cx);
        windows::handle_commands(cx);
    });
}

fn open_piece<'a>(path: &Path, cx: &'a mut TestAppContext) -> Window<'a> {
    set_up(cx);
    let (view, cx) = open(path, cx);
    cx.update(|window, _| window.activate_window());
    (view, cx)
}

/// The fields for what to look for, and for what to put there.
fn fields(view: &Entity<PieceView>, cx: &mut VisualTestContext) -> [Entity<InputState>; 2] {
    view.read_with(cx, |v, cx| {
        let panel = v.finding().unwrap().read(cx);
        panel.fields().map(Clone::clone)
    })
}

fn is_open(view: &Entity<PieceView>, cx: &mut VisualTestContext) -> bool {
    let is_open = view.read_with(cx, |v, _| v.finding().is_some());
    assert_eq!(is_open, is_listed("replace_panel", cx));
    is_open
}

/// The page, with what is selected in it between bars.
fn state(view: &Entity<PieceView>, cx: &mut VisualTestContext) -> String {
    cx.run_until_parked();
    view.read_with(cx, |v, cx| {
        let editor = v.editor().read(cx);
        let (mut text, at) = (editor.text(), editor.selection());
        text.insert(at.end, '|');
        text.insert(at.start, '|');
        text
    })
}

fn count(view: &Entity<PieceView>, cx: &mut VisualTestContext) -> (Option<usize>, usize) {
    cx.run_until_parked();
    view.read_with(cx, |v, cx| v.editor().read(cx).count_found())
}

/// Where the caret is in the window.
pub fn caret(view: &Entity<PieceView>, cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.run_until_parked();
    let editor = view.read_with(cx, |v, _| v.editor().clone());
    editor.update_in(cx, |e, window, cx| {
        let here = e.selected_text_range(false, window, cx).unwrap().range;
        e.bounds_for_range(here, Bounds::default(), window, cx)
            .unwrap()
    })
}

fn has_page(view: &Entity<PieceView>, cx: &mut VisualTestContext) -> bool {
    let focus = view.read_with(cx, |v, cx| v.editor().focus_handle(cx));
    cx.update(|window, _| focus.is_focused(window))
}

#[gpui::test]
fn words_are_found_and_replaced(cx: &mut TestAppContext) {
    let (_folder, path) = piece("写，再写，再改写");
    let (view, cx) = open_piece(&path, cx);
    assert!(!is_open(&view, cx));
    cx.simulate_keystrokes("cmd-f");
    assert!(is_open(&view, cx));
    cx.simulate_input("写");
    assert_eq!(state(&view, cx), "|写|，再写，再改写");
    cx.simulate_keystrokes("enter enter");
    assert_eq!(count(&view, cx), (Some(3), 3));
    cx.simulate_keystrokes("shift-enter");
    assert_eq!(state(&view, cx), "写，再|写|，再改写");
    cx.simulate_keystrokes("cmd-g");
    assert_eq!(count(&view, cx), (Some(3), 3));
    cx.simulate_keystrokes("cmd-shift-g");
    press("find_previous", cx);
    press("find_next", cx);
    assert_eq!(count(&view, cx), (Some(2), 3));
    // In the other field, Return puts it there.
    cx.simulate_keystrokes("tab");
    cx.simulate_input("画");
    cx.simulate_keystrokes("enter");
    assert_eq!(state(&view, cx), "写，再画，再改|写|");
    press("replace_all", cx);
    assert_eq!(page(&view, cx), "画，再画，再改画");
    assert_eq!(count(&view, cx), (None, 0));
    // Undo is for that then, and is on the page.
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(page(&view, cx), "写，再画，再改写");
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(page(&view, cx), "写，再写，再改写");
    cx.simulate_keystrokes("cmd-shift-z cmd-shift-z");
    wait(cx);
    assert_eq!(on_disk(&path), "画，再画，再改画");
}

#[gpui::test]
fn undo_in_a_field_is_about_what_was_typed_there(cx: &mut TestAppContext) {
    let (_folder, path) = piece("写作");
    let (view, cx) = open_piece(&path, cx);
    write_at(&view, 0, "我", cx);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("写");
    cx.simulate_keystrokes("cmd-z");
    let [words, with] = fields(&view, cx);
    assert_eq!(words.read_with(cx, |f, _| f.value()), "");
    assert_eq!(page(&view, cx), "我写作");
    // Nothing was replaced, as nothing was found.
    cx.simulate_input("没有");
    press("replace_all", cx);
    press("replace_one", cx);
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(page(&view, cx), "我写作");
    // The menu's Undo is not that of the field, but it is that of the page.
    words.update_in(cx, |f, window, cx| f.set_value("写", window, cx));
    press("replace_all", cx);
    assert_eq!(page(&view, cx), "我作");
    cx.dispatch_action(actions::Undo);
    assert_eq!(page(&view, cx), "我写作");
    // Typing in the field comes last again.
    cx.simulate_keystrokes("cmd-f");
    press("replace_all", cx);
    with.update_in(cx, |f, window, cx| f.focus(window, cx));
    cx.simulate_input("画");
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(with.read_with(cx, |f, _| f.value()), "");
    assert_eq!(page(&view, cx), "我作");
}

#[gpui::test]
fn undo_in_the_panel_is_only_for_what_was_replaced_last(cx: &mut TestAppContext) {
    let (_folder, path) = piece("写作");
    let (view, cx) = open_piece(&path, cx);
    write_at(&view, 0, "先", cx);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("写");
    let [words, _] = fields(&view, cx);
    let to_page = |cx: &mut VisualTestContext| {
        let focus = view.read_with(cx, |v, cx| v.editor().focus_handle(cx));
        cx.update(|window, cx| window.focus(&focus, cx));
    };
    let to_panel = |cx: &mut VisualTestContext| {
        words.update_in(cx, |f, window, cx| f.focus(window, cx));
    };
    // It was taken back on the page already.
    press("replace_all", cx);
    to_page(cx);
    cx.simulate_keystrokes("cmd-z");
    to_panel(cx);
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(page(&view, cx), "先写作");
    // Or something else was written after it.
    words.update_in(cx, |f, window, cx| f.set_value("写", window, cx));
    press("replace_all", cx);
    to_page(cx);
    commit(&view, "后", cx);
    let now = page(&view, cx);
    to_panel(cx);
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(page(&view, cx), now);
}

#[gpui::test]
fn the_panel_begins_with_the_selected_words(cx: &mut TestAppContext) {
    let (_folder, path) = piece("写，再写\n\n画");
    let (view, cx) = open_piece(&path, cx);
    cx.simulate_keystrokes("shift-right cmd-f");
    assert_eq!(count(&view, cx), (Some(1), 2));
    // Escape leaves them selected, and the keys go to the page again.
    cx.simulate_keystrokes("enter escape");
    assert!(!is_open(&view, cx) && has_page(&view, cx));
    assert_eq!(state(&view, cx), "写，再|写|\n\n画");
    assert_eq!(count(&view, cx), (None, 0));
    // The next one is found without asking first.
    cx.simulate_keystrokes("cmd-g");
    assert_eq!(state(&view, cx), "|写|，再写\n\n画");
    // Other words that are selected by then take their place. More than a line
    // doesn't.
    for (keys, words) in [("cmd-down shift-left cmd-f", "画"), ("cmd-a cmd-f", "画")] {
        let focus = view.read_with(cx, |v, cx| v.editor().focus_handle(cx));
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.simulate_keystrokes(keys);
        let [field, _] = fields(&view, cx);
        assert_eq!(field.read_with(cx, |f, _| f.value()), words, "{keys}");
    }
    // Marks aren't looked for, so they aren't taken along either.
    view.update_in(cx, |v, window, cx| {
        window.focus(&v.editor().focus_handle(cx), cx);
    });
    cx.simulate_keystrokes("cmd-a");
    commit(&view, "这是**写作**的难处，写作的", cx);
    cx.simulate_keystrokes("cmd-a cmd-f");
    let [field, _] = fields(&view, cx);
    assert_eq!(
        field.read_with(cx, |f, _| f.value()),
        "这是写作的难处，写作的"
    );
    assert_eq!(count(&view, cx), (Some(1), 1));
    // It is left from the page, too.
    let focus = view.read_with(cx, |v, cx| v.editor().focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_keystrokes("escape");
    assert!(!is_open(&view, cx));
    cx.simulate_keystrokes("cmd-f");
    press("leave_replace", cx);
    assert!(!is_open(&view, cx) && has_page(&view, cx));
}

#[gpui::test]
fn what_is_being_composed_is_not_looked_for(cx: &mut TestAppContext) {
    let (_folder, path) = piece("xi，写，写");
    let (view, cx) = open_piece(&path, cx);
    cx.simulate_keystrokes("cmd-f");
    let [words, with] = fields(&view, cx);
    let compose = |field: &Entity<InputState>, text: &str, cx: &mut VisualTestContext| {
        field.update_in(cx, |f, window, cx| {
            f.replace_and_mark_text_in_range(None, text, None, window, cx);
        });
        cx.run_until_parked();
    };
    let commit = |field: &Entity<InputState>, text: &str, cx: &mut VisualTestContext| {
        field.update_in(cx, |f, window, cx| {
            f.replace_text_in_range(None, text, window, cx);
        });
        cx.run_until_parked();
    };
    compose(&words, "xi", cx);
    assert_eq!(count(&view, cx), (None, 0));
    commit(&words, "写", cx);
    assert_eq!(count(&view, cx), (Some(1), 2));
    // Nor does any key or button do something in the middle of a word.
    with.update_in(cx, |f, window, cx| f.focus(window, cx));
    compose(&with, "hua", cx);
    cx.simulate_keystrokes("enter cmd-g cmd-shift-g tab cmd-f escape");
    for button in [
        "replace_one",
        "replace_all",
        "find_next",
        "find_previous",
        "leave_replace",
    ] {
        press(button, cx);
    }
    assert_eq!(state(&view, cx), "xi，|写|，写");
    assert!(is_open(&view, cx));
    commit(&with, "画", cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(state(&view, cx), "xi，画，|写|");
}

#[gpui::test]
fn a_word_on_the_page_ends_where_the_other_begins(cx: &mut TestAppContext) {
    let (_folder, path) = piece("写作");
    let (view, cx) = open_piece(&path, cx);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("作");
    // A click on the page, and a word there that is left in the middle.
    let focus = view.read_with(cx, |v, cx| v.editor().focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    write_at(&view, 0, "", cx);
    compose(&view, "ni", cx);
    cx.simulate_keystrokes("cmd-g escape");
    press("replace_all", cx);
    assert_eq!(page(&view, cx), "ni写作");
    let [words, _] = fields(&view, cx);
    words.update_in(cx, |f, window, cx| f.focus(window, cx));
    cx.run_until_parked();
    // It is text now, and what is typed is not put in its place.
    cx.simulate_input("品");
    assert_eq!(page(&view, cx), "ni写作");
    // The other way round, a click leaves the caret where it is.
    words.update_in(cx, |f, window, cx| {
        f.set_value("", window, cx);
        f.replace_and_mark_text_in_range(None, "写", None, window, cx);
    });
    view.update_in(cx, |v, window, cx| {
        window.focus(&v.editor().focus_handle(cx), cx);
        v.editor().update(cx, |e, cx| e.place_caret(0, cx));
    });
    assert_eq!(count(&view, cx), (None, 1));
    assert_eq!(state(&view, cx), "||ni写作");
}

#[gpui::test]
fn the_panel_is_only_for_the_piece_on_the_page(cx: &mut TestAppContext) {
    set_up(cx);
    let folder = folder_with(&[("a.md", "写甲"), ("b.md", "写乙")]);
    let (view, cx) = library(&folder, cx);
    cx.update(|window, _| window.activate_window());
    let show = |name: &str, cx: &mut VisualTestContext| {
        view.update_in(cx, |v, window, cx| {
            v.show_file(&folder.path().join(name), window, cx);
        });
        shown(&view, cx)
    };
    let first = show("a.md", cx);
    write_at(&first, 0, "再", cx);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("写");
    assert_eq!(count(&first, cx), (Some(1), 1));
    // Find anything is in front of it, and what is found there ends that.
    cx.dispatch_action(Find);
    cx.dispatch_action(FindInPiece);
    assert!(!is_listed("find", cx) && is_open(&first, cx));
    cx.simulate_input("甲");
    assert_eq!(state(&first, cx), "再写|甲|");
    // It is unsaved, and still there after another piece was shown.
    let second = show("b.md", cx);
    assert!(!is_open(&second, cx) && has_page(&second, cx));
    assert!(show("a.md", cx) == first);
    assert!(!is_open(&first, cx) && has_page(&first, cx));
}

#[gpui::test]
fn the_panel_fits_a_small_window(cx: &mut TestAppContext) {
    let (_folder, path) = piece("写作");
    let (view, cx) = open_piece(&path, cx);
    cx.simulate_resize(size(px(420.), px(320.)));
    cx.simulate_keystrokes("cmd-f");
    assert!(is_open(&view, cx));
    let panel = cx.debug_bounds("replace_panel").unwrap();
    assert!(panel.left() >= px(0.) && panel.right() <= px(420.));
    for button in ["find_next", "leave_replace", "replace_all"] {
        let button = cx.debug_bounds(button).unwrap();
        assert!(panel.contains(&button.origin) && panel.contains(&button.bottom_right()));
    }
    // What was found is below it, even at the top of the page.
    cx.simulate_input("作");
    assert_eq!(count(&view, cx), (Some(1), 1));
    cx.simulate_keystrokes("escape");
    let at_top = caret(&view, cx);
    cx.simulate_keystrokes("cmd-f");
    cx.run_until_parked();
    let moved = caret(&view, cx);
    assert!(
        moved.top() > panel.bottom() && moved.bottom() < px(320.),
        "{moved:?}"
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(caret(&view, cx), at_top);
}
