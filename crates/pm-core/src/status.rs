//! Combine "what the account offers" with "what is on this Mac" into the rows the UI shows.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::ample::{self, AmpleProduct, Family};
use crate::library::{self, LibraryInfo};
use crate::scan::InstalledBundle;
use crate::state::InstalledRecord;
use crate::{version, Format};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginState {
    NotInstalled,
    UpToDate,
    UpdateAvailable,
    /// Installed but some wanted formats are missing.
    MissingFormats,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryState {
    NotInstalled,
    UpToDate,
    UpdateAvailable,
    /// Installed outside this app, so we cannot tell which build it is.
    InstalledUnknownBuild,
    /// The plugin points at a folder that no longer exists (e.g. drive unplugged).
    Missing,
    /// A library folder was found (e.g. on an external drive) but the plugin
    /// is not pointing at it. "Link" fixes that.
    FoundNotLinked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormatInstall {
    pub format: Format,
    pub version: Option<String>,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductStatus {
    pub code: String,
    pub name: String,
    pub family: Family,
    pub family_label: String,
    pub owned: bool,
    pub latest_version: Option<String>,
    pub installed_version: Option<String>,
    pub installed: Vec<FormatInstall>,
    pub missing_formats: Vec<Format>,
    pub plugin_state: PluginState,
    pub library_state: LibraryState,
    pub library_path: Option<PathBuf>,
    /// Every library folder found for this product (drives, your folders).
    pub library_found: Vec<PathBuf>,
    /// Version read from inside the library folder, when it has one.
    pub library_version: Option<String>,
    /// `SampleVersion` from the plugin's config.
    pub sample_version: Option<i64>,
    /// Latest library build on the account (from the zip name, e.g. "202609").
    pub library_build: Option<String>,
    pub updated_on: Option<String>,
    pub needs_action: bool,
    /// Download links (for showing download sizes).
    pub plugin_url: Option<String>,
    pub library_url: Option<String>,
}

pub fn ample_status(
    p: &AmpleProduct,
    bundles: &[InstalledBundle],
    lib: &LibraryInfo,
    found: &[PathBuf],
    record: Option<&InstalledRecord>,
    wanted: &BTreeSet<Format>,
) -> ProductStatus {
    let mine: Vec<&InstalledBundle> = bundles
        .iter()
        .filter(|b| {
            b.bundle_id
                .as_deref()
                .and_then(ample::code_from_bundle_id)
                .map(|c| c == p.code)
                .unwrap_or(b.stem == p.code)
        })
        .collect();

    let installed: Vec<FormatInstall> = mine
        .iter()
        .map(|b| FormatInstall {
            format: b.format,
            version: b.version.clone(),
            path: b.path.clone(),
        })
        .collect();

    // The oldest installed copy decides whether an update is needed.
    let installed_version = installed
        .iter()
        .filter_map(|i| i.version.clone())
        .min_by(|a, b| version::compare(a, b));

    let latest = p.mac_plugin.as_ref().and_then(|f| f.version.clone());
    let have: BTreeSet<Format> = installed.iter().map(|i| i.format).collect();
    let missing_formats: Vec<Format> = if installed.is_empty() {
        Vec::new()
    } else {
        wanted.difference(&have).copied().collect()
    };

    let plugin_state = match (&installed_version, &latest) {
        _ if installed.is_empty() => PluginState::NotInstalled,
        (Some(i), Some(l)) if version::is_newer(l, i) => PluginState::UpdateAvailable,
        _ if !missing_formats.is_empty() => PluginState::MissingFormats,
        _ => PluginState::UpToDate,
    };

    let latest_lib = p.library.as_ref().map(|l| l.file_name.as_str());
    let linked = lib
        .inst_dir
        .as_ref()
        .filter(|_| lib.inst_dir_exists)
        .map(|d| library::resolve_library_dir(d, &p.code, &p.name));
    let (library_state, library_path) = match (&linked, &lib.inst_dir, found.first()) {
        (Some(dir), _, _) => {
            let state = match (record.and_then(|r| r.library_file.as_deref()), latest_lib) {
                (Some(had), Some(now)) if had != now => LibraryState::UpdateAvailable,
                (Some(_), _) => LibraryState::UpToDate,
                (None, _) => LibraryState::InstalledUnknownBuild,
            };
            (state, Some(dir.clone()))
        }
        (None, _, Some(f)) => (LibraryState::FoundNotLinked, Some(f.clone())),
        (None, Some(d), None) => (LibraryState::Missing, Some(d.clone())),
        (None, None, None) => (LibraryState::NotInstalled, None),
    };
    let library_version = library_path
        .as_deref()
        .filter(|_| library_state != LibraryState::Missing)
        .and_then(library::read_library_version);

    let needs_action = p.owned
        && (plugin_state != PluginState::UpToDate
            || matches!(
                library_state,
                LibraryState::NotInstalled
                    | LibraryState::UpdateAvailable
                    | LibraryState::Missing
                    | LibraryState::FoundNotLinked
            ));

    ProductStatus {
        code: p.code.clone(),
        name: p.name.clone(),
        family: p.family,
        family_label: p.family.label().to_string(),
        owned: p.owned,
        latest_version: latest,
        installed_version,
        installed,
        missing_formats,
        plugin_state,
        library_state,
        library_path,
        library_found: found.to_vec(),
        library_version,
        sample_version: lib.sample_version,
        library_build: p.library.as_ref().and_then(|l| l.version.clone()),
        updated_on: p.updated_on.clone(),
        needs_action,
        plugin_url: p.mac_plugin.as_ref().map(|f| f.url.clone()),
        library_url: p.library.as_ref().map(|f| f.url.clone()),
    }
}

/// Search drives and `search_dirs` for the products' library folders.
pub fn ample_library_search(products: &[AmpleProduct], search_dirs: &[PathBuf]) -> library::LibrarySearch {
    let names: Vec<(String, String)> = products.iter().map(|p| (p.code.clone(), p.name.clone())).collect();
    library::search_libraries(&library::search_roots(search_dirs), &names)
}

/// Status for every product on the account: reads each inst.plist and uses
/// the library folders found by `ample_library_search`.
pub fn ample_statuses(
    products: &[AmpleProduct],
    bundles: &[InstalledBundle],
    records: &std::collections::BTreeMap<String, InstalledRecord>,
    wanted: &BTreeSet<Format>,
    found: &std::collections::BTreeMap<String, Vec<PathBuf>>,
) -> Vec<ProductStatus> {
    products
        .iter()
        .map(|p| {
            let lib = library::read_inst_plist(&ample::inst_plist_path(&p.code));
            let f = found.get(&p.code).cloned().unwrap_or_default();
            ample_status(p, bundles, &lib, &f, records.get(&p.code), wanted)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ample::RemoteFile;

    fn product() -> AmpleProduct {
        AmpleProduct {
            code: "ACX".into(),
            name: "Ample China Xun".into(),
            family: Family::China,
            owned: true,
            mac_plugin: Some(RemoteFile {
                url: "u".into(),
                file_name: "ACX_4_1_0_Installer_IKD97X.pkg".into(),
                version: Some("4.1.0".into()),
            }),
            library: Some(RemoteFile {
                url: "l".into(),
                file_name: "ACX_Library_Installer_202609_Q8DP8Z.zip".into(),
                version: Some("202609".into()),
            }),
            updated_on: None,
        }
    }

    fn bundle(f: Format, v: &str) -> InstalledBundle {
        InstalledBundle {
            format: f,
            path: format!("/x/ACX.{}", f.extension()).into(),
            stem: "ACX".into(),
            bundle_id: Some("com.amplesound.ACX".into()),
            name: None,
            version: Some(v.into()),
        }
    }

    #[test]
    fn detects_updates_and_missing_formats() {
        let wanted: BTreeSet<Format> = [Format::Au, Format::Vst3].into_iter().collect();
        let lib = LibraryInfo::default();

        let s = ample_status(&product(), &[], &lib, &[], None, &wanted);
        assert_eq!(s.plugin_state, PluginState::NotInstalled);
        assert_eq!(s.library_state, LibraryState::NotInstalled);
        assert!(s.needs_action);

        let b = [bundle(Format::Au, "4.0.0"), bundle(Format::Vst3, "4.1.0")];
        let s = ample_status(&product(), &b, &lib, &[], None, &wanted);
        assert_eq!(s.plugin_state, PluginState::UpdateAvailable);
        assert_eq!(s.installed_version.as_deref(), Some("4.0.0"));

        let b = [bundle(Format::Au, "4.1.0")];
        let s = ample_status(&product(), &b, &lib, &[], None, &wanted);
        assert_eq!(s.plugin_state, PluginState::MissingFormats);
        assert_eq!(s.missing_formats, vec![Format::Vst3]);
    }

    #[test]
    fn library_states() {
        let wanted = BTreeSet::new();
        let t = tempfile::tempdir().unwrap();
        let lib = LibraryInfo {
            inst_dir: Some(t.path().to_path_buf()),
            inst_dir_exists: true,
            sample_version: None,
            config_present: true,
        };
        let old = InstalledRecord {
            library_file: Some("ACX_Library_Installer_202501_AAAAAA.zip".into()),
            ..Default::default()
        };
        let cur = InstalledRecord {
            library_file: Some("ACX_Library_Installer_202609_Q8DP8Z.zip".into()),
            ..Default::default()
        };
        let p = product();
        assert_eq!(ample_status(&p, &[], &lib, &[], Some(&old), &wanted).library_state, LibraryState::UpdateAvailable);
        assert_eq!(ample_status(&p, &[], &lib, &[], Some(&cur), &wanted).library_state, LibraryState::UpToDate);
        assert_eq!(ample_status(&p, &[], &lib, &[], None, &wanted).library_state, LibraryState::InstalledUnknownBuild);
        let gone = LibraryInfo { inst_dir_exists: false, ..lib };
        assert_eq!(ample_status(&p, &[], &gone, &[], None, &wanted).library_state, LibraryState::Missing);
        // Not linked, but found on a drive.
        let found = [PathBuf::from("/Volumes/Samples/ACX_Library")];
        let s = ample_status(&p, &[], &LibraryInfo::default(), &found, None, &wanted);
        assert_eq!(s.library_state, LibraryState::FoundNotLinked);
        assert_eq!(s.library_path.as_deref(), Some(found[0].as_path()));
        assert!(s.needs_action);
    }
}
