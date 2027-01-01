//! The server as an assistant meets it: the binary, speaking JSON-RPC on its standard streams.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

const SCORE: &str = r#"<score-partwise><part-list><score-part id="P1"><part-name>Flute</part-name></score-part></part-list>
<part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes>
<note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>"#;

#[cfg(test)]
mod support {
    use super::*;

    pub struct Session {
        child: Child,
        input: ChildStdin,
        output: BufReader<ChildStdout>,
        next: u64,
    }

    impl Session {
        pub fn start(args: &[&Path]) -> Session {
            let mut command = Command::new(env!("CARGO_BIN_EXE_tintapartitura-cli"));
            command.arg("mcp");
            for (flag, dir) in ["--automation-read-root", "--automation-write-root"].iter().zip(args) {
                command.arg(flag).arg(dir);
            }
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let input = child.stdin.take().unwrap();
            let output = BufReader::new(child.stdout.take().unwrap());
            let mut session = Session {
                child,
                input,
                output,
                next: 1,
            };
            session.send(
                "initialize",
                json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}),
            );
            session
        }

        pub fn send(&mut self, method: &str, params: Value) -> Value {
            let id = self.next;
            self.next += 1;
            writeln!(
                self.input,
                "{}",
                json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
            )
            .unwrap();
            let mut line = String::new();
            self.output.read_line(&mut line).unwrap();
            serde_json::from_str(&line).unwrap()
        }

        /// The tool's text answer and whether it failed.
        pub fn call(&mut self, tool: &str, args: Value) -> (Value, bool) {
            let reply = self.send("tools/call", json!({"name": tool, "arguments": args}));
            if let Some(error) = reply.get("error") {
                // A call that does not fit the tool's schema is refused before the tool runs.
                return (error["message"].clone(), true);
            }
            let result = &reply["result"];
            let text = result["content"][0]["text"].as_str().unwrap_or_default();
            (
                serde_json::from_str(text).unwrap_or(Value::String(text.to_owned())),
                result["isError"].as_bool().unwrap_or(false),
            )
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            let _ = self.child.kill();
        }
    }

    pub fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tintapartitura-mcp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
use support::{Session, folder};

#[test]
fn it_refuses_to_start_without_both_folders() {
    let dir = folder("roots");
    let status = Command::new(env!("CARGO_BIN_EXE_tintapartitura-cli"))
        .args(["mcp", "--automation-read-root"])
        .arg(&dir)
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(!status.success());
}

#[test]
fn a_note_is_changed_undone_and_saved_without_replacing_files() {
    let dir = folder("flow");
    std::fs::write(dir.join("song.musicxml"), SCORE).unwrap();
    let mut s = Session::start(&[&dir, &dir]);

    let (info, failed) = s.call("open_score", json!({"path": "song.musicxml"}));
    assert!(!failed, "{info}");
    assert_eq!(info["parts"][0]["name"], "Flute");
    let (notes, _) = s.call("list_notes", json!({"part": 1}));
    let before = notes["notes"][0]["pitch"].clone();

    let (_, failed) = s.call(
        "change_pitch",
        json!({"part": 1, "measure": 1, "note": 1, "by": "step", "amount": 1}),
    );
    assert!(!failed);
    let (notes, _) = s.call("list_notes", json!({"part": 1}));
    assert_ne!(notes["notes"][0]["pitch"], before);
    let (_, failed) = s.call("undo", json!({}));
    assert!(!failed);
    let (notes, _) = s.call("list_notes", json!({"part": 1}));
    assert_eq!(notes["notes"][0]["pitch"], before);

    s.call(
        "change_pitch",
        json!({"part": 1, "measure": 1, "note": 1, "by": "octave", "amount": 1}),
    );
    // Another file of that name is never replaced, and neither is the opened one without overwrite.
    std::fs::write(dir.join("other.musicxml"), "mine").unwrap();
    assert!(s.call("save_score", json!({"path": "other.musicxml", "overwrite": true})).1);
    assert_eq!(std::fs::read_to_string(dir.join("other.musicxml")).unwrap(), "mine");
    assert!(s.call("save_score", json!({"path": "song.musicxml"})).1);
    assert_eq!(std::fs::read_to_string(dir.join("song.musicxml")).unwrap(), SCORE);
    let (_, failed) = s.call("save_score", json!({"path": "copy.musicxml"}));
    assert!(!failed);
    assert_ne!(std::fs::read_to_string(dir.join("copy.musicxml")).unwrap(), SCORE);
    // Opening another score would drop the unsaved edit; saving first allows it.
    let (_, failed) = s.call("open_score", json!({"path": "copy.musicxml"}));
    assert!(!failed);
}

