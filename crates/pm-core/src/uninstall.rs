//! Removing plugins and libraries.
//!
//! By default everything goes to the Trash of the drive it is on, so a
//! mistake can be undone from Finder until the Trash is emptied.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::batch::{Op, Step};
use crate::scan::InstalledBundle;
use crate::{ample, library, sonnox};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UninstallTarget {
    pub code: String,
    pub name: String,
    /// Plugin bundles and the product's own support folder.
    pub paths: Vec<PathBuf>,
    /// Sample library folders (removed only when asked).
    pub libraries: Vec<PathBuf>,
    /// macOS install records to forget, e.g. "com.amplesound.ACX.".
    pub receipt_prefix: Option<String>,
}

/// Everything an Ample product put on this Mac.
pub fn ample_target(code: &str, name: &str, bundles: &[InstalledBundle], found_libraries: &[PathBuf]) -> UninstallTarget {
    let mut paths: Vec<PathBuf> = bundles
        .iter()
        .filter(|b| {
            b.bundle_id
                .as_deref()
                .and_then(ample::code_from_bundle_id)
                .map(|c| c == code)
                .unwrap_or(b.stem == code)
        })
        .map(|b| b.path.clone())
        .collect();
    let app_dir = PathBuf::from(ample::APP_ROOT).join(code);
    if app_dir.exists() {
        paths.push(app_dir);
    }
    let mut libraries: Vec<PathBuf> = Vec::new();
    let info = library::read_inst_plist(&ample::inst_plist_path(code));
    if let (Some(dir), true) = (&info.inst_dir, info.inst_dir_exists) {
        libraries.push(library::resolve_library_dir(dir, code, name));
    }
    for f in found_libraries {
        if !libraries.contains(f) {
            libraries.push(f.clone());
        }
    }
    UninstallTarget {
        code: code.to_string(),
        name: name.to_string(),
        paths,
        libraries,
        receipt_prefix: Some(format!("com.amplesound.{code}.")),
    }
}

/// Everything a Sonnox product put in the plugin folders.
pub fn sonnox_target(
    product: &sonnox::SonnoxProduct,
    all: &[sonnox::SonnoxProduct],
    bundles: &[InstalledBundle],
    aliases: &sonnox::Aliases,
) -> UninstallTarget {
    UninstallTarget {
        code: product.id.clone(),
        name: product.name.clone(),
        paths: bundles
            .iter()
            .filter(|b| sonnox::is_sonnox(b) && sonnox::resolve_product(b, all, aliases).is_some_and(|p| p.id == product.id))
            .map(|b| b.path.clone())
            .collect(),
        libraries: Vec::new(),
        receipt_prefix: None,
    }
}

/// Batch steps that remove the targets.
pub fn plan_uninstall(
    targets: &[UninstallTarget],
    include_libraries: bool,
    permanent: bool,
    user: &str,
    home: &Path,
) -> Vec<Step> {
    let mut steps = Vec::new();
    for t in targets {
        let mut items: Vec<(&PathBuf, &str)> = t.paths.iter().map(|p| (p, "plugin files")).collect();
        if include_libraries {
            items.extend(t.libraries.iter().map(|p| (p, "library")));
        }
        for (p, what) in items {
            let label = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let op = if permanent {
                Op::Delete { path: p.clone() }
            } else {
                Op::Trash { path: p.clone(), user: user.to_string(), home: home.to_path_buf() }
            };
            steps.push(Step {
                label: format!("{}: remove {what} ({label})", t.name),
                product: t.code.clone(),
                op,
            });
        }
        if let Some(prefix) = &t.receipt_prefix {
            steps.push(Step {
                label: format!("{}: forget install records", t.name),
                product: t.code.clone(),
                op: Op::ForgetReceipts { prefix: prefix.clone() },
            });
        }
    }
    steps
}

