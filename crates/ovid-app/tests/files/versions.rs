//! Earlier versions: what is kept, and where it goes.

use super::library::{folder_with, shown};
use super::moving::{TRASH, in_menu, start};
use super::*;
use gpui::{point, px, size};
use ovid_app::{EarlierVersions, FindInPiece, New, windows};

/// What the versions of `piece` say, the newest first.
pub fn said(versions: &Versions, piece: &Path) -> Vec<String> {
    let all = versions.of(piece);
    all.iter().map(|version| on_disk(&version.file)).collect()
}

#[gpui::test]
fn a_save_keeps_what_it_replaces(cx: &mut TestAppContext) {
    let (folder, path) = piece("昨天写的");
    let versions = keep_versions(&folder.path().join("versions"), cx);
    let (view, cx) = open(&path, cx);
    write_at(&view, 0, "我", cx);
    wait(cx);
    assert_eq!(said(&versions, &path), ["昨天写的"]);
    // Only one for a stretch of writing.
    write_at(&view, 0, "是", cx);
    wait(cx);
    assert_eq!(said(&versions, &path), ["昨天写的"]);
}

#[gpui::test]
fn the_one_that_isnt_picked_is_kept(cx: &mut TestAppContext) {
    for (answer, kept) in [("keep_mine", "别处写的"), ("use_other", "我又原文")] {
        let (folder, path) = piece("原文");
        let versions = keep_versions(&folder.path().join("versions"), cx);
        let (view, cx) = open(&path, cx);
        write_at(&view, 0, "又", cx);
        wait(cx);
        write_at(&view, 0, "我", cx);
        fs::write(&path, "别处写的").unwrap();
        wait(cx);
        press(answer, cx);
        // However short a time after the last one.
        assert_eq!(said(&versions, &path), [kept, "原文"]);
    }
}

#[gpui::test]
fn a_new_piece_takes_its_versions_along_to_its_name(cx: &mut TestAppContext) {
    let folder = TempDir::new().unwrap();
    let versions = keep_versions(&folder.path().join("versions"), cx);
    let (view, cx) = open_new(&folder, cx);
    for text in ["雨", "天", "里"] {
        let end = page(&view, cx).len();
        write_at(&view, end, text, cx);
        wait(cx);
    }
    assert_eq!(files(&folder), ["versions", "雨天里.md"]);
    assert_eq!(said(&versions, &folder.path().join("雨天里.md")), ["雨"]);
}

#[gpui::test]
fn versions_go_where_the_writer_puts_the_piece(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "# 甲"), ("b.md", "# 乙")]);
    let kept = TempDir::new().unwrap();
    let versions = keep_versions(kept.path(), cx);
    let at = |name: &str| folder.path().join(name);
    // One that isn't open.
    let (when, text) = (std::time::SystemTime::now(), "以前的乙");
    versions.keep(&at("b.md"), text.as_bytes(), when).unwrap();
    let (view, cx) = start(&folder, cx);
    press("甲", cx);
    write_at(&shown(&view, cx), 0, "我", cx);
    wait(cx);

    cx.simulate_keystrokes("f2");
    cx.simulate_input("c");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(said(&versions, &at("a.md")), [""; 0]);
    assert_eq!(said(&versions, &at("c.md")), ["# 甲"]);

    in_menu("乙", "trash", cx);
    assert_eq!(said(&versions, &at("b.md")), [""; 0]);
    assert_eq!(said(&versions, &at(TRASH).join("b.md")), [text]);
    press("undo", cx);
    assert_eq!(said(&versions, &at("b.md")), [text]);
}

/// Earlier versions of `piece`, the first the oldest.
fn earlier(piece: &Path, texts: &[&str], cx: &mut TestAppContext) -> (TempDir, Versions) {
    let folder = TempDir::new().unwrap();
    let versions = keep_versions(folder.path(), cx);
    let first = std::time::SystemTime::now() - Duration::from_hours(100);
    for (n, text) in (0..).zip(texts) {
        let when = first + Duration::from_hours(n);
        versions.keep(piece, text.as_bytes(), when).unwrap();
    }
    (folder, versions)
}

fn looks_back(view: &Entity<PieceView>, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    view.read_with(cx, |v, _| v.shows_versions())
}

#[gpui::test]
fn one_can_go_back_to_what_a_piece_said(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "今天的"), ("b.md", "另一篇")]);
    let path = folder.path().join("a.md");
    let (_kept, versions) = earlier(&path, &["最早的", "昨天的"], cx);
    let (view, cx) = start(&folder, cx);
    // It isn't open yet.
    press("另一篇", cx);
    in_menu("今天的", "versions", cx);
    let piece = shown(&view, cx);
    assert!(looks_back(&piece, cx));
    // The newest is chosen, and there is nothing to go back to in what is there now.
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert!(cx.debug_bounds("go_back").is_none());
    cx.simulate_keystrokes("down down down");
    press("go_back", cx);
    assert!(!looks_back(&piece, cx));
    assert_eq!(page(&piece, cx), "最早的");
    wait(cx);
    assert_eq!(on_disk(&path), "最早的");
    // What it said is among them now, and one undo away.
    assert_eq!(said(&versions, &path), ["今天的", "昨天的", "最早的"]);
    cx.dispatch_action(actions::Undo);
    wait(cx);
    assert_eq!(on_disk(&path), "今天的");
}