#[test]
fn files_outside_the_folders_are_refused_and_a_page_can_be_seen() {
    let work = folder("inside");
    let outside = folder("outside");
    std::fs::write(outside.join("secret.musicxml"), SCORE).unwrap();
    std::fs::write(work.join("song.musicxml"), SCORE).unwrap();
    let mut s = Session::start(&[&work, &work]);

    assert!(
        s.call("open_score", json!({"path": outside.join("secret.musicxml").to_str().unwrap()}))
            .1
    );
    assert!(s.call("open_score", json!({"path": "../secret.musicxml"})).1);
    assert!(!s.call("open_score", json!({"path": "song.musicxml"})).1);
    assert!(s.call("export_pdf", json!({"path": outside.join("x.pdf").to_str().unwrap()})).1);
    assert!(!outside.join("x.pdf").exists());

    let reply = s.send("tools/call", json!({"name": "render_page", "arguments": {}}));
    let kinds: Vec<&str> = reply["result"]["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["type"].as_str())
        .collect();
    assert!(kinds.contains(&"image"), "{reply}");
    let (pdf, failed) = s.call("export_pdf", json!({"path": "song.pdf"}));
    assert!(!failed, "{pdf}");
    assert!(std::fs::read(work.join("song.pdf")).unwrap().starts_with(b"%PDF"));
    assert!(s.call("export_pdf", json!({"path": "song.pdf"})).1, "a PDF is never replaced");

    assert!(s.call("export_parts", json!({"folder": outside.to_str().unwrap()})).1);
    let (check, failed) = s.call("check_score", json!({}));
    assert!(!failed && !check.to_string().contains("outside"), "{check}");
    let (check, _) = s.call(
        "check_score",
        json!({"ranges": [{"instrument": "flute", "low": "C6", "high": "C7"}]}),
    );
    assert!(check.to_string().contains("outside"), "{check}");
    assert!(!s.call("save_template", json!({"path": "band.musicxml"})).1);
    let (made, failed) = s.call(
        "new_from_template",
        json!({"path": "band.musicxml", "measures": 3, "title": "Next"}),
    );
    assert!(!failed && made.to_string().contains("Next"), "{made}");
    let (placed, failed) = s.call("letter_rehearsals", json!({"every": 2}));
    assert!(!failed && placed.to_string().contains("placed"), "{placed}");
    let (spread, failed) = s.call("spread_chords", json!({"part": 1, "to": [1], "first": 1}));
    assert!(!failed, "{spread}");
    let (parts, failed) = s.call("export_parts", json!({}));
    assert!(!failed, "{parts}");
    assert!(s.call("export_parts", json!({})).1, "a part is never replaced");
}

#[test]
fn notes_are_written_lengthened_and_deleted_by_place_and_undone() {
    let dir = folder("write");
    std::fs::write(dir.join("song.musicxml"), SCORE).unwrap();
    let mut s = Session::start(&[&dir, &dir]);
    assert!(!s.call("open_score", json!({"path": "song.musicxml"})).1);
    let list = |s: &mut Session| s.call("list_notes", json!({"part": 1})).0["notes"].clone();
    let before = list(&mut s);

    let (_, failed) = s.call(
        "set_length",
        json!({"part": 1, "measure": 1, "note": 1, "length": {"value": "half"}}),
    );
    assert!(!failed);
    let lengthened = list(&mut s);
    assert_ne!(lengthened, before, "the whole note became a half and a rest");
    assert!(lengthened.as_array().unwrap().iter().any(|n| n["kind"] == "rest"));

    let rest = lengthened.as_array().unwrap().iter().position(|n| n["kind"] == "rest").unwrap() + 1;
    let (written, failed) = s.call("write_note", json!({"part": 1, "measure": 1, "note": rest, "step": "G"}));
    assert!(!failed, "{written}");
    assert_eq!(written["kind"], "note");
    let (_, failed) = s.call("delete_note", json!({"part": 1, "measure": 1, "note": rest}));
    assert!(!failed);
    assert!(list(&mut s).as_array().unwrap().iter().filter(|n| n["kind"] == "rest").count() >= 1);

    for _ in 0..3 {
        assert_eq!(s.call("undo", json!({})).0["done"], true);
    }
    assert_eq!(list(&mut s), before);
}

const TWO_VOICES: &str = r#"<score-partwise><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
<part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes>
<note><pitch><step>E</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>half</type></note>
<backup><duration>4</duration></backup>
<note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration><voice>2</voice><type>quarter</type></note>
<note><pitch><step>D</step><octave>4</octave></pitch><duration>2</duration><voice>2</voice><type>quarter</type></note></measure></part></score-partwise>"#;

#[test]
fn a_note_listed_in_a_measure_with_two_voices_is_the_note_that_changes() {
    let dir = folder("voices");
    std::fs::write(dir.join("two.musicxml"), TWO_VOICES).unwrap();
    let mut s = Session::start(&[&dir, &dir]);
    assert!(!s.call("open_score", json!({"path": "two.musicxml"})).1);
    let list = |s: &mut Session| s.call("list_notes", json!({"part": 1})).0["notes"].clone();
    let before = list(&mut s);
    let pitches = |l: &Value| l.as_array().unwrap().iter().map(|n| n["pitch"].clone()).collect::<Vec<_>>();
    for (i, listed) in before.as_array().unwrap().iter().enumerate() {
        let (done, failed) = s.call(
            "change_pitch",
            json!({"part": 1, "measure": listed["measure"], "note": listed["note"], "by": "octave", "amount": 1}),
        );
        assert!(!failed, "{done}");
        let after = list(&mut s);
        let moved: Vec<usize> = (0..pitches(&before).len())
            .filter(|k| pitches(&before)[*k] != pitches(&after)[*k])
            .collect();
        assert_eq!(moved, vec![i], "only the listed note changes");
        s.call("undo", json!({}));
    }
}

#[test]
fn a_new_name_is_never_written_over_a_file_that_appears_first() {
    let dir = folder("race");
    std::fs::write(dir.join("song.musicxml"), SCORE).unwrap();
    let mut s = Session::start(&[&dir, &dir]);
    assert!(!s.call("open_score", json!({"path": "song.musicxml"})).1);
    assert!(!s.call("save_score", json!({"path": "copy.musicxml"})).1);
    assert!(
        s.call("save_score", json!({"path": "copy.musicxml"})).1,
        "the second save finds the name taken"
    );
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty());
}

