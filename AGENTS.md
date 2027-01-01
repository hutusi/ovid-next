# Ovid

A local writing app for the Mac, in Rust on GPUI. Writing comes first; Amytis is
one of several places a piece can be sent. The old app, in Tauri and React, is
in `../ovid-claude`: read it, never change it.

## Commands

```sh
cargo run -p ovid-app                       # the app, on the library
cargo run -p ovid-app -- piece.md           # or on one file
cargo test --workspace                      # always the whole workspace, see below
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check licenses bans sources

# What it looks like, without a window: all pictures, or those with these names
cargo run -p ovid-app --example shots -- <folder> [names]
# How long a key takes in a 100,000-字 piece, among 5,000 others
cargo run --release -p ovid-app --example speed
# Real writing must come back byte for byte; works on a copy
OVID_CORPUS=<folder> cargo test -p ovid-app --test files -- --ignored
```

All of the first group must pass before a commit. GitHub runs them again for
every pull request (`.github/workflows/checks.yml`). Testing one crate with `-p`
turns on fewer features, so Cargo builds GPUI a second time; use `--workspace`.

## Where things are

[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) says what each crate holds, how they
work together and what the words in the code mean. [docs/adr/](docs/adr/) has the
reasons: read the one that covers what you are about to change.

## Keep the documents true

Change them in the same commit as the code.

- **`CHANGELOG.md`**, under "Unreleased", for every feature, and every fix of
  something that was already on `main`. Say what the writer notices, not how the
  code changed. What they can't notice stays out.
- **`docs/ARCHITECTURE.md`**, when what it describes changes.
- **`docs/adr/`**, a new one for a decision that is hard to take back, or that
  someone might undo without knowing why it was made. Number it, and keep it to
  the context, the decision and what follows. An accepted one is not rewritten:
  a new one takes its place, and the old one says so.
- **`ROADMAP.md`**, when something is done or the plan changes.
- **This file**, when a command or a rule changes.

## Rules

- **The file's own text is the document.** Nothing is parsed and written back.
  Opening, looking and saving never change a byte the writer didn't.
- **Never lose words.** A save says what it expects to find on disk
  (`file::Expected`) and gives way to another app's change. What the writer
  agrees to replace is the version they were told about, not whatever is there
  when they answer. A page is unsaved from the moment a save starts until it is
  known to have worked: `Editor::begin_save` gives the text together with the
  state it is, and only that state is then saved. Only one save is under way at
  a time. A window with unsaved words doesn't close, and one that can't be
  asked counts as having some. Whatever isn't in the file is in the piece's
  journal: call `PieceView::keep` wherever that changes. What the writer agrees to
  replace or to leave goes to `Versions` first, and whatever moves a file moves its
  versions too.
- **What an input method commits is only text.** No Markdown rule, shortcut or
  automatic edit may act on it. What it shows before that isn't text at all:
  `Editor::snapshot` leaves it out, and no command does anything until the word
  is done. Register commands with `Editor::command`, or the app's own in
  `windows::handle_commands`: both see to that. Only those in `settings.rs` don't
  wait: they change how things look, and the word goes on.
- **Test what happens in between.** Saving, typing, composing, undoing and
  quitting each work alone; bugs are where they meet.
  `ovid-app/tests/files/any_order.rs` does them in any order, with saves left
  halfway and Ovid ending at any moment, and `many_pieces.rs` goes from piece to
  piece in the library. A new action belongs in one of them.
- **`ovid-text`, `ovid-markdown` and `ovid-library` know nothing of GPUI**, and
  `ovid-editor` only plain `gpui`, not Kit.
- **No test may depend on how fast the computer is.** Hold things still, or run
  them one by one.
- **No punctuation at the start of a row** that belongs to the row before, and
  no opening quote or bracket at the end of one.
- **Nothing runs when nobody is writing.** The caret stops blinking after a
  while; there are no polling timers.
- Tests write only to temporary folders, never to real writing, and put nothing in
  the Mac's Trash: `Trash::Folder` stands in for it. The one test of the real one is
  ignored, to be run by hand, and takes its own file out again.
- Every text on screen is in both `locales/en.yml` and `locales/zh-CN.yml`.
- Dependencies are permissive or MPL-2.0; `deny.toml` checks it.
- `gpui`, `gpui_platform` and `gpui-kit` are pinned exactly. Upgrade them
  together, on a branch of their own.

## Left alone on purpose

These can happen, but hardly ever do, and guarding against them costs more code
than it is worth. Don't add any without a case from real use; a comment will do.

- Another app writes the file in the last fraction of a millisecond of a save,
  after Ovid has looked at it. Its text is then replaced. So is that of a file which
  it puts where Ovid is moving a piece to, in the same moment.
- Earlier versions stay under the old name when a piece is renamed or moved in
  Finder. If they can't be kept, nobody is told, and nothing waits.
- Two Ovids that keep a version of the same piece in the same instant can write one
  over the other. Both keep what is in the file, so it says the same, unless another
  app has changed it in between without its time being another.
- If another app changes a piece while its earlier versions are shown, "Now" is what
  the page said when they were opened. Going back keeps what it says by then.
