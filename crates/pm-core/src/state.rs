//! What the app remembers between launches.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ample::AmpleAccount;
use crate::sonnox::FeedEntry;
use crate::error::IoContext;
use crate::Result;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledRecord {
    pub plugin_version: Option<String>,
    /// File name of the library .zip that was installed. A different file name
    /// on the account page means Ample published a new library.
    pub library_file: Option<String>,
    pub installed_at: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppState {
    pub ample_account: Option<AmpleAccount>,
    /// RFC 3339 time of the last successful account refresh.
    pub ample_fetched_at: Option<String>,
    pub ample_installed: BTreeMap<String, InstalledRecord>,
    /// Last copy of the Sonnox installer feed.
    pub sonnox_feed: Option<Vec<FeedEntry>>,
    pub sonnox_fetched_at: Option<String>,
    /// Download sizes by URL (files never change once published).
    pub remote_sizes: BTreeMap<String, u64>,
    /// Your choices of which Sonnox product an unrecognised plugin belongs to.
    pub sonnox_aliases: BTreeMap<String, String>,
}

impl AppState {
    pub fn load(path: &Path) -> AppState {
        std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).at(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?).at(&tmp)?;
        std::fs::rename(&tmp, path).at(path)
    }
}