#[test]
fn a_new_score_is_written_with_notes_chords_ties_rests_and_triplets_and_each_step_is_undone() {
    let dir = folder("new");
    let mut s = Session::start(&[&dir, &dir]);
    let notes = |s: &mut Session| s.call("list_notes", json!({"part": 1, "fromMeasure": 1, "toMeasure": 1})).0["notes"].clone();

    let (info, failed) = s.call(
        "new_score",
        json!({"title": "Etude", "instruments": [{"instrument": "flute"}], "beats": 4, "beatType": 4, "measures": 2}),
    );
    assert!(!failed, "{info}");
    assert_eq!(info["parts"][0]["measures"], 2);
    assert_eq!(notes(&mut s)[0]["kind"], "rest");

    let (written, failed) = s.call(
        "write_note",
        json!({"part": 1, "measure": 1, "note": 1, "step": "E", "length": {"value": "quarter"}}),
    );
    assert!(!failed, "{written}");
    assert_eq!(written["kind"], "note");
    assert_eq!(written["length"]["value"], "quarter");

    let (chord, failed) = s.call("add_to_chord", json!({"part": 1, "measure": 1, "note": 1, "step": "G"}));
    assert!(!failed, "{chord}");
    let after_chord = notes(&mut s);
    let pitched = |list: &Value| list.as_array().unwrap().iter().filter(|n| n["kind"] == "note").count();
    assert_eq!(pitched(&after_chord), 2);

    // A quarter after a quarter: the second beat is a rest to write over, then tie into it.
    let rest_at = after_chord.as_array().unwrap().iter().position(|n| n["kind"] == "rest").unwrap() + 1;
    let (_, failed) = s.call(
        "write_note",
        json!({"part": 1, "measure": 1, "note": rest_at, "step": "E", "length": {"value": "quarter"}}),
    );
    assert!(!failed);
    let (tie, failed) = s.call("tie", json!({"part": 1, "measure": 1, "note": 1}));
    assert!(!failed, "{tie}");
    assert!(notes(&mut s).as_array().unwrap().iter().any(|n| n["tiedToNext"] == true));

    let (_, failed) = s.call("append_measure", json!({}));
    assert!(!failed);
    let (_, failed) = s.call("remove_last_measure", json!({}));
    assert!(!failed);

    // Refused edits say why, and change nothing.
    let before = notes(&mut s);
    assert!(s.call("delete_note", json!({"part": 1, "measure": 9, "note": 1})).1);
    assert!(s.call("write_note", json!({"part": 1, "measure": 1, "note": 1, "step": "H"})).1);
    assert_eq!(notes(&mut s), before);

    // Every edit can be taken back, down to the empty score.
    let mut undone = 0;
    while s.call("undo", json!({})).0["done"] == true {
        undone += 1;
        assert!(undone < 50);
    }
    assert!(undone >= 5);
    assert!(notes(&mut s).as_array().unwrap().iter().all(|n| n["kind"] == "rest"));
    assert!(s.call("redo", json!({})).0["done"] == true);

    // The new score is saved to a new file and opens again.
    assert!(!s.call("save_score", json!({"path": "etude.musicxml"})).1);
    assert!(!s.call("open_score", json!({"path": "etude.musicxml"})).1);
    let (triplet, failed) = s.call("triplet", json!({"part": 1, "measure": 1, "note": 1}));
    assert!(!failed, "{triplet}");
    assert!(notes(&mut s).as_array().unwrap().iter().any(|n| n["tuplet"] == true));
}

