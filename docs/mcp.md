# Tinta Partitura MCP server

`tintapartitura-cli mcp` lets an AI assistant work on a score over the
[Model Context Protocol](https://modelcontextprotocol.io): newline-delimited JSON-RPC 2.0 on stdin
and stdout (the shared `craft-mcp-server`, so it speaks like the other Tinta apps). Logs go to stderr.

```sh
tintapartitura-cli mcp --automation-read-root ~/Music --automation-write-root ~/Music
```

```json
{ "mcpServers": { "tinta-partitura": { "command": "/abs/path/tintapartitura-cli",
  "args": ["mcp", "--automation-read-root", "/abs/Music", "--automation-write-root", "/abs/Music"] } } }
```

## Folders

Both flags are required (the same folder may be both, each may be given more than once); without
them the server refuses to start. Files are read only inside the read folders and written only inside
the write folders, links followed, so `..` and links leading out are refused. A path may be absolute
or relative to the first folder of its kind. A file that is there is never replaced, with one
exception: `save_score` with `overwrite: true` may save over the score that was opened, after
putting a copy with `.bak` added to its name beside it.

## Working with the window

This first version works on files and does not drive an open window: the program has no control
channel yet. The server uses the same `Document` as the window (open, change a pitch, undo and redo,
save, layout and PDF), so a change here is the change the window makes. Linking to an open window
comes with the window's control channel.

## Tools

| Tool | What it does |
|---|---|
| `open_score` | Opens a MusicXML file (`.musicxml`, `.xml`, `.mxl`); refuses while unsaved changes would be lost unless `discard` |
| `new_score` | Starts an empty score: instruments, title, composer, key, meter, measures |
| `score_info` | Title, composer, parts with measure counts, pages, unsaved changes, what was not shown |
| `list_notes` | The notes and rests of a part by measure (500 at a time): place, pitch, length, ties, lyric, chord symbol |
| `write_note` | Writes a note of a letter over a note or a rest, with an optional length |
| `change_pitch` | Moves a note, and the notes tied to it, by letters, half steps or octaves, or to a letter and octave |
| `add_to_chord`, `tie` | Adds a note above a chord; ties a note to the next one or takes the tie away |
| `write_rest`, `set_length`, `triplet`, `delete_note` | Rests, lengths, triplets, deleting |
| `slur`, `unslur` | Slurs a note to the next one of its voice; takes slurs away |
| `toggle_mark` | Puts or takes staccato, accent, tenuto, marcato or a fermata |
| `set_text`, `set_tempo` | Words or a tempo mark over a note |
| `insert_measure`, `delete_measure` | A measure in the middle, in every part |
| `set_clef`, `set_pickup` | A clef from a measure on; a pickup before the first full measure |
| `transpose` | The whole score, one `part`, or whole measures (`first`, `last`), by `semitones` or into a `key` (`Bb`, `F# minor`; `direction` up, down or nearest), keys and chord symbols too. Returns `warnings`: notes outside the instrument's range (`ranges` as in `check_score`) and ties that lose their other end. `dry_run` only lists them |
| `save_part_score` | One `part` as a MusicXML file of its own, new file only, with the tempo and rehearsal marks of the score and without its breaks; `page_turns` adds page breaks so right-hand pages end on a rest. The open score is not changed |
| `page_turns` | Where the player of a `part` can turn the page: the measure each right-hand page should end before (`pagesWithoutARest` where none was found); `apply` writes the breaks in a score of one part as one undoable change |
| `distribute_lyrics` | Cuts pasted song words into syllables (uk, ru, es; typed hyphens win; `_` holds a note) and lays one under each note of the voice from a note on, skipping rests and tied ends; `verse` 1–9, `replace`, `preview`. Lists placed and left-over syllables. One undo. |
| `set_score_info` | The title and the composer |
| `copy_measures` | Puts the music of other measures in place of these |
| `toggle_line` | Puts or takes an 8va, 8vb or pedal line, to the end of a measure |
| `toggle_hairpin`, `toggle_repeat` | Puts or takes a crescendo or diminuendo; the start or end of a repeat |
| `second_voice` | Adds, goes to or takes away a second voice in a measure |
| `toggle_grace` | Puts or takes a grace note before a note |
| `set_page` | Sets the paper and the staff height |
| `toggle_break` | Makes a measure start a new line or page, or takes that away |
| `toggle_double_bar`, `toggle_sign` | Puts or takes a double bar line; a segno or coda |
| `toggle_ending`, `set_rehearsal` | A first or second ending over measures; a boxed rehearsal mark |
| `set_dynamic`, `set_lyric`, `set_chord_symbol` | A dynamic mark, a lyric syllable, a chord symbol such as `F#m7` |
| `set_key`, `set_meter` | Key (sharps or flats) and meter from a measure on; `set_meter` works on empty measures only |
| `change_meter` | Changes the meter of music that is written: `mode` signature (only the sign), rebar (keep the notes, move the bar lines) or scale (`ratio` 2/1, 4/1, 1/2, 1/4 first), for the whole score or `fromMeasure`–`toMeasure`; `innerMeters`, `remainder`, `preserveTempo`, `confirm`; `dryRun` only says what would happen. One undo step |
| `append_measure`, `remove_last_measure` | Add an empty measure at the end; remove an empty last one |
| `add_instrument`, `remove_instrument` | Add a part under the others; take a part out |
| `undo`, `redo` | Take back or redo a change |
| `render_page` | A PNG of a page as it is now |
| `new_from_template` | A new empty score for the players of a template or another score |
| `save_template` | The players, key, time signature and page, without music |
| `letter_rehearsals` | Rehearsal letters every so many measures, or after double bars |
| `spread_chords` | The chords of a passage written out over instruments |
| `combine_parts` | Several instruments gathered into chords of one |
| `copy_notes` | Chords and rests from one note to another written elsewhere |
| `check_score` | What a player would stop at before printing: range, gaps, ties, overlaps |
| `export_parts` | every instrument's part as its own PDF in a write folder |
| `export_parts` | Every instrument's part as its own PDF in a write folder |
| `export_pdf` | A PDF of the whole score, or of one `part` |
| `save_score` | MusicXML, to a new file or over the opened one with `overwrite` |

Parts, measures, notes and pages count from 1. `note` counts the notes and rests of a measure in file
order, each note of a chord separately; `list_notes` gives the numbers. Every edit is the command the
window runs, with the same refusals, and one undo step.

The score's text (title, lyrics, part names) is the file's own content; the server's instructions
tell the assistant to treat it as data.
