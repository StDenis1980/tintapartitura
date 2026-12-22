//! The viewer window: the pages one under another, with zoom and PDF export.

use std::path::PathBuf;
use std::sync::mpsc;

use craft_keymap::{CommandRef, Keymap};
use craft_notation::{NoteRef, NoteValue, PitchChange, Step};
use craft_settings::SettingsStore;
use eframe::egui;

use crate::new_score::{Answer, NewScoreDialog};
use crate::shortcuts::ShortcutEditor;
use tintapartitura::settings::{self, COMMANDS, Prefs};
use tintapartitura::text::{I18N, fill, tr};
use tintapartitura::{Document, Fonts};

const ZOOM: std::ops::RangeInclusive<f32> = 0.25..=4.0;
const ZOOM_STEP: f32 = 1.25;
/// The lengths on the note bar: the command, the value, and what the button says.
const LENGTHS: [(&str, NoteValue, &str); 6] = [
    ("note.length_1", NoteValue::Whole, "1"),
    ("note.length_2", NoteValue::Half, "1/2"),
    ("note.length_4", NoteValue::Quarter, "1/4"),
    ("note.length_8", NoteValue::Eighth, "1/8"),
    ("note.length_16", NoteValue::N16, "1/16"),
    ("note.length_32", NoteValue::N32, "1/32"),
];

struct Viewer {
    fonts: Result<Fonts, String>,
    document: Option<Document>,
    /// Where the open score was read from, and where Save writes.
    path: Option<PathBuf>,
    selected: Option<NoteRef>,
    /// The selected note has just been written, so the next letter goes to the one after it.
    typed: bool,
    /// The length notes are written with while typing goes on.
    pen: Option<(NoteValue, u8)>,
    /// Bring the selected note into view on the next frame.
    reveal: bool,
    /// Draw one more frame after an edit.
    repaint: bool,
    /// What to do once the question about unsaved changes is answered.
    asking: Option<Leave>,
    /// The user chose to close without saving.
    closing: bool,
    /// A drawn page and the pixel scale it was drawn at.
    pages: Vec<Option<(f32, egui::TextureHandle)>>,
    zoom: f32,
    message: String,
    lang: craft_i18n::Lang,
    store: SettingsStore<Prefs>,
    keymap: Keymap,
    shortcuts: Option<ShortcutEditor>,
    new_score: Option<NewScoreDialog>,
    printing: Option<PrintDialog>,
    /// The answer of a print job that is being sent.
    sent: Option<mpsc::Receiver<Result<(), String>>>,
}

enum Leave {
    Close,
    Open(PathBuf),
    Show(Box<Document>),
}

struct PrintDialog {
    printers: Vec<craft_print::Printer>,
    chosen: Option<String>,
    copies: u32,
}

pub fn run(score: Option<PathBuf>) -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Tinta Partitura")
            .with_inner_size([900.0, 1000.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "Tinta Partitura",
        options,
        Box::new(|creation| {
            let (store, problems) = settings::open();
            let prefs = store.get();
            let lang = prefs.general.lang();
            let keymap = settings::keymap(lang, craft_keymap::egui::platform(&creation.egui_ctx), prefs.shortcuts.clone());
            let mut viewer = Viewer {
                fonts: Fonts::load().map_err(|e| e.to_string()),
                document: None,
                path: None,
                selected: None,
                typed: false,
                pen: None,
                reveal: false,
                repaint: false,
                asking: None,
                closing: false,
                pages: Vec::new(),
                zoom: prefs.general.zoom.clamp(*ZOOM.start(), *ZOOM.end()),
                message: problems.join(" "),
                lang,
                store,
                keymap,
                shortcuts: None,
                new_score: None,
                printing: None,
                sent: None,
            };
            if let Err(error) = &viewer.fonts {
                viewer.message.clone_from(error);
            }
            if let Some(path) = score {
                viewer.open(path);
            }
            Ok(Box::new(viewer))
        }),
    )
    .map_err(|error| error.to_string())
}

