//! The writer's folder: which pieces are in it, and when that changes.

use crate::picture;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher as _};
use ovid_markdown::gist::{Gist, gist};
use ovid_markdown::tags;
use std::collections::{BTreeSet, HashMap};
use std::ffi::OsStr;
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// A piece as a list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    /// Without its byte order mark, and with a sign for what isn't text.
    pub text: String,
    pub gist: Gist,
    pub tags: BTreeSet<String>,
    pub modified: SystemTime,
    size: u64,
}

impl Entry {
    /// Its title, or else the name of its file.
    pub fn name(&self) -> &str {
        let file = self.path.file_stem().and_then(OsStr::to_str);
        match self.gist.title.as_str() {
            "" => file.unwrap_or_default(),
            title => title,
        }
    }

    /// The files of the pictures it shows.
    pub fn pictures(&self) -> Vec<PathBuf> {
        let folder = self.path.parent().unwrap_or(&self.path);
        picture::shown(folder, &self.text)
    }
}

/// What is in the writer's folder.
#[derive(Debug, Clone, Default)]
pub struct Contents {
    /// The pieces, the latest first.
    pub entries: Vec<Arc<Entry>>,
    /// The folders for pieces, as paths from the writer's folder: those that
    /// have some, and those that have nothing yet. One with only pictures in it
    /// is none.
    pub folders: BTreeSet<PathBuf>,
    /// The tags of the pieces, and those above them.
    pub tags: BTreeSet<PathBuf>,
}

/// What is in `folder` and in the folders in it. Pieces that are still as they
/// were in `before` are not read again.
pub fn look(folder: &Path, before: &[Arc<Entry>]) -> Contents {
    let before: HashMap<_, _> = before.iter().map(|e| (e.path.as_path(), e)).collect();
    let (mut entries, mut empty) = (vec![], vec![]);
    let mut to_read = vec![folder.to_owned()];
    while let Some(folder) = to_read.pop() {
        let mut is_empty = true;
        // One that can't be read has nothing to show.
        for item in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = item.path();
            if is_hidden(&path) {
                continue;
            }
            is_empty = false;
            // A link to a folder is not followed: it may lead back here.
            if item.file_type().is_ok_and(|t| t.is_dir()) {
                to_read.push(path);
            } else if is_piece(&path)
                && let Ok(metadata) = fs::metadata(&path)
                && metadata.is_file()
            {
                let known = before.get(path.as_path()).copied();
                entries.extend(entry(path, &metadata, known));
            }
        }
        // Nobody has made this one for pieces.
        if is_empty && !folder.ends_with(picture::FOLDER) {
            empty.push(folder);
        }
    }
    entries.sort_by(|a, b| (b.modified, &a.path).cmp(&(a.modified, &b.path)));
    let holding = entries.iter().filter_map(|entry| entry.path.parent());
    let holding = holding.chain(empty.iter().map(PathBuf::as_path));
    let folders = with_those_above(holding.filter_map(|path| path.strip_prefix(folder).ok()));
    let tags = with_those_above(entries.iter().flat_map(|e| &e.tags).map(Path::new));
    Contents {
        entries,
        folders,
        tags,
    }
}

fn with_those_above<'a>(paths: impl Iterator<Item = &'a Path>) -> BTreeSet<PathBuf> {
    let all = paths.flat_map(Path::ancestors);
    all.filter(|path| !path.as_os_str().is_empty())
        .map(Path::to_owned)
        .collect()
}

fn entry(path: PathBuf, metadata: &Metadata, known: Option<&Arc<Entry>>) -> Option<Arc<Entry>> {
    let (modified, size) = (metadata.modified().ok()?, metadata.len());
    if let Some(known) = known.filter(|e| (e.modified, e.size) == (modified, size)) {
        return Some(known.clone());
    }
    let text = text(&path)?;
    Some(Arc::new(Entry {
        gist: gist(&text),
        tags: tags::of(&text),
        text,
        path,
        modified,
        size,
    }))
}

