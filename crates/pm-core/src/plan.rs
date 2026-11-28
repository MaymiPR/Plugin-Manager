//! Turn "install these products" into batch steps, for any brand.
//!
//! Everything here runs as the normal user (no password yet): unzipping,
//! reading the package's choices and unpacking it to see which plugin bundles
//! it contains and where they go. The returned `Step`s are what later runs as
//! root.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::ample;
use crate::batch::{Op, Step};
use crate::error::IoContext;
use crate::library::{self, LibraryPayload};
use crate::pkg::{self, ChoiceInfo, PkgBundle};
use crate::settings::{PluginScope, VendorSettings, AMPLE};
use crate::{Error, Format, Result};

/// Used when `installer -showChoiceChangesXML` is unavailable for an Ample package.
const AMPLE_FALLBACK_CHOICES: [&str; 5] = [
    "installAU",
    "installVST",
    "installVST3",
    "installAAX",
    "installRectanglesVST3",
];

pub const DEFAULT_LIBRARY_ROOT: &str = "/Users/Shared/Ample Sound Libraries";

/// Folder a product's library goes into (its own `XXX_Library` folder is created inside).
pub fn library_root(vs: &VendorSettings, code: &str) -> PathBuf {
    vs.library_dir_for(code)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_LIBRARY_ROOT))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub vendor: String,
    pub code: String,
    pub name: String,
    /// Downloaded plugin installer: a .pkg, or a .zip/.dmg holding one.
    pub plugin_pkg: Option<PathBuf>,
    /// Sonnox: the separate Pro Tools HDX (AAX DSP) installer.
    pub dsp_pkg: Option<PathBuf>,
    pub library_zip: Option<PathBuf>,
    /// The downloads are the user's own files (Install from file): copy, never move or delete.
    #[serde(default)]
    pub user_files: bool,
    /// Delete a library zip as soon as it is unpacked (saves disk space).
    #[serde(default)]
    pub delete_unpacked_zips: bool,
}

/// Something that needs the user after the batch (cannot be done silently).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FollowUp {
    OpenLibraryInstaller { code: String, app: PathBuf, library_dir: PathBuf },
}

/// A library installed by Ample's own package: once it succeeds, find it on
/// the drive and point the plugin at it (done as the user, no password).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkAfter {
    pub code: String,
    pub name: String,
    pub drive: PathBuf,
}

#[derive(Debug, Default)]
pub struct Plan {
    pub steps: Vec<Step>,
    pub follow_ups: Vec<FollowUp>,
    pub notes: Vec<String>,
    pub link_after: Vec<LinkAfter>,
}

