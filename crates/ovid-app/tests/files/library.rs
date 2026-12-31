//! The library's window, and which window a file is shown in.

use super::*;
use gpui::AnyWindowHandle;
use ovid_app::library::LibraryView;
use ovid_app::settings::{self, Settings};
use ovid_app::welcome::WelcomeView;
use ovid_app::windows;

/// Start Ovid with its library in `folder`, and give the windows it opens.
pub fn start(
    folder: Option<&Path>,
    journals: &Path,
    file: Option<PathBuf>,
    cx: &mut TestAppContext,
) -> Vec<AnyWindowHandle> {
    keep_none(cx);
    cx.update(|cx| {
        settings::change(cx, |s| s.folder = folder.map(Path::to_owned));
        windows::start(journals.to_owned(), file, cx);
    });
    cx.run_until_parked();
    cx.windows()
}

/// The library in `folder`, and its window.
pub fn library<'a>(
    folder: &TempDir,
    cx: &'a mut TestAppContext,
) -> (Entity<LibraryView>, &'a mut VisualTestContext) {
    let nowhere = Path::new("/nowhere");
    let windows = start(Some(folder.path()), nowhere, None, cx);
    let [window] = windows[..] else {
        panic!("{} windows", windows.len());
    };
    enter(window, cx)
}

pub fn enter(
    window: AnyWindowHandle,
    cx: &mut TestAppContext,
) -> (Entity<LibraryView>, &mut VisualTestContext) {
    let view = window.update(cx, |view, window, _| {
        window.activate_window();
        view.downcast().unwrap()
    });
    let cx = VisualTestContext::from_window(window, cx).into_mut();
    (view.unwrap(), cx)
}

pub fn shown(view: &Entity<LibraryView>, cx: &mut VisualTestContext) -> Entity<PieceView> {
    view.read_with(cx, |v, _| v.shown().clone())
}

/// What the page says, and what the window is called.
pub fn page_and_name(view: &Entity<LibraryView>, cx: &mut VisualTestContext) -> (String, String) {
    cx.run_until_parked();
    let piece = shown(view, cx);
    (page(&piece, cx), cx.window_title().unwrap_or_default())
}

pub fn is_listed(name: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    cx.debug_bounds(name).is_some()
}

pub fn folder_with(pieces: &[(&str, &str)]) -> TempDir {
    let folder = TempDir::new().unwrap();
    for (name, text) in pieces {
        let path = folder.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    folder
}

#[gpui::test]
fn a_piece_is_shown_when_it_is_clicked(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "# 甲\n第一篇"), ("b.md", "# 乙\n第二篇")]);
    let (view, cx) = library(&folder, cx);
    assert_eq!(page_and_name(&view, cx), (String::new(), "Untitled".into()));
    press("乙", cx);
    assert_eq!(
        page_and_name(&view, cx),
        ("# 乙\n第二篇".into(), "b".into())
    );
    // The keys go to it.
    cx.simulate_input("好");
    assert_eq!(page_and_name(&view, cx).0, "好# 乙\n第二篇");
    press("甲", cx);
    assert_eq!(
        page_and_name(&view, cx),
        ("# 甲\n第一篇".into(), "a".into())
    );
}

#[gpui::test]
fn a_piece_left_for_another_is_saved_and_can_be_undone(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("b.md", "乙")]);
    let a = folder.path().join("a.md");
    let (view, cx) = library(&folder, cx);
    press("甲", cx);
    cx.simulate_input("我");
    // The input method goes on with the next page.
    compose(&shown(&view, cx), "de", cx);
    press("乙", cx);
    assert_eq!(on_disk(&a), "甲");
    wait(cx);
    assert_eq!(on_disk(&a), "我de甲");
    assert_eq!(on_disk(&folder.path().join("b.md")), "乙");
    view.update_in(cx, |v, window, cx| v.show_file(&a, window, cx));
    cx.dispatch_action(actions::Undo);
    assert_eq!(page_and_name(&view, cx).0, "我甲");
}

