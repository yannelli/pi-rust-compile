//! Offline compatibility check or a private worker for the extension loader.
mod worker;
use pi_rust_compile::compile;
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
                "Usage: pi-rust-compile [--json] <file.ts|file.js>...\nCheck which files compile natively. No handlers are run."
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
        let extension = compile(path, &source);
        let size = extension.as_ref().map_or(0, |e| e.machine_code().len());
        let mode = if extension.is_some() {
            "native"
        } else {
            "original"
        };
        if json {
            println!(
                "{}",
                json!({"path":name, "mode":mode, "codeBytes":size,
                "handlers":extension.as_ref().map(|e| e.registrations())})
            );
        } else {
            println!("{mode:8} {name}  {size} bytes");
        }
    }
    code
}
