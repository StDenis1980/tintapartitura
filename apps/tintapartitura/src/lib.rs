//! What the program does without a window: open a score, draw a page, write a PDF.

use std::path::Path;
use std::sync::Arc;

use craft_engrave::{Options, Page, PdfFonts, SvgOptions};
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
}

impl Document {
    pub fn open(path: &Path) -> Result<Self, Error> {
        if std::fs::metadata(path)?.len() > MAX_FILE {
            return Err(Error::TooLarge);
        }
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        Self::from_bytes(&std::fs::read(path)?, name)
    }

    pub fn from_bytes(bytes: &[u8], title: String) -> Result<Self, Error> {
        let import = craft_notation::import_musicxml(bytes)?;
        let options = Options::for_score(&import.score);
        let pages = craft_engrave::engrave(&import.score, &options)?;
        let skipped = import.skipped.iter().map(|s| format!("{s:?}")).collect();
        Ok(Self {
            title,
            skipped,
            options,
            pages,
        })
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// The page's size in points of 1/96 inch, the unit of zoom 1.
    pub fn page_size(&self) -> (f32, f32) {
        let px = self.options.space_mm * 96.0 / 25.4;
        (self.options.width * px, self.options.height * px)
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
