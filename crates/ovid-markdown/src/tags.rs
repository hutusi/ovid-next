//! Tags in running text: `#写作`, nested as `#编程/Rust`.
//!
//! Not Markdown, so the parser knows nothing of them. A tag starts at a `#`
//! that begins the line or follows a space, and runs to the next character
//! a tag cannot hold. Digits alone are not a tag (`#12` is an issue).

use std::ops::Range;

fn in_tag(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

/// The tags in `line`, each with its `#`.
pub fn tags(line: &str) -> Vec<Range<usize>> {
    let mut out = vec![];
    let mut before = None;
    let mut chars = line.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        let opens = c == '#' && before.is_none_or(char::is_whitespace);
        before = Some(c);
        if !opens {
            continue;
        }
        let mut end = start + 1;
        while let Some((i, c)) = chars.next_if(|&(_, c)| in_tag(c)) {
            end = i + c.len_utf8();
            before = Some(c);
        }
        let name = line.get(start + 1..end).unwrap_or_default();
        let trimmed = name.trim_end_matches('/');
        if trimmed.chars().any(char::is_alphabetic) && !trimmed.starts_with('/') {
            out.push(start..start + 1 + trimmed.len());
        }
    }
    out
}

/// Whether `line` holds tags and nothing else.
pub fn only_tags(line: &str) -> bool {
    let tags = tags(line);
    let named: usize = tags.iter().map(|t| t.len()).sum();
    let spaces: usize = line
        .chars()
        .filter(|c| c.is_whitespace())
        .map(char::len_utf8)
        .sum();
    !tags.is_empty() && named + spaces == line.len()
}

#[cfg(test)]
#[allow(clippy::string_slice)]
mod tests {
    use super::*;

    fn names(line: &str) -> Vec<&str> {
        tags(line).into_iter().map(|r| &line[r]).collect()
    }

    #[test]
    fn finds_tags_at_the_start_and_after_spaces() {
        assert_eq!(names("#写作 和 #编程/Rust，完"), ["#写作", "#编程/Rust"]);
        assert_eq!(names("C# 不是，a#b 也不是"), Vec::<&str>::new());
        assert_eq!(names("#a#b"), ["#a"]);
    }

    #[test]
    fn headings_and_numbers_are_not_tags() {
        assert_eq!(names("# 标题"), Vec::<&str>::new());
        assert_eq!(names("## 标题"), Vec::<&str>::new());
        assert_eq!(names("#12 and #3d"), ["#3d"]);
        assert_eq!(names("#/ #a/"), ["#a"]);
    }

    #[test]
    fn a_line_of_only_tags() {
        assert!(only_tags("#写作 #编程/AI "));
        assert!(!only_tags("#写作。"));
        assert!(!only_tags("写作"));
        assert!(!only_tags(""));
    }
}
