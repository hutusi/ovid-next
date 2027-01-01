# Changelog

What someone writing in Ovid would notice. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

This is the new Ovid, in Rust. The first one has a changelog of its own.

## Unreleased

### Added

- **A library**: Ovid opens on a folder of yours, with a list of everything in it
  beside the page, the latest first. It shows what other apps change there as it
  happens. The first time, Ovid asks which folder that is, or makes a new one.
- **Folders and tags** in a column beside the list, opened with the button at the
  top or ⌃⌘S. Choosing one shows only what is in it, or below it. Tags are those
  in the text, such as `#写作` or `#编程/AI`, and those in a post's front matter.
  A new piece goes into the folder that is chosen.
- **Find**, with ⌘P or the button above the list: a piece by its name, any line by
  the words in it, a folder or a tag, or something Ovid can do. Several words can
  be in any order. Choosing a line selects the words on its page. If nothing has
  them, a new piece can begin with them.
- **Find and replace in a piece**, with ⌘F: every place the words are is lit, and
  Enter or ⌘G goes to the next, with ⇧ to the one before. It begins with the words
  that are selected, if they are on one line. "Replace", or Enter in the field for the
  new words, puts them there one by one, and "All" everywhere at once, which a single
  ⌘Z takes back. Capital letters are the same as small ones. Only words are replaced:
  addresses, the numbers of lists and the fields at the top of a post stay as they are.
  So do words of which only a part is bold.
- **New pieces need no name**: ⌘N gives an empty page. Its file is named after
  the first line as soon as there are words, and the name follows that line until
  the piece is closed. Files that were there before keep their names.
- **Rename a piece, or move it to another folder**: with a right click in the
  list, or in the File menu for the one on the page. F2 renames too. A name that is
  taken gets a number, a new folder is made if you type one, and Undo takes it
  back for ten seconds. Pictures in the folder of the piece go along, and one that
  another piece shows too is then in both folders. Nothing in the text changes, so
  links to other pieces have to be put right by hand.
- **Move a piece to the Trash**, in the same menus. It is the Mac's own Trash, and
  Undo takes the piece out again for ten seconds.
- **Earlier versions** of a piece, in the File menu, with a right click in the list
  or with ⌘P. The page shows what has changed since the one you choose: what was
  taken out is struck through, and what is new has a coloured ground. You can go back
  to it, and what the piece said until then becomes a version too. Ovid keeps one
  about every ten minutes while you write, and always the one you don't take when
  another app has changed the piece. They are Markdown files on this Mac, in
  `~/Library/Application Support/Ovid/Versions`, and are never deleted. They follow a
  piece that you rename or move in Ovid, but not in Finder.
- **Focus**, with ⌃⌘Z, the button above the page or a right click in the list: only
  the page is left, and every paragraph but the one you are in is dimmed. A list, a
  quote or a piece of code counts as one paragraph. A switch turns the dimming off.
  Focus is for every window, and Ovid opens in it again if you left it on.
- **Buttons at selected words**: bold, italic, a link, a heading or a quote.
  Pressing one again takes it back, except for a link. A quote is always of whole
  paragraphs. There are none for tables and blocks of code, where the marks would be
  part of what is in them.
- **Files from anywhere else** open in a window of their own. A file that is
  opened and saved without a change keeps every byte.
- **Writing in Chinese**: input methods work in the page, no comma or closing
  quote starts a row, and quotes and dashes follow the language around them.
  Double-click selects a word, in Chinese too.
- **Markdown stays out of the way**: the marks of headings and quotes sit in the
  margin, and other marks show only where the caret is. ⌘B and ⌘I make text bold
  and italic, and leave blocks of code alone. ⌘K makes a link and waits for its
  address, or selects the address in `[words](address)` if you are in one. Enter goes
  on with a list or a quote.
- **Pictures** show on the page, if they are alone on their line and in a file that
  the piece finds from its own folder. Where the caret is, the Markdown shows above
  the picture. A picture that another app changes is changed on the page too, if the
  piece is in your library. Those on the web aren't fetched, and one that moves stands
  still.
- **Paste a picture, or drop one on the page.** It gets a file in the folder `images`
  beside the piece, named after the piece or as it was, and a line of its own below
  the one you are in, in the same item of a list. A single ⌘Z takes it off the page;
  the file stays. PNG, JPEG, GIF, WebP and SVG can be dropped.
- **Saving by itself**: a second after the last key,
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

### Fixed

- Words that are selected in inline code show that they are. The ground of the code was
  in front of that.
- The line you are on stays where it is when the window gets another width or the
  text another size. It could end up out of view.
- ⌘B and ⌘I change only the words you select. If some of them are bold already, they
  become one bold phrase. Nothing happens if a link, an image or other marks would break.
- ⌘B and ⌘I put marks only where they work. Between a letter and punctuation `**`
  does nothing, which is common in Chinese, so the punctuation at the ends of what is
  selected stays outside there: `说“**你好**”吧`.
- ⌘B and ⌘I on a word in inline code make all of that code bold or italic, or do
  nothing if there is a letter right beside it. The marks used to end up in the code.
- A new piece can have the title of one that you removed in Finder: the list opens
  the new one, and undo there no longer goes back to the text of the old.
