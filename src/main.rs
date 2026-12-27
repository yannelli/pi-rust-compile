//! Offline compatibility check or a private worker for the extension loader.
mod worker;
use pi_rust_compile::{Artifact, build};
use serde_json::json;
use std::{env, fs, path::Path, process::ExitCode};

fn main() -> ExitCode {
    let mut args = env::args().skip(1).peekable();
    match args.peek().map(String::as_str) {
        Some("--worker") => {
            return match worker::serve() {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::FAILURE,
            };
        }
        Some("--version" | "-V") => {
            println!("pi-rust-compile {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some("--help" | "-h") | None => {
            println!(
                "Usage: pi-rust-compile [--json] <file.ts|file.js>...\nCheck native and optimized output. No handlers are run."
            );
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    let json = args.next_if(|flag| flag == "--json").is_some();
    if args.peek().is_none() {
        return ExitCode::from(2);
    }
    let mut code = ExitCode::SUCCESS;
    for name in args {
        let path = Path::new(&name);
        let source = match fs::read_to_string(path) {
            Ok(source) => source,
            Err(error) => {
                eprintln!("{name}: {error}");
                code = ExitCode::FAILURE;
                continue;
            }
        };
        let artifact = build(path, &source);
        let (mode, size, handlers) = match &artifact {
            Some(Artifact::Native(ext)) => (
                "native",
                ext.machine_code().len(),
                Some(ext.registrations()),
            ),
            Some(Artifact::Optimized { code, .. }) => ("optimized", code.len(), None),
            None => ("original", 0, None),
        };
        if json {
            println!(
                "{}",
                json!({"path":name, "mode":mode, "codeBytes":size,
                "sourceBytes":source.len(), "handlers":handlers})
            );
        } else {
            println!("{mode:9} {name}  {size} bytes");
        }
    }
    code
}
