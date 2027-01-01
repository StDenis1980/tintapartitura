//! `tintapartitura [SCORE]` opens the window; `tintapartitura SCORE --pdf OUT.pdf` writes a PDF
//! without one; `tintapartitura SCORE --print [PRINTER]` prints it.
//! `tintapartitura SCORE --change PART:MEASURE:NOTE:WHAT … --save OUT` changes notes. The three
//! places count from 1, a rest counted as a note. `WHAT` is `step:N`, `half:N` or `octave:N` (how
//! far up, negative down), `write:A`…`write:G`, `length:1|2|4|8|16|32` with `.` for a dot, or
//! `chord:A`…`chord:G`, `tie`, `slur`, `unslur`, `mark:…`, `rest`, `triplet`, `delete`,
//! `lyric:SYLLABLE`, `chordsym:NAME`, `dynamic:pp`…`dynamic:ff` or `dynamic:none`, `key:SHARPS` or `meter:3/4` from that measure on. `--add-measures N` and `--remove-measures N` change the length at the end.
//! `tintapartitura --new OUT [--instrument ID]… [--title T] [--composer C] [--key SHARPS]
//! [--time 3/4] [--measures N]` writes an empty score; flats are a negative key.
//! `--export-settings FILE` and `--import-settings FILE` move the settings to another computer.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "macos")]
mod apple_events;
mod arrange_window;
mod bar;
mod check_window;
mod meter_dialog;
mod new_score;
mod panels;
mod shortcuts;
mod theme;
mod tinta_consent_card;
mod tinta_feedback;
mod tinta_feedback_send;
mod tinta_report;
mod update_window;
mod whats_new;
mod window;
mod words;

use std::path::PathBuf;
use std::process::ExitCode;

use craft_i18n::Lang;
use craft_notation::{INSTRUMENTS, LineKind, NewScore, NoteRef, NoteValue, PitchChange, Step};
use tintapartitura::{Document, Error, Fonts, MeterArgs, Way, describe_plan, settings, staff_names};

fn export(score: &std::path::Path, out: &std::path::Path, part: Option<usize>) -> Result<(), Error> {
    let document = Document::open(score)?;
    std::fs::write(out, document.pdf(&Fonts::load()?, part)?)?;
    for skipped in &document.skipped {
        eprintln!("not shown: {skipped}");
    }
    Ok(())
}

/// One part as a score of its own, in a new file: what the page turns would be is said, and
/// a file that is there is never replaced.
fn part_score(score: &std::path::Path, part: &str, out: &std::path::Path, turns: bool) -> Result<(), String> {
    use std::io::Write;
    let part = part
        .parse::<usize>()
        .ok()
        .and_then(|p| p.checked_sub(1))
        .ok_or("the part counts from 1")?;
    let document = Document::open(score).map_err(|e| e.to_string())?;
    let (bytes, found) = document.part_score(part, turns).map_err(|e| e.to_string())?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out)
        .map_err(|e| format!("{}: {e}", out.display()))?;
    file.write_all(&bytes).map_err(|e| e.to_string())?;
    for turn in &found.proposed {
        eprintln!(
            "page {} ends before measure {} ({:.0} quarter notes to turn)",
            turn.page,
            turn.measure + 1,
            turn.quarters
        );
    }
    for page in &found.unsolved {
        eprintln!("page {page}: no rest to turn on was found");
    }
    Ok(())
}

fn print(score: &std::path::Path, printer: Option<String>) -> Result<(), Error> {
    Document::open(score)?.print(&Fonts::load()?, printer, 1, None)
}

