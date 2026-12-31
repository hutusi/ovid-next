//! Find, over the library's window.

use super::library::{enter, folder_with, is_listed, library, page_and_name, shown, start};
use super::*;
use gpui_kit::component::input::InputState;
use ovid_app::library::LibraryView;
use ovid_app::settings::{self, Settings};
use ovid_app::theme::Appearance;
use ovid_app::{Find, New, windows};
use ovid_library::shelf::Shelf;

type Library<'a> = (Entity<LibraryView>, &'a mut VisualTestContext);

/// The library in `folder`, with Find open.
fn find<'a>(folder: &TempDir, cx: &'a mut TestAppContext) -> Library<'a> {
    cx.update(|cx| {
        gpui_kit::init(cx);
        settings::handle_changes(cx);
        windows::handle_commands(cx);
    });
    let (view, cx) = library(folder, cx);
    cx.dispatch_action(Find);
    assert!(is_open(cx));
    (view, cx)
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    is_listed("find", cx)
}

fn field(view: &Entity<LibraryView>, cx: &mut VisualTestContext) -> Entity<InputState> {
    view.read_with(cx, |v, cx| v.finding().unwrap().read(cx).field().clone())
}

/// What is selected on the page.
fn selected(view: &Entity<LibraryView>, cx: &mut VisualTestContext) -> String {
    let editor = shown(view, cx).read_with(cx, |v, _| v.editor().clone());
    editor.read_with(cx, |e, _| e.text().get(e.selection()).unwrap().to_owned())
}

#[gpui::test]
fn a_piece_is_found_by_its_name(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "# 甲"), ("b.md", "# 乙"), ("c.md", "# 甲乙")]);
    let (view, cx) = find(&folder, cx);
    // Before anything is typed, the latest are there.
    assert!(is_listed("found 甲", cx) && is_listed("found 乙", cx));
    // Typing picks the first one again.
    cx.simulate_keystrokes("down");
    cx.simulate_input("乙");
    assert!(!is_listed("found 甲", cx) && is_listed("found 甲乙", cx));
    cx.simulate_keystrokes("enter");
    assert_eq!(page_and_name(&view, cx).0, "# 乙");
    assert!(!is_open(cx));
    // The keys go to the page again.
    cx.simulate_input("好");
    assert_eq!(page_and_name(&view, cx).0, "好# 乙");
    cx.dispatch_action(actions::Undo);
    cx.dispatch_action(Find);
    cx.simulate_input("乙");
    cx.simulate_keystrokes("down down up enter");
    assert_eq!(page_and_name(&view, cx).0, "# 甲乙");
}

#[gpui::test]
fn words_are_found_and_selected(cx: &mut TestAppContext) {
    let text = "\u{feff}# 甲\n\n先写下来。\n\n以后再**整理**，不着急。\n";
    let folder = folder_with(&[("a.md", text), ("b.md", "# 乙")]);
    let (view, cx) = find(&folder, cx);
    cx.simulate_input("整理");
    press("found 以后再整理，不着急。", cx);
    assert_eq!(page_and_name(&view, cx).1, "a");
    assert_eq!(selected(&view, cx), "整理");
    // Also on the page that is shown already, and with nothing changed.
    cx.dispatch_action(Find);
    cx.simulate_input("写下");
    cx.simulate_keystrokes("enter");
    assert_eq!(selected(&view, cx), "写下");
    wait(cx);
    assert_eq!(on_disk(&folder.path().join("a.md")), text);
}

#[gpui::test]
fn a_folder_or_a_tag_is_found(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("文章/b.md", "乙\n\n#编程/AI")]);
    let (_, cx) = find(&folder, cx);
    cx.simulate_input("ai");
    press("found #编程 / AI", cx);
    assert!(is_listed("乙", cx) && !is_listed("甲", cx));
    cx.dispatch_action(Find);
    cx.simulate_input("文章");
    assert!(is_listed("found 文章", cx));
}

