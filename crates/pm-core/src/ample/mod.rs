//! Ample Sound: account page parsing and product knowledge.
//!
//! Facts confirmed by unpacking `ACX_4_1_0_Installer_IKD97X.pkg`:
//! - Plugin bundles are named `<CODE>.<ext>` with bundle id `com.amplesound.<CODE>`.
//! - The .pkg has one choice per format: `installAU`, `installVST`, `installVST3`
//!   (marked enabled="false", so the GUI never lets you untick it), `installAAX`,
//!   plus `installRectanglesVST3` (standalone host app in /Applications/Ample Sound).
//! - Hidden choices always install: uninstaller, support files (riffs/presets in
//!   /Applications/Ample Sound), and configs.
//! - Configs land in `/Applications/Ample Sound/<CODE>/Configs/`; the file
//!   `com.amplesound.<CODE>.inst.plist` holds `InstDir` (sample library path)
//!   and `SampleVersion`. The installer copies configs with `cp -n`, so it never
//!   overwrites an existing library path.

pub mod parse;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::Format;

pub use parse::{parse_account_page, AmpleAccount, AmpleProduct, RemoteFile};

pub const BUNDLE_ID_PREFIX: &str = "com.amplesound.";
pub const APP_ROOT: &str = "/Applications/Ample Sound";
pub const ACCOUNT_URL: &str = "https://www.amplesound.net/en/account.asp";

/// `.pkg` choice identifier for each format.
pub fn choice_id(format: Format) -> &'static str {
    match format {
        Format::Au => "installAU",
        Format::Vst2 => "installVST",
        Format::Vst3 => "installVST3",
        Format::Aax => "installAAX",
    }
}

pub const STANDALONE_CHOICE: &str = "installRectanglesVST3";

/// Path of the per-product config that stores the library location.
pub fn inst_plist_path(code: &str) -> PathBuf {
    PathBuf::from(APP_ROOT)
        .join(code)
        .join("Configs")
        .join(format!("com.amplesound.{code}.inst.plist"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Guitar,
    Bass,
    China,
    America,
    Asia,
    Other,
}

impl Family {
    pub fn label(self) -> &'static str {
        match self {
            Family::Guitar => "Guitar",
            Family::Bass => "Bass",
            Family::China => "China",
            Family::America => "America",
            Family::Asia => "Asia",
            Family::Other => "Other",
        }
    }
}

/// Group a product code into the family Ample's own menu uses.
pub fn family_of(code: &str) -> Family {
    let c = code.to_ascii_uppercase();
    match c.as_str() {
        // Metal Ray5 is a bass even though it is in the "Metal" menu.
        "AMR" => Family::Bass,
        "AME" | "AMH" => Family::Guitar,
        "ASL" | "AEU" | "AEBJ" => Family::America,
        _ if c.starts_with("AG") => Family::Guitar,
        _ if c.starts_with("AB") => Family::Bass,
        _ if c.starts_with("AC") => Family::China,
        _ if c.starts_with("AA") => Family::Asia,
        _ => Family::Other,
    }
}

/// Code from a bundle id like `com.amplesound.ACX`.
pub fn code_from_bundle_id(id: &str) -> Option<String> {
    let rest = id.strip_prefix(BUNDLE_ID_PREFIX)?;
    let code = rest.split('.').next()?;
    let ok = !code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric());
    // RectanglesVST3 and ActivationManager3 are helpers, not instruments.
    (ok && code.chars().all(|c| !c.is_ascii_lowercase())).then(|| code.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families() {
        assert_eq!(family_of("AGM"), Family::Guitar);
        assert_eq!(family_of("AMR"), Family::Bass);
        assert_eq!(family_of("ABTR6"), Family::Bass);
        assert_eq!(family_of("ACX"), Family::China);
        assert_eq!(family_of("AEBJ"), Family::America);
        assert_eq!(family_of("AASH"), Family::Asia);
    }

    #[test]
    fn codes_from_ids() {
        assert_eq!(code_from_bundle_id("com.amplesound.ACX").as_deref(), Some("ACX"));
        assert_eq!(code_from_bundle_id("com.amplesound.RectanglesVST3"), None);
        assert_eq!(code_from_bundle_id("com.other.ACX"), None);
    }
}
