//! The top of the window: the file's name and the command search, the tabs, and the one row of
//! commands of the chosen tab.

use craft_keymap::CommandRef;
use eframe::egui;

use crate::window::Viewer;
use tintapartitura::settings::COMMANDS;
use tintapartitura::text::{I18N, tr};
use tintapartitura::{MUSIC_FONT, NoteName};

const MUSIC: &str = "music";
/// The commands found by the search that are listed at once.
const FOUND: usize = 9;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    File,
    Home,
    Notes,
    View,
    Help,
}

const TABS: [(Tab, &str); 5] = [
    (Tab::File, "File"),
    (Tab::Home, "Home"),
    (Tab::Notes, "Notes"),
    (Tab::View, "View"),
    (Tab::Help, "Help"),
];

/// What a button of the row shows: a sign of the music font, a word, or both.
struct Item(&'static str, Option<char>, Option<&'static str>);

/// The buttons of a tab; an item with no command is a divider.
fn items(tab: Tab) -> &'static [Item] {
    const DIVIDER: Item = Item("", None, None);
    match tab {
        Tab::File => &[
            Item("file.new", None, Some("New score…")),
            Item("file.open", None, Some("Open…")),
            DIVIDER,
            Item("file.save", None, Some("Save")),
            Item("file.save_as", None, Some("Save As…")),
            Item("file.save_template", None, Some("Save as template…")),
            Item("score.info", None, Some("Title and composer…")),
            Item("score.page", None, Some("Page setup…")),
            Item("score.transpose", None, Some("Transpose…")),
            Item("file.save_pdf", None, Some("Save as PDF…")),
            Item("file.save_part_pdf", None, Some("Save a part as PDF…")),
            Item("file.save_part_score", None, Some("Save a part as its own score…")),
            Item("score.page_turns", None, Some("Page turns…")),
            Item("file.save_all_parts", None, Some("Save all parts as PDF…")),
            Item("score.check", None, Some("Check before printing…")),
            Item("file.print", None, Some("Print…")),
            DIVIDER,
            Item("app.export_settings", None, Some("Export Settings…")),
            Item("app.import_settings", None, Some("Import Settings…")),
        ],
        Tab::Home => &[
            Item("edit.undo", None, Some("Undo")),
            Item("edit.redo", None, Some("Redo")),
            Item("edit.copy", None, Some("Copy")),
            Item("edit.paste", None, Some("Paste")),
            Item("note.repeat", None, Some("Repeat")),
            DIVIDER,
            Item("note.length_1", Some('\u{E1D2}'), None),
            Item("note.length_2", Some('\u{E1D3}'), None),
            Item("note.length_4", Some('\u{E1D5}'), None),
            Item("note.length_8", Some('\u{E1D7}'), None),
            Item("note.length_16", Some('\u{E1D9}'), None),
            Item("note.length_32", Some('\u{E1DB}'), None),
            DIVIDER,
            Item("note.dot", None, Some("Dot")),
            Item("note.rest", Some('\u{E4E5}'), Some("Rest")),
            Item("note.tie", None, Some("Tie")),
            Item("note.slur", None, Some("Slur")),
            DIVIDER,
            Item("note.flatten", Some('\u{E260}'), None),
            Item("note.sharpen", Some('\u{E262}'), None),
        ],
        Tab::Notes => &[
            Item("note.triplet", None, Some("Triplet")),
            Item("note.quintuplet", None, Some("Quintuplet")),
            Item("note.sextuplet", None, Some("Sextuplet")),
            Item("note.grace", None, Some("Grace note")),
            Item("note.second_voice", None, Some("Second voice")),
            Item("note.flip_stem", None, Some("Turn the stem")),
            Item("note.beam", None, Some("Beam")),
            Item("note.delete", None, Some("Delete note")),
            DIVIDER,
            Item("note.spread_chords", None, Some("Spread chords…")),
            Item("note.combine_parts", None, Some("Combine into chords…")),
            DIVIDER,
            Item("note.slur", None, Some("Slur")),
            Item("note.unslur", None, Some("Remove slur")),
            DIVIDER,
            Item("note.text", None, Some("Text")),
            Item("note.tempo", None, Some("Tempo")),
            Item("note.lyric", None, Some("Lyrics")),
            Item("note.lay_lyrics", None, Some("Lay out song words…")),
            Item("note.chord_symbol", None, Some("Chord symbol")),
            DIVIDER,
            Item("note.mark_staccato", None, Some("Staccato")),
            Item("note.mark_accent", None, Some("Accent")),
            Item("note.mark_tenuto", None, Some("Tenuto")),
            Item("note.mark_strong-accent", None, Some("Marcato")),
            Item("note.mark_fermata", None, Some("Fermata")),
            Item("note.mark_breath-mark", None, Some("Breath mark")),
            Item("note.mark_trill-mark", None, Some("Trill")),
            Item("note.mark_turn", None, Some("Turn")),
            Item("note.mark_inverted-turn", None, Some("Inverted turn")),
            Item("note.mark_mordent", None, Some("Mordent")),
            Item("note.mark_inverted-mordent", None, Some("Inverted mordent")),
            Item("note.mark_up-bow", None, Some("Up bow")),
            Item("note.mark_down-bow", None, Some("Down bow")),
            DIVIDER,
            Item("note.crescendo", None, Some("Crescendo")),
            Item("note.diminuendo", None, Some("Diminuendo")),
            Item("note.line_8va", None, Some("8va line")),
            Item("note.line_8vb", None, Some("8vb line")),
            Item("note.pedal_line", None, Some("Pedal line")),
            Item("measure.repeat_start", None, Some("Start repeat")),
            Item("measure.repeat_end", None, Some("End repeat")),
            Item("measure.ending_1", None, Some("First ending")),
            Item("measure.ending_2", None, Some("Second ending")),
            Item("measure.rehearsal", None, Some("Rehearsal mark")),
            Item("measure.letters_every_8", None, Some("Letters every 8 measures")),
            Item("measure.letters_at_double_bars", None, Some("Letters after double bars")),
            Item("measure.double_bar", None, Some("Double bar")),
            Item("measure.segno", None, Some("Segno")),
            Item("measure.coda", None, Some("Coda")),
            Item("measure.system_break", None, Some("New line")),
            Item("measure.page_break", None, Some("New page")),
            DIVIDER,
            Item("note.dynamic_pp", None, Some("pp")),
            Item("note.dynamic_p", None, Some("p")),
            Item("note.dynamic_mp", None, Some("mp")),
            Item("note.dynamic_mf", None, Some("mf")),
            Item("note.dynamic_f", None, Some("f")),
            Item("note.dynamic_ff", None, Some("ff")),
            DIVIDER,
            Item("measure.change_meter", None, Some("Change time signature…")),
            Item("measure.add", None, Some("Add measure")),
            Item("measure.insert", None, Some("Insert measure before")),
            Item("measure.delete", None, Some("Delete measure")),
            Item("measure.remove", None, Some("Remove last measure")),
        ],
        Tab::View => &[
            Item("view.zoom_out", None, Some("Zoom out")),
            Item("view.actual_size", None, Some("Actual Size")),
            Item("view.zoom_in", None, Some("Zoom in")),
            DIVIDER,
            Item("view.page", None, Some("Show pages")),
            Item("view.strip", None, Some("Show as one line")),
            Item("view.concert", None, Some("Concert pitch")),
            DIVIDER,
            Item("view.keys", None, Some("Note keys")),
            Item("view.parts", None, Some("Parts panel")),
            Item("view.properties", None, Some("Properties panel")),
        ],
        Tab::Help => &[
            Item("app.shortcuts", None, Some("Keyboard Shortcuts…")),
            Item("app.whats_new", None, Some("What’s new")),
            Item("app.check_updates", None, Some(tintapartitura::tinta_updates::CHECK)),
            Item("app.updates_at_start", None, Some(tintapartitura::tinta_updates::AT_START)),
            Item("app.share", None, Some("Share Tinta Office")),
            Item("app.feedback", None, Some("Send feedback…")),
            Item("app.error_reports", None, Some("Send error reports automatically")),
            Item("app.forget_reports", None, Some("Delete my reports from the server")),
        ],
    }
}

