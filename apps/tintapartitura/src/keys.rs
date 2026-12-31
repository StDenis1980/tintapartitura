//! Keys by name: "B♭ major", "G minor" and what the program writes them as.

/// Letters of the major keys, from the one with seven flats up the circle of fifths.
const TONICS: [char; 7] = ['F', 'C', 'G', 'D', 'A', 'E', 'B'];

/// The tonic of the key with `fifths` sharps (flats if negative), as "B♭" or "F♯"; for a
/// minor key the tonic is a minor third lower than the major key's.
pub fn tonic(fifths: i8, minor: bool) -> String {
    let at = i32::from(fifths) + 1 + if minor { 3 } else { 0 };
    let letter = TONICS.get(at.rem_euclid(7) as usize).copied().unwrap_or('C');
    let sign = match at.div_euclid(7) {
        -1 => "♭",
        1 => "♯",
        2 => "𝄪",
        -2 => "𝄫",
        _ => "",
    };
    format!("{letter}{sign}")
}

/// How many sharps (positive) or flats (negative) a key has, from a tonic as people type it
/// ("Bb", "f#", "E♭") and, optionally, its mode ("major", "minor", "m"): `None` if there is
/// no such key. Without a mode the key is `minor_if_unsaid`.
pub fn parse(text: &str, minor_if_unsaid: bool) -> Option<i8> {
    let text = text.trim();
    let mut chars = text.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let at = TONICS.iter().position(|l| *l == letter)? as i32 - 1;
    let rest = chars.as_str();
    let (sign, rest) = [("#", 1), ("♯", 1), ("b", -1), ("♭", -1)]
        .into_iter()
        .find_map(|(s, n)| rest.strip_prefix(s).map(|r| (n, r)))
        .unwrap_or((0, rest));
    let mode = rest.trim().to_lowercase();
    let minor = match mode.as_str() {
        "" => minor_if_unsaid,
        "m" | "min" | "minor" | "moll" => true,
        "major" | "maj" | "dur" => false,
        _ => return None,
    };
    let fifths = at + 7 * sign - if minor { 3 } else { 0 };
    i8::try_from(fifths).ok().filter(|f| (-7..=7).contains(f))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_and_its_key_agree_both_ways() {
        for minor in [false, true] {
            for fifths in -7..=7 {
                let name = tonic(fifths, minor);
                // Typed with the letters people have on the keyboard.
                let typed = name.replace('♭', "b").replace('♯', "#");
                assert_eq!(parse(&typed, minor), Some(fifths), "{name}");
            }
        }
        assert_eq!(tonic(-2, false), "B♭");
        assert_eq!(parse("Bb major", false), parse("bb", false));
        assert_eq!(parse("G minor", false), Some(-2));
        assert_eq!(parse("H", false), None);
        assert_eq!(parse("C# major", false).map(|f| f.signum()), Some(1));
        assert_eq!(parse("D# major", false), None, "nine sharps are not a key");
    }
}
