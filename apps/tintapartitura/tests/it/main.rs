use craft_notation::NoteRef;
use tintapartitura::{Document, Fonts};

const SCORE: &str = r#"<score-partwise><part-list><score-part id="P1"><part-name>Flute</part-name></score-part></part-list>
<part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes>
<note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>"#;

#[test]
fn a_score_is_drawn_and_written_to_pdf() {
    let fonts = Fonts::load().unwrap();
    let document = Document::from_bytes(SCORE.into(), "test".into()).unwrap();
    let small = document.draw(0, 1.0, &fonts).unwrap();
    let large = document.draw(0, 2.0, &fonts).unwrap();
    assert!(large.width > small.width);
    assert!(small.rgba.as_chunks::<4>().0.iter().any(|p| p[0] < 128), "the page is blank");
    assert!(document.pdf(&fonts, None).unwrap().starts_with(b"%PDF"));
}

#[test]
fn every_command_gets_its_default_key() {
    use craft_keymap::{CommandRef, Platform};
    let keymap = tintapartitura::settings::keymap(craft_i18n::Lang::EN, Platform::Windows, Default::default());
    for (id, _, key) in tintapartitura::settings::COMMANDS {
        assert_eq!(keymap.bindings(&CommandRef::new(id)).is_empty(), key.is_none(), "{id}");
    }
}

#[test]
fn a_clicked_note_is_changed_redrawn_and_saved() {
    let mut document = Document::from_bytes(SCORE.into(), "test".into()).unwrap();
    let note = document.neighbour(None, true).unwrap();
    let (page, x, y) = document.place_of(note).unwrap();
    assert_eq!(document.note_at(page, x, y), Some(note));
    assert_eq!(document.note_at(page, x, y + 100.0), None);

    document.change_pitch(note, craft_notation::PitchChange::Step(1)).unwrap();
    assert!(document.place_of(note).unwrap().2 < y, "a higher note is drawn higher");
    assert!(document.is_modified());

    let path = std::env::temp_dir().join(format!("tintapartitura-test-{}.musicxml", std::process::id()));
    document.save(&path).unwrap();
    let mut saved = Document::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(saved.name_of(note).unwrap().pitch, "D5");
    assert!(!document.is_modified() && !saved.undo().unwrap());
}

#[test]
fn the_opened_file_is_kept_as_a_backup_however_often_it_is_saved_over() {
    let path = std::env::temp_dir().join(format!("tintapartitura-backup-{}.musicxml", std::process::id()));
    let backup = std::path::PathBuf::from(format!("{}.bak", path.display()));
    std::fs::write(&path, SCORE).unwrap();
    let mut document = Document::open(&path).unwrap();
    let note = document.neighbour(None, true).unwrap();
    for _ in 0..2 {
        document.change_pitch(note, craft_notation::PitchChange::Step(1)).unwrap();
        document.save(&path).unwrap();
    }
    let kept = std::fs::read_to_string(&backup).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_file(&backup).unwrap();
    assert_eq!(kept, SCORE);
}

#[test]
fn notes_are_written_lengthened_and_deleted() {
    use craft_notation::{NoteValue, Step};
    let mut document = Document::from_bytes(SCORE.into(), "test".into()).unwrap();
    let first = document.neighbour(None, true).unwrap();
    document.set_length(first, NoteValue::Quarter, 0).unwrap();
    let rest = document.neighbour(Some(first), true).unwrap();
    assert!(
        document.name_of(rest).unwrap().rest && document.place_of(rest).is_some(),
        "rests can be selected"
    );
    document.write(rest, Step::E, Some((NoteValue::Eighth, 0))).unwrap();
    let written = document.name_of(rest).unwrap();
    assert_eq!((written.pitch.as_str(), written.length), ("E5", Some((NoteValue::Eighth, 0))));
    document.delete(rest).unwrap();
    assert!(document.name_of(rest).unwrap().rest);
}