enum Change {
    Slur,
    Unslur,
    Text(String),
    Tempo(String),
    Transpose(i8),
    TransposePart(i8),
    /// Into a key: its name, the way, the measures (from 0) and whether the part alone.
    TransposeKey(String, Way, Option<(usize, usize)>, bool),
    Title(String),
    /// A place in `PAPERS`.
    Paper(usize),
    /// The staff height in millimetres.
    Staff(f32),
    Composer(String),
    Pickup(u8),
    Clef(usize),
    InsertMeasure,
    DeleteMeasure,
    Paste(usize, usize),
    Hairpin(bool),
    /// The line and, if it goes further than its measure, the last one, counted from 0.
    Line(LineKind, Option<usize>),
    Repeat(bool),
    /// Whether it is a page break.
    Break(bool),
    DoubleBar,
    /// Whether it is a coda.
    Sign(bool),
    /// Which ending, and the last measure it covers, counted from 0.
    Ending(u8, Option<usize>),
    Rehearsal(String),
    Mark(String),
    Key(i8),
    Meter(u8, u8),
    Dynamic(Option<String>),
    Pitch(PitchChange),
    Write(Step),
    Length(NoteValue, u8),
    Delete,
    Chord(Step),
    Lyric(String),
    ChordSymbol(String),
    Tie,
    Rest,
    Tuplet(u32),
    Grace,
    SecondVoice,
}

fn line_kind(name: &str) -> Option<LineKind> {
    match name {
        "8va" => Some(LineKind::OctaveUp),
        "8vb" => Some(LineKind::OctaveDown),
        "pedal" => Some(LineKind::Pedal),
        _ => None,
    }
}

