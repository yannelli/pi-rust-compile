//! Offline compatibility check or a private worker for the extension loader.
mod worker;
use pi_rust_compile::{Artifact, Prepared, Session, Target, build};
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
        Some("--precompile") => {
            return match precompile(args.skip(1).collect()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            };
        }
        Some("--version" | "-V") => {
            println!("pi-rust-compile {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some("--help" | "-h") | None => {
            println!(
                "Usage: pi-rust-compile [--json] <file.ts|file.js>...\n       pi-rust-compile --precompile <agent-dir> <entry>...\nCheck output or warm the package cache. No handlers are run."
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

fn precompile(args: Vec<String>) -> std::io::Result<()> {
    let [agent, first, rest @ ..] = args.as_slice() else {
        return Err(std::io::Error::other(
            "Expected an agent directory and package entries",
        ));
    };
    let mut session = Session::new(&std::path::absolute(agent)?, None, None)?;
    let paths = std::iter::once(first)
        .chain(rest)
        .map(std::path::absolute)
        .collect::<Result<Vec<_>, _>>()?;
    let entries: Vec<_> = paths.iter().map(|p| p.as_path()).collect();
    let mut failed = false;
    for (entry, result) in entries
        .iter()
        .zip(session.prepare_batch(&entries, Target::Module))
    {
        if let Some(Prepared::Bundle {
            path,
            inputs,
            bytes,
            cached,
        }) = result
        {
            println!(
                "{}",
                json!({"path":entry, "mode":"bundled", "bundle":path,
                "inputs":inputs, "bundleBytes":bytes, "cached":cached})
            );
        } else {
            failed = true;
            eprintln!("{}: no package bundle", entry.display());
        }
    }
    if failed {
        return Err(std::io::Error::other(
            "Check Bun on PATH, package manifests and bypass settings.",
        ));
    }
    Ok(())
}
