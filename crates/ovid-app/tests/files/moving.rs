//! Renaming pieces, and moving them to other folders and to the Trash.

use super::library::{folder_with, is_listed, library, page_and_name, shown};
use super::*;
use gpui::{Action as _, Modifiers, MouseButton};
use ovid_app::library::LibraryView;
use ovid_app::trash::Trash;
use ovid_app::{MoveToFolder, MoveToTrash, Rename, bind_keys, settings, windows};
use ovid_library::shelf::Shelf;

/// Hidden, and so not in the library.
pub const TRASH: &str = ".Trash";

pub fn start<'a>(
    folder: &TempDir,
    cx: &'a mut TestAppContext,
) -> (Entity<LibraryView>, &'a mut VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    cx.update(settings::handle_changes);
    cx.update(windows::handle_commands);
    let trash = Trash::Folder(folder.path().join(TRASH));
    cx.update(|cx| cx.set_global(trash));
    library(folder, cx)
}

/// Choose something in the menu of a row.
pub fn in_menu(row: &'static str, item: &'static str, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    let at = cx.debug_bounds(row).unwrap().center();
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    press(item, cx);
}

pub fn answer(words: &str, cx: &mut VisualTestContext) {
    cx.simulate_input(words);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

pub fn is_there(name: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    cx.debug_bounds(name).is_some()
}

#[gpui::test]
fn a_piece_gets_another_name(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.mdx", "甲"), ("b.md", "乙")]);
    let (view, cx) = start(&folder, cx);
    press("乙", cx);
    in_menu("甲", "rename", cx);
    // The old one is selected, and its kind stays.
    answer("新/名字", cx);
    assert_eq!(files(&folder), ["b.md", "新 名字.mdx"]);
    assert!(is_listed("甲", cx));
    // The page is still the other piece.
    cx.simulate_input("我");
    assert_eq!(page_and_name(&view, cx), ("我乙".into(), "b".into()));
    press("undo", cx);
    assert_eq!(files(&folder), ["a.mdx", "b.md"]);
    assert!(!is_there("undo", cx));
}

#[gpui::test]
fn what_is_on_the_page_goes_with_its_file(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("文章/b.md", "乙")]);
    let (view, cx) = start(&folder, cx);
    press("甲", cx);
    cx.simulate_input("我");
    cx.simulate_keystrokes("f2");
    answer("c", cx);
    // Nothing was saved yet.
    assert_eq!(on_disk(&folder.path().join("c.md")), "我甲");
    cx.dispatch_action(MoveToFolder);
    cx.run_until_parked();
    answer("文", cx);
    let moved = folder.path().join("文章/c.md");
    assert_eq!(on_disk(&moved), "我甲");
    assert_eq!(files(&folder), ["文章"]);
    cx.simulate_input("们");
    // It is taken back in the middle of what is written next.
    press("undo", cx);
    cx.simulate_input("是");
    wait(cx);
    assert_eq!(on_disk(&folder.path().join("c.md")), "我们是甲");
    assert!(!moved.exists());
    assert_eq!(page_and_name(&view, cx).1, "c");
    // All of it is one page, with one way back.
    for _ in 0..3 {
        cx.dispatch_action(actions::Undo);
    }
    wait(cx);
    assert_eq!(on_disk(&folder.path().join("c.md")), "甲");
}

/// A save under way would not find the file where it was.
#[gpui::test]
fn a_file_moves_when_it_is_saved(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = start(&folder, cx);
    press("甲", cx);
    cx.simulate_keystrokes("f2");
    answer("b", cx);
    commit(&shown(&view, cx), "我", cx);
    at_once(cx, vec![Save.boxed_clone()]);
    press_at_once("undo", cx);
    cx.run_until_parked();
    assert_eq!(files(&folder), ["a.md"]);
    assert_eq!(on_disk(&folder.path().join("a.md")), "我甲");
    assert!(!is_there("keep_mine", cx) && !is_there("write_again", cx));
}

