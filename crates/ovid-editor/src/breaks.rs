//! Where a line of text wraps.
//!
//! Unicode's rules (UAX #14) keep `，` and `。` off the start of a line but
//! read “ and ” as one ambiguous class, which glues Chinese text to its
//! quotes. The rules here add what Chinese typesetting asks for: nothing
//! that closes starts a line, nothing that opens ends one, a dash or an
//! ellipsis is never split, and a closing mark may hang by its empty half.

use crate::script::is_han;
use icu_segmenter::LineSegmenter;
use icu_segmenter::options::LineBreakOptions;
use unicode_segmentation::UnicodeSegmentation;

/// Never first on a line (行首禁则).
fn never_first(c: char) -> bool {
    matches!(
        c,
        '，' | '。'
            | '、'
            | '；'
            | '：'
            | '？'
            | '！'
            | '．'
            | '·'
            | '・'
            | '…'
            | '”'
            | '’'
            | '）'
            | '》'
            | '〉'
            | '」'
            | '』'
            | '】'
            | '〕'
            | '〗'
            | '〙'
            | '〛'
            | '］'
            | '｝'
            | '〞'
            | '％'
            | '‰'
            | '℃'
            | '～'
            | '〜'
            | 'ー'
            | '々'
            | '〻'
    )
}

/// Never last on a line (行尾禁则).
fn never_last(c: char) -> bool {
    matches!(
        c,
        '“' | '‘'
            | '（'
            | '《'
            | '〈'
            | '「'
            | '『'
            | '【'
            | '〔'
            | '〖'
            | '〘'
            | '〚'
            | '［'
            | '｛'
            | '〝'
            | '￥'
            | '＄'
    )
}

/// Drawn in the left half of its square, so at the end of a line its right
/// half may pass the edge.
fn may_hang(c: char) -> bool {
    matches!(
        c,
        '，' | '。'
            | '、'
            | '；'
            | '：'
            | '．'
            | '”'
            | '’'
            | '）'
            | '》'
            | '〉'
            | '」'
            | '』'
            | '】'
            | '〕'
            | '〗'
            | '］'
            | '｝'
    )
}

/// Chinese text, for deciding what a quote beside it does.
fn is_chinese_side(c: char) -> bool {
    is_han(c) || is_shared_mark(c)
}

fn is_shared_mark(c: char) -> bool {
    matches!(c, '—' | '…' | '“' | '”' | '‘' | '’')
}

/// Whether the text may break between `before` and `after`, given what
/// Unicode says.
fn allowed(before: char, after: char, unicode: bool) -> bool {
    let apostrophe = |c: char| c == '’';
    // don’t, and ’90s: not a Chinese quote.
    if (apostrophe(after) && before.is_alphanumeric() && !is_han(before))
        || (apostrophe(before) && after.is_alphanumeric() && !is_han(after))
    {
        return unicode;
    }
    if never_first(after) || never_last(before) {
        return false;
    }
    if before == after && matches!(before, '—' | '…') {
        return false;
    }
    // A quote opens or closes; beside Chinese the line may break outside it.
    if matches!(after, '“' | '‘') && is_chinese_side(before) {
        return true;
    }
    if matches!(before, '”' | '’') && is_chinese_side(after) {
        return true;
    }
    unicode
}

/// The offsets in `text` where a line may break, in order, without its
/// start and end.
pub fn opportunities(text: &str) -> Vec<usize> {
    let segmenter = LineSegmenter::new_for_non_complex_scripts(LineBreakOptions::default());
    let mut unicode = segmenter.segment_str(text).peekable();
    let mut out = vec![];
    let mut before: Option<char> = None;
    for (i, c) in text.char_indices() {
        while unicode.next_if(|&u| u < i).is_some() {}
        let here = unicode.peek() == Some(&i);
        if let Some(b) = before
            && allowed(b, c, here)
        {
            out.push(i);
        }
        before = Some(c);
    }
    out
}

/// Where each character of a shaped line starts, in pixels.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Advances {
    /// Byte offset and x of each glyph cluster, in text order, and last the
    /// text's length and width.
    stops: Vec<(usize, f32)>,
}

