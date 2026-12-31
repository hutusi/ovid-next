//! The windows there are: the library, single files, and the first one ever.

use crate::library::LibraryView;
use crate::piece::PieceView;
use crate::replace;
use crate::settings::{self, Settings};
use crate::theme::MAC_BUTTONS_AT;
use crate::welcome::WelcomeView;
use crate::{
    ChooseFolder, EarlierVersions, Find, FindInPiece, FindNext, FindPrevious, MoveToFolder,
    MoveToTrash, New, Open, Quit, Rename,
};
use gpui::{
    AnyView, AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, Focusable as _,
    Global, PathPromptOptions, Render, Task, TitlebarOptions, Window, WindowBounds, WindowOptions,
    px, size,
};
use ovid_library::find::Line;
use ovid_library::folder::inside;
use ovid_library::name::is_same;
use ovid_text::journal::{self, Hold, Journal, Unsaved};
use std::path::PathBuf;

/// Where the journals are.
struct Journals {
    folder: PathBuf,
    /// Until Ovid ends, or another one would take them as left behind.
    hold: Option<Hold>,
}

impl Global for Journals {}

/// What fills a window.
enum Root {
    Library(Entity<LibraryView>),
    Piece(Entity<PieceView>),
    Welcome,
}

impl Root {
    fn of(view: AnyView) -> Self {
        match view.downcast() {
            Ok(library) => Self::Library(library),
            Err(view) => view.downcast().map_or(Self::Welcome, Self::Piece),
        }
    }

    /// The piece that is on the page.
    fn page(&self, cx: &App) -> Option<Entity<PieceView>> {
        match self {
            Self::Library(view) => Some(view.read(cx).shown().clone()),
            Self::Piece(view) => Some(view.clone()),
            Self::Welcome => None,
        }
    }

    fn is_composing(&self, cx: &App) -> bool {
        match self {
            Self::Library(view) => view.read(cx).is_composing(cx),
            Self::Piece(view) => view.read(cx).is_composing(cx),
            Self::Welcome => false,
        }
    }

    /// Save everything in it. False when that needs the writer.
    fn save_now(&self, window: &mut Window, cx: &mut App) -> bool {
        match self {
            Self::Library(view) => view.update(cx, |view, cx| view.save_now(window, cx)),
            Self::Piece(view) => view.update(cx, |view, cx| view.save_now(window, cx)),
            Self::Welcome => true,
        }
    }
}

fn windows(cx: &mut App) -> Vec<(AnyWindowHandle, Root)> {
    let windows = cx.windows().into_iter();
    let root = |window: AnyWindowHandle| {
        let root = window.update(cx, |view, _, _| Root::of(view));
        root.ok().map(|root| (window, root))
    };
    windows.filter_map(root).collect()
}

/// The folder of the library, if the writer has chosen one and it is there.
fn folder(cx: &App) -> Option<PathBuf> {
    let folder = cx.global::<Settings>().folder.clone();
    folder.filter(|folder| folder.is_dir())
}

/// Open the library, or only `file`, and what an Ovid that ended early left
/// behind in `journals`. The first time, ask for a folder instead.
pub fn start(journals: PathBuf, file: Option<PathBuf>, cx: &mut App) {
    let (hold, left) = match journal::take(&journals) {
        Ok((hold, left)) => (Some(hold), left),
        Err(e) => {
            eprintln!("ovid: a crash would lose what isn’t saved: {e}");
            (None, vec![])
        }
    };
    cx.set_global(Journals {
        folder: journals,
        hold,
    });
    let folder = folder(cx);
    let mut opened = vec![];
    // What was left goes to the library, unless its file is elsewhere.
    let mut ours = vec![];
    for (journal, mut unsaved) in left {
        let place = folder.as_ref().and_then(|folder| match &unsaved.file {
            Some(file) => inside(folder, file).map(Some),
            None => Some(None),
        });
        if let Some(file) = place {
            unsaved.file = file;
            ours.push((journal, unsaved));
        } else {
            let file = unsaved.file.clone();
            opened.push(open_piece(file, journal, Some(unsaved), cx));
        }
    }
    let Settings {
        folder: chosen,
        last,
        ..
    } = cx.global::<Settings>().clone();
    if let Some(folder) = folder {
        if file.is_none() || !ours.is_empty() {
            let last = last.filter(|last| last.is_file());
            opened.push(open_library(folder, last, ours, cx));
        }
    } else if file.is_none() && opened.is_empty() {
        opened.push(open_welcome(chosen, cx));
    }
    cx.spawn(async move |cx| {
        for window in opened {
            window.await;
        }
        cx.update(|cx| {
            if let Some(hold) = &cx.global::<Journals>().hold {
                hold.opened();
            }
        });
        // It may be in one of those windows.
        if let Some(file) = file {
            cx.update(|cx| open(file, cx)).await;
        }
    })
    .detach();
}