#[gpui::test]
fn a_piece_moves_to_a_new_folder_or_to_none(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("文章/a.md", "乙")]);
    let (_view, cx) = start(&folder, cx);
    in_menu("甲", "move", cx);
    answer("文章/随笔", cx);
    let moved = folder.path().join("文章/随笔/a.md");
    assert_eq!(on_disk(&moved), "甲");
    // It is where it was already.
    in_menu("甲", "move", cx);
    cx.simulate_keystrokes("enter");
    assert!(moved.exists());
    in_menu("乙", "move", cx);
    cx.simulate_keystrokes("up up enter");
    cx.run_until_parked();
    assert_eq!(on_disk(&folder.path().join("a.md")), "乙");
    // There is one with this name now.
    in_menu("甲", "move", cx);
    cx.simulate_keystrokes("up up up enter");
    cx.run_until_parked();
    assert_eq!(files(&folder), ["a 2.md", "a.md", "文章"]);
    assert_eq!(on_disk(&folder.path().join("a 2.md")), "甲");
}

/// Without a name there is no folder to make, and the library's own isn't meant.
#[gpui::test]
fn a_folder_needs_a_name(cx: &mut TestAppContext) {
    let folder = folder_with(&[("文章/a.md", "甲")]);
    let (_view, cx) = start(&folder, cx);
    for words in ["/", "..."] {
        in_menu("甲", "move", cx);
        answer(words, cx);
        assert_eq!(files(&folder), ["文章"]);
    }
}

/// The first line of a new piece names its file, until the writer does.
#[gpui::test]
fn a_new_piece_keeps_the_name_that_it_is_given(cx: &mut TestAppContext) {
    let folder = folder_with(&[]);
    let (view, cx) = start(&folder, cx);
    // There is nothing to rename yet.
    cx.dispatch_action(Rename);
    cx.run_until_parked();
    assert!(!is_there("ask", cx));
    cx.simulate_input("一");
    cx.dispatch_action(Rename);
    cx.run_until_parked();
    assert_eq!(files(&folder), ["一.md"]);
    answer("名字", cx);
    cx.simulate_input("二");
    wait(cx);
    assert_eq!(files(&folder), ["名字.md"]);
    assert_eq!(on_disk(&folder.path().join("名字.md")), "一二");
    assert_eq!(page_and_name(&view, cx).1, "名字");
}

#[gpui::test]
fn a_piece_that_needs_the_writer_stays_where_it_is(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("b.md", "乙")]);
    let a = folder.path().join("a.md");
    let (view, cx) = start(&folder, cx);
    press("甲", cx);
    cx.simulate_input("我");
    press("乙", cx);
    fs::write(&a, "别处").unwrap();
    // The list still has it as it was.
    in_menu("甲", "rename", cx);
    assert!(!is_there("ask", cx));
    assert_eq!(page_and_name(&view, cx).0, "我甲");
    assert!(is_there("keep_mine", cx));
    assert_eq!(on_disk(&a), "别处");
}

#[gpui::test]
fn what_cannot_be_moved_is_said(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = start(&folder, cx);
    in_menu("甲", "rename", cx);
    fs::remove_file(folder.path().join("a.md")).unwrap();
    answer("b", cx);
    assert!(files(&folder).is_empty());
    assert!(is_there("notice", cx) && !is_there("undo", cx));
    cx.executor().advance_clock(Duration::from_secs(11));
    assert!(!is_there("notice", cx));
    assert!(shown(&view, cx).read_with(cx, |v, cx| v.is_blank(cx)));
}

#[gpui::test]
fn a_piece_goes_to_the_trash_and_comes_back(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("文章/b.md", "乙")]);
    let (b, trashed) = (
        folder.path().join("文章/b.md"),
        folder.path().join(TRASH).join("b.md"),
    );
    let (view, cx) = start(&folder, cx);
    press("甲", cx);
    in_menu("乙", "trash", cx);
    assert!(!b.exists() && !is_listed("乙", cx));
    assert_eq!(on_disk(&trashed), "乙");
    // The page is still the other piece, and stays when this one comes back.
    press("undo", cx);
    assert_eq!(on_disk(&b), "乙");
    assert!(is_listed("乙", cx));
    assert_eq!(page_and_name(&view, cx).0, "甲");
}

