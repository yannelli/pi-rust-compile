//! Keep each generation immutable: an older session can still import a lazy chunk.
use super::Bundle;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

const INVALID: ErrorKind = ErrorKind::InvalidData;
const MANIFEST_LIMIT: u64 = 4 * 1024 * 1024;

pub(super) fn digest(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(text, "{byte:02x}").unwrap();
    }
    text
}

fn file_hash(path: &Path) -> io::Result<String> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > 32 * 1024 * 1024 {
        return Err(INVALID.into());
    }
    Ok(digest(&fs::read(path)?))
}

fn filename(name: &str) -> io::Result<&str> {
    let mut parts = Path::new(name).components();
    if !matches!(parts.next(), Some(Component::Normal(_))) || parts.next().is_some() {
        return Err(INVALID.into());
    }
    Ok(name)
}

type Bundles = BTreeMap<PathBuf, Bundle>;

fn validate(
    dir: &Path,
    entries: &[PathBuf],
    manifest: &Value,
    cached: bool,
) -> io::Result<Bundles> {
    let inputs = manifest["inputs"].as_array().ok_or(INVALID)?;
    let outputs = manifest["hashes"].as_object().ok_or(INVALID)?;
    if inputs.is_empty() || inputs.len() > 4096 || outputs.is_empty() {
        return Err(INVALID.into());
    }
    let configs = manifest["configs"].as_array().ok_or(INVALID)?;
    for item in inputs.iter().chain(configs) {
        let path = Path::new(item[0].as_str().ok_or(INVALID)?);
        if item[1] != file_hash(path)? {
            return Err(INVALID.into());
        }
    }
    for (name, hash) in outputs {
        if cached && *hash != file_hash(&dir.join(filename(name)?))? {
            return Err(INVALID.into());
        }
    }
    let mut files = BTreeMap::new();
    for entry in entries {
        let name = filename(
            manifest["files"][entry.to_str().ok_or(INVALID)?]
                .as_str()
                .ok_or(INVALID)?,
        )?;
        if !outputs.contains_key(name) {
            return Err(INVALID.into());
        }
        files.insert(
            entry.clone(),
            Bundle {
                path: dir.join(name),
                inputs: inputs.len(),
                bytes: manifest["bytes"].as_u64().ok_or(INVALID)?,
                cached,
            },
        );
    }
    Ok(files)
}

fn hit(root: &Path, index: &Path, entries: &[PathBuf]) -> io::Result<Bundles> {
    if index.metadata()?.len() > MANIFEST_LIMIT {
        return Err(INVALID.into());
    }
    let bytes = fs::read(index)?;
    let (expected, body) = bytes.split_at_checked(64).ok_or(INVALID)?;
    if digest(body).as_bytes() != expected {
        return Err(INVALID.into());
    }
    let manifest: Value = serde_json::from_slice(body)?;
    let dir = root.join(filename(manifest["generation"].as_str().ok_or(INVALID)?)?);
    if !fs::symlink_metadata(&dir)?.is_dir() {
        return Err(INVALID.into());
    }
    validate(&dir, entries, &manifest, true)
}

pub(super) fn get(
    root: &Path,
    bun: &Path,
    entries: &[PathBuf],
    build: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<Bundles> {
    let tool = bun.metadata()?;
    let identity = (
        "graph-1",
        env!("CARGO_PKG_VERSION"),
        super::DRIVER,
        bun,
        tool.len(),
        tool.modified()?,
        entries,
    );
    let key = digest(&serde_json::to_vec(&identity)?);
    let index = root.join(format!("{key}.json"));
    let mut mkdir = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        mkdir.mode(0o700);
    }
    mkdir.recursive(true).create(root)?;
    let meta = fs::symlink_metadata(root)?;
    if !meta.is_dir() {
        return Err(INVALID.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(ErrorKind::PermissionDenied.into());
        }
    }
    if let Ok(files) = hit(root, &index, entries) {
        return Ok(files);
    }
    let generation = format!(
        "{}-{}-{}",
        &key[..16],
        std::process::id(),
        UNIX_EPOCH.elapsed().unwrap_or_default().as_nanos()
    );
    let stage = root.join(&generation);
    mkdir.recursive(false).create(&stage)?;
    let result = (|| {
        build(&stage)?;
        let path = stage.join("result.json");
        if path.metadata()?.len() > MANIFEST_LIMIT {
            return Err(INVALID.into());
        }
        let mut manifest: Value = serde_json::from_slice(&fs::read(&path)?)?;
        let mut hashes = BTreeMap::new();
        let mut bytes = 0u64;
        for item in manifest["outputs"].as_array().ok_or(INVALID)? {
            let name = filename(item.as_str().ok_or(INVALID)?)?;
            hashes.insert(name.to_owned(), file_hash(&stage.join(name))?);
            bytes += stage.join(name).metadata()?.len();
        }
        manifest["hashes"] = serde_json::to_value(hashes)?;
        manifest["bytes"] = Value::from(bytes);
        manifest["generation"] = Value::String(generation);
        let files = validate(&stage, entries, &manifest, false)?;
        for file in ["request.json", "build.mjs"] {
            fs::remove_file(stage.join(file))?;
        }
        let body = serde_json::to_vec(&manifest)?;
        fs::write(&path, [digest(&body).as_bytes(), &body].concat())?;
        fs::rename(path, index)?;
        Ok(files)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(stage);
    }
    result
}
