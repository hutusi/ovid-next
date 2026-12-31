//! Ovid's windows, menus and preferences.

pub mod ask;
pub mod find;
pub mod fonts;
mod format;
pub mod library;
pub mod piece;
pub mod replace;
pub mod settings;
mod shelves;
pub mod theme;
pub mod trash;
pub mod versions;
pub mod welcome;
pub mod windows;

use gpui::{App, KeyBinding, Menu, MenuItem};
use library::LibraryView;
use ovid_library::versions::Versions;
use rust_i18n::t;
use settings::Settings;
use std::path::PathBuf;
use trash::Trash;
use versions::Store;

rust_i18n::i18n!("../../locales", fallback = "en");

gpui::actions!(
    ovid,
    [
        Quit,
        New,
        Open,
        Rename,
        MoveToFolder,
        MoveToTrash,
        EarlierVersions,
        Find,
        FindInPiece,
        FindNext,
        FindPrevious,
        ChooseFolder
    ]
);

/// Have the interface in one of the languages in `locales`.
pub fn speak(language: &str) {
    rust_i18n::set_locale(language);
}

/// Speak Chinese to a Mac that does, and English to the rest.
fn choose_language() {
    let mac = sys_locale::get_locale().unwrap_or_default();
    speak(if mac.starts_with("zh") { "zh-CN" } else { "en" });
}

pub fn run() {
    let file = std::env::args_os().nth(1);
    let file = file.and_then(|file| std::path::absolute(file).ok());
    gpui_platform::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            choose_language();
            gpui_kit::init(cx);
            fonts::load(cx);
            bind_keys(cx);
            cx.set_global(Settings::read(support().join("settings.json")));
            cx.set_global(Trash::Mac);
            cx.set_global(Store(Versions::new(support().join("Versions"))));
            settings::handle_changes(cx);
            windows::handle_quitting(cx);
            windows::handle_commands(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            set_menus(cx);
            // Not in tests, which say themselves when a folder has changed.
            cx.observe_new(|library: &mut LibraryView, _, cx| library.watch(cx))
                .detach();
            windows::start(support().join("Unsaved"), file, cx);
            cx.activate(true);
        });
}

/// The keys of the page, and those that work everywhere.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys(ovid_editor::key_bindings());
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-n", New, None),
        KeyBinding::new("cmd-o", Open, None),
        KeyBinding::new("cmd-p", Find, None),
        KeyBinding::new("cmd-f", FindInPiece, None),
        KeyBinding::new("cmd-g", FindNext, None),
        KeyBinding::new("cmd-shift-g", FindPrevious, None),
        KeyBinding::new("escape", replace::Leave, Some("Replace")),
        KeyBinding::new("f2", Rename, None),
        KeyBinding::new("cmd-s", piece::Save, None),
        KeyBinding::new("ctrl-cmd-s", settings::FoldersAndTags, None),
        KeyBinding::new("ctrl-cmd-z", settings::Focus, None),
        KeyBinding::new("cmd-=", settings::Bigger, None),
        KeyBinding::new("cmd-+", settings::Bigger, None),
        KeyBinding::new("cmd--", settings::Smaller, None),
        KeyBinding::new("up", versions::Newer, Some("Versions")),
        KeyBinding::new("down", versions::Older, Some("Versions")),
        KeyBinding::new("escape", versions::Leave, Some("Versions")),
    ]);
}

/// Where Ovid keeps what isn't in the writer's folder: its settings, the journals
/// and earlier versions.
fn support() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    home.join("Library/Application Support/Ovid")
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
                MenuItem::action(t!("menu.new"), New),
                MenuItem::action(t!("menu.open"), Open),
                MenuItem::action(t!("menu.save"), Save),
                MenuItem::action(t!("menu.versions"), EarlierVersions),
                MenuItem::separator(),
                MenuItem::action(t!("menu.rename"), Rename),
                MenuItem::action(t!("menu.move"), MoveToFolder),
                MenuItem::action(t!("menu.trash"), MoveToTrash),
                MenuItem::separator(),
                MenuItem::action(t!("menu.folder"), ChooseFolder),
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
                MenuItem::separator(),
                MenuItem::action(t!("menu.find"), Find),
                MenuItem::action(t!("menu.find_in_piece"), FindInPiece),
                MenuItem::action(t!("menu.find_next"), FindNext),
                MenuItem::action(t!("menu.find_previous"), FindPrevious),
            ],
        ),
        menu(
            t!("menu.view").into(),
            vec![
                MenuItem::action(t!("menu.shelves"), FoldersAndTags),
                MenuItem::action(t!("menu.focus"), Focus),
                MenuItem::separator(),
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