#[gpui::test]
fn what_is_on_the_page_goes_to_the_trash(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("b.md", "乙")]);
    let (a, trashed) = (
        folder.path().join("a.md"),
        folder.path().join(TRASH).join("a.md"),
    );
    let (view, cx) = start(&folder, cx);
    press("甲", cx);
    commit(&shown(&view, cx), "我", cx);
    at_once(cx, vec![Save.boxed_clone(), MoveToTrash.boxed_clone()]);
    cx.run_until_parked();
    assert_eq!(on_disk(&trashed), "我甲");
    assert!(!a.exists());
    // What is written next is another piece.
    assert!(shown(&view, cx).read_with(cx, |v, cx| v.is_blank(cx)));
    cx.simulate_input("新");
    // Another app has put something in its place.
    fs::write(&a, "别处").unwrap();
    press("undo", cx);
    let back = folder.path().join("a 2.md");
    assert_eq!(page_and_name(&view, cx), ("我甲".into(), "a 2".into()));
    // With everything that could be undone before.
    cx.dispatch_action(actions::Undo);
    wait(cx);
    assert_eq!(on_disk(&back), "甲");
    assert_eq!(on_disk(&a), "别处");
    let there = [TRASH, "a 2.md", "a.md", "b.md", "新.md"];
    assert_eq!(files(&folder), there);
}

#[gpui::test]
fn only_a_file_goes_to_the_trash(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = start(&folder, cx);
    // An empty page is none, and nor is a piece that needs the writer.
    cx.dispatch_action(MoveToTrash);
    assert!(!is_there("notice", cx));
    press("甲", cx);
    commit(&shown(&view, cx), "我", cx);
    fs::write(folder.path().join("a.md"), "别处").unwrap();
    cx.dispatch_action(MoveToTrash);
    assert!(is_there("keep_mine", cx) && !is_there("notice", cx));
    assert_eq!(page_and_name(&view, cx).0, "我甲");
    press("keep_mine", cx);
    // It stays on its page if there is no way into the Trash.
    allow(folder.path(), false);
    cx.dispatch_action(MoveToTrash);
    assert!(is_there("notice", cx) && !is_there("undo", cx));
    assert_eq!(page_and_name(&view, cx).0, "我甲");
    allow(folder.path(), true);
    assert_eq!(on_disk(&folder.path().join("a.md")), "我甲");
}

/// The first save of a new piece can fail, and then its name is still free.
#[gpui::test]
fn only_the_piece_that_is_meant_goes_to_the_trash(cx: &mut TestAppContext) {
    let folder = folder_with(&[("b.md", "乙")]);
    let new = folder.path().join("新.md");
    let (_view, cx) = start(&folder, cx);
    allow(folder.path(), false);
    cx.simulate_input("新");
    wait(cx);
    allow(folder.path(), true);
    press("乙", cx);
    cx.simulate_keystrokes("f2");
    answer("新", cx);
    assert_eq!(on_disk(&new), "乙");
    cx.dispatch_action(MoveToTrash);
    assert_eq!(on_disk(&folder.path().join(TRASH).join("新.md")), "乙");
    assert!(cx.simulate_close());
    assert_eq!(on_disk(&new), "新");
}

/// Or the page would take the other piece for its own, changed by another app, and
/// undo would write one over the other. A Mac takes é and É for one name.
#[gpui::test]
fn a_page_loses_its_name_to_another_piece(cx: &mut TestAppContext) {
    let folder = folder_with(&[("é.md", "甲"), ("b.md", "乙")]);
    let (view, cx) = start(&folder, cx);
    press("甲", cx);
    cx.simulate_input("我");
    fs::remove_file(folder.path().join("é.md")).unwrap();
    in_menu("乙", "rename", cx);
    answer("É", cx);
    assert_eq!(files(&folder), ["É.md"]);
    for _ in 0..2 {
        cx.dispatch_action(actions::Undo);
        wait(cx);
        assert_eq!(page_and_name(&view, cx).0, "甲");
    }
    // What is written there now is a new piece.
    cx.simulate_input("们");
    wait(cx);
    assert_eq!(files(&folder), ["É.md", "们甲.md"]);
    assert_eq!(on_disk(&folder.path().join("É.md")), "乙");
}

