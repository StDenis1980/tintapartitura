//! `tintapartitura [SCORE]` opens the window; `tintapartitura SCORE --pdf OUT.pdf` writes a PDF
//! without one.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod window;

use std::path::PathBuf;
use std::process::ExitCode;

use tintapartitura::{Document, Error, Fonts};

fn export(score: &std::path::Path, out: &std::path::Path) -> Result<(), Error> {
    let document = Document::open(score)?;
    std::fs::write(out, document.pdf(&Fonts::load()?)?)?;
    for skipped in &document.skipped {
        eprintln!("not shown: {skipped}");
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let result = match args.as_slice() {
        [score, flag, out] if flag.as_os_str() == "--pdf" => export(score, out).map_err(|e| e.to_string()),
        [] => window::run(None),
        [score] => window::run(Some(score.clone())),
        _ => Err("usage: tintapartitura [SCORE [--pdf OUT.pdf]]".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
