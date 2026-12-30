//! Words that are in no file yet, kept where a crash can't take them.
//!
//! Each window has a journal: a file of its own with the text of its piece, for
//! as long as that isn't saved. An Ovid that ends early leaves its journals
//! behind, and the next one opens them.

use crate::{Buffer, Snapshot};
use std::fs::{self, File};
use std::io::{self, BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};

/// How long a change waits to be written, together with those that follow it.
/// This is what a crash can cost.
const PACE: Duration = Duration::from_millis(250);

/// What a journal starts with, and what its name ends with.
const MAGIC: &[u8] = b"OVID1";
const EXTENSION: &str = "unsaved";

/// Words that aren't saved, and where they belong.
#[derive(Debug, Clone)]
pub struct Unsaved {
    /// The piece's file, if it has one.
    pub file: Option<PathBuf>,
    /// A hash of what that file held when Ovid last read or wrote it. `None` if
    /// there was no file, and never 0.
    pub version: Option<u64>,
    pub text: Snapshot,
}

impl Unsaved {
    fn write(&self, to: &Path) -> io::Result<()> {
        // A path that isn't UTF-8 can't be kept. The words still are, and come
        // back as a piece without a file.
        let file = self.file.as_deref().and_then(Path::to_str);
        let file = file.unwrap_or_default();
        let new = to.with_extension("tmp");
        let mut out = BufWriter::new(File::create(&new)?);
        out.write_all(MAGIC)?;
        out.write_all(&self.version.unwrap_or(0).to_le_bytes())?;
        out.write_all(&(file.len() as u64).to_le_bytes())?;
        out.write_all(file.as_bytes())?;
        for chunk in self.text.saved_chunks() {
            out.write_all(chunk)?;
        }
        out.into_inner()?.sync_all()?;
        fs::rename(new, to)?;
        // The new name has to outlast a power cut too.
        File::open(to.parent().unwrap_or(to))?.sync_all()
    }

    fn read(from: &Path) -> Option<Self> {
        let bytes = fs::read(from).ok()?;
        let (version, rest) = bytes.strip_prefix(MAGIC)?.split_first_chunk()?;
        let (length, rest) = rest.split_first_chunk()?;
        let length = usize::try_from(u64::from_le_bytes(*length)).ok()?;
        let (file, text) = rest.split_at_checked(length)?;
        let file = std::str::from_utf8(file).ok()?;
        Some(Self {
            file: (!file.is_empty()).then(|| file.into()),
            version: Some(u64::from_le_bytes(*version)).filter(|&v| v != 0),
            text: Buffer::open(text).ok()?.snapshot(),
        })
    }

    /// Whether nothing would be lost without it: a crash can come between a
    /// save and the end of the journal.
    fn is_needless(&self) -> bool {
        let held = self.file.as_ref().and_then(|file| fs::read(file).ok());
        held.is_some_and(|held| held == self.text.bytes())
            || self.file.is_none() && self.text.text().trim().is_empty()
    }
}

/// A window's journal, written by a thread of its own, so that nobody who
/// types waits for the disk.
#[derive(Clone)]
pub struct Journal {
    asks: Sender<Ask>,
}

enum Ask {
    Keep(Option<Unsaved>),
    Finish(Sender<()>),
}

impl Journal {
    /// A new one in `folder`.
    pub fn new(folder: &Path) -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let now = now.map_or(0, |d| d.as_nanos());
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        Self::at(folder.join(format!("{now:x}-{n}.{EXTENSION}")))
    }

    fn at(path: PathBuf) -> Self {
        let (asks, asked) = channel();
        std::thread::spawn(move || run(&path, &asked));
        Self { asks }
    }

    /// Keep `unsaved` instead of what was there before, or nothing once it is
    /// all in the file. Returns at once.
    pub fn keep(&self, unsaved: Option<Unsaved>) {
        let _ = self.asks.send(Ask::Keep(unsaved));
    }

    /// Wait until the journal is as asked for.
    pub fn finish(&self) {
        let (done, wait) = channel();
        let _ = self.asks.send(Ask::Finish(done));
        let _ = wait.recv();
    }
}

