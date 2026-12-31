//! What pieces said before, for a writer who wants something back.
//!
//! Each version is a Markdown file of its own. Those of `/Users/a/Writing/b.md` are
//! in the folder `Users/a/Writing/b.md` below the one for all of them, and are
//! called by when the piece was like that. So they can be found without Ovid.

use crate::file::{self, Version};
use crate::name::is_one;
use jiff::{Timestamp, tz::TimeZone};
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tempfile::NamedTempFile;

/// How long nothing more is kept by itself after a version was.
const EVERY: Duration = Duration::from_mins(10);

/// How a version is called. Finder shows a colon as a slash.
const NAME: &str = "%Y-%m-%d %H.%M.%S%.3f %z";

/// Where they are kept.
#[derive(Debug, Clone)]
pub struct Versions(PathBuf);

/// What a piece said at some time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Earlier {
    pub when: SystemTime,
    pub file: PathBuf,
}

impl Versions {
    pub fn new(folder: PathBuf) -> Self {
        Self(folder)
    }

    fn folder(&self, piece: &Path) -> PathBuf {
        self.0.join(piece.strip_prefix("/").unwrap_or(piece))
    }

    /// Those of `piece`, the newest first.
    pub fn of(&self, piece: &Path) -> Vec<Earlier> {
        let there = fs::read_dir(self.folder(piece)).into_iter().flatten();
        let version = |file: PathBuf| {
            let when = Timestamp::strptime(NAME, file.file_stem()?.to_str()?).ok()?;
            Some(Earlier {
                when: when.try_into().ok()?,
                file,
            })
        };
        let mut all: Vec<_> = there.flatten().filter_map(|e| version(e.path())).collect();
        all.sort_by_key(|version| std::cmp::Reverse(version.when));
        all
    }

    /// Keep `text`, which `piece` said at `when`.
    pub fn keep(&self, piece: &Path, text: &[u8], when: SystemTime) -> io::Result<()> {
        let folder = self.folder(piece);
        fs::create_dir_all(&folder)?;
        let is_this = |file: &Path| fs::read(file).is_ok_and(|there| there == text);
        let file = place(&folder, when, is_this)?;
        let mut new = NamedTempFile::new_in(&folder)?;
        new.write_all(text)?;
        new.persist(file)?;
        Ok(())
    }

    /// Keep what the file of `piece` holds, if that is still `known`. Otherwise
    /// it won't be replaced either.
    pub fn keep_file(&self, piece: &Path, known: Version) -> io::Result<()> {
        let when = fs::metadata(piece)?.modified()?;
        let (text, there) = file::read(piece)?;
        match there == known {
            true => self.keep(piece, &text, when),
            false => Ok(()),
        }
    }

    /// The same before each save, if nothing was kept for a while. So there is a
    /// version from before every longer pause, and nothing has to wait for one.
    pub fn before_save(&self, piece: &Path, known: Version) -> io::Result<()> {
        let is_recent = |version: &Earlier| {
            // The file is as old as the keeping of it, and not as what it says.
            let kept = version.file.metadata().and_then(|file| file.modified());
            kept.is_ok_and(|kept| kept.elapsed().is_ok_and(|ago| ago < EVERY))
        };
        match self.of(piece).iter().any(is_recent) {
            true => Ok(()),
            false => self.keep_file(piece, known),
        }
    }

    /// The file that was at `from` is at `to` now, and its versions go with it. Any
    /// that are there already are of a file that is gone, and stay.
    pub fn move_along(&self, from: &Path, to: &Path) -> io::Result<()> {
        let folder = self.folder(to);
        // The oldest first, so that any that have to be later stay in order.
        for version in self.of(from).into_iter().rev() {
            fs::create_dir_all(&folder)?;
            let is_this = |file: &Path| is_one(file, &version.file);
            fs::rename(&version.file, place(&folder, version.when, is_this)?)?;
        }
        Ok(())
    }
}

