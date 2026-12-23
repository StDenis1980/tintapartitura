//! What the program does without a window: open a score, draw a page, write a PDF.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use craft_engrave::{Options, Page, PdfFonts, SvgOptions};
use craft_notation::{Editor, NoteRef, NoteValue, PitchChange, Step};
use resvg::{tiny_skia, usvg};

pub mod settings;
pub mod text;

const MUSIC_FONT: &[u8] = include_bytes!("../../../assets/fonts/Bravura.otf");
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

fn lay_out(editor: &Editor) -> Result<(Options, Vec<Page>), Error> {
    let score = &editor.import().score;
    let options = Options::for_score(score);
    let pages = craft_engrave::engrave(score, &options)?;
    Ok((options, pages))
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
    editor: Editor,
    /// The file that was opened, until a copy of it has been put aside.
    unbacked: Option<PathBuf>,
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
        let editor = Editor::open(bytes)?;
        let (options, pages) = lay_out(&editor)?;
        let skipped = editor.import().skipped.iter().map(|s| format!("{s:?}")).collect();
        Ok(Self {
            title,
            skipped,
            options,
            pages,
            editor,
            unbacked: None,
        })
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
        (self.options, self.pages) = lay_out(&self.editor)?;
        Ok(())
    }

    /// The score as it reads now, for a program that works without the window.
    pub fn score(&self) -> &craft_notation::Score {
        &self.editor.import().score
    }

    pub fn is_modified(&self) -> bool {
        self.editor.is_modified()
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
        Ok(())
    }

    /// The note whose head is at or next to the point, in the units of [`Document::page_size`].
    pub fn note_at(&self, page: usize, x: f32, y: f32) -> Option<NoteRef> {
        let unit = self.unit();
        let (x, y) = (x / unit, y / unit);
        let heads = &self.pages.get(page)?.heads;
        let far = |head: &&craft_engrave::Head| (head.x - x).powi(2) + (head.y - y).powi(2);
        let nearest = heads.iter().min_by(|a, b| far(a).total_cmp(&far(b)))?;
        (far(&nearest) <= 1.5).then_some(nearest.note)
    }

    /// The page a note is on and the middle of its head there.
    pub fn place_of(&self, note: NoteRef) -> Option<(usize, f32, f32)> {
        let unit = self.unit();
        self.pages.iter().enumerate().find_map(|(index, page)| {
            let head = page.heads.iter().find(|h| h.note == note)?;
            Some((index, head.x * unit, head.y * unit))
        })
    }

    /// The note after `from` (or before it) in its part, and the first one if nothing is chosen.
    pub fn neighbour(&self, from: Option<NoteRef>, forward: bool) -> Option<NoteRef> {
        let mut notes: Vec<NoteRef> = self.pages.iter().flat_map(|p| p.heads.iter().map(|h| h.note)).collect();
        let Some(from) = from else {
            return notes.into_iter().min_by_key(|n| (n.part, n.measure, n.note));
        };
        notes.retain(|n| n.part == from.part);
        let order = |n: &NoteRef| (n.measure, n.note);
        if forward {
            notes.into_iter().filter(|n| order(n) > order(&from)).min_by_key(order)
        } else {
            notes.into_iter().filter(|n| order(n) < order(&from)).max_by_key(order)
        }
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
        })
    }

    /// Points to a staff space.
    fn unit(&self) -> f32 {
        self.options.space_mm * 96.0 / 25.4
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// The page's size in points of 1/96 inch, the unit of zoom 1.
    pub fn page_size(&self) -> (f32, f32) {
        (self.options.width * self.unit(), self.options.height * self.unit())
    }

    /// Draws page `index` at `scale` pixels to a point of [`Document::page_size`].
    pub fn draw(&self, index: usize, scale: f32, fonts: &Fonts) -> Result<Raster, Error> {
        let page = self.pages.get(index).ok_or(Error::Draw)?;
        let svg = craft_engrave::to_svg(
            page,
            &self.options,
            &SvgOptions {
                font: None,
                font_family: MUSIC_FAMILY,
            },
        );
        let parse = usvg::Options {
            fontdb: fonts.database.clone(),
            ..usvg::Options::default()
        };
        let tree = usvg::Tree::from_str(&svg, &parse).map_err(|_| Error::Draw)?;
        let size = tree.size();
        let scale = scale.min(MAX_SIDE / size.width().max(size.height()));
        let (width, height) = ((size.width() * scale).ceil() as u32, (size.height() * scale).ceil() as u32);
        let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or(Error::Draw)?;
        resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
        Ok(Raster {
            width,
            height,
            rgba: pixmap.take(),
        })
    }

    /// Sends the pages to a printer of the system; `None` is the default one.
    pub fn print(&self, fonts: &Fonts, printer: Option<String>, copies: u32) -> Result<(), Error> {
        let job = craft_print::Job {
            printer,
            copies,
            collate: true,
            title: self.title.clone(),
            ..Default::default()
        };
        craft_print::submit(&self.pdf(fonts)?, &job)?;
        Ok(())
    }

    pub fn pdf(&self, fonts: &Fonts) -> Result<Vec<u8>, Error> {
        let text: Vec<&[u8]> = fonts.text.iter().map(Vec::as_slice).collect();
        Ok(craft_engrave::to_pdf(
            &self.pages,
            &self.options,
            PdfFonts {
                music: MUSIC_FONT,
                text: &text,
            },
        )?)
    }
}
