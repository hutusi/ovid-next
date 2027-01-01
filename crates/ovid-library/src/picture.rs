//! The files of pictures, beside the pieces that show them.

use crate::folder;
use crate::name::{self, is_same};
use ovid_markdown::pictures::{addresses, is_picture};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::mem;
use std::path::{Component, Path, PathBuf};

/// Where Ovid puts pictures, beside the piece.
pub(crate) const FOLDER: &str = "images";

/// Have the picture at `file` where a piece in `folder` finds it, and give its
/// address there. One that is in that folder already stays where it is.
pub fn bring(folder: &Path, file: &Path) -> io::Result<String> {
    let file = file.canonicalize()?;
    if let Ok(inside) = file.strip_prefix(folder.canonicalize()?) {
        return Ok(address(inside));
    }
    let kind = file.extension().unwrap_or_default().to_string_lossy();
    keep(folder, &name::stem(&file), &kind, &fs::read(&file)?)
}

/// Keep a picture for a piece in `folder`, and give its address there. It is called
/// `name`, with a number if that is another picture.
pub fn keep(folder: &Path, name: &str, kind: &str, bytes: &[u8]) -> io::Result<String> {
    let name = name::clean(name).unwrap_or_else(|| FOLDER.into());
    // A space would have to be written as `%20` in the piece.
    let name = name.replace(' ', "-");
    fs::create_dir_all(folder.join(FOLDER))?;
    let mut n = 1;
    loop {
        let path = match n {
            1 => format!("{FOLDER}/{name}.{kind}"),
            n => format!("{FOLDER}/{name}-{n}.{kind}"),
        };
        let to = folder.join(&path);
        match File::create_new(&to) {
            Ok(mut file) => {
                let written = file.write_all(bytes);
                written.inspect_err(|_| drop(fs::remove_file(&to)))?;
            }
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            Err(_) if fs::read(&to).is_ok_and(|there| there == bytes) => {}
            Err(_) => {
                n += 1;
                continue;
            }
        }
        return Ok(address(Path::new(&path)));
    }
}

/// `path` as Markdown and a website read it, with nothing that has a meaning there.
fn address(path: &Path) -> String {
    let mut address = String::new();
    for c in path.to_string_lossy().chars() {
        match c.is_ascii() && !c.is_ascii_alphanumeric() && !"-._~/".contains(c) {
            true => address.push_str(&format!("%{:02X}", c as u32)),
            false => address.push(c),
        }
    }
    address
}

/// What `address` leads to, from the folder of its piece.
fn path(address: &str) -> Option<PathBuf> {
    let path = percent_encoding::percent_decode_str(address).decode_utf8();
    Some(Path::new(path.ok()?.as_ref()).to_owned())
}

/// The files that a piece with this `text` in `folder` shows.
pub fn shown(folder: &Path, text: &str) -> Vec<PathBuf> {
    let paths = addresses(text).into_iter().filter_map(|a| path(&a));
    let files = paths.filter_map(|path| folder.join(path).canonicalize().ok());
    files.collect()
}

/// The pictures that go along when a piece moves to another folder: those in its own
/// folder, or below. The piece finds them at the same address then.
#[derive(Default)]
pub struct Along {
    text: String,
    from: PathBuf,
    to: PathBuf,
    /// Where they are in either.
    pictures: Vec<PathBuf>,
}

impl Along {
    /// Those of the piece that is at `from` and goes to `to`.
    pub fn new(from: &Path, to: &Path) -> Self {
        let text = folder::text(from).unwrap_or_default();
        let folder = |file: &Path| file.parent().unwrap_or(file).to_owned();
        let (from, to) = (folder(from), folder(to));
        let is_below = |path: &PathBuf| {
            let mut parts = path.components();
            parts.all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
        };
        let goes = |path: &PathBuf| {
            let picture = from.join(path);
            is_picture(path) && picture.is_file() && !is_same(&picture, &to.join(path))
        };
        let pictures = addresses(&text).into_iter().filter_map(|a| path(&a));
        Self {
            pictures: pictures.filter(|p| is_below(p) && goes(p)).collect(),
            text,
            from,
            to,
        }
    }

