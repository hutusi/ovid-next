//! The editor as a writer uses it: keys and input methods in, text out.

use crate::compare::Comparison;
use crate::editor::{Editor, Unit, actions::*, key_bindings};
use crate::pictures::{Pictures, read};
use crate::style::PageStyle;
use gpui::{
    Action as _, Entity, EntityInputHandler as _, Focusable as _, TestAppContext,
    VisualTestContext, px, size,
};
use ovid_markdown::BlockIndex;
use ovid_text::Buffer;
use proptest::prelude::*;

/// An editor on `text`, in which `|` is the caret.
fn open<'a>(text: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let caret = text.find('|').unwrap_or(0);
    let buffer = Buffer::open(text.replacen('|', "", 1).as_bytes()).unwrap();
    let (editor, cx) = cx.add_window_view(|window, cx| {
        let mut editor = Editor::new(buffer, PageStyle::default(), cx);
        editor.place_caret(caret, cx);
        window.focus(&editor.focus_handle(cx), cx);
        editor
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.run_until_parked();
    (editor, cx)
}

/// The text, with the caret (and the other end of a selection) in it.
fn state(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    editor.read_with(cx, |e, _| {
        let mut text = e.text();
        let (a, b) = (e.anchor.min(e.caret), e.anchor.max(e.caret));
        text.insert(b, '|');
        if a != b {
            text.insert(a, '|');
        }
        text
    })
}

/// What an input method shows while composing, with its caret at the end.
fn compose(editor: &Entity<Editor>, text: &str, cx: &mut VisualTestContext) {
    let end = text.encode_utf16().count();
    editor.update_in(cx, |e, window, cx| {
        e.replace_and_mark_text_in_range(None, text, Some(end..end), window, cx);
    });
}

fn insert(editor: &Entity<Editor>, text: &str, cx: &mut VisualTestContext) {
    editor.update_in(cx, |e, window, cx| {
        e.replace_text_in_range(None, text, window, cx)
    });
}

#[gpui::test]
fn chinese_is_composed_and_undone_as_one_step(cx: &mut TestAppContext) {
    let (e, cx) = open("写作|。", cx);
    for pinyin in ["n", "ni", "ni h", "ni ha", "ni hao"] {
        compose(&e, pinyin, cx);
    }
    assert_eq!(state(&e, cx), "写作ni hao|。");
    e.update_in(cx, |e, window, cx| {
        assert_eq!(e.marked_text_range(window, cx), Some(2..8));
    });
    insert(&e, "你好", cx);
    assert_eq!(state(&e, cx), "写作你好|。");
    compose(&e, "ma", cx);
    insert(&e, "吗", cx);
    cx.dispatch_action(Undo);
    assert_eq!(state(&e, cx), "写作你好|。");
    cx.dispatch_action(Undo);
    assert_eq!(state(&e, cx), "写作|。");
    cx.dispatch_action(Redo);
    assert_eq!(state(&e, cx), "写作你好|。");
}

#[gpui::test]
fn a_cancelled_composition_leaves_no_trace(cx: &mut TestAppContext) {
    let (e, cx) = open("写作|", cx);
    compose(&e, "n", cx);
    compose(&e, "ni", cx);
    compose(&e, "", cx);
    assert_eq!(state(&e, cx), "写作|");
    e.update_in(cx, |e, window, cx| {
        assert!(!e.is_dirty());
        assert_eq!(e.marked_text_range(window, cx), None);
    });
    cx.dispatch_action(Undo);
    assert_eq!(state(&e, cx), "写作|");
}

#[gpui::test]
fn composing_replaces_the_selection(cx: &mut TestAppContext) {
    let (e, cx) = open("|旧的字", cx);
    cx.simulate_keystrokes("shift-right shift-right");
    assert_eq!(state(&e, cx), "|旧的|字");
    compose(&e, "xin", cx);
    insert(&e, "新", cx);
    assert_eq!(state(&e, cx), "新|字");
    cx.dispatch_action(Undo);
    assert_eq!(e.read_with(cx, |e, _| e.text()), "旧的字");
}

#[gpui::test]
fn the_input_methods_caret_is_kept(cx: &mut TestAppContext) {
    let (e, cx) = open("😀|", cx);
    e.update_in(cx, |e, window, cx| {
        e.replace_and_mark_text_in_range(None, "你hao", Some(1..1), window, cx);
        assert_eq!(e.marked_text_range(window, cx), Some(2..6));
        // Part of the composition, as Japanese input methods replace it.
        e.replace_and_mark_text_in_range(Some(3..6), "好", Some(1..1), window, cx);
        assert_eq!(e.text(), "😀你好");
    });
}

#[gpui::test]
fn what_an_input_method_commits_is_only_text(cx: &mut TestAppContext) {
    // No Markdown rule may fire on what an input method commits.
    for text in ["# ", "- ", "“”", "（）", "**", "> ", "1. "] {
        let (e, cx) = open("|", cx);
        compose(&e, "x", cx);
        insert(&e, text, cx);
        assert_eq!(state(&e, cx), format!("{text}|"));
    }
}

#[gpui::test]
fn a_click_keeps_what_was_composed(cx: &mut TestAppContext) {
    let (e, cx) = open("写作|", cx);
    compose(&e, "hao", cx);
    // GPUI also tells the input method, which it does for nothing else.
    cx.simulate_click(gpui::point(px(300.), px(60.)), Default::default());
    e.update_in(cx, |e, window, cx| {
        assert_eq!(e.marked_text_range(window, cx), None);
        assert_eq!(e.text(), "写作hao");
    });
}

#[gpui::test]
fn enter_starts_a_paragraph_and_backspace_takes_it_back(cx: &mut TestAppContext) {
    let (e, cx) = open("第一段|\n\n第二段", cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(state(&e, cx), "第一段\n\n|\n\n第二段");
    cx.simulate_keystrokes("backspace");
    assert_eq!(state(&e, cx), "第一段|\n\n第二段");
    cx.simulate_keystrokes("shift-enter");
    assert_eq!(state(&e, cx), "第一段\n|\n\n第二段");
}

#[gpui::test]
fn enter_divides_a_paragraph_and_backspace_joins_it(cx: &mut TestAppContext) {
    let (e, cx) = open("前半|后半", cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(state(&e, cx), "前半\n\n|后半");
    cx.simulate_keystrokes("backspace");
    assert_eq!(state(&e, cx), "前半|后半");
    cx.simulate_keystrokes("enter left delete");
    assert_eq!(state(&e, cx), "前半|后半");
}

#[gpui::test]
fn enter_continues_a_list_and_leaves_it(cx: &mut TestAppContext) {
    let (e, cx) = open("- 一|", cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(state(&e, cx), "- 一\n- |");
    cx.simulate_keystrokes("enter");
    assert_eq!(state(&e, cx), "- 一\n\n|");
    let (e, cx) = open("```\na|\n```", cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(state(&e, cx), "```\na\n|\n```");
}

#[gpui::test]
fn enter_in_code_stays_in_the_code(cx: &mut TestAppContext) {
    for (before, after) in [
        ("```\nab|cd\n```", "```\nab\n|cd\n```"),
        ("> ```\n> ab|cd\n> ```", "> ```\n> ab\n> |cd\n> ```"),
        (
            "- 写\n\n  ```\n  ab|cd\n  ```",
            "- 写\n\n  ```\n  ab\n  |cd\n  ```",
        ),
    ] {
        let (e, cx) = open(before, cx);
        cx.simulate_keystrokes("enter");
        assert_eq!(state(&e, cx), after);
    }
}

#[gpui::test]
fn backspace_takes_a_heading_mark_whole(cx: &mut TestAppContext) {
    let (e, cx) = open("## |标题", cx);
    cx.simulate_keystrokes("backspace");
    assert_eq!(state(&e, cx), "|标题");
}

#[gpui::test]
fn arrows_step_over_the_space_between_paragraphs(cx: &mut TestAppContext) {
    let (e, cx) = open("一|\n\n二", cx);
    cx.simulate_keystrokes("right");
    assert_eq!(state(&e, cx), "一\n\n|二");
    cx.simulate_keystrokes("left");
    assert_eq!(state(&e, cx), "一|\n\n二");
    cx.simulate_keystrokes("down");
    assert_eq!(state(&e, cx), "一\n\n二|");
    cx.simulate_keystrokes("up up");
    assert_eq!(state(&e, cx), "|一\n\n二");
}

#[gpui::test]
fn words_are_chinese_words(cx: &mut TestAppContext) {
    let (e, cx) = open("打开软件，|", cx);
    cx.simulate_keystrokes("alt-left");
    assert_eq!(state(&e, cx), "打开|软件，");
    cx.simulate_keystrokes("alt-backspace");
    assert_eq!(state(&e, cx), "|软件，");
    cx.simulate_keystrokes("alt-shift-right");
    assert_eq!(state(&e, cx), "|软件|，");
}

#[gpui::test]
fn line_ends_and_the_document(cx: &mut TestAppContext) {
    let (e, cx) = open("## 标|题\n\n二", cx);
    cx.simulate_keystrokes("cmd-left");
    assert_eq!(state(&e, cx), "## |标题\n\n二");
    cx.simulate_keystrokes("cmd-left");
    assert_eq!(state(&e, cx), "|## 标题\n\n二");
    cx.simulate_keystrokes("cmd-right");
    assert_eq!(state(&e, cx), "## 标题|\n\n二");
    cx.simulate_keystrokes("cmd-down");
    assert_eq!(state(&e, cx), "## 标题\n\n二|");
    cx.simulate_keystrokes("cmd-shift-up");
    assert_eq!(state(&e, cx), "|## 标题\n\n二|");
}

#[gpui::test]
fn bold_is_put_on_and_taken_off(cx: &mut TestAppContext) {
    let (e, cx) = open("我更愿意|先写下来", cx);
    cx.simulate_keystrokes("cmd-shift-right cmd-b");
    assert_eq!(e.read_with(cx, |e, _| e.text()), "我更愿意**先写下来**");
    cx.simulate_keystrokes("cmd-b");
    assert_eq!(e.read_with(cx, |e, _| e.text()), "我更愿意先写下来");
}

#[gpui::test]
fn bold_is_taken_off_deep_in_a_list(cx: &mut TestAppContext) {
    for before in [
        "- 写\n\n    - **字|体**",
        "- 写\n    - 作\n        - **字|体**",
    ] {
        let (e, cx) = open(before, cx);
        cx.simulate_keystrokes("cmd-b");
        assert_eq!(state(&e, cx), before.replace("**", ""));
    }
}

#[gpui::test]
fn typing_with_the_mouse_held_down_is_kept(cx: &mut TestAppContext) {
    let (e, cx) = open("|abc", cx);
    e.update(cx, |e, cx| e.press((1, false), Unit::Character, false, cx));
    cx.simulate_keystrokes("cmd-a");
    insert(&e, "你", cx);
    e.update(cx, |e, cx| e.drag_to((0, false), cx));
    insert(&e, "好", cx);
    assert!(state(&e, cx).contains('好'));
}

#[gpui::test]
fn windows_line_endings_stay(cx: &mut TestAppContext) {
    let (e, cx) = open("a\r\nb|\r\n", cx);
    cx.simulate_keystrokes("enter");
    insert(&e, "c", cx);
    assert_eq!(e.read_with(cx, |e, _| e.text()), "a\r\nb\r\n\r\nc\r\n");
}

#[gpui::test]
fn cut_copy_and_paste(cx: &mut TestAppContext) {
    let (e, cx) = open("|一二三", cx);
    cx.simulate_keystrokes("shift-right cmd-x");
    assert_eq!(state(&e, cx), "|二三");
    cx.simulate_keystrokes("cmd-right cmd-v");
    assert_eq!(state(&e, cx), "二三一|");
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(e.read_with(cx, |e, _| e.text()), "二三");
}

#[gpui::test]
fn another_apps_change_is_one_undoable_step(cx: &mut TestAppContext) {
    let (e, cx) = open("一\n\n二|", cx);
    e.update(cx, |e, cx| {
        e.reload("一\n\n新\n\n二".as_bytes(), cx).unwrap()
    });
    assert_eq!(state(&e, cx), "一\n\n新\n\n二|");
    assert!(!e.read_with(cx, |e, _| e.is_dirty()));
    cx.dispatch_action(Undo);
    assert_eq!(e.read_with(cx, |e, _| e.text()), "一\n\n二");
}

/// Text written above what is being read does not move it.
#[gpui::test]
fn the_view_stays_on_its_line(cx: &mut TestAppContext) {
    let long = vec!["一段文字"; 200].join("\n\n");
    let (e, cx) = open(&long, cx);
    e.update_in(cx, |e, window, _| {
        let ts = window.text_system().clone();
        e.scroll_by(3000.0, &ts);
    });
    let before = e.read_with(cx, |e, _| (e.top, e.buffer.len_lines()));
    assert!(before.0.line > 20);
    e.update_in(cx, |e, _, cx| {
        e.splice(0..0, "新\n\n新\n\n", cx);
        e.follow = false;
    });
    cx.run_until_parked();
    let after = e.read_with(cx, |e, _| (e.top, e.buffer.len_lines()));
    assert_eq!(after.1, before.1 + 4);
    assert_eq!(after.0.line, before.0.line + 4);
    assert_eq!(after.0.y, before.0.y);
}

#[gpui::test]
fn the_caret_stays_in_view(cx: &mut TestAppContext) {
    let long = vec!["一段文字"; 300].join("\n\n");
    let (e, cx) = open(&long, cx);
    for keys in [
        "cmd-down",
        "cmd-up",
        "pagedown pagedown",
        "pageup",
        "cmd-down up up",
    ] {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        e.update_in(cx, |e, window, cx| {
            let at = e.buffer.byte_to_utf16(e.caret);
            let bounds = e.bounds_for_range(at..at, Default::default(), window, cx);
            let bounds = bounds.unwrap();
            assert!(
                bounds.top() >= px(0.) && bounds.bottom() <= px(600.),
                "{keys}: {bounds:?}"
            );
        });
    }
}

#[gpui::test]
fn the_caret_stays_where_it_is_when_the_rows_change(cx: &mut TestAppContext) {
    let text = "写作最难的部分，往往不是开头，而是坐下来之前的那十分钟。打开软件，整理文件夹，换一个字体，再换回来。";
    let (e, cx) = open(&vec![text; 60].join("\n\n"), cx);
    let place = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        e.update_in(cx, |e, window, cx| {
            let at = e.buffer.byte_to_utf16(e.caret);
            let bounds = e.bounds_for_range(at..at, Default::default(), window, cx);
            f32::from(bounds.unwrap().center().y)
        })
    };
    for _ in 0..50 {
        cx.simulate_keystrokes("down");
    }
    let before = place(cx);
    for wide in [460., 1000., 620., 800.] {
        cx.simulate_resize(size(px(wide), px(600.)));
        assert!((place(cx) - before).abs() < 1., "{wide} wide");
    }
    let style = PageStyle {
        text_size: 26.,
        ..PageStyle::default()
    };
    e.update(cx, |e, cx| e.set_style(style, cx));
    assert!((place(cx) - before).abs() < 20.);
    // Somewhere else, that is what one is looking at.
    e.update_in(cx, |e, window, cx| {
        e.scroll_by(2000., &window.text_system().clone());
        cx.notify();
    });
    cx.run_until_parked();
    let line = e.read_with(cx, |e, _| e.top.line);
    cx.simulate_resize(size(px(500.), px(600.)));
    cx.run_until_parked();
    assert_eq!(e.read_with(cx, |e, _| e.top.line), line);
}

#[derive(Debug, Clone)]
enum Step {
    Key(&'static str),
    Quote,
    Heading,
    Type(String),
    Compose(Vec<String>, &'static str, String),
    Click(f32, f32),
}

fn step() -> impl Strategy<Value = Step> {
    let key = prop::sample::select(vec![
        "enter",
        "shift-enter",
        "backspace",
        "delete",
        "left",
        "right",
        "up",
        "down",
        "alt-left",
        "alt-right",
        "alt-backspace",
        "alt-delete",
        "cmd-backspace",
        "cmd-left",
        "cmd-right",
        "cmd-up",
        "cmd-down",
        "pageup",
        "pagedown",
        "shift-left",
        "shift-right",
        "shift-up",
        "shift-down",
        "cmd-a",
        "cmd-z",
        "cmd-shift-z",
        "cmd-x",
        "cmd-v",
        "cmd-b",
        "cmd-i",
        "cmd-k",
    ]);
    let text = prop::sample::select(vec![
        "写",
        "。",
        "“你好”",
        "a",
        " ",
        "# ",
        "- ",
        "> ",
        "**",
        "`",
        "```",
        "---",
        "| a |",
        "$$",
        "😀",
        "é",
        "#写作",
        "\n",
        "[[",
        "](x)",
        "\t",
    ]);
    let again = key.clone();
    prop_oneof![
        6 => key.clone().prop_map(Step::Key),
        1 => Just(Step::Quote),
        1 => Just(Step::Heading),
        6 => text.prop_map(|t| Step::Type(t.to_owned())),
        3 => (prop::collection::vec("[a-z ']{0,6}", 1..4), again, "[一-龥，。]{0,3}")
            .prop_map(|(p, k, c)| Step::Compose(p, k, c)),
        2 => (0f32..800., 0f32..600.).prop_map(|(x, y)| Step::Click(x, y)),
    ]
}

#[gpui::test]
fn bold_leaves_code_alone(cx: &mut TestAppContext) {
    let (e, cx) = open("|写作\n\n```rust\nfn main() {}\n```\n\n再写", cx);
    cx.dispatch_action(SelectAll);
    cx.dispatch_action(Bold);
    let bold = "**写作**\n\n```rust\nfn main() {}\n```\n\n**再写**";
    assert_eq!(e.read_with(cx, |e, _| e.text()), bold);
    cx.dispatch_action(Undo);
    let (e, cx) = open("```\n|code\n```\n", cx);
    cx.dispatch_action(Bold);
    assert_eq!(state(&e, cx), "```\n|code\n```\n");
}

#[gpui::test]
fn bold_leaves_code_in_lists_and_quotes_alone(cx: &mut TestAppContext) {
    for (before, after) in [
        (
            "> 引\n>\n> ```\n> let a = 1;\n> ```",
            "> **引**\n>\n> ```\n> let a = 1;\n> ```",
        ),
        (
            "- 项\n\n  ```\n  let a = 1;\n  ```\n- 又一项",
            "- **项**\n\n  ```\n  let a = 1;\n  ```\n- **又一项**",
        ),
    ] {
        let (e, cx) = open(before, cx);
        cx.dispatch_action(SelectAll);
        cx.dispatch_action(Bold);
        assert_eq!(e.read_with(cx, |e, _| e.text()), after);
    }
    let (e, cx) = open("> ```\n> le|t\n> ```", cx);
    cx.dispatch_action(Bold);
    assert_eq!(state(&e, cx), "> ```\n> le|t\n> ```");
}

#[gpui::test]
fn paragraphs_are_made_headings_and_quotes(cx: &mut TestAppContext) {
    let (e, cx) = open("第一段，\n还是第|一段。\n\n```\ncode\n```", cx);
    cx.dispatch_action(Heading);
    assert!(state(&e, cx).starts_with("第一段，\n## 还是第|一段。\n"));
    cx.dispatch_action(Heading);
    cx.dispatch_action(Quote);
    let quoted = "> 第一段，\n> 还是第|一段。\n\n```\ncode\n```";
    assert_eq!(state(&e, cx), quoted);
    cx.dispatch_action(Quote);
    // Code can be in a quote, but nothing can be a heading in code.
    cx.dispatch_action(SelectAll);
    cx.dispatch_action(Quote);
    let quoted = "|> 第一段，\n> 还是第一段。\n>\n> ```\n> code\n> ```|";
    assert_eq!(state(&e, cx), quoted);
    let (e, cx) = open("```\nco|de\n```", cx);
    cx.dispatch_action(Heading);
    cx.dispatch_action(Link);
    assert_eq!(state(&e, cx), "```\nco|de\n```");
    // Front matter has to be the first thing in a file.
    let (e, cx) = open("---\ntitle|: x\n---\n\n文", cx);
    cx.dispatch_action(Quote);
    assert_eq!(state(&e, cx), "---\ntitle|: x\n---\n\n文");
}

/// The second ⌘B changes nothing in the text, but what comes after it is new.
#[gpui::test]
fn undo_stops_where_a_style_was_left(cx: &mut TestAppContext) {
    let (e, cx) = open("|", cx);
    for (keys, words) in [("cmd-b", "粗"), ("cmd-b", "后")] {
        cx.simulate_keystrokes(keys);
        cx.simulate_input(words);
    }
    assert_eq!(state(&e, cx), "**粗**后|");
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(state(&e, cx), "**粗**|");
}

/// For each change the page is read again, so a long list would take long.
#[gpui::test]
fn a_command_is_one_change(cx: &mut TestAppContext) {
    let list = ["- 一项"; 300].join("\n");
    let (e, cx) = open(&list, cx);
    let changes = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = changes.clone();
    let _counting = cx.update(|_, cx| cx.subscribe(&e, move |_, _, _| count.set(count.get() + 1)));
    cx.dispatch_action(Quote);
    assert_eq!(changes.get(), 1);
    assert_eq!(
        e.read_with(cx, |e, _| e.text().matches("> - ").count()),
        300
    );
    cx.dispatch_action(Undo);
    assert_eq!(e.read_with(cx, |e, _| e.text()), list);
}

/// Shift and the arrows go there, with nothing of the next paragraph selected.
#[gpui::test]
fn a_selection_up_to_a_paragraph_is_not_in_it(cx: &mut TestAppContext) {
    for next in ["第二段", "```\ncode\n```"] {
        let (e, cx) = open(&format!("|第一段\n\n{next}"), cx);
        cx.simulate_keystrokes("shift-cmd-right shift-right");
        assert_eq!(state(&e, cx), format!("|第一段\n\n|{next}"));
        assert_eq!(e.read_with(cx, |e, _| e.paragraphs()), 0..=1);
        cx.dispatch_action(Quote);
        assert_eq!(state(&e, cx), format!("|> 第一段\n\n|{next}"));
        cx.dispatch_action(Quote);
        assert_eq!(state(&e, cx), format!("|第一段\n\n|{next}"));
    }
}

#[gpui::test]
fn words_are_linked_in_one_step(cx: &mut TestAppContext) {
    let (e, cx) = open("看这|里。", cx);
    cx.simulate_keystrokes("shift-left cmd-k");
    assert_eq!(state(&e, cx), "看[这](|)里。");
    insert(&e, "https://a.b", cx);
    // Again, to change the address.
    cx.simulate_keystrokes("cmd-k");
    assert_eq!(state(&e, cx), "看[这](|https://a.b|)里。");
    cx.simulate_keystrokes("cmd-z cmd-z");
    assert_eq!(e.read_with(cx, |e, _| e.text()), "看这里。");
}

/// Where they are is what something can be shown beside.
#[gpui::test]
fn selected_words_have_a_place(cx: &mut TestAppContext) {
    let place = |e: &Entity<Editor>, cx: &mut VisualTestContext| {
        cx.run_until_parked();
        e.update_in(cx, |e, window, _| e.selected_words(window))
    };
    let long = format!("第一段|\n\n{}", ["字"; 200].join("\n\n"));
    let (e, cx) = open(&long, cx);
    assert_eq!(place(&e, cx), None);
    cx.simulate_keystrokes("shift-left");
    let [first, last] = place(&e, cx).unwrap();
    assert!(first == last && first.size.width > px(10.));
    // Only what is in view counts.
    cx.simulate_keystrokes("cmd-a");
    let [first, last] = place(&e, cx).unwrap();
    assert!(first.top() < last.top() && last.top() < px(600.));
    // In code there is nothing to do with them.
    for (text, word) in [
        ("```\ncode\n```", "code"),
        ("- 项\n\n  ```\n  code\n  ```", "code"),
        ("> | 甲 | 乙 |\n> |-|-|", "甲"),
    ] {
        let (e, cx) = open(&format!("|{text}"), cx);
        let at = text.find(word).unwrap();
        e.update(cx, |e, cx| e.select_range(at..at + word.len(), cx));
        assert_eq!(place(&e, cx), None, "{text}");
        assert_eq!(e.read_with(cx, |e, _| e.selected.len()), 1, "{text}");
    }
}

#[gpui::test]
fn pasting_nothing_takes_nothing(cx: &mut TestAppContext) {
    let (e, cx) = open("原文|", cx);
    cx.dispatch_action(SelectAll);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("\0\u{1b}".into()));
    cx.dispatch_action(Paste);
    assert_eq!(state(&e, cx), "|原文|");
}

/// Every key there is, so that a new one is covered from the start.
#[gpui::test]
fn no_command_touches_a_word_being_composed(cx: &mut TestAppContext) {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("贴".into()));
    let keys = key_bindings();
    let keys = keys.iter().map(|binding| binding.action().boxed_clone());
    for action in keys.chain([Heading.boxed_clone(), Quote.boxed_clone()]) {
        let (e, cx) = open("第一段\n\n字|。\n\n第三段", cx);
        // Something to undo and, after that, something to redo.
        insert(&e, "甲", cx);
        insert(&e, "乙 ", cx);
        cx.dispatch_action(Undo);
        let before = e.read_with(cx, |e, _| e.text());
        compose(&e, "ni", cx);
        let composing = state(&e, cx);
        cx.update(|window, cx| window.dispatch_action(action.boxed_clone(), cx));
        cx.run_until_parked();
        let name = action.name();
        assert_eq!(state(&e, cx), composing, "{name}");
        // What is there to save is what was there before the word.
        assert_eq!(
            e.read_with(cx, |e, _| e.snapshot().text()),
            before,
            "{name}"
        );
        compose(&e, "nih", cx);
        insert(&e, "你", cx);
        assert_eq!(state(&e, cx), composing.replace("ni|", "你|"), "{name}");
        cx.dispatch_action(Undo);
        assert_eq!(e.read_with(cx, |e, _| e.text()), before, "{name}");
    }
}

/// Whatever is done, the page is that of its text, the caret is between
/// characters, and undoing everything gives the first text back.
#[test]
fn any_editing_holds_together() {
    let start = prop::sample::select(vec![
        "",
        "# 题\n\n第一段，**粗**的字。\n\n> 引\n> 用\n\n- 一\n  - 二\n\n```\nx\n\n```\n\n#写作\n",
        "a\r\n\r\nb\r\n",
        "---\ntitle: x\n---\n\n文\n\n\n\n文",
    ]);
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: 48,
        ..ProptestConfig::default()
    });
    let cases = (start, prop::collection::vec(step(), 1..40));
    let result = runner.run(&cases, |(start, steps)| {
        let mut cx = TestAppContext::single();
        let (e, vcx) = open(start, &mut cx);
        for step in &steps {
            match step {
                Step::Key(keys) => vcx.simulate_keystrokes(keys),
                Step::Quote => vcx.dispatch_action(Quote),
                Step::Heading => vcx.dispatch_action(Heading),
                Step::Type(text) => insert(&e, text, vcx),
                Step::Compose(parts, key, commit) => {
                    let before = e.read_with(vcx, |e, _| e.text());
                    // What it takes the place of is only lost once it is text.
                    for part in parts {
                        compose(&e, part, vcx);
                        vcx.simulate_keystrokes(key);
                        if !e.read_with(vcx, |e, _| e.is_composing()) {
                            break;
                        }
                        assert_eq!(e.read_with(vcx, |e, _| e.snapshot().text()), before);
                    }
                    insert(&e, commit, vcx);
                }
                Step::Click(x, y) => {
                    vcx.simulate_click(gpui::point(px(*x), px(*y)), Default::default());
                }
            }
            vcx.run_until_parked();
            e.read_with(vcx, |e, _| {
                let text = e.text();
                assert!(e.buffer.is_caret_boundary(e.caret));
                assert!(e.buffer.is_caret_boundary(e.anchor));
                assert_eq!(e.page.blocks.blocks(), BlockIndex::parse(&text).blocks());
            });
        }
        for _ in 0..steps.len() * 8 {
            vcx.dispatch_action(Undo);
        }
        assert_eq!(e.read_with(vcx, |e, _| e.text()), start);
        cx.quit();
        Ok(())
    });
    if let Err(e) = result {
        panic!("{e}");
    }
}

#[gpui::test]
fn a_paragraph_is_all_that_belongs_together(cx: &mut TestAppContext) {
    let text = "# 题\n第一行\n第二行\n\n- 甲\n- 乙\n\n```\na\n\nb\n```\n\n末段";
    let (e, cx) = open(text, cx);
    let mut at = |from: &str, to: &str| {
        let place = |words| text.find(words).unwrap();
        e.update(cx, |e, cx| {
            e.select_range(place(from)..place(to), cx);
            e.paragraphs()
        })
    };
    assert_eq!(at("题", "题"), 0..=0);
    assert_eq!(at("二", "二"), 1..=2);
    // At its end, and on the blank line where the next one is going to be.
    assert_eq!(at("\n\n- 甲", "\n\n- 甲"), 1..=2);
    assert_eq!(at("\n- 甲", "\n- 甲"), 3..=3);
    // With the blank line after it, of which there is nothing to see.
    assert_eq!(at("乙", "乙"), 4..=6);
    assert_eq!(at("b", "b"), 7..=11);
    assert_eq!(at("末", "末"), 13..=13);
    assert_eq!(at("二", "甲"), 1..=6);
}

#[gpui::test]
fn a_comparison_is_only_to_be_read(cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let same = "一段话。\n\n".repeat(60);
    let compared = Comparison::of(&format!("{same}旧的结尾"), &format!("{same}新的结尾"));
    let (at, text) = (compared.removed[0].start, compared.text.clone());
    let (e, cx) = cx.add_window_view(|window, cx| {
        let editor = Editor::comparing(compared, PageStyle::default(), cx);
        window.focus(&editor.focus_handle(cx), cx);
        editor
    });
    cx.run_until_parked();
    // It begins where the first change is, which is one row of added words.
    e.read_with(cx, |e, _| assert_eq!(e.added.len(), 1));

    cx.simulate_input("字");
    cx.simulate_keystrokes("backspace enter cmd-b cmd-a cmd-x cmd-v cmd-z");
    assert_eq!(e.read_with(cx, |e, _| e.text()), text);
    e.update(cx, |e, cx| e.select_range(at..at + "旧的".len(), cx));
    cx.simulate_keystrokes("cmd-c");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("旧的"));
}

#[gpui::test]
fn a_comparison_shows_no_marks_that_stayed(cx: &mut TestAppContext) {
    let compared = Comparison::of("写 **旧的** 下", "写 **新的** 下");
    let window = cx.add_window(|_, cx| Editor::comparing(compared, PageStyle::default(), cx));
    let spec = window.update(cx, |e, _, _| {
        let focus = e.focus_state();
        e.page.spec(&e.buffer, &focus, 0, 600.0)
    });
    assert_eq!(spec.unwrap().hidden.len(), 2);
}

/// Also far down in a paragraph that is longer than the window is high.
#[gpui::test]
fn a_comparison_begins_with_the_first_change(cx: &mut TestAppContext) {
    let same = "一段很长的话，".repeat(400);
    let compared = Comparison::of(&format!("{same}旧的结尾"), &format!("{same}新的结尾"));
    let (e, cx) = cx.add_window_view(|_, cx| Editor::comparing(compared, PageStyle::default(), cx));
    cx.run_until_parked();
    e.read_with(cx, |e, _| assert_eq!(e.added.len(), 1));
}

fn look_for(editor: &Entity<Editor>, words: &str, cx: &mut VisualTestContext) {
    editor.update(cx, |e, cx| {
        e.look_for(Some(words), cx);
        e.go_to_found(cx);
    });
    cx.run_until_parked();
}

/// Which of the places found is selected, and how many there are.
fn count_found(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> (Option<usize>, usize) {
    editor.read_with(cx, |e, _| e.count_found())
}

#[gpui::test]
fn words_are_found_one_after_the_other(cx: &mut TestAppContext) {
    let (e, cx) = open("写作\n\n先|写，再改。Write\n\n重写", cx);
    look_for(&e, "写", cx);
    assert_eq!(state(&e, cx), "写作\n\n先|写|，再改。Write\n\n重写");
    assert_eq!(count_found(&e, cx), (Some(2), 3));
    // As more is typed it is still the same place, or the next.
    look_for(&e, "写作", cx);
    assert_eq!(count_found(&e, cx), (Some(1), 1));
    look_for(&e, "写", cx);
    type Step = fn(&mut Editor, &mut gpui::Context<Editor>);
    let steps: [(Step, usize); 5] = [
        (Editor::go_to_next, 2),
        (Editor::go_to_next, 3),
        (Editor::go_to_next, 1),
        (Editor::go_to_previous, 3),
        (Editor::go_to_previous, 2),
    ];
    for (step, at) in steps {
        e.update(cx, step);
        assert_eq!(count_found(&e, cx), (Some(at), 3));
    }
    // From wherever the writer has gone.
    e.update(cx, |e, cx| e.place_caret("写作".len(), cx));
    assert_eq!(count_found(&e, cx), (None, 3));
    e.update(cx, Editor::go_to_previous);
    assert_eq!(count_found(&e, cx), (Some(1), 3));
    look_for(&e, "WRITE", cx);
    assert_eq!(count_found(&e, cx), (Some(1), 1));
    look_for(&e, "没有", cx);
    assert_eq!(count_found(&e, cx), (None, 0));
    look_for(&e, "", cx);
    assert_eq!(count_found(&e, cx), (None, 0));
}

#[gpui::test]
fn only_what_can_be_read_is_found(cx: &mut TestAppContext) {
    let text =
        "[笔](https://a.org/bi.html)和**笔**![](bi.png)。\n\n```html\n<b>\n```\n\n&amp; é e\u{301}";
    let (e, cx) = open(text, cx);
    for (words, found) in [
        ("笔", 2),
        // Not where a link or a picture leads, and no marks. In code there are none.
        ("bi", 0),
        ("**", 0),
        ("<b>", 1),
        // This is how the page shows it.
        ("&amp;", 1),
        // An accent that is stored apart makes it another letter.
        ("e", 0),
        ("e\u{301}", 1),
    ] {
        look_for(&e, words, cx);
        assert_eq!(count_found(&e, cx).1, found, "{words}");
    }
}

#[gpui::test]
fn found_words_with_a_mark_in_them_are_left_as_they_are(cx: &mut TestAppContext) {
    let (e, cx) = open("|这是**写作**的难处，写作的。", cx);
    look_for(&e, "写作的", cx);
    assert_eq!(state(&e, cx), "这是**|写作**的难处，写作的。");
    assert_eq!(count_found(&e, cx), (Some(1), 2));
    // There is nothing to put them in the place of.
    e.update(cx, |e, cx| e.replace_found("画画的", cx));
    assert_eq!(state(&e, cx), "这是**写作**的难处，|写作的|。");
    e.update(cx, |e, cx| e.replace_all_found("画画的", cx));
    assert_eq!(state(&e, cx), "这是**写作**的难处，|画画的。");
}

#[gpui::test]
fn nothing_is_put_there_that_cannot_be_typed(cx: &mut TestAppContext) {
    // With it, Ovid would refuse to open the file again.
    let (e, cx) = open("旧，旧", cx);
    look_for(&e, "旧", cx);
    e.update(cx, |e, cx| e.replace_found("新\0的", cx));
    e.update(cx, |e, cx| e.replace_all_found("新\0的", cx));
    assert_eq!(e.read_with(cx, |e, _| e.text()), "新的，新的");
}

#[gpui::test]
fn no_address_is_changed(cx: &mut TestAppContext) {
    // As they are in real writing.
    let text = "旧rust，见https://rust.org，<https://rust.org>和[Rust][rust]。\n\n<img src=\"rust.png\">\n\n[rust]: https://rust.org \"Rust\"";
    let (e, cx) = open(text, cx);
    look_for(&e, "rust", cx);
    assert_eq!(count_found(&e, cx), (Some(1), 9));
    e.update(cx, |e, cx| e.replace_all_found("新", cx));
    let left = text.replace("旧rust", "旧新").replace("[Rust]", "[新]");
    assert_eq!(e.read_with(cx, |e, _| e.text()), left);
    // Nor is one by one.
    for _ in 0..9 {
        e.update(cx, |e, cx| e.replace_found("新", cx));
    }
    assert_eq!(e.read_with(cx, |e, _| e.text()), left);
    // Another name would lead to another place.
    let (e, cx) = open("Rust和[Rust]\n\n[Rust]: a.md\n[Go]: b.md", cx);
    look_for(&e, "rust", cx);
    e.update(cx, |e, cx| e.replace_all_found("Go", cx));
    let text = e.read_with(cx, |e, _| e.text());
    assert_eq!(text, "Go和[Rust]\n\n[Rust]: a.md\n[Go]: b.md");
}

#[gpui::test]
fn found_words_are_replaced_one_by_one(cx: &mut TestAppContext) {
    let (e, cx) = open("写，写，写", cx);
    look_for(&e, "写", cx);
    e.update(cx, |e, cx| e.replace_found("写作", cx));
    // What was just put there isn't the next one.
    assert_eq!(state(&e, cx), "写作，|写|，写");
    e.update(cx, |e, cx| e.go_to_next(cx));
    e.update(cx, |e, cx| e.replace_found("", cx));
    assert_eq!(state(&e, cx), "|写|作，写，");
    // Somewhere else, only the next one is looked for.
    e.update(cx, |e, cx| e.place_caret("写作".len(), cx));
    e.update(cx, |e, cx| e.replace_found("画", cx));
    assert_eq!(state(&e, cx), "写作，|写|，");
}

#[gpui::test]
fn all_found_words_are_replaced_in_one_step(cx: &mut TestAppContext) {
    let text = "# 写\r\n\r\n先写，再|**改写**。\r\n";
    let (e, cx) = open(text, cx);
    look_for(&e, "写", cx);
    e.update(cx, |e, cx| {
        e.place_caret("# 写\r\n\r\n先写，再".len(), cx);
        e.replace_all_found("写作", cx);
    });
    assert_eq!(state(&e, cx), "# 写作\r\n\r\n先写作，再|**改写作**。\r\n");
    assert_eq!(count_found(&e, cx), (None, 3));
    e.update(cx, |e, cx| e.look_for(None, cx));
    cx.dispatch_action(Undo);
    assert_eq!(e.read_with(cx, |e, _| e.text()), text.replacen('|', "", 1));
}

#[gpui::test]
fn what_is_found_follows_the_page(cx: &mut TestAppContext) {
    let (e, cx) = open("写|作", cx);
    look_for(&e, "写", cx);
    e.update(cx, |e, cx| e.place_caret(0, cx));
    insert(&e, "写", cx);
    assert_eq!(count_found(&e, cx).1, 2);
    // Nothing is replaced in the middle of a word.
    compose(&e, "ni", cx);
    e.update(cx, |e, cx| {
        e.replace_all_found("画", cx);
        e.replace_found("画", cx);
        e.go_to_next(cx);
    });
    assert_eq!(state(&e, cx), "写ni|写作");
    insert(&e, "你", cx);
    assert_eq!(state(&e, cx), "写你|写作");
    cx.dispatch_action(Undo);
    cx.dispatch_action(Undo);
    assert_eq!(count_found(&e, cx).1, 1);
}

#[gpui::test]
fn found_words_are_not_behind_the_panel(cx: &mut TestAppContext) {
    let near = "写\n\n".repeat(30);
    let text = format!("{near}{}{near}", "一段话。\n\n".repeat(40));
    let (e, cx) = open(&text, cx);
    look_for(&e, "写", cx);
    // All of them, from the very first row on, and back.
    for step in [Editor::go_to_next, Editor::go_to_previous] {
        for _ in 0..60 {
            cx.run_until_parked();
            let y = e.read_with(cx, |e, _| e.caret_y).unwrap();
            assert!((100.0..=480.0).contains(&y), "{y}");
            e.update(cx, step);
        }
    }
    cx.run_until_parked();
    // They are drawn, and not as a selection with buttons.
    e.read_with(cx, |e, _| {
        assert!(e.found_here.len() == 1 && !e.found.is_empty());
        assert!(e.selected.is_empty());
    });
    // The end of a row is where the next one begins, and some go on to that.
    let (e, cx) = open(&format!("# {}", "写作的人".repeat(200)), cx);
    for words in ["写作", "作的", "的人", "人写"] {
        look_for(&e, words, cx);
        for _ in 0..200 {
            e.update(cx, Editor::go_to_previous);
            cx.run_until_parked();
            let y = e.read_with(cx, |e, _| e.found_here[0].top());
            assert!(y >= px(100.), "{words} {y}");
        }
    }
}

/// A folder with a picture in it, twice as wide as the column, and one in a drawing.
fn pictures() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    let images = folder.path().join("images");
    std::fs::create_dir(&images).unwrap();
    image::RgbaImage::new(1296, 400)
        .save(images.join("a b.png"))
        .unwrap();
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"/>"#;
    std::fs::write(images.join("画.svg"), svg).unwrap();
    folder
}

/// How tall each line is, as the page is drawn.
fn heights(e: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<f32> {
    cx.run_until_parked();
    e.update_in(cx, |e, window, _| {
        let ts = window.text_system().clone();
        (0..e.buffer.len_lines())
            .map(|l| e.height(l, &ts))
            .collect()
    })
}

#[gpui::test]
fn a_picture_is_drawn_in_place_of_its_markdown(cx: &mut TestAppContext) {
    let folder = pictures();
    let text = "写|\n\n![](images/a%20b.png)\n\n![甲](images/画.svg)\n\n![](images/none.png)\n\n字 ![](images/画.svg)";
    let (e, cx) = open(text, cx);
    let row = heights(&e, cx)[0];
    e.update(cx, |e, cx| e.set_folder(Some(folder.path()), cx));
    // As wide as the column, or as it is if that is less. Without a file, and with
    // other words in the line, there is only text.
    assert_eq!(
        heights(&e, cx),
        [row, 20., 200., 20., 50., 20., row, 20., row]
    );

    // Where the caret is, one can read and change the Markdown above the picture.
    cx.simulate_keystrokes("down");
    assert_eq!(heights(&e, cx)[2], row + 8. + 200.);
    cx.simulate_keystrokes("down");
    assert_eq!(heights(&e, cx)[2], 200.);

    // The piece has gone to another folder, where there are no pictures.
    e.update(cx, |e, cx| {
        e.set_folder(Some(&folder.path().join("images")), cx)
    });
    assert_eq!(heights(&e, cx)[2], row);
}

#[gpui::test]
fn a_picture_needs_only_a_line_of_its_own(cx: &mut TestAppContext) {
    let folder = pictures();
    let text = "写|\n\n:::center\n![](images/a%20b.png)\n:::\n\n1. 一\n   ![](images/a%20b.png)";
    let (e, cx) = open(text, cx);
    e.update(cx, |e, cx| e.set_folder(Some(folder.path()), cx));
    let heights = heights(&e, cx);
    assert_eq!(heights[3], 200.);
    // In a list there is less room.
    assert!((180. ..200.).contains(&heights[7]), "{heights:?}");
}

#[gpui::test]
fn a_picture_changes_with_its_file(cx: &mut TestAppContext) {
    let folder = pictures();
    let (e, cx) = open("写|\n\n![](新.png)", cx);
    e.update(cx, |e, cx| e.set_folder(Some(folder.path()), cx));
    let row = heights(&e, cx)[2];
    let file = folder.path().join("新.png");
    let look = |cx: &mut VisualTestContext| {
        e.update(cx, |e, cx| e.look_at_pictures(cx));
        heights(&e, cx)[2]
    };
    image::RgbaImage::new(10, 70).save(&file).unwrap();
    assert_eq!(look(cx), 70.);
    std::fs::write(&file, "not a picture").unwrap();
    assert_eq!(look(cx), row);
}

#[cfg(unix)]
#[gpui::test]
fn a_picture_that_could_not_be_read_is_tried_again(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let folder = pictures();
    let (e, cx) = open("写|\n\n![](新.png)", cx);
    let file = folder.path().join("新.png");
    image::RgbaImage::new(10, 70).save(&file).unwrap();
    let allow = |mode| std::fs::set_permissions(&file, PermissionsExt::from_mode(mode)).unwrap();
    allow(0o000);
    e.update(cx, |e, cx| e.set_folder(Some(folder.path()), cx));
    assert!(heights(&e, cx)[2] < 70.);
    allow(0o644);
    e.update(cx, |e, cx| e.look_at_pictures(cx));
    assert_eq!(heights(&e, cx)[2], 70.);
}

/// Reading a pipe or a device may never come to an end.
#[cfg(unix)]
#[gpui::test]
fn only_a_file_is_read_as_a_picture(cx: &mut TestAppContext) {
    let folder = pictures();
    let pipe = folder.path().join("管.png");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    let (e, cx) = open("写|\n\n![](管.png)", cx);
    let row = heights(&e, cx)[2];
    e.update(cx, |e, cx| e.set_folder(Some(folder.path()), cx));
    assert_eq!(heights(&e, cx)[2], row);
}

#[gpui::test]
fn a_large_picture_is_kept_small(cx: &mut TestAppContext) {
    let folder = pictures();
    let file = folder.path().join("long.png");
    for (size, kept) in [([2880, 100], [1440, 50]), ([100, 32768], [50, 16384])] {
        image::GrayImage::new(size[0], size[1]).save(&file).unwrap();
        let svg = cx.read(|cx| cx.svg_renderer());
        let mut pictures = Pictures::default();
        pictures.set_folder(Some(folder.path()));
        pictures.has_come("long.png".into(), &file, read(&file, &svg));
        let picture = pictures.get("long.png").unwrap();
        let pixels = picture.image.size(0);
        assert_eq!([pixels.width.0, pixels.height.0], kept);
        assert_eq!(picture.fit(9999.), size.map(|side| side as f32));
    }
}