/// The command search while it is open.
#[derive(Default)]
pub struct Search {
    words: String,
    chosen: usize,
}

/// Makes the signs of the music font available to the buttons.
pub fn add_music_font(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let font = egui::FontData::from_static(MUSIC_FONT).tweak(egui::FontTweak {
        y_offset_factor: 0.0,
        ..Default::default()
    });
    fonts.font_data.insert(MUSIC.into(), font.into());
    fonts.families.insert(egui::FontFamily::Name(MUSIC.into()), vec![MUSIC.into()]);
    // The text fonts have no flats or sharps.
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts.families.entry(family).or_default().push(MUSIC.into());
    }
    ctx.set_fonts(fonts);
}

/// The English name of a command.
fn english(command: &str) -> &'static str {
    COMMANDS.iter().find(|c| c.0 == command).map_or("", |c| c.1)
}

impl Viewer {
    fn key_of(&self, command: &str) -> Option<String> {
        let binding = self.keymap.bindings(&CommandRef::new(command));
        binding.first().map(|b| b.trigger.chord.display(self.keymap.platform()))
    }

    /// Whether the command has anything to act on.
    fn available(&self, command: &str, note: Option<&NoteName>) -> bool {
        let open = self.document.as_ref();
        match command {
            "edit.undo" => open.is_some_and(|d| d.can_undo()),
            "edit.redo" => open.is_some_and(|d| d.can_redo()),
            "edit.copy" => note.is_some(),
            "edit.paste" => note.is_some() && self.clip.is_some(),
            "file.save" => open.is_some_and(|d| d.is_modified()),
            "score.info"
            | "score.page"
            | "score.transpose"
            | "file.save_as"
            | "file.save_pdf"
            | "file.save_part_pdf"
            | "file.save_part_score"
            | "score.page_turns"
            | "file.save_all_parts"
            | "score.check"
            | "note.spread_chords"
            | "note.combine_parts"
            | "file.save_template"
            | "measure.add"
            | "measure.remove" => open.is_some(),
            "app.error_reports" => crate::tinta_report::available(),
            "app.forget_reports" => !self.store.get().reports.install_id.is_empty(),
            "note.first" => open.is_some(),
            "file.print" => open.is_some() && self.sent.is_none(),
            "note.tie" | "note.lyric" | "note.lay_lyrics" | "note.slur" | "note.crescendo" | "note.diminuendo" | "note.line_8va"
            | "note.line_8vb" | "note.pedal_line" | "note.flip_stem" | "note.beam" | "note.delete" | "note.sharpen" | "note.flatten" => {
                note.is_some_and(|n| !n.rest)
            }
            "note.interval_2" | "note.interval_3" | "note.interval_4" | "note.interval_5" | "note.interval_6" | "note.interval_7"
            | "note.interval_8" => note.is_some_and(|n| !n.rest),
            "note.repeat" => note.is_some(),
            "measure.insert" | "measure.delete" => note.is_some(),
            // A rest can be held, but takes no other mark.
            "note.mark_fermata"
            | "measure.repeat_start"
            | "measure.repeat_end"
            | "measure.ending_1"
            | "measure.ending_2"
            | "measure.rehearsal"
            | "measure.letters_every_8"
            | "measure.letters_at_double_bars"
            | "measure.double_bar"
            | "measure.segno"
            | "measure.coda" => note.is_some(),
            // The first measure begins a line and a page as it is.
            "measure.system_break" | "measure.page_break" => note.is_some_and(|_| self.selected.is_some_and(|n| n.measure > 0)),
            _ if command.starts_with("note.mark_") => note.is_some_and(|n| !n.rest),
            _ if command.starts_with("note.") => note.is_some(),
            _ => true,
        }
    }

