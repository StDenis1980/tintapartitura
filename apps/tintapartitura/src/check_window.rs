//! The check before printing: what it found, each line going to its place, and the instrument
//! ranges it goes by. The score itself is not changed.

use eframe::egui;

use crate::window::Viewer;
use tintapartitura::Issue;
use tintapartitura::text::tr;

/// The open window and what the last look found.
pub struct CheckWindow {
    issues: Vec<Issue>,
    /// The score the issues are for.
    revision: u64,
    stale: bool,
}

impl Viewer {
    pub(crate) fn show_check(&mut self) {
        self.check = self.document.as_ref().map(|_| CheckWindow {
            issues: Vec::new(),
            revision: 0,
            stale: true,
        });
    }

    pub(crate) fn check_window(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let (Some(check), Some(document)) = (&mut self.check, &self.document) else {
            self.check = None;
            return;
        };
        let mut ranges = self.store.get().ranges.clone();
        if check.stale || check.revision != document.revision() {
            check.issues = document.check(lang, &ranges);
            check.revision = document.revision();
            check.stale = false;
        }
        let (mut open, mut go, mut changed) = (true, None, false);
        egui::Window::new(tr(lang, "Check before printing"))
            .open(&mut open)
            .default_width(380.0)
            .default_pos([220.0, 180.0])
            .show(ctx, |ui| {
                if check.issues.is_empty() {
                    ui.label(tr(lang, "Nothing to correct was found"));
                }
                egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show_rows(
                    ui,
                    ui.spacing().interact_size.y,
                    check.issues.len(),
                    |ui, rows| {
                        for issue in check.issues.get(rows).unwrap_or_default() {
                            if ui.add(egui::Button::new(&issue.text).frame(false).truncate()).clicked() {
                                go = issue.note;
                            }
                        }
                    },
                );
                let instruments = document.ranged_instruments();
                if !instruments.is_empty() {
                    ui.separator();
                    egui::CollapsingHeader::new(tr(lang, "Ranges of the instruments")).show(ui, |ui| {
                        egui::Grid::new("ranges").num_columns(3).show(ui, |ui| {
                            ui.label("");
                            let low_label = ui.label(tr(lang, "Lowest"));
                            let high_label = ui.label(tr(lang, "Highest"));
                            ui.end_row();
                            for (id, name, usual) in instruments {
                                ui.label(name);
                                let mut own = ranges.get(id).cloned().unwrap_or_else(|| usual.clone());
                                let low = ui.add(egui::TextEdit::singleline(&mut own[0]).desired_width(56.0).char_limit(4));
                                let high = ui.add(egui::TextEdit::singleline(&mut own[1]).desired_width(56.0).char_limit(4));
                                if low.labelled_by(low_label.id).changed() | high.labelled_by(high_label.id).changed() {
                                    changed = true;
                                    if own == usual {
                                        ranges.remove(id);
                                    } else {
                                        ranges.insert(id.to_owned(), own);
                                    }
                                }
                                ui.end_row();
                            }
                        });
                    });
                }
            });
        if changed {
            check.stale = true;
            self.store.update(|prefs| prefs.ranges = ranges);
        }
        if !open {
            self.check = None;
        }
        if let Some(note) = go {
            self.reveal = true;
            self.select(Some(note));
        }
    }
}
