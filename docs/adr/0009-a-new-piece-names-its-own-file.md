# ADR 0009: A new piece names its own file

**Status:** Accepted
**Date:** 2026-12

## Context

A new piece needs a file before it is safe, and nobody knows what it is called
before it is written. Asking for a name first gets in the way of writing.
[ADR 0007](0007-the-writing-folder-keeps-the-original.md) says that a piece
takes its name from its first line until the writer renames it.

But a file's name is not only Ovid's. Other notes link to it, Git tracks it, and
the address of a post can come from it. If a first line is changed a year later,
a file that is renamed with it breaks all of that, and nobody sees it happen.

## Decision

- A new piece in the library gets a file at its first save, as soon as there are
  words in it. It is called what its first line says, with a number if there is
  such a file already.
- The name follows the first line only while the piece stays open, at the latest
  until Ovid ends.
- Ovid never renames a file that it didn't name in this way, or one the writer
  has chosen a place for.

## Consequences

- Nothing in the library asks for a place, also not when a window closes. This
  settles what [ADR 0008](0008-a-journal-for-each-window.md) left open.
- A page that was never written on leaves no file.
- After that, the name of a file and the title of its piece can differ. The list
  shows the title. To rename a file on purpose, Ovid needs a command.