#[test]
fn a_new_score_is_written_and_typing_stays_on_its_staff() {
    use craft_notation::{INSTRUMENTS, NewScore, NoteValue, Step};
    let piano = &INSTRUMENTS[0];
    let xml = craft_notation::new_score(&NewScore {
        title: "Waltz",
        composer: "",
        parts: vec![(piano, piano.name.into())],
        fifths: 0,
        beats: 3,
        beat_type: 4,
        measures: 2,
    })
    .unwrap();
    let mut document = Document::new_score(xml).unwrap();
    assert!(document.is_modified(), "a score no file holds is not saved");
    let top = document.neighbour(None, true).unwrap();
    document.write(top, Step::G, Some((NoteValue::Quarter, 0))).unwrap();
    let mut note = top;
    for _ in 0..3 {
        note = document.next_written(note).unwrap();
    }
    assert_eq!(note.measure, 1, "two rests, then the next measure of the same staff");
    assert!(document.next_written(note).is_none());
    document.append_measure().unwrap();
    assert_eq!(document.next_written(note).unwrap().measure, 2);
}

#[test]
fn writing_over_a_tied_note_goes_on_after_the_tie() {
    let tied = SCORE.replace(
        "<note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note>",
        "<note><pitch><step>C</step><octave>5</octave></pitch><duration>1</duration><tie type=\"start\"/><type>quarter</type></note>\
         <note><pitch><step>C</step><octave>5</octave></pitch><duration>1</duration><tie type=\"stop\"/><type>quarter</type></note>\
         <note><rest/><duration>2</duration><type>half</type></note>",
    );
    let document = Document::from_bytes(tied.into(), "test".into()).unwrap();
    let first = document.neighbour(None, true).unwrap();
    assert!(document.name_of(document.next_written(first).unwrap()).unwrap().rest);
}

#[test]
fn writing_goes_on_after_the_whole_chord() {
    let mut document = Document::from_bytes(SCORE.into(), "test".into()).unwrap();
    let first = document.neighbour(None, true).unwrap();
    let added = document.add_to_chord(first, craft_notation::Step::E).unwrap();
    assert!(document.next_written(first).is_none() && document.next_written(added).is_none());
    // A tie has a rest or the same note to go to; here there is neither yet.
    assert!(document.tie(first).is_err());
    document.append_measure().unwrap();
    let to = document.tie(first).unwrap();
    assert_eq!(to.measure, 1);
}

#[test]
fn one_line_holds_the_same_notes_as_the_pages() {
    let text = craft_notation::new_score(&craft_notation::NewScore {
        title: "T",
        composer: "",
        parts: vec![(&craft_notation::INSTRUMENTS[0], "Piano".into())],
        fifths: 0,
        beats: 4,
        beat_type: 4,
        measures: 80,
    })
    .unwrap();
    let mut document = tintapartitura::Document::from_bytes(text.into_bytes(), "T".into()).unwrap();
    let last = document.first_in(0, 79).unwrap();
    document.set_strip(true).unwrap();
    assert!(document.page_count() > 1, "a long line is drawn in pieces");
    let (piece, x, y) = document.place_of(last).unwrap();
    assert!(x <= document.page_size().0);
    assert_eq!(document.note_at(piece, x, y), Some(last));
    document
        .add_instrument(&craft_notation::INSTRUMENTS[2], craft_i18n::Lang::EN)
        .unwrap();
    assert!(document.is_strip(), "an edit keeps the view");
    assert_eq!(document.parts().len(), 2);
}

#[test]
fn the_keys_move_from_staff_to_staff() {
    let two = SCORE
        .replace(
            "</part-list>",
            r#"<score-part id="P2"><part-name>Oboe</part-name></score-part></part-list>"#,
        )
        .replace("</score-partwise>", "");
    let second = SCORE[SCORE.find("<part id").unwrap()..].replace("P1", "P2");
    let document = Document::from_bytes(format!("{two}{second}").into(), "test".into()).unwrap();
    let top = document.neighbour(None, true).unwrap();
    let below = document.line_neighbour(top, false).unwrap();
    assert_eq!((below.part, document.line_neighbour(below, true)), (1, Some(top)));
}