#[test]
fn marks_lyrics_chord_symbols_slurs_key_meter_and_instruments_are_written_and_undone() {
    let dir = folder("marks");
    let mut s = Session::start(&[&dir, &dir]);
    let (info, failed) = s.call("new_score", json!({"instruments": [{"instrument": "voice"}], "measures": 2}));
    assert!(!failed, "{info}");
    let at = |note: usize| json!({"part": 1, "measure": 1, "note": note});
    let with = |note: usize, extra: Value| {
        let mut a = at(note);
        a.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        a
    };
    for step in ["C", "D"] {
        let note = if step == "C" { 1 } else { 2 };
        assert!(
            !s.call("write_note", with(note, json!({"step": step, "length": {"value": "quarter"}})))
                .1
        );
    }
    let notes = |s: &mut Session| s.call("list_notes", json!({"part": 1, "fromMeasure": 1, "toMeasure": 1})).0["notes"].clone();

    assert!(!s.call("set_lyric", with(1, json!({"text": "la-"}))).1);
    assert!(!s.call("set_chord_symbol", with(1, json!({"text": "F#m7"}))).1);
    let listed = notes(&mut s);
    assert_eq!(listed[0]["lyric"], "la-");
    assert!(listed[0]["chordSymbol"].as_str().unwrap().contains('m'));
    assert!(!s.call("set_dynamic", with(1, json!({"mark": "mf"}))).1);
    assert!(!s.call("slur", at(1)).1);
    assert!(!s.call("unslur", at(1)).1);

    let (key, failed) = s.call("set_key", json!({"part": 1, "measure": 1, "fifths": 2}));
    assert!(!failed, "{key}");
    assert_eq!(key["fifths"], 2);
    let (_, failed) = s.call("set_meter", json!({"measure": 2, "beats": 3, "beatType": 4}));
    assert!(!failed);
    let (parts, failed) = s.call("add_instrument", json!({"instrument": "cello"}));
    assert!(!failed, "{parts}");
    assert_eq!(parts["parts"].as_array().unwrap().len(), 2);
    assert!(!s.call("remove_instrument", json!({"part": 2})).1);
    assert_eq!(s.call("score_info", json!({})).0["parts"].as_array().unwrap().len(), 1);
    assert!(s.call("remove_instrument", json!({"part": 1})).1, "the only part stays");

    let mut undone = 0;
    while s.call("undo", json!({})).0["done"] == true {
        undone += 1;
        assert!(undone < 60);
    }
    assert!(undone >= 8);
    assert!(
        notes(&mut s)
            .as_array()
            .unwrap()
            .iter()
            .all(|n| n["kind"] == "rest" && n["lyric"].is_null())
    );
}