fn letter(text: &str) -> Option<Step> {
    Some(match text {
        "C" => Step::C,
        "D" => Step::D,
        "E" => Step::E,
        "F" => Step::F,
        "G" => Step::G,
        "A" => Step::A,
        "B" => Step::B,
        _ => return None,
    })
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
    } else if kind == "tie" {
        Change::Tie
    } else if kind == "rest" {
        Change::Rest
    } else if kind == "triplet" {
        Change::Tuplet(3)
    } else if kind == "tuplet" {
        Change::Tuplet(fields.next()?.parse().ok()?)
    } else if kind == "grace" {
        Change::Grace
    } else if kind == "second-voice" {
        Change::SecondVoice
    } else if kind == "slur" {
        Change::Slur
    } else if kind == "crescendo" || kind == "diminuendo" {
        Change::Hairpin(kind == "crescendo")
    } else if let Some(line) = line_kind(kind) {
        let last = match fields.next() {
            Some(last) => Some(last.parse::<usize>().ok()?.checked_sub(1)?),
            None => None,
        };
        Change::Line(line, last)
    } else if kind == "repeat" {
        Change::Repeat(fields.next()? == "start")
    } else if kind == "break" {
        Change::Break(match fields.next()? {
            "line" => false,
            "page" => true,
            _ => return None,
        })
    } else if kind == "double-bar" {
        Change::DoubleBar
    } else if kind == "segno" || kind == "coda" {
        Change::Sign(kind == "coda")
    } else if kind == "paste" {
        // The measures to copy here, in the same part, counted from 1: one, or first-last.
        let text = fields.next()?;
        let (first, last) = text.split_once('-').unwrap_or((text, text));
        let number = |n: &str| n.parse::<usize>().ok()?.checked_sub(1);
        Change::Paste(number(first)?, number(last)?)
    } else if kind == "insert-measure" {
        Change::InsertMeasure
    } else if kind == "delete-measure" {
        Change::DeleteMeasure
    } else if kind == "unslur" {
        Change::Unslur
    } else if kind == "mark" {
        Change::Mark(fields.next()?.to_string())
    } else {
        let value = fields.next()?;
        let by = || value.parse::<i8>().ok();
        match kind {
            "step" => Change::Pitch(PitchChange::Step(by()?)),
            "half" => Change::Pitch(PitchChange::Semitone(by()?)),
            "octave" => Change::Pitch(PitchChange::Octave(by()?)),
            "write" => Change::Write(letter(value)?),
            "key" => Change::Key(by()?),
            "meter" => {
                let (beats, unit) = value.split_once('/')?;
                Change::Meter(beats.parse().ok()?, unit.parse().ok()?)
            }
            "dynamic" => Change::Dynamic((value != "none").then(|| value.to_owned())),
            "chord" => Change::Chord(letter(value)?),
            // An empty value takes the words away.
            "lyric" => Change::Lyric(value.to_owned()),
            "chordsym" => Change::ChordSymbol(value.to_owned()),
            "text" => Change::Text(value.to_owned()),
            "rehearsal" => Change::Rehearsal(value.to_owned()),
            "ending" => match value.split_once('-') {
                Some((number, last)) => Change::Ending(number.parse().ok()?, Some(last.parse::<usize>().ok()?.checked_sub(1)?)),
                None => Change::Ending(value.parse().ok()?, None),
            },
            "tempo" => Change::Tempo(value.to_owned()),
            "transpose" => Change::Transpose(value.parse().ok()?),
            "transpose-part" => Change::TransposePart(value.parse().ok()?),
            "transpose-key" | "transpose-key-part" => {
                // KEY[:up|down|near][:FIRST-LAST]
                let (mut way, mut measures) = (Way::Nearest, None);
                for field in fields.by_ref() {
                    match field {
                        "up" => way = Way::Up,
                        "down" => way = Way::Down,
                        "near" => way = Way::Nearest,
                        range => {
                            let (first, last) = range.split_once('-').unwrap_or((range, range));
                            let number = |n: &str| n.parse::<usize>().ok()?.checked_sub(1);
                            measures = Some((number(first)?, number(last)?));
                        }
                    }
                }
                Change::TransposeKey(value.to_owned(), way, measures, kind == "transpose-key-part")
            }
            "title" => Change::Title(value.to_owned()),
            "paper" => Change::Paper(tintapartitura::PAPERS.iter().position(|p| p.0 == value)?),
            "staff-size" => Change::Staff(value.parse().ok()?),
            "composer" => Change::Composer(value.to_owned()),
            "pickup" => Change::Pickup(value.parse().ok()?),
            "clef" => Change::Clef(["treble", "bass", "alto", "tenor"].iter().position(|c| *c == value)?),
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

/// `--new OUT` with the options that follow it.
fn new_score(out: &std::path::Path, args: &[PathBuf]) -> Result<(), String> {
    let (mut instruments, mut title, mut composer) = (Vec::new(), String::new(), String::new());
    let (mut fifths, mut meter, mut measures) = (0, (4, 4), 16);
    for pair in args.chunks(2) {
        let bad = || {
            format!(
                "cannot use {}",
                pair.iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>().join(" ")
            )
        };
        let [flag, value] = pair else { return Err(bad()) };
        let value = value.to_str().ok_or_else(bad)?;
        match flag.to_str() {
            Some("--instrument") => {
                let found = INSTRUMENTS.iter().find(|i| i.id == value);
                let known = || INSTRUMENTS.iter().map(|i| i.id).collect::<Vec<_>>().join(", ");
                instruments.push(found.ok_or_else(|| format!("no instrument {value}; there are: {}", known()))?);
            }
            Some("--title") => value.clone_into(&mut title),
            Some("--composer") => value.clone_into(&mut composer),
            Some("--key") => fifths = value.parse().map_err(|_| bad())?,
            Some("--time") => {
                let (beats, unit) = value.split_once('/').ok_or_else(bad)?;
                meter = (beats.parse().map_err(|_| bad())?, unit.parse().map_err(|_| bad())?);
            }
            Some("--measures") => measures = value.parse().map_err(|_| bad())?,
            _ => return Err(bad()),
        }
    }
    if instruments.is_empty() {
        instruments.extend(INSTRUMENTS.first());
    }
    let names = staff_names(Lang::EN, &instruments);
    let xml = craft_notation::new_score(&NewScore {
        title: &title,
        composer: &composer,
        parts: instruments.into_iter().zip(names).collect(),
        fifths,
        beats: meter.0,
        beat_type: meter.1,
        measures,
    })
    .ok_or("a score of this key, meter or size cannot be written")?;
    Document::new_score(xml).and_then(|mut d| d.save(out)).map_err(|e| e.to_string())
}

/// `--change …` pairs followed by `--save OUT`.
fn edit(score: &std::path::Path, args: &[PathBuf]) -> Result<(), String> {
    let usage = "usage: tintapartitura SCORE --change PART:MEASURE:NOTE:WHAT … --save OUT";
    let mut document = Document::open(score).map_err(|e| e.to_string())?;
    let (pairs, rest) = args.as_chunks::<2>();
    let mut out = None;
    let mut dry_run = false;
    for [flag, value] in pairs {
        match flag.to_str() {
            Some("--change") => {
                let (note, change) = value.to_str().and_then(parse_change).ok_or(usage)?;
                match change {
                    Change::Pitch(change) => document.change_pitch(note, change),
                    Change::Write(step) => document.write(note, step, None),
                    Change::Length(length, dots) => document.set_length(note, length, dots),
                    Change::Delete => document.delete(note),
                    Change::Chord(step) => document.add_to_chord(note, step).map(|_| ()),
                    Change::Tie => document.tie(note).map(|_| ()),
                    Change::Lyric(text) => document.set_lyric(note, &text),
                    Change::ChordSymbol(text) => document.set_chord_symbol(note, &text),
                    Change::Text(text) => document.set_text_above(note, &text),
                    Change::Tempo(text) => document.set_tempo(note, &text),
                    Change::Transpose(semitones) => document.transpose(semitones, None),
                    Change::TransposePart(semitones) => document.transpose(semitones, Some(note.part)),
                    Change::TransposeKey(key, way, measures, part_only) => {
                        let part = part_only.then_some(note.part);
                        let what = document
                            .move_to_key(&key, way, part, measures)
                            .ok_or_else(|| format!("{key} is not a key"))?;
                        // What the move leaves outside the range of an instrument is said, not stopped.
                        for issue in document
                            .transposition_warnings(Lang::EN, &Default::default(), &what)
                            .map_err(|e| e.to_string())?
                        {
                            eprintln!("warning: {}", issue.text);
                        }
                        document.transpose_by(&what)
                    }
                    Change::Title(text) => document.set_title(&text),
                    Change::Paper(paper) => document.set_page(Some(paper), None),
                    Change::Staff(mm) => document.set_page(None, Some(mm)),
                    Change::Composer(text) => document.set_composer(&text),
                    Change::Pickup(beats) => document.set_pickup(beats),
                    Change::Clef(clef) => document.set_clef(note, clef),
                    Change::InsertMeasure => document.insert_measure(note.measure),
                    Change::DeleteMeasure => document.delete_measure(note.measure),
                    Change::Rest => document.write_rest(note, None),
                    Change::Tuplet(actual) => document.tuplet(note, actual),
                    Change::Grace => document.toggle_grace(note).map(|_| ()),
                    Change::SecondVoice => document.toggle_voice(note).map(|_| ()),
                    Change::Slur => document.slur(note),
                    Change::Unslur => document.unslur(note),
                    Change::Paste(first, last) => document
                        .copy_measures(note.part, first, last)
                        .and_then(|clip| document.paste_measures(note.part, note.measure, &clip)),
                    Change::Hairpin(crescendo) => document.toggle_hairpin(note, crescendo),
                    Change::Line(line, last) => document.toggle_line(note, last.unwrap_or(note.measure), line),
                    Change::Repeat(forward) => document.toggle_repeat(note.measure, forward),
                    Change::Break(page) => document.toggle_break(note.measure, page),
                    Change::DoubleBar => document.toggle_double_bar(note.measure),
                    Change::Sign(coda) => document.toggle_sign(note.measure, coda),
                    Change::Mark(mark) => document.toggle_mark(note, &mark),
                    Change::Ending(number, last) => document.toggle_ending(note.measure, last.unwrap_or(note.measure), number),
                    Change::Rehearsal(text) => document.set_rehearsal(note.measure, &text),
                    Change::Key(fifths) => document.set_key(note, fifths),
                    Change::Meter(beats, unit) => document.set_meter(note.measure, beats, unit),
                    Change::Dynamic(mark) => document.set_dynamic(note, mark.as_deref()),
                }
                .map_err(|e| format!("{}: {e}", value.display()))?;
            }
            Some(flag @ ("--add-measures" | "--remove-measures")) => {
                let count: u32 = value.to_str().and_then(|v| v.parse().ok()).ok_or(usage)?;
                for _ in 0..count {
                    let done = if flag == "--add-measures" {
                        document.append_measure()
                    } else {
                        document.remove_last_measure()
                    };
                    done.map_err(|e| e.to_string())?;
                }
            }
            Some("--change-meter") => {
                let usage = "--change-meter takes mode=signature|rebar|scale,meter=3/4[,ratio=2/1,range=1-47,inner=,remainder=,tempo=,confirm=,dry-run=yes]";
                let args = MeterArgs::parse(value.to_str().ok_or(usage)?)?;
                let change = args.build()?;
                let dry = args.dry_run.unwrap_or(false);
                let plan = if dry {
                    document.preview_meter_change(&change)
                } else {
                    document.change_meter(&change)
                };
                let plan = plan.map_err(|e| format!("{}: {e}", value.display()))?;
                println!("{}{}", if dry { "dry run: " } else { "" }, describe_plan(&plan));
                dry_run |= dry;
            }
            Some("--save") => out = Some(value),
            _ => return Err(usage.into()),
        }
    }
    if dry_run && out.is_none() && rest.is_empty() {
        return Ok(());
    }
    let out = out.filter(|_| rest.is_empty()).ok_or(usage)?;
    document.save(out).map_err(|e| e.to_string())
}

fn export_settings(out: &std::path::Path) -> Result<(), String> {
    let text = settings::export(&settings::open().0)?;
    std::fs::write(out, text).map_err(|e| e.to_string())
}

const USAGE: &str = "usage:
  tintapartitura [SCORE]
  tintapartitura SCORE --pdf OUT.pdf [--part N | --concert]
  tintapartitura SCORE --part-score PART OUT.musicxml [--page-turns]
  tintapartitura SCORE --print [PRINTER]
  tintapartitura SCORE --change PART:MEASURE:NOTE:WHAT ... --save OUT
  tintapartitura SCORE --change-meter mode=scale,meter=3/4,ratio=2/1[,range=1-47][,dry-run=yes] ... [--save OUT]
  tintapartitura SCORE --add-measures N | --remove-measures N ... --save OUT
  tintapartitura --new OUT [--instrument ID]... [--title T] [--composer C] [--key SHARPS] [--time 3/4] [--measures N]
  tintapartitura --export-settings FILE | --import-settings FILE
  tintapartitura --help | --version

--part-score writes one part as a score of its own, with the tempo and rehearsal marks of the score and, with --page-turns, page breaks
that let its player turn on a rest; the score is not changed and a file that is there is not replaced.
PART, MEASURE and NOTE count from 1. WHAT is step:N, half:N, octave:N, write:A..G, chord:A..G,
length:1|2|4|8|16|32 (add . for a dot), tie, slur, unslur, crescendo, diminuendo, 8va[:LASTMEASURE], 8vb[:LASTMEASURE], pedal[:LASTMEASURE], repeat:start|end, break:line|page, double-bar, segno, coda, ending:1|2[-LAST], rehearsal:LETTER, paste:FIRST[-LAST], text:WORDS, tempo:MARK, insert-measure, delete-measure, transpose:SEMITONES, transpose-part:SEMITONES (the part named by PART), transpose-key:KEY[:up|down|near][:FIRST[-LAST]] such as transpose-key:Bb:up:5-12 (notes outside an instrument's range are listed; transpose-key-part moves the part named by PART alone), title:TEXT, paper:a4|a4-landscape|letter|letter-landscape|a3|b4, staff-size:MM, composer:NAME, pickup:BEATS, clef:treble|bass|alto|tenor, mark:staccato|accent|tenuto|strong-accent|fermata|breath-mark|trill-mark|turn|inverted-turn|mordent|inverted-mordent|up-bow|down-bow, rest, triplet, tuplet:3|5|6, grace, second-voice, delete,
dynamic:pp..ff or dynamic:none, key:SHARPS or meter:3/4,
lyric:SYLLABLE (end it with - if the word goes on), chordsym:NAME such as F#m7 or Bb/D.
An empty lyric: or chordsym: removes it.

--change-meter changes the meter of music that is written already. mode=signature changes only
the sign; rebar counts the music again into measures of the new meter; scale makes the notes
longer or shorter by ratio=2/1, 4/1, 1/2 or 1/4 first. range=FROM-TO counts measures from 1
(the whole score by default). inner=ask|single|until-next says what to do with signs of meter
inside the range, remainder=block|pad|short what to do with music left after the last whole
measure, tempo=keep|no whether tempo marks follow (scale), confirm=yes to go on when some
measures do not fill the new meter (signature). dry-run=yes only says what would happen.";

/// A closed output, as with `--help | head -1`, is not an error.
fn say(text: &str) -> Result<(), String> {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{text}");
    Ok(())
}

/// The whole score as PDF with the transposing instruments at concert pitch.
fn export_concert(score: &std::path::Path, out: &std::path::Path) -> Result<(), tintapartitura::Error> {
    let mut document = Document::open(score)?;
    if !document.set_concert(true)? {
        eprintln!("no instrument of this score transposes: written as it is");
    }
    let fonts = Fonts::load()?;
    std::fs::write(out, document.pdf(&fonts, None)?)?;
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let result = match args.as_slice() {
        [score, flag, out] if flag.as_os_str() == "--pdf" => export(score, out, None).map_err(|e| e.to_string()),
        [score, flag, out, only, part] if flag.as_os_str() == "--pdf" && only.as_os_str() == "--part" => {
            match part.to_str().and_then(|p| p.parse::<usize>().ok()).and_then(|p| p.checked_sub(1)) {
                Some(part) => export(score, out, Some(part)).map_err(|e| e.to_string()),
                None => Err("--part counts from 1".to_owned()),
            }
        }
        [score, flag, out, concert] if flag.as_os_str() == "--pdf" && concert.as_os_str() == "--concert" => {
            export_concert(score, out).map_err(|e| e.to_string())
        }
        [score, flag, part, out, rest @ ..] if flag.as_os_str() == "--part-score" => {
            let turns = rest.iter().any(|r| r.as_os_str() == "--page-turns");
            match (part.to_str(), rest.len() <= usize::from(turns)) {
                (Some(part), true) => part_score(score, part, out, turns),
                _ => Err(USAGE.into()),
            }
        }
        [score, flag] if flag.as_os_str() == "--print" => print(score, None).map_err(|e| e.to_string()),
        [score, flag, printer] if flag.as_os_str() == "--print" => {
            print(score, Some(printer.to_string_lossy().into_owned())).map_err(|e| e.to_string())
        }
        [flag, out] if flag.as_os_str() == "--export-settings" => export_settings(out),
        [flag, file] if flag.as_os_str() == "--import-settings" => settings::import(&mut settings::open().0, file),
        [flag, out, rest @ ..] if flag.as_os_str() == "--new" => new_score(out, rest),
        [score, rest @ ..]
            if rest
                .first()
                .and_then(|f| f.to_str())
                .is_some_and(|f| ["--change", "--change-meter", "--add-measures", "--remove-measures", "--save"].contains(&f)) =>
        {
            edit(score, rest)
        }
        [] => window::run(None),
        [flag] if flag.as_os_str() == "--help" || flag.as_os_str() == "-h" => say(USAGE),
        [flag] if flag.as_os_str() == "--version" || flag.as_os_str() == "-V" => say(concat!("tintapartitura ", env!("CARGO_PKG_VERSION"))),
        // A mistyped option must not open a window that waits for someone.
        [flag, ..] if flag.to_str().is_some_and(|f| f.starts_with('-')) => Err(USAGE.into()),
        [score] => window::run(Some(score.clone())),
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
