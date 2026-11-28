//! Find installed plugin bundles and read their versions from Info.plist.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::settings::Settings;
use crate::Format;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledBundle {
    pub format: Format,
    pub path: PathBuf,
    /// File name without extension, e.g. "ACX" or "Oxford Inflator".
    pub stem: String,
    pub bundle_id: Option<String>,
    pub name: Option<String>,
    pub version: Option<String>,
}

/// Read one bundle (`Foo.vst3`, `Foo.component`, ...).
pub fn read_bundle(format: Format, path: &Path) -> Option<InstalledBundle> {
    let stem = path.file_stem()?.to_string_lossy().to_string();
    let plist_path = path.join("Contents").join("Info.plist");
    let (bundle_id, name, version) = match plist::Value::from_file(&plist_path) {
        Ok(v) => {
            let d = v.as_dictionary();
            let get = |k: &str| {
                d.and_then(|d| d.get(k))
                    .and_then(|v| v.as_string())
                    .map(str::to_string)
            };
            (
                get("CFBundleIdentifier"),
                get("CFBundleName"),
                get("CFBundleShortVersionString").or_else(|| get("CFBundleVersion")),
            )
        }
        Err(_) => (None, None, None),
    };
    Some(InstalledBundle {
        format,
        path: path.to_path_buf(),
        stem,
        bundle_id,
        name,
        version,
    })
}

/// Bundles in `dir` and up to `depth` folders below it (VST3/Sonnox/..., VST/Vendor/...).
pub fn scan_dir(format: Format, dir: &Path, depth: usize) -> Vec<InstalledBundle> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in entries.flatten() {
        let p = e.path();
        if !p.is_dir() {
            continue;
        }
        let is_bundle = p
            .extension()
            .map(|x| x.to_string_lossy().eq_ignore_ascii_case(format.extension()))
            .unwrap_or(false);
        if is_bundle {
            if let Some(b) = read_bundle(format, &p) {
                out.push(b);
            }
        } else if depth > 0 && p.extension().is_none() {
            out.extend(scan_dir(format, &p, depth - 1));
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// Every folder worth scanning: system, user, and any custom folders in settings.
pub fn dirs_to_scan(settings: &Settings) -> Vec<(Format, PathBuf)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for f in Format::ALL {
        let mut candidates = vec![Some(f.system_dir()), f.user_dir()];
        for v in settings.vendors.values() {
            candidates.push(v.custom_dirs.get(&f).cloned());
        }
        for d in candidates.into_iter().flatten() {
            if seen.insert((f, d.clone())) {
                out.push((f, d));
            }
        }
    }
    out
}

pub fn scan_all(dirs: &[(Format, PathBuf)]) -> Vec<InstalledBundle> {
    dirs.iter()
        .flat_map(|(f, d)| scan_dir(*f, d, 2))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_bundle(dir: &Path, name: &str, id: &str, version: &str) {
        let contents = dir.join(name).join("Contents");
        std::fs::create_dir_all(&contents).unwrap();
        let mut d = plist::Dictionary::new();
        d.insert("CFBundleIdentifier".into(), id.into());
        d.insert("CFBundleShortVersionString".into(), version.into());
        plist::Value::Dictionary(d)
            .to_file_xml(contents.join("Info.plist"))
            .unwrap();
    }

    #[test]
    fn finds_nested_bundles() {
        let t = tempfile::tempdir().unwrap();
        fake_bundle(t.path(), "ACX.vst3", "com.amplesound.ACX", "4.1.0");
        let vendor = t.path().join("Sonnox");
        fake_bundle(&vendor, "Oxford Inflator.vst3", "com.sonnox.inflator", "3.0.2");
        std::fs::create_dir_all(t.path().join("Junk.component")).unwrap();

        let found = scan_dir(Format::Vst3, t.path(), 2);
        assert_eq!(found.len(), 2);
        let acx = found.iter().find(|b| b.stem == "ACX").unwrap();
        assert_eq!(acx.version.as_deref(), Some("4.1.0"));
        let ox = found.iter().find(|b| b.stem == "Oxford Inflator").unwrap();
        assert_eq!(ox.bundle_id.as_deref(), Some("com.sonnox.inflator"));
    }
}
