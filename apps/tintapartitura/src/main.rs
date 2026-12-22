//! `tintapartitura [SCORE]` opens the window; `tintapartitura SCORE --pdf OUT.pdf` writes a PDF
//! without one; `tintapartitura SCORE --print [PRINTER]` prints it.
//! `tintapartitura SCORE --change PART:MEASURE:NOTE:WHAT … --save OUT` changes notes. The three
//! places count from 1, a rest counted as a note. `WHAT` is `step:N`, `half:N` or `octave:N` (how
//! far up, negative down), `write:A`…`write:G`, `length:1|2|4|8|16|32` with `.` for a dot, or
//! `delete`.
//! `--export-settings FILE` and `--import-settings FILE` move the settings to another computer.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod shortcuts;
mod window;

use std::path::PathBuf;
use std::process::ExitCode;

use craft_notation::{NoteRef, NoteValue, PitchChange, Step};
use tintapartitura::{Document, Error, Fonts, settings};

fn export(score: &std::path::Path, out: &std::path::Path) -> Result<(), Error> {
    let document = Document::open(score)?;
    std::fs::write(out, document.pdf(&Fonts::load()?)?)?;
    for skipped in &document.skipped {
        eprintln!("not shown: {skipped}");
    }
    Ok(())
}

fn print(score: &std::path::Path, printer: Option<String>) -> Result<(), Error> {
    Document::open(score)?.print(&Fonts::load()?, printer, 1)
}

enum Change {
    Pitch(PitchChange),
    Write(Step),
    Length(NoteValue, u8),
    Delete,
}

fn parse_change(text: &str) -> Option<(NoteRef, Change)> {
    let mut fields = text.split(':');
    let mut place = || fields.next()?.parse::<usize>().ok()?.checked_sub(1);
    let note = NoteRef {
        part: place()?,
        measure: place()?,
        note: place()?,
    };
    let kind = fields.next()?;
    let change = if kind == "delete" {
        Change::Delete
    } else {
        let value = fields.next()?;
        let by = || value.parse::<i8>().ok();
        match kind {
            "step" => Change::Pitch(PitchChange::Step(by()?)),
            "half" => Change::Pitch(PitchChange::Semitone(by()?)),
            "octave" => Change::Pitch(PitchChange::Octave(by()?)),
            "write" => Change::Write(match value {
                "C" => Step::C,
                "D" => Step::D,
                "E" => Step::E,
                "F" => Step::F,
                "G" => Step::G,
                "A" => Step::A,
                "B" => Step::B,
                _ => return None,
            }),
            "length" => {
                let plain = value.trim_end_matches('.');
                let length = match plain {
                    "1" => NoteValue::Whole,
                    "2" => NoteValue::Half,
                    "4" => NoteValue::Quarter,
                    "8" => NoteValue::Eighth,
                    "16" => NoteValue::N16,
                    "32" => NoteValue::N32,
                    _ => return None,
                };
                Change::Length(length, u8::try_from(value.len() - plain.len()).ok()?)
            }
            _ => return None,
        }
    };
    fields.next().is_none().then_some((note, change))
}

/// `--change …` pairs followed by `--save OUT`.
fn edit(score: &std::path::Path, args: &[PathBuf]) -> Result<(), String> {
    let usage = "usage: tintapartitura SCORE --change PART:MEASURE:NOTE:WHAT … --save OUT";
    let mut document = Document::open(score).map_err(|e| e.to_string())?;
    let mut pairs = args.chunks_exact(2);
    let mut out = None;
    for pair in &mut pairs {
        let [flag, value] = pair else { return Err(usage.into()) };
        match flag.to_str() {
            Some("--change") => {
                let (note, change) = value.to_str().and_then(parse_change).ok_or(usage)?;
                match change {
                    Change::Pitch(change) => document.change_pitch(note, change),
                    Change::Write(step) => document.write(note, step, None),
                    Change::Length(length, dots) => document.set_length(note, length, dots),
                    Change::Delete => document.delete(note),
                }
                .map_err(|e| format!("{}: {e}", value.display()))?;
            }
            Some("--save") => out = Some(value),
            _ => return Err(usage.into()),
        }
    }
    let out = out.filter(|_| pairs.remainder().is_empty()).ok_or(usage)?;
    document.save(out).map_err(|e| e.to_string())
}

fn export_settings(out: &std::path::Path) -> Result<(), String> {
    let text = settings::open().0.export_bundle(&[]).map_err(|e| e.to_string())?;
    std::fs::write(out, text).map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let result = match args.as_slice() {
        [score, flag, out] if flag.as_os_str() == "--pdf" => export(score, out).map_err(|e| e.to_string()),
        [score, flag] if flag.as_os_str() == "--print" => print(score, None).map_err(|e| e.to_string()),
        [score, flag, printer] if flag.as_os_str() == "--print" => {
            print(score, Some(printer.to_string_lossy().into_owned())).map_err(|e| e.to_string())
        }
        [flag, out] if flag.as_os_str() == "--export-settings" => export_settings(out),
        [flag, file] if flag.as_os_str() == "--import-settings" => settings::import(&mut settings::open().0, file),
        [score, rest @ ..]
            if rest
                .first()
                .is_some_and(|f| f.as_os_str() == "--change" || f.as_os_str() == "--save") =>
        {
            edit(score, rest)
        }
        [] => window::run(None),
        [score] => window::run(Some(score.clone())),
        _ => Err("usage: tintapartitura [SCORE [--pdf OUT.pdf | --print [PRINTER]]]".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
