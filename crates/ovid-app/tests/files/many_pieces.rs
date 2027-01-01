//! Several pieces in the library, in any order: no words are ever lost.

use super::any_order::own_character;
use super::library::folder_with;
use super::moving::{TRASH, start};
use super::pictures::paste_picture;
use super::versions::said;
use super::*;
use gpui::{Action, EntityId};
use ovid_app::library::LibraryView;
use ovid_app::settings::Focus;
use ovid_app::{EarlierVersions, Find, MoveToFolder, MoveToTrash, New, Rename, windows};
use ovid_library::folder::look;
use ovid_library::name::stem;
use ovid_library::shelf::Shelf;
use ovid_markdown::pictures::addresses;
use proptest::prelude::*;
use proptest::test_runner::{TestCaseError, TestRunner};
use std::collections::HashSet;

#[derive(Debug, Clone)]
enum Step {
    New,
    /// Go to one of the folders or tags, or to everything.
    Choose(usize),
    /// Show one of the files there are.
    Open(usize),
    /// Go to the first thing that Find finds, and if that is a word, write another
    /// one over it. If there is nothing, begin a piece with the word. Another app
    /// may move everything down in one of the files before that.
    Find(Option<char>, Option<usize>),
    /// Give the piece on the page one of these names, or the one that another page
    /// has, or move it to one of the folders.
    Rename(&'static str),
    RenameAsOther,
    Move(&'static str),
    Trash,
    TakeBack,
    /// Every word is a character that only this step has.
    Type,
    /// Every one of them is another picture.
    PastePicture,
    /// One that another piece in the folder may show too.
    ShowPicture(usize),
    Compose,
    Accept,
    Undo,
    Save,
    Run(usize),
    Pass(u64),
    DiskFails(bool),
    /// Another app writes a file, or removes that of an open page.
    Write(usize),
    Remove(usize),
    Look,
    /// Put the list away, or have it back.
    Focus,
    /// Look at this earlier version, and go back to it, or not.
    LookBack(usize, bool),
    Close,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        2 => Just(Step::New),
        2 => (0usize..3).prop_map(Step::Choose),
        5 => (0usize..4).prop_map(Step::Open),
        3 => (
            prop::option::of(prop::sample::select(vec!['甲', '乙'])),
            prop::option::of(0usize..4),
        )
            .prop_map(|(old, moved)| Step::Find(old, moved)),
        2 => prop::sample::select(vec!["a", "c"]).prop_map(Step::Rename),
        2 => Just(Step::RenameAsOther),
        2 => prop::sample::select(vec!["文章", "随笔", ""]).prop_map(Step::Move),
        1 => Just(Step::Trash),
        3 => Just(Step::TakeBack),
        6 => Just(Step::Type),
        3 => Just(Step::PastePicture),
        3 => (0..3_usize).prop_map(Step::ShowPicture),
        2 => Just(Step::Compose),
        1 => Just(Step::Accept),
        2 => Just(Step::Undo),
        1 => Just(Step::Save),
        3 => (1usize..4).prop_map(Step::Run),
        3 => (1u64..1500).prop_map(Step::Pass),
        1 => any::<bool>().prop_map(Step::DiskFails),
        2 => (0usize..4).prop_map(Step::Write),
        2 => (0usize..4).prop_map(Step::Remove),
        2 => Just(Step::Look),
        1 => Just(Step::Focus),
        2 => (0usize..3, any::<bool>()).prop_map(|(n, goes)| Step::LookBack(n, goes)),
        1 => Just(Step::Close),
    ]
}

struct Model {
    folder: TempDir,
    versions: Versions,
    view: Entity<LibraryView>,
    cx: VisualTestContext,
    /// The words that somebody has written, here or in another app, and hasn't
    /// taken back or replaced.
    words: HashSet<char>,
    /// Those that Find didn't find, so that a new piece began with them.
    begun: HashSet<char>,
    /// What the input method shows, and nobody has made text yet.
    unfinished: Option<char>,
}

fn is_word(c: &char) -> bool {
    (own_character(0)..own_character(64)).contains(c) || ['甲', '乙'].contains(c)
}

fn paths(folder: &Path) -> Vec<PathBuf> {
    let all = look(folder, &[]).entries.into_iter();
    let mut paths: Vec<_> = all.map(|entry| entry.path.clone()).collect();
    paths.sort();
    paths
}

impl Model {
    /// One of the files, unless all of them are in the Trash.
    fn path(&self, n: usize) -> Option<PathBuf> {
        let paths = paths(self.folder.path());
        paths.get(n.checked_rem(paths.len())?).cloned()
    }

