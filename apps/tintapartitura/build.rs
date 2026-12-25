use std::path::PathBuf;

/// Finds the music font in the craft-fonts checkout named by `CRAFT_FONTS_DIR` (its opt-in
/// `fonts/music-manifest.txt`) and hands its path to `lib.rs` as `TINTAPARTITURA_MUSIC_FONT`.
/// Unlike the other Tinta apps this one cannot do without the font: the notation is drawn with it.
fn music_font() -> Result<PathBuf, String> {
    let dir = std::env::var_os("CRAFT_FONTS_DIR")
        .map(PathBuf::from)
        .ok_or("CRAFT_FONTS_DIR is not set: Tinta Partitura needs the Bravura music font from a checkout of StDenis1980/craft-fonts (.cargo/config.toml expects it next to this repository, as ../craft-fonts)")?;
    if !dir.is_absolute() {
        return Err(format!("CRAFT_FONTS_DIR must be an absolute path, not {}", dir.display()));
    }
    let manifest = dir.join("fonts/music-manifest.txt");
    println!("cargo::rerun-if-changed={}", manifest.display());
    let text = std::fs::read_to_string(&manifest)
        .map_err(|error| format!("cannot read {} (is craft-fonts up to date?): {error}", manifest.display()))?;
    // Fields: family | style | file | scripts | licence | licence file | sha256 | source.
    let file = text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .map(|line| line.split(" | ").map(str::trim).collect::<Vec<_>>())
        .find(|fields| fields.len() == 8 && fields[0] == "Bravura")
        .map(|fields| dir.join(fields[2]))
        .ok_or_else(|| format!("{} has no Bravura row", manifest.display()))?;
    println!("cargo::rerun-if-changed={}", file.display());
    if !file.is_file() {
        return Err(format!("{} is missing", file.display()));
    }
    Ok(file)
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=CRAFT_FONTS_DIR");
    if let Err(error) = craft_i18n_build::Catalogs::new("tintapartitura").write("craft_i18n.rs") {
        println!("cargo::error={error}");
    }
    match music_font() {
        Ok(file) => println!("cargo::rustc-env=TINTAPARTITURA_MUSIC_FONT={}", file.display()),
        Err(error) => println!("cargo::error={error}"),
    }
}