    /// The colour themes and the light or dark mode.
    fn theme_menu(&mut self, ui: &mut egui::Ui) {
        let general = self.store.get().general.clone();
        let mut picked = None;
        ui.menu_button(tr(self.lang, "Theme"), |ui| {
            for theme in &crate::theme::THEMES {
                let command = format!("view.theme.{}", theme.id);
                let chosen = crate::theme::named(&general.theme).id == theme.id;
                ui.horizontal(|ui| {
                    // The dot shows the colour; the name beside it says which it is.
                    let (dot, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                    let tones = if ui.visuals().dark_mode { &theme.dark } else { &theme.light };
                    ui.painter().circle_filled(dot.center(), 6.0, tones.accent);
                    if ui.radio(chosen, self.name_of_command(&command)).clicked() {
                        picked = Some(command.clone());
                    }
                });
            }
            ui.separator();
            for mode in ["system", "light", "dark"] {
                let command = format!("view.mode.{mode}");
                let chosen = general.mode == mode || (mode == "system" && general.mode.is_empty());
                if ui.radio(chosen, self.name_of_command(&command)).clicked() {
                    picked = Some(command);
                }
            }
        });
        if let Some(command) = picked {
            self.run(ui.ctx(), &command);
        }
    }

    /// The name of a command in the language of the window.
    pub fn name_of_command(&self, command: &str) -> String {
        tr(self.lang, english(command)).to_owned()
    }

    fn selected_note(&self) -> Option<NoteName> {
        self.selected.and_then(|n| self.document.as_ref()?.name_of(n))
    }

    pub fn header(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        ui.horizontal(|ui| {
            if let Some(document) = &self.document {
                let name = self.path.as_ref().and_then(|p| p.file_name());
                let name = name.map_or_else(|| document.title.clone(), |n| n.to_string_lossy().into_owned());
                ui.add(egui::Label::new(egui::RichText::new(name).strong()).truncate());
                if document.is_modified() {
                    ui.weak(tr(lang, "not saved"));
                }
            } else {
                ui.strong("Tinta Partitura");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut chosen = self.lang;
                egui::ComboBox::from_id_salt("language")
                    .selected_text(I18N.name(self.lang))
                    .show_ui(ui, |ui| {
                        for language in I18N.languages() {
                            ui.selectable_value(&mut chosen, language, I18N.name(language));
                        }
                    });
                if chosen != self.lang {
                    let code = I18N.code(chosen).to_owned();
                    self.store.update(|prefs| prefs.general.language = code);
                    self.apply_prefs(ui.ctx());
                }
                let general = self.store.get().general.clone();
                self.theme_menu(ui);
                let code = I18N.code(self.lang);
                let _ = crate::tinta_feedback::button(ui, &mut self.feedback, code);
                self.panel_toggle(ui, "view.properties", general.properties_panel, false);
                self.panel_toggle(ui, "view.parts", general.parts_panel, true);
                let label = tr(lang, "Find a command…");
                let key = self.key_of("app.search").unwrap_or_default();
                let width = ui.available_width().min(360.0) - 8.0;
                let search = egui::Button::new(format!("🔍  {label}    {key}"))
                    .corner_radius(14.0)
                    .min_size(egui::vec2(width.max(0.0), 28.0));
                if ui.add(search).clicked() {
                    self.run(ui.ctx(), "app.search");
                }
            });
        });
    }

