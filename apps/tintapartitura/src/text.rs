//! Interface translations from craft-i18n: the English text is the key, and a missing
//! translation shows in English.

use std::sync::LazyLock;

use craft_i18n::{I18n, Lang};

include!(concat!(env!("OUT_DIR"), "/craft_i18n.rs"));

/// The languages the interface is offered in.
const OFFERED: [&str; 16] = [
    "en",
    "ca",
    "ca-valencia",
    "cs",
    "de",
    "es",
    "eu",
    "fr",
    "gl",
    "it",
    "lt",
    "pl",
    "pt-br",
    "pt-pt",
    "ro",
    "uk",
];

pub static I18N: LazyLock<I18n> = LazyLock::new(|| {
    let (i18n, problems) = I18n::new(CRAFT_I18N, &OFFERED);
    for problem in &problems {
        log::warn!("translation catalog: {problem}");
    }
    i18n
});

pub fn tr(lang: Lang, text: &'static str) -> &'static str {
    let found = I18N.t(lang, text);
    // The update window's words are the same in every Tinta program and come with its module.
    if found == text {
        crate::tinta_updates::tr(I18N.code(lang), text)
    } else {
        found
    }
}

/// A translated sentence with its one `{name}` filled.
pub fn fill(lang: Lang, text: &'static str, name: &str, value: &str) -> String {
    craft_i18n::fmt(tr(lang, text), &[(name, value)])
}
