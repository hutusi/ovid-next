//! Whole windows on real files, always in a folder made for the test.
#![allow(clippy::unwrap_used)]

mod any_order;
mod find;
mod focus;
mod format;
mod library;
mod many_pieces;
mod moving;
mod pictures;
mod replace;
mod versions;

use gpui::{
    ClipboardItem, Entity, EntityInputHandler as _, KeyBinding, MouseDownEvent, MouseUpEvent,
    PlatformInput, TestAppContext, VisualTestContext,
};
use ovid_app::piece::{PieceView, Save};
use ovid_app::versions::Store;
use ovid_editor::actions;
use ovid_library::versions::Versions;
use ovid_text::journal::{self, Journal};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tempfile::TempDir;

fn piece(text: &str) -> (TempDir, PathBuf) {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("一篇.md");
    fs::write(&path, text).unwrap();
    (folder, path)
}

fn open<'a>(
    path: &Path,
    cx: &'a mut TestAppContext,
) -> (Entity<PieceView>, &'a mut VisualTestContext) {
    open_window(Some(path), cx)
}

/// A window on `path`, or on a page with no place yet.
fn open_window<'a>(
    path: Option<&Path>,
    cx: &'a mut TestAppContext,
) -> (Entity<PieceView>, &'a mut VisualTestContext) {
    open_with(path, None, Journal::new(Path::new("/nowhere")), cx)
}

/// A new page in the library's folder, `home`.
fn open_new<'a>(
    home: &TempDir,
    cx: &'a mut TestAppContext,
) -> (Entity<PieceView>, &'a mut VisualTestContext) {
    let journal = Journal::new(Path::new("/nowhere"));
    open_with(None, Some(home.path()), journal, cx)
}

/// Have earlier versions in `folder`, instead of nowhere.
fn keep_versions(folder: &Path, cx: &mut TestAppContext) -> Versions {
    let versions = Versions::new(folder.to_owned());
    cx.update(|cx| cx.set_global(Store(versions.clone())));
    versions
}

fn keep_none(cx: &mut TestAppContext) {
    if !cx.update(|cx| cx.has_global::<Store>()) {
        keep_versions(Path::new("/nowhere"), cx);
    }
}

fn open_with<'a>(
    path: Option<&Path>,
    home: Option<&Path>,
    journal: Journal,
    cx: &'a mut TestAppContext,
) -> (Entity<PieceView>, &'a mut VisualTestContext) {
    keep_none(cx);
    let (path, home) = (path.map(Path::to_owned), home.map(Path::to_owned));
    let (view, cx) = cx.add_window_view(|window, cx| {
        let view = PieceView::new(path, home, journal, window, cx);
        window.focus(
            &gpui::Focusable::focus_handle(view.editor().read(cx), cx),
            cx,
        );
        view
    });
    cx.run_until_parked();
    (view, cx)
}

/// Open the piece that was left behind in `journals`, as the next start does,
/// and say which version of its file Ovid knew.
fn open_left<'a>(
    journals: &Path,
    home: Option<&Path>,
    cx: &'a mut TestAppContext,
) -> Option<(Entity<PieceView>, &'a mut VisualTestContext, Option<u64>)> {
    let (hold, mut left) = journal::take(journals).unwrap();
    hold.opened();
    assert!(left.len() < 2);
    let (journal, unsaved) = left.pop()?;
    let (view, cx) = open_with(unsaved.file.as_deref(), home, journal, cx);
    view.update(cx, |v, cx| v.bring_back(&unsaved, cx));
    Some((view, cx, unsaved.version))
}

fn write_at(view: &Entity<PieceView>, at: usize, text: &str, cx: &mut VisualTestContext) {
    let editor = view.read_with(cx, |v, _| v.editor().clone());
    editor.update_in(cx, |e, window, cx| {
        e.place_caret(at, cx);
        e.replace_text_in_range(None, text, window, cx);
    });
}

/// What an input method shows in the middle of a word. Nothing means it has
/// taken the word back.
fn compose(view: &Entity<PieceView>, text: &str, cx: &mut VisualTestContext) {
    let editor = view.read_with(cx, |v, _| v.editor().clone());
    editor.update_in(cx, |e, window, cx| {
        e.replace_and_mark_text_in_range(None, text, None, window, cx);
    });
}

