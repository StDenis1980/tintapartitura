//! What the program remembers, and the commands keys can be bound to.

use craft_i18n::Lang;
use craft_keymap::{Binding, CommandDef, Keymap, Overrides, Platform, Scope, Scopes};
use craft_settings::{Location, Settings, SettingsStore};
use serde::{Deserialize, Serialize};

use crate::text::{I18N, tr};

#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Prefs {
    pub general: General,
    /// Shortcuts the user changed; the rest keep their defaults.
    pub shortcuts: Overrides,
    /// The choice about automatic error reports.
    pub reports: ReportsPrefs,
    /// Instrument ranges the user changed for the check before printing: by instrument id, the
    /// lowest and highest written note ("C4").
    pub ranges: Ranges,
    pub updates: UpdatePrefs,
}

pub type Ranges = std::collections::BTreeMap<String, [String; 2]>;

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Default, Debug)]
#[serde(default)]
pub struct ReportsPrefs {
    /// `None` until the person answered the first-start question.
    pub consent: Option<bool>,
    /// The random id reports are filed under on the server, made when they are first allowed.
    /// Not tied to the person.
    pub install_id: String,
    /// An id whose reports the server should delete; cleared once the server confirmed.
    pub forget_pending: Option<String>,
}

impl ReportsPrefs {
    /// Asks for this installation's reports to be deleted; later ones go under a new id.
    pub fn forget(&mut self) {
        if !self.install_id.is_empty() {
            self.forget_pending = Some(std::mem::take(&mut self.install_id));
        }
    }
}

/// Whether the program looks for a new version when it starts.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(default)]
pub struct UpdatePrefs {
    pub at_start: bool,
    /// When a new version was last offered, in Unix seconds; 0 before the first time.
    pub last_offer: i64,
}

impl Default for UpdatePrefs {
    fn default() -> Self {
        Self {
            at_start: true,
            last_offer: 0,
        }
    }
}

impl UpdatePrefs {
    /// Whether a start at `now` looks for a new version: at most once a day after an offer. An
    /// offer in the future (the clock was set back) doesn't stop it.
    pub fn due(&self, now: i64) -> bool {
        const PAUSE: i64 = 24 * 60 * 60;
        self.at_start && !(0..PAUSE).contains(&now.saturating_sub(self.last_offer))
    }
}

/// A valid installation id: the lowercase 8-4-4-4-12 hex form.
pub fn id_ok(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(g, n)| g.len() == n && g.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct General {
    /// A language code, or empty for the system's language.
    pub language: String,
    pub zoom: f32,
    /// The colour theme, and "light", "dark" or empty for the system's choice.
    pub theme: String,
    pub mode: String,
    /// Whether the parts panel and the properties panel are shown.
    pub parts_panel: bool,
    pub properties_panel: bool,
    /// Whether the row of note keys under the score is shown.
    pub key_strip: bool,
    /// Whether the score is shown on one line instead of pages.
    pub strip: bool,
    /// The files last opened or saved, the latest first.
    pub recent: Vec<String>,
    /// The version whose list of changes was already shown.
    pub seen_news: String,
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: String::new(),
            zoom: 1.1,
            theme: "violet".into(),
            mode: String::new(),
            parts_panel: true,
            properties_panel: true,
            key_strip: true,
            strip: false,
            recent: Vec::new(),
            seen_news: String::new(),
        }
    }
}

