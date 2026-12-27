//! Reading and saving one file without losing what is in it.
//!
//! A save writes a new file beside the old one and then takes its place, so
//! a crash or a full disk leaves the old file whole. If another app has
//! changed the file since it was read, it is left as it is and the writer
//! chooses.

use std::fs::{self, File, Permissions};
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use tempfile::NamedTempFile;

/// What a file held when it was last read or saved, as a hash (FNV-1a) that
/// is the same in every Ovid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version(pub u64);

impl Version {
    pub fn of(bytes: &[u8]) -> Self {
        Self(bytes.iter().fold(0xcbf29ce484222325, |hash, &byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        }))
    }
}

/// What a save should find where it writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expected {
    /// What was last read or saved.
    Version(Version),
    /// No file yet: the piece is new.
    Nothing,
}

#[derive(Debug)]
pub enum SaveError {
    /// Another app changed the file since it was read, or made it. This is
    /// what it holds now, for the writer to decide about.
    Changed(Version),
    /// The file is gone; writing it again is for the writer to decide.
    Missing,
    Io(io::Error),
}

impl From<io::Error> for SaveError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

pub fn read(path: &Path) -> io::Result<(Vec<u8>, Version)> {
    let bytes = fs::read(path)?;
    let version = Version::of(&bytes);
    Ok((bytes, version))
}

/// Replace what `path` holds with `bytes`, if it still holds `expected`.
///
/// The file keeps its permissions, Finder tags and creation date, and a link
/// to a file stays a link. A new file is as open as any other new file.
pub fn save(path: &Path, bytes: &[u8], expected: Expected) -> Result<Version, SaveError> {
    // Two windows may have the same file open.
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);

    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let mut new = beside(&target, expected)?;
    new.write_all(bytes)?;
    new.as_file().sync_all()?;
    // What another app writes between this and the last line is lost. That is
    // a fraction of a millisecond, and closing the gap would take more code
    // than all the rest of a save.
    check(&target, expected)?;
    if expected != Expected::Nothing {
        dress(new.as_file(), &target)?;
    }
    new.persist(&target).map_err(|e| e.error)?;
    Ok(Version::of(bytes))
}

/// A new file in the same folder, removed again unless it takes the place of
/// `target`.
fn beside(target: &Path, expected: Expected) -> io::Result<NamedTempFile> {
    let mut new = tempfile::Builder::new();
    new.prefix(".~").suffix(".tmp");
    // Only its owner can read it until it is given the permissions of the
    // file it replaces. If there is none, it has the usual ones.
    #[cfg(unix)]
    if expected == Expected::Nothing {
        use std::os::unix::fs::PermissionsExt as _;
        new.permissions(Permissions::from_mode(0o666));
    }
    new.tempfile_in(target.parent().ok_or(io::ErrorKind::InvalidInput)?)
}

fn check(path: &Path, expected: Expected) -> Result<(), SaveError> {
    let now = match read(path) {
        Ok((_, version)) => Expected::Version(version),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Expected::Nothing,
        Err(e) => return Err(e.into()),
    };
    match now {
        now if now == expected => Ok(()),
        Expected::Version(there) => Err(SaveError::Changed(there)),
        Expected::Nothing => Err(SaveError::Missing),
    }
}

