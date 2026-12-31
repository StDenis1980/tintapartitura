# Roadmap

Planning notes for Tinta Partitura. The progress log is in the release notes; this file lists work that is planned but not started.

## After Preview 6: automation for musicians

Source: the automation brief of 30 December 2026 (fifteen tasks, А1–А15). Nothing here is in Preview 6 (5 January 2027). Work on А1, А2 and А5 was started on 30–31 December as draft pull requests that are merged only after Preview 6 is published (in the order А1, А2, А5, then А3 and А4); the rest starts from 6 January. The plan aims to finish P1 and the first part of P2 before the beta on 25 February 2027. New features stop on 14 February; from then on only fixes and testing, so the beta can be checked. Tasks that do not fit by 14 February move after the beta (А10 and А11, and all of P3). The separate task of changing the time signature is tracked on its own.

Every task: a command in the window and Ctrl+K (`COMMANDS` in `apps/tintapartitura/src/settings.rs`), the same result in the CLI and in MCP (only inside the allowed folders), a preview that changes nothing, one change = one Undo, no partial change after an error, new copies saved to new files, README, `--help` and `docs/mcp.md` updated. Tests use our own synthetic scores; never commit someone else's score.

| Task | What | Priority | Planned | Board issue |
|---|---|---|---|---|
| А1 | Transpose into a chosen key, out-of-range warnings | P1 | started 31 Dec as drafts, merged after Preview 6 | tintaoffice-web#172 |
| А2 | Editable single part, page turns on rests | P1 | 8–14 Jan | tintaoffice-web#173 |
| А5 | Distribute pasted lyrics over notes (moved up: musicians notice it at once) | P1 | 12–18 Jan | tintaoffice-web#176 |
| А3 | Redundant accidentals, awkward chords | P1 | 18–22 Jan | tintaoffice-web#174 |
| А4 | Bars per system, fewer overlaps | P1 | 20–26 Jan | tintaoffice-web#175 |
| А6 | Small cue staff above an accompaniment | P2 | 26 Jan–2 Feb | tintaoffice-web#177 |
| А7 | Merge and split voices with different rhythms | P2 | 2–9 Feb | tintaoffice-web#178 |
| А8 | Unfold repeats and volta endings | P2 | 5–11 Feb | tintaoffice-web#179 |
| А9 | Batch export of parts to PDF, MusicXML, MIDI (needs А2) | P2 | 9–13 Feb | tintaoffice-web#180 |
| А10 | Chord detection, simple accompaniment from chords | P2 | after beta | tintaoffice-web#181 |
| А11 | Merge several files into one score | P2 | after beta | tintaoffice-web#182 |
| А12 | Simplify a part for a student | P3 | after beta | tintaoffice-web#183 |
| А13 | Piano reduction of a four-part choir (needs А7) | P3 | after beta | tintaoffice-web#184 |
| А14 | Compare two versions of a score | P3 | after beta | tintaoffice-web#185 |
| А15 | Recognise notes from scans and photos (prototype, research first) | P3 | after beta | tintaoffice-web#186 |

Dates are an estimate for one working thread. If А6–А9 slip past 14 February, the slipped tasks move after the beta too.

### Acceptance criteria

- **А1.** F major to B-flat major up a perfect fourth or down a perfect fifth gives correct pitch and spelling. Outside the chosen bars pitches, ties and key stay. A note outside the instrument range gives a warning with the bar number in the window, CLI and MCP (`transpose` returns the same list).
- **А2.** The saved part opens as MusicXML with one instrument and the same pitches, ties and rehearsal marks; the source score is unchanged. Multi-bar rests print as in the part PDF. On a part with a long rest the page-turn rule picks it; a manual break wins.
- **А3.** A repeated flat in the same bar is found; the first needed flat and a courtesy sign at the start of the next bar are not removed. C–G is fine, C to D an octave higher warns for piano (hand span 12 semitones by default, 8–15 configurable). Removing accidentals keeps the sound and undoes in one step.
- **А4.** After choosing 4 bars and reopening, every system but the last has 4 bars. Manual page breaks stay; undo restores the earlier layout. Lyric/dynamic overlaps show in the check and in MCP `check_score`.
- **А5.** "вечірня зоря" and "ве-чір-ня зо-ря" fill five notes the same way. Rests and tied continuations get no syllable; other verses stay. Too many or too few syllables show before applying; one Undo.
- **А6.** A cue from an alto saxophone part above the piano matches the sounding pitch. With several source parts the highest note wins. The staff size stays 55% after save and reopen; ordinary parts are unchanged; create and delete undo in one step.
- **А7.** Quarters of flute 1 and eighths of flute 2 merge into two voices, and splitting restores pitches and durations. The upper piano voice can become its own part without touching the lower. Incompatible data leaves no partial change.
- **А8.** Bar 1–2 with a repeat start at bar 1, bar 3 (first ending) and bar 4 (second ending) unfold as 1, 2, 3, 1, 2, 4. The copy has no repeats, equal bar counts in all parts, and the source is unchanged. A wrong ending changes nothing. D.C./D.S./Segno/Coda stop with an explanation.
- **А9.** Three parts in three formats make nine uniquely named files. MIDI of a transposing instrument holds sounding pitch; tied notes sound as one. Existing files are never overwritten; a partial failure lists what was saved. Playback is out of scope.
- **А10.** C–E–G is C, E–G–C is C/E, a clarinet part is read at sounding pitch. An accompaniment to C–F–G7 fills bars in 3/4 and 4/4 without crossing bar lines. Existing symbols are replaced only with permission.
- **А11.** Three files (.musicxml and .mxl) with equal meters give one score with all chosen parts; a B-flat clarinet and a flute in the same concert key merge correctly. A meter mismatch names the file and bar; the main document stays unchanged; a successful merge undoes in one step.
- **А12.** From C–E–G–C' the lower doubling goes and the top melody note stays. Every bar keeps its length; other parts and the source file are unchanged; the preview equals the saved result.
- **А13.** Four choir parts with equal rhythm give piano chords at the same sounding pitch; different rhythms inside one hand stay as two voices; bars, meters and keys match the original, which is unchanged.
- **А14.** One changed note gives exactly one difference (part, bar, old and new value). An inserted bar at the start does not mark the rest as changed. Comparing changes no file and adds no Undo step.
- **А15.** On 10 own synthetic pages the accuracy of pitch, rhythm and bar lines is recorded; target at least 90% correct notes. The result passes `import_musicxml`; a recognition failure leaves the open document unchanged. Skewed photos and piano scores are decided from the prototype's report.

### Out of scope here

The in-app assistant (tintaoffice-web#151) reuses these commands but is built separately. Ready-made prompts for the new MCP commands go with tintaoffice-web#107. Playback and MIDI input stay after the beta (tintaoffice-web#94).
