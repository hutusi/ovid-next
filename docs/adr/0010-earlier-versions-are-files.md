# ADR 0010: Earlier versions are files that Ovid never deletes

**Status:** Accepted
**Date:** 2026-12

## Context

Ovid saves by itself, so what a piece said yesterday is gone as soon as something
is written over it. Undo ends with the window. A writer needs a way back to
earlier text, most of all when they didn't know that they would.

The plan was a database, SQLite with each version compressed. It is the smallest
on disk, but nothing else can read it, one damaged file takes all versions with
it, and two Ovids have to share it.

## Decision

- An earlier version is a Markdown file of its own, in
  `~/Library/Application Support/Ovid/Versions`. There, `/Users/a/Writing/b.md` is
  a folder, and each version in it is called by when the piece was like that.
- A save keeps what it replaces, unless a version of the piece was kept in the last
  ten minutes. There is no timer, and nothing to do when a piece is closed: what
  was there before a pause is kept by the first save after it.
- What a writer gives up by an answer is kept at once: the other version when they
  keep theirs, their own when they take the other, and the page when they go back to
  an earlier one.
- The versions go with the piece when Ovid renames or moves it, also to the Trash
  and back. Ovid doesn't find out what was moved in Finder, and those stay behind
  under the old name.
- Ovid deletes no version.

## Consequences

- Everything can be found and read without Ovid, and copied out of it.
- They are on this Mac only. They aren't in the writer's folder, so they don't go
  along when that is copied or synced.
- A year of a few short pieces a day is some tens of megabytes. A piece of 100,000
  字 that is worked on all day, every day, can come to a gigabyte. If that happens,
  older versions can be thinned out: it takes no more than deleting files.
- What a piece in the Trash said stays, also when the Trash is emptied.
- A version that can't be kept, on a full disk for example, holds up nothing: what
  is being written matters more.
