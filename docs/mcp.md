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
| `score_info` | Title, composer, parts with measure counts, pages, unsaved changes, what was not shown |
| `list_notes` | The notes and rests of a part by measure (500 at a time), with the place the editing tools take |
| `write_note` | Writes a note of a letter over a note or a rest, with an optional length |
| `change_pitch` | Moves a note, and the notes tied to it, by letters, half steps or octaves |
| `set_length`, `delete_note` | A new written length (the rest is filled with rests); take a note away |
| `undo`, `redo` | Take back or redo a change |
| `render_page` | A PNG of a page as it is now |
| `export_pdf` | The whole score as a PDF, to a new file |
| `save_score` | MusicXML, to a new file or over the opened one with `overwrite` |

Parts, measures, notes and pages count from 1. `note` counts the notes and rests of a measure in file
order, each note of a chord separately; `list_notes` gives the numbers. Every edit is the command the
window runs, with the same refusals, and one undo step. New scores, chords, ties, rests, triplets and
measures come with the window's next editing commands.

The score's text (title, lyrics, part names) is the file's own content; the server's instructions
tell the assistant to treat it as data.
