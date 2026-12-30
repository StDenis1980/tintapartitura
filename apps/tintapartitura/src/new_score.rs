//! The window that sets up an empty score: everything on one page, ready to create as it opens.

use craft_i18n::Lang;
use craft_notation::{INSTRUMENTS, Instrument, NewScore};
use eframe::egui;

use tintapartitura::staff_names;
use tintapartitura::text::{fill, tr};

/// The meters offered as one click.
const METERS: [(u8, u8); 5] = [(4, 4), (3, 4), (2, 4), (2, 2), (6, 8)];
/// Each key signature as its major and minor key, from seven flats to seven sharps.
const KEYS: [&str; 15] = [
    "C♭ / A♭m",
    "G♭ / E♭m",
    "D♭ / B♭m",
    "A♭ / Fm",
    "E♭ / Cm",
    "B♭ / Gm",
    "F / Dm",
    "C / Am",
    "G / Em",
    "D / Bm",
    "A / F♯m",
    "E / C♯m",
    "B / G♯m",
    "F♯ / D♯m",
    "C♯ / A♯m",
];

pub struct NewScoreDialog {
    title: String,
    composer: String,
    parts: Vec<&'static Instrument>,
    fifths: i8,
    meter: (u8, u8),
    measures: u32,
    /// The names of the kept templates, and the one chosen.
    templates: Vec<String>,
    template: Option<String>,
}

pub enum Answer {
    Open,
    Cancel,
    Create(String),
    FromTemplate {
        name: String,
        title: String,
        composer: String,
        measures: u32,
    },
    /// The person asks to delete the template.
    Forget(String),
}

impl Default for NewScoreDialog {
    fn default() -> Self {
        Self {
            title: String::new(),
            composer: String::new(),
            parts: INSTRUMENTS.iter().take(1).collect(),
            fifths: 0,
            meter: (4, 4),
            measures: 16,
            templates: Vec::new(),
            template: None,
        }
    }
}

pub fn key_label(fifths: i8) -> String {
    let signs = match fifths {
        0 => "0".to_owned(),
        n if n > 0 => format!("{n} ♯"),
        n => format!("{} ♭", -n),
    };
    let name = KEYS.get(usize::try_from(i16::from(fifths) + 7).unwrap_or(7)).copied().unwrap_or("");
    format!("{signs}   {name}")
}

impl NewScoreDialog {
    /// The window, offering the kept templates.
    pub fn with_templates(templates: Vec<String>) -> Self {
        Self {
            templates,
            ..Self::default()
        }
    }

    /// Takes a deleted template off the list.
    pub fn forget(&mut self, name: &str) {
        self.templates.retain(|t| t != name);
        self.template = None;
    }