/// The word an input method ends with.
fn commit(view: &Entity<PieceView>, text: &str, cx: &mut VisualTestContext) {
    let editor = view.read_with(cx, |v, _| v.editor().clone());
    editor.update_in(cx, |e, window, cx| {
        e.replace_text_in_range(None, text, window, cx);
    });
}

fn page(view: &Entity<PieceView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |v, cx| v.editor().read(cx).text())
}

/// What is in `folder`, by name.
fn files(folder: &TempDir) -> Vec<String> {
    let names = fs::read_dir(folder.path()).unwrap();
    let names = names.map(|e| e.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<_> = names.collect();
    names.sort();
    names
}

fn on_disk(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

/// Several commands in one go, before anything in the background moves on.
fn at_once(cx: &mut VisualTestContext, actions: Vec<Box<dyn gpui::Action>>) {
    cx.update(|window, cx| {
        for action in actions {
            window.dispatch_action(action, cx);
        }
    });
}

fn wait(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(1100));
    cx.run_until_parked();
}

fn may_close(view: &Entity<PieceView>, cx: &mut VisualTestContext) -> bool {
    view.update_in(cx, |v, window, cx| v.save_now(window, cx))
}

#[gpui::test]
fn saves_by_itself_after_the_last_key(cx: &mut TestAppContext) {
    let (_folder, path) = piece("写作");
    let (view, cx) = open(&path, cx);
    write_at(&view, 0, "我", cx);
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&path).unwrap(), "写作");
    wait(cx);
    assert_eq!(fs::read_to_string(&path).unwrap(), "我写作");
    write_at(&view, 0, "是", cx);
    assert!(may_close(&view, cx), "closing saves what the timer hasn’t");
    assert_eq!(fs::read_to_string(&path).unwrap(), "是我写作");
}

#[gpui::test]
fn another_apps_change_is_kept_and_so_is_the_page(cx: &mut TestAppContext) {
    let (_folder, path) = piece("写作");
    let (view, cx) = open(&path, cx);
    fs::write(&path, "别处改的").unwrap();
    write_at(&view, 0, "我", cx);
    wait(cx);
    assert_eq!(fs::read_to_string(&path).unwrap(), "别处改的");
    let text = view.read_with(cx, |v, cx| v.editor().read(cx).text());
    assert_eq!(text, "我写作");
    assert!(!may_close(&view, cx), "the writer has yet to choose");
}

#[gpui::test]
fn a_new_piece_leaves_a_file_that_came_first_alone(cx: &mut TestAppContext) {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("新的.md");
    let (view, cx) = open(&path, cx);
    write_at(&view, 0, "我", cx);
    fs::write(&path, "别处写的").unwrap();
    wait(cx);
    assert_eq!(fs::read_to_string(&path).unwrap(), "别处写的");
}

#[gpui::test]
fn what_is_not_text_is_left_alone(cx: &mut TestAppContext) {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("图.png");
    fs::write(&path, [0x89, b'P', b'N', b'G', 0, 0xff]).unwrap();
    let (view, cx) = open(&path, cx);
    write_at(&view, 0, "我", cx);
    wait(cx);
    assert!(!may_close(&view, cx));
    assert_eq!(fs::read(&path).unwrap(), [0x89, b'P', b'N', b'G', 0, 0xff]);
}

#[gpui::test]
fn a_word_half_composed_is_not_saved(cx: &mut TestAppContext) {
    let (_folder, path) = piece("你好");
    let (view, cx) = open(&path, cx);
    cx.dispatch_action(actions::SelectAll);
    compose(&view, "ni", cx);
    wait(cx);
    assert_eq!(on_disk(&path), "你好");
    compose(&view, "", cx);
    wait(cx);
    assert_eq!(page(&view, cx), "你好");
    assert_eq!(on_disk(&path), "你好");
    // What came before it is saved without it, and it when it is done.
    write_at(&view, 0, "我说", cx);
    compose(&view, "ni", cx);
    wait(cx);
    assert_eq!(on_disk(&path), "我说你好");
    commit(&view, "您", cx);
    wait(cx);
    assert_eq!(on_disk(&path), "我说您你好");
}