#[gpui::test]
fn a_new_piece_joins_the_list(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = library(&folder, cx);
    press("甲", cx);
    press("new_piece", cx);
    let empty = shown(&view, cx);
    // There is no need for a second one.
    press("new_piece", cx);
    assert!(shown(&view, cx) == empty);
    cx.simulate_input("新的一篇");
    wait(cx);
    assert_eq!(files(&folder), ["a.md", "新的一篇.md"]);
    assert_eq!(page_and_name(&view, cx).1, "新的一篇");
    // An empty one is gone when it is left.
    press("new_piece", cx);
    assert!(is_listed("新的一篇", cx));
    let empty = shown(&view, cx).downgrade();
    press("甲", cx);
    cx.run_until_parked();
    assert!(empty.upgrade().is_none());
    assert_eq!(files(&folder), ["a.md", "新的一篇.md"]);
}

/// The library in `folder`, with the folders and tags beside the list.
fn with_shelves<'a>(
    folder: &TempDir,
    cx: &'a mut TestAppContext,
) -> (Entity<LibraryView>, &'a mut VisualTestContext) {
    cx.update(|cx| settings::change(cx, |s| s.shelves = true));
    library(folder, cx)
}

#[gpui::test]
fn the_list_shows_one_folder_or_tag(cx: &mut TestAppContext) {
    let folder = folder_with(&[
        ("a.md", "甲\n\n#编程/AI"),
        ("文章/b.md", "乙\n\n#写作"),
        ("文章/年度总结/c.md", "丙"),
    ]);
    let (view, cx) = with_shelves(&folder, cx);
    let mut listed = |shelf| {
        press(shelf, cx);
        let there = ["甲", "乙", "丙"]
            .into_iter()
            .filter(|name| is_listed(name, cx));
        there.collect::<String>()
    };
    assert_eq!(listed("folder 文章"), "乙丙");
    assert_eq!(listed("folder 文章/年度总结"), "丙");
    assert_eq!(listed("tag 编程"), "甲");
    assert_eq!(listed("tag 写作"), "乙");
    assert_eq!(listed("everything"), "甲乙丙");
    // What is on the page stays there.
    press("甲", cx);
    press("tag 写作", cx);
    assert_eq!(page_and_name(&view, cx).1, "a");
    // A group can be shut, and all of them put away.
    press("tags", cx);
    assert!(!is_listed("tag 写作", cx) && is_listed("folder 文章", cx));
    press("hide_shelves", cx);
    assert!(!is_listed("folder 文章", cx) && !is_listed("甲", cx));
    press("show_shelves", cx);
    assert!(is_listed("folder 文章", cx));
}

#[gpui::test]
fn a_new_piece_goes_where_the_writer_is(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲\n\n#写作")]);
    fs::create_dir(folder.path().join("文章")).unwrap();
    let there = folder.path().join("文章");
    let names = || {
        let names = fs::read_dir(&there).unwrap().flatten();
        let mut names: Vec<_> = names
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    let (_view, cx) = with_shelves(&folder, cx);
    // Also the page that was empty before.
    press("folder 文章", cx);
    cx.simulate_input("一");
    wait(cx);
    assert_eq!(names(), ["一.md"]);
    press("new_piece", cx);
    cx.simulate_input("二");
    wait(cx);
    assert_eq!(names(), ["一.md", "二.md"]);
    assert!(is_listed("二", cx) && !is_listed("甲", cx));
    // It has no tag, but can still be seen.
    press("tag 写作", cx);
    press("new_piece", cx);
    cx.simulate_input("三");
    wait(cx);
    assert!(is_listed("三", cx) && is_listed("甲", cx));
    assert_eq!(files(&folder), ["a.md", "三.md", "文章"]);
}

/// An empty page goes along, also one that is empty again.
#[gpui::test]
fn an_empty_page_is_used_where_the_writer_is(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("文章/b.md", "乙")]);
    let (_view, cx) = with_shelves(&folder, cx);
    cx.simulate_input("一");
    press("folder 文章", cx);
    cx.dispatch_action(actions::Undo);
    press("new_piece", cx);
    cx.simulate_input("二");
    wait(cx);
    assert!(folder.path().join("文章/二.md").is_file());
}

#[gpui::test]
fn a_new_piece_stays_in_the_list_while_it_is_shown(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲\n\n#写作")]);
    let (_view, cx) = with_shelves(&folder, cx);
    press("tag 写作", cx);
    cx.simulate_input("一");
    wait(cx);
    assert!(is_listed("一", cx) && is_listed("甲", cx));
    // It never got the tag.
    press("甲", cx);
    assert!(!is_listed("一", cx));
}

