//! Where pieces go that the writer has done with.

use gpui::Global;
use objc2_foundation::{NSFileManager, NSURL};
use ovid_library::name::move_file;
use std::io;
use std::path::{Path, PathBuf};

pub enum Trash {
    /// The Mac's own, which every app shares.
    Mac,
    /// A folder instead of it, so that no test puts anything in the writer's.
    Folder(PathBuf),
}

impl Global for Trash {}

impl Trash {
    /// Put a file in here, and say where it is now.
    pub fn put(&self, file: &Path) -> io::Result<PathBuf> {
        match self {
            Self::Mac => put_in_the_macs(file),
            Self::Folder(folder) => {
                move_file(file, &folder.join(file.file_name().unwrap_or_default()))
            }
        }
    }
}

fn put_in_the_macs(file: &Path) -> io::Result<PathBuf> {
    let url = NSURL::from_file_path(file).ok_or(io::ErrorKind::InvalidFilename)?;
    let mut now = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut now))
        .map_err(|e| io::Error::other(e.localizedDescription().to_string()))?;
    let now = now.and_then(|url| url.to_file_path());
    now.ok_or_else(|| io::ErrorKind::NotFound.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Whether the Mac lets Ovid take something back out of the Trash can only be
    /// seen in the real one.
    #[test]
    #[ignore = "puts a file of its own in the writer's Trash for a moment"]
    fn a_file_comes_back_from_the_macs_trash() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("Ovid’s test 试.md");
        fs::write(&file, "字").unwrap();
        let there = Trash::Mac.put(&file).unwrap();
        assert!(!file.exists());
        assert_eq!(move_file(&there, &file).unwrap(), file);
        assert_eq!(fs::read_to_string(&file).unwrap(), "字");
        assert!(!there.exists());
    }
}
