//! Draw the app without a window on screen, and save what it looks like:
//! `cargo run -p ovid-app --example shots -- <folder>`.

use anyhow::Context as _;
use gpui::{
    AppContext as _, EntityInputHandler as _, Focusable as _, HeadlessAppContext, px, size,
};
use ovid_app::fonts;
use ovid_app::piece::PieceView;
use ovid_app::settings;
use ovid_app::theme::Appearance;
use ovid_editor::actions;
use ovid_text::journal::Journal;
use std::path::PathBuf;
use std::sync::Arc;

fn main() -> anyhow::Result<()> {
    let folder = std::env::args_os().nth(1).filter(|f| !f.is_empty());
    let folder = PathBuf::from(folder.context("say which folder to save the pictures in")?);
    std::fs::create_dir_all(&folder)?;
    let samples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples");
    let text_system = gpui_platform::current_platform(true).text_system();
    let state = |name: &str| match name {
        "composing" => ("所以我更愿意", "xian xie"),
        "selected" => ("它还不知道", ""),
        _ => ("", ""),
    };
    for (name, sample, appearance, wide) in [
        ("composing", "写给自己看.md", Appearance::Light, 960.),
        ("selected", "写给自己看.md", Appearance::Dark, 960.),
        ("light", "写给自己看.md", Appearance::Light, 960.),
        ("dark", "写给自己看.md", Appearance::Dark, 960.),
        ("rich", "一切.md", Appearance::Light, 960.),
        ("rich-dark", "一切.md", Appearance::Dark, 960.),
        ("narrow", "写给自己看.md", Appearance::Light, 460.),
        (
            "english",
            "The Pragmatic Writer.md",
            Appearance::Light,
            960.,
        ),
    ] {
        let mut cx = HeadlessAppContext::with_platform(
            text_system.clone(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_platform::current_headless_renderer,
        );
        cx.update(|cx| {
            gpui_kit::init(cx);
            fonts::load(cx);
            settings::change(cx, |s| s.appearance = appearance);
        });
        let path = samples.join(sample);
        let journal = Journal::new(&folder.join("nowhere"));
        let window = cx.open_window(size(px(wide), px(900.)), |window, cx| {
            let view = cx.new(|cx| PieceView::new(Some(path), None, journal, window, cx));
            let focus = view.read(cx).editor().focus_handle(cx);
            window.focus(&focus, cx);
            window.activate_window();
            view
        })?;
        cx.update_window(window.into(), |view, window, cx| -> anyhow::Result<()> {
            let view = view
                .downcast::<PieceView>()
                .map_err(|_| anyhow::anyhow!("not a piece’s window"))?;
            view.update(cx, |view, cx| {
                let (after, typed) = state(name);
                view.editor().update(cx, |e, cx| {
                    let at = e.text().find(after).map_or(0, |i| i + after.len());
                    e.place_caret(at, cx);
                    if !typed.is_empty() {
                        e.replace_and_mark_text_in_range(None, typed, None, window, cx);
                    }
                });
            });
            Ok(())
        })??;
        if name == "selected" {
            cx.update_window(window.into(), |_, window, cx| {
                for _ in 0..3 {
                    window.dispatch_action(Box::new(actions::SelectDown), cx);
                }
            })?;
        }
        cx.run_until_parked();
        let image = cx.capture_screenshot(window.into())?;
        image.save(folder.join(format!("{name}.png")))?;
    }
    Ok(())
}