/// The page of the first is still there, for its undo, and shows the same.
#[gpui::test]
fn a_new_piece_can_have_the_name_of_one_that_is_gone(cx: &mut TestAppContext) {
    let folder = folder_with(&[("b.md", "乙")]);
    let new = folder.path().join("题.md");
    let (view, cx) = library(&folder, cx);
    for text in ["旧", "新"] {
        let _ = fs::remove_file(&new);
        view.update_in(cx, |v, window, cx| v.show_new(window, cx));
        for text in ["题", text] {
            commit(&shown(&view, cx), text, cx);
            wait(cx);
        }
        cx.dispatch_action(actions::Undo);
        wait(cx);
        press("乙", cx);
    }
    press("题", cx);
    cx.dispatch_action(actions::Redo);
    assert_eq!(page_and_name(&view, cx), ("题新".into(), "题".into()));
}

#[gpui::test]
fn two_new_pieces_can_want_one_name(cx: &mut TestAppContext) {
    let folder = folder_with(&[]);
    let (view, cx) = library(&folder, cx);
    allow(folder.path(), false);
    for text in ["题\n\n一", "题\n\n二"] {
        view.update_in(cx, |v, window, cx| v.show_new(window, cx));
        commit(&shown(&view, cx), text, cx);
        wait(cx);
    }
    allow(folder.path(), true);
    // The first is saved, and the other has to look for another name.
    assert!(!cx.simulate_close());
    wait(cx);
    assert_eq!(on_disk(&folder.path().join("题.md")), "题\n\n一");
    assert_eq!(on_disk(&folder.path().join("题 2.md")), "题\n\n二");
    assert!(cx.simulate_close());
}

#[gpui::test]
fn everything_is_shown_when_a_shelf_is_gone(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("文章/b.md", "乙")]);
    let (view, cx) = with_shelves(&folder, cx);
    press("folder 文章", cx);
    press("new_piece", cx);
    fs::remove_dir_all(folder.path().join("文章")).unwrap();
    view.update(cx, |v, cx| v.look(cx));
    assert!(is_listed("甲", cx) && !is_listed("folder 文章", cx));
    cx.simulate_input("一");
    wait(cx);
    assert_eq!(files(&folder), ["a.md", "一.md"]);
}

#[gpui::test]
fn a_new_piece_waits_for_the_word_to_end(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    cx.update(windows::handle_commands);
    let (view, cx) = library(&folder, cx);
    press("甲", cx);
    compose(&shown(&view, cx), "ni", cx);
    cx.dispatch_action(ovid_app::New);
    wait(cx);
    assert_eq!(page_and_name(&view, cx).0, "ni甲");
    commit(&shown(&view, cx), "你", cx);
    cx.dispatch_action(ovid_app::New);
    wait(cx);
    assert_eq!(page_and_name(&view, cx).0, "");
    assert_eq!(on_disk(&folder.path().join("a.md")), "你甲");
}

#[gpui::test]
fn another_apps_change_is_shown_if_nothing_is_lost(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let a = folder.path().join("a.md");
    let (view, cx) = library(&folder, cx);
    press("甲", cx);
    fs::write(&a, "别处改的").unwrap();
    fs::write(folder.path().join("c.md"), "别处写的").unwrap();
    view.update(cx, |v, cx| v.look(cx));
    assert_eq!(page_and_name(&view, cx).0, "别处改的");
    assert!(is_listed("别处改的", cx) && is_listed("别处写的", cx));
    cx.simulate_input("我");
    fs::write(&a, "又改了一次").unwrap();
    view.update(cx, |v, cx| v.look(cx));
    assert_eq!(page_and_name(&view, cx).0, "我别处改的");
    wait(cx);
    assert_eq!(on_disk(&a), "又改了一次");
    assert!(shown(&view, cx).read_with(cx, |v, _| v.has_trouble()));
}

