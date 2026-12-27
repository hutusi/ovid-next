# ADR 0001: Rust, GPUI and GPUI Kit, on the Mac first

**Status:** Accepted
**Date:** 2026-12

## Context

The first Ovid is a Tauri and React app built around Amytis workspaces. The new
one is for writing first, and should be elegant, fast and stable. Its design is
mostly text on quiet surfaces, made for the Mac.

## Decision

- Ovid is a new app in Rust, on GPUI. The first Ovid stays as it is and keeps
  publishing until this one can.
- GPUI Kit provides the interface around the page: menus, lists, dialogs. The
  page itself uses only plain `gpui`
  ([ADR 0002](0002-the-files-own-text-is-the-document.md)).
- It is built for macOS first. Code that needs macOS stays in few places, so
  that Windows can follow.

## Consequences

- One language from the file to the pixels, and a key press that takes well
  under a frame in a very long piece.
- Kit promises a stable interface from 1.0, but GPUI can still change in minor
  releases. `gpui`, `gpui_platform` and `gpui-kit` are pinned exactly and
  upgraded together, on a branch of their own.
- What a web view gives for free, Ovid has to do itself: line breaking,
  selection, input methods.
