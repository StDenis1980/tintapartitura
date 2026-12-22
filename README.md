# Tinta Partitura

The music notation program of Tinta Office. Early work: the first step is to open a MusicXML
score, look at it and print it.

Licensed under either of [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.

## Use

```sh
cargo run --release                          # then Open…, or drop a .musicxml / .mxl file on the window
cargo run --release -- song.musicxml --pdf song.pdf
```

Ctrl+O opens, Ctrl+E saves a PDF, Ctrl+P prints, Ctrl with +, − and 0 zooms (⌘ on macOS).
`--print [PRINTER]` prints without a window. Keys can be changed under Settings; settings move to
another computer through Settings › Export and Import, or `--export-settings` and `--import-settings`.

Ukrainian and Spanish come from a checkout of craft-i18n beside this repository, at the commit in
`craft-i18n.rev`; without it the program builds in English.
