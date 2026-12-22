//! `tintapartitura-cli mcp --automation-read-root DIR --automation-write-root DIR`: Tinta
//! Partitura for AI assistants over the Model Context Protocol (see `docs/mcp.md`).

mod mcp;
mod roots;

use std::io::{BufReader, stdin, stdout};
use std::process::ExitCode;

const USAGE: &str = "usage: tintapartitura-cli mcp --automation-read-root DIR... --automation-write-root DIR...";

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("mcp") => {}
        Some("--version") => {
            println!("tintapartitura-cli {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => return Err(USAGE.into()),
    }
    let (mut read, mut write) = (Vec::new(), Vec::new());
    while let Some(arg) = args.next() {
        match roots::consume(&arg, &mut args)? {
            Some((roots::Kind::Read, dir)) => read.push(dir),
            Some((roots::Kind::Write, dir)) => write.push(dir),
            None => return Err(format!("{arg}: unknown option; {USAGE}")),
        }
    }
    let roots = roots::Roots::new(&read, &write)?;
    eprintln!(
        "tintapartitura-cli: reads {}, writes {}",
        roots.read_roots().join(", "),
        roots.write_roots().join(", ")
    );
    mcp::server(roots)
        .serve(BufReader::new(stdin().lock()), stdout().lock())
        .map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
