//! The panels beside the score: the parts and a map of the measures on the left, what is
//! selected and the measure it is in on the right.

use craft_notation::{INSTRUMENTS, Instrument, NoteValue};
use eframe::egui;

use crate::new_score::key_label;
use crate::window::{LENGTHS, Viewer};
use tintapartitura::text::{fill, tr};

/// The measures on one line of the map.
const ACROSS: usize = 4;

/// A heading of a panel.
fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(text).strong());
}

impl Viewer {
    pub fn parts_panel(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let Some(document) = &self.document else { return };
        let parts = document.parts();
        let part = self.selected.map_or(0, |n| n.part);
        let here = self.selected.map(|n| n.measure);
        let map = document.measures(part);
        let mut go = None;
        let (mut add, mut remove) = (None, None);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            heading(ui, tr(lang, "Parts"));
            for (i, name) in parts.iter().enumerate() {
                let number = fill(lang, "Part {n}", "n", &(i + 1).to_string());
                let name = if name.is_empty() { &number } else { name };
                if ui.selectable_label(self.selected.is_some() && i == part, name).clicked() {
                    go = Some((i, here.unwrap_or(0)));
                }
            }
            if parts.len() > 1 && self.selected.is_some() {
                let name = parts.get(part).map(String::as_str).unwrap_or_default();
                if ui.button(fill(lang, "Remove “{name}”", "name", name)).clicked() {
                    remove = Some(part);
                }
            }
            ui.menu_button(tr(lang, "Add an instrument"), |ui| {
                for instrument in &INSTRUMENTS {
                    if ui.button(tr(lang, instrument.name)).clicked() {
                        add = Some(instrument);
                    }
                }
            });
            heading(ui, tr(lang, "Measure map"));
            egui::Grid::new("measure map").spacing([4.0, 4.0]).show(ui, |ui| {
                for (i, (number, filled)) in map.iter().enumerate() {
                    let mut text = egui::RichText::new(number);
                    // Measures that have notes stand out, in weight as well as in colour.
                    // The chosen one keeps the colour written on the accent.
                    if here != Some(i) {
                        text = if *filled { text.strong() } else { text.weak() };
                    }
                    let button = egui::Button::selectable(here == Some(i), text).min_size(egui::vec2(34.0, 28.0));
                    let button = if *filled && here != Some(i) {
                        button.fill(ui.visuals().widgets.inactive.weak_bg_fill)
                    } else {
                        button
                    };
                    let response = ui.add(button);
                    let name = fill(lang, "measure {n}", "n", number);
                    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, here == Some(i), &name));
                    if response.clicked() {
                        go = Some((part, i));
                    }
                    if i % ACROSS == ACROSS - 1 {
                        ui.end_row();
                    }
                }
            });
        });
        if let Some(instrument) = add {
            self.add_instrument(instrument);
        }
        if let Some(part) = remove {
            self.remove_instrument(part);
        }
        if let Some((part, measure)) = go {
            self.go_to(part, measure);
        }
    }

    pub fn properties_panel(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let (Some(document), Some(note)) = (&self.document, self.selected) else {
            heading(ui, tr(lang, "Properties"));
            ui.label(egui::RichText::new(tr(lang, "Click a note or a rest to write there.")).weak());
            return;
        };
        let Some(name) = document.name_of(note) else { return };
        let (meter, fifths) = document.signature_at(note.part, note.measure);
        let mut command = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            heading(ui, if name.rest { tr(lang, "Rest") } else { tr(lang, "Note") });
            if !name.rest {
                ui.label(egui::RichText::new(&name.pitch).size(20.0).strong());
            }
            ui.label(egui::RichText::new(fill(lang, "measure {n}", "n", &name.measure)).weak());
            if !name.rest {
                heading(ui, tr(lang, "Pitch"));
                ui.horizontal(|ui| {
                    for (id, sign) in [("note.step_down", "−"), ("note.step_up", "+")] {
                        if self.panel_button(ui, id, sign, false) {
                            command = Some(id);
                        }
                    }
                });
            }
            heading(ui, tr(lang, "Length"));
            ui.horizontal_wrapped(|ui| {
                for (id, value) in LENGTHS {
                    let label = match value {
                        NoteValue::Whole => "1",
                        NoteValue::Half => "1/2",
                        NoteValue::Quarter => "1/4",
                        NoteValue::Eighth => "1/8",
                        NoteValue::N16 => "1/16",
                        _ => "1/32",
                    };
                    if self.panel_button(ui, id, label, name.length.is_some_and(|l| l.0 == value)) {
                        command = Some(id);
                    }
                }
            });
            let mut dotted = name.length.is_some_and(|l| l.1 > 0);
            if ui
                .add_enabled(name.length.is_some(), egui::Checkbox::new(&mut dotted, tr(lang, "Dot")))
                .changed()
            {
                command = Some("note.dot");
            }
            ui.separator();
            if let Some((beats, unit)) = meter {
                heading(ui, tr(lang, "Time signature"));
                let beats: Vec<String> = beats.iter().map(u32::to_string).collect();
                ui.label(format!("{}/{unit}", beats.join("+")));
            }
            heading(ui, tr(lang, "Key signature"));
            // "0" alone says nothing: with no signs, say so.
            ui.label(if fifths == 0 {
                format!("{} (C / Am)", tr(lang, "No sharps or flats"))
            } else {
                key_label(fifths)
            });
        });
        if let Some(command) = command {
            self.run(ui.ctx(), command);
        }
    }

    fn panel_button(&self, ui: &mut egui::Ui, command: &str, label: &str, chosen: bool) -> bool {
        let name = self.name_of_command(command);
        let button = egui::Button::selectable(chosen, label).min_size(egui::vec2(34.0, 30.0));
        let response = ui.add(button).on_hover_text(&name);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, &name));
        response.clicked()
    }

    fn add_instrument(&mut self, instrument: &'static Instrument) {
        let lang = self.lang;
        let result = self.document.as_mut().map(|d| d.add_instrument(instrument, lang));
        self.edited(result);
    }

    fn remove_instrument(&mut self, part: usize) {
        // Notes are counted within a part, so what was selected no longer names them.
        self.select(None);
        let result = self.document.as_mut().map(|d| d.remove_instrument(part));
        self.edited(result);
    }

    /// Selects the start of a measure of a part.
    fn go_to(&mut self, part: usize, measure: usize) {
        let Some(note) = self.document.as_ref().and_then(|d| d.first_in(part, measure)) else {
            return;
        };
        self.reveal = true;
        self.select(Some(note));
    }

    /// A button that shows or hides one of the panels, drawn as the window with that side marked.
    pub fn panel_toggle(&mut self, ui: &mut egui::Ui, command: &'static str, shown: bool, left: bool) {
        let name = self.name_of_command(command);
        let (rect, response) = ui.allocate_exact_size(egui::vec2(32.0, 28.0), egui::Sense::click());
        let visuals = ui.style().interact_selectable(&response, shown);
        let painter = ui.painter();
        painter.rect_filled(rect, 6.0, visuals.weak_bg_fill);
        let icon = rect.shrink2(egui::vec2(7.0, 6.0));
        let line = egui::Stroke::new(1.5, visuals.fg_stroke.color);
        painter.rect_stroke(icon, 3.0, line, egui::StrokeKind::Middle);
        let x = if left { icon.left() + 6.0 } else { icon.right() - 6.0 };
        painter.line_segment([egui::pos2(x, icon.top()), egui::pos2(x, icon.bottom())], line);
        if response.has_focus() {
            painter.rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(1.5, ui.visuals().hyperlink_color),
                egui::StrokeKind::Outside,
            );
        }
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, shown, &name));
        if response.on_hover_text(&name).clicked() {
            self.run(ui.ctx(), command);
        }
    }
}