#[test]
fn a_song_takes_its_words_and_chord_symbols() {
    let xml = craft_notation::new_score(&craft_notation::NewScore {
        title: "Song",
        composer: "",
        parts: craft_notation::INSTRUMENTS
            .first()
            .map(|i| (i, "Voice".to_owned()))
            .into_iter()
            .collect(),
        fifths: 0,
        beats: 4,
        beat_type: 4,
        measures: 1,
    })
    .unwrap();
    let mut document = Document::new_score(xml).unwrap();
    let first = craft_notation::NoteRef {
        part: 0,
        measure: 0,
        note: 0,
    };
    document.write(first, craft_notation::Step::C, None).unwrap();
    document.set_lyric(first, "Ве-").unwrap();
    document.set_chord_symbol(first, "Am7/G").unwrap();
    // What the fields hold when they are opened again is what was typed.
    assert_eq!(document.lyric_of(first), "Ве-");
    assert_eq!(document.chord_symbol_of(first), "Am7/G");
    assert!(document.set_chord_symbol(first, "hello").is_err());
    document.set_lyric(first, "").unwrap();
    assert_eq!(document.lyric_of(first), "");
}

#[test]
fn the_one_line_view_is_drawn_again_after_an_edit() {
    let xml = craft_notation::new_score(&craft_notation::NewScore {
        title: "Line",
        composer: "",
        parts: craft_notation::INSTRUMENTS
            .first()
            .map(|i| (i, "Voice".to_owned()))
            .into_iter()
            .collect(),
        fifths: 0,
        beats: 4,
        beat_type: 4,
        measures: 1,
    })
    .unwrap();
    let fonts = Fonts::load().unwrap();
    let mut document = Document::new_score(xml).unwrap();
    document.set_strip(true).unwrap();
    let before = document.draw(0, 1.0, &fonts).unwrap().rgba;
    let first = craft_notation::NoteRef {
        part: 0,
        measure: 0,
        note: 0,
    };
    document.write(first, craft_notation::Step::C, None).unwrap();
    assert_ne!(document.draw(0, 1.0, &fonts).unwrap().rgba, before);
}

#[test]
fn writing_goes_on_into_a_new_measure_at_the_end() {
    let xml = craft_notation::new_score(&craft_notation::NewScore {
        title: "End",
        composer: "",
        parts: craft_notation::INSTRUMENTS
            .first()
            .map(|i| (i, "Voice".to_owned()))
            .into_iter()
            .collect(),
        fifths: 0,
        beats: 4,
        beat_type: 4,
        measures: 1,
    })
    .unwrap();
    let mut document = Document::new_score(xml).unwrap();
    let first = craft_notation::NoteRef {
        part: 0,
        measure: 0,
        note: 0,
    };
    document
        .write(first, craft_notation::Step::C, Some((craft_notation::NoteValue::Whole, 0)))
        .unwrap();
    let next = document.move_on(first).unwrap().unwrap();
    assert!(next.measure > first.measure);
}

#[test]
fn changed_keys_come_back_from_exported_settings() {
    use craft_keymap::{Binding, CommandRef, EditSession, Platform, Policy};
    use craft_settings::{Location, SettingsStore};
    use tintapartitura::settings::{self, Prefs};

    let dir = std::env::temp_dir().join(format!("tintapartitura-settings-{}", std::process::id()));
    let (mut changed, _) = SettingsStore::<Prefs>::open(Location::Dir(dir.join("one")));
    let mut keymap = settings::keymap(craft_i18n::Lang::EN, Platform::Windows, Default::default());
    let (tie, delete) = (CommandRef::new("note.tie"), CommandRef::new("note.delete"));
    assert_eq!(keymap.bindings(&delete).len(), 2, "Delete and Backspace");
    let backspace = Binding::parse("Backspace").unwrap();
    let mut session = EditSession::begin(&keymap);
    session.assign(&mut keymap, &tie, backspace.clone(), Policy::Steal).unwrap();
    changed.update(|prefs| prefs.shortcuts = keymap.overrides().clone());

    let file = dir.join("exported.json");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&file, changed.export_bundle(&[]).unwrap()).unwrap();
    let (mut fresh, _) = SettingsStore::<Prefs>::open(Location::Dir(dir.join("two")));
    settings::import(&mut fresh, &file).unwrap();
    let restored = settings::keymap(craft_i18n::Lang::EN, Platform::Windows, fresh.get().shortcuts.clone());
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(restored.bindings(&tie), keymap.bindings(&tie));
    assert!(
        !restored.bindings(&delete).contains(&backspace),
        "Backspace moved away from deleting"
    );
}