#[gpui::test]
fn steady_typing_is_saved_without_a_pause(cx: &mut TestAppContext) {
    let (_folder, path) = piece("");
    let (view, cx) = open(&path, cx);
    let mut behind = 0;
    for n in 1..=60 {
        for part in ["x", "xi", "xie"] {
            compose(&view, part, cx);
            cx.executor().advance_clock(Duration::from_millis(160));
            cx.run_until_parked();
        }
        commit(&view, "写", cx);
        behind = behind.max(n - on_disk(&path).chars().count());
    }
    // Half a second each, and never more than about five seconds' worth.
    assert!(behind <= 12, "{behind} characters were only on the page");
}

#[gpui::test]
fn quitting_in_the_middle_of_a_word_keeps_what_it_would_replace(cx: &mut TestAppContext) {
    let (_folder, path) = piece("原文");
    quit_key(cx);
    let (view, cx) = open(&path, cx);
    write_at(&view, "原文".len(), "在此", cx);
    cx.dispatch_action(actions::SelectAll);
    compose(&view, "xin", cx);
    cx.simulate_keystrokes("cmd-q");
    assert_eq!(on_disk(&path), "原文在此");
    // If the window stays open after all, the word goes on as if nothing
    // had happened.
    commit(&view, "新", cx);
    wait(cx);
    assert_eq!(on_disk(&path), "新");
    cx.dispatch_action(actions::Undo);
    assert_eq!(page(&view, cx), "原文在此");
}

#[gpui::test]
fn a_disk_that_fails_is_tried_again_only_for_a_change(cx: &mut TestAppContext) {
    let (folder, path) = piece("原文");
    let (view, cx) = open(&path, cx);
    allow(folder.path(), false);
    write_at(&view, 0, "我", cx);
    wait(cx);
    allow(folder.path(), true);
    for _ in 0..10 {
        wait(cx);
    }
    assert_eq!(on_disk(&path), "原文", "nobody asked for another try");
    write_at(&view, 0, "是", cx);
    wait(cx);
    assert_eq!(on_disk(&path), "是我原文");
}

#[gpui::test]
fn an_undo_during_a_save_is_saved_too(cx: &mut TestAppContext) {
    let (_folder, path) = piece("A");
    let (view, cx) = open(&path, cx);
    write_at(&view, 1, "B", cx);
    at_once(cx, vec![Box::new(Save), Box::new(actions::Undo)]);
    wait(cx);
    assert_eq!(page(&view, cx), "A");
    assert_eq!(on_disk(&path), "A");
}

/// The page is back to what Ovid last saved, but that is no longer what the
/// file holds.
#[gpui::test]
fn a_page_undone_is_not_called_saved_if_the_file_is_not_the_same(cx: &mut TestAppContext) {
    for elsewhere in [Some("别处的"), None] {
        let (_folder, path) = piece("原文");
        let (view, cx) = open(&path, cx);
        write_at(&view, 0, "我", cx);
        let editor = view.read_with(cx, |v, _| v.editor().clone());
        editor.update_in(cx, |e, window, cx| {
            e.replace_text_in_range(Some(0..1), "", window, cx);
        });
        assert_eq!(page(&view, cx), "原文");
        match elsewhere {
            Some(text) => fs::write(&path, text).unwrap(),
            None => fs::remove_file(&path).unwrap(),
        }
        assert!(!may_close(&view, cx), "the file is {elsewhere:?}");
    }
}

/// An input method may leave the word it shows as it is. The text is then the
/// same as before, but only now is it text.
#[gpui::test]
fn a_word_accepted_during_a_save_is_saved_too(cx: &mut TestAppContext) {
    let (_folder, path) = piece("原文");
    let (view, cx) = open(&path, cx);
    cx.dispatch_action(actions::SelectAll);
    compose(&view, "新文", cx);
    at_once(cx, vec![Box::new(Save)]);
    view.read_with(cx, |v, _| v.editor().clone())
        .update_in(cx, |e, window, cx| e.unmark_text(window, cx));
    cx.run_until_parked();
    assert!(may_close(&view, cx));
    assert_eq!(on_disk(&path), "新文");
}

/// The older copy is still on its way then.
#[gpui::test]
fn closing_during_a_save_leaves_the_newest_text(cx: &mut TestAppContext) {
    let (_folder, path) = piece("A");
    let (view, cx) = open(&path, cx);
    write_at(&view, 1, "B", cx);
    at_once(cx, vec![Box::new(Save), Box::new(actions::Undo)]);
    assert!(may_close(&view, cx));
    cx.run_until_parked();
    assert_eq!(on_disk(&path), "A");
}

