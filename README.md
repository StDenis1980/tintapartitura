# Tinta Partitura

The music notation program of Tinta Office, in preview: it opens, writes and edits MusicXML
scores and prints them, as a whole or part by part. It does not play sound yet. Release notes are in
[docs/tinta-releases](docs/tinta-releases/preview-6.md).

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
Saving leaves what you did not change as it was.
The first save over an opened file keeps the old one beside it with `.bak` added to its name.
With a note or rest selected, type A–G to write notes one after another; 1, 2, 4, 8, 6 and 3 set
a whole, half, quarter, eighth, 16th and 32nd (also for the note just typed), `.` adds a dot,
Delete makes a rest. A longer note only takes rests, never other notes.
Ctrl+N (or "New score…") asks for title, composer, instruments, meter, key and number of measures
on one page and starts at the first rest. Typing past the last measure adds one; Ctrl+B adds an
empty measure and Ctrl+Shift+B removes the last one if it has no notes.

Notes › "Change time signature…" (Ctrl+Alt+M) changes the meter of music that is written: only the
sign, move the bar lines (ties join the pieces), or make the notes longer or shorter (×2, ×4, ÷2,
÷4) and count them again; for the whole score or some measures. The window shows the new number
of measures and what stops the change before anything is changed; it is one undo step. The same
is `--change-meter` on the command line and the `change_meter` tool.

AI assistants: `tintapartitura-cli mcp --automation-read-root DIR --automation-write-root DIR`,
see [docs/mcp.md](docs/mcp.md). The installers carry `tintapartitura-cli` beside the program:
`C:\Program Files\Tinta Partitura\` on Windows, `/usr/bin/` from the deb and rpm,
`Tinta Partitura.app/Contents/MacOS/` on macOS, and `flatpak run
--command=tintapartitura-cli io.github.stdenis1980.tintapartitura` from the Flatpak.

R writes the selection again after itself, a double click writes a note where you point, Alt+2 to
Alt+8 add the note that interval above, Alt+X turns a stem and Alt+B joins or parts a beam.

Shift+A–G adds a note on top of the chord, and T ties the note to the next one (writing it first
if a rest follows, also across the barline); T again takes the tie away.

0 writes a rest. Ctrl+3 makes a triplet of the selected note (the note and two rests to type into);
Ctrl+3 again joins it back while those two are rests.

Commands sit on tabs (File, Home, Notes, View, Help); Ctrl+K finds any of them by name.

Without a window: `--new OUT --instrument ID …` writes an empty score, `--add-measures N` and
`--remove-measures N` change its length, and `--change PART:MEASURE:NOTE:WHAT … --save OUT` (see `--change` in `main.rs`).

The interface languages of Tinta Office (ca, ca-valencia, cs, de, es, eu, fr, gl, it, lt, pl, pt-BR,
pt-PT, ro, uk) come from a checkout of craft-i18n beside this repository, at the commit in
`craft-i18n.rev`; without it the program builds in English.
