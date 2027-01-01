//! The viewer window: the pages one under another, with zoom and PDF export.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use craft_keymap::{CommandRef, Keymap};
use craft_notation::{Clip, LineKind, NoteRef, NoteValue, Phrase, PitchChange, Step};
use craft_settings::SettingsStore;
use eframe::egui;
use tintapartitura::recovery::{self, Keeper};

use crate::bar::{Search, Tab};
use crate::meter_dialog::{Answer as MeterAnswer, MeterDialog};
use crate::new_score::{Answer, NewScoreDialog};
use crate::shortcuts::ShortcutEditor;
use crate::theme;
use crate::tinta_feedback::Feedback;
use crate::words::{Kind, Words};
use tintapartitura::settings::{self, COMMANDS, Prefs};
use tintapartitura::text::{I18N, fill, tr};
use tintapartitura::tinta_updates::Shown;
use tintapartitura::{Document, Fonts, Language, LyricsPlan, Move, PAPERS, PageTurns, STAFF_MM, Transposition, Way, keys, templates};

const ZOOM: std::ops::RangeInclusive<f32> = 0.25..=4.0;
const ZOOM_STEP: f32 = 1.25;
/// The lengths on the note bar: the command, the value, and what the button says.
pub const LENGTHS: [(&str, NoteValue); 6] = [
    ("note.length_1", NoteValue::Whole),
    ("note.length_2", NoteValue::Half),
    ("note.length_4", NoteValue::Quarter),
    ("note.length_8", NoteValue::Eighth),
    ("note.length_16", NoteValue::N16),
    ("note.length_32", NoteValue::N32),
];

/// What was copied: whole measures with all that is in them, or a run of notes.
#[derive(Clone)]
pub enum Copied {
    Measures(Clip),
    Notes(Phrase),
}

/// A note head held with the mouse, and how many staff steps up it has been taken.
struct Drag {
    note: NoteRef,
    from: egui::Pos2,
    steps: i8,
}

/// The staff steps (a line to the space next to it) in moving `up` points where the staff
/// space is `space` points.
fn steps_of(up: f32, space: f32) -> i8 {
    (2.0 * up / space.max(1.0)).round().clamp(-21.0, 21.0) as i8
}

pub struct Viewer {
    fonts: Result<Fonts, String>,
    pub document: Option<Document>,
    /// Where the open score was read from, and where Save writes.
    pub path: Option<PathBuf>,
    pub selected: Option<NoteRef>,
    /// The note at the other end of a run, picked with Shift.
    pub until: Option<NoteRef>,
    /// The note being dragged.
    drag: Option<Drag>,
    /// What was last copied.
    pub clip: Option<Copied>,
    /// The selected note has just been written, so the next letter goes to the one after it.
    typed: bool,
    /// The length notes are written with while typing goes on.
    pen: Option<(NoteValue, u8)>,
    /// Bring the selected note into view on the next frame.
    pub reveal: bool,
    /// Draw one more frame after an edit.
    repaint: bool,
    /// The field for lyrics or chord symbols, while it is open.
    pub words: Option<Words>,
    /// What to do once the question about unsaved changes is answered.
    asking: Option<Leave>,
    /// The user chose to close without saving.
    closing: bool,
    #[cfg(target_os = "macos")]
    apple: crate::apple_events::AppleEvents,
    /// A drawn page and the pixel scale it was drawn at.
    pages: Vec<Option<(f32, egui::TextureHandle)>>,
    zoom: f32,
    pub message: String,
    pub lang: craft_i18n::Lang,
    pub store: SettingsStore<Prefs>,
    pub feedback: Feedback,
    pub keymap: Keymap,
    shortcuts: Option<ShortcutEditor>,
    pub tab: Tab,
    pub search: Option<Search>,
    new_score: Option<NewScoreDialog>,
    /// The title and composer being changed.
    info: Option<(String, String)>,
    /// The "Transpose" dialog, while it is open.
    transposing: Option<TransposeDialog>,
    /// The part the "Save a part" dialog has chosen, while it is open.
    pub(crate) check: Option<crate::check_window::CheckWindow>,
    /// Whether the list of changes is open.
    pub(crate) news: bool,
    /// The check for a new version, and what it found.
    pub(crate) updates: crate::update_window::Check,
    pub(crate) arrange: Option<crate::arrange_window::ArrangeWindow>,
    /// The name being typed for a new template.
    naming_template: Option<String>,
    exporting_part: Option<Option<usize>>,
    /// The part and whether page turns are added, while "Save a part as its own score" is open.
    saving_part: Option<(Option<usize>, bool)>,
    /// Where the page can be turned, worked out when the dialog was opened.
    turning: Option<TurnsDialog>,
    laying: Option<LyricsDialog>,
    /// Why the last file did not open, until the person closes the dialog that says it.
    failed: Option<String>,
    meter_dialog: Option<MeterDialog>,
    printing: Option<PrintDialog>,
    /// The paper and staff height being chosen.
    paging: Option<(Option<usize>, f32)>,
    keeper: Keeper,
    /// Copies of unsaved work an earlier run left, waiting to be asked about.
    left: Vec<recovery::Copy>,
    /// The answer of a print job that is being sent.
    pub sent: Option<mpsc::Receiver<Result<(), String>>>,
}

enum Leave {
    Close,
    Open(PathBuf),
    Show(Box<Document>),
}

/// Whether a command writes into the score's notes or measures.
fn changes_notes(command: &str) -> bool {
    let moves = matches!(
        command,
        "note.first" | "note.previous" | "note.next" | "note.extend_previous" | "note.extend_next" | "note.line_above" | "note.line_below"
    );
    (command.starts_with("note.") && !moves) || command.starts_with("measure.") || matches!(command, "edit.paste" | "score.transpose")
}

/// The note length a command chooses.
pub fn length_of(command: &str) -> Option<NoteValue> {
    LENGTHS.iter().find(|l| l.0 == command).map(|l| l.1)
}

/// A dashed note of the next length: a filled head from the quarter down, no stem on a whole
/// note. `space` is the distance between two staff lines.
fn draw_ghost(painter: &egui::Painter, middle: egui::Pos2, space: f32, colour: egui::Color32, length: NoteValue) {
    let (wide, high) = (0.65 * space, 0.48 * space);
    let head: Vec<egui::Pos2> = (0u8..=24)
        .map(|i| {
            let (sin, cos) = (f32::from(i) / 24.0 * std::f32::consts::TAU).sin_cos();
            middle + egui::vec2(wide * cos, high * sin)
        })
        .collect();
    let stem = [middle + egui::vec2(wide, 0.0), middle + egui::vec2(wide, -3.5 * space)];
    let line = egui::Stroke::new(1.5, colour);
    if !matches!(length, NoteValue::Whole | NoteValue::Half) {
        let pale = colour.gamma_multiply(0.4);
        painter.add(egui::Shape::convex_polygon(head.clone(), pale, egui::Stroke::NONE));
    }
    painter.extend(egui::Shape::dashed_line(&head, line, 3.0, 2.0));
    if length != NoteValue::Whole {
        painter.extend(egui::Shape::dashed_line(&stem, line, 3.0, 2.0));
    }
}

/// The list of parts in a dialog, with "All parts" first when `all` may be chosen.
fn part_choice(ui: &mut egui::Ui, lang: craft_i18n::Lang, id: &str, names: &[String], part: &mut Option<usize>, all: bool) {
    ui.horizontal(|ui| {
        let label = ui.label(tr(lang, "Part"));
        let shown = part
            .and_then(|i| names.get(i))
            .map_or_else(|| tr(lang, "All parts").to_owned(), Clone::clone);
        egui::ComboBox::from_id_salt(id)
            .selected_text(shown)
            .show_ui(ui, |ui| {
                if all {
                    ui.selectable_value(part, None, tr(lang, "All parts"));
                }
                for (i, name) in names.iter().enumerate() {
                    ui.selectable_value(part, Some(i), name);
                }
            })
            .response
            .labelled_by(label.id);
    });
}

/// What the "Transpose" dialog has chosen so far.
struct TransposeDialog {
    into_key: bool,
    semitones: i8,
    /// The key to go to, in sharps (positive) or flats (negative); its mode is the old key's.
    fifths: i8,
    minor: bool,
    way: Way,
    part: Option<usize>,
    whole: bool,
    /// The first and last measure, from 1, and how many there are.
    first: usize,
    last: usize,
    count: usize,
    /// What the choices above would leave out of range, for the choices it was worked out for.
    shown: Option<(Transposition, Result<Vec<String>, String>)>,
}

impl TransposeDialog {
    fn what(&self) -> Transposition {
        let by = if self.into_key {
            Move::ToKey {
                fifths: self.fifths,
                way: self.way,
            }
        } else {
            Move::Semitones(self.semitones)
        };
        Transposition {
            by,
            part: self.part,
            measures: (!self.whole).then(|| {
                (
                    self.first.saturating_sub(1),
                    self.last.saturating_sub(1).max(self.first.saturating_sub(1)),
                )
            }),
        }
    }
}

/// The text, language and verse a plan was made for.
type LyricsKey = (String, Language, u8);

/// What the "Lay out song words" dialog holds.
struct LyricsDialog {
    from: NoteRef,
    text: String,
    language: Language,
    verse: u8,
    /// Old words in the verse may be replaced.
    replace: bool,
    /// What the text, language and verse give; worked out again only when they change.
    shown: Option<(LyricsKey, Result<LyricsPlan, String>)>,
}

/// What the "Page turns" dialog shows.
struct TurnsDialog {
    found: Result<PageTurns, String>,
    /// The score has one part, so its breaks are the part's own.
    single: bool,
}

struct PrintDialog {
    printers: Vec<craft_print::Printer>,
    chosen: Option<String>,
    copies: u32,
    part: Option<usize>,
}

/// What "Share Tinta Office" copies. Nothing is sent: `ref=app` only lets the website tell a
/// shared link apart in its own page statistics.
const SHARE_URL: &str = "https://tintaoffice.com/?ref=app";

/// The desktop entry, the Flatpak id and Wayland's app id: docks use it to find the icon.
const APP_ID: &str = "io.github.stdenis1980.tintapartitura";

/// The window, taskbar and Alt-Tab icon. macOS takes the bundle's own `.icns`, which is on
/// Apple's grid: an empty icon leaves it alone, where none at all would show eframe's.
fn window_icon() -> egui::IconData {
    if cfg!(target_os = "macos") {
        return egui::IconData::default();
    }
    eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icons/tinta-partitura-256.png")).unwrap_or_else(|error| {
        log::warn!("window icon: {error}");
        egui::IconData::default()
    })
}

