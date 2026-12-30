# ADR 0007: The writing folder keeps the original

**Status:** Accepted, partly built. How a piece gets its name is now in
[ADR 0009](0009-a-new-piece-names-its-own-file.md)
**Date:** 2026-12

## Context

A piece can be sent to a website such as an Amytis site, which has a folder of
its own under Git. Afterwards there could be one file that moves to the site, or
two that have to be told apart.

## Decision

A piece is a plain `.md` file in the writer's folder, and stays there. A site
gets a copy, with the details a website needs added to the copy only. Sending
again updates it. If the copy was changed on the site's side, Ovid says so
before replacing it. Posts that were already on a site are edited in place.

What a folder holds:

- A piece takes its name from its first line, until the writer renames it.
- Tags are `#写作` in the text, nested with `/`, or `tags:` where a file already
  has front matter.
- A long piece is a folder: `index.md` for its title and order, and a file for
  each part. This is also what an Amytis book is.
- A translation is beside its original, as `name.en.md`.
- What belongs to the writing but isn't text, such as where a piece was sent, is
  in `.ovid/` in that folder and travels with it. For a site's folder it is in
  Application Support instead, out of Git.
- Earlier versions and crash recovery are in Application Support.

## Consequences

- Writing doesn't depend on any site. A piece can go to several places, or none.
- The folder can be read, moved and backed up without Ovid.
- Ovid has to remember what it sent, to notice when a copy has changed.
