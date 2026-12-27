# ADR 0003: Copy MarkAround's buffer and parser

**Status:** Accepted
**Date:** 2026-12

## Context

[MarkAround](https://github.com/mlperrott/mark-around) made the same choice as
[ADR 0002](0002-the-files-own-text-is-the-document.md), and has two well tested
crates for it that know nothing of GPUI: a buffer that keeps every byte, and a
parser that reports ranges. It is a few weeks old and has one author.

## Decision

Copy both crates from version 0.1.8, with their tests, as `ovid-text` and
`ovid-markdown`, and change them as Ovid needs. Don't depend on them.

## Consequences

- MarkAround's plans can't break Ovid. Its fixes don't arrive by themselves
  either.
- Both crates stay under Apache 2.0 while the rest of Ovid is MIT, and `NOTICE`
  goes with every copy of the app.
- Some of what came along isn't used yet. The crash journal will be next.
