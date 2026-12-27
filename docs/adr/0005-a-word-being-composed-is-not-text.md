# ADR 0005: A word being composed is not text

**Status:** Accepted
**Date:** 2026-12

## Context

To write 你好, one types `nihao` and picks from a list. Until then the letters
are on the page, and the input method may still replace them or take them all
back. In the first Ovid, Markdown rules acted on such letters and turned them
into headings.

GPUI can't tell the input method that the page has changed under it. If a
command changes the text in the middle of a word, the input method goes on with
offsets that are no longer true and replaces the wrong characters.

## Decision

- What is being composed is in the buffer, so that it can be drawn, but it is
  not part of the piece. `Editor::snapshot` leaves it out, and so does a save.
- No command does anything until the word is done. `Editor::command` sees to
  that, and every command is registered through it.
- The finished word is text and only text. It is one undo step, and it never
  starts a list or sets off a Markdown rule.

## Consequences

- What is saved in the middle of a word is what was there before it.
- A new command is safe if it is registered like the others. One that isn't is a
  bug.
- The tests simulate an input method. A real one has to be tried by hand after
  any change here.
