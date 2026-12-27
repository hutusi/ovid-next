# Roadmap

Ovid is for writing first. It is built in phases, and each ends with something
one can use. What is done is in the [changelog](CHANGELOG.md).

## Now: an editor worth building on

One window that edits one file, to find out whether writing here, in Chinese
above all, is good enough. It works. Two things are missing before it can be
trusted or feels quick:

- **Crash recovery.** Quitting from the Dock or logging out can lose a piece that
  has no file yet, or one that waits for an answer.
- **Starting** takes 0.6 to 1.2 seconds. The goal is half a second.

## 1. A place to write every day

- Crash recovery, first of all
- Checks on GitHub for every pull request
- The library: folders, tags, a list of pieces, and Find
- Focus, with everything but the current paragraph dimmed
- Find and replace, an insert menu, information about a piece
- Earlier versions, and Trash with Undo
- Images, shown and pasted. Code, tables and formulas as text
- Preferences
- Opening the folder of a website and editing its posts in place

## 2. Richer writing

- Today, a page for each day
- Long pieces in parts, with room for sentences set aside
- Two languages side by side
- Tables and formulas, drawn and edited
- Links between pieces

## 3. Sending

- To an Amytis site first: copy, commit and push, and update it later
- Then WeChat, newsletters, Word and PDF

After this the first Ovid can retire.

## 4. Release

- An app to download, signed, that updates itself

## Not planned

The design leaves these out: tabs, switching and creating Git branches, a commit
dialog, a view of all files, and Git marks on files.

## Goals for speed

On an M2, in a release build:

| | Goal | Now |
|---|---|---|
| From a key to the painted page, in 100,000 字 | 99% under 16 ms | 99% under 0.5 ms |
| Launch until one can type | 0.5 s | 0.6 to 1.2 s |
| Opening a library of 5,000 pieces | 1 s | not built |
| When nobody is writing | no CPU to speak of | none measured |
