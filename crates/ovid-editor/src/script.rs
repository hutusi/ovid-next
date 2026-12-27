//! Which font each character is set in.
//!
//! A font's own fallback cannot decide this: the Latin font has “ ” ‘ ’ — …
//! too, so in Chinese text it would draw them narrow and off the character
//! grid. Chinese text takes them from the Chinese font instead, and the
//! text around a mark says which it is in.

use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Script {
    Latin,
    /// Chinese, Japanese and Korean.
    Han,
}

/// Always set in the Chinese font.
pub fn is_han(c: char) -> bool {
    matches!(u32::from(c),
        0x1100..=0x11FF        // Hangul jamo
        | 0x2E80..=0x303E      // radicals, CJK punctuation
        | 0x3041..=0x33FF      // kana, bopomofo, enclosed and squared
        | 0x3400..=0x4DBF | 0x4E00..=0x9FFF
        | 0xA960..=0xA97F | 0xAC00..=0xD7FF
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F      // vertical and small forms
        | 0xFF01..=0xFF60 | 0xFFE0..=0xFFE6
        | 0x20000..=0x3FFFF)
}

/// In both fonts, and different in each.
fn is_shared(c: char) -> bool {
    matches!(c, '“' | '”' | '‘' | '’' | '—' | '…' | '·')
}

/// `text` as runs of one script, in order, covering all of it.
pub fn runs(text: &str) -> Vec<(Range<usize>, Script)> {
    let mut out: Vec<(Range<usize>, Script)> = vec![];
    for (i, c, script) in scripts(text) {
        let end = i + c.len_utf8();
        match out.last_mut() {
            Some((r, s)) if *s == script => r.end = end,
            _ => out.push((i..end, script)),
        }
    }
    out
}

fn scripts(text: &str) -> Vec<(usize, char, Script)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    // What each character says about the text around it.
    let strong = |c: char| match c {
        c if is_han(c) => Some(Script::Han),
        c if c.is_alphanumeric() => Some(Script::Latin),
        _ => None,
    };
    let mut next: Vec<Option<Script>> = vec![None; chars.len()];
    let mut seen = None;
    for (slot, &(_, c)) in next.iter_mut().zip(&chars).rev() {
        *slot = seen;
        seen = strong(c).or(seen);
    }
    // At the start of a line a mark goes with the line as a whole.
    let han = chars.iter().filter(|(_, c)| is_han(*c)).count();
    let words = text.split_whitespace().filter(|w| !w.chars().any(is_han));
    let line = if han > 0 && han * 2 >= words.count() {
        Script::Han
    } else {
        Script::Latin
    };

    let mut before = None;
    // The open quotes, so that a closing one matches its opening one.
    let mut open: Vec<(char, Script)> = vec![];
    let mut out = Vec::with_capacity(chars.len());
    for (k, &(i, c)) in chars.iter().enumerate() {
        let script = if !is_shared(c) {
            if is_han(c) {
                Script::Han
            } else {
                Script::Latin
            }
        } else {
            let after = next.get(k).copied().flatten();
            let touching = |j: Option<usize>| {
                j.and_then(|j| chars.get(j))
                    .is_some_and(|(_, c)| strong(*c) == Some(Script::Latin))
            };
            // don’t, Coup d’État: inside a word.
            let in_word =
                matches!(c, '’' | '·' | '—') && touching(k.checked_sub(1)) && touching(Some(k + 1));
            let closes = |open: char| matches!((open, c), ('“', '”') | ('‘', '’'));
            if in_word {
                Script::Latin
            } else if let Some(at) = open.iter().rposition(|(o, _)| closes(*o)) {
                let (_, script) = open.swap_remove(at);
                open.truncate(at);
                script
            } else {
                match before {
                    Some(s) => s,
                    None if after.is_some() => line,
                    None => Script::Latin,
                }
            }
        };
        if matches!(c, '“' | '‘') {
            open.push((c, script));
        }
        // What is quoted does not change what the sentence around it is in.
        if let Some(s) = strong(c)
            && open.is_empty()
        {
            before = Some(s);
        }
        out.push((i, c, script));
    }
    out
}

#[cfg(test)]
#[allow(clippy::string_slice)]
mod tests {
    use super::*;

    fn han(text: &str) -> String {
        runs(text)
            .into_iter()
            .filter(|(_, s)| *s == Script::Han)
            .map(|(r, _)| &text[r])
            .collect::<Vec<_>>()
            .join("|")
    }

    #[test]
    fn mixed_text_splits_at_each_change() {
        assert_eq!(han("用 Rust 重写"), "用|重写");
        assert_eq!(han("第25期"), "第|期");
        assert_eq!(han("Hello, world."), "");
    }

    #[test]
    fn chinese_quotes_are_chinese_whatever_they_hold() {
        assert_eq!(
            han("这时候问它“你属于哪个文件夹”，多半"),
            "这时候问它“你属于哪个文件夹”，多半"
        );
        assert_eq!(han("他说“Hello”。"), "他说“|”。");
        assert_eq!(han("“Hello,” 他说得很轻"), "“|”|他说得很轻");
    }

    #[test]
    fn english_quotes_stay_english() {
        assert_eq!(han("Say “hello” — don’t wait…"), "");
        assert_eq!(han("The word “写作” means writing."), "写作");
        assert_eq!(han("他用 don’t 开头"), "他用|开头");
    }

    #[test]
    fn dashes_and_ellipses_follow_the_text_before() {
        assert_eq!(han("等一等——再说……"), "等一等——再说……");
        assert_eq!(han("列奥纳多·达·芬奇"), "列奥纳多·达·芬奇");
        assert_eq!(han("——"), "");
    }

    #[test]
    fn runs_cover_the_text() {
        for text in ["", "a", "中", "“", "中a“b”，c—", "😀中😀"] {
            let mut at = 0;
            for (r, _) in runs(text) {
                assert_eq!(r.start, at);
                at = r.end;
            }
            assert_eq!(at, text.len());
        }
    }
}