impl Advances {
    /// From the clusters' starts, in any order, and the end of the line.
    pub fn new(mut stops: Vec<(usize, f32)>, len: usize, width: f32) -> Self {
        stops.retain(|s| s.0 < len);
        stops.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        stops.dedup_by_key(|s| s.0);
        if stops.first().is_none_or(|s| s.0 != 0) {
            stops.insert(0, (0, 0.0));
        }
        if len > 0 {
            stops.push((len, width));
        } else {
            stops = vec![(0, width)];
        }
        Self { stops }
    }

    /// The x of `offset`. Inside a cluster (a ligature) it is in
    /// proportion, so a caret moves through “ffi” in three steps.
    pub fn x(&self, offset: usize) -> f32 {
        match self.stops.binary_search_by_key(&offset, |s| s.0) {
            Ok(i) => self.stops.get(i).map_or(0.0, |s| s.1),
            Err(i) => {
                let before = i.checked_sub(1).and_then(|i| self.stops.get(i));
                match (before, self.stops.get(i)) {
                    (Some(a), Some(b)) => {
                        let part = (offset - a.0) as f32 / (b.0 - a.0) as f32;
                        a.1 + (b.1 - a.1) * part
                    }
                    (Some(a), None) => a.1,
                    _ => 0.0,
                }
            }
        }
    }
}

/// The offsets where the rows after the first start, for rows of `first`
/// and then `rest` pixels.
pub fn wrap(text: &str, at: &Advances, width: f32) -> Vec<usize> {
    if at.x(text.len()) <= width {
        return vec![];
    }
    // Rounding must not push the last character of an exact fit down.
    let width = width + 0.01;
    let mut rows = vec![];
    let mut row = 0;
    let mut fits: Option<usize> = None;
    let ends = opportunities(text).into_iter().chain([text.len()]);
    for end in ends {
        while end > row && inked(text, at, row, end) > width {
            let next = match fits.filter(|&f| f > row) {
                Some(f) => f,
                None => match forced(text, at, row, end, width) {
                    Some(f) => f,
                    None => break,
                },
            };
            rows.push(next);
            row = next;
            fits = None;
        }
        fits = Some(end);
    }
    rows
}

/// How wide `row..end` is as a row: without the spaces that end it, and
/// without the empty half of a closing mark.
fn inked(text: &str, at: &Advances, row: usize, end: usize) -> f32 {
    let s = text.get(row..end).unwrap_or_default();
    let s = s.trim_end_matches([' ', '\t']);
    let end = row + s.len();
    let hang = match s.chars().next_back() {
        Some(c) if may_hang(c) => {
            let glyph = at.x(end) - at.x(end - c.len_utf8());
            glyph / 2.0
        }
        _ => 0.0,
    };
    at.x(end) - at.x(row) - hang
}

/// Where to break a word longer than a row: after as many characters as
/// fit, at least one, and still not before a closing mark if that can be
/// helped. `None` when it is a single character.
fn forced(text: &str, at: &Advances, row: usize, end: usize, width: f32) -> Option<usize> {
    let word = text.get(row..end)?;
    let mut best = None;
    let mut poor = None;
    let mut before: Option<char> = None;
    for (i, g) in word.grapheme_indices(true) {
        let o = row + i;
        if i > 0 {
            if poor.is_some() && at.x(o) - at.x(row) > width {
                break;
            }
            poor = Some(o);
            let after = g.chars().next();
            if !after.is_some_and(never_first) && !before.is_some_and(never_last) {
                best = Some(o);
            }
        }
        before = g.chars().next_back();
    }
    best.or(poor)
}

