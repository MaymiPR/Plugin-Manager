//! Ample sample libraries: path rules, the inst.plist that points at them,
//! and figuring out what a downloaded library .zip contains.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// Characters Ample's manual says a library path must not contain.
const FORBIDDEN: &str = "*&^%$#@";

/// Ample: "Library path must not contain non-English characters or other
/// invalid characters such as *&^%$#@".
pub fn validate_library_path(path: &Path) -> Result<()> {
    let s = path.to_string_lossy();
    if !path.is_absolute() {
        return Err(Error::Invalid(format!("{s} is not a full path")));
    }
    if let Some(c) = s.chars().find(|c| !c.is_ascii() || c.is_ascii_control()) {
        return Err(Error::Invalid(format!(
            "library path contains '{c}'. Ample Sound only supports plain English letters, numbers and spaces"
        )));
    }
    if let Some(c) = s.chars().find(|c| FORBIDDEN.contains(*c)) {
        return Err(Error::Invalid(format!(
            "library path contains '{c}'. Ample Sound does not allow any of {FORBIDDEN}"
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryInfo {
    /// `InstDir` from the inst.plist, if it points somewhere real.
    pub inst_dir: Option<PathBuf>,
    pub inst_dir_exists: bool,
    pub sample_version: Option<i64>,
    /// The inst.plist itself exists (the plugin has been installed at least once).
    pub config_present: bool,
}

pub fn read_inst_plist(path: &Path) -> LibraryInfo {
    let Ok(v) = plist::Value::from_file(path) else {
        return LibraryInfo::default();
    };
    let d = v.as_dictionary();
    let inst_dir = d
        .and_then(|d| d.get("InstDir"))
        .and_then(|v| v.as_string())
        .filter(|s| !s.is_empty() && *s != "NOT FOUND")
        .map(PathBuf::from);
    let sample_version = d
        .and_then(|d| d.get("SampleVersion"))
        .and_then(|v| v.as_signed_integer());
    LibraryInfo {
        inst_dir_exists: inst_dir.as_ref().is_some_and(|p| p.exists()),
        inst_dir,
        sample_version,
        config_present: true,
    }
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_uppercase()
}

/// Which product a folder name is the library of, if any.
/// Matches `AGM_Library`, `AGM Library`, `agm_library_202609` and
/// `Ample Guitar M Library`, but not `AGMX_Library` for AGM.
pub fn library_folder_code(name: &str, products: &[(String, String)]) -> Option<String> {
    let upper = name.to_ascii_uppercase();
    if !upper.contains("LIBRARY") || upper == "LIBRARY" {
        return None;
    }
    let first = upper.split(['_', ' ', '-', '.']).next().unwrap_or("");
    let n = norm(name);
    for (code, pname) in products {
        if first == code.to_ascii_uppercase() {
            return Some(code.clone());
        }
        let full = norm(&format!("{pname} Library"));
        if !pname.is_empty() && (n == full || n.starts_with(&full)) {
            return Some(code.clone());
        }
    }
    None
}

/// True for drives attached to this Mac that Finder shows. False for network
/// shares (which would make macOS ask for network access) and for hidden
/// temporary mounts other programs make (e.g. `/Volumes/tmp-mount-XXXX`).
pub fn is_local_volume(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if name.starts_with('.') || name.starts_with("tmp-mount") {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let Ok(c) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return false };
        let mut st: libc::statfs = unsafe { std::mem::zeroed() };
        // SAFETY: c is a valid C string and st a properly sized out-parameter.
        if unsafe { libc::statfs(c.as_ptr(), &mut st) } != 0 {
            return false;
        }
        let local = (st.f_flags & libc::MNT_LOCAL as u32) != 0;
        let hidden = (st.f_flags & libc::MNT_DONTBROWSE as u32) != 0;
        local && !hidden
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        true
    }
}

/// Folders to search for libraries: your own folders, the library folder in
/// settings, the default folder, and every drive attached to this Mac
/// (network shares are skipped).
pub fn search_roots(extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = extra.to_vec();
    roots.push(PathBuf::from(crate::plan::DEFAULT_LIBRARY_ROOT));
    roots.push(PathBuf::from("/Users/Shared"));
    if let Ok(vols) = std::fs::read_dir("/Volumes") {
        for v in vols.flatten() {
            // The startup disk appears as a link to "/"; skip it.
            let is_link = v.file_type().map(|t| t.is_symlink()).unwrap_or(true);
            if !is_link && v.path().is_dir() && is_local_volume(&v.path()) {
                roots.push(v.path());
            }
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    roots.retain(|r| seen.insert(r.clone()));
    roots
}

// Never "Applications" or "Library": Ample's installer can put libraries
// inside folders with those names on an external drive.
const SKIP_DIRS: [&str; 6] = ["Backups.backupdb", "System", "private", "usr", "node_modules", "$RECYCLE.BIN"];

/// Whether the app can read a drive, for the "Drive access" report.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveAccess {
    pub path: PathBuf,
    /// The drive and the folders inside it can be opened.
    pub readable: bool,
    /// The first error macOS gave, e.g. "Operation not permitted (os error 1)".
    pub error: Option<String>,
    /// Folders right inside it (names only, first 40).
    pub top_folders: Vec<String>,
    /// How many of those folders could / could not be opened.
    pub folders_ok: usize,
    pub folders_blocked: usize,
    /// Library folders found on it.
    pub libraries: Vec<PathBuf>,
    /// Folders whose name mentions "ample" or "library" (6 levels, first 40),
    /// to see where libraries are when none were recognised.
    pub hints: Vec<PathBuf>,
}

fn hint_folders(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut budget = 50_000usize;
    let mut queue: std::collections::VecDeque<(PathBuf, usize)> = [(root.to_path_buf(), 0)].into_iter().collect();
    while let Some((dir, depth)) = queue.pop_front() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            if budget == 0 || out.len() >= 40 {
                return out;
            }
            budget -= 1;
            if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with('.') {
                continue;
            }
            if name.contains("ample") || name.contains("library") {
                out.push(e.path());
                if name.contains("library") {
                    continue; // do not list a library's own subfolders
                }
            }
            if depth + 1 < 6 {
                queue.push_back((e.path(), depth + 1));
            }
        }
    }
    out
}

/// Every connected drive (plus `extra` folders) and whether it can be read.
pub fn drive_report(extra: &[PathBuf], products: &[(String, String)]) -> Vec<DriveAccess> {
    let roots = search_roots(extra);
    let search = search_libraries(&roots, products);
    roots
        .into_iter()
        .filter(|r| r.exists())
        .map(|r| {
            let mut d = DriveAccess { path: r.clone(), ..Default::default() };
            match std::fs::read_dir(&r) {
                Err(e) => d.error = Some(e.to_string()),
                Ok(it) => {
                    let mut dirs: Vec<PathBuf> = it
                        .flatten()
                        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                        .map(|e| e.path())
                        .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
                        .collect();
                    dirs.sort();
                    for p in &dirs {
                        match std::fs::read_dir(p) {
                            Ok(_) => d.folders_ok += 1,
                            Err(e) => {
                                d.folders_blocked += 1;
                                d.error.get_or_insert_with(|| format!("{}: {e}", p.display()));
                            }
                        }
                    }
                    d.top_folders = dirs
                        .iter()
                        .take(40)
                        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
                        .collect();
                }
            }
            d.readable = d.error.is_none();
            d.libraries = search.found.values().flatten().filter(|p| p.starts_with(&r)).cloned().collect();
            if d.readable && d.libraries.is_empty() {
                d.hints = hint_folders(&r);
            }
            d
        })
        .collect()
}

/// Touch each connected drive so macOS shows its permission prompt now,
/// rather than in the middle of an install.
pub fn touch_drives() {
    if let Ok(vols) = std::fs::read_dir("/Volumes") {
        for v in vols.flatten() {
            let p = v.path();
            if v.file_type().map(|t| !t.is_symlink()).unwrap_or(false) && is_local_volume(&p) {
                // Open a folder inside the drive: that is what macOS guards.
                if let Ok(it) = std::fs::read_dir(&p) {
                    for e in it.flatten().take(3) {
                        let _ = std::fs::read_dir(e.path());
                    }
                }
            }
        }
    }
}

/// Result of a library search.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibrarySearch {
    /// Every library folder found, per product code.
    pub found: BTreeMap<String, Vec<PathBuf>>,
    /// Folders that exist but could not be read (usually macOS privacy
    /// protection on an external drive, or a drive that is not mounted).
    pub blocked: Vec<PathBuf>,
}

/// Search folders for library folders, breadth first (shallow folders first),
/// up to 6 levels deep. Each folder searched gets its own budget, so a big
/// drive full of other samples cannot use up the search for the next one.
pub fn search_libraries(roots: &[PathBuf], products: &[(String, String)]) -> LibrarySearch {
    const MAX_DEPTH: usize = 6;
    const BUDGET_PER_ROOT: usize = 150_000; // folders, not files
    let mut res = LibrarySearch::default();
    let add = |res: &mut LibrarySearch, code: String, p: PathBuf| {
        let v = res.found.entry(code).or_default();
        if !v.contains(&p) {
            v.push(p);
        }
    };
    for r in roots {
        if let Some(code) = r.file_name().and_then(|n| library_folder_code(&n.to_string_lossy(), products)) {
            if r.is_dir() {
                add(&mut res, code, r.clone());
            }
            continue;
        }
        if let Err(e) = std::fs::read_dir(r) {
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                res.blocked.push(r.clone());
            }
            continue;
        }
        let mut budget = BUDGET_PER_ROOT;
        let mut queue: std::collections::VecDeque<(PathBuf, usize)> = [(r.clone(), 0)].into_iter().collect();
        while let Some((dir, depth)) = queue.pop_front() {
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            for e in entries.flatten() {
                let Ok(ft) = e.file_type() else { continue };
                if !ft.is_dir() {
                    continue;
                }
                if budget == 0 {
                    break;
                }
                budget -= 1;
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') || SKIP_DIRS.contains(&name.as_str()) || name.ends_with(".app") {
                    continue;
                }
                if let Some(code) = library_folder_code(&name, products) {
                    add(&mut res, code, e.path());
                } else if depth + 1 < MAX_DEPTH {
                    queue.push_back((e.path(), depth + 1));
                }
            }
        }
    }
    res
}