pub fn run(score: Option<PathBuf>) -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Tinta Partitura")
            .with_app_id(APP_ID)
            .with_icon(window_icon())
            .with_inner_size([1360.0, 900.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    // Before the event loop starts, so the Apple event that launched the app is caught.
    #[cfg(target_os = "macos")]
    let apple = crate::apple_events::AppleEvents::install();
    eframe::run_native(
        "Tinta Partitura",
        options,
        Box::new(move |creation| {
            let (store, problems) = settings::open();
            if let Some(dir) = store.dir() {
                crate::tinta_report::install(dir);
            }
            let prefs = store.get();
            let lang = prefs.general.lang();
            let keymap = settings::keymap(lang, craft_keymap::egui::platform(&creation.egui_ctx), prefs.shortcuts.clone());
            crate::bar::add_music_font(&creation.egui_ctx);
            let mut viewer = Viewer {
                fonts: Fonts::load().map_err(|e| e.to_string()),
                document: None,
                path: None,
                selected: None,
                clip: None,
                drag: None,
                until: None,
                typed: false,
                pen: None,
                reveal: false,
                repaint: false,
                words: None,
                asking: None,
                closing: false,
                #[cfg(target_os = "macos")]
                apple: {
                    apple.connect(&creation.egui_ctx);
                    apple
                },
                pages: Vec::new(),
                zoom: prefs.general.zoom.clamp(*ZOOM.start(), *ZOOM.end()),
                message: problems.join(" "),
                lang,
                store,
                feedback: Feedback::default(),
                keymap,
                shortcuts: None,
                tab: Tab::Home,
                search: None,
                new_score: None,
                info: None,
                transposing: None,
                exporting_part: None,
                saving_part: None,
                turning: None,
                laying: None,
                check: None,
                news: false,
                updates: Default::default(),
                arrange: None,
                naming_template: None,
                failed: None,
                meter_dialog: None,
                printing: None,
                paging: None,
                keeper: Keeper::default(),
                left: Vec::new(),
                sent: None,
            };
            if let Err(error) = &viewer.fonts {
                viewer.message.clone_from(error);
            }
            viewer.look_for_update_at_start();
            if let Some(path) = score {
                viewer.open(path);
            }
            if let Some(dir) = viewer.recovery_dir() {
                viewer.left = recovery::left_behind(&dir);
            }
            Ok(Box::new(viewer))
        }),
    )
    .map_err(|error| error.to_string())
}

impl Viewer {
    /// Makes the window follow settings that changed as a whole, such as after an import.
    pub fn apply_prefs(&mut self, ctx: &egui::Context) {
        let prefs = self.store.get();
        self.lang = prefs.general.lang();
        self.zoom = prefs.general.zoom.clamp(*ZOOM.start(), *ZOOM.end());
        self.keymap = settings::keymap(self.lang, craft_keymap::egui::platform(ctx), prefs.shortcuts.clone());
    }

    /// The question about error reports, over everything, until it is answered once. A build
    /// that cannot send reports never asks.
    fn report_question(&mut self, ctx: &egui::Context) {
        if !crate::tinta_report::available() || self.store.get().reports.consent.is_some() {
            return;
        }
        let lang = self.lang;
        let card = crate::tinta_consent_card::Card {
            lang: I18N.code(lang),
            app: "Tinta Partitura",
            accent: None,
            title: tr(lang, "Send error reports automatically?"),
            yes: tr(lang, "Yes, send reports"),
            no: tr(lang, "No"),
            rights: tr(
                lang,
                "Reports go to Tinta Office (report.tintaoffice.com, stored in the EU) and are deleted after 90 days. You can change this at any time on the Help tab and delete your reports from the server there. Details: tintaoffice.com/aviso-legal",
            ),
            log: false,
        };
        if let Some(answer) = crate::tinta_consent_card::ask(ctx, &card) {
            self.set_reports(|reports| reports.consent = Some(answer));
        }
    }

    /// Changes the choice about error reports and writes it at once, so it holds even if the app
    /// crashes a moment later.
    fn set_reports(&mut self, change: impl FnOnce(&mut settings::ReportsPrefs)) {
        self.store.update(|prefs| change(&mut prefs.reports));
        if let Err(error) = self.store.flush() {
            log::warn!("settings were not saved: {error}");
        }
    }

    fn export_settings(&mut self) {
        crate::tinta_report::idle();
        let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .set_file_name("tintapartitura-settings.json")
            .save_file()
        else {
            return;
        };
        let written = settings::export(&self.store).and_then(|text| std::fs::write(&path, text).map_err(|e| e.to_string()));
        self.message = match written {
            Ok(()) => fill(self.lang, "Saved {path}", "path", &path.display().to_string()),
            Err(error) => error,
        };
    }

    fn import_settings(&mut self, ctx: &egui::Context) {
        crate::tinta_report::idle();
        let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() else {
            return;
        };
        match settings::import(&mut self.store, &path) {
            Ok(()) => {
                self.apply_prefs(ctx);
                self.message = tr(self.lang, "Settings imported").to_owned();
            }
            Err(error) => self.message = fill(self.lang, "Could not import the settings: {error}", "error", &error),
        }
    }

    pub fn run(&mut self, ctx: &egui::Context, command: &str) {
        // At concert pitch the letters on the page are not the ones the file holds: no writing.
        if self.document.as_ref().is_some_and(Document::is_concert) && changes_notes(command) {
            self.message = tr(self.lang, "Concert pitch is for looking: switch it off to edit").to_owned();
            return;
        }
        match command {
            "file.new" => self.new_score = Some(NewScoreDialog::with_templates(self.templates())),
            "score.transpose" => self.open_transpose(),
            "score.page" => self.paging = self.document.as_ref().map(Document::page_setup),
            "score.info" => {
                self.info = self
                    .document
                    .as_ref()
                    .map(|d| (d.score().title.clone(), d.score().composer.clone()))
            }
            "measure.change_meter" => {
                if self.document.is_some() {
                    self.meter_dialog = Some(MeterDialog::new(self.selected.map_or(1, |n| n.measure + 1)));
                }
            }
            "file.open" => self.choose_and_open(),
            "measure.insert" | "measure.delete" => {
                if let (Some(note), Some(document)) = (self.selected, &mut self.document) {
                    let result = if command == "measure.insert" {
                        document.insert_measure(note.measure)
                    } else {
                        document.delete_measure(note.measure)
                    };
                    if self.edited(Some(result)) {
                        // The note is another one now: the start of the same place is picked.
                        let here = self.document.as_ref().and_then(|d| {
                            d.first_in(note.part, note.measure)
                                .or_else(|| d.first_in(note.part, note.measure.checked_sub(1)?))
                        });
                        self.select(here);
                    }
                }
            }
            "measure.add" => {
                let result = self.document.as_mut().map(Document::append_measure);
                self.edited(result);
            }
            "measure.remove" => {
                let result = self.document.as_mut().map(Document::remove_last_measure);
                self.edited(result);
            }
            "file.save" => {
                self.save(false);
            }
            "file.save_as" => {
                self.save(true);
            }
            "edit.undo" => self.history(false),
            "edit.redo" => self.history(true),
            "edit.copy" => self.copy(ctx),
            "edit.paste" => self.paste(),
            "note.extend_previous" => self.extend_selection(false),
            "note.extend_next" => self.extend_selection(true),
            "note.first" => {
                if let Some(note) = self.document.as_ref().and_then(|d| d.first_in(0, 0)) {
                    self.reveal = true;
                    self.select(Some(note));
                }
            }
            "note.previous" => self.step_selection(false),
            "note.next" => self.step_selection(true),
            "note.line_above" => self.step_line(true),
            "note.line_below" => self.step_line(false),
            "note.step_up" => self.change(PitchChange::Step(1)),
            "note.step_down" => self.change(PitchChange::Step(-1)),
            "note.octave_up" => self.change(PitchChange::Octave(1)),
            "note.octave_down" => self.change(PitchChange::Octave(-1)),
            "note.sharpen" => self.change(PitchChange::Semitone(1)),
            "note.flatten" => self.change(PitchChange::Semitone(-1)),
            "note.write_c" => self.write(Step::C),
            "note.write_d" => self.write(Step::D),
            "note.write_e" => self.write(Step::E),
            "note.write_f" => self.write(Step::F),
            "note.write_g" => self.write(Step::G),
            "note.write_a" => self.write(Step::A),
            "note.write_b" => self.write(Step::B),
            "note.chord_c" => self.add_to_chord(Step::C),
            "note.chord_d" => self.add_to_chord(Step::D),
            "note.chord_e" => self.add_to_chord(Step::E),
            "note.chord_f" => self.add_to_chord(Step::F),
            "note.chord_g" => self.add_to_chord(Step::G),
            "note.chord_a" => self.add_to_chord(Step::A),
            "note.chord_b" => self.add_to_chord(Step::B),
            "note.tie" => self.tie(),
            "note.repeat" => self.repeat(),
            "note.interval_2" => self.add_interval(2),
            "note.interval_3" => self.add_interval(3),
            "note.interval_4" => self.add_interval(4),
            "note.interval_5" => self.add_interval(5),
            "note.interval_6" => self.add_interval(6),
            "note.interval_7" => self.add_interval(7),
            "note.interval_8" => self.add_interval(8),
            "note.text" => self.type_words(ctx, Kind::Text),
            "note.tempo" => self.type_words(ctx, Kind::Tempo),
            "measure.rehearsal" => self.type_words(ctx, Kind::Rehearsal),
            "measure.ending_1" | "measure.ending_2" => {
                if let Some((first, last)) = self.passage() {
                    let number = if command == "measure.ending_1" { 1 } else { 2 };
                    let result = self.document.as_mut().map(|d| d.toggle_ending(first, last, number));
                    self.edited(result);
                }
            }
            "note.lyric" => self.type_words(ctx, Kind::Lyric),
            "note.chord_symbol" => self.type_words(ctx, Kind::Chord),
            "note.rest" => self.rest(),
            "note.triplet" => self.tuplet(3),
            "note.quintuplet" => self.tuplet(5),
            "note.sextuplet" => self.tuplet(6),
            "note.flip_stem" | "note.beam" => {
                if let (Some(note), Some(document)) = (self.selected, &mut self.document) {
                    let done = if command == "note.beam" {
                        document.toggle_beam(note)
                    } else {
                        document.flip_stem(note)
                    };
                    self.edited(Some(done));
                }
            }
            "note.grace" | "note.second_voice" => {
                if let (Some(note), Some(document)) = (self.selected, &mut self.document) {
                    let done = if command == "note.grace" {
                        document.toggle_grace(note)
                    } else {
                        document.toggle_voice(note)
                    };
                    match done {
                        Ok(at) => {
                            self.edited(Some(Ok(())));
                            self.select(Some(at));
                        }
                        Err(error) => {
                            self.edited(Some(Err(error)));
                        }
                    }
                }
            }
            "note.dot" => self.dot(),
            "note.delete" => self.delete(),
            "file.save_pdf" => self.export(None),
            "file.save_part_pdf" => self.exporting_part = Some(Some(0)),
            "file.save_part_score" => self.saving_part = Some((Some(0), true)),
            "score.page_turns" => self.open_page_turns(),
            "note.lay_lyrics" => {
                if let Some(from) = self.selected {
                    self.laying = Some(LyricsDialog {
                        from,
                        text: String::new(),
                        language: Language::Auto,
                        verse: 1,
                        replace: false,
                        shown: None,
                    });
                }
            }
            "file.save_all_parts" => self.export_all_parts(),
            "score.check" => self.show_check(),
            "note.spread_chords" => self.show_arrange(false),
            "note.combine_parts" => self.show_arrange(true),
            "measure.letters_every_8" => self.letter_rehearsals(Some(8)),
            "measure.letters_at_double_bars" => self.letter_rehearsals(None),
            "file.save_template" => self.naming_template = self.document.as_ref().map(|d| d.title.clone()),
            "file.print" => self.show_print(),
            "view.zoom_in" => self.set_zoom(self.zoom * ZOOM_STEP),
            "view.zoom_out" => self.set_zoom(self.zoom / ZOOM_STEP),
            "view.actual_size" => self.set_zoom(1.0),
            _ if command.starts_with("view.theme.") => {
                let theme = command.trim_start_matches("view.theme.").to_owned();
                self.store.update(|prefs| prefs.general.theme = theme);
            }
            _ if command.starts_with("view.mode.") => {
                let mode = command.trim_start_matches("view.mode.").to_owned();
                self.store.update(|prefs| prefs.general.mode = mode);
            }
            "note.slur" => {
                if let Some(note) = self.selected {
                    let result = self.document.as_mut().map(|d| d.slur(note));
                    self.edited(result);
                }
            }
            "note.unslur" => {
                if let Some(note) = self.selected {
                    let result = self.document.as_mut().map(|d| d.unslur(note));
                    self.edited(result);
                }
            }
            "note.crescendo" | "note.diminuendo" => {
                if let Some(note) = self.selected {
                    let result = self.document.as_mut().map(|d| d.toggle_hairpin(note, command == "note.crescendo"));
                    self.edited(result);
                }
            }
            "note.line_8va" | "note.line_8vb" | "note.pedal_line" => {
                if let Some(note) = self.selected {
                    let kind = match command {
                        "note.line_8va" => LineKind::OctaveUp,
                        "note.line_8vb" => LineKind::OctaveDown,
                        _ => LineKind::Pedal,
                    };
                    // Over a passage picked with Shift, from whichever end comes first.
                    let other = self.until.map_or(note.measure, |n| n.measure);
                    let from = if other < note.measure {
                        self.document.as_ref().and_then(|d| d.first_in(note.part, other))
                    } else {
                        None
                    };
                    let result = self
                        .document
                        .as_mut()
                        .map(|d| d.toggle_line(from.unwrap_or(note), other.max(note.measure), kind));
                    self.edited(result);
                }
            }
            "measure.repeat_start" | "measure.repeat_end" => {
                if let Some(note) = self.selected {
                    let forward = command == "measure.repeat_start";
                    let result = self.document.as_mut().map(|d| d.toggle_repeat(note.measure, forward));
                    self.edited(result);
                }
            }
            "measure.double_bar" | "measure.segno" | "measure.coda" => {
                if let Some(note) = self.selected {
                    let result = self.document.as_mut().map(|d| match command {
                        "measure.double_bar" => d.toggle_double_bar(note.measure),
                        _ => d.toggle_sign(note.measure, command == "measure.coda"),
                    });
                    self.edited(result);
                }
            }
            "measure.system_break" | "measure.page_break" => {
                if let Some(note) = self.selected {
                    let page = command == "measure.page_break";
                    let result = self.document.as_mut().map(|d| d.toggle_break(note.measure, page));
                    self.edited(result);
                }
            }
            _ if command.starts_with("note.mark_") => {
                if let Some(note) = self.selected {
                    let mark = command.trim_start_matches("note.mark_");
                    let run = self.range();
                    let result = self.document.as_mut().map(|d| match run {
                        Some((a, b)) => d.toggle_marks(a, b, mark),
                        None => d.toggle_mark(note, mark),
                    });
                    self.edited(result);
                }
            }
            _ if command.starts_with("note.dynamic_") => {
                if let Some(note) = self.selected {
                    let mark = command.trim_start_matches("note.dynamic_");
                    let result = self.document.as_mut().map(|d| d.set_dynamic(note, Some(mark)));
                    self.edited(result);
                }
            }
            "view.page" | "view.strip" => self.set_strip(command == "view.strip"),
            "view.concert" => {
                if let Some(document) = &mut self.document {
                    let concert = !document.is_concert();
                    match document.set_concert(concert) {
                        Ok(true) => {
                            self.message = if concert {
                                tr(self.lang, "Concert pitch: as the instruments sound").to_owned()
                            } else {
                                String::new()
                            };
                            self.redraw();
                        }
                        Ok(false) => self.message = tr(self.lang, "No instrument of this score transposes").to_owned(),
                        Err(error) => self.message = error.to_string(),
                    }
                }
            }
            "view.keys" => {
                self.store.update(|prefs| prefs.general.key_strip = !prefs.general.key_strip);
            }
            "view.parts" => {
                self.store.update(|prefs| prefs.general.parts_panel = !prefs.general.parts_panel);
            }
            "view.properties" => {
                self.store
                    .update(|prefs| prefs.general.properties_panel = !prefs.general.properties_panel);
            }

            "app.whats_new" => self.news = true,
            "app.check_updates" => self.updates.state.check(true),
            "app.updates_at_start" => {
                self.store.update(|prefs| prefs.updates.at_start = !prefs.updates.at_start);
            }
            "app.search" => self.search = Some(Search::default()),
            "app.shortcuts" => self.shortcuts = Some(ShortcutEditor::default()),
            "app.export_settings" => self.export_settings(),
            "app.import_settings" => self.import_settings(ctx),
            "app.feedback" => self.feedback.request(),
            "app.error_reports" => {
                let on = self.store.get().reports.consent != Some(true);
                self.set_reports(|reports| reports.consent = Some(on));
            }
            "app.forget_reports" => {
                self.set_reports(settings::ReportsPrefs::forget);
                self.message = tr(self.lang, "Deletion requested: it completes the next time the app is online.").to_owned();
            }
            "app.share" => {
                ctx.copy_text(SHARE_URL.to_owned());
                self.message = tr(
                    self.lang,
                    "Link to Tinta Office copied. Paste it in a message or an e-mail to share it.",
                )
                .to_owned();
            }
            _ => {
                if let Some(&(_, value)) = LENGTHS.iter().find(|l| l.0 == command) {
                    self.set_length(value, 0);
                }
            }
        }
    }

    /// The command whose key was pressed this frame, the key taken from the input.
    fn pressed(&self, ui: &egui::Ui) -> Option<&'static str> {
        let platform = self.keymap.platform();
        ui.input_mut(|input| {
            for (index, event) in input.events.iter().enumerate() {
                // The system's copy, cut and paste arrive as events of their own, in place of
                // their keys.
                let command = egui::Modifiers::COMMAND;
                let (key, modifiers) = match event {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => (*key, *modifiers),
                    egui::Event::Copy => (egui::Key::C, command),
                    egui::Event::Cut => (egui::Key::X, command),
                    egui::Event::Paste(_) => (egui::Key::V, command),
                    _ => continue,
                };
                let found = COMMANDS.iter().find(|(id, ..)| {
                    // Arrows scroll the pages until a note is chosen.
                    if id.starts_with("note.") && *id != "note.first" && self.selected.is_none() {
                        return false;
                    }
                    self.keymap
                        .bindings(&CommandRef::new(*id))
                        .iter()
                        .any(|binding| craft_keymap::egui::matches(&binding.trigger.chord, key, &modifiers, platform))
                });
                if let Some(&(id, ..)) = found {
                    input.events.remove(index);
                    return Some(id);
                }
            }
            None
        })
    }

    fn shortcut_dialog(&mut self, ctx: &egui::Context) {
        let Some(editor) = &mut self.shortcuts else { return };
        let (open, changed) = editor.show(ctx, &mut self.keymap, self.lang);
        if !open {
            self.shortcuts = None;
        }
        if changed {
            let overrides = self.keymap.overrides().clone();
            self.store.update(|prefs| prefs.shortcuts = overrides);
        }
    }

    /// Opens `path`, after asking about changes that would be lost.
    fn open(&mut self, path: PathBuf) {
        if self.document.as_ref().is_some_and(Document::is_modified) {
            self.asking = Some(Leave::Open(path));
        } else {
            self.load(path);
        }
    }

    fn load(&mut self, path: PathBuf) {
        match Document::open(&path) {
            Ok(document) => {
                self.message.clear();
                self.document = Some(document);
                self.remember(&path);
                self.path = Some(path);
                self.select(None);
                self.as_chosen();
                self.redraw();
            }
            Err(error) => {
                self.message = fill(self.lang, "Could not open the file: {error}", "error", &error.to_string());
                // Said in a window of its own: a line at the foot is easy to miss.
                self.failed = Some(self.message.clone());
            }
        }
    }

    fn remember(&mut self, path: &Path) {
        let whole = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        self.store.update(|prefs| prefs.general.remember(&whole));
    }

    fn recovery_dir(&self) -> Option<PathBuf> {
        self.store.dir().map(|dir| dir.join("recovery"))
    }

    /// Copies unsaved work aside, and drops the copy once there is none.
    fn keep_copy(&mut self, ctx: &egui::Context) {
        let Some(dir) = self.recovery_dir() else { return };
        let Some(document) = self.document.as_mut().filter(|d| d.is_modified()) else {
            self.keeper.clear();
            return;
        };
        let (revision, now) = (document.revision(), std::time::Instant::now());
        if self.keeper.due(revision, now) {
            let kept = document.bytes().map_err(|e| e.to_string()).and_then(|bytes| {
                self.keeper
                    .keep(&dir, &bytes, self.path.as_deref(), revision, now)
                    .map_err(|e| e.to_string())
            });
            if let Err(error) = kept {
                log::warn!("no copy of the unsaved work was kept: {error}");
            }
        }
        // The window may get no more events while the person reads: wake up for the next copy.
        ctx.request_repaint_after(recovery::EVERY);
    }

    /// Asks about the newest copy an earlier run left behind.
    fn recovery_dialog(&mut self, ctx: &egui::Context) {
        // Never over a score in use: restoring would take its place.
        if self.document.as_ref().is_some_and(Document::is_modified) {
            return;
        }
        let Some(copy) = self.left.first() else { return };
        let lang = self.lang;
        let opened = copy.opened();
        let (mut restore, mut delete, mut later) = (false, false, false);
        let response = egui::Modal::new(egui::Id::unique("recovery")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(tr(lang, "Restore unsaved work?"));
            ui.label(tr(lang, "The program closed before this score was saved."));
            if let Some(path) = &opened {
                ui.label(path.display().to_string());
            }
            ui.horizontal(|ui| {
                restore = ui.button(tr(lang, "Restore")).clicked();
                delete = ui.button(tr(lang, "Delete the copy")).clicked();
                later = ui.button(tr(lang, "Ask later")).clicked();
            });
        });
        if restore {
            self.restore();
        } else if delete {
            self.left.remove(0).remove();
        } else if later || response.should_close() {
            self.left.clear();
        }
    }

    fn restore(&mut self) {
        if self.left.is_empty() {
            return;
        }
        let copy = self.left.remove(0);
        let opened = copy.opened();
        let title = opened
            .as_deref()
            .and_then(Path::file_stem)
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let restored = copy
            .score()
            .map_err(|e| e.to_string())
            .and_then(|bytes| Document::restored(bytes, title, opened.clone()).map_err(|e| e.to_string()));
        match restored {
            Ok(document) => {
                self.message.clear();
                self.keeper.adopt(copy, document.revision());
                self.document = Some(document);
                self.path = opened;
                self.select(None);
                self.as_chosen();
                self.redraw();
            }
            // The copy stays for another try.
            Err(error) => self.failed = Some(fill(self.lang, "Could not open the file: {error}", "error", &error)),
        }
    }

    fn failure_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let Some(text) = &self.failed else { return };
        let mut close = false;
        let response = egui::Modal::new(egui::Id::unique("could not open")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(text);
            close = ui.button(tr(lang, "Close")).clicked();
            close |= ui.input(|input| input.key_pressed(egui::Key::Enter));
        });
        if close || response.should_close() {
            self.failed = None;
        }
    }

    /// Puts a new score in the window, ready for the first note.
    fn show_new(&mut self, document: Document) {
        let first = document.neighbour(None, true);
        self.document = Some(document);
        self.as_chosen();
        self.path = None;
        self.message.clear();
        self.select(first);
        self.reveal = true;
        self.redraw();
    }

    /// Opens the dialog over what is selected, or the whole score.
    fn open_transpose(&mut self) {
        let Some(document) = &self.document else { return };
        let count = document.measures(0).len().max(1);
        let (first, last, whole) = match (self.selected, self.until) {
            (Some(a), Some(b)) => (a.measure.min(b.measure), a.measure.max(b.measure), false),
            _ => (0, count - 1, true),
        };
        let (fifths, minor) = document.key_at(0, first).unwrap_or((0, false));
        self.transposing = Some(TransposeDialog {
            into_key: true,
            semitones: 2,
            fifths,
            minor,
            way: Way::Nearest,
            part: None,
            whole,
            first: first + 1,
            last: last + 1,
            count,
            shown: None,
        });
    }

    fn transpose_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let names = self.part_names();
        let ranges = self.store.get().ranges.clone();
        let (Some(dialog), Some(document)) = (&mut self.transposing, &self.document) else {
            return;
        };
        let (mut done, mut cancel) = (false, false);
        let what = dialog.what();
        // What the choices would leave out of range is worked out again only when they change.
        if dialog.shown.as_ref().is_none_or(|(old, _)| *old != what) {
            let warnings = document
                .transposition_warnings(lang, &ranges, &what)
                .map(|issues| issues.into_iter().map(|i| i.text).collect::<Vec<_>>())
                .map_err(|e| e.to_string());
            dialog.shown = Some((what.clone(), warnings));
        }
        let key_now = document
            .key_at(dialog.part.unwrap_or(0), dialog.first.saturating_sub(1))
            .unwrap_or((0, false));
        let response = egui::Modal::new(egui::Id::unique("transpose")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(tr(lang, "Transpose"));
            if names.len() > 1 {
                part_choice(ui, lang, "transposed part", &names, &mut dialog.part, true);
            }
            ui.horizontal(|ui| {
                ui.selectable_value(&mut dialog.into_key, true, tr(lang, "Into a key"));
                ui.selectable_value(&mut dialog.into_key, false, tr(lang, "By semitones"));
            });
            if dialog.into_key {
                let now = format!(
                    "{} {}",
                    keys::tonic(key_now.0, key_now.1),
                    tr(lang, if key_now.1 { "minor" } else { "major" })
                );
                ui.label(fill(lang, "From {key}", "key", &now));
                // The new key has the mode of the old one.
                dialog.minor = key_now.1;
                ui.horizontal(|ui| {
                    let label = ui.label(tr(lang, "Into"));
                    let name = |f: i8| {
                        format!(
                            "{} {}",
                            keys::tonic(f, dialog.minor),
                            tr(lang, if dialog.minor { "minor" } else { "major" })
                        )
                    };
                    egui::ComboBox::from_id_salt("transpose key")
                        .selected_text(name(dialog.fifths))
                        .show_ui(ui, |ui| {
                            for f in -7..=7 {
                                let signs = match f {
                                    0 => String::new(),
                                    f if f > 0 => format!("  {f}♯"),
                                    f => format!("  {}♭", -f),
                                };
                                ui.selectable_value(&mut dialog.fifths, f, format!("{}{signs}", name(f)));
                            }
                        })
                        .response
                        .labelled_by(label.id);
                });
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut dialog.way, Way::Up, tr(lang, "Up"));
                    ui.selectable_value(&mut dialog.way, Way::Down, tr(lang, "Down"));
                    ui.selectable_value(&mut dialog.way, Way::Nearest, tr(lang, "The nearer way"));
                });
            } else {
                ui.horizontal(|ui| {
                    let label = ui.label(tr(lang, "Semitones"));
                    ui.add(egui::DragValue::new(&mut dialog.semitones).range(-12..=12))
                        .labelled_by(label.id);
                });
                ui.label(egui::RichText::new(tr(lang, "Up with a positive number, down with a negative one.")).weak());
            }
            ui.checkbox(&mut dialog.whole, tr(lang, "The whole score"));
            if !dialog.whole {
                ui.horizontal(|ui| {
                    let label = ui.label(tr(lang, "From measure"));
                    let count = dialog.count;
                    ui.add(egui::DragValue::new(&mut dialog.first).range(1..=count))
                        .labelled_by(label.id);
                    let label = ui.label(tr(lang, "to"));
                    let first = dialog.first;
                    ui.add(egui::DragValue::new(&mut dialog.last).range(first..=count))
                        .labelled_by(label.id);
                });
                dialog.last = dialog.last.max(dialog.first);
            }
            ui.separator();
            match dialog.shown.as_ref().map(|(_, w)| w) {
                Some(Err(error)) => {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                Some(Ok(warnings)) if !warnings.is_empty() => {
                    ui.label(egui::RichText::new(tr(lang, "Out of range or broken after the move:")).strong());
                    for text in warnings.iter().take(6) {
                        ui.label(format!("⚠ {text}"));
                    }
                    if warnings.len() > 6 {
                        ui.label(fill(lang, "and {count} more", "count", &(warnings.len() - 6).to_string()));
                    }
                }
                _ => {
                    ui.label(egui::RichText::new(tr(lang, "Every note stays in the range of its instrument.")).weak());
                }
            }
            ui.horizontal(|ui| {
                done = ui.button(tr(lang, "Done")).clicked();
                cancel = ui.button(tr(lang, "Cancel")).clicked();
            });
            done |= ui.input(|input| input.key_pressed(egui::Key::Enter));
        });
        if done {
            if let Some(dialog) = self.transposing.take() {
                let result = self.document.as_mut().map(|d| d.transpose_by(&dialog.what()));
                self.edited(result);
            }
        } else if cancel || response.should_close() {
            self.transposing = None;
        }
    }

    fn info_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let Some((title, composer)) = &mut self.info else { return };
        let (mut done, mut cancel) = (false, false);
        let response = egui::Modal::new(egui::Id::unique("title and composer")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(tr(lang, "Title and composer"));
            egui::Grid::new("title and composer fields")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    for (label, text) in [(tr(lang, "Title"), title), (tr(lang, "Composer"), composer)] {
                        let label = ui.label(label);
                        ui.add(egui::TextEdit::singleline(text).desired_width(280.0)).labelled_by(label.id);
                        ui.end_row();
                    }
                });
            ui.horizontal(|ui| {
                done = ui.button(tr(lang, "Done")).clicked();
                cancel = ui.button(tr(lang, "Cancel")).clicked();
            });
            done |= ui.input(|input| input.key_pressed(egui::Key::Enter));
        });
        if done {
            if let Some((title, composer)) = self.info.take() {
                let result = self
                    .document
                    .as_mut()
                    .map(|d| d.set_title(&title).and_then(|()| d.set_composer(&composer)));
                self.edited(result);
            }
        } else if cancel || response.should_close() {
            self.info = None;
        }
    }

    fn page_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let Some((paper, staff)) = &mut self.paging else { return };
        let (mut done, mut cancel) = (false, false);
        let response = egui::Modal::new(egui::Id::unique("page setup")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading(tr(lang, "Page setup"));
            egui::Grid::new("page setup fields")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    let label = ui.label(tr(lang, "Paper"));
                    let name = |i: Option<usize>| tr(lang, i.and_then(|i| PAPERS.get(i)).map_or("As in the file", |p| p.1));
                    egui::ComboBox::from_id_salt("paper")
                        .selected_text(name(*paper))
                        .show_ui(ui, |ui| {
                            for i in 0..PAPERS.len() {
                                ui.selectable_value(paper, Some(i), name(Some(i)));
                            }
                        })
                        .response
                        .labelled_by(label.id);
                    ui.end_row();
                    let label = ui.label(tr(lang, "Staff height, mm"));
                    ui.add(egui::DragValue::new(staff).range(STAFF_MM).speed(0.05).fixed_decimals(1))
                        .labelled_by(label.id);
                    ui.end_row();
                });
            ui.horizontal(|ui| {
                done = ui.button(tr(lang, "Done")).clicked();
                cancel = ui.button(tr(lang, "Cancel")).clicked();
            });
            done |= ui.input(|input| input.key_pressed(egui::Key::Enter));
        });
        if done {
            if let Some((paper, staff)) = self.paging.take() {
                let result = self.document.as_mut().map(|d| d.set_page(paper, Some(staff)));
                self.edited(result);
            }
        } else if cancel || response.should_close() {
            self.paging = None;
        }
    }

    fn meter_change_dialog(&mut self, ctx: &egui::Context) {
        let (Some(dialog), Some(document)) = (&mut self.meter_dialog, &self.document) else {
            self.meter_dialog = None;
            return;
        };
        match dialog.show(ctx, self.lang, document) {
            MeterAnswer::Open => {}
            MeterAnswer::Cancel => self.meter_dialog = None,
            MeterAnswer::Apply(args) => {
                self.meter_dialog = None;
                let result = args.build().and_then(|change| {
                    self.document
                        .as_mut()
                        .map_or(Ok(()), |d| d.change_meter(&change).map(|_| ()).map_err(|e| e.to_string()))
                });
                match result {
                    Ok(()) => {
                        self.edited(Some(Ok(())));
                    }
                    Err(error) => self.message = error,
                }
            }
        }
    }

    fn new_score_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.new_score else { return };
        match dialog.show(ctx, self.lang) {
            Answer::Open => {}
            Answer::Cancel => self.new_score = None,
            Answer::Create(xml) => {
                self.new_score = None;
                self.take_new(Document::new_score(xml));
            }
            Answer::FromTemplate {
                name,
                title,
                composer,
                measures,
            } => {
                self.new_score = None;
                if let Some(dir) = self.template_dir() {
                    let made = templates::read(&dir, &name).and_then(|score| Document::from_template(score, measures, &title, &composer));
                    self.take_new(made);
                }
            }
            Answer::Forget(name) => {
                if let Some(dir) = self.store.dir().map(|dir| dir.join("templates")) {
                    match templates::remove(&dir, &name) {
                        Ok(()) => dialog.forget(&name),
                        Err(error) => self.message = error.to_string(),
                    }
                }
            }
        }
    }

    fn letter_rehearsals(&mut self, every: Option<u32>) {
        match self.document.as_mut().map(|d| d.letter_rehearsals(every)) {
            Some(Ok(0)) => {
                let why = if every.is_some() {
                    "The score is too short for that."
                } else {
                    "The score has no double bar lines."
                };
                self.message = tr(self.lang, why).to_owned();
            }
            Some(result) => {
                self.edited(Some(result.map(drop)));
            }
            None => {}
        }
    }

    /// Shows the score just set up, after asking about one with unsaved changes.
    fn take_new(&mut self, made: Result<Document, tintapartitura::Error>) {
        match made {
            Ok(document) if self.document.as_ref().is_some_and(Document::is_modified) => {
                self.asking = Some(Leave::Show(Box::new(document)));
            }
            Ok(document) => self.show_new(document),
            Err(error) => self.message = error.to_string(),
        }
    }

    fn template_dir(&self) -> Option<PathBuf> {
        self.store.dir().map(|dir| dir.join("templates"))
    }

    fn templates(&self) -> Vec<String> {
        self.template_dir().map(|dir| templates::list(&dir)).unwrap_or_default()
    }

    fn name_template_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let Some(name) = &mut self.naming_template else { return };
        let (mut done, mut cancel) = (false, false);
        let response = egui::Modal::new(egui::Id::unique("save as template")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.heading(tr(lang, "Save as template"));
            ui.label(tr(lang, "Keeps the instruments, key, time signature and page, without the music."));
            let label = ui.label(tr(lang, "Name"));
            let field = ui
                .add(egui::TextEdit::singleline(name).desired_width(320.0).char_limit(60))
                .labelled_by(label.id);
            // Enter in the field saves; the one that opened the window does not.
            let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if ui.memory(|m| m.focused()).is_none() {
                field.request_focus();
            }
            ui.horizontal(|ui| {
                done = ui
                    .add_enabled(!name.trim().is_empty(), egui::Button::new(tr(lang, "Save")))
                    .clicked();
                cancel = ui.button(tr(lang, "Cancel")).clicked();
            });
            done |= entered && !name.trim().is_empty();
        });
        if done {
            let name = self.naming_template.take().unwrap_or_default();
            if let (Some(document), Some(dir)) = (&self.document, self.template_dir()) {
                self.message = match document.template().and_then(|score| templates::save(&dir, &name, &score)) {
                    Ok(()) => fill(lang, "Saved {path}", "path", name.trim()),
                    Err(error) => error.to_string(),
                };
            }
        } else if cancel || response.should_close() {
            self.naming_template = None;
        }
    }

    /// Shows a newly taken document as pages or as one line, as last chosen.
    fn as_chosen(&mut self) {
        let strip = self.store.get().general.strip;
        let Some(document) = &mut self.document else { return };
        if let Err(error) = document.set_strip(strip) {
            self.message = tintapartitura::describe(self.lang, &error);
        }
    }

    fn redraw(&mut self) {
        let count = self.document.as_ref().map_or(0, Document::page_count);
        self.pages = std::iter::repeat_with(|| None).take(count).collect();
    }

    /// The two ends of the run picked, when more than one note is.
    pub fn range(&self) -> Option<(NoteRef, NoteRef)> {
        Some((self.selected?, self.until.filter(|n| Some(*n) != self.selected)?))
    }

    fn copy(&mut self, ctx: &egui::Context) {
        let (Some(note), Some((first, last)), Some(document)) = (self.selected, self.passage(), &self.document) else {
            return;
        };
        // A run of whole measures is copied as measures: words and lines come with them.
        let copied = match self.range().filter(|(a, b)| !document.whole_measures(*a, *b)) {
            Some((a, b)) => document.copy_notes(a, b).map(Copied::Notes),
            None => document.copy_measures(note.part, first, last).map(Copied::Measures),
        };
        match copied {
            Ok(copied) => {
                self.clip = Some(copied);
                // The system reports a paste only when its clipboard holds text.
                ctx.copy_text(tr(self.lang, "Measure").to_owned());
            }
            Err(error) => {
                self.edited(Some(Err(error)));
            }
        }
    }

    fn paste(&mut self) {
        let (Some(note), Some((first, _)), Some(copied)) = (self.selected, self.passage(), self.clip.clone()) else {
            return;
        };
        // Notes go from the earlier end of what is selected.
        let start = match (self.range(), &self.document) {
            (Some((a, b)), Some(document)) => document.run(a, b).first().copied().unwrap_or(note),
            _ => note,
        };
        let result = self.document.as_mut().map(|d| match &copied {
            Copied::Measures(clip) => d.paste_measures(note.part, first, clip),
            Copied::Notes(phrase) => d.paste_notes(start, phrase),
        });
        if self.edited(result) && matches!(copied, Copied::Notes(_)) {
            self.select(Some(start));
        }
    }

    /// Takes the next note or rest of the part into the run, or the one before.
    fn extend_selection(&mut self, forward: bool) {
        let (Some(document), Some(selected)) = (&self.document, self.selected) else {
            return;
        };
        let mut end = self.until.unwrap_or(selected);
        // The other notes of a chord add nothing: step on until the run changes.
        let before = document.run(selected, end);
        while let Some(next) = document
            .neighbour(Some(end), forward)
            .filter(|n| n.part == selected.part && *n != end)
        {
            end = next;
            if document.run(selected, end) != before {
                self.reveal = true;
                self.until = Some(end);
                self.typed = false;
                break;
            }
        }
    }

    fn change(&mut self, change: PitchChange) {
        if let Some((a, b)) = self.range() {
            let result = self.document.as_mut().map(|d| d.change_pitches(a, b, change));
            self.edited(result);
            return;
        }
        let result = match (&mut self.document, self.selected) {
            (Some(document), Some(note)) => Some(document.change_pitch(note, change)),
            _ => None,
        };
        self.edited(result);
    }

    /// Lays the pages out again after an edit, or says why it could not be made.
    pub fn edited(&mut self, result: Option<Result<(), tintapartitura::Error>>) -> bool {
        match result {
            Some(Ok(())) => {
                self.message.clear();
                self.reveal = true;
                self.redraw();
                // The mark follows the note at once, not at the next event.
                self.repaint = true;
                // A note that left its chord may have been the last of its measure.
                if self
                    .selected
                    .is_some_and(|n| self.document.as_ref().is_none_or(|d| d.name_of(n).is_none()))
                {
                    self.selected = None;
                }
                if self
                    .until
                    .is_some_and(|n| self.selected.is_none() || self.document.as_ref().is_none_or(|d| d.name_of(n).is_none()))
                {
                    self.until = None;
                }
                true
            }
            Some(Err(error)) => {
                self.message = fill(
                    self.lang,
                    "Could not change the score: {error}",
                    "error",
                    &tintapartitura::describe(self.lang, &error),
                );
                false
            }
            None => false,
        }
    }

    fn set_length(&mut self, value: NoteValue, dots: u8) {
        let result = match (&mut self.document, self.selected) {
            (Some(document), Some(note)) => Some(document.set_length(note, value, dots)),
            _ => None,
        };
        // While writing on, a length the typed note has no room for is still the next one's.
        if self.edited(result) || self.typed {
            self.pen = Some((value, dots));
        }
    }

    fn dot(&mut self) {
        let name = self.selected.and_then(|n| self.document.as_ref()?.name_of(n));
        if let Some((value, dots)) = name.and_then(|n| n.length) {
            self.set_length(value, u8::from(dots == 0));
        }
    }

    /// After a note was typed, moves on to where the next one goes; `false` if there is
    /// nowhere to go.
    fn advance(&mut self) -> bool {
        if !self.typed {
            return true;
        }
        let (Some(from), Some(document)) = (self.selected, &mut self.document) else {
            return false;
        };
        let longer = document.next_written(from).is_none();
        let next = match document.move_on(from) {
            Ok(next) => next,
            Err(error) => return self.edited(Some(Err(error))),
        };
        if longer && !self.edited(Some(Ok(()))) {
            return false;
        }
        let Some(next) = next else { return false };
        self.selected = Some(next);
        self.typed = false;
        true
    }

    /// The length to write with at `note`: the one in hand, or quarters in an empty measure,
    /// which is not to be filled whole before a length is chosen.
    fn length_at(&self, note: NoteRef) -> (Option<(NoteValue, u8)>, bool) {
        let name = self.document.as_ref().and_then(|d| d.name_of(note));
        let empty = name.is_some_and(|n| n.rest && n.length.is_none());
        (self.pen.or(empty.then_some((NoteValue::Quarter, 0))), empty)
    }

    /// Something was typed at the selected note: the next letter goes after it.
    fn entered(&mut self) {
        self.typed = true;
        let name = self.selected.and_then(|n| self.document.as_ref()?.name_of(n));
        // A triplet's notes are thirds; what follows it keeps the length in hand.
        if let Some(name) = name.filter(|n| !n.tuplet) {
            self.pen = name.length;
        }
    }

    fn write(&mut self, step: Step) {
        self.until = None;
        if !self.advance() {
            return;
        }
        let Some(note) = self.selected else { return };
        let (length, empty) = self.length_at(note);
        let Some(document) = &mut self.document else { return };
        let mut result = document.write(note, step, length);
        if result.is_err() && self.pen.is_none() && empty {
            result = document.write(note, step, None);
        }
        if self.edited(Some(result)) {
            self.entered();
        }
    }

    fn rest(&mut self) {
        if !self.advance() {
            return;
        }
        let Some(note) = self.selected else { return };
        let (length, _) = self.length_at(note);
        let result = self.document.as_mut().map(|d| d.write_rest(note, length));
        if self.edited(result) {
            self.entered();
        }
    }

    fn tuplet(&mut self, actual: u32) {
        let Some(note) = self.selected else { return };
        let (length, empty) = self.length_at(note);
        // Of an empty measure, the group takes one beat rather than all of it.
        if let (true, Some((value, dots)), Some(document)) = (empty, length, &mut self.document) {
            let result = document.set_length(note, value, dots);
            if !self.edited(Some(result)) {
                return;
            }
        }
        let result = self.document.as_mut().map(|d| d.tuplet(note, actual));
        if self.edited(result) {
            // A note stays as the first of the group, so typing goes on to the second.
            self.typed = self.document.as_ref().and_then(|d| d.name_of(note)).is_some_and(|n| !n.rest);
        }
    }

    fn add_to_chord(&mut self, step: Step) {
        let Some(note) = self.selected else { return };
        if self.document.as_ref().and_then(|d| d.name_of(note)).is_some_and(|n| n.rest) {
            self.write(step);
            return;
        }
        let result = self.document.as_mut().map(|d| d.add_to_chord(note, step));
        self.moved_to(result);
    }

    /// The note, chord or run selected, written again after itself; the copy is selected, so
    /// that the key can be pressed again.
    fn repeat(&mut self) {
        let Some(note) = self.selected else { return };
        let (a, b) = self.range().unwrap_or((note, note));
        let Some(result) = self.document.as_mut().map(|d| d.repeat_notes(a, b)) else {
            return;
        };
        match result {
            Ok((start, end)) => {
                self.edited(Some(Ok(())));
                self.reveal = true;
                self.select(Some(start));
                self.until = (end != start).then_some(end);
            }
            Err(error) => {
                self.edited(Some(Err(error)));
            }
        }
    }

    fn add_interval(&mut self, interval: u8) {
        let Some(note) = self.selected else { return };
        let result = self.document.as_mut().map(|d| d.add_interval(note, interval));
        self.moved_to(result);
    }

    fn tie(&mut self) {
        let (Some(document), Some(note)) = (&mut self.document, self.selected) else {
            return;
        };
        // A tie from the last note needs a measure to go to.
        let at_end = document.next_written(note).is_none() && !document.ties(note).0;
        if at_end && document.name_of(note).is_some_and(|n| !n.rest) {
            let result = document.append_measure();
            if !self.edited(Some(result)) {
                return;
            }
        }
        let result = self.document.as_mut().map(|d| d.tie(note));
        self.moved_to(result);
    }

    /// After an edit that leaves another note to go on from.
    fn moved_to(&mut self, result: Option<Result<NoteRef, tintapartitura::Error>>) {
        let to = result.as_ref().and_then(|r| r.as_ref().ok().copied());
        if let Some(to) = to {
            self.selected = Some(to);
        }
        if self.edited(result.map(|r| r.map(|_| ()))) {
            self.entered();
        }
    }

    fn delete(&mut self) {
        if let Some((a, b)) = self.range() {
            let start = self.document.as_ref().and_then(|d| d.run(a, b).first().copied());
            let result = self.document.as_mut().map(|d| d.delete_notes(a, b));
            if self.edited(result) {
                self.select(start);
            }
            return;
        }
        let result = match (&mut self.document, self.selected) {
            (Some(document), Some(note)) => Some(document.delete(note)),
            _ => None,
        };
        self.edited(result);
        self.typed = false;
    }

    /// The selection moved by other means than typing.
    pub fn select(&mut self, note: Option<NoteRef>) {
        self.selected = note;
        self.until = None;
        self.typed = false;
        self.pen = None;
    }

    /// The first and last of the measures picked.
    pub fn passage(&self) -> Option<(usize, usize)> {
        let here = self.selected?.measure;
        let other = self.until.map_or(here, |n| n.measure);
        Some((here.min(other), here.max(other)))
    }

    /// Selects what was clicked; with Shift, in the same part, the run reaches to it instead.
    pub fn clicked(&mut self, note: NoteRef, shift: bool) {
        match self.selected {
            Some(selected) if shift && selected.part == note.part => {
                self.until = Some(note);
                self.typed = false;
            }
            _ => self.select(Some(note)),
        }
    }

    fn history(&mut self, forward: bool) {
        let Some(document) = &mut self.document else { return };
        match if forward { document.redo() } else { document.undo() } {
            Ok(true) => {
                self.typed = false;
                self.until = None;
                self.redraw();
            }
            Ok(false) => {}
            Err(error) => self.message = tintapartitura::describe(self.lang, &error),
        }
    }

    fn step_selection(&mut self, forward: bool) {
        let Some(document) = &self.document else { return };
        if let Some(note) = document.neighbour(self.selected, forward) {
            self.reveal = true;
            self.select(Some(note));
        }
    }

    fn step_line(&mut self, up: bool) {
        let Some(document) = &self.document else { return };
        if let Some(note) = self.selected.and_then(|from| document.line_neighbour(from, up)) {
            self.reveal = true;
            self.select(Some(note));
        }
    }

    /// Writes the score; `false` if it was not saved.
    fn save(&mut self, ask: bool) -> bool {
        let Some(document) = &mut self.document else { return false };
        // A new score has no file yet.
        let path = if ask || self.path.is_none() {
            let untitled = format!("{}.musicxml", document.title.replace(['/', '\\', ':'], "-"));
            let name = self
                .path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .or(Some(untitled));
            crate::tinta_report::idle();
            let extension = self
                .path
                .as_ref()
                .and_then(|p| p.extension())
                .map(|e| e.to_string_lossy().into_owned());
            rfd::FileDialog::new()
                .add_filter("MusicXML", &[extension.unwrap_or_else(|| "musicxml".into())])
                .set_file_name(name.unwrap_or_default())
                .save_file()
        } else {
            self.path.clone()
        };
        let Some(path) = path else { return false };
        match document.save(&path) {
            Ok(()) => {
                self.message = fill(self.lang, "Saved {path}", "path", &path.display().to_string());
                self.remember(&path);
                self.path = Some(path);
                true
            }
            Err(error) => {
                self.message = error.to_string();
                false
            }
        }
    }

    fn unsaved_dialog(&mut self, ctx: &egui::Context) {
        if ctx.input(|input| input.viewport().close_requested())
            && !self.closing
            && self.document.as_ref().is_some_and(Document::is_modified)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.asking = Some(Leave::Close);
        }
        if self.asking.is_none() {
            return;
        }
        let lang = self.lang;
        let (mut save, mut discard, mut cancel) = (false, false, false);
        let response = egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
            ui.set_min_width(320.0);
            ui.heading(tr(lang, "Save the changes to this score?"));
            ui.horizontal(|ui| {
                save = ui.button(tr(lang, "Save")).clicked();
                discard = ui.button(tr(lang, "Don't Save")).clicked();
                cancel = ui.button(tr(lang, "Cancel")).clicked();
            });
        });
        if cancel || response.should_close() {
            self.asking = None;
        } else if (save && self.save(false)) || discard {
            match self.asking.take() {
                Some(Leave::Open(path)) => self.load(path),
                Some(Leave::Show(document)) => self.show_new(*document),
                Some(Leave::Close) => {
                    self.closing = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                None => {}
            }
        }
    }

    fn choose_and_open(&mut self) {
        crate::tinta_report::idle();
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("MusicXML", &["musicxml", "mxl", "xml"])
            .pick_file()
        {
            self.open(path);
        }
    }

    fn part_names(&self) -> Vec<String> {
        self.document
            .as_ref()
            .map(|d| d.score().parts.iter().map(|p| p.name.clone()).collect())
            .unwrap_or_default()
    }

    fn export_part_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let names = self.part_names();
        let Some(part) = &mut self.exporting_part else { return };
        let (mut done, mut cancel) = (false, false);
        let response = egui::Modal::new(egui::Id::unique("save a part")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.heading(tr(lang, "Save a part as PDF"));
            part_choice(ui, lang, "saved part", &names, part, false);
            ui.horizontal(|ui| {
                done = ui.button(tr(lang, "Done")).clicked();
                cancel = ui.button(tr(lang, "Cancel")).clicked();
            });
            done |= ui.input(|input| input.key_pressed(egui::Key::Enter));
        });
        if done {
            let part = self.exporting_part.take().flatten();
            self.export(part);
        } else if cancel || response.should_close() {
            self.exporting_part = None;
        }
    }

    fn save_part_score_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let names = self.part_names();
        let Some((part, turns)) = &mut self.saving_part else { return };
        let (mut done, mut cancel) = (false, false);
        let response = egui::Modal::new(egui::Id::unique("save a part as a score")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(tr(lang, "Save a part as its own score"));
            part_choice(ui, lang, "saved part score", &names, part, false);
            ui.checkbox(turns, tr(lang, "End right-hand pages on a rest, so the page can be turned"));
            ui.label(
                egui::RichText::new(tr(
                    lang,
                    "The part can be opened and edited like any score; this score is not changed.",
                ))
                .weak(),
            );
            ui.horizontal(|ui| {
                done = ui.button(tr(lang, "Done")).clicked();
                cancel = ui.button(tr(lang, "Cancel")).clicked();
            });
            done |= ui.input(|input| input.key_pressed(egui::Key::Enter));
        });
        if done {
            if let Some((part, turns)) = self.saving_part.take() {
                self.save_part_score(part.unwrap_or(0), turns);
            }
        } else if cancel || response.should_close() {
            self.saving_part = None;
        }
    }

    fn save_part_score(&mut self, part: usize, turns: bool) {
        let names = self.part_names();
        let Some(document) = &self.document else { return };
        let name = match names.get(part) {
            Some(part) => format!("{} - {part}.musicxml", document.title),
            None => format!("{}.musicxml", document.title),
        };
        let copy = document.part_score(part, turns);
        crate::tinta_report::idle();
        let Some(path) = rfd::FileDialog::new()
            .add_filter("MusicXML", &["musicxml", "xml"])
            .set_file_name(name)
            .save_file()
        else {
            return;
        };
        let written = copy.and_then(|(bytes, found)| {
            std::fs::write(&path, bytes)?;
            Ok(found)
        });
        self.message = match written {
            Ok(found) => {
                let saved = fill(self.lang, "Saved {path}", "path", &path.display().to_string());
                if turns && !found.unsolved.is_empty() {
                    format!(
                        "{saved} {}",
                        fill(
                            self.lang,
                            "{count} right-hand pages have no rest to turn on",
                            "count",
                            &found.unsolved.len().to_string()
                        )
                    )
                } else {
                    saved
                }
            }
            Err(error) => error.to_string(),
        };
    }

    /// Looks for the places where a part can be turned, for the part of a score of one part or
    /// the first part of a score.
    fn open_page_turns(&mut self) {
        let Some(document) = &self.document else { return };
        let single = document.parts().len() == 1;
        let found = document.page_turns(0).map_err(|e| e.to_string());
        self.turning = Some(TurnsDialog { found, single });
    }

    fn page_turns_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let Some(dialog) = &self.turning else { return };
        let (mut apply, mut cancel) = (false, false);
        let response = egui::Modal::new(egui::Id::unique("page turns")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(tr(lang, "Page turns"));
            if !dialog.single {
                ui.label(tr(
                    lang,
                    "Page breaks are made in a part on its own: save the part as its own score, with page turns, and open it.",
                ));
            }
            match &dialog.found {
                Err(error) => {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                Ok(found) => {
                    if found.proposed.is_empty() && found.unsolved.is_empty() {
                        ui.label(tr(lang, "Every right-hand page already ends where the page can be turned."));
                    }
                    for turn in &found.proposed {
                        let text = fill(lang, "Page {page} ends before measure {measure}", "page", &turn.page.to_string());
                        ui.label(craft_i18n::fmt(&text, &[("measure", &(turn.measure + 1).to_string())]));
                    }
                    for page in &found.unsolved {
                        ui.label(fill(lang, "⚠ Page {page}: no rest to turn on was found", "page", &page.to_string()));
                    }
                }
            }
            ui.horizontal(|ui| {
                let can = dialog.single && dialog.found.as_ref().is_ok_and(|f| !f.proposed.is_empty());
                apply = ui.add_enabled(can, egui::Button::new(tr(lang, "Add these page breaks"))).clicked();
                cancel = ui.button(tr(lang, "Close")).clicked();
            });
        });
        if apply {
            if let Some(dialog) = self.turning.take() {
                let measures: Vec<usize> = dialog
                    .found
                    .map(|f| f.proposed.iter().map(|t| t.measure).collect())
                    .unwrap_or_default();
                let result = self.document.as_mut().map(|d| d.set_page_breaks(&measures));
                self.edited(result);
            }
        } else if cancel || response.should_close() {
            self.turning = None;
        }
    }

    /// Song words pasted in, laid out as syllables under the notes from the chosen one on.
    fn lyrics_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let (Some(dialog), Some(document)) = (&mut self.laying, &self.document) else {
            return;
        };
        let key = (dialog.text.clone(), dialog.language, dialog.verse);
        if dialog.shown.as_ref().is_none_or(|(old, _)| *old != key) {
            let plan = if dialog.text.trim().is_empty() {
                Err(String::new())
            } else {
                document
                    .plan_lyrics(dialog.from, &dialog.text, dialog.language, dialog.verse)
                    .map_err(|e| tintapartitura::describe(lang, &e))
            };
            dialog.shown = Some((key, plan));
        }
        let (mut apply, mut cancel) = (false, false);
        let response = egui::Modal::new(egui::Id::unique("lay lyrics")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.heading(tr(lang, "Lay out song words"));
            ui.label(tr(
                lang,
                "Paste the words. They are put under the notes of this voice, one syllable to a note, from the selected note on. Type a hyphen to cut a word yourself, and _ for a note that holds the syllable before it.",
            ));
            ui.add(
                egui::TextEdit::multiline(&mut dialog.text)
                    .desired_rows(5)
                    .desired_width(f32::INFINITY)
                    .hint_text(tr(lang, "Words of the song")),
            );
            ui.horizontal(|ui| {
                ui.label(tr(lang, "Language"));
                egui::ComboBox::from_id_salt("lyrics language")
                    .selected_text(match dialog.language {
                        Language::Auto => tr(lang, "Find out"),
                        Language::Ukrainian => tr(lang, "Ukrainian"),
                        Language::Russian => tr(lang, "Russian"),
                        Language::Spanish => tr(lang, "Spanish"),
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut dialog.language, Language::Auto, tr(lang, "Find out"));
                        ui.selectable_value(&mut dialog.language, Language::Ukrainian, tr(lang, "Ukrainian"));
                        ui.selectable_value(&mut dialog.language, Language::Russian, tr(lang, "Russian"));
                        ui.selectable_value(&mut dialog.language, Language::Spanish, tr(lang, "Spanish"));
                    });
                ui.label(tr(lang, "Verse"));
                ui.add(egui::DragValue::new(&mut dialog.verse).range(1..=9));
            });
            let mut can = false;
            match dialog.shown.as_ref().map(|s| &s.1) {
                Some(Ok(plan)) => {
                    can = !plan.placed.is_empty();
                    let list: Vec<String> = plan.placed.iter().take(40).map(|p| p.text.clone()).collect();
                    ui.label(list.join(" · "));
                    ui.label(fill(lang, "{count} notes get a syllable", "count", &plan.placed.len().to_string()));
                    if !plan.surplus.is_empty() {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            fill(lang, "⚠ {count} syllables have no note left", "count", &plan.surplus.len().to_string()),
                        );
                    }
                    if plan.bare > 0 {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            fill(lang, "⚠ {count} notes stay without a syllable", "count", &plan.bare.to_string()),
                        );
                    }
                    if plan.replaced > 0 {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            fill(lang, "⚠ {count} notes already have words in this verse", "count", &plan.replaced.to_string()),
                        );
                        ui.checkbox(&mut dialog.replace, tr(lang, "Replace them"));
                        can &= dialog.replace;
                    }
                }
                Some(Err(error)) if !error.is_empty() => {
                    ui.colored_label(ui.visuals().error_fg_color, error.as_str());
                }
                _ => {}
            }
            ui.horizontal(|ui| {
                apply = ui.add_enabled(can, egui::Button::new(tr(lang, "Lay out"))).clicked();
                cancel = ui.button(tr(lang, "Cancel")).clicked();
            });
        });
        if apply {
            if let Some(dialog) = self.laying.take() {
                let result = self.document.as_mut().map(|d| {
                    d.distribute_lyrics(dialog.from, &dialog.text, dialog.language, dialog.verse, dialog.replace)
                        .map(|_| ())
                });
                self.edited(result);
            }
        } else if cancel || response.should_close() {
            self.laying = None;
        }
    }

    fn export(&mut self, part: Option<usize>) {
        let names = self.part_names();
        let (Some(document), Ok(fonts)) = (&self.document, &self.fonts) else {
            return;
        };
        let name = match part.and_then(|i| names.get(i)) {
            Some(part) => format!("{} - {part}.pdf", document.title),
            None => format!("{}.pdf", document.title),
        };
        crate::tinta_report::idle();
        let Some(path) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(name).save_file() else {
            return;
        };
        let written = document.pdf(fonts, part).and_then(|bytes| Ok(std::fs::write(&path, bytes)?));
        self.message = match written {
            Ok(()) => fill(self.lang, "Saved {path}", "path", &path.display().to_string()),
            Err(error) => error.to_string(),
        };
    }

    fn export_all_parts(&mut self) {
        let (Some(document), Ok(fonts)) = (&self.document, &self.fonts) else {
            return;
        };
        crate::tinta_report::idle();
        let Some(folder) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        self.message = match document.save_parts(fonts, &folder) {
            Ok(saved) => fill(
                self.lang,
                "Saved {path}",
                "path",
                &format!("{} ({})", folder.display(), saved.len()),
            ),
            Err(error) => error.to_string(),
        };
    }

    fn show_print(&mut self) {
        if self.document.is_none() || self.fonts.is_err() {
            return;
        }
        let printers = craft_print::printer_queues();
        let chosen = printers.iter().find(|p| p.default).or(printers.first()).map(|p| p.name.clone());
        self.printing = Some(PrintDialog {
            printers,
            chosen,
            copies: 1,
            part: None,
        });
    }

    /// Sends the job from a thread of its own: a driver can take long to answer.
    fn send(&mut self, ctx: &egui::Context, printer: Option<String>, copies: u32, part: Option<usize>) {
        let (Some(document), Ok(fonts)) = (&self.document, &self.fonts) else {
            return;
        };
        let pdf = match document.pdf(fonts, part) {
            Ok(pdf) => pdf,
            Err(error) => {
                self.message = error.to_string();
                return;
            }
        };
        let job = craft_print::Job {
            printer,
            copies,
            collate: true,
            title: document.title.clone(),
            ..Default::default()
        };
        let (answer, sent) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = craft_print::submit(&pdf, &job).map(|_| ()).map_err(|e| e.to_string());
            // The window may be gone by now.
            let _ = answer.send(result);
            ctx.request_repaint();
        });
        self.sent = Some(sent);
        self.message = tr(self.lang, "Sending to the printer…").to_owned();
    }

    fn print_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let names = self.part_names();
        let Some(dialog) = &mut self.printing else { return };
        let mut print = false;
        let mut close = false;
        let response = egui::Modal::new(egui::Id::unique("print")).show(ctx, |ui| {
            ui.set_min_width(320.0);
            ui.heading(tr(lang, "Print"));
            if dialog.printers.is_empty() {
                ui.label(tr(lang, "No printer was found. Save as PDF and print the file."));
            } else {
                let shown = dialog.chosen.clone().unwrap_or_default();
                let label = ui.label(tr(lang, "Printer"));
                egui::ComboBox::from_id_salt("printer")
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for printer in &dialog.printers {
                            ui.selectable_value(&mut dialog.chosen, Some(printer.name.clone()), &printer.name);
                        }
                    })
                    .response
                    .labelled_by(label.id);
                if names.len() > 1 {
                    part_choice(ui, lang, "printed part", &names, &mut dialog.part, true);
                }
                let label = ui.label(tr(lang, "Copies"));
                ui.add(egui::DragValue::new(&mut dialog.copies).range(1..=999))
                    .labelled_by(label.id);
            }
            ui.horizontal(|ui| {
                print = ui
                    .add_enabled(!dialog.printers.is_empty(), egui::Button::new(tr(lang, "Print")))
                    .clicked();
                close = ui.button(tr(lang, "Cancel")).clicked();
            });
        });
        if print {
            let (printer, copies, part) = (dialog.chosen.clone(), dialog.copies, dialog.part);
            self.printing = None;
            self.send(ctx, printer, copies, part);
        } else if close || response.should_close() {
            self.printing = None;
        }
    }

    fn set_zoom(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(*ZOOM.start(), *ZOOM.end());
    }

    fn set_strip(&mut self, strip: bool) {
        self.store.update(|prefs| prefs.general.strip = strip);
        let Some(document) = &mut self.document else { return };
        if let Err(error) = document.set_strip(strip) {
            self.message = tintapartitura::describe(self.lang, &error);
        }
        self.redraw();
        self.reveal = true;
    }

    /// Pages or one line, both named.
    fn view_switch(&mut self, ui: &mut egui::Ui) {
        let strip = self.document.as_ref().is_some_and(Document::is_strip);
        let mut picked = None;
        // Laid out from the right, so the second choice comes first.
        for (command, chosen) in [("view.strip", strip), ("view.page", !strip)] {
            let name = self.name_of_command(command);
            if ui.selectable_label(chosen, name).clicked() && !chosen {
                picked = Some(command);
            }
        }
        if let Some(command) = picked {
            self.run(ui.ctx(), command);
        }
        ui.separator();
    }

    /// The note keys as buttons, for the mouse and for learning the letters.
    fn key_strip(&mut self, ui: &mut egui::Ui) {
        let shift = ui.input(|i| i.modifiers.shift);
        let mut picked = None;
        ui.horizontal(|ui| {
            for letter in ["c", "d", "e", "f", "g", "a", "b"] {
                let command = format!("note.{}_{letter}", if shift { "chord" } else { "write" });
                let name = self.name_of_command(&command);
                let button = egui::Button::new(letter.to_uppercase()).min_size(egui::vec2(36.0, 32.0));
                let enabled = self.selected.is_some();
                let response = ui.add_enabled(enabled, button).on_hover_text(&name);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &name));
                if response.clicked() {
                    picked = Some(command);
                }
            }
            ui.separator();
            for (command, sign) in [("note.delete", "×"), ("note.rest", "0")] {
                let name = self.name_of_command(command);
                let button = egui::Button::new(sign).min_size(egui::vec2(36.0, 32.0));
                let enabled = self.selected.is_some();
                let response = ui.add_enabled(enabled, button).on_hover_text(&name);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &name));
                if response.clicked() {
                    picked = Some(command.to_owned());
                }
            }
            ui.label(egui::RichText::new(tr(self.lang, "Click or type the letter; with Shift it joins the chord.")).weak());
        });
        if let Some(command) = picked {
            self.run(ui.ctx(), &command);
        }
    }

    fn zoom_slider(&mut self, ui: &mut egui::Ui) {
        let mut percent = (self.zoom * 100.0).round();
        let slider = egui::Slider::new(&mut percent, ZOOM.start() * 100.0..=ZOOM.end() * 100.0)
            .logarithmic(true)
            .integer()
            .suffix("%");
        // Laid out from the right: the number and the slider first, their name before them.
        let slider = ui.add(slider);
        let label = ui.label(tr(self.lang, "Zoom"));
        if slider.labelled_by(label.id).changed() {
            self.set_zoom(percent / 100.0);
        }
    }

    /// Files Finder hands over, and the Quit of the Dock menu.
    #[cfg(target_os = "macos")]
    fn apple_events(&mut self, ctx: &egui::Context) {
        use fmv_macos_events::Event;
        for event in self.apple.drain() {
            match event {
                Event::Open(paths) => {
                    if let Some(path) = paths.into_iter().next() {
                        self.open(path);
                    }
                }
                // Goes through the usual close request, so unsaved changes are asked about.
                Event::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            }
        }
    }

    fn commands(&mut self, ui: &egui::Ui) {
        #[cfg(target_os = "macos")]
        self.apple_events(ui.ctx());
        if let Some(result) = self.sent.as_ref().and_then(|sent| sent.try_recv().ok()) {
            self.sent = None;
            self.message = match result {
                Ok(()) => tr(self.lang, "Sent to the printer").to_owned(),
                Err(error) => fill(self.lang, "Could not print: {error}", "error", &error),
            };
        }
        // Keys belong to a dialog while it is open.
        if self.printing.is_some()
            || self.shortcuts.is_some()
            || self.search.is_some()
            || self.new_score.is_some()
            || self.info.is_some()
            || self.transposing.is_some()
            || self.exporting_part.is_some()
            || self.saving_part.is_some()
            || self.turning.is_some()
            || self.laying.is_some()
            || self.naming_template.is_some()
            || self.arrange.is_some()
            || self.failed.is_some()
            || self.meter_dialog.is_some()
            || self.asking.is_some()
            || self.words.is_some()
            || self.news
            || !matches!(self.updates.state.shown(), Shown::Nothing)
            // An open list or menu takes the arrows.
            || egui::Popup::is_any_open(ui.ctx())
        {
            return;
        }
        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.select(None);
        }
        if let Some(command) = self.pressed(ui) {
            self.run(ui.ctx(), command);
        }
        let pinch = ui.input(egui::InputState::zoom_delta);
        if pinch != 1.0 {
            self.set_zoom(self.zoom * pinch);
        }
        if let Some(path) = ui.input(|input| input.raw.dropped_files.first().map(|file| file.path().to_owned())) {
            self.open(path);
        }
    }

    /// What an empty window offers: the invitation, and the files last worked on.
    fn start_screen(&mut self, ui: &mut egui::Ui) {
        let recent = self.store.get().general.recent.clone();
        let mut chosen = None;
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() / 3.0 - 40.0).max(0.0));
            ui.label(tr(self.lang, "Create a new score, open a MusicXML file, or drop one here."));
            if !recent.is_empty() {
                ui.add_space(20.0);
                ui.strong(tr(self.lang, "Recent files"));
                for path in &recent {
                    let name = Path::new(path)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.clone());
                    if ui.link(name).on_hover_text(path).clicked() {
                        chosen = Some(PathBuf::from(path));
                    }
                }
            }
        });
        if let Some(path) = chosen {
            self.open(path);
        }
    }

    fn sheets(&mut self, ui: &mut egui::Ui) {
        let (Some(document), Ok(fonts)) = (&self.document, &self.fonts) else {
            self.start_screen(ui);
            return;
        };
        let (width, height) = document.page_size();
        let size = egui::vec2(width, height) * self.zoom;
        let scale = self.zoom * ui.pixels_per_point();
        let chosen = self.selected.and_then(|note| document.place_of(note));
        // The other notes of a run are marked too.
        let run: Vec<(usize, f32, f32)> = self
            .range()
            .map(|(a, b)| {
                document
                    .run(a, b)
                    .into_iter()
                    .filter(|n| Some(*n) != self.selected)
                    .filter_map(|n| document.place_of(n))
                    .collect()
            })
            .unwrap_or_default();
        let reveal = std::mem::take(&mut self.reveal);
        let ghost = self.ghost();
        let next = self.next_length();
        // The pages are white in every theme, so what marks them takes the light accent.
        let colour = theme::named(&self.store.get().general.theme).light.accent;
        let unit = document.unit() * self.zoom;
        let strip = document.is_strip();
        let mut clicked = None;
        let mut dropped = None;
        let mut pointed = None;
        egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
            let layout = if strip {
                egui::Layout::left_to_right(egui::Align::Min)
            } else {
                egui::Layout::top_down(egui::Align::Center)
            };
            // Centred in a narrower space, a page would hang out on the left where no scrolling reaches.
            if !strip {
                ui.set_min_width(size.x.max(ui.available_width()));
            }
            ui.with_layout(layout, |ui| {
                // The pieces of one line touch.
                ui.spacing_mut().item_spacing.x = 0.0;
                for (index, drawn) in self.pages.iter_mut().enumerate() {
                    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    let note_under = |at: egui::Pos2| {
                        let at = (at - rect.min) / self.zoom;
                        document.note_at(index, at.x, at.y)
                    };
                    // Only a note can be dragged; elsewhere a drag scrolls the pages.
                    let held = self.drag.is_some()
                        || ui
                            .input(|i| i.pointer.press_origin().or_else(|| i.pointer.hover_pos()))
                            .filter(|at| rect.contains(*at))
                            .and_then(note_under)
                            .and_then(|n| document.name_of(n))
                            .is_some_and(|n| !n.rest);
                    let sense = if held {
                        egui::Sense::click_and_drag()
                    } else {
                        egui::Sense::click()
                    };
                    let response = ui.interact(rect, ui.scope_id().with(("sheet", index)), sense);
                    if response.drag_started()
                        && let Some(from) = ui.input(|i| i.pointer.press_origin())
                        && let Some(note) = note_under(from).filter(|n| document.name_of(*n).is_some_and(|n| !n.rest))
                    {
                        self.drag = Some(Drag { note, from, steps: 0 });
                    }
                    if let Some(drag) = &mut self.drag {
                        if response.dragged()
                            && let Some(now) = response.interact_pointer_pos()
                        {
                            drag.steps = steps_of(drag.from.y - now.y, unit);
                        }
                        if response.drag_stopped() {
                            dropped = self.drag.take().map(|d| (d.note, d.steps));
                        }
                    }
                    if let Some(at) = response.interact_pointer_pos().filter(|_| response.clicked()) {
                        let at = (at - rect.min) / self.zoom;
                        clicked = Some(document.note_at(index, at.x, at.y));
                        // A second click beside the notes writes one at that height.
                        if response.double_clicked()
                            && clicked == Some(None)
                            && let Some(note) = document.column_at(index, at.x, at.y)
                            && let Some((_, _, y)) = document.place_of(note)
                        {
                            pointed = Some((note, y - at.y));
                        }
                    }
                    let mark = chosen.filter(|c| c.0 == index).map(|(_, x, y)| {
                        egui::Rect::from_center_size(rect.min + egui::vec2(x, y) * self.zoom, egui::vec2(12.0, 10.0) * self.zoom)
                    });
                    if let Some(mark) = mark.filter(|_| reveal) {
                        ui.scroll_to_rect(mark.expand(80.0), None);
                    }
                    // Only pages in sight are drawn and kept.
                    if !ui.is_rect_visible(rect) {
                        *drawn = None;
                        continue;
                    }
                    if drawn.as_ref().is_none_or(|(at, _)| (at - scale).abs() > 0.001) {
                        match document.draw(index, scale, fonts) {
                            Ok(raster) => {
                                let pixels = [raster.width as usize, raster.height as usize];
                                let image = egui::ColorImage::from_rgba_premultiplied(pixels, &raster.rgba);
                                let name = format!("page {}", index + 1);
                                *drawn = Some((scale, ui.ctx().load_texture(name, image, egui::TextureOptions::LINEAR)));
                            }
                            Err(error) => self.message = error.to_string(),
                        }
                    }
                    if let Some((_, texture)) = drawn {
                        egui::Image::new((texture.id(), size))
                            .alt_text(fill(self.lang, "Page {n}", "n", &(index + 1).to_string()))
                            .paint_at(ui, rect);
                    }
                    if let Some(mark) = mark {
                        ui.painter()
                            .rect_stroke(mark, 3.0, egui::Stroke::new(2.0, colour), egui::StrokeKind::Outside);
                    }
                    // Where the held note would land.
                    if let Some(drag) = self.drag.as_ref().filter(|d| d.steps != 0)
                        && let Some((_, x, y)) = document.place_of(drag.note).filter(|p| p.0 == index)
                    {
                        let landing = rect.min + egui::vec2(x, y) * self.zoom - egui::vec2(0.0, f32::from(drag.steps) * unit / 2.0);
                        let length = document
                            .name_of(drag.note)
                            .and_then(|n| n.length)
                            .map_or(NoteValue::Quarter, |l| l.0);
                        draw_ghost(ui.painter(), landing, unit, colour, length);
                    }
                    for (_, x, y) in run.iter().filter(|n| n.0 == index) {
                        let mark =
                            egui::Rect::from_center_size(rect.min + egui::vec2(*x, *y) * self.zoom, egui::vec2(12.0, 10.0) * self.zoom);
                        ui.painter()
                            .rect_stroke(mark, 3.0, egui::Stroke::new(2.0, colour), egui::StrokeKind::Outside);
                    }
                    if let Some((_, x, y)) = ghost.filter(|g| g.0 == index) {
                        draw_ghost(ui.painter(), rect.min + egui::vec2(x, y) * self.zoom, unit, colour, next);
                    }
                    if !strip {
                        ui.add_space(16.0);
                    }
                }
            });
        });
        if let Some((note, steps)) = dropped.filter(|d| d.1 != 0) {
            // A note of the run takes the whole run with it.
            let in_run = self
                .range()
                .is_some_and(|(a, b)| self.document.as_ref().is_some_and(|d| d.run(a, b).contains(&note)));
            if !in_run {
                self.select(Some(note));
            }
            self.change(PitchChange::Step(steps));
        }
        if let Some((note, height)) = pointed {
            let result = self.document.as_mut().map(|d| d.write_at_height(note, height));
            self.select(Some(note));
            self.moved_to(result);
        } else if let Some(note) = clicked {
            match note {
                Some(note) => self.clicked(note, ui.input(|input| input.modifiers.shift)),
                None => self.select(None),
            }
        }
    }

    /// The length the next letter writes: the one picked, else that of the selected note.
    fn next_length(&self) -> NoteValue {
        let selected = || self.document.as_ref()?.name_of(self.selected?)?.length;
        self.pen.or_else(selected).map_or(NoteValue::Quarter, |l| l.0)
    }

    /// What the next letter will do, as a heading and a sentence.
    fn state(&self) -> (String, String) {
        let lang = self.lang;
        let Some((note, name)) = self.selected.and_then(|n| Some((n, self.document.as_ref()?.name_of(n)?))) else {
            let text = tr(lang, "Click a note or a rest to write there.");
            return (tr(lang, "Nothing selected").to_owned(), text.to_owned());
        };
        if let (Some((a, b)), Some(document)) = (self.range(), self.document.as_ref()) {
            let count = document.run(a, b).len();
            let heading = fill(lang, "Selected: {count}", "count", &count.to_string());
            return (
                heading,
                tr(lang, "Pitch keys, marks, Delete and copying work on all of them.").to_owned(),
            );
        }
        let place = |heading: String| {
            if name.part.is_empty() {
                heading
            } else {
                format!("{heading}, {}", name.part)
            }
        };
        let length = self.next_length();
        let length = LENGTHS
            .iter()
            .find(|l| l.1 == length)
            .and_then(|l| COMMANDS.iter().find(|c| c.0 == l.0));
        // German writes these names as nouns, with their capital, in the middle of a sentence too.
        let capital = I18N.from_code("de") == Some(lang);
        let length = length.map_or_else(String::new, |c| {
            if capital {
                tr(lang, c.1).to_owned()
            } else {
                tr(lang, c.1).to_lowercase()
            }
        });
        if self.typed {
            let heading = place(fill(lang, "Writing after measure {n}", "n", &name.measure));
            let end = self.document.as_ref().is_some_and(|d| d.next_written(note).is_none());
            let text = if end {
                tr(lang, "The next letter adds a measure and writes there.").to_owned()
            } else {
                fill(lang, "A letter writes the next note: {length}.", "length", &length)
            };
            return (heading, text);
        }
        if name.rest {
            let heading = place(fill(lang, "Writing place: measure {n}", "n", &name.measure));
            return (heading, fill(lang, "A letter writes a note here: {length}.", "length", &length));
        }
        let heading = fill(lang, "Note {pitch}", "pitch", &name.pitch);
        let heading = place(format!("{heading}, {}", fill(lang, "measure {n}", "n", &name.measure)));
        (heading, tr(lang, "A letter changes its pitch, a number its length.").to_owned())
    }

    /// The line over the score that says what typing will do, to the eye and to a screen reader.
    fn state_line(&self, ui: &mut egui::Ui) {
        let (heading, text) = self.state();
        ui.horizontal_wrapped(|ui| {
            let response = ui.label(egui::RichText::new(heading).strong());
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_live(egui::accesskit::Live::Polite));
            ui.label(egui::RichText::new(text).weak());
            if self.selected.is_some() {
                ui.label(egui::RichText::new(tr(self.lang, "A–G: notes, Shift+A–G: chord.")).weak());
            }
        });
    }

    /// Where the next letter will go, when that is not the selected note: the page and the
    /// place on it, at the height of the note just written.
    fn ghost(&self) -> Option<(usize, f32, f32)> {
        let (document, from) = (self.document.as_ref()?, self.selected.filter(|_| self.typed)?);
        let (page, x, y) = document.place_of(document.next_written(from)?)?;
        // A note on the same line of music is near in height; one far off is on another.
        let near = document
            .place_of(from)
            .filter(|f| f.0 == page && (f.2 - y).abs() < 4.0 * document.unit());
        Some((page, x, near.map_or(y, |f| f.2)))
    }
}

