# Roadmap

Ovid is for writing first. It is built in phases, and each ends with something
one can use. What is done is in the [changelog](CHANGELOG.md).

## Now: a place to write every day

Ovid opens on a folder, with a list of its pieces beside the page, and its
folders and tags beside that. ⌘P finds anything in it. What isn't saved survives
a crash. Still to come:

- The rest of a piece's menu: a tag, a copy, and Focus and earlier versions once
  they are there
- Focus, with everything but the current paragraph dimmed
- Find and replace, an insert menu, information about a piece
- Earlier versions, and Trash with Undo
- Images, shown and pasted. They go along when a piece moves to another folder.
  Code, tables and formulas as text
- Preferences
- Opening the folder of a website and editing its posts in place

## Next: richer writing

- Today, a page for each day
- Long pieces in parts, with room for sentences set aside
- Two languages side by side
- Tables and formulas, drawn and edited
- Links between pieces

## Then: sending

- To an Amytis site first: copy, commit and push, and update it later
- Then WeChat, newsletters, Word and PDF

After this the first Ovid can retire.

## Release

- An app to download, signed, that updates itself
- Say so when macOS doesn't let Ovid into the folder. The list is just empty then

## Not planned

The design leaves these out: tabs, switching and creating Git branches, a commit
dialog, a view of all files, and Git marks on files.

## Goals for speed

On an M2, in a release build:

| | Goal | Now |
|---|---|---|
| From a key to the painted page, in 100,000 字 | 99% under 16 ms | 99% under 0.7 ms |
| Launch until one can type | 0.5 s | 0.6 to 1.2 s |
| Opening a library of 5,000 pieces | 1 s | 0.3 s |
| When nobody is writing | no CPU to speak of | none measured |
