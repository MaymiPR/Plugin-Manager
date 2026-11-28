//! Settings: a shared block (downloads) plus one block per brand.
//!
//! Each brand ("ample", "sonnox", and any added later) has its own formats,
//! plugin folders and, where it applies, library folders. A brand with no
//! saved block gets the defaults.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::IoContext;
use crate::{Format, Result};

pub const AMPLE: &str = "ample";
pub const SONNOX: &str = "sonnox";
pub const VENDORS: [&str; 2] = [AMPLE, SONNOX];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginScope {
    /// /Library/Audio/Plug-Ins/... (what vendor installers do; every DAW finds them).
    System,
    /// ~/Library/Audio/Plug-Ins/... (AAX still goes to the system folder).
    User,
    /// Folders the user picked per format. Only DAWs with custom scan paths find these.
    Custom,
}

/// Settings for one brand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VendorSettings {
    pub formats: BTreeSet<Format>,
    pub plugin_scope: PluginScope,
    pub custom_dirs: BTreeMap<Format, PathBuf>,
    /// Ample: the "Rectangles" standalone host app.
    pub install_standalone: bool,
    /// Sonnox: also install the Pro Tools HDX (AAX DSP) versions.
    pub install_aax_dsp: bool,
    /// Sonnox: list discontinued products too.
    pub show_legacy: bool,
    /// Where new libraries are installed (each gets its own `XXX_Library` folder inside).
    pub library_root: Option<PathBuf>,
    /// Per-product library folder, keyed by product code.
    pub library_overrides: BTreeMap<String, PathBuf>,
    /// Extra folders to look in for libraries that are already installed
    /// (external drives are searched automatically as well).
    pub library_search_dirs: Vec<PathBuf>,
}

impl Default for VendorSettings {
    fn default() -> Self {
        VendorSettings {
            formats: [Format::Au, Format::Vst3].into_iter().collect(),
            plugin_scope: PluginScope::System,
            custom_dirs: BTreeMap::new(),
            install_standalone: false,
            install_aax_dsp: false,
            show_legacy: false,
            library_root: None,
            library_overrides: BTreeMap::new(),
            library_search_dirs: Vec::new(),
        }
    }
}

impl VendorSettings {
    /// Where a format should end up, given the scope.
    pub fn target_dir(&self, f: Format) -> PathBuf {
        match self.plugin_scope {
            PluginScope::System => f.system_dir(),
            PluginScope::User => f.user_dir().unwrap_or_else(|| f.system_dir()),
            PluginScope::Custom => self
                .custom_dirs
                .get(&f)
                .cloned()
                .unwrap_or_else(|| f.system_dir()),
        }
    }

    /// True when every wanted format goes where the vendor installer puts it,
    /// so bundles do not need to be copied anywhere else.
    pub fn all_standard(&self) -> bool {
        self.formats.iter().all(|f| self.target_dir(*f) == f.system_dir())
    }

    pub fn library_dir_for(&self, code: &str) -> Option<PathBuf> {
        self.library_overrides
            .get(code)
            .cloned()
            .or_else(|| self.library_root.clone())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub vendors: BTreeMap<String, VendorSettings>,
    pub download_dir: PathBuf,
    /// Old setting, no longer used: installers are deleted after a
    /// successful install unless `keep_installers` is on.
    pub delete_after_install: bool,
    /// Keep downloaded installers after a successful install.
    pub keep_installers: bool,
    pub max_parallel_downloads: usize,
}

impl Default for Settings {
    fn default() -> Self {
        let download_dir = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("Plugin Manager");
        Settings {
            vendors: VENDORS
                .iter()
                .map(|v| (v.to_string(), VendorSettings::default()))
                .collect(),
            download_dir,
            delete_after_install: false,
            keep_installers: false,
            max_parallel_downloads: 3,
        }
    }
}

/// The first version stored brand settings at the top level. Read those into
/// the Ample block (and use the format choices for Sonnox too).
#[derive(Deserialize)]
struct LegacyV1 {
    formats: BTreeSet<Format>,
    #[serde(default)]
    install_standalone: bool,
    plugin_scope: PluginScope,
    #[serde(default)]
    custom_dirs: BTreeMap<Format, PathBuf>,
    #[serde(default)]
    ample_library_root: Option<PathBuf>,
    #[serde(default)]
    library_overrides: BTreeMap<String, PathBuf>,
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        let Some(bytes) = std::fs::read(path).ok() else {
            return Settings::default();
        };
        let mut s: Settings = serde_json::from_slice(&bytes).unwrap_or_default();
        if let Ok(old) = serde_json::from_slice::<LegacyV1>(&bytes) {
            let ample = VendorSettings {
                formats: old.formats.clone(),
                install_standalone: old.install_standalone,
                plugin_scope: old.plugin_scope,
                custom_dirs: old.custom_dirs.clone(),
                library_root: old.ample_library_root,
                library_overrides: old.library_overrides,
                ..VendorSettings::default()
            };
            let sonnox = VendorSettings {
                formats: old.formats,
                plugin_scope: old.plugin_scope,
                custom_dirs: old.custom_dirs,
                ..VendorSettings::default()
            };
            s.vendors.insert(AMPLE.into(), ample);
            s.vendors.insert(SONNOX.into(), sonnox);
        }
        for v in VENDORS {
            s.vendors.entry(v.to_string()).or_default();
        }
        s
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).at(parent)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(self)?).at(path)
    }

    pub fn vendor(&self, id: &str) -> VendorSettings {
        self.vendors.get(id).cloned().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_targets() {
        let s = Settings::default();
        let mut v = s.vendor(AMPLE);
        assert!(v.formats.contains(&Format::Au) && !v.formats.contains(&Format::Aax));
        assert!(v.all_standard());
        v.plugin_scope = PluginScope::User;
        assert_eq!(v.target_dir(Format::Aax), Format::Aax.system_dir());
        assert!(!v.all_standard());
    }

    #[test]
    fn round_trips() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("s.json");
        let mut s = Settings::default();
        s.vendors
            .get_mut(SONNOX)
            .unwrap()
            .custom_dirs
            .insert(Format::Vst3, "/Volumes/X/VST3".into());
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
    }

    #[test]
    fn migrates_first_version() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("s.json");
        std::fs::write(
            &p,
            r#"{"formats":["au"],"install_standalone":true,"plugin_scope":"user","custom_dirs":{},
                "ample_library_root":"/Volumes/Samples/Ample","library_overrides":{},
                "download_dir":"/tmp/dl","delete_after_install":true,"max_parallel_downloads":2}"#,
        )
        .unwrap();
        let s = Settings::load(&p);
        let a = s.vendor(AMPLE);
        assert_eq!(a.library_root.as_deref(), Some(Path::new("/Volumes/Samples/Ample")));
        assert!(a.install_standalone);
        assert_eq!(a.plugin_scope, PluginScope::User);
        assert_eq!(s.vendor(SONNOX).formats, [Format::Au].into_iter().collect());
        assert_eq!(s.download_dir, PathBuf::from("/tmp/dl"));
        assert_eq!(s.max_parallel_downloads, 2);
    }
}
