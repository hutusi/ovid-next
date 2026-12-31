//! Earlier versions: what is kept, and where it goes.

use super::library::{folder_with, shown};
use super::moving::{TRASH, in_menu, start};
use super::*;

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