- Another program changes Ovid's own `.~….tmp` file during a save.
- A file keeps its permissions when Ovid saves it, and a new one has the usual
  ones, whatever the piece had before: after "Save it again", in a new place,
  or when another app has put its own file there. A folder shared through an
  access list shares what is saved in it.
- A crash costs what was typed in the last quarter of a second. One that comes
  just after a save can make Ovid ask about its own change, or make a new file
  again that another app has removed since.
- A second Ovid, started while the first opens what a crash left behind, takes
  away the mark that keeps a page from ending Ovid at every start. It is back at
  the start after. Three that start in the same instant can open the same words.
- If the journal can't be written, nobody is told, and nothing waits: a save to
  another disk may be the way out. The next change tries again. A crash before
  that brings back what the journal held, for the file it belonged to then.
- The journals have the usual permissions. `~/Library` is closed to others.
- A link that leads nowhere is replaced by the file.
- A file outside the library that is opened by its own path has its own window,
  even if a link in the library leads to it and is open too. The one that saves
  second asks before it replaces anything.
- Find saves the page when it opens, and knows what is in it when that is done
  and the folder has been looked at: after about 20 ms with 5,000 pieces, later
  if the disk has to wake up. Whoever chooses something before that can begin a
  second piece with the same words, or get to another piece than the one picked.
- If another app writes to the same file while Find is open, the pick can go to
  the line that has come to that place. A letter whose accent is stored apart is
  left out when only the letter was looked for.
- While words are looked for in a piece, those an input method shows on the page are lit
  and counted if they are the same, as `pin` is on the way to 拼. Nothing can be done
  with them: every command waits until the word is done, and then they are gone.
- What was undone can't be redone after another app's change has been shown.
- Two new pieces that begin with the same words and get their files in the same
  moment, as they can after a crash, want the same name. The second one gets another
  after a second. If the window is closed just then, it has to be closed again.
- A page that a link leads to becomes a new piece when its file gets another name
  and then the old one back. A link that is given its own name in other capitals
  gets a number.
- Undo moves what is at the path then, without asking whether it is the same file.
  Most apps save by putting a new file in place of the old one, so it is still the
  piece. If a question has to be answered first, or the disk refuses, that Undo is
  used up. What was in the Trash is still there.
- If there is a folder where the file of a page would be, the Trash gets that, with
  all that is in it. Undo brings it back whole. It takes another app, or a start with
  the name of a file that isn't there and then a new folder called the same.
- If another app puts a link in the place of a piece while the panel asks for its
  new folder, the link is moved, and can lead to another piece from there. Undo of
  the move and then on the page writes one over the other.
- Typing the name of a linked folder moves a piece there, out of the library.
- A file that had its own window before its folder became the library keeps it.
  That window doesn't hear when the file is renamed or trashed in the list, and
  asks when something is written there.
- A paragraph and a quote right below it, with no blank line between them, become
  one quote when the paragraph is quoted. Quote again takes the marks off both.
- With `[Go]: address` in the piece, putting "Go" in place of "Rust" makes a link of
  `[Rust]`, if it was only text in brackets, even within the words of another link.
- With `。` in the place of `.`, `1\.` becomes `1\。`, and a website shows the backslash.
- For a replacement, a web address with nothing around it ends at brackets within
  brackets, and at a dash like `–`. What comes after that counts as words.
- In the smallest window, with the largest text, a heading's words that were found and
  go on in the next row can be cut off at the bottom. With a long message there as well,
  what was found can be behind the panel.
- Words that are selected with a tab between them are looked for without it.
- ⌘K on `[words]`, with `[words]: address` somewhere else in the piece, makes a link
  of it as if it were only text in brackets. A command sees no more than the paragraph.
- A picture that isn't on the page when a piece moves stays in the old folder. Undo on
  the page, or an earlier version, can bring its line back, but doesn't find it.
- If a picture is missing and the new folder has one at its address, the page shows
  that after a move. It may be the right one, moved in Finder before the piece, so
  nothing is asked. Undo takes it along, unless another piece shows it.
- A piece that can't be read, such as one that iCloud hasn't fetched, can't say which
  pictures it shows. One that it shares can go along with another piece.
- An address isn't found if it has a comment behind it in the fields at the top, or
  `&amp;` in it in HTML. That picture stays when its piece moves, and can go along with
  another one that shows it too.
- "Save somewhere else" leaves the pictures of the piece where they are, and the page
  shows their Markdown. It is only offered when a save has gone wrong.
- A new piece in a folder has its pictures there, but doesn't find them if Ovid crashes
  before its first save: its words come back in the library's own folder. Nor does
  Redo, when Undo has emptied the page and another folder was chosen since.
- A window on a single file doesn't notice that another app has changed a picture, as
  it doesn't notice that for the text.
- A picture whose address is somewhere else in the piece, as in `![words][name]`, isn't
  shown, because a line is drawn from its paragraph alone. It does move along.
- "Use the other" takes the file as it is then, even if it has changed again
  since the question. The page shows it, and undo brings back the writer's own.