#[gpui::test]
fn an_empty_page_given_a_place_is_a_file_at_once(cx: &mut TestAppContext) {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("空.md");
    let (view, cx) = open_window(None, cx);
    cx.dispatch_action(Save);
    choose(&path, cx);
    cx.run_until_parked();
    assert_eq!(on_disk(&path), "");
    fs::write(&path, "别处写的").unwrap();
    write_at(&view, 0, "我", cx);
    wait(cx);
    assert_eq!(on_disk(&path), "别处写的");
}

#[gpui::test]
fn what_is_pasted_can_be_opened_again(cx: &mut TestAppContext) {
    let (_folder, path) = piece("");
    let (view, cx) = open(&path, cx);
    cx.write_to_clipboard(ClipboardItem::new_string("一\0二\u{1b}\t三\r\n四".into()));
    cx.dispatch_action(actions::Paste);
    assert!(may_close(&view, cx));
    assert_eq!(on_disk(&path), "一二\t三\n四");
}

/// Press one of the buttons at the foot of the page.
fn press(button: &'static str, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    let at = cx
        .debug_bounds(button)
        .unwrap_or_else(|| panic!("no button {button}"));
    cx.simulate_click(at.center(), Default::default());
    cx.run_until_parked();
}

/// The same, before anything in the background moves on.
fn press_at_once(button: &'static str, cx: &mut VisualTestContext) {
    let position = cx.debug_bounds(button).unwrap().center();
    let down = MouseDownEvent {
        position,
        click_count: 1,
        ..MouseDownEvent::default()
    };
    let up = MouseUpEvent {
        position,
        click_count: 1,
        ..MouseUpEvent::default()
    };
    cx.update(|window, cx| {
        window.dispatch_event(PlatformInput::MouseDown(down), cx);
        window.dispatch_event(PlatformInput::MouseUp(up), cx);
    });
}

/// Answer the panel that asks for a place.
fn choose(path: &Path, cx: &mut VisualTestContext) {
    let path = path.to_owned();
    cx.simulate_new_path_selection(move |_| Some(path));
}

/// Whether anything can be written in `folder`.
fn allow(folder: &Path, writing: bool) {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = if writing { 0o755 } else { 0o555 };
    fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
}

/// An answer that can't be given is no way out.
#[gpui::test]
fn every_answer_is_in_reach_in_the_narrowest_window(cx: &mut TestAppContext) {
    let name = "一个很长很长的名字，长到一行里怎么也放不下，还要再长一些.md";
    for (there, buttons) in [
        (Some("原文"), ["keep_mine", "use_other"]),
        (Some(""), ["write_again", "elsewhere"]),
        (None, ["replace", "elsewhere"]),
    ] {
        let folder = TempDir::new().unwrap();
        let path = folder.path().join(name);
        if there.is_some() {
            fs::write(&path, "原文").unwrap();
        }
        let (view, cx) = open(&path, cx);
        cx.simulate_resize(gpui::size(gpui::px(420.), gpui::px(320.)));
        write_at(&view, 0, "我", cx);
        match there {
            Some("") => fs::remove_file(&path).unwrap(),
            _ => fs::write(&path, "别处写的").unwrap(),
        }
        wait(cx);
        for button in buttons {
            let at = cx.debug_bounds(button).unwrap();
            assert!(at.right() <= gpui::px(420.), "{button} is at {at:?}");
            assert!(at.bottom() <= gpui::px(320.), "{button} is at {at:?}");
        }
    }
}

#[gpui::test]
fn only_what_the_writer_was_asked_about_is_replaced(cx: &mut TestAppContext) {
    let (_folder, path) = piece("原文");
    let (view, cx) = open(&path, cx);
    write_at(&view, 0, "我", cx);
    fs::write(&path, "别处一").unwrap();
    wait(cx);
    fs::write(&path, "别处二").unwrap();
    press("keep_mine", cx);
    assert_eq!(
        on_disk(&path),
        "别处二",
        "the writer was asked about 别处一"
    );
    // It asks again, about this one.
    press("keep_mine", cx);
    assert_eq!(on_disk(&path), "我原文");
    assert!(may_close(&view, cx));
}

