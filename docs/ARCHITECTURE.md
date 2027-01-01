# Architecture

How Ovid works today. Why it is this way is in [adr/](adr/), what comes next in
the [roadmap](../ROADMAP.md).

## The idea

The document is the text of the file, byte for byte. Everything on the page is
worked out from that text and thrown away again. Nothing is ever turned back
into Markdown, so there is nothing that could come back different
([ADR 0002](adr/0002-the-files-own-text-is-the-document.md)).

## Crates

```
ovid-app ──┬── ovid-editor ───┬── ovid-text
           │                  └── ovid-markdown
           └── ovid-library ───── ovid-markdown
```

`ovid-app` also uses the lower two directly. Nothing points upwards.

| Crate | Holds | Knows GPUI |
|---|---|---|
| `ovid-text` | The buffer: exact bytes, undo, which state is saved. The journal | no |
| `ovid-markdown` | What the text means: blocks, marks, tags, front matter, length | no |
| `ovid-library` | The writer's folder: what is in it, finding words in it, reading, saving and moving a file, keeping its pictures, what a new one is called, what pieces said before | no |
| `ovid-editor` | The page: layout, caret, selection, input methods | plain `gpui` only |
| `ovid-app` | Windows, menus, colours, fonts, when to save, what to ask | yes, with GPUI Kit |

`ovid-text` and `ovid-markdown` began as MarkAround's
([ADR 0003](adr/0003-copy-markarounds-buffer-and-parser.md)) and hold a few
things the app doesn't use yet: `alerts`, `format` and `outline`.

### Inside the editor

| File | Decides |
|---|---|
| `editor.rs` | The state: buffer, caret, selection, scrolling. Every command |
| `input.rs` | What typing and input methods do to the text |
| `page.rs` | What each line is, what it shows, and how much space it gets |
| `line.rs` | How one line is set, and where a click in it lands |
| `breaks.rs` | Where a line divides into rows |
| `script.rs` | Which font each character takes |
| `pictures.rs` | Which file a picture is in, and what is in it |
| `words.rs` | Where words begin and end, in Chinese too |
| `compare.rs` | What differs between two versions, as one text |
| `search.rs` | Where words are on the page, and putting others in their place |
| `element.rs` | Painting, and the mouse |

## Words used in the code

- **Piece**: one thing someone writes, in one file.
- **Line** and **row**: a line is what the file has between two line breaks. On
  the page it wraps into one or more rows.
- **Block**: a Markdown paragraph, heading, list, quote or piece of code.
- **Composing**: an input method is in the middle of a word. What it shows then
  is **marked** text, and not part of the piece yet.
- **Snapshot**: the text at one moment, cheap to take and safe to give to
  another thread.
- **State**: which point in the undo history the page is at. A save is of one
  state.
- **Version**: a hash of what a file held when Ovid last read or wrote it.
- **Journal**: a file with the words of one open piece that aren't saved.
- **Earlier version**: a file with what a piece said at some time before.
- **Library**: the pieces in the writer's folder, and the window that shows them.
- **Entry**: a piece as the library knows it: its text as of the last look, and
  the title, a few words and the day for the list.
- **Shelf**: what the list can be narrowed down to: a folder or a tag, with what
  is below it, or everything.

Offsets are in bytes of the text. macOS counts in UTF-16, and `input.rs` is the
only place that converts.

## A key press

1. macOS sends typing to `input.rs`: plain text, or marked text that is replaced
   until the word is done. Shortcuts arrive as commands in `editor.rs`, which do
   nothing while a word is being composed
   ([ADR 0005](adr/0005-a-word-being-composed-is-not-text.md)).
2. The buffer changes, and says which part. Only the blocks around it are parsed
   again.
3. For the next frame, `page.rs` describes each line on screen in a `LineSpec`:
   its text, what kind of line it is, which marks show, and in Focus whether it is
   dimmed. `line.rs` sets it. A line whose description is unchanged is not set
   again.
4. `element.rs` paints. It also keeps where the selected rows are, for the buttons
   beside them: `format.rs` in `ovid-app` is laid out after the page, in the same
   frame.

