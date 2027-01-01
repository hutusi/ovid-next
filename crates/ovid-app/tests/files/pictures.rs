//! Pictures beside a piece, and on its page.

use super::library::{folder_with, library, shown};
use super::moving::{TRASH, answer, in_menu, is_there, start};
use super::replace::caret;
use super::*;
use gpui::{ClipboardEntry, ClipboardItem, ExternalPaths, FileDropEvent, Image, ImageFormat};
use image::ImageFormat::{Png, Tiff};
use std::io::Cursor;

fn draw(path: &Path, height: u32) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    image::GrayImage::new(100, height).save(path).unwrap();
}

/// The bytes of a picture that is this high.
fn bytes(height: u32, format: image::ImageFormat) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    let picture = image::GrayImage::new(100, height);
    picture.write_to(&mut bytes, format).unwrap();
    bytes.into_inner()
}

/// Paste a picture that is this high.
pub fn paste_picture(height: u32, cx: &mut VisualTestContext) {
    let bytes = bytes(height, Png);
    paste(Image::from_bytes(ImageFormat::Png, bytes), cx);
}

fn paste(picture: Image, cx: &mut VisualTestContext) {
    let entries = vec![ClipboardEntry::Image(picture)];
    cx.write_to_clipboard(ClipboardItem { entries });
    at_once(cx, vec![Box::new(actions::Paste)]);
}

#[gpui::test]
fn the_page_shows_the_pictures_beside_the_piece(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲\n\n![](images/一.png)\n\n乙")]);
    let (view, cx) = library(&folder, cx);
    press("甲", cx);
    let piece = shown(&view, cx);
    at_once(cx, vec![Box::new(actions::DocumentEnd)]);
    let below = |cx: &mut VisualTestContext| f32::from(caret(&piece, cx).top());
    let text = below(cx);
    // Another app makes the picture, and then another one of it.
    let picture = folder.path().join("images/一.png");
    draw(&picture, 100);
    view.update(cx, |v, cx| v.look(cx));
    let drawn = below(cx);
    assert!(drawn > text, "{drawn} {text}");
    draw(&picture, 150);
    view.update(cx, |v, cx| v.look(cx));
    assert_eq!(below(cx), drawn + 50.);
}

#[gpui::test]
fn a_pasted_picture_is_a_file_beside_the_piece(cx: &mut TestAppContext) {
    let folder = folder_with(&[("游记/山.md", "甲")]);
    let (view, cx) = library(&folder, cx);
    press("甲", cx);
    let piece = shown(&view, cx);
    at_once(cx, vec![Box::new(actions::DocumentEnd)]);
    paste_picture(1, cx);
    // What the writer goes on with is below it.
    cx.simulate_input("乙");
    let text = "甲\n\n![](images/山.png)\n\n乙";
    assert_eq!(page(&piece, cx), text);
    wait(cx);
    assert_eq!(on_disk(&folder.path().join("游记/山.md")), text);
    let images = folder.path().join("游记/images");
    assert_eq!(fs::read(images.join("山.png")).unwrap(), bytes(1, Png));

    // Some apps only give what no website shows.
    at_once(cx, vec![Box::new(actions::SelectAll)]);
    paste(Image::from_bytes(ImageFormat::Tiff, bytes(2, Tiff)), cx);
    assert_eq!(page(&piece, cx), "![](images/山-2.png)\n\n");
    let made = fs::read(images.join("山-2.png")).unwrap();
    assert_eq!(image::guess_format(&made).unwrap(), Png);

    // One step takes it off the page, and one brings it back.
    cx.dispatch_action(actions::Undo);
    assert_eq!(page(&piece, cx), text);
    cx.dispatch_action(actions::Redo);
    assert_eq!(page(&piece, cx), "![](images/山-2.png)\n\n");
    assert!(images.join("山-2.png").exists());
}

#[gpui::test]
fn a_picture_can_be_the_first_thing_in_a_piece(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = library(&folder, cx);
    press("new_piece", cx);
    paste_picture(1, cx);
    wait(cx);
    assert_eq!(files(&folder), ["Untitled.md", "a.md", "images"]);
    let piece = shown(&view, cx);
    assert_eq!(page(&piece, cx), "![](images/Untitled.png)\n\n");
}

#[gpui::test]
fn a_dropped_picture_goes_below_the_line_it_was_dropped_on(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲乙\n\n丙丁")]);
    let elsewhere = folder_with(&[("b.md", "别处")]);
    let picture = elsewhere.path().join("我的 照片.PNG");
    fs::write(&picture, bytes(1, Png)).unwrap();
    let (view, cx) = library(&folder, cx);
    press("甲乙", cx);
    let piece = shown(&view, cx);
    let position = caret(&piece, cx).center();
    at_once(cx, vec![Box::new(actions::DocumentEnd)]);
    let mut drop = |files: &[PathBuf]| {
        let paths = ExternalPaths(files.iter().cloned().collect());
        cx.simulate_event(FileDropEvent::Entered { position, paths });
        cx.simulate_event(FileDropEvent::Submit { position });
        page(&piece, cx)
    };
    // Only pictures are put on the page.
    let b = elsewhere.path().join("b.md");
    assert_eq!(drop(std::slice::from_ref(&b)), "甲乙\n\n丙丁");
    assert_eq!(
        drop(&[b, picture.clone()]),
        "甲乙\n\n![](images/我的-照片.PNG)\n\n\n\n丙丁"
    );
    assert!(picture.exists());
}

