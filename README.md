# Ovid

A calm, fast, local writing app for the Mac. Pieces are plain Markdown files in
a folder of yours, and they stay exactly as you wrote them. When one is ready,
it can be sent somewhere; [Amytis](https://github.com/hutusi/amytis) is one such
place.

This is a rewrite in Rust, on [GPUI](https://www.gpui.rs) and GPUI Kit. So far
it has a page to write on, in Chinese and English, and a list of the pieces in
your folder, by folder and by tag, with one field to find anything in it.

## Try it

```sh
cargo run --release -p ovid-app
```

The first time, Ovid asks which folder your writing is in. To open a single
file instead, add `-- "path/to/a piece.md"`.

It is new, so keep a copy of important writing.

Text is set in Source Serif 4 and Noto Serif SC, which come with the app.

## Work on it

- [AGENTS.md](AGENTS.md): the commands and the rules, for people and for coding
  agents
- [Architecture](docs/ARCHITECTURE.md): how it works
- [Decisions](docs/adr/): why it is this way
- [Roadmap](ROADMAP.md) and [changelog](CHANGELOG.md)

## Licence

Ovid is under the [MIT licence](LICENSE), except for what others made:
`ovid-text` and `ovid-markdown` began as part of
[MarkAround](https://github.com/mlperrott/mark-around) and stay under Apache
2.0, and the fonts are under the SIL Open Font License. [NOTICE](NOTICE) says
whose they are and goes with every copy of the app.
