//! The writer's folders and tags, in a column beside the list. Choosing one
//! narrows the list down to it.

use crate::library::{LibraryView, change_rows, tool};
use crate::settings;
use crate::theme::{Theme, title_bar};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ListAlignment, ListState,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, div, list, px, svg,
};
use objc2_foundation::NSString;
use ovid_library::shelf::Shelf;
use rust_i18n::t;
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The shelves for `folders` and for `tags`, in the order that the Finder has.
pub fn in_order(folders: BTreeSet<PathBuf>, tags: BTreeSet<PathBuf>) -> [Vec<Shelf>; 2] {
    let sorted = |paths: BTreeSet<PathBuf>, shelf: fn(PathBuf) -> Shelf| {
        let mut paths: Vec<_> = paths.into_iter().collect();
        paths.sort_by(|a, b| compare(a, b));
        paths.into_iter().map(shelf).collect()
    };
    [sorted(folders, Shelf::Folder), sorted(tags, Shelf::Tag)]
}

/// Name by name, so that a folder is followed by what is in it.
fn compare(a: &Path, b: &Path) -> Ordering {
    let string = |name: &OsStr| NSString::from_str(&name.to_string_lossy());
    let names = a.iter().zip(b);
    names
        .map(|(a, b)| Ordering::from(string(a).localizedStandardCompare(&string(b))))
        .find(|order| order.is_ne())
        .unwrap_or_else(|| a.iter().count().cmp(&b.iter().count()))
}

/// How wide the column is.
pub const WIDTH: f32 = 208.;

/// The folders, or the tags.
struct Group {
    /// What it is called in `locales`.
    name: &'static str,
    shelves: Vec<Shelf>,
    is_shut: bool,
}

/// What a shelf is called where the ones above it aren't shown.
pub fn name(shelf: &Shelf) -> String {
    let parts = shelf.path().iter().map(|part| part.to_string_lossy());
    let path = parts.collect::<Vec<_>>().join(" / ");
    match shelf {
        Shelf::Everything => t!("library.everything").into_owned(),
        Shelf::Folder(_) => path,
        Shelf::Tag(_) => format!("#{path}"),
    }
}