/// So does one that a link leads to.
#[gpui::test]
fn a_page_loses_the_name_that_its_link_needs(cx: &mut TestAppContext) {
    let folder = folder_with(&[("文章/a.md", "甲"), ("文章/b.md", "乙")]);
    let (link, inside) = (folder.path().join("link.md"), folder.path().join("文章"));
    std::os::unix::fs::symlink("文章/a.md", &link).unwrap();
    let (view, cx) = start(&folder, cx);
    view.update_in(cx, |v, window, cx| v.show_file(&link, window, cx));
    view.update(cx, |v, cx| v.choose(Shelf::Folder("文章".into()), cx));
    in_menu("甲", "rename", cx);
    answer("c", cx);
    in_menu("乙", "rename", cx);
    answer("a", cx);
    cx.dispatch_action(actions::Undo);
    wait(cx);
    assert_eq!(on_disk(&inside.join("a.md")), "乙");
    assert_eq!(on_disk(&inside.join("c.md")), "甲");
}

#[gpui::test]
fn a_link_moves_without_its_file(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("链接/b.md", "乙")]);
    let (a, links) = (folder.path().join("a.md"), folder.path().join("链接"));
    std::os::unix::fs::symlink(&a, links.join("link.md")).unwrap();
    let (view, cx) = start(&folder, cx);
    cx.update(|_, cx| cx.defer(|cx| windows::open(a, cx).detach()));
    cx.run_until_parked();
    // Both have the same title. Here is only the link.
    let shelf = Shelf::Folder("链接".into());
    view.update(cx, |v, cx| v.choose(shelf, cx));
    in_menu("甲", "rename", cx);
    answer("c", cx);
    assert!(links.join("c.md").is_symlink());
    in_menu("甲", "trash", cx);
    assert!(folder.path().join(TRASH).join("c.md").is_symlink());
    assert_eq!(page_and_name(&view, cx), ("甲".into(), "a".into()));
    commit(&shown(&view, cx), "我", cx);
    wait(cx);
    assert_eq!(on_disk(&folder.path().join("a.md")), "我甲");
}

/// From there it would lead to the other draft, which would then be on the page,
/// and undo would write one over the other.
#[gpui::test]
fn a_link_that_needs_its_folder_stays_there(cx: &mut TestAppContext) {
    let folder = folder_with(&[("draft.md", "甲"), ("文章/draft.md", "乙")]);
    let link = folder.path().join("link.md");
    std::os::unix::fs::symlink("draft.md", &link).unwrap();
    let (view, cx) = start(&folder, cx);
    view.update_in(cx, |v, window, cx| v.show_file(&link, window, cx));
    cx.dispatch_action(MoveToFolder);
    assert!(is_there("notice", cx) && !is_there("ask", cx));
    // Another name does no harm.
    cx.simulate_keystrokes("f2");
    answer("c", cx);
    assert!(folder.path().join("c.md").is_symlink());
    assert_eq!(page_and_name(&view, cx), ("甲".into(), "c".into()));
}

/// The panel and an input method both use Return and Escape.
#[gpui::test]
fn the_panel_waits_for_the_end_of_a_word(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = start(&folder, cx);
    press("甲", cx);
    // As with the others, not in the middle of a word on the page.
    compose(&shown(&view, cx), "ni", cx);
    cx.simulate_keystrokes("f2");
    assert!(!is_there("ask", cx));
    commit(&shown(&view, cx), "你", cx);
    cx.simulate_keystrokes("f2");
    assert!(is_there("ask", cx));
    let field = view.read_with(cx, |v, cx| v.asking().unwrap().read(cx).field().clone());
    let mark = |text: &str, cx: &mut VisualTestContext| {
        field.update_in(cx, |f, window, cx| {
            f.replace_and_mark_text_in_range(None, text, None, window, cx);
        });
    };
    mark("ming", cx);
    cx.simulate_keystrokes("enter escape");
    assert!(is_there("ask", cx));
    assert_eq!(files(&folder), ["a.md"]);
    field.update_in(cx, |f, window, cx| {
        f.replace_text_in_range(None, "名", window, cx);
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(files(&folder), ["名.md"]);
    // Nothing happens if the writer clicks somewhere else.
    cx.simulate_keystrokes("f2");
    press("你甲", cx);
    assert!(!is_there("ask", cx));
    assert_eq!(files(&folder), ["名.md"]);
}