A page can also show what differs between two versions (`Editor::comparing`). It is
the same page, on a text with both in it: `Comparison` says which parts only one of
them has, and those are struck out or have a ground. Marks that have changed show.
Nothing can be written there, because that text is no piece.

While words are looked for (`Editor::look_for`), the whole piece is searched after
each change of the text: 100,000 字 take about 10 ms. Markdown's marks are left out,
whether the page shows them or not. Words with a mark in the middle, as where
something bold ends, are found, but not replaced. Nor is anything that the parser
doesn't take for text (`ovid_markdown::words`): addresses and their names, the number of
a list, the line below the head of a table, front matter. So no replacement takes away
what a piece is built of. New words can still add to it, as "1" does in the place of "x"
in `x. first`. The parser is asked for the whole piece, once words are to be replaced.
Which of the places found the writer is at is no more than what is selected.

A picture that is alone on its line is part of that line: `line.rs` draws it below
the text, or in its place while the Markdown is hidden. `Pictures` gives what is at an
address. The first time that is nothing. Then the file is read on another thread, and
the page is laid out again. The app says which folder the piece is in
(`Editor::set_folder`), and after each look at the library that the files may have
changed.

A picture that is pasted or dropped has no address yet, and the editor knows nothing
of files. So it says so (`EditorEvent::Pictures`), `piece/pictures.rs` has
`ovid_library::picture` keep them beside the piece, and then tells the editor where
they are (`Editor::put_pictures`). Where their lines go in a list or a quote is
decided by `ovid_markdown::paragraph`. All of this is done before the next key, so
nothing can come in between.

Lines that are not on screen are not laid out. The scroll position is a line and
a distance from its top, so an edit further up doesn't move what is being read.

## The library

`folder::look` reads the folder, and the folders in it. It reads only files that
have changed since the last look, so that looking again at 5,000 pieces takes a
few hundredths of a second. `LibraryView` looks when it opens, after each save,
and when macOS says that something in the folder has changed.

The same look says which shelves there are, so they are never kept anywhere: a
tag is there for as long as a saved piece has it, and a folder for as long as it
has pieces in it, or nothing at all. `tags::of` finds the tags of a piece by the
rule that the page colours them by. `shelves.rs` shows the shelves, and
`LibraryView::choose` narrows the list down to one. A piece without a file is on
all of them, and so is a new one while it is on the page.

**Find** (`find.rs` in both `ovid-library` and `ovid-app`) looks through the text
of every entry on each key press, without a pause or a task in the background:
the text is there from the last look, and 60 MB of real writing take less than
20 ms. So Enter always means the row one sees. It looks for lines in which the
words could be once Markdown's marks are gone, and reads only those. What isn't
saved yet is saved when Find opens, and is found then. A page can still say
something else than its file did, so a found line is looked for once more on the
page (`Line::place_in`). Either exactly the words that were found are selected
then, or nothing. The field is GPUI Kit's. What an input method shows there isn't
looked for, and until the word is done no key does anything else.

**Find in a piece** (`replace.rs`) is a panel in front of the page. The page does the
work (`search.rs` in the editor): the panel tells it what to look for, and says what
it has found. The rules for its fields are those of Find. Undo there takes back what
was replaced, on the page, as long as that is the last change of the page, and until
something is typed in a field again.

The library shows one piece, a `PieceView`, and keeps those that were edited:
they may have unsaved words, and undo still works when the writer comes back.
After each look every one of them calls `catch_up`, which takes in what another
app has written if nothing here is unsaved. Otherwise the next save asks.

No two pages lead to one file. When Ovid gives a piece a name that a page still has,
because the file of that is gone, the page loses it (`LibraryView::has_come`). It is
a new piece then, and gets a file of its own if there is something to save.

**Moving files** (`library/moving.rs`): renaming a piece, putting it in another
folder or in the Trash, and undoing any of them are the same thing: a file goes
from one path to another. The piece is saved first if it is open, because a save
under way looks for the file where it was. Then `name::move_file`, which never
replaces another file, or the Mac (`trash.rs`) moves it, and the piece is told
where it is now. One that needs the writer is shown instead. Its earlier versions go
along (`Versions::move_along`), and to another folder its pictures too
(`picture::Along`): they are in both folders until the piece has moved
([ADR 0011](adr/0011-pictures-stay-beside-the-piece.md)). A piece that goes to the
Trash from the page is kept for as long as Undo is there, so that its own undo comes
back with it. `ask.rs` is the panel that asks for the name or the folder.

