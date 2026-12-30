//! Ovid's windows, menus and preferences.

pub mod fonts;
pub mod piece;
pub mod settings;
pub mod theme;

use gpui::{
    App, AppContext as _, Bounds, Context, Focusable as _, Global, KeyBinding, Menu, MenuItem,
    PathPromptOptions, Task, TitlebarOptions, Window, WindowBounds, WindowOptions, point, px, size,
};
use ovid_text::journal::{self, Hold, Journal, Unsaved};
use piece::PieceView;
use rust_i18n::t;
use settings::Settings;
use std::path::PathBuf;

rust_i18n::i18n!("../../locales", fallback = "en");

gpui::actions!(ovid, [Quit, Open]);

/// Speak Chinese to a Mac that does, and English to the rest.
fn choose_language() {
    let mac = sys_locale::get_locale().unwrap_or_default();
    rust_i18n::set_locale(if mac.starts_with("zh") { "zh-CN" } else { "en" });
}

/// Where the journals are.
struct Journals {
    folder: PathBuf,
    hold: Option<Hold>,
}

impl Global for Journals {}

pub fn run() {
    let file = std::env::args_os().nth(1);
    let file = file.and_then(|file| std::path::absolute(file).ok());
    gpui_platform::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            choose_language();
            gpui_kit::init(cx);
            fonts::load(cx);
            cx.bind_keys(ovid_editor::key_bindings());
            cx.bind_keys([
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new("cmd-o", Open, None),
                KeyBinding::new("cmd-s", piece::Save, None),
                KeyBinding::new("cmd-=", settings::Bigger, None),
                KeyBinding::new("cmd-+", settings::Bigger, None),
                KeyBinding::new("cmd--", settings::Smaller, None),
            ]);
            cx.set_global(Settings::read(support().join("settings.json")));
            settings::handle_changes(cx);
            handle_quitting(cx);
            cx.on_action(|_: &Open, cx| ask_and_open(cx));
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            set_menus(cx);
            start(file, cx);
            cx.activate(true);
        });
}

/// Where Ovid keeps what isn't the writer's.
fn support() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    home.join("Library/Application Support/Ovid")
}

/// Open what an Ovid that ended early left behind, and `file`. Without either,
/// open an empty page.
fn start(file: Option<PathBuf>, cx: &mut App) {
    let folder = support().join("Unsaved");
    let (hold, left) = match journal::take(&folder) {
        Ok((hold, left)) => (Some(hold), left),
        Err(e) => {
            eprintln!("ovid: a crash would lose what isn’t saved: {e}");
            (None, vec![])
        }
    };
    cx.set_global(Journals { folder, hold });
    let more = match &file {
        Some(_) => left.iter().all(|(_, unsaved)| unsaved.file != file),
        None => left.is_empty(),
    };
    let mut windows: Vec<_> = left
        .into_iter()
        .map(|(journal, unsaved)| open_window(unsaved.file.clone(), journal, Some(unsaved), cx))
        .collect();
    if more {
        windows.push(open(file, cx));
    }
    cx.spawn(async move |cx| {
        for window in windows {
            window.await;
        }
        cx.update(|cx| {
            if let Some(hold) = &cx.global::<Journals>().hold {
                hold.opened();
            }
        });
    })
    .detach();
}

/// Quit, unless a piece still needs the writer.
fn quit(_: &Quit, cx: &mut App) {
    // GPUI is still busy with the window the keys went to, which can't be
    // asked about its piece until this has returned.
    cx.defer(|cx| {
        if for_each_piece(cx, PieceView::save_now) {
            cx.quit();
        }
    });
}

/// Whether `ask` says yes for every piece. A window that can't be asked may
/// have unsaved words in it, so that is a no.
fn for_each_piece(
    cx: &mut App,
    ask: fn(&mut PieceView, &mut Window, &mut Context<PieceView>) -> bool,
) -> bool {
    let mut all = true;
    for window in cx.windows() {
        if let Some(window) = window.downcast::<PieceView>() {
            all &= window.update(cx, ask).unwrap_or(false);
        }
    }
    all
}

/// What the app does when told to quit, by whichever way.
pub fn handle_quitting(cx: &mut App) {
    cx.on_action(quit);
    // The Dock and a logout don't ask first; they only say it is ending.
    cx.on_app_quit(|cx| {
        for_each_piece(cx, |piece, _, cx| {
            piece.end(cx);
            true
        });
        async {}
    })
    .detach();
}

