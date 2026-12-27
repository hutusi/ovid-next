# ADR 0008: A journal for each window

**Status:** Accepted
**Date:** 2026-12

## Context

Some words are in no file: those of the last second, those of a piece that has
no file yet, and those of one that waits for an answer because another app has
changed its file. A crash takes them, and so do the Dock and a logout, which end
an app without asking it.

MarkAround's crash journal came with its buffer
([ADR 0003](0003-copy-markarounds-buffer-and-parser.md)). It names a journal
after the path of the piece's file. So two windows on one file share a journal,
a piece needs another one when it gets another place, and two paths must never
give the same name.

## Decision

- Each window has a journal of its own, with a name that says nothing. The path
  is in it, next to the text and the version of the file that Ovid knew.
- The journal holds the text whenever the page isn't saved, for whatever reason,
  and is removed when it is. Nobody has to decide which words are in danger.
- What a crash left behind opens by itself at the next start, without a message:
  the words are simply there. They count as unsaved, so the next save looks at
  the file as every save does and asks if another app has changed it.
- We wrote this anew, as one file instead of three.

## Consequences

- A crash costs what was typed in the last quarter of a second.
- While someone types, the text is written to disk up to four times a second, in
  the background.
- If Ovid ends while it opens what was left behind, the next start leaves it
  out, or a page that crashes Ovid would keep it from ever starting. The start
  after that tries again.
- Closing a window still asks for a place, although the journal could keep the
  piece. That may change when there is a writing folder.
