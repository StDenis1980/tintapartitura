//! The window that changes the meter of music that is already written: what to do with the
//! notes, how much of the score, and what would come of it, shown before anything changes.

use craft_i18n::Lang;
use craft_notation::MeterPlan;
use eframe::egui;

use tintapartitura::text::{fill, tr};
use tintapartitura::{Document, MeterArgs};

/// The meters offered as one click.
const METERS: [(u8, u8); 6] = [(4, 4), (3, 4), (2, 4), (2, 2), (6, 8), (12, 8)];
/// How much longer or shorter the notes get; the label is the English key.
const RATIOS: [(&str, &str); 4] = [("×2", "2/1"), ("×4", "4/1"), ("÷2", "1/2"), ("÷4", "1/4")];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Signature,
    Rebar,
    Scale,
}

pub enum Answer {
    Open,
    Cancel,
    /// Change the score as asked.
    Apply(MeterArgs),
}

pub struct MeterDialog {
    mode: Mode,
    meter: (u8, u8),
    ratio: usize,
    whole: bool,
    from: usize,
    to: usize,
    inner: &'static str,
    remainder: &'static str,
    tempo: bool,
    confirm: bool,
    /// What the last look at the score said, for the asks it was made with.
    seen: Option<(MeterArgs, Result<MeterPlan, String>)>,
}

impl MeterDialog {
    /// A dialog for the measure the cursor is in (counted from 1).
    pub fn new(measure: usize) -> Self {
        Self {
            mode: Mode::Rebar,
            meter: (3, 4),
            ratio: 0,
            whole: true,
            from: measure.max(1),
            to: measure.max(1),
            inner: "ask",
            remainder: "block",
            tempo: true,
            confirm: false,
            seen: None,
        }
    }