#[gpui::test]
fn what_is_not_found_can_be_written(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = find(&folder, cx);
    cx.simulate_input("雨天");
    cx.simulate_keystrokes("enter");
    assert_eq!(page_and_name(&view, cx).0, "雨天");
    wait(cx);
    assert_eq!(on_disk(&folder.path().join("雨天.md")), "雨天");
}

#[gpui::test]
fn a_command_is_found(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = find(&folder, cx);
    cx.simulate_input("dark");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let look = cx.update(|_, cx| cx.global::<Settings>().appearance);
    assert_eq!(look, Appearance::Dark);
    write_at(&shown(&view, cx), 0, "乙", cx);
    cx.dispatch_action(Find);
    cx.simulate_input("new piece");
    cx.simulate_keystrokes("enter");
    assert_eq!(page_and_name(&view, cx).0, "");
}

/// With no such piece, that would be the first thing found, and Return would do it.
#[gpui::test]
fn find_throws_nothing_away(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = find(&folder, cx);
    cx.simulate_input("trash");
    assert!(!is_listed("found Move to Trash", cx));
    cx.simulate_keystrokes("enter");
    assert_eq!(page_and_name(&view, cx).0, "trash");
}

#[gpui::test]
fn find_can_be_left(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = find(&folder, cx);
    cx.simulate_input("甲");
    cx.simulate_keystrokes("escape");
    assert!(!is_open(cx));
    cx.dispatch_action(Find);
    assert!(is_open(cx));
    cx.dispatch_action(Find);
    assert!(!is_open(cx));
    cx.dispatch_action(Find);
    assert!(is_open(cx));
    cx.simulate_click(
        gpui::point(gpui::px(9.), gpui::px(300.)),
        Default::default(),
    );
    assert!(!is_open(cx));
    cx.simulate_input("乙");
    assert_eq!(page_and_name(&view, cx).0, "乙");
}

/// The letters of an unfinished word are looked for by nobody, and no key does
/// anything with them.
#[gpui::test]
fn find_waits_for_the_word(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "# jia"), ("b.md", "# 甲")]);
    let (view, cx) = find(&folder, cx);
    let field = field(&view, cx);
    field.update_in(cx, |f, window, cx| {
        f.replace_and_mark_text_in_range(None, "jia", None, window, cx);
    });
    assert!(is_listed("found 甲", cx) && is_listed("found jia", cx));
    for key in ["enter", "down", "escape"] {
        cx.simulate_keystrokes(key);
    }
    cx.dispatch_action(New);
    cx.dispatch_action(Find);
    assert!(is_open(cx));
    field.update_in(cx, |f, window, cx| {
        f.replace_text_in_range(None, "甲", window, cx);
    });
    assert!(!is_listed("found jia", cx));
    cx.simulate_keystrokes("enter");
    assert_eq!(page_and_name(&view, cx).0, "# 甲");
}