/// What the piece in this file says.
pub(crate) fn text(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    // Some apps on Windows put this mark first. It isn't text.
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    Some(String::from_utf8_lossy(text).into_owned())
}

/// `file` as a path in `folder`, if it is in there, however either is written.
pub fn inside(folder: &Path, file: &Path) -> Option<PathBuf> {
    // The file itself may still have to be made.
    let parent = file.parent()?.canonicalize().ok()?;
    let below = parent.strip_prefix(folder.canonicalize().ok()?).ok()?;
    Some(folder.join(below).join(file.file_name()?))
}

pub(crate) fn is_piece(path: &Path) -> bool {
    // MDX is what Amytis and other sites also write their posts in.
    let kinds = ["md", "markdown", "mdx"];
    let kind = path.extension().unwrap_or_default();
    kinds.iter().any(|k| kind.eq_ignore_ascii_case(k))
}

fn is_hidden(path: &Path) -> bool {
    let name = path.file_name();
    name.is_some_and(|name| name.as_encoded_bytes().starts_with(b"."))
}

/// Tells of changes in a folder for as long as it is kept.
pub struct Watch {
    _watcher: RecommendedWatcher,
}

/// Call `changed`, from another thread, whenever something in `folder` has
/// changed, by Ovid or by anyone else. It may be called several times for one
/// change.
pub fn watch(folder: &Path, changed: impl Fn() + Send + 'static) -> notify::Result<Watch> {
    // The changes are told with the real path.
    let folder = folder.canonicalize()?;
    let root = folder.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
        // An error can mean that there were too many to tell.
        if event.map_or(true, |event| matters(&event, &root)) {
            changed();
        }
    })?;
    watcher.watch(&folder, RecursiveMode::Recursive)?;
    Ok(Watch { _watcher: watcher })
}