#[test]
fn the_consent_to_error_reports_stays_on_its_computer() {
    use craft_settings::{Location, SettingsStore};
    use tintapartitura::settings::{self, Prefs};

    let dir = std::env::temp_dir().join(format!("tintapartitura-consent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let id = "0f8fad5b-d9cb-469f-a165-70867728950e";
    let (mut one, _) = SettingsStore::<Prefs>::open(Location::Dir(dir.join("one")));
    one.update(|prefs| {
        prefs.reports.consent = Some(true);
        prefs.reports.install_id = id.into();
    });
    assert!(!settings::export(&one).unwrap().contains(id));

    // A file that carries them anyway, as written by hand or by another build.
    let file = dir.join("exported.json");
    std::fs::write(&file, one.export_bundle(&[]).unwrap()).unwrap();
    let (mut two, _) = SettingsStore::<Prefs>::open(Location::Dir(dir.join("two")));
    settings::import(&mut two, &file).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(two.get().reports.consent, None);
    assert!(two.get().reports.install_id.is_empty());
}

#[test]
fn every_part_gets_its_own_pdf_and_none_is_replaced() {
    let fonts = Fonts::load().unwrap();
    let two = SCORE.replace(
        "</score-part></part-list>",
        r#"</score-part><score-part id="P2"><part-name>Flute</part-name></score-part></part-list>"#,
    );
    let two = two.replace(
        "</part></score-partwise>",
        r#"</part><part id="P2"><measure number="1"><attributes><divisions>1</divisions></attributes>
<note><rest/><duration>4</duration></note></measure></part></score-partwise>"#,
    );
    let document = Document::from_bytes(two.into(), "Air: a/b".into()).unwrap();
    let folder = std::env::temp_dir().join(format!("tintapartitura-parts-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let first = document.save_parts(&fonts, &folder).unwrap();
    let again = document.save_parts(&fonts, &folder).unwrap();
    assert_eq!(first.len(), 2);
    assert!(
        first
            .iter()
            .chain(&again)
            .all(|p| p.parent() == Some(folder.as_path()) && p.is_file()),
        "{first:?} {again:?}"
    );
    assert!(
        again.iter().all(|p| !first.contains(p)) && first[0] != first[1],
        "{first:?} {again:?}"
    );
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_kept_template_starts_a_new_piece_and_can_be_deleted() {
    let dir = std::env::temp_dir().join(format!("tintapartitura-templates-{}", std::process::id()));
    let document = Document::from_bytes(SCORE.into(), "test".into()).unwrap();
    tintapartitura::templates::save(&dir, "Duo/band", &document.template().unwrap()).unwrap();
    let names = tintapartitura::templates::list(&dir);
    assert_eq!(names.len(), 1, "{names:?}");
    let score = tintapartitura::templates::read(&dir, &names[0]).unwrap();
    let new = Document::from_template(score, 4, "Next", "").unwrap();
    assert_eq!(
        (new.title.as_str(), new.parts(), new.measures(0).len()),
        ("Next", document.parts(), 4)
    );
    assert!(
        new.is_modified() && new.measures(0).iter().all(|m| !m.1),
        "it starts empty and unsaved"
    );
    tintapartitura::templates::remove(&dir, &names[0]).unwrap();
    assert!(tintapartitura::templates::list(&dir).is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_notes_a_move_would_push_out_of_range_are_found_only_where_it_moves() {
    use tintapartitura::{Way, keys};
    // A flute in F major with its first measure at the top of its range and the second low.
    let note = |step: &str, alter: &str, octave: u8| {
        format!("<note><pitch><step>{step}</step>{alter}<octave>{octave}</octave></pitch><duration>2</duration><type>half</type></note>")
    };
    let xml = format!(
        r#"<score-partwise><part-list><score-part id="P1"><part-name>Flute</part-name><midi-instrument id="I"><midi-program>74</midi-program></midi-instrument></score-part></part-list>
<part id="P1"><measure number="1"><attributes><divisions>1</divisions><key><fifths>-1</fifths></key></attributes>{}{}</measure><measure number="2">{}{}</measure></part></score-partwise>"#,
        note("A", "", 6),
        note("B", "<alter>-1</alter>", 6),
        note("F", "", 5),
        note("G", "", 5)
    );
    let document = Document::from_bytes(xml.into_bytes(), "test".into()).unwrap();
    let ranges = Default::default();
    let whole = document.move_to_key("Bb", Way::Up, None, None).unwrap();
    let low_only = document.move_to_key("Bb", Way::Up, None, Some((1, 1))).unwrap();
    let all = document.transposition_warnings(craft_i18n::Lang::EN, &ranges, &whole).unwrap();
    let low = document.transposition_warnings(craft_i18n::Lang::EN, &ranges, &low_only).unwrap();
    assert!(!all.is_empty() && low.is_empty());
    assert!(all.iter().all(|issue| issue.note.is_some_and(|n| n.measure == 0)));
    // The mode of the key it comes from is kept unless the name says one.
    assert_eq!(
        document.move_to_key("G", Way::Up, None, None).map(|t| t.by),
        document.move_to_key("G major", Way::Up, None, None).map(|t| t.by)
    );
    assert_eq!(keys::tonic(-1, false), "F");
    assert!(document.move_to_key("nonsense", Way::Up, None, None).is_none());
}

#[test]
fn a_note_is_put_where_pointed_and_repeated_and_stacked() {
    let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>A</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><note><rest/><duration>1</duration><voice>1</voice><type>quarter</type></note><note><rest/><duration>3</duration><voice>1</voice></note></measure></part></score-partwise>"#;
    let mut document = Document::from_bytes(xml.as_bytes().to_vec(), "t".into()).unwrap();
    let at = |measure, note| NoteRef { part: 0, measure, note };
    // Pointing at a rest's column finds it, well above its head too.
    let (page, x, y) = document.place_of(at(0, 0)).unwrap();
    let space = document.unit();
    assert_eq!(document.column_at(page, x, y - 3.0 * space), Some(at(0, 0)));

    // Two spaces over the middle line in the treble clef is the F an octave and a half step up.
    let added = document.write_at_height(at(0, 0), 2.0 * space).unwrap();
    assert_eq!(document.name_of(added).unwrap().pitch, "F5");
    // Writing and placing are one thing to take back.
    assert!(document.undo().unwrap() && !document.can_undo());
    assert!(document.redo().unwrap());

    let above = document.add_interval(added, 3).unwrap();
    assert_eq!(document.name_of(above).unwrap().pitch, "A5");
    let (copy, _) = document.repeat_notes(added, added).unwrap();
    assert_eq!(document.name_of(copy).unwrap().pitch, "F5");
}

const TWO_BARS: &str = r#"<score-partwise><part-list><score-part id="P1"><part-name>Flute</part-name></score-part></part-list>
<part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>
<note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note></measure>
<measure number="2"><note><pitch><step>D</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>"#;

/// The window, the command line and the MCP server ask the same way, so a dry run says what
/// the change then does, and one undo takes the change back.
#[test]
fn a_change_of_meter_says_what_it_will_do_and_is_one_step() {
    let ask = tintapartitura::MeterArgs::parse("mode=rebar,meter=2/4").unwrap().build().unwrap();
    let mut document = Document::from_bytes(TWO_BARS.into(), "test".into()).unwrap();
    let said = document.preview_meter_change(&ask).unwrap();
    assert!(!document.can_undo(), "a preview changes nothing");
    assert_eq!((said.measures_before, said.measures_after), (2, 4));
    let done = document.change_meter(&ask).unwrap();
    assert_eq!(said, done);
    assert_eq!(document.score().parts[0].measures.len(), 4);
    assert!(document.undo().unwrap() && !document.can_undo());
    assert_eq!(document.score().parts[0].measures.len(), 2);
}

/// Asks that are not whole are refused with what is missing; there is no silent default.
#[test]
fn a_change_of_meter_without_a_mode_or_with_a_wrong_ratio_is_refused() {
    use tintapartitura::MeterArgs;
    assert!(MeterArgs::parse("meter=3/4").unwrap().build().is_err(), "no mode");
    assert!(MeterArgs::parse("mode=scale,meter=3/4").unwrap().build().is_err(), "no ratio");
    assert!(
        MeterArgs::parse("mode=rebar,meter=3/4,range=0-3").unwrap().build().is_err(),
        "measures count from 1"
    );
    assert!(MeterArgs::parse("mode=rebar,wat=1").is_err());
    let mut document = Document::from_bytes(TWO_BARS.into(), "test".into()).unwrap();
    let odd = MeterArgs::parse("mode=scale,meter=3/4,ratio=3/2").unwrap().build().unwrap();
    assert!(document.change_meter(&odd).is_err() && !document.can_undo());
}