#[cfg(test)]
#[allow(clippy::string_slice)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Rows of `text` when a Chinese character is 2 wide and others 1.
    fn rows(text: &str, width: usize) -> Vec<&str> {
        let mut x = 0.0;
        let mut stops = vec![];
        for (i, c) in text.char_indices() {
            stops.push((i, x));
            x += if is_han(c) || is_shared_mark(c) {
                2.0
            } else {
                1.0
            };
        }
        let at = Advances::new(stops, text.len(), x);
        let mut out = vec![];
        let mut from = 0;
        for to in wrap(text, &at, width as f32)
            .into_iter()
            .chain([text.len()])
        {
            out.push(&text[from..to]);
            from = to;
        }
        out
    }

    #[test]
    fn a_comma_goes_with_the_word_before_it() {
        // The comma does not fit even with its half hanging.
        assert_eq!(
            rows("打开软件，整理文件夹", 8),
            ["打开软", "件，整理", "文件夹"]
        );
    }

    #[test]
    fn a_closing_mark_hangs_by_half() {
        assert_eq!(
            rows("打开软件，整理文件夹", 9),
            ["打开软件，", "整理文件", "夹"]
        );
        assert_eq!(rows("他说：“好。”然后", 13), ["他说：“好。”", "然后"]);
    }

    #[test]
    fn a_line_may_break_before_an_opening_quote() {
        assert_eq!(rows("这时候问它“你属于", 10), ["这时候问它", "“你属于"]);
        assert_eq!(rows("这时候问它“你属于", 12), ["这时候问它", "“你属于"]);
        assert_eq!(rows("“文件夹”多半", 8), ["“文件", "夹”多半"]);
        assert_eq!(rows("“文件夹”多半", 10), ["“文件夹”", "多半"]);
    }

    #[test]
    fn dashes_and_ellipses_stay_whole() {
        assert_eq!(rows("等一等——再说", 8), ["等一等", "——再说"]);
        assert_eq!(rows("等一等……再说", 8), ["等一", "等……再", "说"]);
    }

    #[test]
    fn english_breaks_at_spaces_and_keeps_its_apostrophes() {
        assert_eq!(rows("I don’t know", 9), ["I don’t ", "know"]);
        assert_eq!(
            rows("something you invent", 12),
            ["something ", "you invent"]
        );
    }

    #[test]
    fn english_in_chinese_moves_as_a_word() {
        assert_eq!(
            rows("我们用 Rust 重写它", 9),
            ["我们用 ", "Rust 重写", "它"]
        );
        assert_eq!(rows("第25期内容", 5), ["第25", "期内", "容"]);
    }

    #[test]
    fn a_word_longer_than_the_row_is_cut() {
        assert_eq!(rows("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(rows("好abcdefgh", 4), ["好", "abcd", "efgh"]);
    }

    #[test]
    fn a_row_narrower_than_a_character_still_ends() {
        assert_eq!(rows("写作", 1), ["写", "作"]);
        assert_eq!(rows("", 1), [""]);
    }

    #[test]
    fn a_ligature_is_divided_evenly() {
        let at = Advances::new(vec![(0, 0.0), (3, 9.0)], 4, 12.0);
        assert_eq!([at.x(1), at.x(2), at.x(3), at.x(4)], [3.0, 6.0, 9.0, 12.0]);
        assert_eq!(Advances::new(vec![], 0, 0.0).x(0), 0.0);
    }

    fn prose() -> impl Strategy<Value = String> {
        let part = prop_oneof![
            4 => "[一-龥]{1,6}",
            2 => "[，。！？；：、）》」”’…]",
            2 => "[（《「“‘]",
            1 => Just("——".to_owned()),
            1 => Just("……".to_owned()),
            2 => " ?[a-z]{1,12}[.,]? ?",
            1 => "[0-9]{1,4}%?",
        ];
        prop::collection::vec(part, 0..24).prop_map(|p| p.concat())
    }

    proptest! {
        #[test]
        fn rows_keep_the_text_and_the_rules(text in prose(), width in 4usize..60) {
            let rows = rows(&text, width);
            prop_assert_eq!(rows.concat(), text.clone());
            let mut at = 0;
            for pair in rows.windows(2) {
                let [a, b] = pair else { continue };
                prop_assert!(!b.is_empty());
                at += a.len();
                // Only a run with no other way to break may break a rule.
                if opportunities(&text).contains(&at) {
                    prop_assert!(!never_first(b.chars().next().unwrap()) , "{:?}", rows);
                    prop_assert!(!never_last(a.chars().next_back().unwrap()), "{:?}", rows);
                }
            }
        }
    }
}