fn ask_and_open(cx: &mut App) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: None,
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = chosen.await {
            cx.update(|cx| open(paths.into_iter().next(), cx)).await;
        }
    })
    .detach();
}

/// Open a window on `file`, or on an empty page.
fn open(file: Option<PathBuf>, cx: &mut App) -> Task<()> {
    let journal = Journal::new(&cx.global::<Journals>().folder);
    open_window(file, journal, None, cx)
}

/// Open a window on `file`, with the words that are in no file yet.
fn open_window(
    file: Option<PathBuf>,
    journal: Journal,
    unsaved: Option<Unsaved>,
    cx: &mut App,
) -> Task<()> {
    let bounds = Bounds::centered(None, size(px(960.), px(760.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(420.), px(320.))),
        titlebar: Some(TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: Some(point(px(20.), px(18.))),
        }),
        ..WindowOptions::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        let view = cx.new(|cx| PieceView::new(file, None, journal, window, cx));
        if let Some(unsaved) = unsaved {
            view.update(cx, |view, cx| view.bring_back(&unsaved, cx));
        }
        let focus = view.read(cx).editor().focus_handle(cx);
        window.focus(&focus, cx);
        let closing = view.clone();
        window.on_window_should_close(cx, move |window, cx| {
            closing.update(cx, |view, cx| view.save_now(window, cx))
        });
        view
    });
    cx.spawn(async move |_| {
        if let Err(e) = opened.await {
            eprintln!("ovid: couldn’t open a window: {e}");
        }
    })
}

fn set_menus(cx: &App) {
    use gpui::OsAction;
    use ovid_editor::actions::*;
    use piece::Save;
    use settings::*;
    let menu = |name: String, items: Vec<MenuItem>| Menu::new(name).items(items);
    cx.set_menus(vec![
        menu("Ovid".into(), vec![MenuItem::action(t!("menu.quit"), Quit)]),
        menu(
            t!("menu.file").into(),
            vec![
                MenuItem::action(t!("menu.open"), Open),
                MenuItem::action(t!("menu.save"), Save),
            ],
        ),
        menu(
            t!("menu.edit").into(),
            vec![
                MenuItem::os_action(t!("menu.undo"), Undo, OsAction::Undo),
                MenuItem::os_action(t!("menu.redo"), Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action(t!("menu.cut"), Cut, OsAction::Cut),
                MenuItem::os_action(t!("menu.copy"), Copy, OsAction::Copy),
                MenuItem::os_action(t!("menu.paste"), Paste, OsAction::Paste),
                MenuItem::os_action(t!("menu.select_all"), SelectAll, OsAction::SelectAll),
            ],
        ),
        menu(
            t!("menu.view").into(),
            vec![
                MenuItem::action(t!("menu.match_mac"), MatchMac),
                MenuItem::action(t!("menu.light"), Light),
                MenuItem::action(t!("menu.dark"), Dark),
                MenuItem::separator(),
                MenuItem::action(t!("menu.bigger"), Bigger),
                MenuItem::action(t!("menu.smaller"), Smaller),
            ],
        ),
    ]);
}

#[cfg(test)]
mod tests {
    /// Every text in one language is in the other, with the same blanks to
    /// fill in.
    #[test]
    fn both_languages_say_the_same_things() {
        fn read(yaml: &str) -> Vec<(String, Vec<String>)> {
            let mut section = String::new();
            let mut out = vec![];
            for line in yaml.lines().filter(|l| !l.trim().is_empty()) {
                let (key, value) = line.split_once(':').unwrap();
                if !line.starts_with(' ') {
                    section = key.to_owned();
                    continue;
                }
                let blanks = value.split("%{").skip(1);
                let mut blanks: Vec<String> = blanks
                    .map(|b| b.split('}').next().unwrap().to_owned())
                    .collect();
                blanks.sort();
                out.push((format!("{section}.{}", key.trim()), blanks));
            }
            out
        }
        let en = read(include_str!("../../../locales/en.yml"));
        let zh = read(include_str!("../../../locales/zh-CN.yml"));
        assert!(en.len() > 10);
        assert_eq!(en, zh);
    }
}
