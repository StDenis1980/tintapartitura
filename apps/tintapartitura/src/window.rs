//! The viewer window: the pages one under another, with zoom and PDF export.

use std::path::PathBuf;

use eframe::egui;
use tintapartitura::{Document, Fonts};

const ZOOM: std::ops::RangeInclusive<f32> = 0.25..=4.0;
const ZOOM_STEP: f32 = 1.25;

const OPEN: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::O);
const EXPORT: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::E);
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
                    format!("Not shown from this file: {}", document.skipped.join(", "))
                };
                self.pages = std::iter::repeat_with(|| None).take(document.page_count()).collect();
                self.document = Some(document);
            }
            Err(error) => self.message = error.to_string(),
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
            Ok(()) => format!("Saved {}", path.display()),
            Err(error) => error.to_string(),
        };
    }

    fn set_zoom(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(*ZOOM.start(), *ZOOM.end());
    }

    fn commands(&mut self, ui: &egui::Ui) {
        let pressed = |shortcut| ui.input_mut(|input| input.consume_shortcut(shortcut));
        if pressed(&OPEN) {
            self.choose_and_open();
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
        ui.horizontal(|ui| {
            if ui.button("Open…").clicked() {
                self.choose_and_open();
            }
            if ui.add_enabled(self.document.is_some(), egui::Button::new("Save as PDF…")).clicked() {
                self.export();
            }
            ui.separator();
            if ui.button("−").on_hover_text("Zoom out").clicked() {
                self.set_zoom(self.zoom / ZOOM_STEP);
            }
            if ui
                .button(format!("{:.0}%", self.zoom * 100.0))
                .on_hover_text("Actual size")
                .clicked()
            {
                self.set_zoom(1.0);
            }
            if ui.button("+").on_hover_text("Zoom in").clicked() {
                self.set_zoom(self.zoom * ZOOM_STEP);
            }
        });
    }

    fn sheets(&mut self, ui: &mut egui::Ui) {
        let (Some(document), Ok(fonts)) = (&self.document, &self.fonts) else {
            ui.centered_and_justified(|ui| ui.label("Open a MusicXML score, or drop one here."));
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
                            .alt_text(format!("Page {}", index + 1))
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
        if !self.message.is_empty() {
            egui::Panel::bottom("message").show(ui, |ui| ui.label(&self.message));
        }
        egui::CentralPanel::default().show(ui, |ui| self.sheets(ui));
    }
}
