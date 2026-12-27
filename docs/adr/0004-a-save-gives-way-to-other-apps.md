# ADR 0004: A save gives way to other apps

**Status:** Accepted
**Date:** 2026-12

## Context

Pieces are plain files, so other apps change them too: another editor, Git, a
sync service. A crash or a full disk can come in the middle of a save. Neither
may cost anyone what is already in a file. Words that are in none yet are kept
by the journal ([ADR 0008](0008-a-journal-for-each-window.md)).

## Decision

- A save writes a new file beside the old one and then takes its place, so the
  old one is whole until the new one is.
- Every save says what it expects to find: the version last read, or no file. If
  there is something else, it changes nothing, and the writer chooses.
- What they agree to replace is the version they were told about. If there is a
  newer one by then, they are asked again.

## Tried and taken out

Between looking at the old file and replacing it, another app has a fraction of
a millisecond to write something that is then lost. We closed that gap by
swapping the two files in one step and swapping them back if the old one turned
out to be new. Disks such as exFAT can't swap, so they needed a second way, and
each way had rare cases of its own. Together with keeping a private piece
private wherever it was saved, this made saving a file about four times as long.
The guards were a bigger risk than what they guarded against.

## Consequences

- Saving is short enough to read in one go.
- What is left alone is listed in `AGENTS.md`, under "Left alone on purpose".
  Add a guard when it has happened to someone, not because it could.