#[gpui::test]
fn a_file_made_while_a_place_is_chosen_is_kept(cx: &mut TestAppContext) {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("新的.md");
    let (view, cx) = open_window(None, cx);
    write_at(&view, 0, "我", cx);
    cx.dispatch_action(Save);
    choose(&path, cx);
    // Before Ovid hears of the answer.
    fs::write(&path, "别处写的").unwrap();
    cx.run_until_parked();
    assert_eq!(on_disk(&path), "别处写的");
    assert!(!may_close(&view, cx));
    // Now the writer knows of it.
    press("replace", cx);
    assert_eq!(on_disk(&path), "我");
    assert!(may_close(&view, cx));
}

/// A word that was never accepted isn't text, whatever the other version is.
#[gpui::test]
fn taking_the_other_version_leaves_an_unfinished_word_out(cx: &mut TestAppContext) {
    for other in [b"\xe5\x88\xab".as_slice(), b"\xff\xfe"] {
        let (_folder, path) = piece("原文");
        let (view, cx) = open(&path, cx);
        write_at(&view, 0, "我", cx);
        fs::write(&path, other).unwrap();
        wait(cx);
        cx.dispatch_action(actions::SelectAll);
        compose(&view, "xie", cx);
        press("use_other", cx);
        if other == b"\xff\xfe" {
            // It can't be taken, so the page is as it was, word and all.
            assert_eq!(page(&view, cx), "xie");
            compose(&view, "", cx);
        } else {
            assert_eq!(page(&view, cx), "别");
            cx.dispatch_action(actions::Undo);
        }
        assert_eq!(page(&view, cx), "我原文");
    }
}

#[gpui::test]
fn only_one_place_is_asked_for_at_a_time(cx: &mut TestAppContext) {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("一篇.md");
    let (view, cx) = open_window(None, cx);
    write_at(&view, 0, "我", cx);
    at_once(cx, vec![Box::new(Save), Box::new(Save)]);
    choose(&path, cx);
    assert!(!cx.did_prompt_for_new_path());
    cx.run_until_parked();
    assert_eq!(on_disk(&path), "我");
}

/// The end of a save to the old place says nothing about the new one.
#[gpui::test]
fn a_place_chosen_during_a_save_is_used(cx: &mut TestAppContext) {
    let (folder, path) = piece("原文");
    let new = folder.path().join("新的.md");
    let (view, cx) = open(&path, cx);
    write_at(&view, 0, "我", cx);
    allow(folder.path(), false);
    wait(cx);
    press("elsewhere", cx);
    allow(folder.path(), true);
    at_once(cx, vec![Box::new(Save)]);
    choose(&new, cx);
    cx.run_until_parked();
    assert_eq!(on_disk(&new), "我原文");
    assert!(view.read_with(cx, |v, _| v.path() == Some(&new)));
    assert!(may_close(&view, cx));
}

#[gpui::test]
fn a_place_that_does_not_work_can_be_changed(cx: &mut TestAppContext) {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("一篇.md");
    let (view, cx) = open_window(None, cx);
    write_at(&view, 0, "我", cx);
    cx.dispatch_action(Save);
    choose(&folder.path().join("gone/一篇.md"), cx);
    press("elsewhere", cx);
    choose(&path, cx);
    cx.run_until_parked();
    assert_eq!(on_disk(&path), "我");
    assert!(may_close(&view, cx));
}

fn quit_key(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.bind_keys([KeyBinding::new("cmd-q", ovid_app::Quit, None)]);
        ovid_app::windows::handle_quitting(cx);
    });
}

#[gpui::test]
fn quitting_saves_first(cx: &mut TestAppContext) {
    let (_folder, path) = piece("写作");
    quit_key(cx);
    let (view, cx) = open(&path, cx);
    write_at(&view, 0, "我", cx);
    cx.simulate_keystrokes("cmd-q");
    assert_eq!(on_disk(&path), "我写作");
}

#[gpui::test]
fn the_dock_and_a_logout_save_first(cx: &mut TestAppContext) {
    let (_folder, path) = piece("写作");
    quit_key(cx);
    let (view, cx) = open(&path, cx);
    write_at(&view, 0, "我", cx);
    cx.update(|_, cx| cx.defer(|cx| cx.shutdown()));
    assert_eq!(on_disk(&path), "我写作");
}