/// Show `file`: in the window it has, or in the library if it belongs there, or
/// in one of its own. Until that is done, another file can't tell which windows
/// there are.
pub fn open(file: PathBuf, cx: &mut App) -> Task<()> {
    for (window, root) in windows(cx) {
        if let Root::Piece(view) = root
            && let Some(path) = view.read(cx).path()
            && is_same(path, &file)
        {
            let _ = window.update(cx, |_, window, _| window.activate_window());
            return Task::ready(());
        }
    }
    let ours = folder(cx).and_then(|folder| Some((inside(&folder, &file)?, folder)));
    if let Some((file, folder)) = ours {
        return in_library(folder, Some(file), cx);
    }
    let journal = Journal::new(&cx.global::<Journals>().folder);
    open_piece(Some(file), journal, None, cx)
}

/// Show the piece that `line` is in, and select the words there.
pub fn open_at(line: &Line, cx: &mut App) {
    let file = &line.entry.path;
    open(file.clone(), cx).detach();
    let mut pages = windows(cx)
        .into_iter()
        .filter_map(|(_, root)| root.page(cx));
    let is_it = |page: &Entity<PieceView>| page.read(cx).path().is_some_and(|p| is_same(p, file));
    if let Some(page) = pages.find(is_it) {
        let editor = page.read(cx).editor().clone();
        editor.update(cx, |editor, cx| {
            // The page may say something else than the file did. Then nothing is
            // selected, and not what was before either.
            let end = editor.selection().end;
            let words = line.place_in(&editor.text()).unwrap_or(end..end);
            editor.select_range(words, cx);
        });
    }
}

/// Open Find in the library, or close it.
fn find(cx: &mut App) {
    if find_in_library(cx) {
        return;
    }
    let Some(folder) = folder(cx) else {
        return open_new(cx);
    };
    let opened = open_library(folder, None, vec![], cx);
    cx.spawn(async move |cx| {
        opened.await;
        cx.update(find_in_library);
    })
    .detach();
}

/// False if the library has no window.
fn find_in_library(cx: &mut App) -> bool {
    for (window, root) in windows(cx) {
        if let Root::Library(view) = root {
            let _ = window.update(cx, |_, window, cx| {
                window.activate_window();
                view.update(cx, |view, cx| view.find(window, cx));
            });
            return true;
        }
    }
    false
}

/// Show an empty page in the library.
fn open_new(cx: &mut App) {
    match folder(cx) {
        Some(folder) => in_library(folder, None, cx).detach(),
        None => {
            let missing = cx.global::<Settings>().folder.clone();
            open_welcome(missing, cx).detach();
        }
    }
}

fn ask_and_open(cx: &mut App) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: true,
        prompt: None,
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = chosen.await {
            for path in paths {
                cx.update(|cx| open(path, cx)).await;
            }
        }
    })
    .detach();
}