    fn shown(&mut self) -> Entity<PieceView> {
        self.view.read_with(&self.cx, |v, _| v.shown().clone())
    }

    fn pages(&mut self) -> String {
        self.view.read_with(&self.cx, |v, cx| {
            let text = |piece: &Entity<PieceView>| piece.read(cx).editor().read(cx).text();
            v.open().iter().map(text).collect()
        })
    }

    fn allow(&self, writing: bool) {
        allow(self.folder.path(), writing);
        allow(&self.folder.path().join("文章"), writing);
    }

    /// Whoever wrote `text` doesn't want it any more.
    fn give_up(&mut self, text: &str) {
        self.words.retain(|word| !text.contains(*word));
    }

    fn write(&mut self, word: char) {
        commit(&self.shown(), &word.to_string(), &mut self.cx);
        self.words.insert(word);
        self.unfinished = None;
    }

    /// The pictures on all pages that have a file, and how high they are if they are
    /// there.
    fn pictures(&mut self) -> Vec<(EntityId, String, Option<u32>)> {
        self.view.read_with(&self.cx, |v, cx| {
            let on_page = |piece: &Entity<PieceView>| {
                let page = piece.read(cx);
                let folder = page.path().and_then(Path::parent).map(Path::to_owned);
                let text = page.editor().read(cx).text();
                let id = piece.entity_id();
                folder.into_iter().flat_map(move |folder| {
                    let height = move |a: &String| image::image_dimensions(folder.join(a));
                    let all = addresses(&text).into_iter();
                    all.map(move |a| (id, a.clone(), height(&a).ok().map(|size| size.1)))
                })
            };
            v.open().iter().flat_map(on_page).collect()
        })
    }

    fn show_picture(&mut self, n: usize) -> Option<()> {
        let page = self.shown();
        let path = page.read_with(&self.cx, |v, _| v.path().map(Path::to_owned))?;
        let there = fs::read_dir(path.parent()?.join("images")).ok()?;
        let mut names: Vec<_> = there.map(|f| f.unwrap().file_name()).collect();
        names.sort();
        let name = names.get(n)?.to_str()?;
        if !self.view.read_with(&self.cx, LibraryView::is_composing) {
            let editor = page.read_with(&self.cx, |v, _| v.editor().clone());
            let address = format!("images/{name}");
            editor.update(&mut self.cx, |e, cx| e.put_pictures(&[address], cx));
        }
        Some(())
    }

    fn undo(&mut self) {
        let page = self.shown();
        let before = super::page(&page, &mut self.cx);
        self.cx.dispatch_action(actions::Undo);
        let after = super::page(&page, &mut self.cx);
        let gone: String = before.chars().filter(|c| !after.contains(*c)).collect();
        self.give_up(&gone);
    }

    /// If the input method has been left, what it was showing is text now.
    fn end_word(&mut self) {
        if !self.view.read_with(&self.cx, LibraryView::is_composing) {
            self.words.extend(self.unfinished.take());
        }
    }

    /// Close the window, or show a piece that needs the writer.
    fn close(&mut self) -> bool {
        let closes = self.cx.simulate_close();
        self.end_word();
        closes
    }

    fn find(&mut self, word: char, other: char, moved: Option<usize>) {
        // Two new pieces that begin the same can want the same name.
        if self.begun.contains(&word) {
            return;
        }
        // It doesn't open in the middle of a word.
        let composing = self.view.read_with(&self.cx, LibraryView::is_composing);
        self.cx.dispatch_action(Find);
        let is_open = self.view.read_with(&self.cx, |v, _| v.finding().is_some());
        assert_eq!(is_open, !composing);
        if is_open {
            self.cx.simulate_input(&word.to_string());
            if let Some(path) = moved.and_then(|n| self.path(n)) {
                fs::write(&path, format!("\n\n{}", on_disk(&path))).unwrap();
            }
            self.cx.simulate_keystrokes("enter");
            let is_new = |v: &PieceView, _: &gpui::App| v.path().is_none();
            if self.shown().read_with(&self.cx, is_new) {
                self.words.insert(word);
                self.begun.insert(word);
                return;
            }
            let editor = self.shown().read_with(&self.cx, |v, _| v.editor().clone());
            let selected = editor.read_with(&self.cx, |e, _| {
                e.text().get(e.selection()).unwrap_or_default().to_owned()
            });
            if !selected.is_empty() {
                assert_eq!(selected, word.to_string());
                commit(&self.shown(), &other.to_string(), &mut self.cx);
                self.give_up(&selected);
                self.words.insert(other);
            }
        }
    }