fn run(path: &Path, asked: &Receiver<Ask>) {
    // What to do next, and when.
    let mut next: Option<(Option<Unsaved>, Instant)> = None;
    loop {
        let wait = match &next {
            Some((_, due)) => due.saturating_duration_since(Instant::now()),
            None => Duration::MAX,
        };
        let ask = asked.recv_timeout(wait);
        if let Ok(Ask::Keep(unsaved)) = ask {
            let due = next.map_or_else(|| Instant::now() + PACE, |(_, due)| due);
            next = Some((unsaved, due));
            continue;
        }
        // If the disk is full, the next change tries again.
        let _ = match next.take() {
            Some((Some(unsaved), _)) => unsaved.write(path),
            Some((None, _)) => fs::remove_file(path),
            None => Ok(()),
        };
        match ask {
            Ok(Ask::Finish(done)) => drop(done),
            Err(RecvTimeoutError::Disconnected) => return,
            _ => {}
        }
    }
}

/// Says that this Ovid is running, so that no other one takes its journals as
/// left behind.
pub struct Hold {
    _lock: File,
    opening: PathBuf,
}

/// Take hold of `folder`, and of the journals left behind there, the latest one
/// last. While another Ovid is running, none are.
pub fn take(folder: &Path) -> io::Result<(Hold, Vec<(Journal, Unsaved)>)> {
    fs::create_dir_all(folder)?;
    let mut lock = File::options();
    let lock = lock.create(true).truncate(false).write(true);
    let lock = lock.open(folder.join("lock"))?;
    let opening = folder.join("opening");
    let mut left = vec![];
    if lock.try_lock().is_ok() {
        // If the mark is still there, the last Ovid ended while it opened them,
        // perhaps because of what is in them. This one goes without, or none
        // would ever start.
        if fs::remove_file(&opening).is_err() {
            left = left_in(folder)?;
            if !left.is_empty() {
                fs::write(&opening, "")?;
            }
        }
        lock.unlock()?;
    }
    lock.lock_shared()?;
    let hold = Hold {
        _lock: lock,
        opening,
    };
    Ok((hold, left))
}

impl Hold {
    /// The journals that were left behind are on screen, and all is well.
    pub fn opened(&self) {
        let _ = fs::remove_file(&self.opening);
    }
}

