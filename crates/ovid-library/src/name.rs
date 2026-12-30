//! What a new piece's file is called: what its first line says.

use ovid_markdown::gist::gist;
use std::fs;
use std::path::{Path, PathBuf};

/// How long a name gets, in characters. A file's name can have 255 bytes, and
/// a character takes up to four.
const LONGEST: usize = 50;

/// The name for a piece with this text. None if no line of it can be read as
/// a title.
pub fn of(text: &str) -> Option<String> {
    // A slash can't be in a name, and Finder shows a colon as one.
    let apart = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '/' | ':' | '\\');
    let title = gist(text).title;
    let words = title.split(apart).filter(|word| !word.is_empty());
    let name = words.collect::<Vec<_>>().join(" ");
    // A dot at the start would hide the file.
    let name = name.trim_start_matches(['.', ' ']);
    let name: String = name.chars().take(LONGEST).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Where in `folder` a piece called `name` can be, with a number if that is
/// taken. `now` is where it is already, if it has a file.
pub fn place(folder: &Path, name: &str, now: Option<&Path>) -> PathBuf {
    let mut place = folder.join(format!("{name}.md"));
    let mut n = 2;
    while place.symlink_metadata().is_ok() && !now.is_some_and(|now| is_same(now, &place)) {
        place = folder.join(format!("{name} {n}.md"));
        n += 1;
    }
    place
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
}
