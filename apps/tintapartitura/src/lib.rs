//! What the program does without a window: open a score, draw a page, write a PDF.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use craft_engrave::{Options, Page, PdfFonts, SvgOptions};
pub use craft_engrave::{PageTurn, PageTurns};
use craft_i18n::Lang;
use craft_notation::CLEFS;
use craft_notation::{
    ChangeKind, Clip, DirectionKind, EditError, Editor, Finding, Instrument, LineKind, NoteRef, NoteValue, Phrase, Pitch, PitchChange,
    Step, usual_range,
};
pub use craft_notation::{Language, LyricsPlan, Move, Transposition, Way};
use resvg::{tiny_skia, usvg};

pub mod keys;
mod meter;
pub mod recovery;
pub mod settings;
pub mod templates;
pub mod text;
pub mod tinta_updates;

pub use meter::{MeterArgs, describe_plan};

pub const MUSIC_FONT: &[u8] = include_bytes!(env!("TINTAPARTITURA_MUSIC_FONT"));
const MUSIC_FAMILY: &str = "Bravura";
/// Larger files are refused before they are read.
const MAX_FILE: u64 = 64 << 20;
/// The longest side of a drawn page, so that a high zoom cannot exhaust memory.
const MAX_SIDE: f32 = 8192.0;
/// Text faces looked for on the system, in order of preference.
const TEXT_FAMILIES: [&str; 5] = ["Times New Roman", "Liberation Serif", "Times", "DejaVu Serif", "Noto Serif"];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not read or write the file: {0}")]
    File(#[from] std::io::Error),
    #[error("the file is too large")]
    TooLarge,
    #[error("this is not a score the program can read: {0}")]
    Import(#[from] craft_notation::Error),
    #[error("the score could not be laid out: {0}")]
    Layout(#[from] craft_engrave::Error),
    #[error("no text font was found on this computer")]
    NoTextFont,
    #[error(transparent)]
    Pdf(#[from] craft_engrave::PdfError),
    #[error("the page could not be drawn")]
    Draw,
    #[error(transparent)]
    Print(#[from] craft_print::Error),
    #[error(transparent)]
    Edit(#[from] craft_notation::EditError),
    #[error(transparent)]
    Meter(#[from] craft_notation::MeterError),
}

/// The fonts pages are drawn with: the music font that ships with the program and a serif face
/// of the system, which is never shipped.
#[derive(Clone)]
pub struct Fonts {
    database: Arc<usvg::fontdb::Database>,
    /// Regular first, then bold and italic where the system has them.
    text: Vec<Vec<u8>>,
}

impl Fonts {
    pub fn load() -> Result<Self, Error> {
        let mut database = usvg::fontdb::Database::new();
        database.load_system_fonts();
        let (family, text) = text_faces(&database).ok_or(Error::NoTextFont)?;
        database.load_font_data(MUSIC_FONT.to_vec());
        database.set_serif_family(family);
        Ok(Self {
            database: Arc::new(database),
            text,
        })
    }
}

/// Music signs are private-use characters, which some system fonts use for drawings of their
/// own; take them from the music font, or a chord name with a sharp is set in such a font.
fn music_first() -> usvg::FontResolver<'static> {
    use usvg::fontdb::{Family, Query};
    let usual = usvg::FontResolver::default_fallback_selector();
    usvg::FontResolver {
        select_font: usvg::FontResolver::default_font_selector(),
        select_fallback: Box::new(move |character, used, database| {
            let query = Query {
                families: &[Family::Name(MUSIC_FAMILY)],
                ..Query::default()
            };
            let music = ('\u{E000}'..='\u{F8FF}')
                .contains(&character)
                .then(|| database.query(&query))
                .flatten()
                .filter(|id| !used.contains(id));
            music.or_else(|| usual(character, used, database))
        }),
    }
}

fn text_faces(database: &usvg::fontdb::Database) -> Option<(String, Vec<Vec<u8>>)> {
    use usvg::fontdb::{Family, Query, Style, Weight};
    TEXT_FAMILIES.iter().find_map(|name| {
        let mut seen = Vec::new();
        let mut faces = Vec::new();
        for (weight, style) in [
            (Weight::NORMAL, Style::Normal),
            (Weight::BOLD, Style::Normal),
            (Weight::NORMAL, Style::Italic),
        ] {
            let query = Query {
                families: &[Family::Name(name)],
                weight,
                style,
                ..Query::default()
            };
            let Some(id) = database.query(&query) else {
                continue;
            };
            if !seen.contains(&id) {
                seen.push(id);
                faces.extend(database.with_face_data(id, |data, _| data.to_vec()));
            }
        }
        (!faces.is_empty()).then(|| ((*name).to_owned(), faces))
    })
}

/// The score as it is to be shown: as written, or at concert pitch.
fn shown(editor: &Editor, concert: bool) -> Cow<'_, craft_notation::Score> {
    match concert.then(|| editor.concert()).flatten() {
        Some(sounding) => Cow::Owned(sounding),
        None => Cow::Borrowed(&editor.import().score),
    }
}

fn lay_out(editor: &Editor, concert: bool) -> Result<(Options, Vec<Page>), Error> {
    let score = &*shown(editor, concert);
    let options = Options::for_score(score);
    let pages = craft_engrave::engrave(score, &options)?;
    Ok((options, pages))
}

/// The papers a score can be laid out for: a name for the command line, the English name, and
/// width and height in millimetres.
pub const PAPERS: [(&str, &str, f32, f32); 6] = [
    ("a4", "A4", 210.0, 297.0),
    ("a4-landscape", "A4 landscape", 297.0, 210.0),
    ("letter", "Letter", 215.9, 279.4),
    ("letter-landscape", "Letter landscape", 279.4, 215.9),
    ("a3", "A3", 297.0, 420.0),
    ("b4", "B4", 250.0, 353.0),
];

/// The staff heights offered, in millimetres.
pub const STAFF_MM: std::ops::RangeInclusive<f32> = 4.0..=10.0;

/// The names of [`craft_notation::CLEFS`], in English.
pub const CLEF_NAMES: [&str; 4] = ["Treble clef", "Bass clef", "Alto clef", "Tenor clef"];

/// An error as the person reads it: why an edit was refused is said in `lang`.
pub fn describe(lang: Lang, error: &Error) -> String {
    let Error::Edit(edit) = error else { return error.to_string() };
    let text = match edit {
        EditError::Encoding => "only UTF-8 files can be edited",
        EditError::NoNote => "there is no such note",
        EditError::MeterNotes => "a tuplet, repeat or double bar stands where the new bar lines would go",
        EditError::NothingToSlur => "there is no note to slur to",
        EditError::CannotAddPart => "an instrument cannot be added to this score",
        EditError::OnlyPart => "a score keeps at least one instrument",
        EditError::Unpitched => "an unpitched note has no pitch to change",
        EditError::Tablature => "a tablature note would no longer match its string and fret",
        EditError::OutOfRange => "the note cannot go further that way",
        EditError::Rest => "there is a rest here, not a note",
        EditError::NoWords => "there are no words to put under the notes",
        EditError::LyricsInTheWay => "some of the notes already have words in this verse",
        EditError::FixedLength => "the length of a grace note or a tuplet note cannot be changed yet",
        EditError::NoRoom => "there is no room: only rests of the same voice can be taken, within the measure",
        EditError::Unwritable => "this length cannot be written here",
        EditError::CannotAdd => "a measure cannot be added to this score",
        EditError::NotEmpty => "only an empty last measure can be removed",
        EditError::NothingToTie => "a tie needs the same note or a rest right after this one",
        EditError::NothingToBeam => "only two eighths or shorter notes can share a beam",
        EditError::NoTriplet => "a triplet cannot be made of this note",
        EditError::TripletInUse => "a triplet with notes after its first one stays",
        EditError::UnknownChord => "that is not a chord symbol this program knows",
        EditError::ClipMeter => "what was copied has another time signature",
        EditError::ClipStaves => "what was copied has another number of staves",
        EditError::Transpose => "the score cannot be moved by that much",
        EditError::Pickup => "a pickup is made of an empty first measure, shorter than the meter",
        EditError::OnlyMeasure => "a score keeps at least one measure",
        EditError::RepeatMeasure => "a measure with a repeat or an ending cannot be removed",
        EditError::LineThere => "a line already runs here",
        EditError::RepeatBar => "a repeat already ends this measure",
        EditError::ClipTooLong => "there are not enough measures left for what was copied",
        EditError::ArrangeParts => "choose instruments with one staff each",
        EditError::PhraseSigns => "grace notes and tuplets are copied only with whole measures",
        EditError::ArrangeVoices(measure) => {
            let text = "measure {measure} has a second voice or staff: the parts cannot be rearranged there";
            return text::fill(lang, text, "measure", &measure.to_string());
        }
        EditError::ArrangeRhythm(measure) => {
            return text::fill(
                lang,
                "the parts have different rhythms in measure {measure}",
                "measure",
                &measure.to_string(),
            );
        }
        _ => return error.to_string(),
    };
    text::tr(lang, text).to_owned()
}

/// The name of each staff in `lang`; players of the same instrument are numbered.
pub fn staff_names(lang: Lang, parts: &[&'static Instrument]) -> Vec<String> {
    parts
        .iter()
        .enumerate()
        .map(|(i, instrument)| {
            let name = text::tr(lang, instrument.name);
            let same = |p: &&&Instrument| p.id == instrument.id;
            if parts.iter().filter(same).count() > 1 {
                format!("{name} {}", parts.iter().take(i).filter(same).count() + 1)
            } else {
                name.to_owned()
            }
        })
        .collect()
}

/// A page as RGBA pixels, row by row.
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// An opened score, laid out into pages.
pub struct Document {
    pub title: String,
    /// What the file holds that is not shown, in the importer's words.
    pub skipped: Vec<String>,
    options: Options,
    pages: Vec<Page>,
    /// The score on one line, while it is shown so; printing still uses the pages.
    strip: Option<(Options, Page)>,
    /// The line's drawing, read once for all its pieces and dropped when it is laid out again.
    line: OnceLock<usvg::Tree>,
    editor: Editor,
    /// The file that was opened, until a copy of it has been put aside.
    unbacked: Option<PathBuf>,
    /// A new score that no file holds yet.
    unsaved: bool,
    /// Goes up with every change, so a copy of unsaved work knows when to be redone.
    revision: u64,
    /// Whether the pages show the transposing instruments at concert pitch.
    concert: bool,
}

/// What a note is, for telling the user which one is selected.
pub struct NoteName {
    pub part: String,
    /// The measure's printed number.
    pub measure: String,
    /// Such as "C♯5"; empty for a rest or an unpitched note.
    pub pitch: String,
    pub rest: bool,
    /// The written length; a rest that fills its measure may have none.
    pub length: Option<(NoteValue, u8)>,
    /// One of a triplet or another group, whose length is not the plain one.
    pub tuplet: bool,
}

impl Document {
    pub fn open(path: &Path) -> Result<Self, Error> {
        if std::fs::metadata(path)?.len() > MAX_FILE {
            return Err(Error::TooLarge);
        }
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut document = Self::from_bytes(std::fs::read(path)?, name)?;
        document.unbacked = Some(path.to_owned());
        Ok(document)
    }

    pub fn from_bytes(bytes: Vec<u8>, title: String) -> Result<Self, Error> {
        if bytes.len() as u64 > MAX_FILE {
            return Err(Error::TooLarge);
        }
        let editor = Editor::open(bytes)?;
        let (options, pages) = lay_out(&editor, false)?;
        let skipped = editor
            .import()
            .skipped
            .iter()
            .map(|s| format!("{} ×{}", s.element, s.count))
            .collect();
        Ok(Self {
            title,
            skipped,
            options,
            pages,
            strip: None,
            line: OnceLock::new(),
            editor,
            unbacked: None,
            unsaved: false,
            revision: 0,
            concert: false,
        })
    }

    /// This score as a template: its players and page without the music or the names.
    pub fn template(&self) -> Result<Vec<u8>, Error> {
        Ok(self.editor.emptied(1, "", "")?)
    }

    /// A new score for the players of `template`, `measures` long.
    pub fn from_template(template: Vec<u8>, measures: u32, title: &str, composer: &str) -> Result<Self, Error> {
        let score = Editor::open(template)?.emptied(measures, title, composer)?;
        Self::new_score(String::from_utf8_lossy(&score).into_owned())
    }

    /// A score that was just set up, as written by [`craft_notation::new_score`].
    pub fn new_score(xml: String) -> Result<Self, Error> {
        let mut document = Self::from_bytes(xml.into_bytes(), String::new())?;
        document.title = document.editor.import().score.title.clone();
        document.unsaved = true;
        Ok(document)
    }

    /// Adds a part for `instrument` under the others, named in `lang`.
    pub fn add_instrument(&mut self, instrument: &'static Instrument, lang: Lang) -> Result<(), Error> {
        let name = text::tr(lang, instrument.name);
        let taken = self.parts();
        // A second player of an instrument is numbered.
        let numbered = (2..).map(|n| format!("{name} {n}"));
        let free = std::iter::once(name.to_owned())
            .chain(numbered)
            .find(|n| !taken.contains(n))
            .unwrap_or_else(|| name.to_owned());
        self.editor.add_part(instrument, &free)?;
        self.laid_out_again()
    }

    /// Takes a part out with its notes; the only one stays.
    pub fn remove_instrument(&mut self, part: usize) -> Result<(), Error> {
        self.editor.remove_part(part)?;
        self.laid_out_again()
    }

    /// Shows the score on one line, or on its pages.
    pub fn set_strip(&mut self, strip: bool) -> Result<(), Error> {
        self.strip = if strip { Some(self.laid_in_a_line()?) } else { None };
        self.line = OnceLock::new();
        Ok(())
    }

    pub fn is_strip(&self) -> bool {
        self.strip.is_some()
    }

    fn laid_in_a_line(&self) -> Result<(Options, Page), Error> {
        let (page, options) = craft_engrave::engrave_strip(&shown(&self.editor, self.concert), &self.options)?;
        Ok((options, page))
    }

    /// The width of one drawn piece of the line, in staff spaces: the line is drawn in
    /// pieces so that no picture is larger than a graphics card takes.
    const PIECE: f32 = 240.0;

    /// The piece of the line or the page that a place on the line or page is in, and the
    /// place within it.
    fn piece(&self, page: usize, x: f32) -> (usize, f32) {
        if self.strip.is_none() {
            return (page, x);
        }
        let piece = (x / Self::PIECE).floor().max(0.0);
        (piece as usize, x - piece * Self::PIECE)
    }

    /// Adds an empty measure at the end.
    pub fn append_measure(&mut self) -> Result<(), Error> {
        self.editor.append_measure()?;
        self.laid_out_again()
    }

    /// Removes the last measure, if it holds no notes.
    pub fn remove_last_measure(&mut self) -> Result<(), Error> {
        self.editor.remove_last_measure()?;
        self.laid_out_again()
    }

    pub fn change_pitch(&mut self, note: NoteRef, change: PitchChange) -> Result<(), Error> {
        self.editor.change_pitch(note, change)?;
        self.laid_out_again()
    }

    pub fn set_length(&mut self, note: NoteRef, value: NoteValue, dots: u8) -> Result<(), Error> {
        self.editor.set_length(note, value, dots)?;
        self.laid_out_again()
    }

    /// Writes a note of this letter over a note or a rest; see [`Editor::write`].
    pub fn write(&mut self, note: NoteRef, step: Step, length: Option<(NoteValue, u8)>) -> Result<(), Error> {
        self.editor.write(note, step, length)?;
        self.laid_out_again()
    }

    /// Writes the run from one note to the other once more, right after it, and says where
    /// the first and last of the copy are.
    pub fn repeat_notes(&mut self, a: NoteRef, b: NoteRef) -> Result<(NoteRef, NoteRef), Error> {
        let copy = self.editor.repeat_notes(a, b)?;
        self.laid_out_again()?;
        Ok(copy)
    }

    /// Adds the note this interval (2 to 8: a second to an octave) above the top of the chord,
    /// as the key has it, and says where it is. A rest has nothing to count from.
    pub fn add_interval(&mut self, note: NoteRef, interval: u8) -> Result<NoteRef, Error> {
        let top = self.top_of(note).ok_or(craft_notation::EditError::Rest)?;
        let letters = [Step::C, Step::D, Step::E, Step::F, Step::G, Step::A, Step::B];
        let from = letters.iter().position(|s| *s == top).unwrap_or(0);
        let step = letters[(from + usize::from(interval.clamp(2, 8)) - 1) % 7];
        self.add_to_chord(note, step)
    }

    /// The letter of the highest note of the chord at `note`.
    fn top_of(&self, note: NoteRef) -> Option<Step> {
        let measure = self.editor.import().score.parts.get(note.part)?.measures.get(note.measure)?;
        let mut before = 0;
        let chord = measure.events.iter().find(|e| {
            before += e.notes.len().max(1);
            before > note.note
        })?;
        chord
            .notes
            .iter()
            .filter_map(|n| n.pitch)
            .max_by_key(|p| (p.octave, p.step as u8))
            .map(|p| p.step)
    }

    /// The note or rest standing at this height over or under `(x, y)` on a page, if one of a
    /// staff is near enough.
    pub fn column_at(&self, page: usize, x: f32, y: f32) -> Option<NoteRef> {
        let unit = self.unit();
        let (mut x, y) = (x / unit, y / unit);
        let heads = match &self.strip {
            Some((_, line)) => {
                x += page as f32 * Self::PIECE;
                &line.heads
            }
            None => &self.pages.get(page)?.heads,
        };
        let near = heads.iter().filter(|h| (h.x - x).abs() <= 1.2 && (h.y - y).abs() <= 6.0);
        near.min_by(|a, b| (a.y - y).abs().total_cmp(&(b.y - y).abs())).map(|h| h.note)
    }

    /// Puts a note where the person pointed: `height` is how far above the head of `note`, in
    /// points of the page at zoom 1. A rest becomes a note there; a note gets one more in its
    /// chord. One step to take back. Says where the new note is.
    pub fn write_at_height(&mut self, note: NoteRef, height: f32) -> Result<NoteRef, Error> {
        let name = self.name_of(note).ok_or(craft_notation::EditError::NoNote)?;
        let target = self.place_of(note).ok_or(craft_notation::EditError::NoNote)?.2 - height;
        let added = if name.rest {
            self.editor.write(note, Step::C, None)?;
            note
        } else {
            self.editor.add_to_chord(note, Step::C)?
        };
        self.laid_out_again()?;
        let at = self.place_of(added).ok_or(craft_notation::EditError::NoNote)?.2;
        // Half a space is one step of the staff.
        let steps = (2.0 * (at - target) / self.unit()).round().clamp(-21.0, 21.0) as i8;
        if steps != 0 {
            match self.editor.change_pitch(added, PitchChange::Step(steps)) {
                Ok(()) => self.editor.join_undo(),
                Err(error) => {
                    self.editor.undo()?;
                    self.laid_out_again()?;
                    return Err(error.into());
                }
            }
            self.laid_out_again()?;
        }
        Ok(added)
    }

    /// Adds a note of this letter on top of a chord; see [`Editor::add_to_chord`].
    pub fn add_to_chord(&mut self, note: NoteRef, step: Step) -> Result<NoteRef, Error> {
        let added = self.editor.add_to_chord(note, step)?;
        self.laid_out_again()?;
        Ok(added)
    }

    /// Ties a note to the one after it, or takes the tie away; see [`Editor::tie`].
    pub fn tie(&mut self, note: NoteRef) -> Result<NoteRef, Error> {
        let to = self.editor.tie(note)?;
        self.laid_out_again()?;
        Ok(to)
    }

    /// The key from the note's measure on, as the note's part reads it; see [`Editor::set_key`].
    pub fn set_key(&mut self, at: NoteRef, fifths: i8) -> Result<(), Error> {
        self.editor.set_key(at.measure, at.part, fifths)?;
        self.laid_out_again()
    }

    /// The meter from a measure on; see [`Editor::set_meter`].
    pub fn set_meter(&mut self, measure: usize, beats: u8, beat_type: u8) -> Result<(), Error> {
        self.editor.set_meter(measure, beats, beat_type)?;
        self.laid_out_again()
    }

    /// See [`Editor::set_dynamic`].
    pub fn set_dynamic(&mut self, note: NoteRef, mark: Option<&str>) -> Result<(), Error> {
        self.editor.set_dynamic(note, mark)?;
        self.laid_out_again()
    }

    /// See [`Editor::set_lyric`].
    pub fn set_lyric(&mut self, note: NoteRef, text: &str) -> Result<(), Error> {
        self.editor.set_lyric(note, text)?;
        self.laid_out_again()
    }

    /// What [`Document::distribute_lyrics`] would do.
    pub fn plan_lyrics(&self, from: NoteRef, text: &str, language: Language, verse: u8) -> Result<LyricsPlan, Error> {
        Ok(self.editor.plan_lyrics(from, text, language, verse)?)
    }

    /// See [`Editor::distribute_lyrics`].
    pub fn distribute_lyrics(
        &mut self,
        from: NoteRef,
        text: &str,
        language: Language,
        verse: u8,
        replace: bool,
    ) -> Result<LyricsPlan, Error> {
        let plan = self.editor.distribute_lyrics(from, text, language, verse, replace)?;
        self.laid_out_again()?;
        Ok(plan)
    }

    /// See [`Editor::set_chord_symbol`].
    pub fn set_chord_symbol(&mut self, note: NoteRef, text: &str) -> Result<(), Error> {
        self.editor.set_chord_symbol(note, text)?;
        self.laid_out_again()
    }

    /// See [`Editor::transpose`].
    pub fn transpose(&mut self, semitones: i8, part: Option<usize>) -> Result<(), Error> {
        self.editor.transpose(semitones, part)?;
        self.laid_out_again()
    }

    /// See [`Editor::transpose_by`].
    pub fn transpose_by(&mut self, what: &Transposition) -> Result<(), Error> {
        self.editor.transpose_by(what)?;
        self.laid_out_again()
    }

    /// The key (sharps positive, flats negative) a part is in at a measure, and whether it is a
    /// minor one.
    pub fn key_at(&self, part: usize, measure: usize) -> Option<(i8, bool)> {
        let (fifths, mode) = self.editor.key_at(part, measure)?;
        Some((fifths, mode.as_deref() == Some("minor")))
    }

    /// The move into the key named `key` ("Bb", "f# minor"); without a mode in the name the
    /// key has the mode of the key at the start of the passage. `None` if it is not a key.
    pub fn move_to_key(&self, key: &str, way: Way, part: Option<usize>, measures: Option<(usize, usize)>) -> Option<Transposition> {
        let (_, minor) = self.key_at(part.unwrap_or(0), measures.map_or(0, |m| m.0))?;
        let fifths = keys::parse(key, minor)?;
        Some(Transposition {
            by: Move::ToKey { fifths, way },
            part,
            measures,
        })
    }

    /// What would stand out if the score were moved as `what` says, as the check words it:
    /// notes outside the range of their instrument in the measures that move, and ties that
    /// would lose their other end. Nothing is changed. `ranges` holds the instrument ranges
    /// the user changed.
    pub fn transposition_warnings(&self, lang: Lang, ranges: &settings::Ranges, what: &Transposition) -> Result<Vec<Issue>, Error> {
        let moved = self.editor.transposed(what)?;
        let limits = |part: &craft_notation::Part| ranged(ranges, part).or_else(|| usual_range(part));
        let before = craft_notation::check(&self.editor.import().score, |_, part| limits(part));
        let after = craft_notation::check(&moved, |_, part| limits(part));
        let touched = |part: usize, measure: usize| {
            what.part.is_none_or(|p| p == part) && what.measures.is_none_or(|(first, last)| (first..=last).contains(&measure))
        };
        let said = |text: &'static str, note: NoteRef, name: &str| Issue {
            text: craft_i18n::fmt(
                text::tr(lang, text),
                &[
                    ("part", moved.parts.get(note.part).map_or("", |p| p.name.as_str())),
                    ("measure", &self.measure_number(note.part, note.measure)),
                    ("note", name),
                ],
            ),
            note: Some(note),
        };
        let mut found: Vec<(usize, Issue)> = Vec::new();
        for finding in after {
            match finding {
                Finding::OutOfRange { note, pitch } if touched(note.part, note.measure) => found.push((
                    note.measure,
                    said("{part}, measure {measure}: {note} is outside the range", note, &pitch_name(pitch)),
                )),
                Finding::Tie { note } if !before.contains(&finding) => {
                    found.push((note.measure, said("{part}, measure {measure}: a tie has no other end", note, "")));
                }
                _ => {}
            }
        }
        found.sort_by_key(|f| f.0);
        Ok(found.into_iter().map(|f| f.1).collect())
    }

    /// One part as the bytes of a MusicXML file of its own, with the tempo and rehearsal marks
    /// of the score, and, if `turns`, with page breaks that let its player turn the page on a
    /// rest. The score is not changed. What was proposed comes with it.
    pub fn part_score(&self, part: usize, turns: bool) -> Result<(Vec<u8>, PageTurns), Error> {
        let bytes = self.editor.part_xml(part)?;
        if !turns {
            return Ok((bytes, PageTurns::default()));
        }
        let mut own = Editor::open(bytes)?;
        let proposed = own_page_turns(&own, 0)?;
        own.set_page_breaks(&proposed.proposed.iter().map(|t| t.measure).collect::<Vec<_>>())?;
        Ok((own.save()?, proposed))
    }

    /// Where the player of a part could turn the page on a rest, laid out as the part's own
    /// sheet is: a proposed measure counts from 0 in the full score.
    pub fn page_turns(&self, part: usize) -> Result<PageTurns, Error> {
        own_page_turns(&self.editor, part)
    }

    /// Starts a new page at each of the measures (from 0), as one step. For a score of one part.
    pub fn set_page_breaks(&mut self, measures: &[usize]) -> Result<(), Error> {
        self.editor.set_page_breaks(measures)?;
        self.laid_out_again()
    }

    /// See [`Editor::set_pickup`].
    pub fn set_pickup(&mut self, beats: u8) -> Result<(), Error> {
        self.editor.set_pickup(beats)?;
        self.laid_out_again()
    }

    /// The clef of the note's staff at its measure, as an index into [`CLEF_NAMES`].
    pub fn clef_of(&self, note: NoteRef) -> Option<usize> {
        let (_, event) = self.event_of(note)?;
        let (sign, line) = self.editor.clef(note.part, note.measure, event.staff)?;
        CLEFS.iter().position(|c| *c == (sign.as_str(), line))
    }

    /// Puts the clef `CLEFS[clef]` on the note's staff from its measure on.
    pub fn set_clef(&mut self, note: NoteRef, clef: usize) -> Result<(), Error> {
        let staff = self.event_of(note).map_or(1, |(_, event)| event.staff);
        let (sign, line) = *CLEFS.get(clef).ok_or(Error::Edit(EditError::Unwritable))?;
        self.editor.set_clef(note.part, note.measure, staff, sign, line)?;
        self.laid_out_again()
    }

    /// The paper, as its place in [`PAPERS`] if it is one of them, and the staff height in
    /// millimetres.
    pub fn page_setup(&self) -> (Option<usize>, f32) {
        let space = self.options.space_mm;
        let (width, height) = (self.options.width * space, self.options.height * space);
        let paper = PAPERS.iter().position(|p| (p.2 - width).abs() < 2.0 && (p.3 - height).abs() < 2.0);
        (paper, space * 4.0)
    }

    /// Lays the score out for another paper (a place in [`PAPERS`]) and staff height; what is
    /// not given stays. The margins keep their width.
    pub fn set_page(&mut self, paper: Option<usize>, staff: Option<f32>) -> Result<(), Error> {
        let space = self.options.space_mm;
        let (width, height) = paper
            .and_then(|i| PAPERS.get(i))
            .map_or((self.options.width * space, self.options.height * space), |p| (p.2, p.3));
        let margin = self.options.margin * space;
        self.editor.set_page(width, height, margin, staff.unwrap_or(space * 4.0))?;
        self.laid_out_again()
    }

    pub fn set_title(&mut self, title: &str) -> Result<(), Error> {
        self.editor.set_title(title)?;
        self.laid_out_again()
    }

    pub fn set_composer(&mut self, composer: &str) -> Result<(), Error> {
        self.editor.set_composer(composer)?;
        self.laid_out_again()
    }

    /// See [`Editor::toggle_ending`].
    pub fn toggle_ending(&mut self, first: usize, last: usize, number: u8) -> Result<(), Error> {
        self.editor.toggle_ending(first, last, number)?;
        self.laid_out_again()
    }

    /// See [`Editor::set_rehearsal`].
    pub fn set_rehearsal(&mut self, measure: usize, text: &str) -> Result<(), Error> {
        self.editor.set_rehearsal(measure, text)?;
        self.laid_out_again()
    }

    /// See [`Editor::rehearsal`].
    pub fn rehearsal(&self, measure: usize) -> String {
        self.editor.rehearsal(measure)
    }

    /// See [`Editor::letter_rehearsals`].
    pub fn letter_rehearsals(&mut self, every: Option<u32>) -> Result<usize, Error> {
        let placed = self.editor.letter_rehearsals(every)?;
        self.laid_out_again()?;
        Ok(placed)
    }

    /// The letter a new rehearsal mark at the measure would have: the one after those before it.
    pub fn next_rehearsal(&self, measure: usize) -> String {
        let marked = |m: &&craft_notation::Measure| {
            m.directions
                .iter()
                .any(|d| matches!(d.kind, DirectionKind::Text { boxed: true, .. }))
        };
        let before = self
            .score()
            .parts
            .first()
            .map_or(0, |p| p.measures.iter().take(measure).filter(marked).count());
        u8::try_from(before)
            .ok()
            .filter(|n| *n < 26)
            .map(|n| char::from(b'A' + n).to_string())
            .unwrap_or_default()
    }

    /// See [`Editor::set_text_above`].
    pub fn set_text_above(&mut self, note: NoteRef, text: &str) -> Result<(), Error> {
        self.editor.set_text_above(note, text)?;
        self.laid_out_again()
    }

    /// See [`Editor::set_tempo`].
    pub fn set_tempo(&mut self, note: NoteRef, text: &str) -> Result<(), Error> {
        self.editor.set_tempo(note, text)?;
        self.laid_out_again()
    }

    /// The words over the note, or nothing.
    pub fn text_above(&self, note: NoteRef) -> String {
        self.editor.text_above(note)
    }

    /// The tempo mark at the note as it would be typed, or nothing.
    pub fn tempo(&self, note: NoteRef) -> String {
        self.editor.tempo(note)
    }

    /// See [`Editor::insert_measure`].
    pub fn insert_measure(&mut self, measure: usize) -> Result<(), Error> {
        self.editor.insert_measure(measure)?;
        self.laid_out_again()
    }

    /// See [`Editor::delete_measure`].
    pub fn delete_measure(&mut self, measure: usize) -> Result<(), Error> {
        self.editor.delete_measure(measure)?;
        self.laid_out_again()
    }

    /// The first verse's syllable under the note as it would be typed, or nothing.
    pub fn lyric_of(&self, note: NoteRef) -> String {
        let Some((_, event)) = self.event_of(note) else {
            return String::new();
        };
        let Some(lyric) = event.lyrics.iter().find(|l| l.verse == "1") else {
            return String::new();
        };
        let goes_on = matches!(lyric.syllabic.as_str(), "begin" | "middle");
        format!("{}{}", lyric.text, if goes_on { "-" } else { "" })
    }

    /// The chord symbol over the note as it would be typed, or nothing.
    pub fn chord_symbol_of(&self, note: NoteRef) -> String {
        let Some((measure, event)) = self.event_of(note) else {
            return String::new();
        };
        let here = measure
            .harmonies
            .iter()
            .rev()
            .find(|h| h.onset == event.onset && h.staff.unwrap_or(1) == event.staff);
        here.map(craft_notation::chord_text).unwrap_or_default()
    }

    /// The measure and the chord or rest that `note` counts in.
    fn event_of(&self, note: NoteRef) -> Option<(&craft_notation::Measure, &craft_notation::Event)> {
        let measure = self.editor.import().score.parts.get(note.part)?.measures.get(note.measure)?;
        let mut notes = measure.events.iter().flat_map(|e| std::iter::repeat_n(e, e.notes.len().max(1)));
        notes.nth(note.note).map(|e| (measure, e))
    }

    /// Where writing goes after `from`: past the last measure one is added. The window and
    /// the tools go on in this one way.
    pub fn move_on(&mut self, from: NoteRef) -> Result<Option<NoteRef>, Error> {
        if self.next_written(from).is_none() {
            self.append_measure()?;
        }
        Ok(self.next_written(from))
    }

    /// See [`Editor::slur`].
    pub fn slur(&mut self, note: NoteRef) -> Result<(), Error> {
        self.editor.slur(note)?;
        self.laid_out_again()
    }

    /// See [`Editor::unslur`].
    pub fn unslur(&mut self, note: NoteRef) -> Result<(), Error> {
        self.editor.unslur(note)?;
        self.laid_out_again()
    }

    /// See [`Editor::toggle_mark`].
    pub fn toggle_mark(&mut self, note: NoteRef, mark: &str) -> Result<(), Error> {
        self.editor.toggle_mark(note, mark)?;
        self.laid_out_again()
    }

    /// See [`Editor::toggle_hairpin`].
    pub fn toggle_hairpin(&mut self, note: NoteRef, crescendo: bool) -> Result<(), Error> {
        self.editor.toggle_hairpin(note, crescendo)?;
        self.laid_out_again()
    }

    /// See [`Editor::toggle_line`].
    pub fn toggle_line(&mut self, note: NoteRef, last: usize, kind: LineKind) -> Result<(), Error> {
        self.editor.toggle_line(note, last, kind)?;
        self.laid_out_again()
    }

    /// See [`Editor::toggle_repeat`].
    pub fn toggle_repeat(&mut self, measure: usize, forward: bool) -> Result<(), Error> {
        self.editor.toggle_repeat(measure, forward)?;
        self.laid_out_again()
    }

    /// See [`Editor::toggle_break`].
    pub fn toggle_break(&mut self, measure: usize, page: bool) -> Result<(), Error> {
        self.editor.toggle_break(measure, page)?;
        self.laid_out_again()
    }

    /// See [`Editor::toggle_double_bar`].
    pub fn toggle_double_bar(&mut self, measure: usize) -> Result<(), Error> {
        self.editor.toggle_double_bar(measure)?;
        self.laid_out_again()
    }

    /// See [`Editor::spread_chords`].
    pub fn spread_chords(&mut self, from: usize, to: &[usize], first: usize, last: usize) -> Result<(), Error> {
        self.editor.spread_chords(from, to, first, last)?;
        self.laid_out_again()
    }

    /// See [`Editor::combine_parts`].
    pub fn combine_parts(&mut self, from: &[usize], into: usize, first: usize, last: usize) -> Result<(), Error> {
        self.editor.combine_parts(from, into, first, last)?;
        self.laid_out_again()
    }

    /// See [`Editor::toggle_sign`].
    pub fn toggle_sign(&mut self, measure: usize, coda: bool) -> Result<(), Error> {
        self.editor.toggle_sign(measure, coda)?;
        self.laid_out_again()
    }

    /// See [`Editor::copy_measures`].
    pub fn copy_measures(&self, part: usize, first: usize, last: usize) -> Result<Clip, Error> {
        Ok(self.editor.copy_measures(part, first, last)?)
    }

    /// See [`Editor::paste_measures`].
    pub fn paste_measures(&mut self, part: usize, first: usize, clip: &Clip) -> Result<(), Error> {
        self.editor.paste_measures(part, first, clip)?;
        self.laid_out_again()
    }

    /// See [`Editor::run`].
    pub fn run(&self, a: NoteRef, b: NoteRef) -> Vec<NoteRef> {
        self.editor.run(a, b)
    }

    /// See [`Editor::whole_measures`].
    pub fn whole_measures(&self, a: NoteRef, b: NoteRef) -> bool {
        self.editor.whole_measures(a, b)
    }

    /// See [`Editor::copy_notes`].
    pub fn copy_notes(&self, a: NoteRef, b: NoteRef) -> Result<Phrase, Error> {
        Ok(self.editor.copy_notes(a, b)?)
    }

    /// See [`Editor::paste_notes`].
    pub fn paste_notes(&mut self, at: NoteRef, phrase: &Phrase) -> Result<(), Error> {
        self.editor.paste_notes(at, phrase)?;
        self.laid_out_again()
    }

    /// See [`Editor::delete_notes`].
    pub fn delete_notes(&mut self, a: NoteRef, b: NoteRef) -> Result<(), Error> {
        self.editor.delete_notes(a, b)?;
        self.laid_out_again()
    }

    /// See [`Editor::change_pitches`].
    pub fn change_pitches(&mut self, a: NoteRef, b: NoteRef, change: PitchChange) -> Result<(), Error> {
        self.editor.change_pitches(a, b, change)?;
        self.laid_out_again()
    }

    /// See [`Editor::toggle_marks`].
    pub fn toggle_marks(&mut self, a: NoteRef, b: NoteRef, mark: &str) -> Result<(), Error> {
        self.editor.toggle_marks(a, b, mark)?;
        self.laid_out_again()
    }

    /// See [`Editor::write_rest`].
    pub fn write_rest(&mut self, note: NoteRef, length: Option<(NoteValue, u8)>) -> Result<(), Error> {
        self.editor.write_rest(note, length)?;
        self.laid_out_again()
    }

    /// See [`Editor::triplet`].
    pub fn triplet(&mut self, note: NoteRef) -> Result<(), Error> {
        self.editor.triplet(note)?;
        self.laid_out_again()
    }

    /// See [`Editor::tuplet`].
    pub fn tuplet(&mut self, note: NoteRef, actual: u32) -> Result<(), Error> {
        self.editor.tuplet(note, actual)?;
        self.laid_out_again()
    }

    /// See [`Editor::toggle_grace`].
    pub fn toggle_grace(&mut self, note: NoteRef) -> Result<NoteRef, Error> {
        let at = self.editor.toggle_grace(note)?;
        self.laid_out_again()?;
        Ok(at)
    }

    /// See [`Editor::toggle_voice`].
    pub fn toggle_voice(&mut self, note: NoteRef) -> Result<NoteRef, Error> {
        let at = self.editor.toggle_voice(note)?;
        self.laid_out_again()?;
        Ok(at)
    }

    pub fn delete(&mut self, note: NoteRef) -> Result<(), Error> {
        self.editor.delete(note)?;
        self.laid_out_again()
    }

    /// Takes back the last change; `false` if there is none.
    pub fn undo(&mut self) -> Result<bool, Error> {
        let done = self.editor.undo()?;
        self.laid_out_again()?;
        Ok(done)
    }

    pub fn redo(&mut self) -> Result<bool, Error> {
        let done = self.editor.redo()?;
        self.laid_out_again()?;
        Ok(done)
    }

    fn laid_out_again(&mut self) -> Result<(), Error> {
        self.revision += 1;
        (self.options, self.pages) = lay_out(&self.editor, self.concert)?;
        if self.strip.is_some() {
            self.strip = Some(self.laid_in_a_line()?);
            self.line = OnceLock::new();
        }
        Ok(())
    }

    /// The score as it reads now, for a program that works without the window.
    pub fn score(&self) -> &craft_notation::Score {
        &self.editor.import().score
    }

    pub fn is_modified(&self) -> bool {
        self.unsaved || self.editor.is_modified()
    }

    pub fn is_concert(&self) -> bool {
        self.concert
    }

    /// Shows the transposing instruments as they sound, or as their players read them; the
    /// file is not touched. `false` if no instrument of the score transposes.
    pub fn set_concert(&mut self, concert: bool) -> Result<bool, Error> {
        if concert && self.editor.concert().is_none() {
            return Ok(false);
        }
        self.concert = concert;
        let revision = self.revision;
        self.laid_out_again()?;
        // Nothing of the score changed.
        self.revision = revision;
        Ok(true)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The score as the file that saving it would write.
    pub fn bytes(&mut self) -> Result<Vec<u8>, Error> {
        Ok(self.editor.save()?)
    }

    /// A score brought back from a copy of unsaved work; `opened` is the file it came from.
    pub fn restored(bytes: Vec<u8>, title: String, opened: Option<PathBuf>) -> Result<Self, Error> {
        let mut document = Self::from_bytes(bytes, title)?;
        document.unbacked = opened;
        document.unsaved = true;
        Ok(document)
    }

    pub fn can_undo(&self) -> bool {
        self.editor.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.editor.can_redo()
    }

    /// Writes the score as MusicXML, in the form it was opened in. The file at `path` is
    /// replaced only once the new one is written whole. Before the first save over the opened
    /// file, that file is copied beside itself with `.bak` added to its name; if it cannot be,
    /// nothing is saved.
    pub fn save(&mut self, path: &Path) -> Result<(), Error> {
        let bytes = self.editor.save()?;
        if self.unbacked.as_deref() == Some(path) && path.exists() {
            let mut backup = path.as_os_str().to_owned();
            backup.push(".bak");
            std::fs::copy(path, backup)?;
            self.unbacked = None;
        }
        let mut partial = path.as_os_str().to_owned();
        partial.push(format!(".{}.part", std::process::id()));
        let partial = PathBuf::from(partial);
        let written = std::fs::write(&partial, bytes).and_then(|()| std::fs::rename(&partial, path));
        if written.is_err() {
            // What is left of the attempt is of no use, and the old file is untouched.
            let _ = std::fs::remove_file(&partial);
        }
        written?;
        self.editor.mark_saved();
        self.unsaved = false;
        Ok(())
    }

    /// The note whose head is at or next to the point, in the units of [`Document::page_size`].
    pub fn note_at(&self, page: usize, x: f32, y: f32) -> Option<NoteRef> {
        let unit = self.unit();
        let (mut x, y) = (x / unit, y / unit);
        let heads = match &self.strip {
            Some((_, line)) => {
                x += page as f32 * Self::PIECE;
                &line.heads
            }
            None => &self.pages.get(page)?.heads,
        };
        let far = |head: &&craft_engrave::Head| (head.x - x).powi(2) + (head.y - y).powi(2);
        let nearest = heads.iter().min_by(|a, b| far(a).total_cmp(&far(b)))?;
        (far(&nearest) <= 1.5).then_some(nearest.note)
    }

    /// Turns the note's stem the other way, with those beamed to it.
    pub fn flip_stem(&mut self, note: NoteRef) -> Result<(), Error> {
        let up = self.stem_up(note).ok_or(craft_notation::EditError::Rest)?;
        self.editor.set_stem(note, !up)?;
        self.laid_out_again()
    }

    /// Which way the stem of this note is drawn now.
    pub fn stem_up(&self, note: NoteRef) -> Option<bool> {
        let shown = match &self.strip {
            Some((_, line)) => std::slice::from_ref(line),
            None => &self.pages,
        };
        shown.iter().flat_map(|p| &p.heads).find(|h| h.note == note).map(|h| h.stem_up)
    }

    pub fn set_stem(&mut self, note: NoteRef, up: bool) -> Result<(), Error> {
        self.editor.set_stem(note, up)?;
        self.laid_out_again()
    }

    /// Joins the note's beam to the chord before it, or parts it there.
    pub fn toggle_beam(&mut self, note: NoteRef) -> Result<(), Error> {
        self.editor.toggle_beam(note)?;
        self.laid_out_again()
    }

    /// The page a note is on and the middle of its head there.
    pub fn place_of(&self, note: NoteRef) -> Option<(usize, f32, f32)> {
        let unit = self.unit();
        let shown = match &self.strip {
            Some((_, line)) => std::slice::from_ref(line),
            None => &self.pages,
        };
        shown.iter().enumerate().find_map(|(index, page)| {
            let head = page.heads.iter().find(|h| h.note == note)?;
            let (index, x) = self.piece(index, head.x);
            Some((index, x * unit, head.y * unit))
        })
    }

    /// The note after `from` (or before it) on its staff, and the first one if nothing is chosen.
    pub fn neighbour(&self, from: Option<NoteRef>, forward: bool) -> Option<NoteRef> {
        let mut notes: Vec<NoteRef> = self.pages.iter().flat_map(|p| p.heads.iter().map(|h| h.note)).collect();
        let Some(from) = from else {
            return notes.into_iter().min_by_key(|n| (n.part, n.measure, n.note));
        };
        let staff = self.line_of(from).map(|l| l.0);
        notes.retain(|n| n.part == from.part && self.line_of(*n).map(|l| l.0) == staff);
        let order = |n: &NoteRef| (n.measure, n.note);
        if forward {
            notes.into_iter().filter(|n| order(n) > order(&from)).min_by_key(order)
        } else {
            notes.into_iter().filter(|n| order(n) < order(&from)).max_by_key(order)
        }
    }

    /// The note nearest to `from` on the staff above it (or below it), in the same measure.
    pub fn line_neighbour(&self, from: NoteRef, up: bool) -> Option<NoteRef> {
        let heads = || self.pages.iter().flat_map(|p| &p.heads);
        let line = |n: NoteRef| self.line_of(n).map(|l| (n.part, l.0));
        let here = line(from)?;
        let x = heads().find(|h| h.note == from)?.x;
        let others = heads()
            .filter(|h| h.note.measure == from.measure)
            .filter_map(|h| Some((line(h.note)?, h)));
        let others: Vec<_> = others.filter(|(l, _)| if up { *l < here } else { *l > here }).collect();
        let next = if up {
            others.iter().map(|o| o.0).max()
        } else {
            others.iter().map(|o| o.0).min()
        }?;
        let near = others
            .iter()
            .filter(|o| o.0 == next)
            .min_by(|a, b| (a.1.x - x).abs().total_cmp(&(b.1.x - x).abs()));
        near.map(|o| o.1.note)
    }

    /// The note that writing goes on to after `from`: the next one of the same voice.
    pub fn next_written(&self, from: NoteRef) -> Option<NoteRef> {
        let line = self.line_of(from)?;
        let mut note = from;
        // Notes tied to `from` changed with it, so writing goes on after them.
        let mut tied = self.ties(from).0;
        loop {
            note = self.neighbour(Some(note), true)?;
            // The other notes of its chord sound with `from`, so they are not after it.
            if self.line_of(note).as_ref() == Some(&line) && !self.same_chord(from, note) {
                let (start, stop) = self.ties(note);
                if !(tied && stop) {
                    return Some(note);
                }
                tied = start;
            }
        }
    }

    fn same_chord(&self, a: NoteRef, b: NoteRef) -> bool {
        let measure = self.editor.import().score.parts.get(a.part).and_then(|p| p.measures.get(a.measure));
        let Some(measure) = measure.filter(|_| (a.part, a.measure) == (b.part, b.measure)) else {
            return false;
        };
        let events: Vec<usize> = measure
            .events
            .iter()
            .enumerate()
            .flat_map(|(i, e)| std::iter::repeat_n(i, e.notes.len().max(1)))
            .collect();
        events.get(a.note) == events.get(b.note)
    }

    /// Whether a tie starts and whether one ends at a note.
    pub fn ties(&self, note: NoteRef) -> (bool, bool) {
        let measure = self
            .editor
            .import()
            .score
            .parts
            .get(note.part)
            .and_then(|p| p.measures.get(note.measure));
        let mut notes = measure
            .into_iter()
            .flat_map(|m| &m.events)
            .flat_map(|e| (0..e.notes.len().max(1)).map(move |n| e.notes.get(n)));
        notes.nth(note.note).flatten().map_or((false, false), |n| (n.tie_start, n.tie_stop))
    }

    /// The staff and voice a note is in.
    fn line_of(&self, note: NoteRef) -> Option<(u8, String)> {
        let measure = self.editor.import().score.parts.get(note.part)?.measures.get(note.measure)?;
        let mut notes = measure.events.iter().flat_map(|e| std::iter::repeat_n(e, e.notes.len().max(1)));
        notes.nth(note.note).map(|e| (e.staff, e.voice.clone()))
    }

    /// The names of the parts, from the top.
    pub fn parts(&self) -> Vec<String> {
        self.editor.import().score.parts.iter().map(|p| p.name.clone()).collect()
    }

    /// The printed number of each measure of a part, and whether it has notes.
    pub fn measures(&self, part: usize) -> Vec<(String, bool)> {
        let measures = self.editor.import().score.parts.get(part).map(|p| p.measures.as_slice());
        let filled = |m: &craft_notation::Measure| m.events.iter().any(|e| !e.notes.is_empty());
        measures.unwrap_or_default().iter().map(|m| (m.number.clone(), filled(m))).collect()
    }

    /// The first note or rest of a measure of a part.
    pub fn first_in(&self, part: usize, measure: usize) -> Option<NoteRef> {
        let heads = self.pages.iter().flat_map(|p| p.heads.iter().map(|h| h.note));
        heads.filter(|n| n.part == part && n.measure == measure).min_by_key(|n| n.note)
    }

    /// The meter, as its groups of beats over the beat unit, and the sharps (positive) or
    /// flats (negative) in force in a measure of a part.
    pub fn signature_at(&self, part: usize, measure: usize) -> (Option<(Vec<u32>, u32)>, i8) {
        let mut found = (None, 0);
        let measures = self.editor.import().score.parts.get(part).map(|p| p.measures.as_slice());
        for change in measures.unwrap_or_default().iter().take(measure + 1).flat_map(|m| &m.changes) {
            match &change.kind {
                ChangeKind::Key { fifths, .. } => found.1 = *fifths,
                ChangeKind::Meter { beats, beat_type } => found.0 = Some((beats.clone(), *beat_type)),
                _ => {}
            }
        }
        found
    }

    pub fn name_of(&self, note: NoteRef) -> Option<NoteName> {
        let part = self.editor.import().score.parts.get(note.part)?;
        let measure = part.measures.get(note.measure)?;
        // One entry for each note of a chord, and one for a rest.
        let (event, found) = measure
            .events
            .iter()
            .flat_map(|e| (0..e.notes.len().max(1)).map(move |n| (e, e.notes.get(n))))
            .nth(note.note)?;
        let pitch = found.and_then(|n| n.pitch);
        let pitch = pitch.map_or_else(String::new, |p| {
            let step = match p.step {
                Step::C => "C",
                Step::D => "D",
                Step::E => "E",
                Step::F => "F",
                Step::G => "G",
                Step::A => "A",
                Step::B => "B",
            };
            let alter = match p.alter.round() as i8 {
                -2 => "𝄫",
                -1 => "♭",
                1 => "♯",
                2 => "𝄪",
                _ => "",
            };
            format!("{step}{alter}{}", p.octave)
        });
        Some(NoteName {
            part: part.name.clone(),
            measure: measure.number.clone(),
            pitch,
            rest: found.is_none(),
            length: event.value.map(|v| (v, event.dots)),
            tuplet: event.tuplet.is_some(),
        })
    }

    /// Points to a staff space.
    pub fn unit(&self) -> f32 {
        self.options.space_mm * 96.0 / 25.4
    }

    pub fn page_count(&self) -> usize {
        match &self.strip {
            Some((options, _)) => (options.width / Self::PIECE).ceil() as usize,
            None => self.pages.len(),
        }
    }

    /// The page's size in points of 1/96 inch, the unit of zoom 1.
    pub fn page_size(&self) -> (f32, f32) {
        let (width, height) = match &self.strip {
            Some((options, _)) => (Self::PIECE, options.height),
            None => (self.options.width, self.options.height),
        };
        (width * self.unit(), height * self.unit())
    }

    /// Draws page `index` at `scale` pixels to a point of [`Document::page_size`].
    pub fn draw(&self, index: usize, scale: f32, fonts: &Fonts) -> Result<Raster, Error> {
        let (options, page) = match &self.strip {
            Some((options, line)) if index < self.page_count() => (options, line),
            Some(_) => return Err(Error::Draw),
            None => (&self.options, self.pages.get(index).ok_or(Error::Draw)?),
        };
        let read = || {
            let svg = craft_engrave::to_svg(
                page,
                options,
                &SvgOptions {
                    font: None,
                    font_family: MUSIC_FAMILY,
                },
            );
            let parse = usvg::Options {
                fontdb: fonts.database.clone(),
                font_resolver: music_first(),
                ..usvg::Options::default()
            };
            usvg::Tree::from_str(&svg, &parse).map_err(|_| Error::Draw)
        };
        let page_tree;
        let tree = if self.strip.is_none() {
            page_tree = read()?;
            &page_tree
        } else if let Some(line) = self.line.get() {
            line
        } else {
            let line = read()?;
            self.line.get_or_init(|| line)
        };
        // A page is the whole picture; a piece of the line is a window into it.
        let (wide, high) = self.page_size();
        let size = tree.size();
        let fit = wide
            / if self.strip.is_some() {
                Self::PIECE * self.unit()
            } else {
                size.width()
            };
        let left = if self.strip.is_some() { index as f32 * wide } else { 0.0 };
        let scale = scale.min(MAX_SIDE / wide.max(high));
        let (width, height) = ((wide * scale).ceil() as u32, (high * scale).ceil() as u32);
        let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or(Error::Draw)?;
        resvg::render(
            tree,
            tiny_skia::Transform::from_scale(scale * fit, scale * fit).post_translate(-left * scale, 0.0),
            &mut pixmap.as_mut(),
        );
        Ok(Raster {
            width,
            height,
            rgba: pixmap.take(),
        })
    }

    /// Sends the pages to a printer of the system; `None` is the default one. With `part`,
    /// that part's own pages.
    pub fn print(&self, fonts: &Fonts, printer: Option<String>, copies: u32, part: Option<usize>) -> Result<(), Error> {
        let job = craft_print::Job {
            printer,
            copies,
            collate: true,
            title: self.title.clone(),
            ..Default::default()
        };
        craft_print::submit(&self.pdf(fonts, part)?, &job)?;
        Ok(())
    }

    /// What a player would stop at, in words, each with the place it is about. `ranges` holds
    /// the instrument ranges the user changed.
    pub fn check(&self, lang: Lang, ranges: &settings::Ranges) -> Vec<Issue> {
        // As written, also while the score is shown at concert pitch.
        let score = &self.editor.import().score;
        let found = craft_notation::check(score, |_, part| ranged(ranges, part).or_else(|| usual_range(part)));
        let said = |text: &'static str, part: usize, measure: usize, note: &str| {
            let part_name = score.parts.get(part).map_or("", |p| p.name.as_str());
            let number = self.measure_number(part, measure);
            craft_i18n::fmt(text::tr(lang, text), &[("part", part_name), ("measure", &number), ("note", note)])
        };
        let mut issues: Vec<(usize, Issue)> = found
            .into_iter()
            .map(|finding| {
                let (text, note) = match finding {
                    Finding::OutOfRange { note, pitch } => (
                        said(
                            "{part}, measure {measure}: {note} is outside the range",
                            note.part,
                            note.measure,
                            &pitch_name(pitch),
                        ),
                        Some(note),
                    ),
                    Finding::Silent { first, last } => {
                        let mut measures = self.measure_number(0, first);
                        if last > first {
                            measures = format!("{measures}–{}", self.measure_number(0, last));
                        }
                        (
                            text::fill(lang, "Nobody plays: measure {measure}", "measure", &measures),
                            self.first_in(0, first),
                        )
                    }
                    Finding::Length { part, measure } => (
                        said(
                            "{part}, measure {measure}: the notes do not fill the time signature",
                            part,
                            measure,
                            "",
                        ),
                        self.first_in(part, measure),
                    ),
                    Finding::Tie { note } => (
                        said("{part}, measure {measure}: a tie has no other end", note.part, note.measure, ""),
                        Some(note),
                    ),
                    Finding::Slur { note } => (
                        said("{part}, measure {measure}: a slur has no other end", note.part, note.measure, ""),
                        Some(note),
                    ),
                };
                (finding.measure(), Issue { text, note })
            })
            .collect();
        for (_, note) in craft_engrave::crowded(&self.pages) {
            let text = said("{part}, measure {measure}: lettering overlaps", note.part, note.measure, "");
            issues.push((note.measure, Issue { text, note: Some(note) }));
        }
        issues.sort_by_key(|issue| issue.0);
        issues.into_iter().map(|issue| issue.1).collect()
    }

    fn measure_number(&self, part: usize, measure: usize) -> String {
        let number = self
            .editor
            .import()
            .score
            .parts
            .get(part)
            .and_then(|p| p.measures.get(measure))
            .map(|m| m.number.clone());
        number.filter(|n| !n.is_empty()).unwrap_or_else(|| (measure + 1).to_string())
    }

    /// The parts whose instrument is known, one for each instrument: its id, the name of the
    /// part and the usual range.
    pub fn ranged_instruments(&self) -> Vec<(&'static str, String, [String; 2])> {
        let mut found: Vec<(&'static str, String, [String; 2])> = Vec::new();
        for part in &self.editor.import().score.parts {
            let Some(instrument) = Instrument::of(part) else { continue };
            let Some((low, high)) = instrument.range() else { continue };
            if found.iter().all(|f| f.0 != instrument.id) {
                found.push((instrument.id, part.name.clone(), [midi_name(low), midi_name(high)]));
            }
        }
        found
    }

    /// A file name for each part's own PDF, from the piece and the instrument: two
    /// instruments of one name are numbered.
    pub fn part_files(&self) -> Vec<String> {
        let title = file_name_part(&self.title);
        let mut taken: Vec<String> = Vec::new();
        for (index, part) in self.score().parts.iter().enumerate() {
            let mut name = file_name_part(&part.name);
            if name.is_empty() {
                name = (index + 1).to_string();
            }
            let stem = if title.is_empty() { name } else { format!("{title} - {name}") };
            let mut file = format!("{stem}.pdf");
            let mut number = 2;
            // Compared without case: two such names are one file on Windows and macOS.
            while taken.iter().any(|other| other.to_lowercase() == file.to_lowercase()) {
                file = format!("{stem} {number}.pdf");
                number += 1;
            }
            taken.push(file);
        }
        taken
    }

    /// Writes every part's PDF into `folder`, and says where. No file already there is
    /// replaced: the new one is numbered instead.
    pub fn save_parts(&self, fonts: &Fonts, folder: &Path) -> Result<Vec<PathBuf>, Error> {
        let mut saved = Vec::new();
        for (part, file) in self.part_files().into_iter().enumerate() {
            let pdf = self.pdf(fonts, Some(part))?;
            let stem = file.trim_end_matches(".pdf");
            let mut path = folder.join(&file);
            let mut number = 2;
            let mut out = loop {
                match std::fs::File::options().write(true).create_new(true).open(&path) {
                    Ok(out) => break out,
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && number < 1000 => {
                        path = folder.join(format!("{stem} ({number}).pdf"));
                        number += 1;
                    }
                    Err(error) => return Err(error.into()),
                }
            };
            std::io::Write::write_all(&mut out, &pdf)?;
            saved.push(path);
        }
        Ok(saved)
    }

    /// The score as a PDF, or the part `part` alone, laid out for its player.
    pub fn pdf(&self, fonts: &Fonts, part: Option<usize>) -> Result<Vec<u8>, Error> {
        let alone = match part {
            Some(part) => {
                let score = self.score().single_part(part).ok_or(EditError::NoNote)?;
                let options = Options::for_score(&score);
                Some((craft_engrave::engrave(&score, &options)?, options))
            }
            None => None,
        };
        let (pages, options) = alone.as_ref().map_or((&self.pages, &self.options), |(p, o)| (p, o));
        let text: Vec<&[u8]> = fonts.text.iter().map(Vec::as_slice).collect();
        Ok(craft_engrave::to_pdf(
            pages,
            options,
            PdfFonts {
                music: MUSIC_FONT,
                text: &text,
            },
        )?)
    }
}

/// The text as a piece of a file name that every system takes.
fn file_name_part(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '-' } else { c })
        .take(60)
        .collect();
    cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_owned()
}

/// The page turns proposed for a part's own sheet, in the measures of the editor's score.
fn own_page_turns(editor: &Editor, part: usize) -> Result<PageTurns, Error> {
    let score = &editor.import().score;
    let sheet = score.single_part(part).ok_or(EditError::NoNote)?;
    let options = Options::for_score(&sheet);
    let mut found = craft_engrave::page_turns(&sheet, &options)?;
    // The sheet's measures gather runs of rest; the file's do not.
    if let Some(own) = sheet.parts.first() {
        for turn in &mut found.proposed {
            turn.measure = own.first_source_measure(turn.measure);
        }
    }
    Ok(found)
}

/// The range of a part's instrument as the user changed it.
fn ranged(ranges: &settings::Ranges, part: &craft_notation::Part) -> Option<(u8, u8)> {
    let own = ranges.get(Instrument::of(part)?.id)?;
    let midi = |text: &str| Pitch::parse(text).and_then(|p| u8::try_from(p.midi()).ok());
    Some((midi(&own[0])?, midi(&own[1])?))
}

/// Something the check found, and the note to go to.
pub struct Issue {
    pub text: String,
    pub note: Option<NoteRef>,
}

/// `C4`, `F♯5`, `B♭3`.
fn pitch_name(pitch: Pitch) -> String {
    let sign = match pitch.alter {
        a if a >= 1.5 => "𝄪",
        a if a >= 0.5 => "♯",
        a if a <= -1.5 => "𝄫",
        a if a <= -0.5 => "♭",
        _ => "",
    };
    format!("{:?}{sign}{}", pitch.step, pitch.octave)
}

/// The name of a MIDI number, with a sharp where one is needed.
fn midi_name(midi: u8) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    let name = NAMES.get(usize::from(midi % 12)).copied().unwrap_or("C");
    format!("{name}{}", i32::from(midi / 12) - 1)
}
