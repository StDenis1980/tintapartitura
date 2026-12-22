use tintapartitura::{Document, Fonts};

const SCORE: &str = r#"<score-partwise><part-list><score-part id="P1"><part-name>Flute</part-name></score-part></part-list>
<part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes>
<note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>"#;

#[test]
fn a_score_is_drawn_and_written_to_pdf() {
    let fonts = Fonts::load().unwrap();
    let document = Document::from_bytes(SCORE.as_bytes(), "test".into()).unwrap();
    let small = document.draw(0, 1.0, &fonts).unwrap();
    let large = document.draw(0, 2.0, &fonts).unwrap();
    assert!(large.width > small.width);
    assert!(small.rgba.chunks_exact(4).any(|p| p[0] < 128), "the page is blank");
    assert!(document.pdf(&fonts).unwrap().starts_with(b"%PDF"));
}

#[test]
fn every_command_gets_its_default_key() {
    use craft_keymap::{CommandRef, Platform};
    let keymap = tintapartitura::settings::keymap(craft_i18n::Lang::EN, Platform::Windows, Default::default());
    for (id, _, key) in tintapartitura::settings::COMMANDS {
        assert_eq!(keymap.bindings(&CommandRef::new(id)).is_empty(), key.is_none(), "{id}");
    }
}