/// The keys would go to a page that nobody sees.
#[gpui::test]
fn nothing_is_written_while_looking_back(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "今天的")]);
    let path = folder.path().join("a.md");
    let _kept = earlier(&path, &["昨天的"], cx);
    let (view, cx) = start(&folder, cx);
    press("今天的", cx);
    let piece = shown(&view, cx);
    cx.simulate_input("我");
    cx.dispatch_action(EarlierVersions);
    for place in ["version 1", "version 0"] {
        press(place, cx);
        cx.simulate_input("字");
        cx.simulate_keystrokes("backspace cmd-z cmd-x");
    }
    assert!(looks_back(&piece, cx));
    // What was written just before is saved.
    assert_eq!(on_disk(&path), "我今天的");
    cx.simulate_keystrokes("escape");
    assert!(!looks_back(&piece, cx));
    cx.simulate_input("是");
    assert_eq!(page(&piece, cx), "我是今天的");
}

#[gpui::test]
fn the_page_comes_back_when_it_is_needed(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "今天的")]);
    let path = folder.path().join("a.md");
    let _kept = earlier(&path, &["昨天的"], cx);
    let (view, cx) = start(&folder, cx);
    press("今天的", cx);
    let piece = shown(&view, cx);
    // For another piece.
    cx.dispatch_action(EarlierVersions);
    cx.dispatch_action(New);
    assert!(!looks_back(&piece, cx));
    cx.simulate_input("新的");
    assert_eq!(page(&shown(&view, cx), cx), "新的");
    // An empty one has none.
    cx.dispatch_action(New);
    cx.dispatch_action(EarlierVersions);
    assert!(!looks_back(&shown(&view, cx), cx));
    // For a question.
    press("今天的", cx);
    let piece = shown(&view, cx);
    cx.simulate_input("我");
    fs::write(&path, "别处写的").unwrap();
    cx.dispatch_action(EarlierVersions);
    assert!(looks_back(&piece, cx));
    assert!(!cx.simulate_close());
    press("keep_mine", cx);
    assert_eq!(on_disk(&path), "我今天的");
}

#[gpui::test]
fn a_piece_in_its_own_window_has_versions_too(cx: &mut TestAppContext) {
    let (_folder, path) = piece("今天的");
    let _kept = earlier(&path, &["昨天的"], cx);
    let (view, cx) = open(&path, cx);
    cx.update(|_, cx| {
        gpui_kit::init(cx);
        windows::handle_commands(cx);
    });
    cx.update(|window, _| window.activate_window());
    cx.dispatch_action(EarlierVersions);
    assert!(looks_back(&view, cx));
    press("back", cx);
    assert!(!looks_back(&view, cx));
    // Words are found on the page, not in what is shown instead of it.
    let finds = |cx: &mut VisualTestContext| view.read_with(cx, |v, _| v.finding().is_some());
    cx.dispatch_action(EarlierVersions);
    cx.dispatch_action(FindInPiece);
    assert!(!looks_back(&view, cx) && finds(cx));
    cx.dispatch_action(EarlierVersions);
    assert!(looks_back(&view, cx) && !finds(cx));
    press("go_back", cx);
    assert_eq!(page(&view, cx), "昨天的");
    assert!(may_close(&view, cx));
    assert_eq!(on_disk(&path), "昨天的");
}

/// They are somewhere else then.
#[gpui::test]
fn a_piece_that_moves_leaves_its_versions(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "今天的")]);
    let _kept = earlier(&folder.path().join("a.md"), &["最早的", "昨天的"], cx);
    let (view, cx) = start(&folder, cx);
    press("今天的", cx);
    cx.simulate_keystrokes("f2");
    cx.simulate_input("b");
    cx.simulate_keystrokes("enter");
    cx.dispatch_action(EarlierVersions);
    let piece = shown(&view, cx);
    assert!(looks_back(&piece, cx));
    press("undo", cx);
    assert!(!looks_back(&piece, cx));
    cx.dispatch_action(EarlierVersions);
    press("version 2", cx);
    press("go_back", cx);
    assert_eq!(page(&piece, cx), "最早的");
}

/// In a narrow window there is no list that could be clicked instead.
#[gpui::test]
fn the_keys_choose_a_version_after_a_click_on_the_text(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "今天的")]);
    let texts = ["最早的", "前天的", "昨天的"];
    let _kept = earlier(&folder.path().join("a.md"), &texts, cx);
    let (view, cx) = start(&folder, cx);
    press("今天的", cx);
    let piece = shown(&view, cx);
    cx.simulate_resize(size(px(550.), px(600.)));
    let step = |keys: &[&str], cx: &mut VisualTestContext| {
        cx.dispatch_action(EarlierVersions);
        cx.run_until_parked();
        cx.simulate_click(point(px(275.), px(300.)), Default::default());
        for key in keys {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
        }
    };
    step(&["down", "escape"], cx);
    assert!(!looks_back(&piece, cx));
    step(&["down", "down", "down", "up"], cx);
    press("go_back", cx);
    assert_eq!(page(&piece, cx), "前天的");
}

/// The page is unsaved from then on, so a crash must not cost it either.
#[gpui::test]
fn going_back_to_the_same_words_survives_a_crash(cx: &mut TestAppContext) {
    let (_folder, path) = piece("今天的");
    let journals = TempDir::new().unwrap();
    let _kept = earlier(&path, &["今天的"], cx);
    let mut app = cx.clone();
    let (view, cx) = open_with(Some(&path), None, Journal::new(journals.path()), cx);
    view.update_in(cx, PieceView::show_versions);
    press("go_back", cx);
    fs::write(&path, "别处写的").unwrap();
    view.read_with(cx, |v, _| v.journal().finish());
    cx.update(|window, _| window.remove_window());
    drop(view);
    let left = open_left(journals.path(), None, &mut app);
    let (view, cx, _) = left.expect("nothing was left behind");
    assert_eq!(page(&view, cx), "今天的");
}