pub fn find_libraries(roots: &[PathBuf], products: &[(String, String)]) -> BTreeMap<String, Vec<PathBuf>> {
    search_libraries(roots, products).found
}

/// If `InstDir` points at the folder that holds the library rather than the
/// library itself, return the library folder inside it.
pub fn resolve_library_dir(inst_dir: &Path, code: &str, name: &str) -> PathBuf {
    let products = [(code.to_string(), name.to_string())];
    let own = inst_dir
        .file_name()
        .map(|n| library_folder_code(&n.to_string_lossy(), &products).is_some())
        .unwrap_or(false);
    if own {
        return inst_dir.to_path_buf();
    }
    std::fs::read_dir(inst_dir)
        .ok()
        .and_then(|it| {
            it.flatten()
                .map(|e| e.path())
                .find(|p| p.is_dir() && p.file_name().is_some_and(|n| library_folder_code(&n.to_string_lossy(), &products).is_some()))
        })
        .unwrap_or_else(|| inst_dir.to_path_buf())
}

/// Best-effort library version from files inside the library folder:
/// a file with "version" in its name, or a plist/json with a version key.
pub fn read_library_version(dir: &Path) -> Option<String> {
    use regex::Regex;
    let re = Regex::new(r"\b(\d+(?:\.\d+){1,3}|20\d{4})\b").expect("valid regex");
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in &entries {
        let name = p.file_name()?.to_string_lossy().to_ascii_lowercase();
        let small = p.metadata().map(|m| m.is_file() && m.len() < 64 * 1024).unwrap_or(false);
        if !small {
            continue;
        }
        if name.ends_with(".plist") {
            if let Ok(v) = plist::Value::from_file(p) {
                if let Some(d) = v.as_dictionary() {
                    for (k, val) in d {
                        if k.to_ascii_lowercase().contains("version") {
                            if let Some(s) = val.as_string() {
                                return Some(s.to_string());
                            }
                            if let Some(i) = val.as_signed_integer() {
                                return Some(i.to_string());
                            }
                        }
                    }
                }
            }
        }
        if name.contains("version") || name.ends_with(".json") {
            let text = std::fs::read_to_string(p).unwrap_or_default();
            if name.ends_with(".json") && !text.to_ascii_lowercase().contains("version") {
                continue;
            }
            if let Some(m) = re.find(&text) {
                return Some(m.as_str().to_string());
            }
            if name.contains("version") {
                if let Some(m) = re.find(&name) {
                    return Some(m.as_str().to_string());
                }
            }
        }
    }
    None
}