/// Show `file`, or else an empty page, in the library.
fn in_library(folder: PathBuf, file: Option<PathBuf>, cx: &mut App) -> Task<()> {
    for (window, root) in windows(cx) {
        if let Root::Library(view) = root {
            let _ = window.update(cx, |_, window, cx| {
                view.update(cx, |view, cx| match &file {
                    Some(file) => view.show_file(file, window, cx),
                    None => view.show_new(window, cx),
                });
                window.activate_window();
            });
            return Task::ready(());
        }
    }
    open_library(folder, file, vec![], cx)
}

/// Ask for the folder that the writer keeps their pieces in.
pub fn choose_folder(cx: &mut App) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: None,
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = chosen.await
            && let Some(folder) = paths.into_iter().next()
        {
            cx.update(|cx| use_folder(folder, cx));
        }
    })
    .detach();
}

/// Have the library in `folder` from now on. Not while something in the one
/// before can't be saved.
pub fn use_folder(folder: PathBuf, cx: &mut App) {
    cx.defer(move |cx| {
        let mut windows = windows(cx).into_iter();
        let there = windows.find(|(_, root)| !matches!(root, Root::Piece(_)));
        let save = |(window, root): &(AnyWindowHandle, Root)| {
            let saved = window.update(cx, |_, window, cx| root.save_now(window, cx));
            saved.unwrap_or(false)
        };
        if !there.as_ref().is_none_or(save) {
            return;
        }
        settings::change(cx, |settings| {
            settings.last = None;
            settings.folder = Some(folder.clone());
        });
        let Some((window, _)) = there else {
            return open_library(folder, None, vec![], cx).detach();
        };
        let _ = window.update(cx, |_, window, cx| {
            let journals = cx.global::<Journals>().folder.clone();
            let view = window.replace_root(cx, |window, cx| {
                LibraryView::new(folder, None, vec![], journals, window, cx)
            });
            set_up_library(&view, window, cx);
        });
    });
}

fn set_up_library(view: &Entity<LibraryView>, window: &mut Window, cx: &mut App) {
    view.update(cx, |view, cx| view.focus(window, cx));
    let closing = view.clone();
    window.on_window_should_close(cx, move |window, cx| {
        closing.update(cx, |view, cx| view.save_now(window, cx))
    });
}

fn open_library(
    folder: PathBuf,
    file: Option<PathBuf>,
    left: Vec<(Journal, Unsaved)>,
    cx: &mut App,
) -> Task<()> {
    let journals = cx.global::<Journals>().folder.clone();
    open_window(1280., cx, |window, cx| {
        let view = cx.new(|cx| LibraryView::new(folder, file, left, journals, window, cx));
        set_up_library(&view, window, cx);
        view
    })
}

/// Ask where the pieces are to be. `missing` is the folder they were in.
fn open_welcome(missing: Option<PathBuf>, cx: &mut App) -> Task<()> {
    open_window(1280., cx, |window, cx| {
        cx.new(|cx| WelcomeView::new(missing, window, cx))
    })
}

/// Open a window on `file` alone, with the words that are in no file yet.
fn open_piece(
    file: Option<PathBuf>,
    journal: Journal,
    unsaved: Option<Unsaved>,
    cx: &mut App,
) -> Task<()> {
    open_window(960., cx, |window, cx| {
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
    })
}

fn open_window<V: Render>(
    width: f32,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Task<()> {
    let bounds = Bounds::centered(None, size(px(width), px(832.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(420.), px(320.))),
        titlebar: Some(TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: Some(MAC_BUTTONS_AT),
        }),
        ..WindowOptions::default()
    };
    let opened = cx.open_window(options, build);
    cx.spawn(async move |_| {
        if let Err(e) = opened.await {
            eprintln!("ovid: couldn’t open a window: {e}");
        }
    })
}