#[gpui::test]
fn another_apps_change_is_shown_once_nothing_is_lost(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = library(&folder, cx);
    press("甲", cx);
    cx.simulate_input("我");
    fs::write(folder.path().join("a.md"), "别处改的").unwrap();
    view.update(cx, |v, cx| v.look(cx));
    assert_eq!(page_and_name(&view, cx).0, "我甲");
    cx.dispatch_action(actions::Undo);
    assert_eq!(page_and_name(&view, cx).0, "别处改的");
}

#[gpui::test]
fn closing_shows_the_piece_that_needs_an_answer(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("b.md", "乙")]);
    let (a, b) = (folder.path().join("a.md"), folder.path().join("b.md"));
    let (view, cx) = library(&folder, cx);
    press("甲", cx);
    cx.simulate_input("我");
    fs::write(&a, "别处改的").unwrap();
    press("乙", cx);
    cx.simulate_input("你");
    assert!(!cx.simulate_close());
    assert_eq!(page_and_name(&view, cx).0, "我甲");
    assert_eq!(on_disk(&b), "你乙", "the others are saved");
    press("keep_mine", cx);
    cx.run_until_parked();
    assert!(cx.simulate_close());
    assert_eq!(on_disk(&a), "我甲");
}

#[gpui::test]
fn quitting_saves_every_piece(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("b.md", "乙")]);
    quit_key(cx);
    let (_view, cx) = library(&folder, cx);
    press("甲", cx);
    cx.simulate_input("我");
    press("乙", cx);
    cx.simulate_input("你");
    cx.simulate_keystrokes("cmd-q");
    assert_eq!(on_disk(&folder.path().join("a.md")), "我甲");
    assert_eq!(on_disk(&folder.path().join("b.md")), "你乙");
}

#[gpui::test]
fn the_piece_that_was_last_is_there_again(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("b.md", "乙")]);
    let (_view, app) = library(&folder, cx);
    press("乙", app);
    app.run_until_parked();
    let window = app.update(|window, _| window.window_handle());
    window
        .update(app, |_, window, _| window.remove_window())
        .unwrap();
    app.run_until_parked();
    let (view, app) = library(&folder, cx);
    assert_eq!(page_and_name(&view, app).0, "乙");
}

#[gpui::test]
fn what_a_crash_left_is_in_the_library(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let elsewhere = folder_with(&[("c.md", "丙")]);
    let journals = TempDir::new().unwrap();
    let there = [
        (None, "没有文件"),
        (Some(folder.path().join("a.md")), "我的甲"),
        (Some(elsewhere.path().join("c.md")), "我的丙"),
    ];
    for (path, text) in there {
        let known = path.as_deref().map(on_disk);
        let journal = Journal::new(journals.path());
        journal.keep(Some(journal::Unsaved {
            version: known.map(|t| ovid_library::file::Version::of(t.as_bytes()).0),
            file: path,
            text: ovid_text::Buffer::open(text.as_bytes()).unwrap().snapshot(),
        }));
        journal.finish();
    }
    let windows = start(Some(folder.path()), journals.path(), None, cx);
    assert_eq!(windows.len(), 2);
    cx.executor().advance_clock(Duration::from_millis(1100));
    cx.run_until_parked();
    assert_eq!(files(&folder), ["a.md", "没有文件.md"]);
    assert_eq!(on_disk(&folder.path().join("a.md")), "我的甲");
    assert_eq!(on_disk(&elsewhere.path().join("c.md")), "我的丙");
}

#[gpui::test]
fn a_second_ovid_takes_nothing_from_the_first(cx: &mut TestAppContext) {
    let folder = folder_with(&[]);
    let journals = TempDir::new().unwrap();
    let windows = start(Some(folder.path()), journals.path(), None, cx);
    let (view, cx) = enter(windows[0], cx);
    cx.simulate_input("写");
    shown(&view, cx).read_with(cx, |v, _| v.journal().finish());
    assert!(journal::take(journals.path()).unwrap().1.is_empty());
}

/// Choose `files` in the panel for it, and say how many windows there are then.
fn after_opening(files: &[&Path], cx: &mut TestAppContext) -> usize {
    let files = files.iter().map(|file| file.to_path_buf()).collect();
    cx.update(|cx| cx.dispatch_action(&ovid_app::Open));
    cx.run_until_parked();
    cx.simulate_path_prompt_response(|_| Some(files));
    cx.run_until_parked();
    cx.windows().len()
}

