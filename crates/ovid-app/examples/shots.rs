//! Draw the app without a window on screen, and save what it looks like:
//! `cargo run -p ovid-app --example shots -- <folder> [names]`.

use anyhow::Context as _;
use gpui::{
    AnyWindowHandle, AppContext as _, EntityInputHandler as _, Focusable as _, HeadlessAppContext,
    MouseButton, MouseDownEvent, PlatformInput, WindowHandle, point, px, size,
};
use ovid_app::library::LibraryView;
use ovid_app::piece::PieceView;
use ovid_app::settings;
use ovid_app::theme::Appearance::{self, Dark, Light};
use ovid_app::trash::Trash;
use ovid_app::versions::Store;
use ovid_app::welcome::WelcomeView;
use ovid_app::{fonts, speak};
use ovid_editor::actions;
use ovid_library::shelf::Shelf;
use ovid_library::versions::Versions;
use ovid_text::journal::Journal;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

const OURS: &str = "写给自己看.md";
const ENGLISH: &str = "The Pragmatic Writer.md";
const PICTURES: &str = "远山.md";

fn main() -> anyhow::Result<()> {
    let folder = std::env::args_os().nth(1).filter(|f| !f.is_empty());
    let folder = PathBuf::from(folder.context("say which folder to save the pictures in")?);
    std::fs::create_dir_all(&folder)?;
    let library = tempfile::tempdir()?;
    let pictures = Pictures {
        samples: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples"),
        library: a_library(library.path())?,
        folder,
        names: std::env::args().skip(2).collect(),
    };
    for (name, sample, appearance, wide) in [
        ("light", OURS, Light, 960.),
        ("dark", OURS, Dark, 960.),
        ("rich", "一切.md", Light, 960.),
        ("rich-dark", "一切.md", Dark, 960.),
        ("narrow", OURS, Light, 460.),
        ("english", ENGLISH, Light, 960.),
        ("pictures", PICTURES, Light, 960.),
        ("pictures-dark", PICTURES, Dark, 960.),
    ] {
        if !pictures.wants(name) {
            continue;
        }
        pictures.piece(name, sample, appearance, wide)?;
    }
    if pictures.wants("composing") {
        pictures.composing()?;
    }
    if pictures.wants("selected") {
        pictures.selected()?;
    }
    if pictures.wants("picture-lit") {
        pictures.picture_lit()?;
    }
    for (name, words, appearance, language, wide) in [
        ("format", "先写下来", Light, "en", 960.),
        ("format-dark", "一个想法刚出现的时候", Dark, "zh-CN", 960.),
        ("format-narrow", "再换回来", Light, "en", 460.),
    ] {
        if !pictures.wants(name) {
            continue;
        }
        pictures.format(name, words, appearance, language, wide)?;
    }
    for (name, dim, appearance, language, wide) in [
        ("focus", true, Light, "en", 1280.),
        ("focus-dark", true, Dark, "zh-CN", 1280.),
        ("focus-lit", false, Light, "en", 1280.),
        ("focus-narrow", true, Light, "en", 460.),
    ] {
        if !pictures.wants(name) {
            continue;
        }
        pictures.focus(name, dim, appearance, language, wide)?;
    }
    let tag = Shelf::Tag("写作".into());
    for (name, appearance, language, wide, shelf) in [
        ("library", Light, "en", 1280., Some(Shelf::Everything)),
        ("library-dark", Dark, "zh-CN", 1280., Some(tag)),
        ("library-list", Light, "en", 1280., None),
        ("library-narrow", Light, "en", 700., None),
    ] {
        if !pictures.wants(name) {
            continue;
        }
        pictures.library(name, appearance, language, wide, shelf)?;
    }
    for (name, words, appearance, language, wide) in [
        ("find", "写", Light, "en", 1280.),
        ("find-dark", "ov", Dark, "zh-CN", 1280.),
        ("find-recent", "", Light, "en", 1280.),
        ("find-narrow", "write", Light, "en", 560.),
    ] {
        if !pictures.wants(name) {
            continue;
        }
        pictures.find(name, words, appearance, language, wide)?;
    }
    for (name, piece, words, appearance, language, wide) in [
        ("replace", OURS, "写", Light, "en", 1280.),
        ("replace-dark", OURS, "写", Dark, "zh-CN", 960.),
        ("replace-narrow", OURS, "写作", Light, "en", 420.),
        ("replace-none", OURS, "没有", Light, "en", 960.),
        ("replace-code", "一切.md", "test", Light, "en", 960.),
    ] {
        if !pictures.wants(name) {
            continue;
        }
        pictures.replace(name, piece, words, appearance, language, wide)?;
    }
    for (name, appearance, language, wide) in [
        ("versions", Light, "en", 1280.),
        ("versions-dark", Dark, "zh-CN", 1280.),
        ("versions-narrow", Light, "en", 560.),
    ] {
        if !pictures.wants(name) {
            continue;
        }
        pictures.versions(name, appearance, language, wide)?;
    }
    for (name, appearance, language, wide) in [
        ("welcome", Light, "en", 1280.),
        ("welcome-dark", Dark, "zh-CN", 1280.),
        ("welcome-narrow", Light, "en", 560.),
    ] {
        if !pictures.wants(name) {
            continue;
        }
        pictures.welcome(name, appearance, language, wide)?;
    }
    for (name, appearance, language) in [
        ("menu", Light, "en"),
        ("menu-dark", Dark, "zh-CN"),
        ("rename", Light, "en"),
        ("folder", Light, "en"),
        ("folder-dark", Dark, "zh-CN"),
        ("moved", Light, "en"),
        ("trashed", Dark, "zh-CN"),
    ] {
        if !pictures.wants(name) {
            continue;
        }
        pictures.moving(name, appearance, language)?;
    }
    Ok(())
}

