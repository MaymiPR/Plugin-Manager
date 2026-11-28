//! Working with vendor .pkg installers: choosing formats and pulling bundles out.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::error::IoContext;
use crate::{Error, Format, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceKind {
    Format(Format),
    Standalone,
    /// Support files, configs, uninstallers: always left as the vendor set them.
    Other,
}

/// Guess what a choice installs from its identifier. Works for Ample
/// (`installAU`, `installVST3`, `installRectanglesVST3`) and common naming
/// used by other vendors (`com.sonnox.inflator.aax`, `..._component`).
pub fn classify_choice(id: &str) -> ChoiceKind {
    let l = id.to_ascii_lowercase();
    if l.contains("rectangles") || l.contains("standalone") || l.ends_with("app") {
        return ChoiceKind::Standalone;
    }
    if l.contains("vst3") {
        return ChoiceKind::Format(Format::Vst3);
    }
    if l.contains("aax") {
        return ChoiceKind::Format(Format::Aax);
    }
    if l.contains("vst") {
        return ChoiceKind::Format(Format::Vst2);
    }
    let tail = l
        .rsplit(['.', '_', '-'])
        .next()
        .unwrap_or(&l)
        .trim_start_matches("install");
    if tail == "au" || l.contains("audiounit") || l.contains("component") {
        return ChoiceKind::Format(Format::Au);
    }
    ChoiceKind::Other
}

/// The selections to apply: wanted formats on, others off. "Other" choices are
/// not touched so vendor defaults (support files, configs) still install.
pub fn plan_choices(
    info: &ChoiceInfo,
    wanted: &BTreeSet<Format>,
    standalone: bool,
) -> Vec<(String, bool)> {
    info.ids
        .iter()
        .filter(|id| !info.locked.contains(*id))
        .filter_map(|id| match classify_choice(id) {
            ChoiceKind::Format(f) => Some((id.clone(), wanted.contains(&f))),
            ChoiceKind::Standalone => Some((id.clone(), standalone)),
            ChoiceKind::Other => None,
        })
        .collect()
}

/// A choice-changes file for `installer -applyChoiceChangesXML`.
pub fn choice_changes_xml(changes: &[(String, bool)]) -> String {
    let arr: Vec<plist::Value> = changes
        .iter()
        .map(|(id, on)| {
            let mut d = plist::Dictionary::new();
            d.insert("attributeSetting".into(), plist::Value::Integer((*on as i64).into()));
            d.insert("choiceAttribute".into(), "selected".into());
            d.insert("choiceIdentifier".into(), id.as_str().into());
            plist::Value::Dictionary(d)
        })
        .collect();
    let mut buf = Vec::new();
    plist::Value::Array(arr)
        .to_writer_xml(&mut buf)
        .expect("writing to a Vec cannot fail");
    String::from_utf8(buf).expect("plist XML is UTF-8")
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChoiceInfo {
    pub ids: Vec<String>,
    /// Choices the package locks (`enabled="false"`, like Ample's VST3).
    /// We never try to change these; unwanted results are removed afterwards.
    pub locked: BTreeSet<String>,
}

/// Parse `installer -showChoiceChangesXML` output: one entry per choice and
/// attribute (`visible`, `enabled`, `selected`).
pub fn parse_choice_info(xml: &[u8]) -> Result<ChoiceInfo> {
    let v = plist::Value::from_reader(std::io::Cursor::new(xml)).map_err(|source| Error::Plist {
        path: PathBuf::from("<installer output>"),
        source,
    })?;
    let mut info = ChoiceInfo::default();
    for d in v.as_array().into_iter().flatten().filter_map(|i| i.as_dictionary()) {
        let Some(id) = d.get("choiceIdentifier").and_then(|v| v.as_string()) else {
            continue;
        };
        if !info.ids.iter().any(|x| x == id) {
            info.ids.push(id.to_string());
        }
        let attr = d.get("choiceAttribute").and_then(|v| v.as_string());
        let setting = d.get("attributeSetting").and_then(|v| {
            v.as_boolean()
                .or_else(|| v.as_signed_integer().map(|i| i != 0))
        });
        if attr == Some("enabled") && setting == Some(false) {
            info.locked.insert(id.to_string());
        }
    }
    Ok(info)
}

pub fn parse_choice_ids(xml: &[u8]) -> Result<Vec<String>> {
    parse_choice_info(xml).map(|i| i.ids)
}

/// Ask macOS which choices a package has. Does not need admin rights.
pub fn show_choices(pkg: &Path) -> Result<ChoiceInfo> {
    let out = Command::new("/usr/sbin/installer")
        .arg("-showChoiceChangesXML")
        .arg("-pkg")
        .arg(pkg)
        .output()
        .at("/usr/sbin/installer")?;
    if !out.status.success() {
        return Err(Error::Command {
            cmd: "installer -showChoiceChangesXML".into(),
            detail: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    parse_choice_info(&out.stdout)
}

/// Unpack a .pkg (including payloads) without installing it. No admin rights needed.
pub fn expand_full(pkg: &Path, dest: &Path) -> Result<()> {
    if dest.exists() {
        std::fs::remove_dir_all(dest).at(dest)?;
    }
    let out = Command::new("/usr/sbin/pkgutil")
        .arg("--expand-full")
        .arg(pkg)
        .arg(dest)
        .output()
        .at("/usr/sbin/pkgutil")?;
    if !out.status.success() {
        return Err(Error::Command {
            cmd: "pkgutil --expand-full".into(),
            detail: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    Ok(())
}

/// A plugin bundle inside an unpacked package, and where the package would put it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct PkgBundle {
    pub format: Format,
    pub src: PathBuf,
    pub installed_path: PathBuf,
}

fn install_location(component: &Path) -> PathBuf {
    let info = std::fs::read_to_string(component.join("PackageInfo")).unwrap_or_default();
    let loc = info
        .split("install-location=\"")
        .nth(1)
        .and_then(|r| r.split('"').next())
        .filter(|l| l.starts_with('/'))
        .unwrap_or("/");
    PathBuf::from(loc)
}

fn walk_payload(dir: &Path, rel: &Path, depth: usize, out: &mut Vec<(Format, PathBuf, PathBuf)>) {
    let Ok(items) = std::fs::read_dir(dir) else {
        return;
    };
    for i in items.flatten() {
        let p = i.path();
        if !p.is_dir() {
            continue;
        }
        let name = i.file_name();
        let rel_p = rel.join(&name);
        let ext = p.extension().map(|e| e.to_string_lossy().to_string());
        if let Some(f) = ext.as_deref().and_then(Format::from_extension) {
            out.push((f, p, rel_p));
        } else if ext.is_none() && depth > 0 {
            walk_payload(&p, &rel_p, depth - 1, out);
        }
    }
}

/// Plugin bundles inside a package unpacked with `expand_full`, e.g.
/// `installVST3.pkg/Payload/ACX.vst3` or `Inflator.pkg/Payload/Sonnox/Oxford Inflator.vst3`.
pub fn find_bundles(expanded: &Path) -> Vec<PkgBundle> {
    let mut components: Vec<PathBuf> = vec![expanded.to_path_buf()];
    if let Ok(entries) = std::fs::read_dir(expanded) {
        components.extend(entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
    }
    let mut out = Vec::new();
    for c in components {
        let payload = c.join("Payload");
        if !payload.is_dir() {
            continue;
        }
        let loc = install_location(&c);
        let mut found = Vec::new();
        walk_payload(&payload, Path::new(""), 4, &mut found);
        for (format, src, rel) in found {
            out.push(PkgBundle { format, src, installed_path: loc.join(rel) });
        }
    }
    out.sort();
    out.dedup_by(|a, b| a.installed_path == b.installed_path);
    out
}

/// After unzipping a download, find the installer package in it. A disk image
/// is mounted read-only and its package copied out.
pub fn locate_pkg(extracted: &Path, work: &Path) -> Result<PathBuf> {
    fn find(dir: &Path, exts: &[&str], depth: usize) -> Option<PathBuf> {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in &entries {
            let n = p.file_name()?.to_string_lossy().to_string();
            if n.starts_with('.') || n == "__MACOSX" {
                continue;
            }
            let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if exts.contains(&ext.as_str()) {
                return Some(p.clone());
            }
        }
        if depth == 0 {
            return None;
        }
        entries
            .iter()
            .filter(|p| p.is_dir() && p.extension().is_none())
            .find_map(|p| find(p, exts, depth - 1))
    }
    if let Some(p) = find(extracted, &["pkg", "mpkg"], 3) {
        return Ok(p);
    }
    let Some(dmg) = find(extracted, &["dmg"], 3) else {
        return Err(Error::Invalid(format!("no installer package found in {}", extracted.display())));
    };
    let mount = work.join("dmg-mount");
    std::fs::create_dir_all(&mount).at(&mount)?;
    let attach = Command::new("/usr/bin/hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-mountpoint"])
        .arg(&mount)
        .arg(&dmg)
        .output()
        .at("/usr/bin/hdiutil")?;
    if !attach.status.success() {
        return Err(Error::Command {
            cmd: "hdiutil attach".into(),
            detail: String::from_utf8_lossy(&attach.stderr).trim().to_string(),
        });
    }
    let result = match find(&mount, &["pkg", "mpkg"], 2) {
        Some(pkg) => {
            let dest = work.join(pkg.file_name().expect("has name"));
            let cp = Command::new("/usr/bin/ditto").arg(&pkg).arg(&dest).status().at("/usr/bin/ditto")?;
            if cp.success() {
                Ok(dest)
            } else {
                Err(Error::Invalid("could not copy the package out of the disk image".into()))
            }
        }
        None => Err(Error::Invalid(format!("no installer package inside {}", dmg.display()))),
    };
    let _ = Command::new("/usr/bin/hdiutil").args(["detach", "-quiet"]).arg(&mount).status();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const AMPLE_IDS: [&str; 9] = [
        "installAU",
        "installVST",
        "installVST3",
        "installAAX",
        "installRectanglesVST3",
        "installActivationManager3",
        "installUninstaller",
        "installSupportFiles",
        "installConfigs",
    ];

    #[test]
    fn classifies_ample_choices() {
        use ChoiceKind::*;
        let kinds: Vec<_> = AMPLE_IDS.iter().map(|i| classify_choice(i)).collect();
        assert_eq!(
            kinds,
            vec![
                Format(crate::Format::Au),
                Format(crate::Format::Vst2),
                Format(crate::Format::Vst3),
                Format(crate::Format::Aax),
                Standalone,
                Other,
                Other,
                Other,
                Other
            ]
        );
    }

    #[test]
    fn classifies_other_vendor_styles() {
        assert_eq!(classify_choice("com.sonnox.inflator.aax"), ChoiceKind::Format(Format::Aax));
        assert_eq!(classify_choice("com.vendor.plug.component"), ChoiceKind::Format(Format::Au));
        assert_eq!(classify_choice("vendor_presets"), ChoiceKind::Other);
    }

    #[test]
    fn plans_and_writes_xml() {
        let info = ChoiceInfo {
            ids: AMPLE_IDS.iter().map(|s| s.to_string()).collect(),
            locked: Default::default(),
        };
        let wanted = [Format::Au, Format::Vst3].into_iter().collect();
        let plan = plan_choices(&info, &wanted, false);
        assert_eq!(
            plan,
            vec![
                ("installAU".into(), true),
                ("installVST".into(), false),
                ("installVST3".into(), true),
                ("installAAX".into(), false),
                ("installRectanglesVST3".into(), false),
            ]
        );
        let xml = choice_changes_xml(&plan);
        assert!(xml.contains("<string>installAAX</string>"));
        // Round trip through the parser used for installer output.
        assert_eq!(parse_choice_ids(xml.as_bytes()).unwrap().len(), 5);
    }

    #[test]
    fn skips_locked_choices() {
        // Shape of `installer -showChoiceChangesXML` output for a locked VST3 choice.
        let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><array>
<dict><key>attributeSetting</key><true/><key>choiceAttribute</key><string>visible</string><key>choiceIdentifier</key><string>installVST3</string></dict>
<dict><key>attributeSetting</key><false/><key>choiceAttribute</key><string>enabled</string><key>choiceIdentifier</key><string>installVST3</string></dict>
<dict><key>attributeSetting</key><integer>1</integer><key>choiceAttribute</key><string>selected</string><key>choiceIdentifier</key><string>installVST3</string></dict>
<dict><key>attributeSetting</key><integer>1</integer><key>choiceAttribute</key><string>selected</string><key>choiceIdentifier</key><string>installAAX</string></dict>
</array></plist>"#;
        let info = parse_choice_info(xml).unwrap();
        assert_eq!(info.ids, vec!["installVST3".to_string(), "installAAX".to_string()]);
        assert!(info.locked.contains("installVST3"));
        let plan = plan_choices(&info, &BTreeSet::new(), false);
        assert_eq!(plan, vec![("installAAX".to_string(), false)]);
    }

    #[test]
    fn finds_bundles_in_expanded_pkg() {
        let t = tempfile::tempdir().unwrap();
        let mk = |comp: &str, loc: &str, rel: &str| {
            let c = t.path().join(comp);
            std::fs::create_dir_all(c.join("Payload").join(rel)).unwrap();
            std::fs::write(c.join("PackageInfo"), format!("<pkg-info install-location=\"{loc}\" auth=\"root\">")).unwrap();
        };
        // Ample style: bundle at the payload root.
        mk("installAU.pkg", "/Library/Audio/Plug-Ins/Components", "ACX.component");
        // Sonnox style: bundle inside a vendor subfolder.
        mk("Inflator.pkg", "/Library/Audio/Plug-Ins/VST3", "Sonnox/Oxford Inflator.vst3");
        mk("installSupportFiles.pkg", "/Applications", "Ample Sound/ACX/Riffs");
        let b = find_bundles(t.path());
        assert_eq!(b.len(), 2);
        let au = b.iter().find(|x| x.format == Format::Au).unwrap();
        assert_eq!(au.installed_path, PathBuf::from("/Library/Audio/Plug-Ins/Components/ACX.component"));
        let v3 = b.iter().find(|x| x.format == Format::Vst3).unwrap();
        assert_eq!(v3.installed_path, PathBuf::from("/Library/Audio/Plug-Ins/VST3/Sonnox/Oxford Inflator.vst3"));
    }

    #[test]
    fn locates_pkg_in_zip_folder() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(t.path().join("__MACOSX/x.pkg")).unwrap();
        std::fs::create_dir_all(t.path().join("Oxford Inflator/Oxford_Inflator_Native.pkg")).unwrap();
        let p = locate_pkg(t.path(), t.path()).unwrap();
        assert!(p.ends_with("Oxford Inflator/Oxford_Inflator_Native.pkg"));
    }
}
