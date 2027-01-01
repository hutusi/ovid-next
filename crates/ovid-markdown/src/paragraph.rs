//! Putting something in a paragraph of its own, such as a picture.

use crate::commands::anatomy;
use crate::continuation::{is_blank, role, Lines, Role};
use crate::BlockIndex;
use std::ops::Range;

/// How `paragraphs` get in the place of `selection`, with a new, empty one below them:
/// what is to be replaced, and by what. They are in the list item or the quote that
/// the selection begins in.
pub fn insert(
    index: &BlockIndex,
    text: &impl Lines,
    selection: Range<usize>,
    paragraphs: &[String],
) -> (Range<usize>, String) {
    let line = text.line_of(selection.start);
    let start = text.line_start(line);
    let own = text.line_text(line);
    let before = own.get(..selection.start - start).unwrap_or_default();
    let last = text.line_of(selection.end);
    let after = text.line_text(last);
    let after = after.get(selection.end - text.line_start(last)..);
    let after = after.unwrap_or_default();

    let role = role(index, text, line);
    let parts = anatomy(&own);
    let prefix = match role {
        // The box of a task is the first thing in its item.
        Some(Role::Item) => parts.task.map_or(parts.marker_end, |task| task.start),
        _ => parts.indent_end,
    };
    let (prefix, words) = before.split_at_checked(prefix).unwrap_or((before, ""));
    let keep = |c| if matches!(c, '>' | '\t') { c } else { ' ' };
    let indent: String = prefix.chars().map(keep).collect();
    let apart = format!("\n{}\n{indent}", indent.trim_end());

    let has_words = !words.trim().is_empty();
    let follows = role != Some(Role::Item)
        && line
            .checked_sub(1)
            .is_some_and(|above| !is_blank(&text.line_text(above)));
    let mut with = match has_words {
        true => apart.clone(),
        false if follows => format!("\n{indent}"),
        false => String::new(),
    };
    with.push_str(&paragraphs.join(&apart));
    // Below a list one can begin the next item, which isn't in this one.
    let ends = after.trim().is_empty() && !indent.contains('>');
    with.push_str(if ends { "\n\n" } else { &apart });
    let from = match has_words {
        true => start + before.trim_end().len(),
        false => selection.start,
    };
    let to = selection.end + after.len() - after.trim_start().len();
    (from..to, with)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Text(String);

    impl Lines for Text {
        fn line_of(&self, offset: usize) -> usize {
            let before = &self.0.as_bytes()[..offset];
            before.iter().filter(|&&b| b == b'\n').count()
        }
        fn line_start(&self, line: usize) -> usize {
            let before = self.0.split_inclusive('\n').take(line);
            before.map(str::len).sum()
        }
        fn line_text(&self, line: usize) -> String {
            self.0.split('\n').nth(line).unwrap().into()
        }
        fn slice(&self, range: Range<usize>) -> Option<String> {
            self.0.get(range).map(str::to_owned)
        }
    }

    /// `text` with a picture in the place of what is between two `|`, or where the
    /// only one is. In the result `|` is the caret.
    fn put(text: &str) -> String {
        let from = text.find('|').unwrap();
        let to = text.rfind('|').unwrap().max(from + 1) - 1;
        let mut text = Text(text.replace('|', ""));
        let index = BlockIndex::parse(&text.0);
        let (range, with) = insert(&index, &text, from..to, &["![](p)".into()]);
        text.0.replace_range(range, &(with + "|"));
        text.0
    }

    #[test]
    fn a_picture_gets_a_paragraph_of_its_own() {
        for (text, then) in [
            ("|", "![](p)\n\n|"),
            ("一|", "一\n\n![](p)\n\n|"),
            ("一 | 二", "一\n\n![](p)\n\n|二"),
            ("一\n\n|\n\n二", "一\n\n![](p)\n\n|\n\n二"),
            ("一|二\n三|四", "一\n\n![](p)\n\n|四"),
            ("一\n|", "一\n\n![](p)\n\n|"),
            ("|一", "![](p)\n\n|一"),
            ("# 一|\n\n二", "# 一\n\n![](p)\n\n|\n\n二"),
            // In the item, but what comes next can be another one.
            ("- 一|\n- 二", "- 一\n\n  ![](p)\n\n|\n- 二"),
            ("1. 一|二", "1. 一\n\n   ![](p)\n\n   |二"),
            ("1. 一\n\n   二|", "1. 一\n\n   二\n\n   ![](p)\n\n|"),
            ("- [ ] 一|", "- [ ] 一\n\n  ![](p)\n\n|"),
            ("|- 一", "![](p)\n\n|- 一"),
            ("> 一|\n> 二", "> 一\n>\n> ![](p)\n>\n> |\n> 二"),
            ("> - 一|", "> - 一\n>\n>   ![](p)\n>\n>   |"),
        ] {
            assert_eq!(put(text), then, "{text:?}");
        }
    }
}
