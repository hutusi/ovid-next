//! The parts of a library: its folders and its tags.

use crate::folder::Entry;
use std::path::{Path, PathBuf};

/// What the list can be narrowed down to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Shelf {
    #[default]
    Everything,
    /// As a path from the writer's folder.
    Folder(PathBuf),
    /// Without its `#`. A tag such as `编程/AI` is below another like a folder.
    Tag(PathBuf),
}

impl Shelf {
    pub fn path(&self) -> &Path {
        match self {
            Self::Everything => Path::new(""),
            Self::Folder(path) | Self::Tag(path) => path,
        }
    }

    /// Whether a piece in the library in `folder` is here, or further down.
    pub fn holds(&self, entry: &Entry, folder: &Path) -> bool {
        let below = |path: &Path| path.starts_with(self.path());
        match self {
            Self::Everything => true,
            Self::Folder(_) => entry.path.strip_prefix(folder).is_ok_and(below),
            Self::Tag(_) => entry.tags.iter().any(|tag| below(Path::new(tag))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::look;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn a_shelf_holds_what_is_below_it() {
        let folder = TempDir::new().unwrap();
        fs::create_dir_all(folder.path().join("文章/年度总结")).unwrap();
        fs::create_dir(folder.path().join("文章集")).unwrap();
        let pieces = [
            ("一.md", "一\n\n#编程/AI"),
            ("文章/二.md", "二\n\n#编程"),
            ("文章/年度总结/三.md", "三\n\n#编程语言"),
            ("文章集/四.md", "四"),
        ];
        for (name, text) in pieces {
            fs::write(folder.path().join(name), text).unwrap();
        }
        let entries = look(folder.path(), &[]).entries;
        let on = |shelf: Shelf| {
            let here = entries.iter().filter(|e| shelf.holds(e, folder.path()));
            let mut titles: Vec<_> = here.map(|e| e.gist.title.as_str()).collect();
            titles.sort();
            titles.concat()
        };
        assert_eq!(on(Shelf::Everything), "一三二四");
        assert_eq!(on(Shelf::Folder("文章".into())), "三二");
        assert_eq!(on(Shelf::Folder("文章/年度总结".into())), "三");
        assert_eq!(on(Shelf::Tag("编程".into())), "一二");
        assert_eq!(on(Shelf::Tag("编程/AI".into())), "一");
    }
}