#[gpui::test]
fn what_no_file_has_comes_back_after_the_dock_quits(cx: &mut TestAppContext) {
    let journals = TempDir::new().unwrap();
    quit_key(cx);
    let (view, app) = open_with(None, None, Journal::new(journals.path()), cx);
    write_at(&view, 0, "没有文件", app);
    compose(&view, "ci", app);
    app.update(|_, cx| cx.defer(|cx| cx.shutdown()));
    drop(view);

    let mut next = TestAppContext::single();
    let (view, app, _) = open_left(journals.path(), None, &mut next).unwrap();
    assert_eq!(page(&view, app), "没有文件", "without the unfinished word");
    assert!(!may_close(&view, app), "it still has no file");
    app.dispatch_action(actions::Undo);
    assert_eq!(page(&view, app), "");
    next.quit();
}

#[gpui::test]
fn what_was_undone_before_closing_stays_undone(cx: &mut TestAppContext) {
    let journals = TempDir::new().unwrap();
    let (_folder, path) = piece("原文");
    let (view, cx) = open_with(Some(&path), None, Journal::new(journals.path()), cx);
    write_at(&view, 0, "不要的", cx);
    view.read_with(cx, |v, _| v.journal().finish());
    cx.dispatch_action(actions::Undo);
    assert!(may_close(&view, cx));
    // The last window may take the whole app with it at once.
    assert!(journal::take(journals.path()).unwrap().1.is_empty());
}

/// Wherever Ovid ends after that, even at once.
#[gpui::test]
fn what_is_saved_elsewhere_leaves_the_old_file_alone(cx: &mut TestAppContext) {
    let journals = TempDir::new().unwrap();
    let (folder, path) = piece("原文");
    let elsewhere = TempDir::new().unwrap();
    let other = elsewhere.path().join("b.md");
    let (view, cx) = open_with(Some(&path), None, Journal::new(journals.path()), cx);
    allow(folder.path(), false);
    write_at(&view, 0, "我的", cx);
    wait(cx);
    view.read_with(cx, |v, _| v.journal().finish());
    press("elsewhere", cx);
    choose(&other, cx);
    cx.run_until_parked();
    allow(folder.path(), true);
    assert_eq!(on_disk(&other), "我的原文");
    // Not asking the journal to finish: a crash doesn't either.
    let left = journal::take(journals.path()).unwrap().1;
    let left: Vec<_> = left.into_iter().map(|(_, unsaved)| unsaved.file).collect();
    assert_eq!(left, []);
}

/// Another app may have changed the file since, before or after Ovid ended.
#[gpui::test]
fn what_comes_back_replaces_nobody_elses_words(cx: &mut TestAppContext) {
    let journals = TempDir::new().unwrap();
    let (_folder, path) = piece("原文");
    let (view, app) = open_with(Some(&path), None, Journal::new(journals.path()), cx);
    write_at(&view, 0, "我的", app);
    view.read_with(app, |v, _| v.journal().finish());
    app.update(|window, _| window.remove_window());
    drop(view);
    fs::write(&path, "别处改的").unwrap();

    let (view, app, _) = open_left(journals.path(), None, cx).unwrap();
    assert_eq!(page(&view, app), "我的原文");
    wait(app);
    assert_eq!(on_disk(&path), "别处改的");
    assert!(view.read_with(app, |v, _| v.asks_about().is_some()));
    app.dispatch_action(actions::Undo);
    assert_eq!(page(&view, app), "别处改的");
    app.dispatch_action(actions::Redo);
    press("keep_mine", app);
    wait(app);
    assert_eq!(on_disk(&path), "我的原文");
    // It is in the file now, so nothing is left for the next start.
    view.read_with(app, |v, _| v.journal().finish());
    assert!(journal::take(journals.path()).unwrap().1.is_empty());
}