impl Viewer {
    /// Makes the window follow settings that changed as a whole, such as after an import.
    fn apply_prefs(&mut self, ctx: &egui::Context) {
        let prefs = self.store.get();
        self.lang = prefs.general.lang();
        self.zoom = prefs.general.zoom.clamp(*ZOOM.start(), *ZOOM.end());
        self.keymap = settings::keymap(self.lang, craft_keymap::egui::platform(ctx), prefs.shortcuts.clone());
    }

    fn export_settings(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .set_file_name("tintapartitura-settings.json")
            .save_file()
        else {
            return;
        };
        let written = self
            .store
            .export_bundle(&[])
            .map_err(|e| e.to_string())
            .and_then(|text| std::fs::write(&path, text).map_err(|e| e.to_string()));
        self.message = match written {
            Ok(()) => fill(self.lang, "Saved {path}", "path", &path.display().to_string()),
            Err(error) => error,
        };
    }

    fn import_settings(&mut self, ctx: &egui::Context) {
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

    fn run(&mut self, ctx: &egui::Context, command: &str) {
        match command {
            "file.new" => self.new_score = Some(NewScoreDialog::default()),
            "file.open" => self.choose_and_open(),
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
            "note.previous" => self.step_selection(false),
            "note.next" => self.step_selection(true),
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
            "note.rest" => self.rest(),
            "note.triplet" => self.triplet(),
            "note.dot" => self.dot(),
            "note.delete" => self.delete(),
            "file.save_pdf" => self.export(),
            "file.print" => self.show_print(),
            "view.zoom_in" => self.set_zoom(self.zoom * ZOOM_STEP),
            "view.zoom_out" => self.set_zoom(self.zoom / ZOOM_STEP),
            "view.actual_size" => self.set_zoom(1.0),
            "app.shortcuts" => self.shortcuts = Some(ShortcutEditor::default()),
            "app.export_settings" => self.export_settings(),
            "app.import_settings" => self.import_settings(ctx),
            _ => {
                if let Some(&(_, value, _)) = LENGTHS.iter().find(|l| l.0 == command) {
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
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                else {
                    continue;
                };
                let found = COMMANDS.iter().find(|(id, ..)| {
                    // Arrows scroll the pages until a note is chosen.
                    if id.starts_with("note.") && self.selected.is_none() {
                        return false;
                    }
                    self.keymap
                        .bindings(&CommandRef::new(*id))
                        .iter()
                        .any(|binding| craft_keymap::egui::matches(&binding.trigger.chord, *key, modifiers, platform))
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
                self.message = if document.skipped.is_empty() {
                    String::new()
                } else {
                    fill(self.lang, "Not shown from this file: {list}", "list", &document.skipped.join(", "))
                };
                self.document = Some(document);
                self.path = Some(path);
                self.select(None);
                self.redraw();
            }
            Err(error) => self.message = fill(self.lang, "Could not open the file: {error}", "error", &error.to_string()),
        }
    }

    /// Puts a new score in the window, ready for the first note.
    fn show_new(&mut self, document: Document) {
        let first = document.neighbour(None, true);
        self.document = Some(document);
        self.path = None;
        self.message.clear();
        self.select(first);
        self.reveal = true;
        self.redraw();
    }

    fn new_score_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.new_score else { return };
        match dialog.show(ctx, self.lang) {
            Answer::Open => {}
            Answer::Cancel => self.new_score = None,
            Answer::Create(xml) => {
                self.new_score = None;
                match Document::new_score(xml) {
                    Ok(document) if self.document.as_ref().is_some_and(Document::is_modified) => {
                        self.asking = Some(Leave::Show(Box::new(document)));
                    }
                    Ok(document) => self.show_new(document),
                    Err(error) => self.message = error.to_string(),
                }
            }
        }
    }

    fn redraw(&mut self) {
        let count = self.document.as_ref().map_or(0, Document::page_count);
        self.pages = std::iter::repeat_with(|| None).take(count).collect();
    }

    fn change(&mut self, change: PitchChange) {
        let result = match (&mut self.document, self.selected) {
            (Some(document), Some(note)) => Some(document.change_pitch(note, change)),
            _ => None,
        };
        self.edited(result);
    }

    /// Lays the pages out again after an edit, or says why it could not be made.
    fn edited(&mut self, result: Option<Result<(), tintapartitura::Error>>) -> bool {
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
        if self.edited(result) {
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
        // Writing past the last measure adds one.
        if document.next_written(from).is_none() {
            let result = document.append_measure();
            if !self.edited(Some(result)) {
                return false;
            }
        }
        let Some(next) = self.document.as_ref().and_then(|d| d.next_written(from)) else {
            return false;
        };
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

    fn triplet(&mut self) {
        let Some(note) = self.selected else { return };
        let (length, empty) = self.length_at(note);
        // Of an empty measure, the triplet takes one beat rather than all of it.
        if let (true, Some((value, dots)), Some(document)) = (empty, length, &mut self.document) {
            let result = document.set_length(note, value, dots);
            if !self.edited(Some(result)) {
                return;
            }
        }
        let result = self.document.as_mut().map(|d| d.triplet(note));
        if self.edited(result) {
            // A note stays as the first of the three, so typing goes on to the second.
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
        let result = match (&mut self.document, self.selected) {
            (Some(document), Some(note)) => Some(document.delete(note)),
            _ => None,
        };
        self.edited(result);
        self.typed = false;
    }

    /// The selection moved by other means than typing.
    fn select(&mut self, note: Option<NoteRef>) {
        self.selected = note;
        self.typed = false;
        self.pen = None;
    }

    fn history(&mut self, forward: bool) {
        let Some(document) = &mut self.document else { return };
        match if forward { document.redo() } else { document.undo() } {
            Ok(true) => {
                self.typed = false;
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
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("MusicXML", &["musicxml", "mxl", "xml"])
            .pick_file()
        {
            self.open(path);
        }
    }

    fn export(&mut self) {
        let (Some(document), Ok(fonts)) = (&self.document, &self.fonts) else {
            return;
        };
        let name = format!("{}.pdf", document.title);
        let Some(path) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(name).save_file() else {
            return;
        };
        let written = document.pdf(fonts).and_then(|bytes| Ok(std::fs::write(&path, bytes)?));
        self.message = match written {
            Ok(()) => fill(self.lang, "Saved {path}", "path", &path.display().to_string()),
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
        });
    }

    /// Sends the job from a thread of its own: a driver can take long to answer.
    fn send(&mut self, ctx: &egui::Context, printer: Option<String>, copies: u32) {
        let (Some(document), Ok(fonts)) = (&self.document, &self.fonts) else {
            return;
        };
        let pdf = match document.pdf(fonts) {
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
            let (printer, copies) = (dialog.chosen.clone(), dialog.copies);
            self.printing = None;
            self.send(ctx, printer, copies);
        } else if close || response.should_close() {
            self.printing = None;
        }
    }

    fn set_zoom(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(*ZOOM.start(), *ZOOM.end());
    }

    fn commands(&mut self, ui: &egui::Ui) {
        if let Some(result) = self.sent.as_ref().and_then(|sent| sent.try_recv().ok()) {
            self.sent = None;
            self.message = match result {
                Ok(()) => tr(self.lang, "Sent to the printer").to_owned(),
                Err(error) => fill(self.lang, "Could not print: {error}", "error", &error),
            };
        }
        // Keys belong to a dialog while it is open.
        if self.printing.is_some() || self.shortcuts.is_some() || self.new_score.is_some() || self.asking.is_some() {
            return;
        }
        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.select(None);
        }
        if ui.input(|input| input.key_pressed(egui::Key::Backspace)) && self.selected.is_some() {
            self.delete();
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

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr(lang, "New score…")).clicked() {
                self.run(ui.ctx(), "file.new");
            }
            if ui.button(tr(lang, "Open…")).clicked() {
                self.choose_and_open();
            }
            let modified = self.document.as_ref().is_some_and(Document::is_modified);
            if ui.add_enabled(modified, egui::Button::new(tr(lang, "Save"))).clicked() {
                self.save(false);
            }
            if ui
                .add_enabled(
                    self.document.as_ref().is_some_and(Document::can_undo),
                    egui::Button::new(tr(lang, "Undo")),
                )
                .clicked()
            {
                self.history(false);
            }
            if ui
                .add_enabled(
                    self.document.as_ref().is_some_and(Document::can_redo),
                    egui::Button::new(tr(lang, "Redo")),
                )
                .clicked()
            {
                self.history(true);
            }
            ui.separator();
            if ui
                .add_enabled(self.document.is_some(), egui::Button::new(tr(lang, "Save as PDF…")))
                .clicked()
            {
                self.export();
            }
            if ui
                .add_enabled(
                    self.document.is_some() && self.sent.is_none(),
                    egui::Button::new(tr(lang, "Print…")),
                )
                .clicked()
            {
                self.show_print();
            }
            ui.separator();
            if ui.button("−").on_hover_text(tr(lang, "Zoom out")).clicked() {
                self.set_zoom(self.zoom / ZOOM_STEP);
            }
            if ui
                .button(format!("{:.0}%", self.zoom * 100.0))
                .on_hover_text(tr(lang, "Actual Size"))
                .clicked()
            {
                self.set_zoom(1.0);
            }
            if ui.button("+").on_hover_text(tr(lang, "Zoom in")).clicked() {
                self.set_zoom(self.zoom * ZOOM_STEP);
            }
            ui.separator();
            let mut chosen = self.lang;
            egui::ComboBox::from_id_salt("language")
                .selected_text(I18N.name(self.lang))
                .show_ui(ui, |ui| {
                    for language in I18N.languages() {
                        ui.selectable_value(&mut chosen, language, I18N.name(language));
                    }
                });
            if chosen != self.lang {
                let code = I18N.code(chosen).to_owned();
                self.store.update(|prefs| prefs.general.language = code);
                self.apply_prefs(ui.ctx());
            }
            ui.menu_button(tr(lang, "Settings"), |ui| {
                for (command, label) in [
                    ("file.save_as", "Save As…"),
                    ("measure.add", "Add measure"),
                    ("measure.remove", "Remove last measure"),
                    ("app.shortcuts", "Keyboard Shortcuts…"),
                    ("app.export_settings", "Export Settings…"),
                    ("app.import_settings", "Import Settings…"),
                ] {
                    if ui.button(tr(lang, label)).clicked() {
                        ui.close();
                        self.run(ui.ctx(), command);
                    }
                }
            });
        });
    }

    /// What can be done with the selected note, each button saying its key.
    fn note_bar(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let Some(name) = self.selected.and_then(|n| self.document.as_ref()?.name_of(n)) else {
            return;
        };
        let mut command = None;
        ui.horizontal_wrapped(|ui| {
            for (id, value, label) in LENGTHS {
                let chosen = name.length.is_some_and(|l| l.0 == value);
                if self.note_button(ui, id, label, chosen) {
                    command = Some(id);
                }
            }
            if self.note_button(ui, "note.dot", "•", name.length.is_some_and(|l| l.1 > 0)) {
                command = Some("note.dot");
            }
            for (id, label) in [("note.rest", tr(lang, "Rest")), ("note.triplet", tr(lang, "Triplet"))] {
                if self.note_button(ui, id, label, id == "note.triplet" && name.tuplet) {
                    command = Some(id);
                }
            }
            ui.separator();
            for (id, label) in [("note.sharpen", "♯ +"), ("note.flatten", "♭ −")] {
                if !name.rest && self.note_button(ui, id, label, false) {
                    command = Some(id);
                }
            }
            if !name.rest && self.note_button(ui, "note.tie", tr(lang, "Tie"), false) {
                command = Some("note.tie");
            }
            if !name.rest && self.note_button(ui, "note.delete", tr(lang, "Delete note"), false) {
                command = Some("note.delete");
            }
            ui.separator();
            ui.label(tr(lang, "A–G: notes, Shift+A–G: chord."));
        });
        if let Some(command) = command {
            self.run(ui.ctx(), command);
        }
    }

    fn note_button(&self, ui: &mut egui::Ui, command: &str, label: &str, chosen: bool) -> bool {
        let Some(&(_, english, _)) = COMMANDS.iter().find(|c| c.0 == command) else {
            return false;
        };
        let binding = self.keymap.bindings(&CommandRef::new(command));
        let key = binding.first().map(|b| b.trigger.chord.to_string());
        let name = tr(self.lang, english);
        let tip = key.map_or_else(|| name.to_owned(), |key| format!("{name} ({key})"));
        let response = ui.add(egui::Button::selectable(chosen, label)).on_hover_text(&tip);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, &tip));
        response.clicked()
    }

    fn sheets(&mut self, ui: &mut egui::Ui) {
        let (Some(document), Ok(fonts)) = (&self.document, &self.fonts) else {
            ui.centered_and_justified(|ui| ui.label(tr(self.lang, "Create a new score, open a MusicXML file, or drop one here.")));
            return;
        };
        let (width, height) = document.page_size();
        let size = egui::vec2(width, height) * self.zoom;
        let scale = self.zoom * ui.pixels_per_point();
        let chosen = self.selected.and_then(|note| document.place_of(note));
        let reveal = std::mem::take(&mut self.reveal);
        let mut clicked = None;
        egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                for (index, drawn) in self.pages.iter_mut().enumerate() {
                    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                    if let Some(at) = response.interact_pointer_pos().filter(|_| response.clicked()) {
                        let at = (at - rect.min) / self.zoom;
                        clicked = Some(document.note_at(index, at.x, at.y));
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
                        // The pages are white in every theme, so the mark keeps one colour.
                        let colour = egui::Color32::from_rgb(0x8A, 0x3F, 0x9E);
                        ui.painter()
                            .rect_stroke(mark, 3.0, egui::Stroke::new(2.0, colour), egui::StrokeKind::Outside);
                    }
                    ui.add_space(16.0);
                }
            });
        });
        if let Some(note) = clicked {
            self.select(note);
        }
    }

    /// Says which note is chosen, on screen and to a screen reader.
    fn selection_line(&self) -> Option<String> {
        let name = self.document.as_ref()?.name_of(self.selected?)?;
        let line = if name.rest {
            tr(self.lang, "Rest").to_owned()
        } else {
            fill(self.lang, "Note {pitch}", "pitch", &name.pitch)
        };
        let line = format!("{line}, {}", fill(self.lang, "measure {n}", "n", &name.measure));
        Some(if name.part.is_empty() {
            line
        } else {
            format!("{line}, {}", name.part)
        })
    }
}