/// A folder with some pieces in it, from today to years ago.
fn a_library(folder: &Path) -> anyhow::Result<PathBuf> {
    let samples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples");
    let library = folder.join("Writing");
    std::fs::create_dir_all(&library)?;
    for name in [OURS, ENGLISH, "一切.md"] {
        std::fs::copy(samples.join(name), library.join(name))?;
    }
    let short = [
        (
            "随笔/雨天.md",
            "# 雨天\n\n雨下了一整天。楼下的猫躲在车底，看人来人往。\n\n#写作/随笔",
        ),
        (
            "没有标题.md",
            "先记下来：下周把书架整理好，把不看的书送人。",
        ),
        ("文章/年度总结/年度总结.md", "# 年度总结\n\n#独立网络"),
    ];
    for (name, text) in short {
        if let Some(folder) = library.join(name).parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(library.join(name), text)?;
    }
    let names = [
        OURS,
        "随笔/雨天.md",
        ENGLISH,
        "没有标题.md",
        "一切.md",
        "文章/年度总结/年度总结.md",
    ];
    for (name, days) in names.into_iter().zip([0, 0, 3, 20, 120, 800]) {
        let file = std::fs::File::options()
            .write(true)
            .open(library.join(name))?;
        // Those of the same day are told apart by their names.
        file.set_modified(SystemTime::now() - Duration::from_hours(24 * days))?;
    }
    Ok(library)
}

struct Pictures {
    samples: PathBuf,
    library: PathBuf,
    folder: PathBuf,
    /// Those to draw, or all of them.
    names: Vec<String>,
}

impl Pictures {
    fn wants(&self, name: &str) -> bool {
        self.names.is_empty() || self.names.iter().any(|n| n == name)
    }

    fn start(appearance: Appearance, language: &str) -> HeadlessAppContext {
        let mut cx = HeadlessAppContext::with_platform(
            gpui_platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_platform::current_headless_renderer,
        );
        speak(language);
        cx.update(|cx| {
            gpui_kit::init(cx);
            fonts::load(cx);
            cx.set_global(Store(Versions::new("/nowhere".into())));
            settings::change(cx, |s| s.appearance = appearance);
        });
        cx
    }

    fn save(
        &self,
        name: &str,
        window: AnyWindowHandle,
        cx: &mut HeadlessAppContext,
    ) -> anyhow::Result<()> {
        cx.run_until_parked();
        let image = cx.capture_screenshot(window)?;
        image.save(self.folder.join(format!("{name}.png")))?;
        Ok(())
    }

    fn open(
        &self,
        sample: &str,
        wide: f32,
        cx: &mut HeadlessAppContext,
    ) -> anyhow::Result<AnyWindowHandle> {
        let path = self.samples.join(sample);
        let journal = Journal::new(&self.folder.join("nowhere"));
        let window = cx.open_window(size(px(wide), px(900.)), |window, cx| {
            let view = cx.new(|cx| PieceView::new(Some(path), None, journal, window, cx));
            let focus = view.read(cx).editor().focus_handle(cx);
            window.focus(&focus, cx);
            window.activate_window();
            view
        })?;
        Ok(window.into())
    }

    fn piece(
        &self,
        name: &str,
        sample: &str,
        appearance: Appearance,
        wide: f32,
    ) -> anyhow::Result<()> {
        let mut cx = Self::start(appearance, "en");
        let window = self.open(sample, wide, &mut cx)?;
        self.save(name, window, &mut cx)
    }