/// Opens every file of a copy of `OVID_CORPUS`, writes a character in it,
/// saves, takes it back, saves again, and compares every byte.
#[gpui::test]
#[ignore = "needs OVID_CORPUS, a folder of real writing"]
fn real_writing_comes_back_byte_for_byte(cx: &mut TestAppContext) {
    let corpus = PathBuf::from(std::env::var_os("OVID_CORPUS").expect("OVID_CORPUS"));
    let copy = TempDir::new().unwrap();
    let (mut texts, mut others) = (0, 0);
    let mut folders = vec![corpus.clone()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                folders.push(entry.path());
            }
            if !kind.is_file() {
                continue;
            }
            let name = entry.path().strip_prefix(&corpus).unwrap().to_owned();
            let path = copy.path().join(&name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let before = fs::read(entry.path()).unwrap();
            fs::write(&path, &before).unwrap();

            let (view, cx) = open(&path, cx);
            let text = view.read_with(cx, |v, cx| v.editor().read(cx).text());
            if text.is_empty() {
                others += 1;
            } else {
                texts += 1;
                let mut middle = text.len() / 2;
                while !text.is_char_boundary(middle) {
                    middle -= 1;
                }
                write_at(&view, middle, "字", cx);
                assert!(may_close(&view, cx), "{name:?}");
                assert_ne!(fs::read(&path).unwrap(), before, "{name:?} was not written");
                cx.dispatch_action(actions::Undo);
                assert!(may_close(&view, cx), "{name:?}");
            }
            assert!(
                fs::read(&path).unwrap() == before,
                "{name:?} is not what it was"
            );
            cx.update(|window, _| window.remove_window());
            cx.run_until_parked();
        }
    }
    println!("{texts} texts and {others} other files are as they were");
    assert!(texts > 0);
}

#[gpui::test]
fn a_new_piece_gets_a_file_named_after_its_first_line(cx: &mut TestAppContext) {
    let home = TempDir::new().unwrap();
    let (view, cx) = open_new(&home, cx);
    write_at(&view, 0, "\n", cx);
    wait(cx);
    assert_eq!(files(&home), [""; 0], "there are no words yet");
    write_at(&view, 0, "# 写给", cx);
    wait(cx);
    assert_eq!(files(&home), ["写给.md"]);
    write_at(&view, "# 写给".len(), "自己看", cx);
    let end = page(&view, cx).len();
    write_at(&view, end, "写作最难的部分", cx);
    wait(cx);
    assert_eq!(files(&home), ["写给自己看.md"]);
    let path = home.path().join("写给自己看.md");
    assert_eq!(on_disk(&path), "# 写给自己看\n写作最难的部分");
    view.read_with(cx, |v, _| assert_eq!(v.path(), Some(path.as_path())));
    // Without a first line it keeps the name it has.
    cx.dispatch_action(actions::SelectAll);
    cx.dispatch_action(actions::Backspace);
    wait(cx);
    assert_eq!(files(&home), ["写给自己看.md"]);
}

#[gpui::test]
fn a_new_piece_takes_nobody_elses_name(cx: &mut TestAppContext) {
    let home = TempDir::new().unwrap();
    fs::write(home.path().join("写作.md"), "别处写的").unwrap();
    let (view, cx) = open_new(&home, cx);
    write_at(&view, 0, "写作", cx);
    wait(cx);
    assert_eq!(files(&home), ["写作 2.md", "写作.md"]);
    write_at(&view, 0, "再", cx);
    wait(cx);
    assert_eq!(files(&home), ["再写作.md", "写作.md"]);
    assert_eq!(on_disk(&home.path().join("写作.md")), "别处写的");
}

#[gpui::test]
fn closing_a_new_piece_saves_it_without_asking(cx: &mut TestAppContext) {
    let home = TempDir::new().unwrap();
    let (view, cx) = open_new(&home, cx);
    assert!(may_close(&view, cx));
    assert_eq!(files(&home), [""; 0]);
    write_at(&view, 0, "写作", cx);
    assert!(may_close(&view, cx));
    assert!(!cx.did_prompt_for_new_path());
    assert_eq!(files(&home), ["写作.md"]);
}

/// Other files, links and websites may know it by its name.
#[gpui::test]
fn only_a_new_piece_changes_its_name(cx: &mut TestAppContext) {
    let (home, path) = piece("# 一篇");
    let journal = Journal::new(Path::new("/nowhere"));
    let (view, cx) = open_with(Some(&path), Some(home.path()), journal, cx);
    write_at(&view, "# ".len(), "又", cx);
    wait(cx);
    assert_eq!(files(&home), ["一篇.md"]);
    assert_eq!(on_disk(&path), "# 又一篇");
}

#[gpui::test]
fn the_window_is_named_after_its_file(cx: &mut TestAppContext) {
    let folder = TempDir::new().unwrap();
    let (view, cx) = open_window(None, cx);
    write_at(&view, 0, "写", cx);
    cx.dispatch_action(Save);
    let place = folder.path().join("一篇.md");
    cx.simulate_new_path_selection(|_| Some(place));
    cx.run_until_parked();
    assert_eq!(cx.window_title().as_deref(), Some("一篇"));
}
