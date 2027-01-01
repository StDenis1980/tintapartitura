//! The panels beside the score: the parts and a map of the measures on the left, what is
//! selected and the measure it is in on the right.

use craft_notation::{INSTRUMENTS, Instrument, NoteValue};
use eframe::egui;

use crate::new_score::key_label;
use crate::window::{LENGTHS, Viewer};
use tintapartitura::CLEF_NAMES;
use tintapartitura::text::{fill, tr};

/// The measures on one line of the map.
const ACROSS: usize = 4;

/// The dynamics the panel offers, with their commands.
const DYNAMICS: [(&str, &str); 6] = [
    ("note.dynamic_pp", "pp"),
    ("note.dynamic_p", "p"),
    ("note.dynamic_mp", "mp"),
    ("note.dynamic_mf", "mf"),
    ("note.dynamic_f", "f"),
    ("note.dynamic_ff", "ff"),
];

const MARKS: [(&str, &str); 13] = [
    ("note.mark_staccato", "Staccato"),
    ("note.mark_accent", "Accent"),
    ("note.mark_tenuto", "Tenuto"),
    ("note.mark_strong-accent", "Marcato"),
    ("note.mark_fermata", "Fermata"),
    ("note.mark_breath-mark", "Breath mark"),
    ("note.mark_trill-mark", "Trill"),
    ("note.mark_turn", "Turn"),
    ("note.mark_inverted-turn", "Inverted turn"),
    ("note.mark_mordent", "Mordent"),
    ("note.mark_inverted-mordent", "Inverted mordent"),
    ("note.mark_up-bow", "Up bow"),
    ("note.mark_down-bow", "Down bow"),
];

