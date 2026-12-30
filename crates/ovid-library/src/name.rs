//! What the file of a piece is called, and moving it.

use ovid_markdown::gist::gist;
use std::path::{Path, PathBuf};
use std::{fs, io};

/// How long a name gets, in characters. A file's name can have 255 bytes, and
/// a character takes up to four.
const LONGEST: usize = 50;

/// The name for a new piece with this text: what its first line says. None if no
/// line of it can be read as a title.
pub fn of(text: &str) -> Option<String> {
    let name = clean(&gist(text).title)?;
    let name: String = name.chars().take(LONGEST).collect();
    Some(name.trim_end().to_owned())
}

/// `words` without what can't be in a name. None if nothing is left.
pub fn clean(words: &str) -> Option<String> {
    // A slash can't be, and Finder shows a colon as one.
    let apart = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '/' | ':' | '\\');
    let words = words.split(apart).filter(|word| !word.is_empty());
    let name = words.collect::<Vec<_>>().join(" ");
    // A dot at the start would hide the file.
    let name = name.trim_start_matches(['.', ' ']);
    (!name.is_empty()).then(|| name.to_owned())
}

/// What the file at `path` is called, without its kind.
pub fn stem(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default();
    stem.to_string_lossy().into_owned()
}

/// Where in `folder` a piece called `name` can be, with a number if that is
/// taken. `now` is where it is already, if it has a file.
pub fn place(folder: &Path, name: &str, now: Option<&Path>) -> PathBuf {
    free(&folder.join(format!("{name}.md")), now)
}

/// `path`, or the same with a number if something else than `now` is there.
fn free(path: &Path, now: Option<&Path>) -> PathBuf {
    // A link is something else than the file it leads to.
    let is_it = |now: &Path, place: &Path| {
        now == place || !now.is_symlink() && !place.is_symlink() && is_same(now, place)
    };
    let mut place = path.to_owned();
    let mut n = 2;
    while place.symlink_metadata().is_ok() && !now.is_some_and(|now| is_it(now, &place)) {
        let mut name = path.file_stem().unwrap_or_default().to_owned();
        name.push(format!(" {n}"));
        if let Some(kind) = path.extension() {
            name.push(".");
            name.push(kind);
        }
        place.set_file_name(name);
        n += 1;
    }
    place
}

/// Have the file that is at `from` at `to`, or beside it with a number if that is
/// taken. Returns where it is then.
pub fn move_file(from: &Path, to: &Path) -> io::Result<PathBuf> {
    let to = free(to, Some(from));
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::rename(from, &to)?;
    Ok(to)
}

/// Whether both lead to one file. A Mac takes `a.md` and `A.md` for the same.
pub fn is_same(a: &Path, b: &Path) -> bool {
    a == b || matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn a_name_is_what_the_first_line_says() {
        let name = |text| of(text).unwrap_or_default();
        assert_eq!(name("# 写给自己看\n\n正文"), "写给自己看");
        assert_eq!(name("Tela: 为 *独立* 网络/而做"), "Tela 为 独立 网络 而做");
        assert_eq!(name("...hidden"), "hidden");
        assert_eq!(name(". . . Hello"), "Hello");
        assert_eq!(name(&"长".repeat(300)).chars().count(), LONGEST);
        assert_eq!(of(" \n\n"), None);
        assert_eq!(of("/"), None);
        assert_eq!(of("#写作"), None);
        // A name that somebody has chosen may be longer.
        assert_eq!(clean(&"长".repeat(60)), Some("长".repeat(60)));
        assert_eq!(clean(" ../a "), Some("a".into()));
    }

    #[test]
    fn a_name_that_is_taken_gets_a_number() {
        let folder = TempDir::new().unwrap();
        let at = |name: &str| folder.path().join(name);
        assert_eq!(place(folder.path(), "一", None), at("一.md"));
        fs::write(at("一.md"), "").unwrap();
        fs::write(at("一 2.md"), "").unwrap();
        assert_eq!(place(folder.path(), "一", None), at("一 3.md"));
        // One that has a number already keeps it, until the name is free.
        let now = at("一 2.md");
        assert_eq!(place(folder.path(), "一", Some(&now)), now);
        fs::remove_file(at("一.md")).unwrap();
        assert_eq!(place(folder.path(), "一", Some(&now)), at("一.md"));
    }

    /// Where a file system knows no difference, `Hello` is not taken by the
    /// very piece that is called `hello`.
    #[test]
    fn a_piece_is_not_in_its_own_way() {
        let folder = TempDir::new().unwrap();
        let now = folder.path().join("hello.md");
        fs::write(&now, "").unwrap();
        let place = place(folder.path(), "Hello", Some(&now));
        assert_eq!(place, folder.path().join("Hello.md"));
        fs::rename(now, &place).unwrap();
        let names = fs::read_dir(folder.path()).unwrap();
        let names: Vec<_> = names.map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["Hello.md"]);
    }

    #[test]
    fn a_file_that_is_moved_replaces_nothing() {
        let folder = TempDir::new().unwrap();
        let at = |name: &str| folder.path().join(name);
        fs::write(at("a.b.mdx"), "moved").unwrap();
        fs::create_dir(at("文章")).unwrap();
        fs::write(at("文章/a.b.mdx"), "there").unwrap();
        let moved = move_file(&at("a.b.mdx"), &at("文章/a.b.mdx")).unwrap();
        assert_eq!(moved, at("文章/a.b 2.mdx"));
        assert_eq!(fs::read(&moved).unwrap(), b"moved");
        assert_eq!(fs::read(at("文章/a.b.mdx")).unwrap(), b"there");
        // The folder doesn't have to be there, and the name can stay.
        let moved = move_file(&moved, &at("新/一.mdx")).unwrap();
        assert_eq!(moved, at("新/一.mdx"));
        assert_eq!(move_file(&moved, &moved).unwrap(), moved);
        assert!(move_file(&at("gone.md"), &moved).is_err());
        assert_eq!(fs::read(moved).unwrap(), b"moved");
    }

    /// Or the words would be gone, and a link would lead to itself.
    #[cfg(unix)]
    #[test]
    fn a_link_never_takes_the_place_of_its_file() {
        let folder = TempDir::new().unwrap();
        let (file, link) = (folder.path().join("a.md"), folder.path().join("b.md"));
        fs::write(&file, "words").unwrap();
        std::os::unix::fs::symlink(&file, &link).unwrap();
        let moved = move_file(&link, &file).unwrap();
        assert_eq!(moved, folder.path().join("a 2.md"));
        assert_eq!(fs::read(&file).unwrap(), b"words");
        // Nor the other way round.
        assert_eq!(
            place(folder.path(), "a 2", Some(&file)),
            folder.path().join("a 2 2.md")
        );
    }
}
