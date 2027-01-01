//! The files of pictures, beside the pieces that show them.

use crate::folder::{Entry, is_piece};
use crate::name::{self, is_same};
use ovid_markdown::pictures::addresses;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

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

/// The pictures that go along when a piece moves to another folder: those in its own
/// folder, or below. The piece finds them at the same address then.
pub struct Along {
    from: PathBuf,
    to: PathBuf,
    /// Where they are in either.
    pictures: Vec<PathBuf>,
}

impl Along {
    /// Those of a piece with this `text`, which is in `from` and goes to `to`.
    pub fn new(text: &str, from: &Path, to: &Path) -> Self {
        let is_below = |path: &PathBuf| {
            let mut parts = path.components();
            parts.all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
        };
        let goes = |path: &PathBuf| {
            let picture = from.join(path);
            picture.is_file() && !is_piece(path) && !is_same(&picture, &to.join(path))
        };
        let pictures = addresses(text).into_iter().filter_map(|a| path(&a));
        Self {
            from: from.to_owned(),
            to: to.to_owned(),
            pictures: pictures.filter(|p| is_below(p) && goes(p)).collect(),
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

    /// Have them in both folders, before the piece moves.
    pub fn copy(&self) -> io::Result<()> {
        for picture in &self.pictures {
            let to = self.to.join(picture);
            if !to.exists() {
                fs::create_dir_all(to.parent().unwrap_or(&self.to))?;
                fs::copy(self.from.join(picture), to)?;
            }
        }
        Ok(())
    }

    /// The piece has moved. Take away those in its old folder that none of the
    /// `others` shows.
    pub fn finish<'a>(&self, others: impl Iterator<Item = &'a Arc<Entry>>) {
        if self.pictures.is_empty() {
            return;
        }
        let shown_by = |entry: &Arc<Entry>| {
            let folder = entry.path.parent().unwrap_or(&self.from).to_owned();
            let paths = addresses(&entry.text).into_iter().filter_map(|a| path(&a));
            paths.filter_map(move |path| folder.join(path).canonicalize().ok())
        };
        let shown: HashSet<PathBuf> = others.flat_map(shown_by).collect();
        for picture in &self.pictures {
            let picture = self.from.join(picture);
            if picture.canonicalize().is_ok_and(|p| !shown.contains(&p)) {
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
        let along = Along::new(text, &at("甲"), &at("乙"));
        assert_eq!(along.clash(), None);
        along.copy().unwrap();
        fs::rename(at("甲/a.md"), at("乙/a.md")).unwrap();
        along.finish(look(folder.path(), &[]).entries.iter());
        for there in ["乙/images/a b.png", "乙/图/c.png", "甲/图/c.png", "d.png"] {
            assert!(at(there).exists(), "{there}");
        }
        assert!(!at("甲/images").exists());
        assert!(!at("乙/e.md").exists());

        // The way back: one of them is there still, and the same.
        let back = Along::new(text, &at("乙"), &at("甲"));
        assert_eq!(back.clash(), None);
        back.copy().unwrap();
        fs::rename(at("乙/a.md"), at("甲/a.md")).unwrap();
        back.finish(look(folder.path(), &[]).entries.iter());
        assert!(at("甲/images/a b.png").exists() && at("甲/图/c.png").exists());
        assert_eq!(fs::read_dir(at("乙")).unwrap().count(), 0);
    }

    #[test]
    fn a_picture_never_shows_another_one_after_a_move() {
        let folder = TempDir::new().unwrap();
        write(
            &folder,
            &[("甲/a.png", "1"), ("乙/a.png", "2"), ("丙/a.png", "1")],
        );
        let at = |name: &str| folder.path().join(name);
        let clash = |to| {
            let along = Along::new("![](a.png)", &at("甲"), &at(to));
            along.clash().map(Path::to_owned)
        };
        assert_eq!(clash("乙"), Some("a.png".into()));
        assert_eq!(clash("丙"), None);
        assert_eq!(clash("甲"), None);
    }
}