    /// One in whose place the other folder has something else.
    pub fn clash(&self) -> Option<&Path> {
        let bytes = |folder: &Path, picture: &Path| fs::read(folder.join(picture)).ok();
        let mut all = self.pictures.iter().map(PathBuf::as_path);
        all.find(|picture| {
            let there = self.to.join(picture).symlink_metadata().is_ok();
            there && bytes(&self.from, picture) != bytes(&self.to, picture)
        })
    }

    /// Have them in both folders, before the piece moves. From here on it is only about
    /// those that weren't in the other one before.
    pub fn copy(&mut self) -> io::Result<()> {
        for picture in mem::take(&mut self.pictures) {
            let to = self.to.join(&picture);
            if !to.exists() {
                fs::create_dir_all(to.parent().unwrap_or(&self.to))?;
                fs::copy(self.from.join(&picture), to)?;
                self.pictures.push(picture);
            }
        }
        Ok(())
    }

    /// The piece has moved. Take the ones that were copied out of its old folder, unless
    /// they are among those that `others` show.
    pub fn finish(self, others: impl Iterator<Item = PathBuf>) {
        if self.pictures.is_empty() {
            return;
        }
        let mut needed: HashSet<_> = others.collect();
        // The piece itself can show one from there, if it has gone to a folder below.
        needed.extend(shown(&self.to, &self.text));
        let from = self.from.canonicalize();
        for picture in self.pictures {
            let picture = self.from.join(picture);
            // A link may lead to a folder that isn't only for pieces.
            let is_here = |file: &PathBuf| from.as_ref().is_ok_and(|from| file.starts_with(from));
            let file = picture.canonicalize().ok().filter(is_here);
            if file.is_some_and(|file| !needed.contains(&file)) {
                let _ = fs::remove_file(&picture);
                // This does nothing if there is something in it.
                for folder in picture.ancestors().skip(1).take_while(|f| *f != self.from) {
                    let _ = fs::remove_dir(folder);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::look;
    use tempfile::TempDir;

    #[test]
    fn a_picture_never_takes_the_place_of_another() {
        let folder = TempDir::new().unwrap();
        let keep = |name, bytes: &[u8]| keep(folder.path(), name, "png", bytes).unwrap();
        assert_eq!(keep("远山", b"1"), "images/远山.png");
        assert_eq!(keep("远山", b"2"), "images/远山-2.png");
        // The same one is there already.
        assert_eq!(keep("远山", b"1"), "images/远山.png");
        assert_eq!(keep("远山", b"2"), "images/远山-2.png");
        assert_eq!(
            keep("Screen 1\u{202f}(2)", b"3"),
            "images/Screen-1-%282%29.png"
        );
        assert_eq!(
            fs::read(folder.path().join("images/远山.png")).unwrap(),
            b"1"
        );
        assert_eq!(
            fs::read_dir(folder.path().join("images")).unwrap().count(),
            3
        );
    }

    #[test]
    fn a_picture_beside_the_piece_stays_where_it_is() {
        let folder = TempDir::new().unwrap();
        let elsewhere = TempDir::new().unwrap();
        for (folder, picture) in [(&folder, "图/a b.jpg"), (&elsewhere, "c d.JPG")] {
            let path = folder.path().join(picture);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, picture).unwrap();
        }
        let bring = |file: &Path| bring(folder.path(), file).unwrap();
        assert_eq!(bring(&folder.path().join("图/a b.jpg")), "图/a%20b.jpg");
        assert!(!folder.path().join("images").exists());
        assert_eq!(bring(&elsewhere.path().join("c d.JPG")), "images/c-d.JPG");
        assert!(elsewhere.path().join("c d.JPG").exists());
    }
    fn write(folder: &TempDir, files: &[(&str, &str)]) {
        for (name, text) in files {
            let path = folder.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
    }

    /// Move a piece to another folder, and its pictures with it.
    fn go(folder: &TempDir, from: &str, to: &str) {
        let (from, to) = (folder.path().join(from), folder.path().join(to));
        let entries = look(folder.path(), &[]).entries;
        let others = entries.iter().filter(|entry| entry.path != from);
        let mut along = Along::new(&from, &to);
        assert_eq!(along.clash(), None);
        along.copy().unwrap();
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::rename(&from, &to).unwrap();
        along.finish(others.flat_map(|entry| entry.pictures()));
    }

    #[test]
    fn pictures_go_along_unless_another_piece_shows_them() {
        let folder = TempDir::new().unwrap();
        let text = "![](images/a%20b.png) ![](./图/c.png) ![](../d.png) ![](e.md) ![](none.png) ![](f.png)";
        write(
            &folder,
            &[
                ("甲/a.md", text),
                ("甲/e.md", "![](图/c.png)"),
                ("甲/images/a b.png", "ab"),
                ("甲/图/c.png", "c"),
                ("甲/f.png", "f"),
                ("d.png", "d"),
            ],
        );
        let at = |name: &str| folder.path().join(name);
        go(&folder, "甲/a.md", "乙/a.md");
        for there in ["乙/images/a b.png", "乙/图/c.png", "甲/图/c.png", "d.png"] {
            assert!(at(there).exists(), "{there}");
        }
        assert!(!at("甲/images").exists());
        assert!(!at("乙/e.md").exists());
        go(&folder, "乙/a.md", "甲/a.md");
        assert!(at("甲/images/a b.png").exists() && at("甲/图/c.png").exists());
        assert!(!at("乙/images").exists() && at("乙").exists());
    }

    #[test]
    fn only_what_the_move_has_copied_is_taken_away() {
        let folder = TempDir::new().unwrap();
        write(
            &folder,
            &[
                ("a.md", "![](a.png) ![](b/a.png)"),
                ("a.png", "1"),
                ("b/a.png", "1"),
                ("甲/c.md", "![](c.png)"),
                ("甲/c.png", "2"),
                ("乙/c.png", "2"),
            ],
        );
        let at = |name: &str| folder.path().join(name);
        // What was in the new folder before stays there, also after an Undo.
        go(&folder, "甲/c.md", "乙/c.md");
        go(&folder, "乙/c.md", "甲/c.md");
        assert!(at("甲/c.png").exists() && at("乙/c.png").exists());
        // A picture can have to be where another one was.
        go(&folder, "a.md", "b/a.md");
        assert!(at("b/a.png").exists() && at("b/b/a.png").exists());
    }

    #[test]
    fn nothing_else_goes_along() {
        let folder = TempDir::new().unwrap();
        let text =
            "---\ntitle: a.txt\n---\n\n![](b.txt) ![](c.md)\n\n<script src='d.js'></script>\n";
        let others = ["甲/a.txt", "甲/b.txt", "甲/c.md", "甲/d.js"];
        write(&folder, &[("甲/a.md", text)]);
        write(&folder, &others.map(|name| (name, "字")));
        go(&folder, "甲/a.md", "乙/a.md");
        assert!(others.iter().all(|name| folder.path().join(name).exists()));
        assert_eq!(fs::read_dir(folder.path().join("乙")).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn what_a_linked_folder_has_stays_there() {
        let (folder, other) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        write(&folder, &[("甲/a.md", "![](images/a.png)")]);
        write(&other, &[("a.png", "1")]);
        let link = folder.path().join("甲/images");
        std::os::unix::fs::symlink(other.path(), link).unwrap();
        go(&folder, "甲/a.md", "乙/a.md");
        assert!(folder.path().join("乙/images/a.png").exists());
        assert!(other.path().join("a.png").exists());
    }

    #[test]
    fn a_picture_never_shows_another_one_after_a_move() {
        let folder = TempDir::new().unwrap();
        write(
            &folder,
            &[
                ("甲/a.md", "![](a.png)"),
                ("甲/a.png", "1"),
                ("乙/a.png", "2"),
                ("丙/a.png", "1"),
            ],
        );
        let at = |name: &str| folder.path().join(name);
        let clash = |to| {
            let along = Along::new(&at("甲/a.md"), &at(to));
            along.clash().map(Path::to_owned)
        };
        assert_eq!(clash("乙/a.md"), Some("a.png".into()));
        assert_eq!(clash("丙/a.md"), None);
        assert_eq!(clash("甲/b.md"), None);
    }
}
