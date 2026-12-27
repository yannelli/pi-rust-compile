//! One replaceable entry per source path. Machine code never crosses the disk boundary.
use crate::{
    Artifact,
    compiler::{MAX_SOURCE_BYTES, build_for_host},
};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

const FORMAT: &str = concat!("esm-3:", env!("CARGO_PKG_VERSION"));

pub(crate) fn load(
    dir: &Path,
    path: &Path,
    source: &str,
    modules: bool,
) -> Option<(Artifact, bool)> {
    use std::fmt::Write as _;
    let mut name = String::with_capacity(64);
    for byte in Sha256::digest(path.to_str()?.as_bytes()) {
        write!(name, "{byte:02x}").ok()?;
    }
    let entry = dir.join(&name);
    let key = Sha256::new()
        .chain_update(FORMAT)
        .chain_update(name)
        .chain_update(Sha256::digest(source));
    if let Some(artifact) = read(&entry, &key) {
        if !modules
            && matches!(
                artifact,
                Artifact::Optimized {
                    standalone: false,
                    ..
                }
            )
        {
            return None;
        }
        return Some((artifact, true));
    }
    let artifact = build_for_host(path, source, modules)?;
    if let Artifact::Optimized { code, standalone } = &artifact {
        // A read-only cache must not keep a valid extension from loading.
        let _ = save(&entry, &key, code, *standalone);
    }
    Some((artifact, false))
}

fn read(entry: &Path, key: &Sha256) -> Option<Artifact> {
    let meta = fs::symlink_metadata(entry).ok()?;
    if !meta.is_file() || meta.len() > (MAX_SOURCE_BYTES + 33) as u64 {
        return None;
    }
    let mut file = File::open(entry).ok()?;
    let mut expected = [0; 32];
    file.read_exact(&mut expected).ok()?;
    let mut tag = [0];
    file.read_exact(&mut tag).ok()?;
    let mut code = String::new();
    file.take((MAX_SOURCE_BYTES + 1) as u64)
        .read_to_string(&mut code)
        .ok()?;
    let actual = key.clone().chain_update(tag).chain_update(&code).finalize();
    (code.len() <= MAX_SOURCE_BYTES && actual[..] == expected).then_some(Artifact::Optimized {
        code,
        standalone: tag == [1],
    })
}

fn save(entry: &Path, key: &Sha256, code: &str, standalone: bool) -> io::Result<()> {
    let mut dir = fs::DirBuilder::new();
    let mut options = File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        dir.mode(0o700);
        options.mode(0o600);
    }
    dir.recursive(true)
        .create(entry.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let tmp = entry.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = options.write(true).create_new(true).open(&tmp)?;
    let result = (|| {
        let tag = [u8::from(standalone)];
        file.write_all(&key.clone().chain_update(tag).chain_update(code).finalize())?;
        file.write_all(&tag)?;
        file.write_all(code.as_bytes())?;
        drop(file);
        fs::rename(&tmp, entry)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuses_only_matching_intact_output() {
        let dir = std::env::temp_dir().join(format!("pi-module-cache-{}", std::process::id()));
        let path = Path::new("index.ts");
        let source = "export default pi => console.log('first')";
        let load_module = |source: &str| match load(&dir, path, source, true).unwrap() {
            (
                Artifact::Optimized {
                    code,
                    standalone: true,
                },
                hit,
            ) => (code, hit),
            _ => panic!(),
        };
        let (code, hit) = load_module(source);
        assert!(!hit);
        assert_eq!(load_module(source), (code.clone(), true));
        let entry = fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
        let mut corrupt = fs::read(&entry).unwrap();
        *corrupt.last_mut().unwrap() ^= 1;
        fs::write(&entry, corrupt).unwrap();
        assert_eq!(load_module(source), (code, false));
        let (changed, hit) = load_module(&source.replace("first", "other"));
        assert!(!hit);
        assert!(changed.contains("other"));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        assert!(matches!(
            load(&entry, path, source, true),
            Some((Artifact::Optimized { .. }, false))
        ));
        fs::remove_dir_all(dir).unwrap();
    }
}
