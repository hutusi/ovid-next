# ADR 0002: The file's own text is the document

**Status:** Accepted
**Date:** 2026-12

## Context

Ovid promises that files stay exactly as they are. An editor that parses
Markdown into blocks and writes the blocks back can't keep that promise: it has
to choose one way to write each list, link and blank line.

These were the choices on GPUI:

| Option | Why not |
|---|---|
| `gpui-kit-markdown-editor` 0.7 | Drops empty paragraphs, and rewrites lists and links on save |
| `gpui-markdown-editor` 0.1.3 | The right idea, but days old and hardly used |
| Kit's own `Editor` | For code; not made for mixed sizes, margins and tables |
| MarkAround's page | Breaks rows between any two characters, so a Chinese row can start with `，` |

## Decision

The buffer holds the file's bytes, and Ovid has a page of its own,
`ovid-editor`, that draws them. Parsing only finds ranges in the text. A command
such as Bold is a small edit to the text, like typing.

## Consequences

- A piece that is opened and saved is the same file. A test checks this on real
  writing.
- Markdown that Ovid doesn't know is still shown and kept, as text.
- Rows can follow Chinese rules, and quotes and dashes can take the font of the
  language around them.
- The page is the largest part of Ovid, and ours to look after.