/// Point a product's plugin at a library folder. The config file is writable
/// by everyone (the Ample installer sets that), so no password is needed.
pub fn link_library(plist: &Path, dir: &Path) -> Result<()> {
    validate_library_path(dir)?;
    if !plist.exists() {
        return Err(Error::Invalid(
            "the plugin is not installed yet, so there is nothing to point at the library. Install the plugin first.".into(),
        ));
    }
    let out = std::process::Command::new("/usr/bin/plutil")
        .args(["-replace", "InstDir", "-string"])
        .arg(dir)
        .arg(plist)
        .output()
        .map_err(|source| Error::Io { path: plist.to_path_buf(), source })?;
    if !out.status.success() {
        return Err(Error::Command {
            cmd: "plutil -replace InstDir".into(),
            detail: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    Ok(())
}

/// What a library .zip turned out to contain after extraction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "path", rename_all = "lowercase")]
pub enum LibraryPayload {
    /// An installer package: run with `installer`, then point InstDir at the result.
    Pkg(PathBuf),
    /// An installer app: has to be opened so the user can pick a folder.
    App(PathBuf),
    /// A ready library folder (e.g. `ACX_Library`): copy it into place.
    Folder(PathBuf),
}

pub fn inspect_extracted(dir: &Path) -> Option<LibraryPayload> {
    find_payload(dir, 3)
}

fn find_payload(dir: &Path, depth: usize) -> Option<LibraryPayload> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            n != "__MACOSX" && !n.starts_with("._") && !n.starts_with('.')
        })
        .collect();
    entries.sort();
    let ext = |p: &Path| {
        p.extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default()
    };
    if let Some(p) = entries.iter().find(|p| matches!(ext(p).as_str(), "pkg" | "mpkg")) {
        return Some(LibraryPayload::Pkg(p.clone()));
    }
    if let Some(p) = entries.iter().find(|p| ext(p) == "app") {
        return Some(LibraryPayload::App(p.clone()));
    }
    if let Some(p) = entries.iter().find(|p| {
        p.is_dir()
            && p.file_name()
                .map(|n| crate::batch::is_library_folder_name(&n.to_string_lossy()))
                .unwrap_or(false)
    }) {
        return Some(LibraryPayload::Folder(p.clone()));
    }
    if depth == 0 {
        return None;
    }
    entries
        .iter()
        .filter(|p| p.is_dir() && ext(p).is_empty())
        .find_map(|p| find_payload(p, depth - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_rules() {
        assert!(validate_library_path(Path::new("/Volumes/Samples/Ample")).is_ok());
        assert!(validate_library_path(Path::new("/Volumes/My Drive/Ample Libs")).is_ok());
        assert!(validate_library_path(Path::new("relative/path")).is_err());
        assert!(validate_library_path(Path::new("/Volumes/Música")).is_err());
        assert!(validate_library_path(Path::new("/Volumes/A&B")).is_err());
    }

    #[test]
    fn reads_inst_plist() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("com.amplesound.ACX.inst.plist");
        // Same shape as the file inside the ACX installer.
        std::fs::write(&p, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>InstDir</key><string>NOT FOUND</string><key>SampleVersion</key><integer>10000</integer></dict></plist>").unwrap();
        let info = read_inst_plist(&p);
        assert!(info.config_present);
        assert_eq!(info.inst_dir, None);
        assert_eq!(info.sample_version, Some(10000));
        assert_eq!(read_inst_plist(&t.path().join("missing")), LibraryInfo::default());
    }

    #[test]
    fn matches_library_folders() {
        let products = vec![
            ("AGM".to_string(), "Ample Guitar M".to_string()),
            ("ABJ".to_string(), "Ample Bass J".to_string()),
            ("ABJF".to_string(), "Ample Bass JF".to_string()),
        ];
        assert_eq!(library_folder_code("AGM_Library", &products).as_deref(), Some("AGM"));
        assert_eq!(library_folder_code("agm library", &products).as_deref(), Some("AGM"));
        assert_eq!(library_folder_code("ABJF_Library", &products).as_deref(), Some("ABJF"));
        assert_eq!(library_folder_code("ABJ_Library_202609", &products).as_deref(), Some("ABJ"));
        assert_eq!(library_folder_code("Ample Guitar M Library", &products).as_deref(), Some("AGM"));
        assert_eq!(library_folder_code("AGM", &products), None);
        assert_eq!(library_folder_code("Library", &products), None);
    }

    #[test]
    fn finds_libraries_and_versions() {
        let t = tempfile::tempdir().unwrap();
        let drive = t.path().join("SampleDrive");
        std::fs::create_dir_all(drive.join("Ample/AGM_Library/Samples")).unwrap();
        std::fs::create_dir_all(drive.join("Libraries/Ample Sound/ABJ_Library")).unwrap();
        std::fs::create_dir_all(drive.join(".Spotlight-V100/AGM_Library")).unwrap();
        std::fs::write(drive.join("Ample/AGM_Library/Version.txt"), "Library build 4.1.0\n").unwrap();
        let products = vec![
            ("AGM".to_string(), "Ample Guitar M".to_string()),
            ("ABJ".to_string(), "Ample Bass J".to_string()),
        ];
        let found = find_libraries(std::slice::from_ref(&drive), &products);
        assert_eq!(found["AGM"], vec![drive.join("Ample/AGM_Library")]);
        assert_eq!(found["ABJ"].len(), 1);
        assert_eq!(read_library_version(&drive.join("Ample/AGM_Library")).as_deref(), Some("4.1.0"));
        // InstDir pointing at the parent folder still resolves to the library.
        assert_eq!(resolve_library_dir(&drive.join("Ample"), "AGM", "Ample Guitar M"), drive.join("Ample/AGM_Library"));
    }

    #[test]
    fn searches_inside_applications_folders() {
        let t = tempfile::tempdir().unwrap();
        let lib = t.path().join("Applications/Ample Sound/Libraries/AGL_Library");
        std::fs::create_dir_all(&lib).unwrap();
        let res = search_libraries(&[t.path().to_path_buf()], &[("AGL".into(), "Ample Guitar L".into())]);
        assert_eq!(res.found["AGL"], vec![lib]);
        assert!(!is_local_volume(Path::new("/Volumes/tmp-mount-DloqeI")));
    }

    #[test]
    fn deep_and_busy_drives() {
        let t = tempfile::tempdir().unwrap();
        // A drive with lots of other folders first, and the library 6 levels down.
        let busy = t.path().join("A Busy");
        for i in 0..300 {
            std::fs::create_dir_all(busy.join(format!("Kit {i}/Sub"))).unwrap();
        }
        let deep = t.path().join("B/Music/Samples/Virtual Instruments/Ample Sound/AGT_Library");
        std::fs::create_dir_all(&deep).unwrap();
        let products = vec![("AGT".to_string(), "Ample Guitar T".to_string())];
        let res = search_libraries(&[t.path().to_path_buf()], &products);
        assert_eq!(res.found["AGT"], vec![deep]);
        assert!(res.blocked.is_empty());
    }

    #[test]
    fn drive_report_shows_hints() {
        let t = tempfile::tempdir().unwrap();
        // Library named in a way we do not recognise: the report points at it.
        std::fs::create_dir_all(t.path().join("Sounds/Ample Libs/Guitar M Samples")).unwrap();
        std::fs::create_dir_all(t.path().join("Sounds/Other Library/x")).unwrap();
        let r = drive_report(&[t.path().to_path_buf()], &[("AGM".into(), "Ample Guitar M".into())]);
        let me = r.iter().find(|d| d.path == t.path()).unwrap();
        assert!(me.readable);
        assert_eq!(me.top_folders, vec!["Sounds".to_string()]);
        assert_eq!(me.folders_ok, 1);
        assert!(me.hints.iter().any(|h| h.ends_with("Ample Libs")));
        assert!(me.hints.iter().any(|h| h.ends_with("Other Library")));
    }

    #[test]
    fn inspects_payloads() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(t.path().join("__MACOSX/x.pkg")).unwrap();
        std::fs::create_dir_all(t.path().join("ACX Library Installer/ACX_Library/Samples")).unwrap();
        assert_eq!(
            inspect_extracted(t.path()),
            Some(LibraryPayload::Folder(t.path().join("ACX Library Installer/ACX_Library")))
        );
        // Newer (Ample China 4.1) libraries carry a date in the folder name.
        let t2 = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(t2.path().join("ACDD_Library_202609/Samples")).unwrap();
        assert_eq!(
            inspect_extracted(t2.path()),
            Some(LibraryPayload::Folder(t2.path().join("ACDD_Library_202609")))
        );
        std::fs::write(t.path().join("ACX Library Installer/Install.pkg"), b"").unwrap();
        assert_eq!(
            inspect_extracted(t.path()),
            Some(LibraryPayload::Pkg(t.path().join("ACX Library Installer/Install.pkg")))
        );
    }
}