/// What the last part of a path is called.
pub fn last(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

#[derive(PartialEq)]
enum Row {
    Group(usize),
    Shelf(Shelf),
}

pub struct Shelves {
    chosen: Shelf,
    groups: [Group; 2],
    rows: Vec<Row>,
    list: ListState,
}

impl Shelves {
    pub fn new() -> Self {
        let group = |name| Group {
            name,
            shelves: vec![],
            is_shut: false,
        };
        Self {
            chosen: Shelf::Everything,
            groups: [group("folders"), group("tags")],
            rows: vec![],
            list: ListState::new(0, ListAlignment::Top, px(300.)),
        }
    }

    pub fn chosen(&self) -> &Shelf {
        &self.chosen
    }

    pub fn choose(&mut self, shelf: Shelf) {
        self.chosen = shelf;
    }

    /// Take in the folders and the tags there are now.
    pub fn take_in(&mut self, shelves: [Vec<Shelf>; 2]) {
        for (group, shelves) in self.groups.iter_mut().zip(shelves) {
            group.shelves = shelves;
        }
        self.set_rows();
    }

    /// Whether the chosen one is still there.
    pub fn has_chosen(&self) -> bool {
        let mut groups = self.groups.iter();
        self.chosen == Shelf::Everything || groups.any(|g| g.shelves.contains(&self.chosen))
    }

    fn set_rows(&mut self) {
        let mut rows = vec![];
        for (n, group) in self.groups.iter().enumerate() {
            if !group.shelves.is_empty() {
                rows.push(Row::Group(n));
            }
            if !group.is_shut {
                rows.extend(group.shelves.iter().cloned().map(Row::Shelf));
            }
        }
        change_rows(&self.list, &mut self.rows, rows);
    }

    /// All the folders, then all the tags.
    pub fn all(&self) -> Vec<Shelf> {
        let all = self.groups.iter().flat_map(|group| &group.shelves);
        all.cloned().collect()
    }

    // How it looks.

    pub fn column(&self, theme: Theme, cx: &mut Context<LibraryView>) -> impl IntoElement {
        let hide = tool(
            "hide_shelves",
            include_bytes!("../../../assets/images/shelves.svg"),
            theme,
        )
        .on_click(|_, _, cx| settings::change(cx, |s| s.shelves = false));
        let rows =
            cx.processor(move |this: &mut LibraryView, n, _, cx| this.shelves().row(n, theme, cx));
        div()
            .flex_none()
            .w(px(WIDTH))
            .px(px(10.))
            .bg(theme.side)
            .text_size(px(14.))
            .flex()
            .flex_col()
            .child(title_bar().justify_end().child(hide))
            .child(
                div()
                    .mt(px(6.))
                    .child(self.shelf(&Shelf::Everything, theme, cx)),
            )
            .child(list(self.list.clone(), rows).flex_1().min_h_0().pb(px(10.)))
    }

    fn row(&self, n: usize, theme: Theme, cx: &mut Context<LibraryView>) -> AnyElement {
        match self.rows.get(n) {
            Some(Row::Shelf(shelf)) => self.shelf(shelf, theme, cx).into_any_element(),
            Some(Row::Group(n)) => self.group(*n, theme, cx).into_any_element(),
            None => div().into_any_element(),
        }
    }

    fn group(&self, n: usize, theme: Theme, cx: &mut Context<LibraryView>) -> impl IntoElement {
        let group = &self.groups[n];
        let arrow: &[u8] = match group.is_shut {
            true => include_bytes!("../../../assets/images/shut.svg"),
            false => include_bytes!("../../../assets/images/open.svg"),
        };
        let line = div()
            .id(group.name)
            .debug_selector(|| group.name.into())
            .px(px(10.))
            .py(px(5.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .justify_between()
            .text_size(px(12.))
            .line_height(px(18.))
            .text_color(theme.muted)
            .hover(|d| d.bg(theme.side_pick))
            .on_click(cx.listener(move |this, _, _, cx| {
                let group = &mut this.shelves().groups[n];
                group.is_shut = !group.is_shut;
                this.shelves().set_rows();
                cx.notify();
            }))
            .child(t!(format!("library.{}", group.name)).into_owned())
            .child(svg().data(arrow).size(px(10.)).text_color(theme.muted));
        div().pt(px(16.)).pb(px(2.)).child(line)
    }

    fn shelf(
        &self,
        shelf: &Shelf,
        theme: Theme,
        cx: &mut Context<LibraryView>,
    ) -> impl IntoElement {
        let icon =
            |data: &[u8], color| svg().data(data).size(px(16.)).flex_none().text_color(color);
        let path = shelf.path();
        let name = last(path);
        let (id, icon, name) = match shelf {
            Shelf::Everything => (
                "everything".into(),
                icon(
                    include_bytes!("../../../assets/images/everything.svg"),
                    theme.ink,
                )
                .into_any_element(),
                t!("library.everything").into_owned(),
            ),
            Shelf::Folder(_) => (
                format!("folder {}", path.display()),
                icon(
                    include_bytes!("../../../assets/images/folder.svg"),
                    theme.muted,
                )
                .into_any_element(),
                name,
            ),
            Shelf::Tag(_) => (
                format!("tag {}", path.display()),
                div()
                    .flex_none()
                    .w(px(16.))
                    .text_center()
                    .text_color(theme.faint)
                    .child("#")
                    .into_any_element(),
                name,
            ),
        };
        let above = path.parent().map_or(0, |above| above.iter().count());
        let to = shelf.clone();
        let line = div()
            .id(id.clone())
            .debug_selector(|| id)
            .pl(px(10. + 20. * above as f32))
            .pr(px(10.))
            .py(px(6.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .hover(|d| d.bg(theme.side_pick))
            .when(*shelf == self.chosen, |d| d.bg(theme.side_pick))
            .on_click(cx.listener(move |this, _, _, cx| this.choose(to.clone(), cx)))
            .child(icon)
            .child(div().min_w_0().truncate().child(name));
        // Room between it and the next.
        div().pb(px(1.)).child(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelves_are_in_the_order_of_the_finder() {
        let order = |names: &[&str]| {
            let [folders, tags] =
                in_order(names.iter().map(PathBuf::from).collect(), BTreeSet::new());
            assert!(tags.is_empty());
            let names = folders
                .iter()
                .map(|shelf| shelf.path().display().to_string());
            names.collect::<Vec<_>>()
        };
        assert_eq!(order(&["B", "a", "C"]), ["a", "B", "C"]);
        assert_eq!(order(&["第10章", "第2章"]), ["第2章", "第10章"]);
        let nested = ["文章", "文章/年度总结", "文章/年度总结/一", "文章 2"];
        assert_eq!(order(&nested), nested);
    }
}
