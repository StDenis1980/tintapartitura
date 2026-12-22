//! The viewer window: the pages one under another, with zoom and PDF export.

use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui;
use tintapartitura::text::{I18N, fill, tr};
use tintapartitura::{Document, Fonts};

const ZOOM: std::ops::RangeInclusive<f32> = 0.25..=4.0;
const ZOOM_STEP: f32 = 1.25;

const OPEN: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::O);
const EXPORT: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::E);
const PRINT: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::P);
const ZOOM_IN: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Plus);
const ZOOM_OUT: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Minus);
const ZOOM_RESET: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Num0);

struct Viewer {
    fonts: Result<Fonts, String>,
    document: Option<Document>,
    /// A drawn page and the pixel scale it was drawn at.
    pages: Vec<Option<(f32, egui::TextureHandle)>>,
    zoom: f32,
    message: String,
    lang: craft_i18n::Lang,
    printing: Option<PrintDialog>,
    /// The answer of a print job that is being sent.
    sent: Option<mpsc::Receiver<Result<(), String>>>,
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
        Box::new(|_| {
            let mut viewer = Viewer {
                fonts: Fonts::load().map_err(|e| e.to_string()),
                document: None,
                pages: Vec::new(),
                zoom: 1.0,
                message: String::new(),
                lang: I18N.system_lang(),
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
    fn open(&mut self, path: PathBuf) {
        match Document::open(&path) {
            Ok(document) => {
                self.message = if document.skipped.is_empty() {
                    String::new()
                } else {
                    fill(self.lang, "Not shown from this file: {list}", "list", &document.skipped.join(", "))
                };
                self.pages = std::iter::repeat_with(|| None).take(document.page_count()).collect();
                self.document = Some(document);
            }
            Err(error) => self.message = fill(self.lang, "Could not open the file: {error}", "error", &error.to_string()),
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
        // Keys belong to the dialog while it is open.
        if self.printing.is_some() {
            return;
        }
        let pressed = |shortcut| ui.input_mut(|input| input.consume_shortcut(shortcut));
        if pressed(&OPEN) {
            self.choose_and_open();
        }
        if pressed(&PRINT) {
            self.show_print();
        }
        if pressed(&EXPORT) {
            self.export();
        }
        if pressed(&ZOOM_IN) {
            self.set_zoom(self.zoom * ZOOM_STEP);
        }
        if pressed(&ZOOM_OUT) {
            self.set_zoom(self.zoom / ZOOM_STEP);
        }
        if pressed(&ZOOM_RESET) {
            self.set_zoom(1.0);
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
        ui.horizontal(|ui| {
            if ui.button(tr(lang, "Open…")).clicked() {
                self.choose_and_open();
            }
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
            egui::ComboBox::from_id_salt("language")
                .selected_text(I18N.name(self.lang))
                .show_ui(ui, |ui| {
                    for language in I18N.languages() {
                        ui.selectable_value(&mut self.lang, language, I18N.name(language));
                    }
                });
        });
    }

    fn sheets(&mut self, ui: &mut egui::Ui) {
        let (Some(document), Ok(fonts)) = (&self.document, &self.fonts) else {
            ui.centered_and_justified(|ui| ui.label(tr(self.lang, "Open a MusicXML score, or drop one here.")));
            return;
        };
        let (width, height) = document.page_size();
        let size = egui::vec2(width, height) * self.zoom;
        let scale = self.zoom * ui.pixels_per_point();
        egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                for (index, drawn) in self.pages.iter_mut().enumerate() {
                    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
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
                    ui.add_space(16.0);
                }
            });
        });
    }
}

impl eframe::App for Viewer {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.commands(ui);
        egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        self.print_dialog(ui.ctx());
        if !self.message.is_empty() {
            egui::Panel::bottom("message").show(ui, |ui| ui.label(&self.message));
        }
        egui::CentralPanel::default().show(ui, |ui| self.sheets(ui));
    }
}