/// Where in `folder` a version from `when` can be, or is already. Files that were
/// unpacked together are all from one moment, so it may have to be a little later.
fn place(folder: &Path, when: SystemTime, is_this: impl Fn(&Path) -> bool) -> io::Result<PathBuf> {
    let mut when = Timestamp::try_from(when).map_err(io::Error::other)?;
    loop {
        let name = when.to_zoned_datetime(TimeZone::system()).strftime(NAME);
        let file = folder.join(format!("{name}.md"));
        if !file.exists() || is_this(&file) {
            return Ok(file);
        }
        when += Duration::from_millis(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn ago(minutes: u64) -> SystemTime {
        SystemTime::now() - Duration::from_mins(minutes)
    }

    /// Have the file at `path` be from `then`.
    fn age(path: &Path, then: SystemTime) {
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(then).unwrap();
    }

    fn said(versions: &Versions, piece: &Path) -> Vec<String> {
        let read = |version: &Earlier| fs::read_to_string(&version.file).unwrap();
        versions.of(piece).iter().map(read).collect()
    }

    /// Save `text` as Ovid does.
    fn save(versions: &Versions, piece: &Path, text: &str) {
        let (_, known) = file::read(piece).unwrap();
        versions.before_save(piece, known).unwrap();
        fs::write(piece, text).unwrap();
    }

    fn a_piece(text: &str) -> (TempDir, PathBuf, Versions) {
        let folder = TempDir::new().unwrap();
        let piece = folder.path().join("文章/一篇.md");
        fs::create_dir_all(piece.parent().unwrap()).unwrap();
        fs::write(&piece, text).unwrap();
        let versions = Versions::new(folder.path().join("versions"));
        (folder, piece, versions)
    }

    #[test]
    fn a_save_keeps_what_was_there_before_a_pause() {
        let (_folder, piece, versions) = a_piece("昨天");
        let yesterday = SystemTime::UNIX_EPOCH + Duration::from_millis(1_798_000_000_120);
        age(&piece, yesterday);
        save(&versions, &piece, "昨天，今");
        save(&versions, &piece, "昨天，今天");
        assert_eq!(said(&versions, &piece), ["昨天"], "only one of a stretch");
        let [first] = &versions.of(&piece)[..] else {
            panic!("one");
        };
        assert_eq!(first.when, yesterday);

        // A longer time later.
        age(&first.file, ago(11));
        age(&piece, ago(5));
        save(&versions, &piece, "明天");
        assert_eq!(said(&versions, &piece), ["昨天，今天", "昨天"]);
    }

    /// Files that are unpacked together, or on some disks, are all from one moment.
    #[test]
    fn versions_from_one_moment_are_all_kept() {
        let (folder, piece, versions) = a_piece("");
        let to = folder.path().join("别处.md");
        let when = ago(30);
        for text in ["甲", "乙", "甲"] {
            versions.keep(&piece, text.as_bytes(), when).unwrap();
        }
        versions.keep(&to, "丙".as_bytes(), when).unwrap();
        versions.move_along(&piece, &to).unwrap();
        // The same words are kept once, and the later ones are still the later.
        assert_eq!(said(&versions, &to), ["乙", "甲", "丙"]);
    }

    #[test]
    fn an_older_file_that_comes_back_is_one_of_a_stretch() {
        let (_folder, piece, versions) = a_piece("甲");
        age(&piece, ago(30));
        save(&versions, &piece, "乙");
        age(&versions.of(&piece)[0].file, ago(11));
        fs::write(&piece, "以前的").unwrap();
        age(&piece, ago(120));
        save(&versions, &piece, "丙");
        save(&versions, &piece, "丁");
        assert_eq!(said(&versions, &piece), ["甲", "以前的"]);
    }

    #[test]
    fn what_isnt_replaced_isnt_kept() {
        let (_folder, piece, versions) = a_piece("甲");
        let known = Version::of("甲".as_bytes());
        fs::write(&piece, "别处改的").unwrap();
        versions.before_save(&piece, known).unwrap();
        assert!(versions.of(&piece).is_empty());
    }

    #[test]
    fn the_name_of_a_version_says_when() {
        let (_folder, piece, versions) = a_piece("");
        let when = SystemTime::UNIX_EPOCH + Duration::from_millis(1_798_000_000_120);
        versions.keep(&piece, b"a", when).unwrap();
        let [version] = &versions.of(&piece)[..] else {
            panic!("one");
        };
        assert_eq!(version.when, when);
        // In Shanghai that is 2026-12-23 12.26.40.120 +0800.md.
        let name = version.file.file_name().unwrap().to_str().unwrap();
        assert!(
            name.starts_with("2026-12-2") && name.ends_with(".md"),
            "{name}"
        );
    }

    #[test]
    fn versions_go_where_the_piece_goes() {
        let (folder, piece, versions) = a_piece("");
        let to = folder.path().join("别处/名字.md");
        versions.keep(&piece, b"1", ago(30)).unwrap();
        versions.keep(&piece, b"3", ago(10)).unwrap();
        // Of another piece that had that name.
        versions.keep(&to, b"2", ago(20)).unwrap();
        versions.move_along(&piece, &to).unwrap();
        assert!(versions.of(&piece).is_empty());
        assert_eq!(said(&versions, &to), ["3", "2", "1"]);
        // To the same name in other capitals, which may be the same folder.
        let again = folder.path().join("别处/名字.MD");
        versions.move_along(&to, &again).unwrap();
        assert_eq!(said(&versions, &again), ["3", "2", "1"]);
    }
}
