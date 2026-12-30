//! Typing lyrics and chord symbols: a field over the score that writes what it holds under or
//! over the selected note.

use craft_notation::NoteRef;
use eframe::egui;

use crate::window::Viewer;
use tintapartitura::text::tr;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Lyric,
    Chord,
    Text,
    Tempo,
    /// The boxed letter over a measure.
    Rehearsal,
}

/// The field while it is open.
pub struct Words {
    kind: Kind,
    note: NoteRef,
    text: String,
    /// The field has yet to take the keyboard.
    fresh: bool,
}

/// What a key asks of the open field.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Then {
    Stay,
    Next,
    Close,
}

fn field_id() -> egui::Id {
    egui::Id::unique("words field")
}

impl Viewer {
    /// Opens the field on the selected note, holding what stands there.
    pub fn type_words(&mut self, ctx: &egui::Context, kind: Kind) {
        let (Some(document), Some(note)) = (&self.document, self.selected) else {
            return;
        };
        let text = match kind {
            Kind::Lyric if document.name_of(note).is_some_and(|n| n.rest) => return,
            Kind::Lyric => document.lyric_of(note),
            Kind::Chord => document.chord_symbol_of(note),
            Kind::Text => document.text_above(note),
            Kind::Tempo => document.tempo(note),
            Kind::Rehearsal => Some(document.rehearsal(note.measure))
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| document.next_rehearsal(note.measure)),
        };
        // The key that opened the field is not the first letter in it.
        ctx.input_mut(|input| input.events.retain(|e| !matches!(e, egui::Event::Text(_))));
        self.words = Some(Words {
            kind,
            note,
            text,
            fresh: true,
        });
    }

    /// Writes the field's text to the score; `false` if it was refused.
    fn set_words(&mut self) -> bool {
        let (Some(words), Some(document)) = (&self.words, &mut self.document) else {
            return false;
        };
        let result = match words.kind {
            Kind::Lyric if words.text == document.lyric_of(words.note) => return true,
            Kind::Chord if words.text == document.chord_symbol_of(words.note) => return true,
            Kind::Text if words.text == document.text_above(words.note) => return true,
            Kind::Tempo if words.text == document.tempo(words.note) => return true,
            Kind::Rehearsal if words.text == document.rehearsal(words.note.measure) => return true,
            Kind::Rehearsal => document.set_rehearsal(words.note.measure, &words.text),
            Kind::Text => document.set_text_above(words.note, &words.text),
            Kind::Tempo => document.set_tempo(words.note, &words.text),
            Kind::Lyric => document.set_lyric(words.note, &words.text),
            Kind::Chord => document.set_chord_symbol(words.note, &words.text),
        };
        self.edited(Some(result))
    }

    /// The field, in place of the line that says what typing will do.
    pub fn words_line(&mut self, ui: &mut egui::Ui) {
        // Another note was chosen: the field was for the one before.
        if self.words.as_ref().is_some_and(|w| Some(w.note) != self.selected) {
            self.words = None;
        }
        let Some(kind) = self.words.as_ref().map(|w| w.kind) else { return };
        // Space moves on, as between words; a hyphen moves on inside a word.
        let then = ui.input_mut(|input| {
            let mut then = Then::Stay;
            if input.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                self.words = None;
            }
            if input.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
                then = Then::Close;
            }
            // Words and tempo marks have spaces in them.
            let one_word = matches!(kind, Kind::Lyric | Kind::Chord);
            if one_word && input.consume_key(egui::Modifiers::NONE, egui::Key::Space) {
                then = Then::Next;
            }
            let hyphen = kind == Kind::Lyric && input.events.iter().any(|e| matches!(e, egui::Event::Text(t) if t == "-"));
            if hyphen {
                if let Some(words) = &mut self.words {
                    words.text.push('-');
                }
                then = Then::Next;
            }
            input
                .events
                .retain(|e| !matches!(e, egui::Event::Text(t) if (one_word && t == " ") || (hyphen && t == "-")));
            then
        });
        let Some(words) = &mut self.words else { return };
        let (label, hint) = match words.kind {
            Kind::Lyric => ("Lyrics", "Space: next note, hyphen: next syllable, Enter: done, Esc: cancel"),
            Kind::Chord => (
                "Chord symbol",
                "For example F#m7 or Bb/D. Space: next note, Enter: done, Esc: cancel",
            ),
            Kind::Text => ("Text over the note", "For example dolce or cresc. Enter: done, Esc: cancel"),
            Kind::Tempo => ("Tempo mark", "For example Allegro 120, or just 96. Enter: done, Esc: cancel"),
            Kind::Rehearsal => ("Rehearsal mark", "A letter or a number. Enter: done, Esc: cancel"),
        };
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(egui::RichText::new(tr(self.lang, label)).strong());
            let field = ui
                .add(egui::TextEdit::singleline(&mut words.text).id(field_id()).desired_width(160.0))
                .labelled_by(label.id);
            if std::mem::take(&mut words.fresh) || then == Then::Stay {
                field.request_focus();
            }
            ui.label(egui::RichText::new(tr(self.lang, hint)).weak());
        });
        if then == Then::Stay || !self.set_words() {
            return;
        }
        let next = self.words.as_ref().and_then(|w| {
            let document = self.document.as_ref()?;
            let mut note = document.next_written(w.note)?;
            while w.kind == Kind::Lyric && document.name_of(note)?.rest {
                note = document.next_written(note)?;
            }
            Some(note)
        });
        // With no note to go on to, the field stays: what is typed next is not lost or taken as notes.
        if then == Then::Next && next.is_none() {
            // The field stays, with the cursor after a hyphen that was just put at its end.
            if let Some(words) = &mut self.words {
                words.fresh = true;
                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), field_id()) {
                    let end = egui::text::CCursor::new(words.text.chars().count());
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
                    state.store(ui.ctx(), field_id());
                }
            }
            return;
        }
        let kind = self.words.take().map(|w| w.kind);
        if then == Then::Next
            && let (Some(next), Some(kind)) = (next, kind)
        {
            self.reveal = true;
            self.select(Some(next));
            self.type_words(ui.ctx(), kind);
        }
    }
}
