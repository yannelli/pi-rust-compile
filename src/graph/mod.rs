//! Build the entries of a pi package together so shared modules have one instance.
mod cache;
mod commonjs;

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const DRIVER: &str = include_str!("build.mjs");

pub(crate) struct Bundle {
    pub path: PathBuf,
    pub inputs: usize,
    pub bytes: u64,
    pub cached: bool,
}

fn package(path: &Path) -> Option<PathBuf> {
    if !matches!(
        path.extension()?.to_str()?,
        "ts" | "mts" | "js" | "mjs" | "cjs" | "cts"
    ) {
        return None;
    }
    let root = path
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("package.json").is_file())?;
    let manifest: Value =
        serde_json::from_slice(&fs::read(root.join("package.json")).ok()?).ok()?;
    manifest["pi"]["extensions"].as_array()?;
    Some(root.to_owned())
}

pub(crate) fn bundles<'a>(
    dir: &Path,
    paths: impl Iterator<Item = &'a Path>,
) -> BTreeMap<PathBuf, Bundle> {
    let mut grouped = BTreeMap::<PathBuf, Vec<PathBuf>>::new();
    for path in paths {
        if let Some(root) = package(path) {
            grouped.entry(root).or_default().push(path.to_owned());
        }
    }
    let mut result = BTreeMap::new();
    if grouped.is_empty() {
        return result;
    }
    let Some(bun) = executable() else {
        return result;
    };
    let deadline = Instant::now() + Duration::from_secs(7);
    // Validate independent packages in parallel; never run an extension here.
    let mut jobs = grouped.into_iter();
    while Instant::now() < deadline {
        let batch: Vec<_> = jobs.by_ref().take(4).collect();
        if batch.is_empty() {
            break;
        }
        std::thread::scope(|scope| {
            let tasks: Vec<_> = batch
                .into_iter()
                .map(|(root, mut entries)| {
                    let bun = &bun;
                    scope.spawn(move || {
                        entries.sort_unstable();
                        cache::get(dir, bun, &entries, |stage| {
                            build(stage, bun, &root, &entries, deadline)
                        })
                    })
                })
                .collect();
            for task in tasks {
                if let Ok(Ok(files)) = task.join() {
                    result.extend(files);
                }
            }
        });
    }
    result
}

fn executable() -> Option<PathBuf> {
    let name = if cfg!(windows) { "bun.exe" } else { "bun" };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|file| file.is_file())
}

fn build(
    stage: &Path,
    bun: &Path,
    root: &Path,
    entries: &[PathBuf],
    deadline: Instant,
) -> io::Result<()> {
    let mut inputs = Vec::new();
    for path in entries {
        let meta = path.metadata()?;
        if !meta.is_file() || meta.len() > 32 * 1024 * 1024 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let source = fs::read_to_string(path)?;
        if entries.len() == 1 && crate::compile(path, &source).is_some() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let requests = commonjs::requests(&source);
        inputs.push(
            json!({"path":path, "requests":requests, "hash":cache::digest(source.as_bytes())}),
        );
    }
    fs::write(
        stage.join("request.json"),
        serde_json::to_vec(&json!({"root":root,"entries":inputs}))?,
    )?;
    fs::write(stage.join("build.mjs"), DRIVER)?;
    let mut command = Command::new(bun);
    command
        .current_dir(stage)
        .env_clear()
        .env("HOME", stage)
        .env("USERPROFILE", stage)
        .env("XDG_CONFIG_HOME", stage)
        .args(["--no-install", "--no-env-file", "--no-macros", "build.mjs"])
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    if let Some(system) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", system);
    }
    let mut child = command.spawn()?;
    loop {
        if let Some(exit) = child.try_wait()? {
            if !exit.success() {
                return Err(io::Error::other(exit.to_string()));
            }
            return Ok(());
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}