    fn look_back(&mut self, version: usize, goes: bool) {
        self.cx.dispatch_action(EarlierVersions);
        let piece = self.shown();
        if !piece.read_with(&self.cx, |v, _| v.shows_versions()) {
            return;
        }
        for _ in 0..version {
            self.cx.simulate_keystrokes("down");
        }
        self.cx.run_until_parked();
        if !goes || self.cx.debug_bounds("go_back").is_none() {
            return self.cx.simulate_keystrokes("escape");
        }
        let before = page(&piece, &mut self.cx);
        let path = piece.read_with(&self.cx, |v, _| v.path().unwrap().to_owned());
        let earlier = said(&self.versions, &path);
        let chosen = &earlier[version.min(earlier.len() - 1)];
        press("go_back", &mut self.cx);
        assert_eq!(&page(&piece, &mut self.cx), chosen);
        assert!(said(&self.versions, &path).contains(&before));
        self.give_up(&before);
        // What it says now isn't given up any more, if it was.
        self.words.extend(chosen.chars().filter(is_word));
    }

    /// Answer the panel that `command` opens, if it does.
    fn ask(&mut self, command: impl Action, answer: &str) {
        at_once(&mut self.cx, vec![command.boxed_clone()]);
        if self.view.read_with(&self.cx, |v, _| v.asking().is_some()) {
            match answer {
                // The first row is the library's own folder.
                "" => self.cx.simulate_keystrokes("up up up up"),
                _ => self.cx.simulate_input(answer),
            }
            self.cx.simulate_keystrokes("enter");
        }
    }

    /// The name of a page behind the one that is shown. Its file may be gone, or
    /// not be there yet.
    fn other_name(&mut self) -> Option<String> {
        self.view.read_with(&self.cx, |v, cx| {
            let mut others = v.open().iter().filter(|piece| *piece != v.shown());
            others.find_map(|piece| piece.read(cx).path().map(stem))
        })
    }

    /// Answer the question on the page, if there is one, so that it is kept.
    fn answer(&mut self) {
        self.cx.run_until_parked();
        for answer in ["keep_mine", "replace", "write_again"] {
            if self.cx.debug_bounds(answer).is_some() {
                let there = self.shown().read_with(&self.cx, |v, _| {
                    // Or it is gone.
                    fs::read_to_string(v.path().unwrap()).unwrap_or_default()
                });
                self.give_up(&there);
                return press(answer, &mut self.cx);
            }
        }
    }