**Earlier versions** (`versions.rs` in both): `PieceView::show_versions` puts a
`VersionsView` in the place of the page, and the library then leaves out its list.
It compares the version that is chosen with what the page says, in the background,
and shows that on a page of its own. Going back is a change like any other: the page
keeps what it says as a version, takes in the other text as one undoable step, and
saves. Whatever needs the page, such as another piece or a question before closing,
calls `leave_versions`.

`windows.rs` decides where a file is shown: in the window it has already, or in
the library if it is in the folder, or in a window of its own. So no file is on
two pages, unless a link in the library leads to it from outside. The first time,
or when the folder is gone, `WelcomeView` asks for one. That and the look of
things are in `settings.json`, in Application Support.

## A save

`piece.rs` in `ovid-app` decides when: a second after the last key, at least
every five seconds while writing goes on, on ⌘S, and before a window closes. A
new piece in the library gets its file first, named after its first line
([ADR 0009](adr/0009-a-new-piece-names-its-own-file.md)).

1. `Editor::begin_save` gives the text without a half-composed word, and the
   state it is. From here on the page counts as unsaved.
2. In the background, the journal first writes down where the piece belongs.
   Then `file::save` writes a new file beside the old one. It looks whether the
   old one still holds the version Ovid knows, gives the new one the old one's
   permissions, Finder tags and creation date, and puts it in its place
   ([ADR 0004](adr/0004-a-save-gives-way-to-other-apps.md)).
3. If that worked, the state from step 1 is the saved one. If the writer has
   typed since, the page stays unsaved. If they undo back to that state, it is
   saved.

Before step 2 replaces the file, `Versions::before_save` keeps what is in it as an
earlier version, unless it did so in the last ten minutes. What the writer gives up
with an answer is always kept, by `PieceView::replace` and `use_other`
([ADR 0010](adr/0010-earlier-versions-are-files.md)).

There is only one save at a time. Closing and quitting wait for it, and then save
what is left.

When another app has changed the file, moved it away, or has one at the place
chosen for a new piece, saving stops and the window asks. `Trouble` in `piece.rs`
lists what it can ask.

## Quitting and crashes

⌘Q and closing a window ask each piece first, and stop if one has words that
can't be saved. The Dock and a logout don't ask an app; they only tell it. Ovid
then saves what it can.

Whatever isn't in a file is in a journal
([ADR 0008](adr/0008-a-journal-for-each-window.md)). `PieceView::keep` tells it
after every change and every save, and a thread writes it a quarter of a second
later to `~/Library/Application Support/Ovid/Unsaved`. When Ovid starts,
`journal::take` finds what was left there and `PieceView::bring_back` puts it
back, in the library unless its file is somewhere else. Two Ovids can run at
once: each holds a lock, and only one that is alone takes what it finds.

## Tests

| Where | What |
|---|---|
| In each file, and `ovid-editor/src/tests.rs` | The parts by themselves; the editor with real key presses and a simulated input method |
| `ovid-app/tests/files/main.rs` | A piece and its file: saving, conflicts, closing |
| `ovid-app/tests/files/library.rs` | The library, and which window a file is shown in |
| `ovid-app/tests/files/find.rs` | Find, and what each thing it finds leads to |
| `ovid-app/tests/files/replace.rs` | Finding words in a piece, and replacing them |
| `ovid-app/tests/files/moving.rs` | Renaming, moving and trashing pieces, and taking it back |
| `ovid-app/tests/files/versions.rs` | Earlier versions: what is kept, and where it goes |
| `ovid-app/tests/files/any_order.rs` | All of that in random order, with saves left halfway and Ovid ending at any moment |
| `ovid-app/tests/files/many_pieces.rs` | The same between several pieces in the library |

What the tests can't show is how a real input method feels. That has to be tried
by hand. They don't watch the folder either, because macOS tells of changes
whenever it likes: a test calls `LibraryView::look` instead.