impl General {
    /// Puts `path` at the head of the recent files.
    pub fn remember(&mut self, path: &std::path::Path) {
        let Some(path) = path.to_str() else { return };
        self.recent.retain(|other| other != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(10);
    }

    pub fn lang(&self) -> Lang {
        I18N.from_code(&self.language).unwrap_or_else(|| I18N.system_lang())
    }
}

impl Settings for Prefs {
    const APP_ID: &'static str = "tintapartitura";
    const SCHEMA_VERSION: u32 = 1;
}

pub fn open() -> (SettingsStore<Prefs>, Vec<String>) {
    let (store, report) = SettingsStore::open(Location::Auto);
    let mut problems: Vec<String> = report.warning.into_iter().collect();
    if let Some(damaged) = report.damaged {
        problems.push(format!(
            "The settings file could not be read, the defaults are used: {}",
            damaged.display()
        ));
    }
    (store, problems)
}

/// Keys that stay on this computer: the consent to error reports is asked on each one, and the
/// installation id is never shared between two.
const LOCAL_KEYS: &[&str] = &["reports"];

/// The settings as a file to restore them from, without the keys that stay here.
pub fn export(store: &SettingsStore<Prefs>) -> Result<String, String> {
    store.export_bundle(LOCAL_KEYS).map_err(|e| e.to_string())
}

/// Lays the settings file at `path` over the current ones and saves them.
pub fn import(store: &mut SettingsStore<Prefs>, path: &std::path::Path) -> Result<(), String> {
    if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > craft_settings::bundle::MAX_BUNDLE_BYTES as u64 {
        return Err("the file is too large".into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    store.import_bundle(&text, LOCAL_KEYS).map_err(|e| e.to_string())?;
    store.flush().map_err(|e| e.to_string())
}

/// Every command, with its English name and default key.
pub const COMMANDS: [(&str, &str, Option<&str>); 150] = [
    ("file.new", "New score…", Some("Cmd+N")),
    ("measure.change_meter", "Change time signature…", Some("Cmd+Alt+M")),
    ("file.open", "Open…", Some("Cmd+O")),
    ("file.save", "Save", Some("Cmd+S")),
    ("file.save_as", "Save As…", Some("Cmd+Shift+S")),
    ("score.transpose", "Transpose…", None),
    ("score.info", "Title and composer…", None),
    ("score.page", "Page setup…", None),
    ("file.save_pdf", "Save as PDF…", Some("Cmd+E")),
    ("file.save_part_pdf", "Save a part as PDF…", None),
    ("file.save_part_score", "Save a part as its own score…", None),
    ("score.page_turns", "Page turns…", None),
    ("file.save_all_parts", "Save all parts as PDF…", None),
    ("score.check", "Check before printing…", None),
    ("file.save_template", "Save as template…", None),
    ("file.print", "Print…", Some("Cmd+P")),
    ("edit.undo", "Undo", Some("Cmd+Z")),
    ("edit.redo", "Redo", Some("Cmd+Shift+Z")),
    ("edit.copy", "Copy", Some("Cmd+C")),
    ("edit.paste", "Paste", Some("Cmd+V")),
    ("note.first", "First note", Some("Home")),
    ("note.previous", "Previous note", Some("Left")),
    ("note.next", "Next note", Some("Right")),
    ("note.extend_previous", "Select back to the previous note", Some("Shift+Left")),
    ("note.extend_next", "Select on to the next note", Some("Shift+Right")),
    ("note.line_above", "Staff above", Some("PageUp")),
    ("note.line_below", "Staff below", Some("PageDown")),
    ("note.step_up", "Note up", Some("Up")),
    ("note.step_down", "Note down", Some("Down")),
    ("note.octave_up", "Octave up", Some("Cmd+Up")),
    ("note.octave_down", "Octave down", Some("Cmd+Down")),
    ("note.sharpen", "Half step up", Some("Alt+Up")),
    ("note.flatten", "Half step down", Some("Alt+Down")),
    ("note.write_c", "Write C", Some("C")),
    ("note.write_d", "Write D", Some("D")),
    ("note.write_e", "Write E", Some("E")),
    ("note.write_f", "Write F", Some("F")),
    ("note.write_g", "Write G", Some("G")),
    ("note.write_a", "Write A", Some("A")),
    ("note.write_b", "Write B", Some("B")),
    ("note.chord_c", "Add C to chord", Some("Shift+C")),
    ("note.chord_d", "Add D to chord", Some("Shift+D")),
    ("note.chord_e", "Add E to chord", Some("Shift+E")),
    ("note.chord_f", "Add F to chord", Some("Shift+F")),
    ("note.chord_g", "Add G to chord", Some("Shift+G")),
    ("note.chord_a", "Add A to chord", Some("Shift+A")),
    ("note.chord_b", "Add B to chord", Some("Shift+B")),
    ("note.tie", "Tie", Some("T")),
    ("note.repeat", "Repeat the selection", Some("R")),
    ("note.interval_2", "Add a second above", Some("Alt+2")),
    ("note.interval_3", "Add a third above", Some("Alt+3")),
    ("note.interval_4", "Add a fourth above", Some("Alt+4")),
    ("note.interval_5", "Add a fifth above", Some("Alt+5")),
    ("note.interval_6", "Add a sixth above", Some("Alt+6")),
    ("note.interval_7", "Add a seventh above", Some("Alt+7")),
    ("note.interval_8", "Add an octave above", Some("Alt+8")),
    ("note.text", "Text over the note", Some("X")),
    ("note.tempo", "Tempo mark", Some("M")),
    ("note.lyric", "Lyrics", Some("L")),
    ("note.lay_lyrics", "Lay out song words…", None),
    ("note.chord_symbol", "Chord symbol", Some("H")),
    ("note.slur", "Slur", Some("S")),
    ("note.unslur", "Remove slur", Some("Shift+S")),
    ("note.mark_staccato", "Staccato", Some("Alt+S")),
    ("note.mark_accent", "Accent", Some("Alt+A")),
    ("note.mark_tenuto", "Tenuto", Some("Alt+T")),
    ("note.mark_strong-accent", "Marcato", Some("Alt+M")),
    ("note.mark_fermata", "Fermata", Some("Alt+F")),
    ("note.mark_breath-mark", "Breath mark", None),
    ("note.mark_trill-mark", "Trill", None),
    ("note.mark_turn", "Turn", None),
    ("note.mark_inverted-turn", "Inverted turn", None),
    ("note.mark_mordent", "Mordent", None),
    ("note.mark_inverted-mordent", "Inverted mordent", None),
    ("note.mark_up-bow", "Up bow", None),
    ("note.mark_down-bow", "Down bow", None),
    ("measure.ending_1", "First ending", None),
    ("measure.ending_2", "Second ending", None),
    ("measure.rehearsal", "Rehearsal mark", None),
    ("measure.letters_every_8", "Rehearsal letters every 8 measures", None),
    ("measure.letters_at_double_bars", "Rehearsal letters after double bars", None),
    ("note.crescendo", "Crescendo", Some("Alt+Period")),
    ("note.diminuendo", "Diminuendo", Some("Alt+Comma")),
    ("note.line_8va", "8va line", None),
    ("note.line_8vb", "8vb line", None),
    ("note.pedal_line", "Pedal line", None),
    ("measure.double_bar", "Double bar line", None),
    ("measure.segno", "Segno", None),
    ("measure.coda", "Coda", None),
    ("measure.system_break", "Start a new line here", Some("Cmd+Enter")),
    ("measure.page_break", "Start a new page here", Some("Cmd+Shift+Enter")),
    ("measure.repeat_start", "Start repeat", None),
    ("measure.repeat_end", "End repeat", None),
    ("note.dynamic_pp", "Dynamic pp", None),
    ("note.dynamic_p", "Dynamic p", None),
    ("note.dynamic_mp", "Dynamic mp", None),
    ("note.dynamic_mf", "Dynamic mf", None),
    ("note.dynamic_f", "Dynamic f", None),
    ("note.dynamic_ff", "Dynamic ff", None),
    ("note.rest", "Write a rest", Some("0")),
    ("note.triplet", "Triplet", Some("Cmd+3")),
    ("note.quintuplet", "Quintuplet", Some("Cmd+5")),
    ("note.sextuplet", "Sextuplet", Some("Cmd+6")),
    ("note.grace", "Grace note", Some("Cmd+G")),
    ("note.second_voice", "Second voice", Some("Cmd+2")),
    ("note.flip_stem", "Turn the stem", Some("Alt+X")),
    ("note.beam", "Beam to the note before", Some("Alt+B")),
    ("note.spread_chords", "Spread chords over instruments…", None),
    ("note.combine_parts", "Combine instruments into chords…", None),
    ("note.length_1", "Whole note", Some("1")),
    ("note.length_2", "Half note", Some("2")),
    ("note.length_4", "Quarter note", Some("4")),
    ("note.length_8", "Eighth note", Some("8")),
    ("note.length_16", "16th note", Some("6")),
    ("note.length_32", "32nd note", Some("3")),
    ("note.dot", "Dot", Some(".")),
    ("note.delete", "Delete note", Some("Delete")),
    ("measure.add", "Add measure", Some("Cmd+B")),
    ("measure.insert", "Insert measure before", Some("Cmd+Alt+B")),
    ("measure.delete", "Delete measure", None),
    ("measure.remove", "Remove last measure", Some("Cmd+Shift+B")),
    ("view.zoom_in", "Zoom in", Some("Cmd+=")),
    ("view.zoom_out", "Zoom out", Some("Cmd+-")),
    ("view.actual_size", "Actual Size", Some("Cmd+0")),
    ("view.page", "Show pages", None),
    ("view.strip", "Show as one line", None),
    ("view.concert", "Concert pitch", None),
    ("view.keys", "Note keys", None),
    ("view.parts", "Parts panel", None),
    ("view.properties", "Properties panel", None),
    ("view.theme.violet", "Theme: Violet", None),
    ("view.theme.terracotta", "Theme: Terracotta", None),
    ("view.theme.sea", "Theme: Sea", None),
    ("view.theme.olive", "Theme: Olive", None),
    ("view.theme.azulejo", "Theme: Azulejo", None),
    ("view.theme.graphite", "Theme: Graphite", None),
    ("view.mode.system", "As the system", None),
    ("view.mode.light", "Light", None),
    ("view.mode.dark", "Dark", None),
    ("app.search", "Find a command…", Some("Cmd+K")),
    ("app.shortcuts", "Keyboard Shortcuts…", Some("Cmd+Alt+K")),
    ("app.export_settings", "Export Settings…", None),
    ("app.import_settings", "Import Settings…", None),
    ("app.whats_new", "What’s new", None),
    ("app.check_updates", crate::tinta_updates::CHECK, None),
    ("app.updates_at_start", crate::tinta_updates::AT_START, None),
    ("app.share", "Share Tinta Office", None),
    ("app.feedback", "Send feedback…", None),
    ("app.error_reports", "Send error reports automatically", None),
    ("app.forget_reports", "Delete my reports from the server", None),
];

/// The commands as the shortcut editor lists them, named in `lang`, with the user's changes.
pub fn keymap(lang: Lang, platform: Platform, overrides: Overrides) -> Keymap {
    let catalog = COMMANDS
        .iter()
        .map(|&(id, label, key)| {
            let command = CommandDef::new(id, tr(lang, label), Scope::app());
            // Both keys that delete, so that a change of keys frees or moves either.
            let second = (id == "note.delete").then_some("Backspace");
            [key, second]
                .into_iter()
                .flatten()
                .filter_map(|text| Binding::parse(text).ok())
                .fold(command, CommandDef::with_default)
        })
        .collect();
    Keymap::new(catalog, Scopes::new(), platform).with_overrides(overrides)
}

#[cfg(test)]
mod reports_tests {
    use super::*;

    /// Deleting the reports keeps the old id until the server confirmed, and drops it from use.
    #[test]
    fn forget_moves_the_id_to_the_pending_deletion() {
        let id = "0f8fad5b-d9cb-469f-a165-70867728950e";
        let mut reports = ReportsPrefs {
            consent: Some(true),
            install_id: id.into(),
            forget_pending: None,
        };
        reports.forget();
        assert_eq!(reports.forget_pending.as_deref(), Some(id));
        assert!(reports.install_id.is_empty());
        reports.forget();
        assert_eq!(reports.forget_pending.as_deref(), Some(id), "nothing to forget keeps the request");
    }
}

#[cfg(test)]
mod shortcut_tests {
    use super::*;
    use craft_keymap::CommandRef;

    /// Two commands on one key: one of them could never be reached from the keyboard.
    #[test]
    fn no_two_commands_start_with_the_same_key() {
        let keymap = keymap(Lang::EN, Platform::Windows, Default::default());
        for (i, (id, _, key)) in COMMANDS.iter().enumerate() {
            let Some(chord) = keymap.bindings(&CommandRef::new(*id)).first().map(|b| b.trigger.chord) else {
                assert!(key.is_none(), "{id}: its key is not read");
                continue;
            };
            let other = COMMANDS
                .iter()
                .skip(i + 1)
                .find(|c| keymap.bindings(&CommandRef::new(c.0)).iter().any(|b| b.trigger.chord == chord));
            assert!(other.is_none(), "{id} and {} share a key", other.map_or("", |c| c.0));
        }
    }
}