    pub fn tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (tab, name) in TABS {
                if ui.selectable_label(self.tab == tab, tr(self.lang, name)).clicked() {
                    self.tab = tab;
                }
            }
        });
    }

    pub fn command_row(&mut self, ui: &mut egui::Ui) {
        let note = self.selected_note();
        let mut command = None;
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(44.0);
            for &Item(id, sign, word) in items(self.tab) {
                if id.is_empty() {
                    ui.separator();
                } else if self.command_button(ui, id, sign, word, note.as_ref()) {
                    command = Some(id);
                }
            }
        });
        if let Some(command) = command {
            self.run(ui.ctx(), command);
        }
    }

    /// A button of the row: it says its command and key to a pointer and to a screen reader.
    fn command_button(&self, ui: &mut egui::Ui, id: &str, sign: Option<char>, word: Option<&'static str>, note: Option<&NoteName>) -> bool {
        let general = &self.store.get().general;
        let shown = (id == "view.parts" && general.parts_panel) || (id == "view.properties" && general.properties_panel);
        let chosen = shown
            || (id == "view.concert" && self.document.as_ref().is_some_and(tintapartitura::Document::is_concert))
            || (id == "app.error_reports" && self.store.get().reports.consent == Some(true))
            || (id == "app.updates_at_start" && self.store.get().updates.at_start)
            || note.is_some_and(|n| match id {
                "note.dot" => n.length.is_some_and(|l| l.1 > 0),
                "note.triplet" => n.tuplet,
                _ => crate::window::length_of(id).is_some_and(|value| n.length.is_some_and(|l| l.0 == value)),
            });
        let enabled = self.available(id, note);
        let name = tr(self.lang, english(id));
        let tip = self.key_of(id).map_or_else(|| name.to_owned(), |key| format!("{name} ({key})"));
        // The button gives the colour, so the sign stays readable on a chosen one.
        let color = egui::Color32::PLACEHOLDER;
        let mut text = egui::text::LayoutJob::default();
        if let Some(sign) = sign {
            let format = egui::TextFormat {
                font_id: egui::FontId::new(22.0, egui::FontFamily::Name(MUSIC.into())),
                color,
                // The music font asks for four times its size; the row keeps the button's.
                line_height: Some(26.0),
                valign: egui::Align::Center,
                ..Default::default()
            };
            text.append(&sign.to_string(), 0.0, format);
        }
        if let Some(word) = word {
            let format = egui::TextFormat {
                font_id: egui::TextStyle::Button.resolve(ui.style()),
                color,
                valign: egui::Align::Center,
                ..Default::default()
            };
            text.append(tr(self.lang, word), if sign.is_some() { 4.0 } else { 0.0 }, format);
        }
        let button = egui::Button::selectable(chosen, text).min_size(egui::vec2(40.0, 40.0));
        let response = ui.add_enabled(enabled, button).on_hover_text(&tip).on_disabled_hover_text(&tip);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, chosen, &tip));
        response.clicked()
    }

    /// Every command by name, in the language of the window or in English.
    fn found(&self, words: &str) -> Vec<&'static str> {
        let words = words.trim().to_lowercase();
        COMMANDS
            .iter()
            .filter(|c| c.0 != "app.search")
            .filter(|c| tr(self.lang, c.1).to_lowercase().contains(&words) || c.1.to_lowercase().contains(&words))
            .map(|c| c.0)
            .take(FOUND)
            .collect()
    }

    pub fn search_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut search) = self.search.take() else { return };
        let lang = self.lang;
        let (up, down, enter) = ctx.input_mut(|input| {
            let mut key = |key| input.consume_key(egui::Modifiers::NONE, key);
            (key(egui::Key::ArrowUp), key(egui::Key::ArrowDown), key(egui::Key::Enter))
        });
        let mut command = None;
        let area = egui::Modal::default_area(egui::Id::unique("search")).anchor(egui::Align2::CENTER_TOP, [0.0, 80.0]);
        let response = egui::Modal::new(egui::Id::unique("search")).area(area).show(ctx, |ui| {
            ui.set_width(440.0);
            let edit = ui.add(
                egui::TextEdit::singleline(&mut search.words)
                    .hint_text(tr(lang, "Find a command…"))
                    .desired_width(f32::INFINITY),
            );
            edit.request_focus();
            if edit.changed() {
                search.chosen = 0;
            }
            let found = self.found(&search.words);
            search.chosen = if down {
                search.chosen + 1
            } else {
                search.chosen.saturating_sub(usize::from(up))
            };
            search.chosen = search.chosen.min(found.len().saturating_sub(1));
            for (i, id) in found.iter().enumerate() {
                let key = self.key_of(id).unwrap_or_default();
                let row = egui::Button::selectable(i == search.chosen, tr(lang, english(id)))
                    .right_text(key)
                    .min_size(egui::vec2(ui.available_width(), 26.0));
                if ui.add(row).clicked() || (enter && i == search.chosen) {
                    command = Some(*id);
                }
            }
            if found.is_empty() {
                ui.weak(tr(lang, "No command has that name."));
            }
        });
        if let Some(command) = command {
            let note = self.selected_note();
            if self.available(command, note.as_ref()) {
                self.run(ctx, command);
            } else {
                self.message = tr(lang, "That command has nothing to act on here.").to_owned();
            }
        } else if !response.should_close() {
            self.search = Some(search);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sign_the_window_writes_has_a_glyph() {
        let ctx = egui::Context::default();
        add_music_font(&ctx);
        let mut output = ctx.run_ui(Default::default(), |_| {});
        output.textures_delta.clear();
        let font = egui::FontId::proportional(14.0);
        for sign in "♭♯𝄫𝄪×−⚠⏶⏷".chars() {
            assert!(ctx.fonts_mut(|fonts| fonts.has_glyph(&font, sign)), "no glyph for {sign}");
        }
    }
}
