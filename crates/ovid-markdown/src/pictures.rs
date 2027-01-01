//! Where the pictures of a piece are.

use crate::front_matter::front_matter;
use pulldown_cmark::{Event, Parser, Tag};
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

/// Whether the file is a picture, by its name, and of a kind that Ovid shows.
pub fn is_picture(path: &Path) -> bool {
    let kinds = ["png", "jpg", "jpeg", "gif", "webp", "svg"];
    path.extension()
        .is_some_and(|kind| kinds.iter().any(|k| kind.eq_ignore_ascii_case(k)))
}

/// The addresses of all that a piece with this text shows: Markdown's pictures, what
/// has a `src` in HTML, and what a field at the top says, such as `cover: a.jpg`. So
/// some of them are of something else, or lead nowhere.
pub fn addresses(text: &str) -> Vec<String> {
    #[allow(clippy::expect_used)]
    static SRC: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)\ssrc\s*=\s*(?:"([^"]+)"|'([^']+)'|([^\s"'>]+))"#)
            .expect("it is well formed")
    });
    let front = front_matter(text);
    let fields = front
        .as_ref()
        .and_then(|f| text.get(f.open.end..f.close.start));
    let fields = fields.unwrap_or_default().lines();
    let values = fields.filter_map(|line| Some(line.split_once([':', '='])?.1.trim()));
    let mut found: Vec<String> = values
        .map(|value| value.trim_matches(['"', '\'']).to_owned())
        .collect();
    let body = text.get(front.map_or(0, |f| f.range.end)..);
    let body = body.unwrap_or_default();
    // Most pieces have none, and needn't be parsed.
    if ["![", "src", "SRC"].iter().any(|mark| body.contains(mark)) {
        for event in Parser::new_ext(body, crate::dialect_options()) {
            match event {
                Event::Start(Tag::Image { dest_url, .. }) => found.push(dest_url.into_string()),
                Event::Html(html) | Event::InlineHtml(html) => {
                    let all = SRC.captures_iter(&html);
                    found.extend(all.map(|src| src.extract::<1>().1[0].to_owned()));
                }
                _ => {}
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_found_wherever_they_are() {
        let text = "---\ntitle: 山\ncover: \"images/a b.jpg\"\n---\n\n![](b.png) 和 ![甲][c]\n\n\
            <p>\n  <img width='9' src=\"./d.svg\">\n</p>\n\n字 <img src='e.png'/> <img src=h.png> 字\n\n\
            `![](f.png)` [g](g.png)\n\n[c]: <图/c 1.gif>\n";
        let all = [
            "山",
            "images/a b.jpg",
            "b.png",
            "图/c 1.gif",
            "./d.svg",
            "e.png",
            "h.png",
        ];
        assert_eq!(addresses(text), all);
        assert_eq!(addresses("+++\ncover = 'a.png'\n+++\n"), ["a.png"]);
        assert_eq!(addresses("<IMG SRC=\"a.png\">"), ["a.png"]);
        assert!(addresses("没有图").is_empty());
    }
}
