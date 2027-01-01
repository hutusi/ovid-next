//! Things done in any order, with saves left halfway.

use super::pictures::paste_picture;
use super::versions::said;
use super::*;
use gpui::Focusable as _;
use ovid_library::file::{Expected, Version};
use proptest::prelude::*;
use proptest::test_runner::{TestCaseError, TestRunner};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Start {
    File,
    /// On a file another app has changed, so that the writer is asked.
    Conflict,
    /// On a name with no file yet.
    New,
    Untitled,
    /// In the library, where it gets a file by itself.
    InLibrary,
}

#[derive(Debug, Clone)]
enum Step {
    Type(&'static str),
    /// `x` stands for a character that only this step has.
    Compose(&'static str),
    /// The input method leaves what it shows as text.
    Accept,
    Do(&'static str),
    PastePicture,
    /// Let some tasks run, which may leave a save halfway.
    Run(usize),
    Pass(u64),
    DiskFails(bool),
    /// Another app writes one of the files, or removes it. The third one is
    /// the one that Ovid has named.
    Write(usize),
    Remove(usize),
    /// The library has seen that something changed in its folder.
    CatchUp,
    /// Answer the panel that asks for a place, if it is open.
    Choose(Option<usize>),
    /// Press one of the answers there are, if any.
    Press(usize),
    /// Look for these words, to put the others in their place.
    Find(&'static str, &'static str),
    /// Press a button of the panel for that, if it is open.
    Replace(&'static str),
    /// Go back to one of the latest versions.
    GoBack(&'static str),
    Close,
    /// Ovid ends, told to or not, and is started again.
    End {
        told: bool,
    },
}

fn step() -> impl Strategy<Value = Step> {
    let commands = vec![
        "ovid::Save",
        "editor::Undo",
        "editor::Redo",
        "editor::SelectAll",
        "editor::Backspace",
        "editor::Newline",
        "editor::Link",
        "editor::Heading",
        "editor::Quote",
        "editor::Paste",
        "editor::Left",
    ];
    prop_oneof![
        4 => prop::sample::select(vec!["写", "a", " ", "作。"]).prop_map(Step::Type),
        4 => prop::sample::select(vec!["x", "xie", "写", ""]).prop_map(Step::Compose),
        2 => Just(Step::Accept),
        4 => Just(Step::Do("ovid::Save")),
        6 => prop::sample::select(commands).prop_map(Step::Do),
        2 => Just(Step::PastePicture),
        6 => (1usize..4).prop_map(Step::Run),
        3 => (1u64..1500).prop_map(Step::Pass),
        1 => any::<bool>().prop_map(Step::DiskFails),
        2 => (0usize..3).prop_map(Step::Write),
        1 => (0usize..3).prop_map(Step::Remove),
        2 => Just(Step::CatchUp),
        3 => prop::option::weighted(0.8, 0usize..2).prop_map(Step::Choose),
        3 => (0usize..3).prop_map(Step::Press),
        2 => (
            prop::sample::select(vec!["写", "a", "原", "别处"]),
            prop::sample::select(vec!["画", "", "写作", "# "]),
        ).prop_map(|(words, with)| Step::Find(words, with)),
        3 => prop::sample::select(vec!["replace_one", "replace_all", "leave_replace"])
            .prop_map(Step::Replace),
        2 => prop::sample::select(vec!["version 1", "version 2"]).prop_map(Step::GoBack),
        1 => Just(Step::Close),
        2 => any::<bool>().prop_map(|told| Step::End { told }),
    ]
}

/// What a word being composed has in place of `x`, in step `n`.
pub fn own_character(n: usize) -> char {
    char::from_u32(0x4e00 + n as u32).unwrap()
}

/// The answers, those first that keep the page.
const ANSWERS: [&str; 5] = [
    "write_again",
    "replace",
    "keep_mine",
    "elsewhere",
    "use_other",
];

fn answers(cx: &mut VisualTestContext) -> Vec<&'static str> {
    cx.run_until_parked();
    let mut there = ANSWERS.to_vec();
    there.retain(|&answer| cx.debug_bounds(answer).is_some());
    there
}

/// A window, the files it may write, and what should be so of them.
struct Model {
    view: Entity<PieceView>,
    cx: VisualTestContext,
    journals: PathBuf,
    home: Option<PathBuf>,
    paths: Vec<PathBuf>,
    /// Which of them Ovid has named.
    named: Option<usize>,
    /// What each file held when Ovid last read or wrote it, and when anyone
    /// last did.
    known: Vec<Option<String>>,
    now: Vec<Option<String>>,
    /// What the writer has agreed to replace.
    agreed: Vec<Expected>,
    versions: Versions,
    /// The page whenever a word was accepted. Only then may the characters
    /// of that word be in the text.
    accepted: String,
}

fn held(paths: &[PathBuf]) -> Vec<Option<String>> {
    let read = |path| fs::read_to_string(path).ok();
    paths.iter().map(read).collect()
}

impl Model {
    fn look(&mut self) {
        self.now = held(&self.paths);
    }

    /// Ovid gives a new piece a file, and renames it with its first line.
    fn see_name(&mut self) {
        let path = self
            .view
            .read_with(&self.cx, |v, _| v.path().map(Path::to_owned));
        let Some(path) = path.filter(|path| !self.paths.contains(path)) else {
            return;
        };
        if let Some(n) = self.named {
            self.paths[n] = path;
        } else {
            self.named = Some(self.paths.len());
            self.paths.push(path);
            self.known.push(None);
            self.now.push(None);
        }
    }

    fn file(&self, n: usize) -> Option<PathBuf> {
        let n = if n == 2 { self.named } else { Some(n) };
        n.map(|n| self.paths[n].clone())
    }

    fn accept(&mut self) {
        self.accepted += &page(&self.view, &mut self.cx);
        let editor = self.view.read_with(&self.cx, |v, _| v.editor().clone());
        editor.update_in(&mut self.cx, |e, window, cx| e.unmark_text(window, cx));
    }

    fn choose(&mut self, place: Option<usize>) {
        let path = place.map(|n| self.paths[n].clone());
        self.agreed.push(Expected::Nothing);
        self.cx.simulate_new_path_selection(move |_| path);
    }

    /// Give an answer, having read what the window says.
    fn press(&mut self, answer: &'static str) {
        let about = self.view.read_with(&self.cx, |v, _| v.asks_about());
        match answer {
            "keep_mine" | "replace" => self.agreed.push(Expected::Version(about.unwrap())),
            "write_again" => self.agreed.push(Expected::Nothing),
            _ => {}
        }
        // A word that isn't finished is no text yet.
        let text = |v: &PieceView, cx: &gpui::App| v.editor().read(cx).snapshot().text();
        let page = self.view.read_with(&self.cx, text);
        press(answer, &mut self.cx);
        let taken = |v: &PieceView| (!v.has_trouble()).then(|| v.path().map(Path::to_owned));
        if answer == "use_other"
            && let Some(path) = self.view.read_with(&self.cx, |v, _| taken(v)).flatten()
        {
            let n = self.paths.iter().position(|p| *p == path).unwrap();
            self.known[n] = self.now[n].clone();
            assert!(
                said(&self.versions, &path).contains(&page),
                "{page:?} is gone"
            );
        }
    }

    fn go_back(&mut self, version: &'static str) {
        self.view.update_in(&mut self.cx, |v, window, cx| {
            // The command waits for the end of a word.
            if !v.editor().read(cx).is_composing() {
                v.show_versions(window, cx);
            }
        });
        self.cx.run_until_parked();
        if self.cx.debug_bounds(version).is_none() {
            self.view.update_in(&mut self.cx, PieceView::leave_versions);
            return;
        }
        let before = page(&self.view, &mut self.cx);
        press(version, &mut self.cx);
        press("go_back", &mut self.cx);
        let path = self
            .view
            .read_with(&self.cx, |v, _| v.path().unwrap().to_owned());
        assert!(said(&self.versions, &path).contains(&before));
    }

    fn find(&mut self, words: &'static str, with: &'static str) {
        self.view.update_in(&mut self.cx, |v, window, cx| {
            // As above.
            if v.is_composing(cx) {
                return;
            }
            v.find(window, cx);
            let fields = v.finding().unwrap().read(cx).fields().map(Clone::clone);
            for (field, text) in fields.iter().zip([words, with]) {
                field.update(cx, |f, cx| f.set_value(text, window, cx));
            }
            // The writer goes on writing while the panel is open.
            window.focus(&v.editor().focus_handle(cx), cx);
        });
    }

    fn replace(&mut self, button: &'static str) {
        self.cx.run_until_parked();
        if self.cx.debug_bounds(button).is_none() {
            return;
        }
        let state = |v: &PieceView, cx: &gpui::App| {
            let e = v.editor().read(cx);
            (e.is_composing(), e.text())
        };
        let (composes, before) = self.view.read_with(&self.cx, state);
        press(button, &mut self.cx);
        let (_, after) = self.view.read_with(&self.cx, state);
        assert!(!composes || after == before, "a word was not left alone");
    }

    fn catch_up(&mut self) {
        let (path, takes) = self.view.read_with(&self.cx, |v, cx| {
            let e = v.editor().read(cx);
            (
                v.path().map(Path::to_owned),
                !e.is_dirty() && !e.is_composing(),
            )
        });
        self.view.update(&mut self.cx, PieceView::catch_up);
        let n = self.paths.iter().position(|p| Some(p) == path.as_ref());
        if let Some(n) = n.filter(|&n| takes && self.now[n].is_some()) {
            self.known[n] = self.now[n].clone();
        }
    }

    /// Ovid ends, with whatever it was doing, and is started again.
    fn end(mut self, told: bool) -> Result<Self, TestCaseError> {
        if told {
            self.view.update(&mut self.cx, |v, cx| v.end(cx));
            self.check(false)?;
        }
        let (text, path, saved) = self.view.read_with(&self.cx, |v, cx| {
            v.journal().finish();
            let e = v.editor().read(cx);
            let path = v.path().map(Path::to_owned);
            (e.snapshot().text(), path, !e.is_dirty())
        });
        self.cx.update(|window, _| window.remove_window());
        drop(self.view);
        if self.cx.did_prompt_for_new_path() {
            self.cx.simulate_new_path_selection(|_| None);
        }
        // A save that was under way just made it.
        self.cx.run_until_parked();
        self.now = held(&self.paths);

        let mut app = self.cx.cx.clone();
        let left = open_left(&self.journals, self.home.as_deref(), &mut app);
        let came_back = left.is_some();
        let (view, cx, knew) = left.unwrap_or_else(|| {
            let journal = Journal::new(&self.journals);
            // Not `app`, which is still lent to what might have been left.
            let (view, cx) = open_with(
                path.as_deref(),
                self.home.as_deref(),
                journal,
                &mut self.cx.cx,
            );
            (view, cx, None)
        });
        prop_assert!(!(saved && came_back), "{text:?} was saved, and came back");
        let place = view.read_with(cx, |v, _| v.path().map(Path::to_owned));
        prop_assert!(!came_back || place == path, "{path:?} became {place:?}");
        let now = page(&view, cx);
        prop_assert!(
            now == text || !came_back && (saved || text.trim().is_empty()),
            "{text:?} came back as {now:?}"
        );
        let window = cx.update(|window, _| window.window_handle());
        let cx = VisualTestContext::from_window(window, cx);
        if let Some(n) = self.paths.iter().position(|p| Some(p) == path.as_ref()) {
            if !came_back {
                self.known[n] = self.now[n].clone();
            } else if knew.is_none() {
                // Ovid may have ended before it knew that it had made the file.
                self.known[n] = None;
            }
        }
        Ok(Self { view, cx, ..self })
    }

    /// Check what Ovid has done to the files since the last look, and that
    /// what it says of the page is so. `closes`: the window would close.
    fn check(&mut self, closes: bool) -> Result<(), TestCaseError> {
        self.see_name();
        let before = std::mem::take(&mut self.now);
        self.look();
        for (n, before) in before.iter().enumerate() {
            let now = &self.now[n];
            if before == now {
                continue;
            }
            let replaced = match before {
                Some(text) => Expected::Version(Version::of(text.as_bytes())),
                None => Expected::Nothing,
            };
            prop_assert!(
                *before == self.known[n] || self.agreed.contains(&replaced),
                "{before:?} was replaced by {now:?}, and nobody asked"
            );
            prop_assert!(now.is_some(), "a file was removed: {before:?}");
            if *before != self.known[n]
                && let Some(text) = before
            {
                let kept = said(&self.versions, &self.paths[n]);
                prop_assert!(kept.contains(text), "{text:?} isn't in {kept:?}");
            }
            self.known[n] = now.clone();
        }
        let (clean, text, path) = self.view.read_with(&self.cx, |v, cx| {
            let e = v.editor().read(cx);
            let path = v.path().map(Path::to_owned);
            (!e.is_dirty(), e.snapshot().text(), path)
        });
        let mut words = text
            .chars()
            .filter(|c| (own_character(0)..own_character(64)).contains(c));
        prop_assert!(
            words.all(|c| self.accepted.contains(c)),
            "{text:?} has a word that was never accepted"
        );
        if clean || closes {
            let n = path.and_then(|path| self.paths.iter().position(|p| *p == path));
            // Another app may have written those very words.
            if let Some(n) = n.filter(|&n| self.now[n].as_ref() == Some(&text)) {
                self.known[n] = Some(text.clone());
            }
            let held = n.and_then(|n| self.known[n].as_ref());
            prop_assert!(
                held == Some(&text) || held.is_none() && text.trim().is_empty(),
                "{text:?} is called saved, but {held:?} was"
            );
        }
        Ok(())
    }
}

/// A page that counts as saved is what the file holds, another app's words
/// are only replaced if the writer was asked about those very words, and
/// everything ends up in a file.
/// `PROPTEST_CASES=5000` looks further.
#[test]
fn a_page_called_saved_is_saved() {
    let start = vec![
        Start::File,
        Start::Conflict,
        Start::New,
        Start::Untitled,
        Start::InLibrary,
    ];
    let start = prop::sample::select(start);
    let cases = (start, prop::collection::vec(step(), 1..40));
    if let Err(e) = TestRunner::default().run(&cases, |(start, steps)| play(start, steps)) {
        panic!("{e}");
    }
}

fn play(start: Start, mut steps: Vec<Step>) -> Result<(), TestCaseError> {
    let folder = TempDir::new().unwrap();
    // Names that no first line here can give.
    let paths: Vec<_> = ["file.md", "other.md", "last.md"]
        .map(|name| folder.path().join(name))
        .into();
    if matches!(start, Start::File | Start::Conflict) {
        fs::write(&paths[0], "原文").unwrap();
    }
    if start == Start::Conflict {
        let asked = [Step::Type("写"), Step::Write(0), Step::Pass(1100)];
        steps.splice(..0, asked);
    }
    let (journals, kept) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let mut single = TestAppContext::single();
    single.update(gpui_kit::init);
    let versions = keep_versions(kept.path(), &mut single);
    let first = !matches!(start, Start::Untitled | Start::InLibrary);
    let first = first.then_some(paths[0].as_path());
    let home = (start == Start::InLibrary).then(|| folder.path().to_owned());
    let journal = Journal::new(journals.path());
    let (view, cx) = open_with(first, home.as_deref(), journal, &mut single);
    let window = cx.update(|window, _| window.window_handle());
    cx.write_to_clipboard(ClipboardItem::new_string("贴".into()));
    let mut model = Model {
        view,
        cx: VisualTestContext::from_window(window, cx),
        journals: journals.path().to_owned(),
        home,
        paths,
        named: None,
        known: vec![],
        now: vec![],
        agreed: vec![],
        versions,
        accepted: String::new(),
    };
    model.look();
    model.known = model.now.clone();

    let mut fails = false;
    for (n, step) in steps.into_iter().enumerate() {
        let name = format!("{step:?}");
        let mut closes = false;
        match step {
            Step::Type(text) => commit(&model.view, text, &mut model.cx),
            Step::Compose(text) => {
                let text = text.replace('x', &own_character(n).to_string());
                compose(&model.view, &text, &mut model.cx);
            }
            Step::Accept => model.accept(),
            Step::Do(name) => {
                let action = model.cx.update(|_, cx| cx.build_action(name, None));
                at_once(&mut model.cx, vec![action.unwrap()]);
            }
            Step::PastePicture => {
                let text = model.cx.read_from_clipboard().unwrap();
                paste_picture(1, &mut model.cx);
                model.cx.write_to_clipboard(text);
            }
            Step::Run(tasks) => {
                for _ in 0..tasks {
                    model.cx.executor().tick();
                }
            }
            Step::Pass(ms) => model.cx.executor().advance_clock(Duration::from_millis(ms)),
            Step::DiskFails(now) => {
                fails = now;
                allow(folder.path(), !fails);
            }
            Step::Write(file) => {
                let Some(file) = model.file(file) else {
                    continue;
                };
                allow(folder.path(), true);
                fs::write(file, format!("别处 {n}")).unwrap();
                allow(folder.path(), !fails);
                model.look();
            }
            Step::Remove(file) => {
                let Some(file) = model.file(file) else {
                    continue;
                };
                allow(folder.path(), true);
                let _ = fs::remove_file(file);
                allow(folder.path(), !fails);
                model.look();
            }
            Step::CatchUp => model.catch_up(),
            Step::Choose(place) => {
                if model.cx.did_prompt_for_new_path() {
                    model.choose(place);
                }
            }
            Step::Press(n) => {
                let there = answers(&mut model.cx);
                if let Some(answer) = there.get(n % there.len().max(1)) {
                    model.press(answer);
                }
            }
            Step::Find(words, with) => model.find(words, with),
            Step::Replace(button) => model.replace(button),
            Step::GoBack(version) => model.go_back(version),
            Step::Close => closes = may_close(&model.view, &mut model.cx),
            Step::End { told } => model = model.end(told)?,
        }
        model
            .check(closes)
            .map_err(|e| TestCaseError::fail(format!("after step {n}, {name}: {e}")))?;
    }

    // However it went, everything is saved by itself in the end, or the
    // writer is asked and can answer.
    allow(folder.path(), true);
    model.accept();
    for round in 0.. {
        for _ in 0..3 {
            wait(&mut model.cx);
        }
        model.check(false)?;
        let (dirty, path) = model.view.read_with(&model.cx, |v, cx| {
            (v.editor().read(cx).is_dirty(), v.path().is_some())
        });
        let nothing = page(&model.view, &mut model.cx).trim().is_empty();
        // An empty page in the library needs no file.
        if path && !dirty || model.home.is_some() && !path && nothing {
            break;
        }
        let there = answers(&mut model.cx);
        prop_assert!(round < 8, "no way out, with {there:?}");
        if model.cx.did_prompt_for_new_path() {
            model.choose(Some(2));
        } else if let Some(answer) = there.first() {
            model.press(answer);
        } else {
            prop_assert!(!path, "it isn't saved, and the writer isn't told");
            at_once(&mut model.cx, vec![Box::new(Save)]);
        }
    }
    single.quit();
    Ok(())
}