    pub fn show(&mut self, ctx: &egui::Context, lang: Lang) -> Answer {
        let mut answer = Answer::Open;
        let response = egui::Modal::new(egui::Id::unique("new score")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(tr(lang, "New score"));
            egui::Grid::new("new score fields")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    if !self.templates.is_empty() {
                        let label = ui.label(tr(lang, "Template"));
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt("template")
                                .width(220.0)
                                .selected_text(self.template.clone().unwrap_or_else(|| tr(lang, "None").to_owned()))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.template, None, tr(lang, "None"));
                                    for name in &self.templates {
                                        ui.selectable_value(&mut self.template, Some(name.clone()), name);
                                    }
                                })
                                .response
                                .labelled_by(label.id);
                            if let Some(name) = &self.template
                                && ui.button(tr(lang, "Delete")).clicked()
                            {
                                answer = Answer::Forget(name.clone());
                            }
                        });
                        ui.end_row();
                    }

                    for (label, text) in [(tr(lang, "Title"), &mut self.title), (tr(lang, "Composer"), &mut self.composer)] {
                        let label = ui.label(label);
                        ui.add(egui::TextEdit::singleline(text).desired_width(300.0)).labelled_by(label.id);
                        ui.end_row();
                    }

                    // A template says who plays, in what key and time.
                    if self.template.is_some() {
                        self.length(ui, lang);
                        return;
                    }

                    ui.label(tr(lang, "Instruments"));
                    ui.vertical(|ui| self.instruments(ui, lang));
                    ui.end_row();

                    ui.label(tr(lang, "Time signature"));
                    ui.horizontal_wrapped(|ui| {
                        for (beats, unit) in METERS {
                            ui.selectable_value(&mut self.meter, (beats, unit), format!("{beats}/{unit}"));
                        }
                        ui.add(egui::DragValue::new(&mut self.meter.0).range(1..=32))
                            .on_hover_text(tr(lang, "Beats in a measure"));
                        ui.label("/");
                        egui::ComboBox::from_id_salt("beat unit")
                            .width(40.0)
                            .selected_text(self.meter.1.to_string())
                            .show_ui(ui, |ui| {
                                for unit in [1, 2, 4, 8, 16, 32] {
                                    ui.selectable_value(&mut self.meter.1, unit, unit.to_string());
                                }
                            });
                    });
                    ui.end_row();

                    let label = ui.label(tr(lang, "Key signature"));
                    egui::ComboBox::from_id_salt("key")
                        .selected_text(key_label(self.fifths))
                        .show_ui(ui, |ui| {
                            for fifths in -7..=7 {
                                ui.selectable_value(&mut self.fifths, fifths, key_label(fifths));
                            }
                        })
                        .response
                        .labelled_by(label.id);
                    ui.end_row();

                    self.length(ui, lang);
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ready = self.template.is_some() || !self.parts.is_empty();
                let create = ui.add_enabled(ready, egui::Button::new(tr(lang, "Create")));
                if create.clicked() {
                    answer = self.created(lang);
                }
                if ui.button(tr(lang, "Cancel")).clicked() {
                    answer = Answer::Cancel;
                }
            });
        });
        if matches!(answer, Answer::Open) {
            // Enter creates from anywhere in the window but a button, which it presses.
            if ctx.input(|input| input.key_pressed(egui::Key::Enter))
                && ctx.memory(|m| m.focused()).is_none()
                && (self.template.is_some() || !self.parts.is_empty())
            {
                answer = self.created(lang);
            } else if response.should_close() {
                answer = Answer::Cancel;
            }
        }
        answer
    }

    fn length(&mut self, ui: &mut egui::Ui, lang: Lang) {
        let label = ui.label(tr(lang, "Measures"));
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut self.measures).range(1..=2000))
                .labelled_by(label.id);
            ui.weak(tr(lang, "More are added as you write."));
        });
        ui.end_row();
    }

    fn instruments(&mut self, ui: &mut egui::Ui, lang: Lang) {
        let mut remove = None;
        let mut raise = None;
        for (i, name) in staff_names(lang, &self.parts).into_iter().enumerate() {
            ui.horizontal(|ui| {
                let button = |ui: &mut egui::Ui, enabled: bool, sign: &str, english: &'static str| {
                    let tip = fill(lang, english, "name", &name);
                    let response = ui.add_enabled(enabled, egui::Button::new(sign).small()).on_hover_text(&tip);
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &tip));
                    response.clicked()
                };
                if button(ui, true, "×", "Remove {name}") {
                    remove = Some(i);
                }
                if button(ui, i > 0, "⏶", "Move {name} up") {
                    raise = Some(i);
                }
                ui.label(&name);
            });
        }
        if let Some(i) = remove {
            self.parts.remove(i);
        }
        if let Some(i) = raise.filter(|i| *i > 0) {
            self.parts.swap(i, i - 1);
        }
        ui.menu_button(tr(lang, "Add instrument"), |ui| {
            for instrument in &INSTRUMENTS {
                if ui.button(tr(lang, instrument.name)).clicked() {
                    self.parts.push(instrument);
                    ui.close();
                }
            }
        });
    }

    fn created(&self, lang: Lang) -> Answer {
        let title = self.title.trim();
        let title = if title.is_empty() { tr(lang, "Untitled score") } else { title };
        if let Some(name) = &self.template {
            return Answer::FromTemplate {
                name: name.clone(),
                title: title.to_owned(),
                composer: self.composer.trim().to_owned(),
                measures: self.measures,
            };
        }
        let names = staff_names(lang, &self.parts);
        let score = NewScore {
            title,
            composer: self.composer.trim(),
            parts: self.parts.iter().copied().zip(names).collect(),
            fifths: self.fifths,
            beats: self.meter.0,
            beat_type: self.meter.1,
            measures: self.measures,
        };
        craft_notation::new_score(&score).map_or(Answer::Cancel, Answer::Create)
    }
}