#[test]
fn text_for_a_lyric_a_chord_symbol_or_a_dynamic_has_a_limit() {
    let dir = folder("limits");
    let mut s = Session::start(&[&dir, &dir]);
    assert!(
        !s.call("new_score", json!({"instruments": [{"instrument": "voice"}], "measures": 1}))
            .1
    );
    assert!(
        !s.call(
            "write_note",
            json!({"part": 1, "measure": 1, "note": 1, "step": "C", "length": {"value": "quarter"}})
        )
        .1
    );
    let at = json!({"part": 1, "measure": 1, "note": 1});
    let big = "a".repeat(5000);
    for (tool, key) in [("set_lyric", "text"), ("set_chord_symbol", "text"), ("set_dynamic", "mark")] {
        let mut args = at.clone();
        args[key] = json!(big);
        let (answer, failed) = s.call(tool, args);
        assert!(failed, "{tool} took 5000 characters: {answer}");
    }
    // The score is as it was, and an ordinary syllable still goes in.
    assert_eq!(s.call("score_info", json!({})).0["canUndo"], true);
    let mut ok = at.clone();
    ok["text"] = json!("la");
    assert!(!s.call("set_lyric", ok).1);
}

/// A flute in F major: A6 and B♭6 in the first measure, F5 in the second.
const FLUTE_IN_F: &str = r#"<score-partwise><part-list><score-part id="P1"><part-name>Flute</part-name><midi-instrument id="I"><midi-program>74</midi-program></midi-instrument></score-part></part-list>
<part id="P1"><measure number="1"><attributes><divisions>1</divisions><key><fifths>-1</fifths></key></attributes>
<note><pitch><step>A</step><octave>6</octave></pitch><duration>2</duration><type>half</type></note>
<note><pitch><step>B</step><alter>-1</alter><octave>6</octave></pitch><duration>2</duration><type>half</type></note></measure>
<measure number="2"><note><pitch><step>F</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>"#;

#[test]
fn a_score_moves_into_a_key_and_the_notes_out_of_range_are_listed_first() {
    let dir = folder("transpose-key");
    std::fs::write(dir.join("flute.musicxml"), FLUTE_IN_F).unwrap();
    let mut s = Session::start(&[&dir, &dir]);
    s.call("open_score", json!({"path": "flute.musicxml"}));
    let first_pitch = |s: &mut Session| s.call("list_notes", json!({"part": 1})).0["notes"][0]["pitch"].clone();
    let before = first_pitch(&mut s);

    // Up a fourth takes the flute above its top note; the preview says where and changes nothing.
    let (preview, failed) = s.call("transpose", json!({"key": "Bb", "direction": "up", "dry_run": true}));
    assert!(!failed, "{preview}");
    assert_eq!(preview["dryRun"], true);
    let warnings = preview["warnings"].as_array().unwrap();
    assert!(
        !warnings.is_empty() && warnings.iter().all(|w| w["measure"] == 1 && w["part"] == 1),
        "{preview}"
    );
    assert_eq!(first_pitch(&mut s), before);
    assert_eq!(preview["canUndo"], false, "a preview leaves nothing to take back");

    // Down a fifth stays in range; the same words apply it and one undo takes it back.
    let (done, failed) = s.call("transpose", json!({"key": "B♭ major", "direction": "down"}));
    assert!(!failed && done["warnings"].as_array().unwrap().is_empty(), "{done}");
    assert_ne!(first_pitch(&mut s), before);
    assert!(!s.call("undo", json!({})).1);
    assert_eq!(first_pitch(&mut s), before);

    // Only the second measure: the first stays and the key it left is said again.
    let (done, failed) = s.call("transpose", json!({"key": "C", "direction": "down", "first": 2, "last": 2}));
    assert!(!failed, "{done}");
    assert_eq!(first_pitch(&mut s), before);
    assert!(s.call("transpose", json!({"key": "H"})).1);
    assert!(s.call("transpose", json!({"key": "C", "semitones": 2})).1, "one or the other");
    assert!(
        s.call("transpose", json!({"key": "C", "first": 5, "last": 6})).1,
        "no such measures"
    );
}

