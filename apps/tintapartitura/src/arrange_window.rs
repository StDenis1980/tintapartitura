//! Choosing the instruments the chords of a passage are spread over, or gathered from.

use craft_notation::NoteRef;
use tintapartitura::text::{fill, tr};

use crate::window::Viewer;

pub(crate) struct ArrangeWindow {
    /// Gathering parts into chords, rather than spreading them.
    gather: bool,
    /// The part and measures that were selected when it opened.
    part: usize,
    first: usize,
    last: usize,
    /// The parts with one staff: index, name and whether it is chosen.
    parts: Vec<(usize, String, bool)>,
}

impl Viewer {
    pub(crate) fn show_arrange(&mut self, gather: bool) {
        let (Some(document), Some(NoteRef { part, .. }), Some((first, last))) = (&self.document, self.selected, self.passage()) else {
            self.message = tr(self.lang, "Select the passage first.").to_owned();
            return;
        };
        let parts: Vec<(usize, String, bool)> = document
            .score()
            .parts
            .iter()
            .enumerate()
            .filter(|(_, p)| p.staves == 1)
            // To start with, the selected part and those below it.
            .map(|(index, p)| (index, p.name.clone(), index >= part))
            .collect();
        self.arrange = Some(ArrangeWindow {
            gather,
            part,
            first,
            last,
            parts,
        });
    }

    pub(crate) fn arrange_window(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let (Some(window), Some(document)) = (&mut self.arrange, &self.document) else {
            return;
        };
        let (mut done, mut cancel) = (false, false);
        let response = egui::Modal::new(egui::Id::unique("arrange parts")).show(ctx, |ui| {
            ui.set_width(360.0);
            let name = document.parts().get(window.part).cloned().unwrap_or_default();
            let number = |measure: usize| document.measures(window.part).get(measure).map(|m| m.0.clone()).unwrap_or_default();
            let measures = format!("{}–{}", number(window.first), number(window.last));
            if window.gather {
                ui.heading(tr(lang, "Combine instruments into chords"));
                ui.label(fill(lang, "The chords are written for {name}.", "name", &name));
            } else {
                ui.heading(tr(lang, "Spread chords over instruments"));
                ui.label(fill(lang, "The chords are read from {name}, the top note first.", "name", &name));
            }
            ui.label(fill(lang, "Measures {measures}", "measures", &measures));
            ui.label(tr(lang, "What these instruments have there is replaced."));
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for (_, name, chosen) in &mut window.parts {
                    ui.checkbox(chosen, name.as_str());
                }
            });
            ui.horizontal(|ui| {
                let ready = window.parts.iter().any(|p| p.2);
                done = ui.add_enabled(ready, egui::Button::new(tr(lang, "Apply"))).clicked();
                cancel = ui.button(tr(lang, "Cancel")).clicked();
            });
        });
        if done {
            let Some(window) = self.arrange.take() else { return };
            let chosen: Vec<usize> = window.parts.iter().filter(|p| p.2).map(|p| p.0).collect();
            let result = self.document.as_mut().map(|d| {
                if window.gather {
                    d.combine_parts(&chosen, window.part, window.first, window.last)
                } else {
                    d.spread_chords(window.part, &chosen, window.first, window.last)
                }
            });
            self.edited(result);
        } else if cancel || response.should_close() {
            self.arrange = None;
        }
    }
}
