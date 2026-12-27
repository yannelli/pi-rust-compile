use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

use crate::{Extension, compile};

#[derive(Default)]
struct Settings {
    disabled: bool,
    bypass: BTreeSet<String>,
}

impl Settings {
    fn load(path: &Path) -> io::Result<Self> {
        let text = match fs::read_to_string(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            other => other?,
        };
        let data: Value = serde_json::from_str(&text)?;
        Ok(Self {
            disabled: !serde_json::from_value::<bool>(data["enabled"].clone())?,
            bypass: serde_json::from_value(data["bypass"].clone())?,
        })
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        let data = json!({"enabled":!self.disabled, "bypass":self.bypass});
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = File::create_new(&tmp)?;
        let result = (|| {
            file.write_all(serde_json::to_string_pretty(&data)?.as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}

struct Entry {
    path: String,
    status: &'static str,
    extension: Option<Extension>,
}

/// One session owns its own code pages. A reload re-reads source and preferences.
pub struct Session {
    path: PathBuf,
    saved: Settings,
    enabled: bool,
    bypass: BTreeSet<String>,
    entries: Vec<Entry>,
}

impl Session {
    /// Pass the CLI overrides, or the corresponding environment values when absent.
    pub fn new(agent_dir: &Path, mode: Option<&str>, bypass: Option<&str>) -> io::Result<Self> {
        let path = agent_dir.join("pi-rust-compile.json");
        let saved = Settings::load(&path)?;
        let enabled = match mode {
            Some("on" | "true" | "1") => true,
            Some("off" | "false" | "0") => false,
            None => !saved.disabled,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Expected compile mode on or off",
                ));
            }
        };
        let bypass = bypass
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        Ok(Self {
            path,
            saved,
            enabled,
            bypass,
            entries: Vec::new(),
        })
    }

    /// Only pass files the host has already selected for loading.
    pub fn prepare(&mut self, path: &Path) -> Option<usize> {
        let key = path.to_str()?;
        let name = path.file_name()?.to_str()?;
        if !matches!(path.extension()?.to_str()?, "js" | "ts" | "mjs" | "mts") {
            return None;
        }
        let (status, extension) = if self.saved.bypass.contains(key)
            || self.bypass.contains(key)
            || self.bypass.contains(name)
        {
            ("Bypassed", None)
        } else if !self.enabled {
            ("Off", None)
        } else if let Some(extension) = build(path) {
            ("Native", Some(extension))
        } else {
            ("Original", None)
        };
        let index = self.entries.len();
        self.entries.push(Entry {
            path: key.to_owned(),
            status,
            extension,
        });
        self.extension(index).map(|_| index)
    }

    pub fn extension(&self, index: usize) -> Option<&Extension> {
        self.entries.get(index)?.extension.as_ref()
    }

    pub fn menu(&self) -> Value {
        let mut choices = vec![
            if self.saved.disabled {
                "Enable compilation"
            } else {
                "Disable compilation"
            }
            .to_owned(),
        ];
        for entry in &self.entries {
            let name = Path::new(&entry.path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            let action = if self.saved.bypass.contains(&entry.path) {
                "Restore"
            } else {
                "Bypass"
            };
            let path = entry.path.replace(char::is_control, "�");
            let name = name.replace(char::is_control, "�");
            choices.push(format!("{action} {name} · {} · {path}", entry.status));
        }
        let count = self
            .entries
            .iter()
            .filter(|entry| entry.extension.is_some())
            .count();
        let status = if self.enabled {
            format!("{count}/{} native", self.entries.len())
        } else {
            "off".to_owned()
        };
        json!({"title":format!("Compile · {status}"),"choices":choices})
    }

    pub fn toggle(&mut self, choice: usize) -> io::Result<()> {
        let dir = self.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.path.with_extension("lock"))?;
        lock.lock()?;
        let mut next = Settings::load(&self.path)?;
        if choice == 0 {
            next.disabled = !self.saved.disabled;
        } else {
            let entry = self
                .entries
                .get(choice - 1)
                .ok_or(io::ErrorKind::InvalidInput)?;
            if self.saved.bypass.contains(&entry.path) {
                next.bypass.remove(&entry.path);
            } else {
                next.bypass.insert(entry.path.clone());
            }
        }
        next.save(&self.path)?;
        self.saved = next;
        Ok(())
    }
}

fn build(path: &Path) -> Option<Extension> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > 64 * 1024 {
        return None;
    }
    compile(path, &fs::read_to_string(path).ok()?)
}