/// Whether there may be something new to show: not for what is hidden, such as
/// the file that a save writes first.
fn matters(event: &Event, root: &Path) -> bool {
    let shows = |path: &PathBuf| {
        let inside = path.strip_prefix(root).unwrap_or(path);
        !inside.ancestors().any(is_hidden)
    };
    event.need_rescan() || event.paths.iter().any(shows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Duration;
    use tempfile::TempDir;

    fn write(path: &Path, text: &str, seconds: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(then).unwrap();
    }

    fn titles(entries: &[Arc<Entry>]) -> Vec<&str> {
        entries.iter().map(|e| e.gist.title.as_str()).collect()
    }

    #[test]
    fn every_piece_is_found_the_latest_first() {
        let folder = TempDir::new().unwrap();
        let at = |name: &str| folder.path().join(name);
        write(&at("一.md"), "# 一\n\n第一篇", 1);
        write(&at("文章/年度总结/二.markdown"), "# 二", 3);
        write(&at("文章/三.MD"), "# 三", 2);
        write(&at("四.md"), "# 四", 3);
        write(&at("五.mdx"), "# 五\n\n<rss-feed></rss-feed>", 0);
        write(&at("笔记.txt"), "不是", 9);
        write(&at(".ovid/六.md"), "不是", 9);
        write(&at(".藏.md"), "不是", 9);
        fs::create_dir(at("夹.md")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(folder.path(), at("回来")).unwrap();
        let entries = look(folder.path(), &[]).entries;
        assert_eq!(titles(&entries), ["四", "二", "三", "一", "五"]);
        assert_eq!(entries[3].gist.preview, "第一篇");
        assert_eq!(entries[3].path, at("一.md"));
        assert!(look(&at("nowhere"), &[]).entries.is_empty());
    }

    #[test]
    fn folders_and_tags_come_with_those_above_them() {
        let folder = TempDir::new().unwrap();
        let at = |name: &str| folder.path().join(name);
        write(&at("一.md"), "一\n\n#编程/AI #写作", 1);
        write(&at("文章/年度总结/二.md"), "二\n\n#写作", 1);
        write(&at("图片/猫.png"), "", 1);
        write(&at("相册/图片/狗.png"), "", 1);
        fs::create_dir_all(at("将来/空的")).unwrap();
        write(&at("新的/.DS_Store"), "", 1);
        // Finder leaves this when all pictures have gone along with their pieces.
        write(&at("文章/images/.DS_Store"), "", 1);
        let contents = look(folder.path(), &[]);
        let said = |paths: &BTreeSet<PathBuf>| {
            let paths = paths.iter().map(|path| path.to_str().unwrap().to_owned());
            paths.collect::<Vec<_>>()
        };
        assert_eq!(
            said(&contents.folders),
            ["将来", "将来/空的", "文章", "文章/年度总结", "新的"]
        );
        assert_eq!(said(&contents.tags), ["写作", "编程", "编程/AI"]);
        assert!(look(&at("将来/空的"), &[]).folders.is_empty());
    }

    #[test]
    fn only_what_has_changed_is_read_again() {
        let folder = TempDir::new().unwrap();
        let (a, b) = (folder.path().join("a.md"), folder.path().join("b.md"));
        write(&a, "一", 1);
        write(&b, "二", 2);
        let before = look(folder.path(), &[]).entries;
        write(&a, "三", 3);
        let after = look(folder.path(), &before).entries;
        assert_eq!(titles(&after), ["三", "二"]);
        assert!(Arc::ptr_eq(&after[1], &before[0]));
        assert!(!Arc::ptr_eq(&after[0], &before[1]));
        fs::remove_file(b).unwrap();
        assert_eq!(titles(&look(folder.path(), &after).entries), ["三"]);
    }

    #[test]
    fn a_byte_order_mark_is_not_text() {
        let folder = TempDir::new().unwrap();
        let path = folder.path().join("一.md");
        write(&path, "\u{feff}---\ntitle: 一\n---\n第一篇", 1);
        let entries = look(folder.path(), &[]).entries;
        assert_eq!(titles(&entries), ["一"]);
        assert_eq!(entries[0].gist.preview, "第一篇");
    }

    #[test]
    fn a_file_is_inside_however_it_is_written() {
        let folder = TempDir::new().unwrap();
        let at = |name: &str| folder.path().join(name);
        fs::create_dir_all(at("写作/文章")).unwrap();
        fs::create_dir(at("别处")).unwrap();
        let ours = at("写作");
        let same = Some(at("写作/文章/一.md"));
        assert_eq!(inside(&ours, &at("写作/文章/一.md")), same);
        assert_eq!(inside(&ours, &at("别处/../写作/文章/一.md")), same);
        assert_eq!(inside(&ours, &at("写作/一.md")), Some(at("写作/一.md")));
        assert_eq!(inside(&ours, &at("别处/一.md")), None);
        assert_eq!(inside(&at("nowhere"), &at("别处/一.md")), None);
        #[cfg(unix)]
        std::os::unix::fs::symlink(&ours, at("链接")).unwrap();
        assert_eq!(inside(&ours, &at("链接/文章/一.md")), same);
        assert_eq!(
            inside(&at("链接"), &at("写作/文章/一.md")),
            Some(at("链接/文章/一.md"))
        );
    }

    #[test]
    fn a_change_is_told() {
        let folder = TempDir::new().unwrap();
        let (told, tells) = channel();
        let watch = watch(folder.path(), move || told.send(()).unwrap()).unwrap();
        fs::create_dir(folder.path().join("文章")).unwrap();
        fs::write(folder.path().join("文章/一.md"), "").unwrap();
        tells.recv_timeout(Duration::from_secs(60)).unwrap();
        drop(watch);
    }

    #[test]
    fn what_is_hidden_changes_nothing() {
        let of = |paths: &[&str]| {
            let all = Event::default();
            paths.iter().fold(all, |e, path| e.add_path(path.into()))
        };
        // The folder itself may well be in a hidden one.
        let root = Path::new("/a/.b");
        assert!(!matters(&of(&["/a/.b/.~一.tmp", "/a/.b/.git/x/y"]), root));
        assert!(matters(&of(&["/a/.b/.~一.tmp", "/a/.b/一.md"]), root));
    }
}