/// The list changes under the writer's hands, such as when their last words are
/// saved. What they have picked stays so.
#[gpui::test]
fn another_look_leaves_the_pick(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "写作"), ("b.md", "再写作")]);
    let (view, cx) = find(&folder, cx);
    cx.simulate_input("写作");
    cx.simulate_keystrokes("down");
    view.update(cx, |v, cx| v.look(cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    assert_eq!(page_and_name(&view, cx).1, "b");
    cx.dispatch_action(Find);
    cx.simulate_input("写作");
    cx.simulate_keystrokes("down");
    fs::remove_file(folder.path().join("b.md")).unwrap();
    view.update(cx, |v, cx| v.look(cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    assert_eq!(page_and_name(&view, cx).1, "a");
}

/// As it is written, and as the list shows it.
#[gpui::test]
fn a_nested_tag_is_found(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("b.md", "乙\n\n#编程/AI")]);
    let (view, cx) = find(&folder, cx);
    for typed in ["#编程/AI", "#编程 / ai"] {
        cx.simulate_input(typed);
        cx.simulate_keystrokes("enter");
        assert!(is_listed("乙", cx) && !is_listed("甲", cx), "{typed}");
        view.update(cx, |v, cx| v.choose(Shelf::Everything, cx));
        cx.dispatch_action(Find);
    }
}

/// Another app writes something that comes in above it.
#[gpui::test]
fn the_pick_moves_with_its_row(cx: &mut TestAppContext) {
    let folder = folder_with(&[("b.md", "写作 b"), ("c.md", "再写作 c")]);
    let (view, cx) = find(&folder, cx);
    cx.simulate_input("写作");
    for (new, picked) in [("a.md", "b"), ("d.md", "c")] {
        fs::write(folder.path().join(new), "写作 new").unwrap();
        view.update(cx, |v, cx| v.look(cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        assert_eq!(page_and_name(&view, cx).1, picked);
        // Once more, with the second of the two.
        fs::remove_file(folder.path().join(new)).unwrap();
        cx.dispatch_action(Find);
        view.update(cx, |v, cx| v.look(cx));
        cx.run_until_parked();
        cx.simulate_input("写作");
        cx.simulate_keystrokes("down");
    }
}

/// Until then, only a new piece could be begun with them.
#[gpui::test]
fn what_is_found_after_all_is_picked(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = find(&folder, cx);
    cx.simulate_input("乙");
    fs::write(folder.path().join("b.md"), "乙 1").unwrap();
    view.update(cx, |v, cx| v.look(cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    assert_eq!(page_and_name(&view, cx).0, "乙 1");
}

/// Without waiting for its first save.
#[gpui::test]
fn a_new_piece_is_found_at_once(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = find(&folder, cx);
    cx.simulate_keystrokes("escape");
    cx.simulate_input("一 needle");
    cx.dispatch_action(Find);
    cx.simulate_input("needle");
    cx.simulate_keystrokes("enter");
    assert_eq!(page_and_name(&view, cx).0, "一 needle");
    assert_eq!(files(&folder), ["a.md", "一 needle.md"]);
}

/// Its file would be named anew at the next save.
#[gpui::test]
fn the_pick_stays_while_a_piece_gets_its_name(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲\n\nneedle")]);
    let (view, cx) = find(&folder, cx);
    cx.simulate_keystrokes("escape");
    cx.dispatch_action(New);
    let new = shown(&view, cx);
    commit(&new, "一\n\nneedle 1\n\nneedle 2", cx);
    wait(cx);
    write_at(&new, 0, "新", cx);
    cx.dispatch_action(Find);
    cx.simulate_input("needle");
    cx.simulate_keystrokes("down");
    wait(cx);
    assert_eq!(files(&folder), ["a.md", "新一.md"]);
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(&view, cx), new);
    let editor = new.read_with(cx, |v, _| v.editor().clone());
    let (at, text) = editor.read_with(cx, |e, _| (e.selection(), e.text()));
    assert_eq!(text.get(at.start..), Some("needle 2"));
}

/// Right after the start, the folder has not been looked at yet.
#[gpui::test]
fn find_shows_what_is_there_once_it_is_known(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    cx.update(gpui_kit::init);
    keep_none(cx);
    let nowhere = PathBuf::from("/nowhere");
    let path = folder.path().to_owned();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let mut view = LibraryView::new(path, None, vec![], nowhere, window, cx);
        view.find(window, cx);
        view
    });
    assert!(is_listed("found 甲", cx));
}

/// The library is looked at in the middle of a word, which is then taken back.
#[gpui::test]
fn a_word_taken_back_is_not_looked_for(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = find(&folder, cx);
    let field = field(&view, cx);
    for shown in ["jia", ""] {
        field.update_in(cx, |f, window, cx| {
            f.replace_and_mark_text_in_range(None, shown, None, window, cx);
        });
        view.update(cx, |v, cx| v.look(cx));
        assert!(is_listed("found 甲", cx));
    }
    cx.simulate_keystrokes("enter");
    assert_eq!(page_and_name(&view, cx).0, "甲");
}

#[gpui::test]
fn the_button_ends_the_word_on_the_page(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = find(&folder, cx);
    cx.simulate_keystrokes("enter");
    let piece = shown(&view, cx);
    compose(&piece, "yi", cx);
    press("open_find", cx);
    assert!(is_open(cx));
    cx.simulate_keystrokes("escape");
    // The next word doesn't take the place of the letters.
    commit(&piece, "二", cx);
    assert_eq!(page(&piece, cx), "yi二甲");
}

/// The question about the file is still open, so the page isn't what was looked
/// through.
#[gpui::test]
fn nothing_stays_selected_if_the_words_are_gone(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = find(&folder, cx);
    cx.simulate_keystrokes("enter");
    write_at(&shown(&view, cx), 0, "我", cx);
    fs::write(folder.path().join("a.md"), "甲\n\nneedle").unwrap();
    wait(cx);
    view.update(cx, |v, cx| v.look(cx));
    cx.dispatch_action(actions::SelectAll);
    assert_eq!(selected(&view, cx), "我甲");
    cx.dispatch_action(Find);
    cx.simulate_input("needle");
    assert!(is_listed("found needle", cx));
    cx.simulate_keystrokes("enter");
    assert_eq!(
        (page_and_name(&view, cx).0, selected(&view, cx)),
        ("我甲".into(), "".into())
    );
}

/// Another app has changed the file since the library was looked at.
#[gpui::test]
fn only_the_words_that_were_found_are_selected(cx: &mut TestAppContext) {
    let folder = folder_with(&[
        ("a.md", "甲\n\nHere is needle."),
        ("b.md", "乙\n\nHere is thread."),
    ]);
    let (view, cx) = find(&folder, cx);
    for (file, words, now, found) in [
        ("a.md", "needle", "甲\n\n早\n\nHere is needle.", "needle"),
        ("b.md", "thread", "乙\n\n早\n\n早 早 早 早 早", ""),
    ] {
        cx.simulate_input(words);
        fs::write(folder.path().join(file), now).unwrap();
        cx.simulate_keystrokes("enter");
        assert_eq!(page_and_name(&view, cx).0, now);
        assert_eq!(selected(&view, cx), found);
        cx.dispatch_action(Find);
    }
}

#[gpui::test]
fn words_are_found_in_a_window_of_its_own(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲\n\nHere is needle.")]);
    let a = folder.path().join("a.md");
    let window = start(None, Path::new("/nowhere"), Some(a), cx)[0];
    let to = folder.path().to_owned();
    cx.update(|cx| {
        gpui_kit::init(cx);
        windows::handle_commands(cx);
        windows::use_folder(to, cx);
    });
    cx.run_until_parked();
    let piece = window.update(cx, |view, _, _| view.downcast::<PieceView>().unwrap());
    let piece = piece.unwrap();
    write_at(
        &piece,
        0,
        "prefix",
        &mut VisualTestContext::from_window(window, cx),
    );
    let (_, cx) = enter(cx.windows()[1], cx);
    cx.dispatch_action(Find);
    cx.simulate_input("needle");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let editor = piece.read_with(cx, |v, _| v.editor().clone());
    let selected = editor.read_with(cx, |e, _| e.text().get(e.selection()).unwrap().to_owned());
    assert_eq!(selected, "needle");
}

/// Whatever the page says that the file doesn't say yet.
#[gpui::test]
fn words_are_found_where_they_are_now(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "Here is needle.")]);
    let (view, cx) = find(&folder, cx);
    cx.simulate_keystrokes("enter");
    write_at(&shown(&view, cx), 0, "Title\n\n早 ", cx);
    cx.dispatch_action(Find);
    cx.simulate_input("needle");
    // Saved or not.
    for _ in 0..2 {
        cx.simulate_keystrokes("enter");
        assert_eq!(selected(&view, cx), "needle");
        cx.dispatch_action(Find);
        cx.simulate_input("needle");
        wait(cx);
    }
    cx.simulate_keystrokes("escape");
    cx.dispatch_action(Find);
    cx.simulate_input("早");
    cx.simulate_keystrokes("enter");
    assert_eq!(selected(&view, cx), "早");
}
