//! How long a piece is: each Chinese character, kana or Hangul syllable is
//! a word, and other text counts by words. The same rule as the first Ovid,
//! so a piece keeps its length.

fn is_cjk(c: char) -> bool {
    matches!(u32::from(c),
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF
        | 0x3040..=0x30FF | 0xAC00..=0xD7AF | 0x20000..=0x2FA1F)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Count {
    pub characters: usize,
    pub words: usize,
}

impl Count {
    pub fn total(self) -> usize {
        self.characters + self.words
    }

    /// Whether its length is best given in characters (字).
    pub fn is_chinese(self) -> bool {
        self.characters > self.words
    }
}

pub fn count(text: &str) -> Count {
    let mut n = Count::default();
    let mut in_word = false;
    for c in text.chars() {
        if is_cjk(c) {
            n.characters += 1;
            in_word = false;
        } else if c.is_alphabetic() || c.is_numeric() {
            n.words += usize::from(!in_word);
            in_word = true;
        } else {
            in_word = in_word && matches!(c, '\'' | '’' | '-');
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_as_the_first_ovid_did() {
        for (text, n) in [
            ("你好世界", 4),
            ("hello world", 2),
            ("你好 world", 3),
            ("", 0),
            ("don’t stop", 2),
            ("well-known fact", 2),
            ("— ，。", 0),
            ("Rust重写", 3),
            ("第25期", 3),
            ("こんにちは 한국", 7),
        ] {
            assert_eq!(count(text).total(), n, "{text}");
        }
    }
}
