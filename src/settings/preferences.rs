use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

#[derive(Default)]
pub(super) struct Settings {
    pub disabled: bool,
    pub bypass: BTreeSet<String>,
}

impl Settings {
    pub fn load(path: &Path) -> io::Result<Self> {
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

    pub fn save(&self, path: &Path) -> io::Result<()> {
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