/// The meters the panel offers.
const METERS: [(u8, u8); 9] = [(2, 4), (3, 4), (4, 4), (5, 4), (2, 2), (3, 8), (6, 8), (9, 8), (12, 8)];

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
            ui.menu_button(tr(lang, "Add an instrument"), |ui| {
                for instrument in &INSTRUMENTS {
                    if ui.button(tr(lang, instrument.name)).clicked() {
                        add = Some(instrument);
                    }
                }
            });
            if parts.len() > 1 && self.selected.is_some() {
                let name = parts.get(part).map(String::as_str).unwrap_or_default();
                if ui.button(fill(lang, "Remove “{name}”", "name", name)).clicked() {
                    remove = Some(part);
                }
            }
            heading(ui, tr(lang, "Measure map"));
            let passage = self.passage().filter(|_| self.selected.is_some_and(|s| s.part == part));
            egui::Grid::new("measure map").spacing([4.0, 4.0]).show(ui, |ui| {
                for (i, (number, filled)) in map.iter().enumerate() {
                    let mut text = egui::RichText::new(number);
                    // Measures that have notes stand out, in weight as well as in colour.
                    // The chosen one keeps the colour written on the accent.
                    let picked = here == Some(i) || passage.is_some_and(|(a, b)| (a..=b).contains(&i));
                    if !picked {
                        text = if *filled { text.strong() } else { text.weak() };
                    }
                    let button = egui::Button::selectable(picked, text).min_size(egui::vec2(34.0, 28.0));
                    let button = if *filled && !picked {
                        button.fill(ui.visuals().widgets.inactive.weak_bg_fill)
                    } else {
                        button
                    };
                    let response = ui.add(button);
                    let name = fill(lang, "measure {n}", "n", number);
                    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, picked, &name));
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
            self.go_to(part, measure, ui.input(|input| input.modifiers.shift));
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
        let (mut key, mut new_meter) = (None, None);
        let (mut clef, mut pickup) = (None, None);
        let now_clef = document.clef_of(note);
        let meter_now = meter.clone();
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
            ui.horizontal_wrapped(|ui| {
                for (id, label) in MARKS {
                    if (!name.rest || id == "note.mark_fermata") && ui.button(tr(lang, label)).clicked() {
                        command = Some(id);
                    }
                }
            });
            if !name.rest {
                heading(ui, tr(lang, "Dynamics"));
                ui.horizontal_wrapped(|ui| {
                    for (id, mark) in DYNAMICS {
                        if self.panel_button(ui, id, mark, false) {
                            command = Some(id);
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for (id, label) in [("note.slur", "Slur"), ("note.unslur", "Remove slur")] {
                        if ui.button(tr(lang, label)).clicked() {
                            command = Some(id);
                        }
                    }
                });
            }
            ui.separator();
            if let Some((beats, unit)) = meter {
                heading(ui, tr(lang, "Time signature"));
                let beats: Vec<String> = beats.iter().map(u32::to_string).collect();
                let now = format!("{}/{unit}", beats.join("+"));
                egui::ComboBox::from_id_salt("meter").selected_text(&now).show_ui(ui, |ui| {
                    for (beats, unit) in METERS {
                        let text = format!("{beats}/{unit}");
                        if ui.selectable_label(text == now, &text).clicked() && text != now {
                            new_meter = Some((beats, unit));
                        }
                    }
                });
                if ui.small_button(tr(lang, "Change the music too…")).clicked() {
                    command = Some("measure.change_meter");
                }
            }
            heading(ui, tr(lang, "Key signature"));
            // "0" alone says nothing: with no signs, say so.
            let label = |fifths: i8| {
                if fifths == 0 {
                    format!("{} (C / Am)", tr(lang, "No sharps or flats"))
                } else {
                    key_label(fifths)
                }
            };
            egui::ComboBox::from_id_salt("key").selected_text(label(fifths)).show_ui(ui, |ui| {
                for choice in -7..=7 {
                    if ui.selectable_label(choice == fifths, label(choice)).clicked() && choice != fifths {
                        key = Some(choice);
                    }
                }
            });
            if let Some(now) = now_clef {
                heading(ui, tr(lang, "Clef"));
                let name = |i: usize| tr(lang, CLEF_NAMES.get(i).copied().unwrap_or_default());
                egui::ComboBox::from_id_salt("clef").selected_text(name(now)).show_ui(ui, |ui| {
                    for choice in 0..CLEF_NAMES.len() {
                        if ui.selectable_label(choice == now, name(choice)).clicked() && choice != now {
                            clef = Some(choice);
                        }
                    }
                });
            }
            // Only the first measure can be a pickup.
            if note.measure == 0
                && let Some((beats, _)) = &meter_now
            {
                heading(ui, tr(lang, "Pickup measure"));
                let count: u32 = beats.iter().sum();
                egui::ComboBox::from_id_salt("pickup")
                    .selected_text(tr(lang, "Beats…"))
                    .show_ui(ui, |ui| {
                        for choice in 0..count.min(32) {
                            let text = if choice == 0 {
                                tr(lang, "No pickup").to_owned()
                            } else {
                                choice.to_string()
                            };
                            if ui.selectable_label(false, text).clicked() {
                                pickup = u8::try_from(choice).ok();
                            }
                        }
                    });
            }
        });
        if let Some(command) = command {
            self.run(ui.ctx(), command);
        }
        if let Some(clef) = clef {
            let result = self.document.as_mut().map(|d| d.set_clef(note, clef));
            self.edited(result);
        }
        if let Some(beats) = pickup {
            let result = self.document.as_mut().map(|d| d.set_pickup(beats));
            if self.edited(result) {
                let here = self.document.as_ref().and_then(|d| d.first_in(note.part, 0));
                self.select(here);
            }
        }
        if let Some(fifths) = key {
            let result = self.document.as_mut().map(|d| d.set_key(note, fifths));
            self.edited(result);
        }
        if let Some((beats, unit)) = new_meter {
            let result = self.document.as_mut().map(|d| d.set_meter(note.measure, beats, unit));
            self.edited(result);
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
    fn go_to(&mut self, part: usize, measure: usize, shift: bool) {
        let Some(note) = self.document.as_ref().and_then(|d| d.first_in(part, measure)) else {
            return;
        };
        self.reveal = true;
        self.clicked(note, shift);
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
