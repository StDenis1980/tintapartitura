# Tinta Partitura

The music notation program of Tinta Office. Early work: the first step is to open a MusicXML
score, look at it and print it.

Licensed under either of [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.

## Use

```sh
cargo run --release                          # then Open…, or drop a .musicxml / .mxl file on the window
cargo run --release -- song.musicxml --pdf song.pdf
```

Ctrl+O opens, Ctrl+E saves a PDF, Ctrl with +, − and 0 zooms (⌘ on macOS). Printing is not in yet:
save a PDF and print that.