fn left_in(folder: &Path) -> io::Result<Vec<(Journal, Unsaved)>> {
    let mut left = vec![];
    for entry in fs::read_dir(folder)?.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "tmp") {
            // Ovid ended while it wrote this one.
            let _ = fs::remove_file(path);
            continue;
        }
        if path.extension().is_none_or(|e| e != EXTENSION) {
            continue;
        }
        let Some(unsaved) = Unsaved::read(&path) else {
            continue;
        };
        if unsaved.is_needless() {
            let _ = fs::remove_file(path);
        } else {
            let written = entry.metadata().and_then(|m| m.modified()).ok();
            left.push((written, path, unsaved));
        }
    }
    left.sort_by_key(|(written, ..)| *written);
    let left = left.into_iter();
    Ok(left.map(|(_, path, u)| (Journal::at(path), u)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn unsaved(file: Option<&Path>, version: Option<u64>, text: &str) -> Unsaved {
        Unsaved {
            file: file.map(Path::to_owned),
            version,
            text: Buffer::open(text.as_bytes()).unwrap().snapshot(),
        }
    }

    /// The journals in `folder`, however they came there.
    fn texts(folder: &Path) -> Vec<String> {
        let all = fs::read_dir(folder).unwrap().map(|e| e.unwrap().path());
        let mut all: Vec<_> = all
            .filter(|path| path.extension().is_some_and(|e| e == EXTENSION))
            .filter_map(|path| Some(Unsaved::read(&path)?.text.text()))
            .collect();
        all.sort();
        all
    }

    fn left(folder: &Path) -> Vec<(Option<PathBuf>, Option<u64>, String)> {
        let (hold, left) = take(folder).unwrap();
        hold.opened();
        let left = left.into_iter();
        left.map(|(_, u)| (u.file, u.version, u.text.text()))
            .collect()
    }

    #[test]
    fn every_byte_comes_back() {
        let d = TempDir::new().unwrap();
        let at = d.path().join("a");
        let file = d.path().join("一篇.md");
        let text = "\u{feff}没写完 \u{feff}\r\n\r";
        unsaved(Some(&file), Some(7), text).write(&at).unwrap();
        let back = Unsaved::read(&at).unwrap();
        assert_eq!((back.file, back.version), (Some(file), Some(7)));
        assert_eq!(back.text.bytes(), text.as_bytes());
        // Cut short before the text, or something else, it is none.
        let whole = fs::read(&at).unwrap();
        for n in 0..whole.len() - text.len() {
            fs::write(&at, &whole[..n]).unwrap();
            assert!(Unsaved::read(&at).is_none(), "{n}");
        }
        fs::write(&at, "something else").unwrap();
        assert!(Unsaved::read(&at).is_none());
    }

    #[test]
    fn the_newest_text_is_kept_until_it_is_saved() {
        let d = TempDir::new().unwrap();
        let journal = Journal::new(d.path());
        for n in 0..100 {
            journal.keep(Some(unsaved(None, None, &n.to_string())));
        }
        journal.finish();
        assert_eq!(texts(d.path()), ["99"]);
        journal.keep(Some(unsaved(None, None, "more")));
        journal.keep(None);
        journal.finish();
        assert_eq!(texts(d.path()), [""; 0]);
        // By itself, without anyone waiting for it.
        journal.keep(Some(unsaved(None, None, "a")));
        while texts(d.path()) != ["a"] {
            std::thread::yield_now();
        }
        // And when the window closes before that.
        journal.keep(Some(unsaved(None, None, "b")));
        drop(journal);
        while texts(d.path()) != ["b"] {
            std::thread::yield_now();
        }
    }

    #[test]
    fn what_was_left_behind_is_found() {
        let d = TempDir::new().unwrap();
        let folder = d.path().join("new");
        assert_eq!(left(&folder), []);
        let keep = |file: Option<&Path>, version, text| {
            let journal = Journal::new(&folder);
            journal.keep(Some(unsaved(file, version, text)));
            journal.finish();
        };
        let (a, gone) = (d.path().join("a.md"), d.path().join("gone.md"));
        fs::write(&a, "saved").unwrap();
        keep(Some(&a), Some(1), "saved");
        keep(None, None, " \n");
        // All that was in these files has been deleted, but not saved.
        keep(Some(&gone), Some(1), "");
        keep(Some(&a), None, "");
        keep(Some(&a), Some(1), "SAVED");
        keep(None, None, "没有文件");
        fs::write(folder.join("half.tmp"), "OVID1").unwrap();
        fs::write(folder.join("odd.unsaved"), "something else").unwrap();
        let want = [
            (Some(gone), Some(1), String::new()),
            (Some(a.clone()), None, String::new()),
            (Some(a), Some(1), "SAVED".into()),
            (None, None, "没有文件".into()),
        ];
        assert_eq!(left(&folder), want);
        assert_eq!(left(&folder), want, "until it is saved");
        assert_eq!(texts(&folder).len(), 4, "the needless ones are gone");
        assert!(!folder.join("half.tmp").exists(), "nor is half of one kept");
    }

    #[test]
    fn a_running_ovid_keeps_its_journals() {
        let d = TempDir::new().unwrap();
        let (first, _) = take(d.path()).unwrap();
        let journal = Journal::new(d.path());
        journal.keep(Some(unsaved(None, None, "a")));
        journal.finish();
        let (second, found) = take(d.path()).unwrap();
        assert!(found.is_empty());
        drop(first);
        assert_eq!(left(d.path()), [], "the second one still runs");
        drop(second);
        assert_eq!(left(d.path()).len(), 1);
    }

    /// Or what ended Ovid would end it at every start.
    #[test]
    fn what_could_not_be_opened_is_left_out_once() {
        let d = TempDir::new().unwrap();
        let journal = Journal::new(d.path());
        journal.keep(Some(unsaved(None, None, "a")));
        journal.finish();
        let start = || take(d.path()).unwrap().1.len();
        assert_eq!([start(), start(), start()], [1, 0, 1]);
    }
}