/// What the menu can do whichever window is in front.
pub fn handle_commands(cx: &mut App) {
    cx.on_action(|_: &New, cx| command(open_new, cx));
    cx.on_action(|_: &Open, cx| command(ask_and_open, cx));
    cx.on_action(|_: &Find, cx| command(find, cx));
    cx.on_action(|_: &FindInPiece, cx| command(|cx| on_page(PieceView::find, cx), cx));
    cx.on_action(|_: &FindNext, cx| command(|cx| on_page(PieceView::find_next, cx), cx));
    cx.on_action(|_: &FindPrevious, cx| command(|cx| on_page(PieceView::find_previous, cx), cx));
    cx.on_action(|_: &replace::Leave, cx| command(|cx| on_page(PieceView::stop_finding, cx), cx));
    cx.on_action(|_: &ChooseFolder, cx| command(choose_folder, cx));
    cx.on_action(|_: &EarlierVersions, cx| command(show_versions, cx));
    cx.on_action(|_: &Rename, cx| command(|cx| in_front(LibraryView::rename, cx), cx));
    cx.on_action(|_: &MoveToFolder, cx| command(|cx| in_front(LibraryView::move_piece, cx), cx));
    cx.on_action(|_: &MoveToTrash, cx| command(|cx| in_front(LibraryView::trash_piece, cx), cx));
}

/// Show what the piece in front said before.
fn show_versions(cx: &mut App) {
    if let Some(window) = cx.active_window() {
        let _ = window.update(cx, |view, window, cx| match Root::of(view) {
            Root::Library(view) => view.update(cx, |view, cx| view.show_versions(window, cx)),
            Root::Piece(view) => view.update(cx, |view, cx| view.show_versions(window, cx)),
            Root::Welcome => {}
        });
    }
}

/// Do something on the page in front, once nothing else is in front of that.
fn on_page(run: fn(&mut PieceView, &mut Window, &mut Context<PieceView>), cx: &mut App) {
    if let Some(window) = cx.active_window() {
        let _ = window.update(cx, |view, window, cx| {
            let root = Root::of(view);
            if let Root::Library(view) = &root {
                view.update(cx, |view, cx| view.leave_panels(window, cx));
            }
            if let Some(page) = root.page(cx) {
                page.update(cx, |page, cx| run(page, window, cx));
            }
        });
    }
}

/// Do something in the library, if that is the window in front.
fn in_front(run: fn(&mut LibraryView, &mut Window, &mut Context<LibraryView>), cx: &mut App) {
    if let Some(window) = cx.active_window() {
        let _ = window.update(cx, |view, window, cx| {
            if let Root::Library(view) = Root::of(view) {
                view.update(cx, |view, cx| run(view, window, cx));
            }
        });
    }
}

/// Like the editor's own commands, these do nothing in the middle of a word:
/// it would become text on the page that is left.
fn command(run: fn(&mut App), cx: &mut App) {
    // GPUI is still busy with the window that the keys went to, which can't be
    // asked anything until this has returned.
    cx.defer(move |cx| {
        let front = cx.active_window();
        let composing = front.and_then(|window| {
            let composing = window.update(cx, |view, _, cx| Root::of(view).is_composing(cx));
            composing.ok()
        });
        if composing != Some(true) {
            run(cx);
        }
    });
}

/// Quit, unless a piece still needs the writer.
fn quit(_: &Quit, cx: &mut App) {
    // As in `command`.
    cx.defer(|cx| {
        let mut all = true;
        for window in cx.windows() {
            // One that can't be asked may have unsaved words in it.
            let saved = window.update(cx, |view, window, cx| Root::of(view).save_now(window, cx));
            all &= saved.unwrap_or(false);
        }
        if all {
            cx.quit();
        }
    });
}

/// What the app does when told to quit, by whichever way.
pub fn handle_quitting(cx: &mut App) {
    cx.on_action(quit);
    // The Dock and a logout don't ask first; they only say it is ending.
    cx.on_app_quit(|cx| {
        for (_, root) in windows(cx) {
            match root {
                Root::Library(view) => view.update(cx, LibraryView::end),
                Root::Piece(view) => view.update(cx, PieceView::end),
                Root::Welcome => {}
            }
        }
        async {}
    })
    .detach();
}