/// Give `new` everything the file at `old` has besides its text.
fn dress(new: &File, old: &Path) -> io::Result<()> {
    let old = File::open(old)?;
    let metadata = old.metadata()?;
    #[cfg(target_os = "macos")]
    {
        use std::os::darwin::fs::FileTimesExt as _;
        use std::os::fd::AsRawFd as _;
        // SAFETY: both descriptors are open for the length of the call, and a
        // null state asks for none.
        let copied = unsafe {
            libc::fcopyfile(
                old.as_raw_fd(),
                new.as_raw_fd(),
                std::ptr::null_mut(),
                libc::COPYFILE_ACL | libc::COPYFILE_XATTR,
            )
        };
        if copied != 0 {
            return Err(io::Error::last_os_error());
        }
        new.set_times(fs::FileTimes::new().set_created(metadata.created()?))?;
    }
    new.set_permissions(metadata.permissions())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tempfile::TempDir;

    fn piece(text: &str) -> (TempDir, PathBuf) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("写给自己看.md");
        fs::write(&path, text).unwrap();
        (dir, path)
    }

    fn entries(dir: &TempDir) -> usize {
        fs::read_dir(dir.path()).unwrap().count()
    }

    fn now(path: &Path) -> Expected {
        Expected::Version(read(path).unwrap().1)
    }

    #[test]
    fn saves_again_and_again() {
        let (dir, path) = piece("一");
        let second = save(&path, "二".as_bytes(), now(&path)).unwrap();
        save(&path, "三".as_bytes(), Expected::Version(second)).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "三");
        assert_eq!(entries(&dir), 1);
    }

    #[test]
    fn never_writes_over_another_apps_change() {
        let (dir, path) = piece("一");
        let before = now(&path);
        fs::write(&path, "别处改的").unwrap();
        let result = save(&path, "二".as_bytes(), before);
        let Err(SaveError::Changed(there)) = result else {
            panic!("{result:?}");
        };
        assert_eq!(fs::read_to_string(&path).unwrap(), "别处改的");
        assert_eq!(entries(&dir), 1, "nothing is left behind");
        // The writer chose their own version.
        save(&path, "二".as_bytes(), Expected::Version(there)).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "二");
    }

    #[test]
    fn a_new_piece_does_not_take_the_place_of_a_file() {
        let (dir, path) = piece("别处写的");
        let result = save(&path, "一".as_bytes(), Expected::Nothing);
        assert!(matches!(result, Err(SaveError::Changed(_))));
        assert_eq!(fs::read_to_string(&path).unwrap(), "别处写的");
        assert_eq!(entries(&dir), 1);
    }

    #[test]
    fn does_not_bring_back_a_deleted_file() {
        let (dir, path) = piece("一");
        let before = now(&path);
        fs::remove_file(&path).unwrap();
        let result = save(&path, "二".as_bytes(), before);
        assert!(matches!(result, Err(SaveError::Missing)));
        assert_eq!(entries(&dir), 0);
        save(&path, "二".as_bytes(), Expected::Nothing).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "二");
    }

    #[test]
    fn a_folder_that_is_gone_is_an_error() {
        let result = save(Path::new("/no/such/folder/a.md"), b"a", Expected::Nothing);
        assert!(matches!(result, Err(SaveError::Io(_))));
    }

    #[test]
    fn of_two_saves_at_once_only_one_is_made() {
        for _ in 0..50 {
            let (_dir, path) = piece("一");
            let expected = now(&path);
            let start = std::sync::Barrier::new(2);
            let saves = std::thread::scope(|scope| {
                let save = |text: &'static str| {
                    let (start, path) = (&start, &path);
                    scope.spawn(move || {
                        start.wait();
                        save(path, text.as_bytes(), expected).map(|_| text)
                    })
                };
                [save("二"), save("三")].map(|s| s.join().unwrap())
            });
            let made: Vec<_> = saves.into_iter().filter_map(Result::ok).collect();
            assert_eq!(made.len(), 1);
            assert_eq!(fs::read_to_string(&path).unwrap(), made[0]);
        }
    }

    #[cfg(unix)]
    #[test]
    fn keeps_permissions_and_links() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode();
        let (dir, path) = piece("一");
        fs::set_permissions(&path, Permissions::from_mode(0o600)).unwrap();
        let link = dir.path().join("link.md");
        symlink(&path, &link).unwrap();
        save(&link, "二".as_bytes(), now(&link)).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(&path).unwrap(), "二");
        assert_eq!(mode(&path) & 0o777, 0o600);
        // A new one has those of any new file.
        let (new, other) = (dir.path().join("new.md"), dir.path().join("other.md"));
        save(&new, b"a", Expected::Nothing).unwrap();
        fs::write(&other, b"a").unwrap();
        assert_eq!(mode(&new), mode(&other));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn keeps_finder_tags_and_the_creation_date() {
        let (_dir, path) = piece("一");
        let xattr = |args: &[&str]| {
            let run = std::process::Command::new("/usr/bin/xattr")
                .args(args)
                .arg(&path)
                .output()
                .unwrap();
            assert!(run.status.success());
            String::from_utf8(run.stdout).unwrap()
        };
        xattr(&["-w", "com.apple.metadata:_kMDItemUserTags", "写作"]);
        let created = fs::metadata(&path).unwrap().created().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        save(&path, "二".as_bytes(), now(&path)).unwrap();
        let tag = xattr(&["-p", "com.apple.metadata:_kMDItemUserTags"]);
        assert_eq!(tag.trim(), "写作");
        assert_eq!(fs::metadata(&path).unwrap().created().unwrap(), created);
    }
}
