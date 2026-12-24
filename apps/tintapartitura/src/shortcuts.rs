//! The window where the user changes keys. The keymap itself is the suite's `craft-keymap`.

use craft_i18n::Lang;
use craft_keymap::{Binding, Chord, CommandRef, EditSession, Key, Keymap, Mods, Policy, Trigger};
use eframe::egui;
use tintapartitura::settings::COMMANDS;
use tintapartitura::text::tr;

#[derive(Default)]
pub struct ShortcutEditor {
    /// The command waiting for its new key.
    recording: Option<&'static str>,
}

impl ShortcutEditor {
    /// Draws the window for one frame: whether it stays open, and whether a key changed.
    pub fn show(&mut self, ctx: &egui::Context, keymap: &mut Keymap, lang: Lang) -> (bool, bool) {
        let mut changed = self.record(ctx, keymap);
        let mut close = false;
        let platform = keymap.platform();
        let response = egui::Modal::new(egui::Id::unique("shortcuts")).show(ctx, |ui| {
            ui.heading(tr(lang, "Keyboard Shortcuts"));
            // More commands than any screen shows at once; the buttons under them stay.
            let height = (ui.ctx().content_rect().height() - 160.0).max(120.0);
            egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                egui::Grid::new("keys").num_columns(4).striped(true).show(ui, |ui| {
                    for (id, label, _) in COMMANDS {
                        let command = CommandRef::new(id);
                        let keys: Vec<String> = keymap
                            .bindings(&command)
                            .iter()
                            .map(|b| b.trigger.chord.display(platform))
                            .collect();
                        ui.label(tr(lang, label));
                        if self.recording == Some(id) {
                            ui.label(tr(lang, "Press the keys, or Esc"));
                        } else {
                            ui.label(keys.join(", "));
                        }
                        if ui.button(tr(lang, "Change")).clicked() {
                            self.recording = Some(id);
                        }
                        if ui.button(tr(lang, "Remove")).clicked() {
                            changed |= EditSession::begin(keymap).clear(keymap, &command);
                        }
                        ui.end_row();
                    }
                });
            });
            ui.horizontal(|ui| {
                if ui.button(tr(lang, "Restore Defaults")).clicked() {
                    EditSession::begin(keymap).reset_all(keymap);
                    changed = true;
                }
                close = ui.button(tr(lang, "Close")).clicked();
            });
        });
        // Esc ends a recording first, and closes the window only when none is running.
        let dismissed = self.recording.is_none() && response.should_close();
        (!(close || dismissed), changed)
    }

    /// Takes the next key press for the command being recorded.
    fn record(&mut self, ctx: &egui::Context, keymap: &mut Keymap) -> bool {
        let Some(id) = self.recording else { return false };
        let platform = keymap.platform();
        let pressed = ctx.input_mut(|input| {
            let at = input
                .events
                .iter()
                .position(|event| matches!(event, egui::Event::Key { pressed: true, .. }))?;
            match input.events.remove(at) {
                egui::Event::Key { key, modifiers, .. } => Some((key, modifiers)),
                _ => None,
            }
        });
        let Some((key, modifiers)) = pressed else { return false };
        if key == egui::Key::Escape {
            self.recording = None;
            return false;
        }
        let Some(key) = Key::from_egui(key) else { return false };
        self.recording = None;
        let command = CommandRef::new(id);
        let chord = Chord {
            mods: Mods::from_egui(&modifiers, platform),
            key,
        };
        let mut session = EditSession::begin(keymap);
        let before = keymap.bindings(&command);
        session.clear(keymap, &command);
        // A key another command holds moves to this one.
        if session
            .assign(keymap, &command, Binding::new(Trigger::single(chord)), Policy::Steal)
            .is_err()
        {
            session.cancel(keymap);
            return false;
        }
        before != keymap.bindings(&command)
    }
}