/// Put an installer where the administrator helper can read it. macOS does
/// not let it read your Downloads folder or external drives, but it can read
/// the app's own working folder. Same-disk moves are instant; your own files
/// (Install from file) are copied, never moved.
pub fn stage_for_root(file: &Path, work: &Path, copy: bool) -> Result<PathBuf> {
    if file.starts_with(work) {
        return Ok(file.to_path_buf());
    }
    std::fs::create_dir_all(work).at(work)?;
    let dest = work.join(file.file_name().ok_or_else(|| Error::Invalid(format!("bad file {}", file.display())))?);
    if dest.exists() {
        let _ = if dest.is_dir() { std::fs::remove_dir_all(&dest) } else { std::fs::remove_file(&dest) };
    }
    if !copy && std::fs::rename(file, &dest).is_ok() {
        return Ok(dest);
    }
    // Different disk, a bundle-style .pkg folder, or a file to keep: copy.
    let out = Command::new("/usr/bin/ditto").arg(file).arg(&dest).output().at("/usr/bin/ditto")?;
    if !out.status.success() {
        return Err(Error::Command {
            cmd: "ditto".into(),
            detail: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    if !copy {
        let _ = std::fs::remove_file(file);
    }
    Ok(dest)
}

fn owner_for(dir: &Path) -> Option<String> {
    let home = dirs::home_dir()?;
    if dir.starts_with(&home) || !dir.starts_with("/Library") {
        std::env::var("USER").ok()
    } else {
        None
    }
}

pub fn extract_zip(zip: &Path, dest: &Path) -> Result<()> {
    if dest.exists() {
        std::fs::remove_dir_all(dest).at(dest)?;
    }
    std::fs::create_dir_all(dest).at(dest)?;
    let out = Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(zip)
        .arg(dest)
        .output()
        .at("/usr/bin/ditto")?;
    if !out.status.success() {
        return Err(Error::Command {
            cmd: "ditto -x -k".into(),
            detail: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    Ok(())
}

/// The .pkg to run for a download (unzipping or mounting it if needed),
/// always inside `work` so the administrator helper can read it.
fn package_for(download: &Path, work: &Path, tag: &str, user_file: bool) -> Result<PathBuf> {
    let ext = download
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "pkg" | "mpkg" => stage_for_root(download, work, user_file),
        "zip" => {
            let dir = work.join(format!("{tag}-unzipped"));
            extract_zip(download, &dir)?;
            pkg::locate_pkg(&dir, work)
        }
        "dmg" => {
            let dir = work.join(format!("{tag}-dmg"));
            std::fs::create_dir_all(&dir).at(&dir)?;
            std::fs::copy(download, dir.join("installer.dmg")).at(&dir)?;
            pkg::locate_pkg(&dir, work)
        }
        _ => Err(Error::Invalid(format!("unknown installer type: {}", download.display()))),
    }
}

/// Read a package (as the user) and plan its steps.
pub fn plan_package(
    job: &Job,
    download: &Path,
    vs: &VendorSettings,
    pre_existing: &BTreeSet<PathBuf>,
    work: &Path,
    tag: &str,
    plan: &mut Plan,
) -> Result<()> {
    std::fs::create_dir_all(work).at(work)?;
    let pkg_path = package_for(download, work, tag, job.user_files)?;
    let info = pkg::show_choices(&pkg_path).unwrap_or_else(|_| {
        if job.vendor == AMPLE {
            ChoiceInfo {
                ids: AMPLE_FALLBACK_CHOICES.iter().map(|s| s.to_string()).collect(),
                locked: ["installVST3".to_string()].into_iter().collect(),
            }
        } else {
            ChoiceInfo::default()
        }
    });
    let expanded = work.join(format!("{tag}-expanded"));
    pkg::expand_full(&pkg_path, &expanded)?;
    let bundles = pkg::find_bundles(&expanded);
    if bundles.is_empty() {
        plan.notes.push(format!("{}: no plugin bundles found in the installer", job.name));
    }
    plan_package_steps(job, &pkg_path, &info, &bundles, vs, pre_existing, work, tag, plan)
}

/// The steps for one package, from what is known about it. No system calls
/// except writing the choices file.
#[allow(clippy::too_many_arguments)]
pub fn plan_package_steps(
    job: &Job,
    pkg_path: &Path,
    info: &ChoiceInfo,
    bundles: &[PkgBundle],
    vs: &VendorSettings,
    pre_existing: &BTreeSet<PathBuf>,
    work: &Path,
    tag: &str,
    plan: &mut Plan,
) -> Result<()> {
    let standard = vs.all_standard();

    // In custom mode the package installs only its support files; we place
    // the bundles ourselves.
    let pkg_formats: BTreeSet<Format> = if standard { vs.formats.clone() } else { BTreeSet::new() };
    let choices = pkg::plan_choices(info, &pkg_formats, vs.install_standalone);
    let choices_path = if choices.is_empty() {
        None
    } else {
        let p = work.join(format!("{tag}.choices.xml"));
        std::fs::write(&p, pkg::choice_changes_xml(&choices)).at(&p)?;
        Some(p)
    };
    plan.steps.push(Step {
        label: format!("{}: install", job.name),
        product: job.code.clone(),
        op: Op::InstallPkg { pkg: pkg_path.to_path_buf(), choices: choices_path, target: None },
    });

    if !standard {
        for f in &vs.formats {
            let mine: Vec<&PkgBundle> = bundles.iter().filter(|b| b.format == *f).collect();
            if mine.is_empty() {
                plan.notes.push(format!("{}: the installer has no {} version", job.name, f.label()));
            }
            let dest = vs.target_dir(*f);
            for b in mine {
                plan.steps.push(Step {
                    label: format!("{}: {} to {}", job.name, f.label(), dest.display()),
                    product: job.code.clone(),
                    op: Op::CopyBundle { src: b.src.clone(), owner: owner_for(&dest), dest_dir: dest.clone() },
                });
            }
        }
    }

    // Packages may install formats the user did not choose (Ample's VST3 is
    // locked; some packages have no per-format choices at all). Remove what
    // the user did not ask for, but never a copy that was already there
    // before this batch.
    for b in bundles {
        let keep_here = vs.formats.contains(&b.format) && vs.target_dir(b.format) == b.format.system_dir();
        if !keep_here && !pre_existing.contains(&b.installed_path) {
            plan.steps.push(Step {
                label: format!("{}: remove unwanted {}", job.name, b.format.label()),
                product: job.code.clone(),
                op: Op::RemoveBundle { path: b.installed_path.clone() },
            });
        }
    }
    Ok(())
}

/// Library steps for one Ample product. Unzips into `work` first (as the user).
///
/// Ample's library zips hold a package that installs into
/// `Applications/Ample Sound/<CODE>/` on the drive you choose, like picking a
/// disk in Ample's installer. The drive comes from the library folder setting.
pub fn plan_library(job: &Job, zip: &Path, vs: &VendorSettings, work: &Path, plan: &mut Plan) -> Result<()> {
    let code = &job.code;
    let root = library_root(vs, code);
    library::validate_library_path(&root)?;
    let drive = crate::batch::volume_of(&root);

    let staging = work.join(format!("{code}-library"));
    extract_zip(zip, &staging)?;
    if job.delete_unpacked_zips && !job.user_files {
        let _ = std::fs::remove_file(zip);
    }

    match library::inspect_extracted(&staging) {
        Some(LibraryPayload::Pkg(p)) => {
            plan.steps.push(Step {
                label: format!("{}: install library on {}", job.name, drive_label(&drive)),
                product: code.clone(),
                op: Op::InstallPkg { pkg: p, choices: None, target: Some(drive.clone()) },
            });
            plan.link_after.push(LinkAfter { code: code.clone(), name: job.name.clone(), drive });
        }
        Some(LibraryPayload::Folder(folder)) => {
            // A ready folder: move it as the user (the app may write to your
            // drives; the helper may not), then point the plugin at it.
            std::fs::create_dir_all(&root).at(&root)?;
            let dest = root.join(folder.file_name().expect("folder has a name"));
            if dest.exists() {
                std::fs::remove_dir_all(&dest).at(&dest)?;
            }
            if std::fs::rename(&folder, &dest).is_err() {
                let out = Command::new("/usr/bin/ditto").arg(&folder).arg(&dest).output().at("/usr/bin/ditto")?;
                if !out.status.success() {
                    return Err(Error::Invalid(format!("could not copy the library to {}", root.display())));
                }
            }
            plan.steps.push(Step {
                label: format!("{}: point plugin at library", job.name),
                product: code.clone(),
                op: Op::SetInstDir { plist: ample::inst_plist_path(code), dir: dest },
            });
        }
        Some(LibraryPayload::App(app)) => plan.follow_ups.push(FollowUp::OpenLibraryInstaller {
            code: code.clone(),
            app,
            library_dir: root,
        }),
        None => {
            return Err(Error::Invalid(format!(
                "{}: could not find a library inside {}",
                job.name,
                zip.display()
            )))
        }
    }
    Ok(())
}

fn drive_label(drive: &Path) -> String {
    if drive == Path::new("/") {
        "this Mac".into()
    } else {
        drive.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
    }
}

/// After a library package installed: find it on the drive and point the
/// plugin at it. Runs as the user.
pub fn link_installed_library(l: &LinkAfter) -> Result<PathBuf> {
    let base = l.drive.join("Applications/Ample Sound").join(&l.code);
    let products = [(l.code.clone(), l.name.clone())];
    let found = library::search_libraries(&[base.clone(), l.drive.join("Applications/Ample Sound")], &products);
    let dir = found
        .found
        .get(&l.code)
        .and_then(|v| v.first().cloned())
        .ok_or_else(|| Error::Invalid(format!("installed, but no library folder found in {}", base.display())))?;
    library::link_library(&ample::inst_plist_path(&l.code), &dir)?;
    Ok(dir)
}

/// Plan a whole batch: all plugins first (they create the configs the library
/// step writes into), then all libraries.
pub fn plan_batch(jobs: &[Job], vs: &VendorSettings, pre_existing: &BTreeSet<PathBuf>, work: &Path) -> Plan {
    let mut plan = Plan::default();
    let dsp_settings = VendorSettings {
        formats: [Format::Aax].into_iter().collect(),
        plugin_scope: PluginScope::System,
        ..vs.clone()
    };
    for job in jobs {
        let packages = [
            (job.plugin_pkg.as_ref(), vs, format!("{}-plugin", job.code)),
            (job.dsp_pkg.as_ref(), &dsp_settings, format!("{}-dsp", job.code)),
        ];
        for (download, settings, tag) in packages {
            if let Some(d) = download {
                if let Err(e) = plan_package(job, d, settings, pre_existing, work, &tag, &mut plan) {
                    plan.notes.push(format!("{}: {e}", job.name));
                }
            }
        }
    }
    for job in jobs {
        if let Some(zip) = &job.library_zip {
            if let Err(e) = plan_library(job, zip, vs, work, &mut plan) {
                plan.notes.push(format!("{}: {e}", job.name));
            }
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_installers_for_the_helper() {
        let t = tempfile::tempdir().unwrap();
        let dl = t.path().join("Downloads/AGM.pkg");
        std::fs::create_dir_all(dl.parent().unwrap()).unwrap();
        std::fs::write(&dl, b"pkg").unwrap();
        let work = t.path().join("work");
        // Downloads are moved.
        let staged = stage_for_root(&dl, &work, false).unwrap();
        assert_eq!(staged, work.join("AGM.pkg"));
        assert!(!dl.exists() && staged.exists());
        // Your own files are copied (needs ditto, i.e. macOS).
        if Path::new("/usr/bin/ditto").exists() {
            let mine = t.path().join("Mine.pkg");
            std::fs::write(&mine, b"x").unwrap();
            stage_for_root(&mine, &work, true).unwrap();
            assert!(mine.exists());
        }
    }

    fn job(vendor: &str, code: &str) -> Job {
        Job {
            vendor: vendor.into(),
            code: code.into(),
            name: code.into(),
            plugin_pkg: None,
            dsp_pkg: None,
            library_zip: None,
            user_files: false,
            delete_unpacked_zips: false,
        }
    }

    fn bundle(f: Format, path: &str) -> PkgBundle {
        PkgBundle { format: f, src: format!("/tmp/x/{path}").into(), installed_path: path.into() }
    }

    fn removed(plan: &Plan) -> Vec<PathBuf> {
        plan.steps
            .iter()
            .filter_map(|s| match &s.op {
                Op::RemoveBundle { path } => Some(path.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn ample_standard_install() {
        let t = tempfile::tempdir().unwrap();
        let vs = VendorSettings { formats: [Format::Au].into_iter().collect(), ..Default::default() };
        let info = ChoiceInfo {
            ids: AMPLE_FALLBACK_CHOICES.iter().map(|s| s.to_string()).collect(),
            locked: ["installVST3".to_string()].into_iter().collect(),
        };
        let bundles = vec![
            bundle(Format::Au, "/Library/Audio/Plug-Ins/Components/ACX.component"),
            bundle(Format::Vst3, "/Library/Audio/Plug-Ins/VST3/ACX.vst3"),
            bundle(Format::Vst2, "/Library/Audio/Plug-Ins/VST/ACX.vst"),
        ];
        // An old VST2 is already there and must be left alone.
        let pre: BTreeSet<PathBuf> = [PathBuf::from("/Library/Audio/Plug-Ins/VST/ACX.vst")].into_iter().collect();
        let mut plan = Plan::default();
        plan_package_steps(&job(AMPLE, "ACX"), Path::new("/tmp/ACX.pkg"), &info, &bundles, &vs, &pre, t.path(), "ACX", &mut plan).unwrap();

        assert!(matches!(plan.steps[0].op, Op::InstallPkg { .. }));
        assert_eq!(removed(&plan), vec![PathBuf::from("/Library/Audio/Plug-Ins/VST3/ACX.vst3")]);
        let xml = std::fs::read_to_string(t.path().join("ACX.choices.xml")).unwrap();
        assert!(!xml.contains("installVST3")); // locked, never changed
        assert!(xml.contains("installAAX"));
    }

    #[test]
    fn sonnox_package_without_choices_custom_vst3() {
        let t = tempfile::tempdir().unwrap();
        let mut vs = VendorSettings {
            formats: [Format::Vst3].into_iter().collect(),
            plugin_scope: PluginScope::Custom,
            ..Default::default()
        };
        vs.custom_dirs.insert(Format::Vst3, "/Volumes/Plugins/VST3".into());
        let bundles = vec![
            bundle(Format::Au, "/Library/Audio/Plug-Ins/Components/Oxford Inflator.component"),
            bundle(Format::Vst3, "/Library/Audio/Plug-Ins/VST3/Sonnox/Oxford Inflator.vst3"),
            bundle(Format::Aax, "/Library/Application Support/Avid/Audio/Plug-Ins/Oxford Inflator.aaxplugin"),
        ];
        let mut plan = Plan::default();
        plan_package_steps(
            &job("sonnox", "oxford-inflator"),
            Path::new("/tmp/i.pkg"),
            &ChoiceInfo::default(),
            &bundles,
            &vs,
            &BTreeSet::new(),
            t.path(),
            "inf",
            &mut plan,
        )
        .unwrap();
        // No choices file when the package has no choices.
        assert!(matches!(&plan.steps[0].op, Op::InstallPkg { choices: None, target: None, .. }));
        // VST3 copied to the custom folder.
        assert!(plan.steps.iter().any(|s| matches!(&s.op,
            Op::CopyBundle { dest_dir, .. } if dest_dir == Path::new("/Volumes/Plugins/VST3"))));
        // Everything the package dropped in system folders is removed again.
        assert_eq!(removed(&plan).len(), 3);
    }
}
