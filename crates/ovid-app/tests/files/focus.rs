//! Focus: only the page, with the paragraph that the writer is in.

use super::library::{folder_with, is_listed, page_and_name, shown};
use super::moving::{in_menu, start};
use super::*;
use gpui::{px, size};
use ovid_app::Find;
use ovid_app::library::LibraryView;
use ovid_app::settings::{self, Focus, FoldersAndTags, Settings};

fn dims(view: &Entity<LibraryView>, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    let editor = shown(view, cx).read_with(cx, |v, _| v.editor().clone());
    editor.read_with(cx, |e, _| e.style().dims_others)
}

#[gpui::test]
fn focus_leaves_only_the_page(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲\n\n乙")]);
    let (view, cx) = start(&folder, cx);
    press("甲", cx);
    assert!(is_listed("甲", cx) && !dims(&view, cx));
    press("focus", cx);
    assert!(!is_listed("甲", cx) && dims(&view, cx));
    // The keys still go to the page.
    cx.simulate_input("我");
    assert_eq!(page_and_name(&view, cx).0, "我甲\n\n乙");
    press("dim", cx);
    assert!(!is_listed("甲", cx) && !dims(&view, cx));
    press("dim", cx);
    press("focus", cx);
    assert!(is_listed("甲", cx) && !dims(&view, cx));
    assert!(!is_listed("dim", cx));
}

#[gpui::test]
fn a_word_goes_on_in_focus(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = start(&folder, cx);
    press("甲", cx);
    compose(&shown(&view, cx), "ni", cx);
    cx.dispatch_action(Focus);
    assert!(dims(&view, cx) && view.read_with(cx, LibraryView::is_composing));
    commit(&shown(&view, cx), "你", cx);
    assert_eq!(page_and_name(&view, cx).0, "你甲");
}

/// The page gets narrower beside the list, and its paragraphs longer.
#[gpui::test]
fn the_caret_stays_in_place_as_focus_ends(cx: &mut TestAppContext) {
    let text = "写作最难的部分，往往不是开头，而是坐下来之前的那十分钟。打开软件，整理文件夹。";
    let long = format!("# 甲\n\n{}", [text; 40].join("\n\n"));
    let folder = folder_with(&[("a.md", &long)]);
    let (view, cx) = start(&folder, cx);
    cx.simulate_resize(size(px(960.), px(600.)));
    press("甲", cx);
    cx.update(|_, cx| settings::change(cx, |s| (s.shelves, s.focus) = (true, true)));
    for _ in 0..30 {
        cx.simulate_keystrokes("down");
    }
    compose(&shown(&view, cx), "xie", cx);
    let place = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        let editor = shown(&view, cx).read_with(cx, |v, _| v.editor().clone());
        editor.update_in(cx, |e, window, cx| {
            let at = e.selected_text_range(true, window, cx).unwrap().range;
            let bounds = e.bounds_for_range(at, Default::default(), window, cx);
            f32::from(bounds.unwrap().top())
        })
    };
    let before = place(cx);
    assert!(before > 200.);
    for _ in 0..2 {
        cx.dispatch_action(Focus);
        // Beside the list there are 8 pixels around the page.
        assert!((place(cx) - before).abs() < 9.);
    }
    assert!(view.read_with(cx, LibraryView::is_composing));
}

/// What the writer asks for would be out of sight.
#[gpui::test]
fn focus_ends_when_the_list_is_wanted(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("文章/b.md", "乙")]);
    let (_, cx) = start(&folder, cx);
    // They were there before, and are to be there now.
    cx.update(|_, cx| settings::change(cx, |s| (s.shelves, s.focus) = (true, true)));
    assert!(!is_listed("folder 文章", cx));
    cx.dispatch_action(FoldersAndTags);
    assert!(is_listed("folder 文章", cx) && is_listed("甲", cx));
    cx.dispatch_action(FoldersAndTags);
    assert!(!is_listed("folder 文章", cx) && is_listed("甲", cx));
    cx.dispatch_action(Focus);
    cx.dispatch_action(Find);
    cx.simulate_input("文章");
    press("found 文章", cx);
    assert!(is_listed("乙", cx) && !is_listed("甲", cx));
}

#[gpui::test]
fn a_piece_is_opened_in_focus(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("b.md", "乙")]);
    let (view, cx) = start(&folder, cx);
    press("甲", cx);
    in_menu("乙", "focus", cx);
    assert_eq!(page_and_name(&view, cx).0, "乙");
    assert!(dims(&view, cx) && !is_listed("甲", cx));
    cx.simulate_input("我");
    assert_eq!(page_and_name(&view, cx).0, "我乙");
    assert!(cx.update(|_, cx| cx.global::<Settings>().focus));
}
