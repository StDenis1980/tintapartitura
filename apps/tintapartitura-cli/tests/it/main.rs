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
