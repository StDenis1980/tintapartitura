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

/// The commit this build was made from, for reports and feedback: `TINTA_COMMIT` when a packager
/// sets it, else what git says, else nothing (a build from a source archive).
fn commit() -> String {
    println!("cargo::rerun-if-env-changed=TINTA_COMMIT");
    if let Ok(commit) = std::env::var("TINTA_COMMIT") {
        return commit;
    }
    // Written at every commit and checkout; absent outside a git clone.
    let log = std::path::Path::new("../../.git/logs/HEAD");
    if log.exists() {
        println!("cargo::rerun-if-changed={}", log.display());
    }
    std::process::Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|out| out.trim().to_owned())
        .unwrap_or_default()
}

/// The icon and version details Windows shows for the program file itself (Explorer, shortcuts
/// made by hand, the portable copy).
fn windows_resources() -> Result<(), String> {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    let icon = "../../assets/icons/tinta-partitura.ico";
    println!("cargo::rerun-if-changed={icon}");
    winresource::WindowsResource::new()
        .set_icon(icon)
        .set("ProductName", "Tinta Partitura")
        .set("FileDescription", "Tinta Partitura")
        .set("CompanyName", "Tinta Office")
        .set("LegalCopyright", "MIT OR Apache-2.0")
        .compile()
        .map_err(|error| format!("embedding the Windows icon failed: {error}"))
}

fn main() {
    println!("cargo::rustc-env=TINTA_COMMIT={}", commit().trim());
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=CRAFT_FONTS_DIR");
    if let Err(error) = windows_resources() {
        println!("cargo::error={error}");
    }
    if let Err(error) = craft_i18n_build::Catalogs::new("tintapartitura").write("craft_i18n.rs") {
        println!("cargo::error={error}");
    }
    match music_font() {
        Ok(file) => println!("cargo::rustc-env=TINTAPARTITURA_MUSIC_FONT={}", file.display()),
        Err(error) => println!("cargo::error={error}"),
    }
}
