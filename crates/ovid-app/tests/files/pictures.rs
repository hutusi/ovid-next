//! Pictures beside a piece, and on its page.

use super::library::{folder_with, library, shown};
use super::replace::caret;
use super::*;

fn draw(path: &Path, height: u32) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    image::GrayImage::new(100, height).save(path).unwrap();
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