    /// In the middle of a word.
    fn composing(&self) -> anyhow::Result<()> {
        let mut cx = Self::start(Light, "en");
        let window = self.open(OURS, 960., &mut cx)?;
        type_after("所以我更愿意", "xian xie", window, &mut cx)?;
        self.save("composing", window, &mut cx)
    }

    fn selected(&self) -> anyhow::Result<()> {
        let mut cx = Self::start(Dark, "en");
        let window = self.open(OURS, 960., &mut cx)?;
        type_after("它还不知道", "", window, &mut cx)?;
        cx.update_window(window, |_, window, cx| {
            for _ in 0..3 {
                window.dispatch_action(Box::new(actions::SelectDown), cx);
            }
        })?;
        self.save("selected", window, &mut cx)
    }

    /// The caret is on the line of a picture, and in Focus.
    fn picture_lit(&self) -> anyhow::Result<()> {
        let mut cx = Self::start(Light, "en");
        let window = self.open(PICTURES, 960., &mut cx)?;
        type_after("![远", "", window, &mut cx)?;
        self.save("picture-lit", window, &mut cx)
    }

    fn focus(
        &self,
        name: &str,
        dim: bool,
        appearance: Appearance,
        language: &str,
        wide: f32,
    ) -> anyhow::Result<()> {
        let mut cx = Self::start(appearance, language);
        cx.update(|cx| settings::change(cx, |s| (s.focus, s.dim) = (true, dim)));
        self.with_words(name, "先写下来", wide, &mut cx)
    }

    fn format(
        &self,
        name: &str,
        words: &str,
        appearance: Appearance,
        language: &str,
        wide: f32,
    ) -> anyhow::Result<()> {
        self.with_words(name, words, wide, &mut Self::start(appearance, language))
    }

    /// The library, with these words selected.
    fn with_words(
        &self,
        name: &str,
        words: &str,
        wide: f32,
        cx: &mut HeadlessAppContext,
    ) -> anyhow::Result<()> {
        let window = self.open_library(&self.library, wide, cx)?;
        window.update(cx, |view, window, cx| {
            view.focus(window, cx);
            let editor = view.shown().read(cx).editor().clone();
            editor.update(cx, |e, cx| {
                let at = e.text().find(words).unwrap_or_default();
                e.select_range(at..at + words.len(), cx);
            });
        })?;
        self.save(name, window.into(), cx)
    }

    fn library(
        &self,
        name: &str,
        appearance: Appearance,
        language: &str,
        wide: f32,
        shelf: Option<Shelf>,
    ) -> anyhow::Result<()> {
        let mut cx = Self::start(appearance, language);
        cx.update(|cx| settings::change(cx, |s| s.shelves = shelf.is_some()));
        let window = self.open_library(&self.library, wide, &mut cx)?;
        if let Some(shelf) = shelf {
            window.update(&mut cx, |view, _, cx| view.choose(shelf, cx))?;
        }
        self.save(name, window.into(), &mut cx)
    }

    fn open_library(
        &self,
        library: &Path,
        wide: f32,
        cx: &mut HeadlessAppContext,
    ) -> anyhow::Result<WindowHandle<LibraryView>> {
        let (folder, shown) = (library.to_owned(), library.join(OURS));
        let journals = self.folder.join("nowhere");
        let window = cx.open_window(size(px(wide), px(832.)), |window, cx| {
            window.activate_window();
            cx.new(|cx| LibraryView::new(folder, Some(shown), vec![], journals, window, cx))
        })?;
        cx.run_until_parked();
        Ok(window)
    }

    fn find(
        &self,
        name: &str,
        words: &str,
        appearance: Appearance,
        language: &str,
        wide: f32,
    ) -> anyhow::Result<()> {
        let mut cx = Self::start(appearance, language);
        cx.update(ovid_app::bind_keys);
        let window = self.open_library(&self.library, wide, &mut cx)?;
        window.update(&mut cx, |view, window, cx| {
            view.find(window, cx);
            let field = view.finding().map(|find| find.read(cx).field().clone());
            if let Some(field) = field {
                field.update(cx, |f, cx| {
                    f.replace_text_in_range(None, words, window, cx);
                });
            }
        })?;
        self.save(name, window.into(), &mut cx)
    }