#[gpui::test]
fn a_picture_that_cannot_be_kept_is_not_on_the_page(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲")]);
    let (view, cx) = library(&folder, cx);
    press("甲", cx);
    allow(folder.path(), false);
    paste_picture(1, cx);
    allow(folder.path(), true);
    let piece = shown(&view, cx);
    assert_eq!(page(&piece, cx), "甲");
    assert!(piece.read_with(cx, |p, _| p.has_trouble()));
    // It was only about the picture.
    cx.simulate_input("我");
    wait(cx);
    assert_eq!(on_disk(&folder.path().join("a.md")), "我甲");
    assert!(!piece.read_with(cx, |p, _| p.has_trouble()));
}

#[gpui::test]
fn pictures_go_along_to_another_folder_and_back(cx: &mut TestAppContext) {
    let text = "甲\n\n![](images/一.png)\n\n![](images/二.png)\n\n字";
    let folder = folder_with(&[("a.md", text), ("b.md", "乙\n\n![](./images/二.png)")]);
    let at = |name: &str| folder.path().join(name);
    draw(&at("images/一.png"), 100);
    draw(&at("images/二.png"), 50);
    let (view, cx) = start(&folder, cx);
    press("甲", cx);
    let piece = shown(&view, cx);
    at_once(cx, vec![Box::new(actions::DocumentEnd)]);
    let before = caret(&piece, cx);
    in_menu("甲", "move", cx);
    answer("随笔", cx);
    assert!(at("随笔/a.md").exists() && !at("images/一.png").exists());
    for picture in ["随笔/images/一.png", "随笔/images/二.png", "images/二.png"] {
        assert!(at(picture).exists(), "{picture}");
    }
    assert_eq!(page(&piece, cx), text);
    // It looks as it did.
    assert_eq!(caret(&piece, cx), before);
    press("undo", cx);
    assert!(at("a.md").exists() && at("images/一.png").exists());
    // The other one was in both folders by then, and nothing says why.
    assert_eq!(fs::read_dir(at("随笔/images")).unwrap().count(), 1);
    assert_eq!(caret(&piece, cx), before);
}

#[gpui::test]
fn a_piece_stays_if_its_picture_is_another_one_there(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲\n\n![](images/一.png)"), ("随笔/b.md", "乙")]);
    draw(&folder.path().join("images/一.png"), 100);
    draw(&folder.path().join("随笔/images/一.png"), 50);
    let (_, cx) = start(&folder, cx);
    in_menu("甲", "move", cx);
    answer("随笔", cx);
    assert!(is_there("notice", cx) && !is_there("undo", cx));
    assert_eq!(files(&folder), ["a.md", "images", "随笔"]);
}

#[gpui::test]
fn only_pictures_go_along(cx: &mut TestAppContext) {
    let text = "\u{feff}---\ntitle: README.txt\ncover: 封面.png\n---\n\n甲";
    let folder = folder_with(&[("a.md", text), ("README.txt", "读我")]);
    draw(&folder.path().join("封面.png"), 10);
    let (_, cx) = start(&folder, cx);
    in_menu("README.txt", "move", cx);
    answer("随笔", cx);
    assert_eq!(files(&folder), ["README.txt", "随笔"]);
    assert!(folder.path().join("随笔/封面.png").exists());
}

#[gpui::test]
fn a_picture_stays_for_a_page_that_is_not_saved_yet(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲\n\n![](images/一.png)"), ("b.md", "乙")]);
    let picture = folder.path().join("images/一.png");
    draw(&picture, 10);
    let (view, cx) = start(&folder, cx);
    press("乙", cx);
    let b = shown(&view, cx);
    let editor = b.read_with(cx, |v, _| v.editor().clone());
    editor.update(cx, |e, cx| e.put_pictures(&["images/一.png".into()], cx));
    in_menu("甲", "move", cx);
    answer("随笔", cx);
    assert!(folder.path().join("随笔/images/一.png").exists());
    assert!(picture.exists());
}

#[gpui::test]
fn what_else_is_in_the_trash_stays_there(cx: &mut TestAppContext) {
    let folder = folder_with(&[("a.md", "甲\n\n![](一.png) ![](二.png)")]);
    let trash = folder.path().join(TRASH);
    fs::create_dir(&trash).unwrap();
    draw(&folder.path().join("一.png"), 10);
    draw(&trash.join("一.png"), 20);
    draw(&trash.join("二.png"), 30);
    let (_, cx) = start(&folder, cx);
    in_menu("甲", "trash", cx);
    assert_eq!(fs::read_dir(&trash).unwrap().count(), 3);
    press("undo", cx);
    assert_eq!(files(&folder), [TRASH, "a.md", "一.png"]);
    assert_eq!(fs::read_dir(&trash).unwrap().count(), 2);
}