impl eframe::App for Viewer {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.commands(ui);
        if std::mem::take(&mut self.repaint) {
            ui.ctx().request_repaint();
        }
        egui::Panel::top("toolbar").show(ui, |ui| {
            self.toolbar(ui);
            self.note_bar(ui);
        });
        self.print_dialog(ui.ctx());
        self.new_score_dialog(ui.ctx());
        self.shortcut_dialog(ui.ctx());
        self.unsaved_dialog(ui.ctx());
        let selection = self.selection_line();
        if selection.is_some() || !self.message.is_empty() {
            egui::Panel::bottom("message").show(ui, |ui| {
                if let Some(selection) = &selection {
                    let response = ui.label(selection);
                    ui.ctx()
                        .accesskit_node_builder(response.id, |node| node.set_live(egui::accesskit::Live::Polite));
                }
                if !self.message.is_empty() {
                    ui.label(&self.message);
                }
            });
        }
        egui::CentralPanel::default().show(ui, |ui| self.sheets(ui));
        if (self.store.get().general.zoom - self.zoom).abs() > f32::EPSILON {
            let zoom = self.zoom;
            self.store.update(|prefs| prefs.general.zoom = zoom);
        }
        self.store.tick(std::time::Instant::now());
        if self.store.is_dirty() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(600));
        }
    }

    fn on_exit(&mut self) {
        if let Err(error) = self.store.flush() {
            log::warn!("settings were not saved: {error}");
        }
    }
}
