use serde_json::{Value, json};
mod preferences;
use preferences::Settings;
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

use crate::{Artifact, Extension, cache, compile, compiler::MAX_SOURCE_BYTES};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Native,
    Standalone,
    Module,
}

pub enum Prepared {
    Native(usize),
    Bundle {
        path: PathBuf,
        inputs: usize,
        bytes: u64,
        cached: bool,
    },
    Optimized {
        code: String,
        standalone: bool,
        cached: bool,
    },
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
    native_only: bool,
    cache: PathBuf,
    bypass: BTreeSet<String>,
    entries: Vec<Entry>,
}

impl Session {
    /// Pass the CLI overrides, or the corresponding environment values when absent.
    pub fn new(agent_dir: &Path, mode: Option<&str>, bypass: Option<&str>) -> io::Result<Self> {
        let path = agent_dir.join("pi-rust-compile.json");
        let saved = Settings::load(&path)?;
        let enabled = match mode {
            Some("on" | "full" | "native" | "true" | "1") => true,
            Some("off" | "false" | "0") => false,
            None => !saved.disabled,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Expected compile mode on, full, native or off",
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
            native_only: mode == Some("native"),
            cache: agent_dir.join("cache/pi-rust-compile/modules"),
            bypass,
            entries: Vec::new(),
        })
    }

    /// Native-only callers do not install an ES module hook.
    pub fn prepare(&mut self, path: &Path) -> Option<usize> {
        match self.prepare_file(path, Target::Native)? {
            Prepared::Native(id) => Some(id),
            Prepared::Optimized { .. } | Prepared::Bundle { .. } => None,
        }
    }

    fn bypassed(&self, path: &Path) -> bool {
        let key = path.to_string_lossy();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.saved.bypass.contains(key.as_ref())
            || self.bypass.contains(key.as_ref())
            || self.bypass.contains(name.as_ref())
    }

    /// Compile package entries together, but only those offered in this pass.
    pub fn prepare_batch(&mut self, paths: &[&Path], target: Target) -> Vec<Option<Prepared>> {
        let mut bundles = if self.enabled && !self.native_only && target != Target::Native {
            crate::graph::bundles(
                &self.cache.with_file_name("graphs"),
                paths.iter().copied().filter(|p| !self.bypassed(p)),
            )
        } else {
            Default::default()
        };
        paths
            .iter()
            .map(|path| {
                if let Some(bundle) = bundles.remove(*path) {
                    self.entries.push(Entry {
                        path: path.to_str()?.to_owned(),
                        status: "Bundled",
                        extension: None,
                    });
                    Some(Prepared::Bundle {
                        path: bundle.path,
                        inputs: bundle.inputs,
                        bytes: bundle.bytes,
                        cached: bundle.cached,
                    })
                } else {
                    self.prepare_file(path, target)
                }
            })
            .collect()
    }

    fn prepare_file(&mut self, path: &Path, target: Target) -> Option<Prepared> {
        let key = path.to_str()?;
        if !matches!(
            path.extension()?.to_str()?,
            "js" | "ts" | "mjs" | "mts" | "cjs" | "cts"
        ) {
            return None;
        }
        let index = self.entries.len();
        let mut prepared = None;
        let (status, extension) = if self.bypassed(path) {
            ("Bypassed", None)
        } else if !self.enabled {
            ("Off", None)
        } else {
            match self.build(path, target) {
                Some((Artifact::Native(extension), _)) => {
                    prepared = Some(Prepared::Native(index));
                    ("Native", Some(extension))
                }
                Some((Artifact::Optimized { code, standalone }, cached)) => {
                    prepared = Some(Prepared::Optimized {
                        code,
                        standalone,
                        cached,
                    });
                    ("Optimized", None)
                }
                None => ("Original", None),
            }
        };
        self.entries.push(Entry {
            path: key.to_owned(),
            status,
            extension,
        });
        prepared
    }

    fn build(&self, path: &Path, target: Target) -> Option<(Artifact, bool)> {
        let meta = fs::metadata(path).ok()?;
        let native = self.native_only || target == Target::Native;
        let limit = if native { 64 * 1024 } else { MAX_SOURCE_BYTES };
        if !meta.is_file() || meta.len() > limit as u64 {
            return None;
        }
        let source = fs::read_to_string(path).ok()?;
        if native {
            return Some((Artifact::Native(compile(path, &source)?), false));
        }
        cache::load(&self.cache, path, &source, target == Target::Module)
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
        let optimized = self
            .entries
            .iter()
            .filter(|entry| entry.status == "Optimized")
            .count();
        let bundled = self
            .entries
            .iter()
            .filter(|entry| entry.status == "Bundled")
            .count();
        let status = if !self.enabled {
            "off".to_owned()
        } else if bundled > 0 {
            format!(
                "{count} native · {bundled} bundled · {optimized} optimized · {} total",
                self.entries.len()
            )
        } else if optimized == 0 {
            format!("{count}/{} native", self.entries.len())
        } else {
            format!(
                "{count} native · {optimized} optimized · {} total",
                self.entries.len()
            )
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