    /// What a piece said before, from an hour ago to last year.
    /// The panel that finds words in a piece, at the second place they are.
    fn replace(
        &self,
        name: &str,
        piece: &str,
        words: &str,
        appearance: Appearance,
        language: &str,
        wide: f32,
    ) -> anyhow::Result<()> {
        let mut cx = Self::start(appearance, language);
        let window = self.open_library(&self.library, wide, &mut cx)?;
        window.update(&mut cx, |view, window, cx| {
            view.show_file(&self.library.join(piece), window, cx);
            view.shown().clone().update(cx, |piece, cx| {
                piece.find(window, cx);
                let panel = piece
                    .finding()
                    .map(|panel| panel.read(cx).fields()[0].clone());
                if let Some(field) = panel {
                    field.update(cx, |field, cx| {
                        field.set_value(words.to_owned(), window, cx)
                    });
                }
            });
        })?;
        cx.run_until_parked();
        window.update(&mut cx, |view, window, cx| {
            let piece = view.shown().clone();
            piece.update(cx, |piece, cx| piece.find_next(window, cx));
        })?;
        self.save(name, window.into(), &mut cx)
    }

    fn versions(
        &self,
        name: &str,
        appearance: Appearance,
        language: &str,
        wide: f32,
    ) -> anyhow::Result<()> {
        let mut cx = Self::start(appearance, language);
        let kept = tempfile::tempdir()?;
        let versions = Versions::new(kept.path().to_owned());
        let piece = self.library.join(OURS);
        let mut text = std::fs::read_to_string(&piece)?;
        for (hours, now, then) in [
            (1, "先写下来", "先把它记下来再说"),
            (24, "## ", "### "),
            (24 * 9, "再换回来", "再换回去"),
            (24 * 400, "写作", "写字"),
        ] {
            text = text.replace(now, then);
            let when = SystemTime::now() - Duration::from_hours(hours);
            versions.keep(&piece, text.as_bytes(), when)?;
        }
        cx.update(|cx| cx.set_global(Store(versions)));
        let window = self.open_library(&self.library, wide, &mut cx)?;
        window.update(&mut cx, |view, window, cx| view.show_versions(window, cx))?;
        self.save(name, window.into(), &mut cx)
    }

    /// The menu of a piece, and what comes after it.
    fn moving(&self, name: &str, appearance: Appearance, language: &str) -> anyhow::Result<()> {
        let mut cx = Self::start(appearance, language);
        cx.update(ovid_app::bind_keys);
        // Files are moved, so no other picture has this library.
        let folder = tempfile::tempdir()?;
        let library = a_library(folder.path())?;
        cx.update(|cx| cx.set_global(Trash::Folder(folder.path().join("trash"))));
        let window = self.open_library(&library, 1280., &mut cx)?;
        let anywhere = window.into();
        if name.starts_with("menu") {
            cx.update_window(anywhere, |_, window, cx| {
                let press = MouseDownEvent {
                    button: MouseButton::Right,
                    position: point(px(150.), px(310.)),
                    click_count: 1,
                    ..MouseDownEvent::default()
                };
                window.dispatch_event(PlatformInput::MouseDown(press), cx);
            })?;
        } else {
            window.update(&mut cx, |view, window, cx| match name {
                "rename" => view.rename(window, cx),
                "trashed" => view.trash_piece(window, cx),
                _ => view.move_piece(window, cx),
            })?;
        }
        if name == "moved" {
            cx.run_until_parked();
            cx.update_window(anywhere, |_, window, cx| {
                for key in ["down", "enter"] {
                    let key = gpui::Keystroke::parse(key).unwrap_or_default();
                    window.dispatch_keystroke(key, cx);
                }
            })?;
        }
        self.save(name, anywhere, &mut cx)
    }

    fn welcome(
        &self,
        name: &str,
        appearance: Appearance,
        language: &str,
        wide: f32,
    ) -> anyhow::Result<()> {
        let mut cx = Self::start(appearance, language);
        let window = cx.open_window(size(px(wide), px(832.)), |window, cx| {
            cx.new(|cx| WelcomeView::new(None, window, cx))
        })?;
        self.save(name, window.into(), &mut cx)
    }
}

/// Put the caret after some words, and start composing `typed` there.
fn type_after(
    words: &str,
    typed: &str,
    window: AnyWindowHandle,
    cx: &mut HeadlessAppContext,
) -> anyhow::Result<()> {
    cx.update_window(window, |view, window, cx| {
        let view = view
            .downcast::<PieceView>()
            .map_err(|_| anyhow::anyhow!("not a piece’s window"))?;
        let editor = view.read(cx).editor().clone();
        editor.update(cx, |e, cx| {
            let at = e.text().find(words).map_or(0, |i| i + words.len());
            e.place_caret(at, cx);
            if !typed.is_empty() {
                e.replace_and_mark_text_in_range(None, typed, None, window, cx);
            }
        });
        Ok(())
    })?
}
