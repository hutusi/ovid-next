# ADR 0006: Build in Noto Serif SC

**Status:** Accepted
**Date:** 2026-12

## Context

The design sets Chinese in Noto Serif SC. Songti SC is on every Mac and would
cost nothing. We built both and compared them on the same page.

## Decision

Noto Serif SC comes with the app, regular and bold, with every character it has.

## Consequences

- Bold is easy to see. Songti's is hard to tell from its regular at text size.
- A piece looks the same on every computer.
- The app, and the Git history, are about 24 MB larger. Leaving out rare
  characters would make them smaller, but a writer may use any of them, in a
  name above all.