impl eframe::App for Viewer {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        crate::tinta_report::busy();
        self.report_question(ui.ctx());
        let general = &self.store.get().general;
        theme::apply(ui.ctx(), &general.theme, &general.mode);
        self.commands(ui);
        if std::mem::take(&mut self.repaint) {
            ui.ctx().request_repaint();
        }
        egui::Panel::top("header").show(ui, |ui| {
            self.header(ui);
            self.tabs(ui);
            self.command_row(ui);
        });
        let code = I18N.code(self.lang);
        crate::tinta_feedback_send::tick(&mut self.feedback, code, self.store.dir());
        let mut reports = self.store.get().reports.clone();
        if crate::tinta_report::tick(&mut reports, code) {
            self.set_reports(|kept| *kept = reports);
        }
        self.feedback.show(ui.ctx(), code);
        self.print_dialog(ui.ctx());
        self.info_dialog(ui.ctx());
        self.page_dialog(ui.ctx());
        self.transpose_dialog(ui.ctx());
        self.save_part_score_dialog(ui.ctx());
        self.page_turns_dialog(ui.ctx());
        self.lyrics_dialog(ui.ctx());
        self.export_part_dialog(ui.ctx());
        self.check_window(ui.ctx());
        self.whats_new(ui.ctx());
        self.update_window(ui.ctx());
        self.name_template_dialog(ui.ctx());
        self.arrange_window(ui.ctx());
        self.failure_dialog(ui.ctx());
        self.new_score_dialog(ui.ctx());
        self.meter_change_dialog(ui.ctx());
        self.search_dialog(ui.ctx());
        self.shortcut_dialog(ui.ctx());
        self.unsaved_dialog(ui.ctx());
        self.recovery_dialog(ui.ctx());
        self.keep_copy(ui.ctx());
        egui::Panel::bottom("footer").show(ui, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.zoom_slider(ui);
                if self.document.is_some() {
                    self.view_switch(ui);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let skipped = self.document.as_ref().map(|d| d.skipped.join(", ")).filter(|s| !s.is_empty());
                    // What the file holds and the page does not show stays said, under any other message.
                    let text = match skipped {
                        Some(list) if self.message.is_empty() => fill(self.lang, "Not shown from this file: {list}", "list", &list),
                        Some(_) => format!("⚠ {}", self.message),
                        None => self.message.clone(),
                    };
                    let shown = ui.add(egui::Label::new(text).truncate());
                    if let Some(document) = self.document.as_ref().filter(|d| !d.skipped.is_empty()) {
                        shown.on_hover_text(fill(
                            self.lang,
                            "Not shown from this file: {list}",
                            "list",
                            &document.skipped.join(", "),
                        ));
                    }
                });
            });
        });
        if self.document.is_some() {
            let general = self.store.get().general.clone();
            if general.key_strip {
                egui::Panel::bottom("keys").show(ui, |ui| self.key_strip(ui));
            }
            if general.parts_panel {
                egui::Panel::left("parts").default_size(180.0).show(ui, |ui| self.parts_panel(ui));
            }
            if general.properties_panel {
                egui::Panel::right("properties")
                    .default_size(200.0)
                    .show(ui, |ui| self.properties_panel(ui));
            }
        }
        egui::CentralPanel::default().show(ui, |ui| {
            if self.document.is_some() {
                if self.words.is_some() {
                    self.words_line(ui);
                } else {
                    self.state_line(ui);
                }
                ui.separator();
            }
            self.sheets(ui);
        });
        if (self.store.get().general.zoom - self.zoom).abs() > f32::EPSILON {
            let zoom = self.zoom;
            self.store.update(|prefs| prefs.general.zoom = zoom);
        }
        self.store.tick(std::time::Instant::now());
        if self.store.is_dirty() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(600));
        }
        crate::tinta_report::idle();
    }

    fn on_exit(&mut self) {
        // Closed with the person's say: nothing is left to restore. Ended from outside with
        // unsaved work, the copy stays.
        if self.closing || !self.document.as_ref().is_some_and(Document::is_modified) {
            self.keeper.clear();
        }
        if let Err(error) = self.store.flush() {
            log::warn!("settings were not saved: {error}");
        }
    }
}