/// Two parts of 120 measures of four quarter notes each; the second rests in measures 41 and 42.
fn long_duet() -> String {
    let notes = "<note><pitch><step>C</step><octave>4</octave></pitch><duration>256</duration><type>quarter</type></note>".repeat(4);
    let rest = "<note><rest measure=\"yes\"/><duration>1024</duration></note>";
    let part = |id: &str, silent: bool| {
        let measures: String = (1..=120)
            .map(|n| {
                let head = if n == 1 {
                    "<attributes><divisions>256</divisions></attributes>"
                } else {
                    ""
                };
                let marks = if id == "P1" && n == 1 {
                    "<direction><direction-type><rehearsal>A</rehearsal></direction-type></direction>"
                } else {
                    ""
                };
                let body = if silent && (41..=42).contains(&n) { rest } else { notes.as_str() };
                format!(r#"<measure number="{n}">{head}{marks}{body}</measure>"#)
            })
            .collect();
        format!(r#"<part id="{id}">{measures}</part>"#)
    };
    format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name>First</part-name></score-part><score-part id="P2"><part-name>Second</part-name></score-part></part-list>{}{}</score-partwise>"#,
        part("P1", false),
        part("P2", true)
    )
}

#[test]
fn a_part_is_saved_as_a_score_of_its_own_with_page_turns_and_nothing_is_replaced() {
    let dir = folder("part-score");
    std::fs::write(dir.join("duet.musicxml"), long_duet()).unwrap();
    let mut s = Session::start(&[&dir, &dir]);
    s.call("open_score", json!({"path": "duet.musicxml"}));

    // The page turns of a part are listed first; a score of two parts takes no breaks itself.
    let (turns, failed) = s.call("page_turns", json!({"part": 2}));
    assert!(!failed, "{turns}");
    let proposed = turns["pageTurns"].as_array().unwrap();
    assert!(
        proposed
            .iter()
            .any(|t| t["page"] == 1 && (41..=43).contains(&t["startsMeasure"].as_u64().unwrap())),
        "{turns}"
    );
    let (refused, failed) = s.call("page_turns", json!({"part": 2, "apply": true}));
    assert!(failed && refused.as_str().unwrap().contains("one part"), "{refused}");

    let (saved, failed) = s.call("save_part_score", json!({"part": 2, "path": "second.musicxml", "page_turns": true}));
    assert!(!failed, "{saved}");
    assert!(!saved["pageTurns"].as_array().unwrap().is_empty());
    assert!(
        s.call("save_part_score", json!({"part": 2, "path": "second.musicxml"})).1,
        "a file that is there is not replaced"
    );
    assert!(
        s.call("save_part_score", json!({"part": 3, "path": "third.musicxml"})).1,
        "no such part"
    );
    assert!(
        s.call("save_part_score", json!({"part": 1, "path": "../outside.musicxml"})).1,
        "only the write folder"
    );
    assert!(!dir.join("outside.musicxml").exists());

    // The copy is a score of one part with its own breaks, and the duet was not touched.
    let (info, failed) = s.call("open_score", json!({"path": "second.musicxml"}));
    assert!(!failed, "{info}");
    assert_eq!(info["parts"].as_array().unwrap().len(), 1);
    assert_eq!(info["parts"][0]["name"], "Second");
    // The breaks are there already, so there is nothing more to propose, and what is left is plain.
    let (again, _) = s.call("page_turns", json!({}));
    assert!(again["pageTurns"].as_array().unwrap().is_empty(), "{again}");
    assert_eq!(std::fs::read_to_string(dir.join("duet.musicxml")).unwrap(), long_duet());
}

#[test]
fn song_words_are_laid_under_the_notes_after_a_preview_and_one_undo_takes_them_back() {
    let dir = folder("lyrics");
    let mut s = Session::start(&[&dir, &dir]);
    let (info, failed) = s.call("new_score", json!({"instruments": [{"instrument": "voice"}], "measures": 1}));
    assert!(!failed, "{info}");
    for (n, step) in ["C", "D", "E", "F"].iter().enumerate() {
        let args = json!({"part": 1, "measure": 1, "note": n + 1, "step": step, "length": {"value": "quarter"}});
        assert!(!s.call("write_note", args).1);
    }
    let words = |extra: Value| {
        let mut a = json!({"part": 1, "measure": 1, "note": 1, "text": "вечірня зоря"});
        a.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        a
    };
    let (seen, failed) = s.call("distribute_lyrics", words(json!({"preview": true})));
    assert!(!failed, "{seen}");
    assert_eq!(seen["placed"].as_array().unwrap().len(), 4, "{seen}");
    assert_eq!(seen["surplusSyllables"].as_array().unwrap().len(), 1, "one syllable has no note");
    let (listed, _) = s.call("list_notes", json!({"part": 1, "fromMeasure": 1, "toMeasure": 1}));
    assert!(!listed.to_string().contains("ве"), "a preview writes nothing");

    let (done, failed) = s.call("distribute_lyrics", words(json!({})));
    assert!(!failed, "{done}");
    let (listed, _) = s.call("list_notes", json!({"part": 1, "fromMeasure": 1, "toMeasure": 1}));
    assert!(listed.to_string().contains("чір"), "{listed}");
    assert!(
        s.call("distribute_lyrics", words(json!({"text": "ля ля ля ля"}))).1,
        "old words are kept unless replace says so"
    );
    assert!(!s.call("undo", json!({})).1);
    let (listed, _) = s.call("list_notes", json!({"part": 1, "fromMeasure": 1, "toMeasure": 1}));
    assert!(!listed.to_string().contains("чір"), "{listed}");
}

#[test]
fn the_meter_of_music_is_changed_through_one_tool_with_a_dry_run_and_one_undo() {
    let dir = folder("meter-change");
    let mut s = Session::start(&[&dir, &dir]);
    let (info, failed) = s.call("new_score", json!({"instruments": [{"instrument": "voice"}], "measures": 4}));
    assert!(!failed, "{info}");
    assert!(
        !s.call(
            "write_note",
            json!({"part": 1, "measure": 1, "note": 1, "step": "C", "length": {"value": "whole"}})
        )
        .1
    );

    let rebar = json!({"mode": "rebar", "beats": 2, "beatType": 4});
    let (dry, failed) = s.call("change_meter", json!({"mode": "rebar", "beats": 2, "beatType": 4, "dryRun": true}));
    assert!(!failed, "{dry}");
    assert_eq!((dry["measuresBefore"].as_u64(), dry["measuresAfter"].as_u64()), (Some(4), Some(8)));
    let (done, failed) = s.call("change_meter", rebar);
    assert!(!failed, "{done}");
    for key in ["measuresBefore", "measuresAfter", "toMeasure", "lastMeasureShort"] {
        assert_eq!(dry[key], done[key], "{key}: a dry run says what the change does");
    }
    assert!(s.call("undo", json!({})).0["done"] == true);
    assert_eq!(s.call("score_info", json!({})).0["parts"][0]["measures"], 4);

    // Without a mode, or with music left over and no word on it, it is refused and nothing changes.
    assert!(s.call("change_meter", json!({"beats": 3, "beatType": 4})).1);
    let (left, failed) = s.call("change_meter", json!({"mode": "rebar", "beats": 3, "beatType": 4}));
    assert!(failed && left.to_string().contains("left"), "{left}");
    assert!(
        !s.call(
            "change_meter",
            json!({"mode": "rebar", "beats": 3, "beatType": 4, "remainder": "pad"})
        )
        .1
    );
}
