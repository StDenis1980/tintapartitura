//! What's new: the changes of this test version, shown once after an update and from the Help
//! tab. It does not stop the work: the score stays usable beside it.

use eframe::egui;

use crate::window::Viewer;
use tintapartitura::text::tr;

/// The version this list describes; a later one is shown by itself once again.
pub const RELEASE: &str = "test31";

/// Each change: a short title and a sentence.
const NEWS: &[(&str, &str)] = &[
    (
        "Stems and beams",
        "Alt+X turns a stem; Alt+B joins a beam to the note before, or parts it.",
    ),
    (
        "Press R to repeat",
        "The note, chord or selection is written once more, right after itself.",
    ),
    (
        "Double-click to write",
        "Click twice on a staff, over or under a rest or a note, to put a note at that height.",
    ),
    ("Chords by interval", "Alt with a number from 2 to 8 adds the note that far above."),
    (
        "Turns and mordents",
        "Put them on a note from its properties; marks on one note no longer run into each other.",
    ),
    (
        "Select several notes",
        "Shift with the arrow keys selects a run of notes, to copy, paste, delete or change together.",
    ),
    ("Drag a note", "Pull a note head up or down with the mouse to change its pitch."),
    ("All parts as PDF", "Save every instrument’s part as its own file in one step."),
    (
        "Check before printing",
        "Finds notes outside an instrument’s range and measures that are not filled.",
    ),
    ("Your own templates", "Save a score as a template and begin new ones from it."),
    (
        "Arranging help",
        "Rehearsal letters are placed for you; chords can be spread over instruments or gathered from them.",
    ),
];

impl Viewer {
    /// Opens the list by itself the first time this version starts, after the question about
    /// error reports, and draws it while it is open.
    pub(crate) fn whats_new(&mut self, ctx: &egui::Context) {
        let prefs = self.store.get();
        let asking = crate::tinta_report::available() && prefs.reports.consent.is_none();
        if !asking && prefs.general.seen_news != RELEASE {
            self.store.update(|prefs| RELEASE.clone_into(&mut prefs.general.seen_news));
            self.news = true;
        }
        if !self.news {
            return;
        }
        let lang = self.lang;
        let (mut open, mut close) = (true, ctx.input(|i| i.key_pressed(egui::Key::Escape)));
        egui::Window::new(tr(lang, "What’s new"))
            .open(&mut open)
            .collapsible(false)
            .default_width(420.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (title, text) in NEWS {
                        ui.strong(tr(lang, title));
                        ui.label(tr(lang, text));
                        ui.add_space(8.0);
                    }
                });
                close |= ui.button(tr(lang, "Close")).clicked();
            });
        self.news = open && !close;
    }
}