/// Remove a library folder as the normal user, before falling back to the
/// administrator step. On external drives the app itself has been given
/// access, while the separate admin process may be blocked by macOS privacy
/// protection, so this is tried first.
pub fn remove_as_user(path: &Path, permanent: bool, home: &Path, uid: u32) -> std::io::Result<()> {
    if !crate::batch::is_removable(path) {
        return Err(std::io::Error::other("not a removable item"));
    }
    if permanent {
        return std::fs::remove_dir_all(path);
    }
    let trash = match path.strip_prefix("/Volumes") {
        Ok(rest) => {
            let vol = rest.components().next().ok_or_else(|| std::io::Error::other("bad path"))?;
            Path::new("/Volumes").join(vol).join(".Trashes").join(uid.to_string())
        }
        Err(_) => home.join(".Trash"),
    };
    std::fs::create_dir_all(&trash)?;
    let name = path.file_name().ok_or_else(|| std::io::Error::other("bad path"))?;
    let mut dest = trash.join(name);
    let mut n = 1;
    while dest.exists() {
        dest = trash.join(format!("{} {n}", name.to_string_lossy()));
        n += 1;
    }
    std::fs::rename(path, dest)
}

/// Size on disk of each path, in bytes (`du -sk`). Missing paths are left out.
pub fn sizes(paths: &[PathBuf]) -> BTreeMap<PathBuf, u64> {
    let mut out = BTreeMap::new();
    let existing: Vec<&PathBuf> = paths.iter().filter(|p| p.exists()).collect();
    for chunk in existing.chunks(64) {
        let Ok(o) = Command::new("du").arg("-sk").args(chunk.iter().map(|p| p.as_os_str())).output() else {
            continue;
        };
        for line in String::from_utf8_lossy(&o.stdout).lines() {
            if let Some((kb, path)) = line.split_once('\t') {
                if let Ok(kb) = kb.trim().parse::<u64>() {
                    out.insert(PathBuf::from(path), kb * 1024);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_trash_or_delete() {
        let t = UninstallTarget {
            code: "ACX".into(),
            name: "Ample China Xun".into(),
            paths: vec!["/Library/Audio/Plug-Ins/Components/ACX.component".into(), "/Applications/Ample Sound/ACX".into()],
            libraries: vec!["/Volumes/Samples/ACX_Library".into()],
            receipt_prefix: Some("com.amplesound.ACX.".into()),
        };
        let home = Path::new("/Users/me");
        let s = plan_uninstall(std::slice::from_ref(&t), false, false, "me", home);
        assert_eq!(s.len(), 3); // two paths + receipts, library kept
        assert!(matches!(s[0].op, Op::Trash { .. }));
        let s = plan_uninstall(&[t], true, true, "me", home);
        assert_eq!(s.len(), 4);
        assert!(s.iter().any(|x| matches!(&x.op, Op::Delete { path } if path.ends_with("ACX_Library"))));
        // Every planned step renders (passes the safety checks).
        assert!(crate::batch::render_script(&s, Path::new("/tmp/log")).is_ok());
    }

    #[test]
    fn removes_as_user() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("home");
        let lib = t.path().join("Drive/Ample/AGM_Library");
        std::fs::create_dir_all(lib.join("Samples")).unwrap();
        remove_as_user(&lib, false, &home, 501).unwrap();
        assert!(!lib.exists() && home.join(".Trash/AGM_Library/Samples").exists());
        std::fs::create_dir_all(&lib).unwrap();
        remove_as_user(&lib, false, &home, 501).unwrap();
        assert!(home.join(".Trash/AGM_Library 1").exists());
        std::fs::create_dir_all(&lib).unwrap();
        remove_as_user(&lib, true, &home, 501).unwrap();
        assert!(!lib.exists());
        assert!(remove_as_user(t.path(), true, &home, 501).is_err());
    }

    #[test]
    fn measures_sizes() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("AGM_Library");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.bin"), vec![0u8; 200_000]).unwrap();
        let s = sizes(&[d.clone(), t.path().join("missing")]);
        assert!(s[&d] >= 200_000);
        assert_eq!(s.len(), 1);
    }
}
