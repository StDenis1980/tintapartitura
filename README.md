# Tinta Partitura

The music notation program of Tinta Office. Early work: it opens a MusicXML score, shows and
prints it, and changes the pitch of its notes.

Licensed under either of [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.

## Use

```sh
cargo run --release                          # then Open…, or drop a .musicxml / .mxl file on the window
cargo run --release -- song.musicxml --pdf song.pdf
```

Ctrl+O opens, Ctrl+E saves a PDF, Ctrl+P prints, Ctrl with +, − and 0 zooms (⌘ on macOS).
`--print [PRINTER]` prints without a window. Keys can be changed under Settings; settings move to
another computer through Settings › Export and Import, or `--export-settings` and `--import-settings`.

Click a note to select it. ← and → move between notes, ↑ and ↓ change the note by a letter,
Ctrl with ↑ ↓ by an octave, Alt with ↑ ↓ by a half step, Esc deselects. Ctrl+Z undoes, Ctrl+S saves.
Saving changes only the pitches and accidentals you edited; the rest of the file stays as it was.
The first save over an opened file keeps the old one beside it with `.bak` added to its name.
Without a window: `--change PART:MEASURE:NOTE:step|half|octave:N … --save OUT`.

AI assistants: `tintapartitura-cli mcp --automation-read-root DIR --automation-write-root DIR`,
see [docs/mcp.md](docs/mcp.md).

Ukrainian and Spanish come from a checkout of craft-i18n beside this repository, at the commit in
`craft-i18n.rev`; without it the program builds in English.
