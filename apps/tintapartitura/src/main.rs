//! `tintapartitura [SCORE]` opens the window; `tintapartitura SCORE --pdf OUT.pdf` writes a PDF
//! without one; `tintapartitura SCORE --print [PRINTER]` prints it.
//! `--export-settings FILE` and `--import-settings FILE` move the settings to another computer.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod shortcuts;
mod window;

use std::path::PathBuf;
use std::process::ExitCode;

use tintapartitura::{Document, Error, Fonts, settings};

fn export(score: &std::path::Path, out: &std::path::Path) -> Result<(), Error> {
    let document = Document::open(score)?;
    std::fs::write(out, document.pdf(&Fonts::load()?)?)?;
    for skipped in &document.skipped {
        eprintln!("not shown: {skipped}");
    }
    Ok(())
}

fn print(score: &std::path::Path, printer: Option<String>) -> Result<(), Error> {
    Document::open(score)?.print(&Fonts::load()?, printer, 1)
}

fn export_settings(out: &std::path::Path) -> Result<(), String> {
    let text = settings::open().0.export_bundle(&[]).map_err(|e| e.to_string())?;
    std::fs::write(out, text).map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let result = match args.as_slice() {
        [score, flag, out] if flag.as_os_str() == "--pdf" => export(score, out).map_err(|e| e.to_string()),
        [score, flag] if flag.as_os_str() == "--print" => print(score, None).map_err(|e| e.to_string()),
        [score, flag, printer] if flag.as_os_str() == "--print" => {
            print(score, Some(printer.to_string_lossy().into_owned())).map_err(|e| e.to_string())
        }
        [flag, out] if flag.as_os_str() == "--export-settings" => export_settings(out),
        [flag, file] if flag.as_os_str() == "--import-settings" => settings::import(&mut settings::open().0, file),
        [] => window::run(None),
        [score] => window::run(Some(score.clone())),
        _ => Err("usage: tintapartitura [SCORE [--pdf OUT.pdf | --print [PRINTER]]]".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