    fn check(&mut self, closes: bool) -> Result<(), TestCaseError> {
        let folder = self.folder.path();
        let files = paths(folder).into_iter().chain(paths(&folder.join(TRASH)));
        let on_disk: String = files.map(|path| on_disk(&path)).collect();
        let pages = self.pages();
        for word in &self.words {
            let kept = on_disk.contains(*word) || !closes && pages.contains(*word);
            prop_assert!(
                kept,
                "{word} is lost; on disk: {on_disk}, on pages: {pages}"
            );
        }
        let unfinished = self.unfinished.filter(|word| on_disk.contains(*word));
        prop_assert!(unfinished.is_none(), "saved in the middle of a word");
        let paths = self.view.read_with(&self.cx, |v, cx| {
            let path = |piece: &Entity<PieceView>| piece.read(cx).path().map(Path::to_owned);
            v.open().iter().filter_map(path).collect::<Vec<_>>()
        });
        let different: HashSet<_> = paths.iter().collect();
        prop_assert!(different.len() == paths.len(), "on two pages: {paths:?}");
        Ok(())
    }
}

#[test]
fn no_words_are_lost_between_pieces() {
    let cases = prop::collection::vec(step(), 1..40);
    if let Err(e) = TestRunner::default().run(&cases, play) {
        panic!("{e}");
    }
}

fn play(steps: Vec<Step>) -> Result<(), TestCaseError> {
    let folder = folder_with(&[("a.md", "题\n\n甲 甲"), ("文章/b.md", "乙 #写作")]);
    let mut single = TestAppContext::single();
    let kept = TempDir::new().unwrap();
    let versions = keep_versions(kept.path(), &mut single);
    let (view, cx) = start(&folder, &mut single);
    let mut model = Model {
        folder,
        versions,
        view,
        cx: cx.clone(),
        words: HashSet::from(['甲', '乙']),
        begun: HashSet::new(),
        unfinished: None,
    };
    for (n, step) in steps.into_iter().enumerate() {
        let name = format!("{step:?}");
        let moves = matches!(
            step,
            Step::Rename(_) | Step::RenameAsOther | Step::Move(_) | Step::Trash | Step::TakeBack
        );
        let pictures = model.pictures();
        let word = own_character(n);
        let mut closes = false;
        match step {
            Step::New => model.cx.dispatch_action(New),
            Step::Choose(n) => {
                let shelves = [
                    Shelf::Everything,
                    Shelf::Folder("文章".into()),
                    Shelf::Tag("写作".into()),
                ];
                let shelf = shelves[n].clone();
                model
                    .view
                    .update(&mut model.cx, |v, cx| v.choose(shelf, cx));
            }
            Step::Open(n) => {
                if let Some(path) = model.path(n) {
                    let open = |cx: &mut gpui::App| windows::open(path, cx).detach();
                    model.cx.update(|_, cx| cx.defer(open));
                    model.end_word();
                }
            }
            Step::Find(old, moved) => model.find(old.unwrap_or(word), word, moved),
            Step::Rename(name) => model.ask(Rename, name),
            Step::RenameAsOther => {
                if let Some(name) = model.other_name() {
                    model.ask(Rename, &name);
                }
            }
            Step::Move(folder) => model.ask(MoveToFolder, folder),
            Step::Trash => at_once(&mut model.cx, vec![MoveToTrash.boxed_clone()]),
            Step::TakeBack => {
                if model.cx.debug_bounds("undo").is_some() {
                    press_at_once("undo", &mut model.cx);
                    model.end_word();
                }
            }
            Step::Type => model.write(word),
            Step::PastePicture => {
                // Two new pieces with only a picture would want the same name.
                if model.shown().read_with(&model.cx, PieceView::is_blank) {
                    model.write(word);
                }
                paste_picture(n as u32 + 1, &mut model.cx);
            }
            Step::ShowPicture(n) => {
                model.show_picture(n);
            }
            Step::Compose => {
                compose(&model.shown(), &word.to_string(), &mut model.cx);
                model.unfinished = Some(word);
            }
            Step::Accept => {
                let editor = model
                    .shown()
                    .read_with(&model.cx, |v, _| v.editor().clone());
                editor.update_in(&mut model.cx, |e, window, cx| e.unmark_text(window, cx));
                model.end_word();
            }
            Step::Undo => model.undo(),
            Step::Save => at_once(&mut model.cx, vec![Save.boxed_clone()]),
            Step::Run(tasks) => {
                for _ in 0..tasks {
                    model.cx.executor().tick();
                }
            }
            Step::Pass(ms) => model.cx.executor().advance_clock(Duration::from_millis(ms)),
            Step::DiskFails(fails) => model.allow(!fails),
            Step::Write(n) => {
                if let Some(path) = model.path(n) {
                    model.give_up(&on_disk(&path));
                    fs::write(path, word.to_string()).unwrap();
                    model.words.insert(word);
                }
            }
            Step::Remove(n) => {
                let path = model.view.read_with(&model.cx, |v, cx| {
                    let page = v.open().iter().cycle().nth(n)?;
                    page.read(cx).path().map(Path::to_owned)
                });
                let there = path.and_then(|path| Some((fs::read_to_string(&path).ok()?, path)));
                if let Some((text, path)) = there
                    && fs::remove_file(path).is_ok()
                {
                    model.give_up(&text);
                }
            }
            Step::Look => model.view.update(&mut model.cx, |v, cx| v.look(cx)),
            Step::Focus => at_once(&mut model.cx, vec![Focus.boxed_clone()]),
            Step::LookBack(n, goes) => model.look_back(n, goes),
            Step::Close => closes = model.close(),
        }
        if moves {
            let now = model.pictures();
            let is_same = |(id, address, height): &(EntityId, String, Option<u32>)| {
                let mut now = now.iter().filter(|now| (now.0, &now.1) == (*id, address));
                now.all(|now| now.2 == *height)
            };
            let same = pictures.iter().all(is_same);
            prop_assert!(same, "after step {n}, {name}: {pictures:?} became {now:?}");
        }
        model
            .check(closes)
            .map_err(|e| TestCaseError::fail(format!("after step {n}, {name}: {e}")))?;
    }
    // In the end everything can be closed, and is in a file.
    model.allow(true);
    for round in 0.. {
        prop_assert!(round < 12, "it can't be closed");
        if model.close() {
            break;
        }
        model.answer();
        wait(&mut model.cx);
    }
    model.check(true)?;
    single.quit();
    Ok(())
}
