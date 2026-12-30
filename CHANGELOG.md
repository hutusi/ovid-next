# Changelog

What someone writing in Ovid would notice. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

This is the new Ovid, in Rust. The first one has a changelog of its own.

## Unreleased

### Added

- **One window for one Markdown file**: open it, write, and close it. A file that
  is opened and saved without a change keeps every byte.
- **Writing in Chinese**: input methods work in the page, no comma or closing
  quote starts a row, and quotes and dashes follow the language around them.
  Double-click selects a word, in Chinese too.
- **Markdown stays out of the way**: the marks of headings and quotes sit in the
  margin, and other marks show only where the caret is. ⌘B and ⌘I make text bold
  and italic, and leave code alone. Enter goes on with a list or a quote.
- **Saving by itself**, once a piece has a file: a second after the last key,
  and at least every five while writing goes on. A window with unsaved words
  doesn't close.
- **Words survive a crash**: what wasn't saved is back the next time Ovid opens,
  also after quitting from the Dock or logging out.
- **Changes from other apps are kept**: when a file was changed, moved away or
  already exists, Ovid asks what to do.
- **Source Serif 4 and Noto Serif SC** come with the app. ⌘+ and ⌘− change the
  size of the text.
- **Light and dark**, or whichever the Mac is using. Ovid remembers this and the
  size of the text.
- **English and 简体中文**, following the Mac's language.
- **Length** at the foot of the page: characters in Chinese, words in other
  languages.