    fn args(&self) -> MeterArgs {
        let mode = match self.mode {
            Mode::Signature => "signature",
            Mode::Rebar => "rebar",
            Mode::Scale => "scale",
        };
        MeterArgs {
            mode: Some(mode.into()),
            beats: Some(self.meter.0),
            beat_type: Some(self.meter.1),
            ratio: (self.mode == Mode::Scale).then(|| RATIOS[self.ratio].1.to_owned()),
            from: (!self.whole).then_some(self.from),
            to: (!self.whole).then_some(self.to.max(self.from)),
            inner: Some(self.inner.into()),
            remainder: Some(self.remainder.into()),
            keep_tempo: Some(self.tempo),
            confirm: Some(self.confirm),
            dry_run: None,
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, lang: Lang, document: &Document) -> Answer {
        let mut answer = Answer::Open;
        let args = self.args();
        if self.seen.as_ref().is_none_or(|(old, _)| *old != args) {
            let plan = args
                .build()
                .map_err(|e| e.to_string())
                .and_then(|change| document.preview_meter_change(&change).map_err(|e| e.to_string()));
            self.seen = Some((args.clone(), plan));
        }
        let response = egui::Modal::new(egui::Id::unique("change meter")).show(ctx, |ui| {
            ui.set_width(540.0);
            ui.heading(tr(lang, "Change the time signature of the music"));
            ui.add_space(4.0);
            ui.radio_value(
                &mut self.mode,
                Mode::Signature,
                tr(lang, "Change only the sign; the notes stay as they are"),
            );
            ui.radio_value(
                &mut self.mode,
                Mode::Rebar,
                tr(lang, "Keep the notes, move the bar lines (ties join the pieces)"),
            );
            ui.radio_value(
                &mut self.mode,
                Mode::Scale,
                tr(lang, "Make the notes longer or shorter, then count them again"),
            );
            ui.add_space(6.0);
            egui::Grid::new("meter fields").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label(tr(lang, "New time signature"));
                ui.horizontal_wrapped(|ui| {
                    for (beats, unit) in METERS {
                        ui.selectable_value(&mut self.meter, (beats, unit), format!("{beats}/{unit}"));
                    }
                    ui.add(egui::DragValue::new(&mut self.meter.0).range(1..=32))
                        .on_hover_text(tr(lang, "Beats in a measure"));
                    ui.label("/");
                    egui::ComboBox::from_id_salt("meter unit")
                        .width(40.0)
                        .selected_text(self.meter.1.to_string())
                        .show_ui(ui, |ui| {
                            for unit in [1, 2, 4, 8, 16, 32] {
                                ui.selectable_value(&mut self.meter.1, unit, unit.to_string());
                            }
                        });
                });
                ui.end_row();

                if self.mode == Mode::Scale {
                    ui.label(tr(lang, "Notes become"));
                    ui.horizontal(|ui| {
                        for (i, (label, _)) in RATIOS.iter().enumerate() {
                            ui.selectable_value(&mut self.ratio, i, *label);
                        }
                        ui.checkbox(&mut self.tempo, tr(lang, "Tempo marks follow"));
                    });
                    ui.end_row();
                }

                ui.label(tr(lang, "Part of the score"));
                ui.vertical(|ui| {
                    ui.radio_value(&mut self.whole, true, tr(lang, "The whole score"));
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.whole, false, tr(lang, "Measures"));
                        ui.add_enabled(!self.whole, egui::DragValue::new(&mut self.from).range(1..=9999));
                        ui.label(tr(lang, "to"));
                        ui.add_enabled(!self.whole, egui::DragValue::new(&mut self.to).range(1..=9999));
                    });
                });
                ui.end_row();

                ui.label(tr(lang, "Other signs inside"));
                egui::ComboBox::from_id_salt("meter inner")
                    .selected_text(tr(lang, inner_label(self.inner)))
                    .show_ui(ui, |ui| {
                        for key in ["ask", "single", "until-next"] {
                            ui.selectable_value(&mut self.inner, key, tr(lang, inner_label(key)));
                        }
                    });
                ui.end_row();

                if self.mode != Mode::Signature {
                    ui.label(tr(lang, "Music left over"));
                    egui::ComboBox::from_id_salt("meter remainder")
                        .selected_text(tr(lang, remainder_label(self.remainder)))
                        .show_ui(ui, |ui| {
                            for key in ["block", "pad", "short"] {
                                ui.selectable_value(&mut self.remainder, key, tr(lang, remainder_label(key)));
                            }
                        });
                    ui.end_row();
                }
            });
            ui.add_space(6.0);
            let ready = self.preview(ui, lang);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(ready, egui::Button::new(tr(lang, "Change"))).clicked() {
                    answer = Answer::Apply(self.args());
                }
                if ui.button(tr(lang, "Cancel")).clicked() {
                    answer = Answer::Cancel;
                }
            });
        });
        if matches!(answer, Answer::Open) && response.should_close() {
            answer = Answer::Cancel;
        }
        answer
    }

    /// What would come of it, or what stops it; true when it can go ahead.
    fn preview(&mut self, ui: &mut egui::Ui, lang: Lang) -> bool {
        let Some((_, plan)) = &self.seen else { return false };
        match plan {
            Err(error) => {
                ui.colored_label(ui.visuals().error_fg_color, format!("⚠ {error}"));
                false
            }
            Ok(plan) if plan.unchanged => {
                ui.label(tr(lang, "Nothing would change."));
                false
            }
            Ok(plan) => {
                let (before, after) = (plan.measures_before.to_string(), plan.measures_after.to_string());
                ui.strong(craft_i18n::fmt(
                    tr(lang, "Measures: {from} → {to}"),
                    &[("from", &before), ("to", &after)],
                ));
                for (on, text) in [
                    (plan.short_last, "The last measure is left short."),
                    (plan.padded, "Rests fill the last measure."),
                    (plan.restored, "The old time signature comes back after these measures."),
                ] {
                    if on {
                        ui.label(tr(lang, text));
                    }
                }
                if plan.removed_signs > 0 {
                    ui.label(fill(
                        lang,
                        "{n} other signs inside are removed.",
                        "n",
                        &plan.removed_signs.to_string(),
                    ));
                }
                if plan.tempo_marks > 0 {
                    ui.label(fill(
                        lang,
                        "{n} tempo marks change with the notes.",
                        "n",
                        &plan.tempo_marks.to_string(),
                    ));
                }
                if plan.mismatched > 0 {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!(
                            "⚠ {}",
                            fill(
                                lang,
                                "{n} measures do not fill the new time signature.",
                                "n",
                                &plan.mismatched.to_string()
                            )
                        ),
                    );
                    ui.checkbox(&mut self.confirm, tr(lang, "Change them anyway"));
                    return self.confirm;
                }
                true
            }
        }
    }
}

fn inner_label(key: &str) -> &'static str {
    match key {
        "single" => "Use the new one everywhere",
        "until-next" => "Stop at the next one",
        _ => "Ask me when there are some",
    }
}

fn remainder_label(key: &str) -> &'static str {
    match key {
        "pad" => "Fill the last measure with rests",
        "short" => "Leave the last measure short",
        _ => "Do not change when music is left over",
    }
}