#[gpui::test]
fn a_file_has_one_window(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲"), ("b.md", "乙")]);
    let elsewhere = folder_with(&[("c.md", "丙")]);
    let c = elsewhere.path().join("c.md");
    cx.update(windows::handle_commands);
    // One from elsewhere comes without the library.
    let nowhere = Path::new("/nowhere");
    let windows = start(Some(folder.path()), nowhere, Some(c.clone()), cx);
    assert!(windows[0].downcast::<PieceView>().is_some());
    assert_eq!(windows.len(), 1);
    let (a, b) = (folder.path().join("a.md"), folder.path().join("b.md"));
    assert_eq!(after_opening(&[&c, &b, &a], cx), 2);
    fs::create_dir(folder.path().join("文章")).unwrap();
    assert_eq!(after_opening(&[&folder.path().join("文章/../a.md")], cx), 2);
    let library = cx.windows()[1];
    let (view, cx) = enter(library, cx);
    assert_eq!(page_and_name(&view, cx).0, "甲");
}

#[gpui::test]
fn a_file_with_its_own_window_keeps_it(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let a = folder.path().join("a.md");
    let windows = start(None, Path::new("/nowhere"), Some(a.clone()), cx);
    let to = folder.path().to_owned();
    cx.update(|cx| windows::use_folder(to, cx));
    cx.run_until_parked();
    let library = cx.windows()[1];
    let (view, app) = enter(library, cx);
    press("甲", app);
    assert_eq!(page_and_name(&view, app).0, "");
    assert_eq!(cx.update(|cx| cx.active_window()), Some(windows[0]));
}

/// Where a file system knows no difference.
#[gpui::test]
fn a_file_has_one_page_however_it_is_written(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let other = folder.path().join("A.md");
    if !other.exists() {
        return;
    }
    let (view, cx) = library(&folder, cx);
    press("甲", cx);
    cx.simulate_input("我");
    cx.update(|_, cx| cx.defer(|cx| windows::open(other, cx).detach()));
    assert_eq!(page_and_name(&view, cx).0, "我甲");
}

#[gpui::test]
fn the_first_start_asks_for_a_folder(cx: &mut TestAppContext) {
    let journals = TempDir::new().unwrap();
    let folder = folder_with(&[("a.md", "甲")]);
    let [window] = start(None, journals.path(), None, cx)[..] else {
        panic!("not one window");
    };
    assert!(window.downcast::<WelcomeView>().is_some());
    let app = VisualTestContext::from_window(window, cx).into_mut();
    press("folder", app);
    app.run_until_parked();
    let chosen = folder.path().to_owned();
    app.simulate_path_prompt_response(move |_| Some(vec![chosen]));
    app.run_until_parked();
    let (view, cx) = enter(window, cx);
    assert!(is_listed("甲", cx));
    let folder = folder.path();
    view.read_with(cx, |v, _| assert_eq!(v.folder(), folder));
    cx.update(|_, cx| assert_eq!(cx.global::<Settings>().folder.as_deref(), Some(folder)));
}

#[gpui::test]
fn a_missing_folder_is_asked_about(cx: &mut TestAppContext) {
    let journals = TempDir::new().unwrap();
    let gone = journals.path().join("写作");
    let windows = start(Some(&gone), journals.path(), None, cx);
    assert!(windows[0].downcast::<WelcomeView>().is_some());
    assert!(!gone.exists());
}

#[gpui::test]
fn another_folder_waits_for_an_answer(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let other = folder_with(&[("b.md", "乙")]);
    let (view, cx) = library(&folder, cx);
    press("甲", cx);
    cx.simulate_input("我");
    fs::write(folder.path().join("a.md"), "别处改的").unwrap();
    let to = other.path().to_owned();
    cx.update(|_, cx| windows::use_folder(to.clone(), cx));
    assert_eq!(page_and_name(&view, cx).0, "我甲");
    press("keep_mine", cx);
    cx.run_until_parked();
    cx.update(|_, cx| windows::use_folder(to, cx));
    assert!(is_listed("乙", cx) && !is_listed("我甲", cx));
    assert_eq!(on_disk(&folder.path().join("a.md")), "我甲");
}
