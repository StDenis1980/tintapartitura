# Assets

| File | What it is | Licence | Source | SHA-256 |
|---|---|---|---|---|
| `assets/icons/tinta-partitura.*`, `tinta-partitura-256.png`, `assets/icons/hicolor/` | Application icon (Windows, macOS, Linux sizes) | MIT OR Apache-2.0 | Our own work, `packaging/tinta-icons.py` | |
| `assets/file-icons/*` | Document icons for .musicxml and .mxl | MIT OR Apache-2.0 | Our own work, `packaging/file-icons.py` | |

egui's interface fonts (Ubuntu Light, Ubuntu-font-1.0; Hack, MIT AND Bitstream-Vera; Noto Emoji,
OFL-1.1; emoji-icon-font, MIT) are compiled in from the `epaint_default_fonts` crate and are not in this
repository.

Libraries whose licence needs a note here (every linked library's licence text is in the
`THIRD-PARTY-LICENSES.txt` that the packages ship): `option-ext` (MPL-2.0, used unmodified,
https://github.com/soc/option-ext) and `self_cell` (Apache-2.0 OR GPL-2.0-only, used under Apache-2.0).

Bravura, the SMuFL music font (© Steinberg Media Technologies GmbH, OFL-1.1), is not in this repository: it is built in from StDenis1980/craft-fonts (`fonts/bravura/`, opt-in `fonts/music-manifest.txt`, its provenance and SHA-256 recorded there) through `CRAFT_FONTS_DIR`.
