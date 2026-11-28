use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A plugin format. Standalone apps are handled separately (see `Settings::install_standalone`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Au,
    Vst3,
    Vst2,
    Aax,
}

impl Format {
    pub const ALL: [Format; 4] = [Format::Au, Format::Vst3, Format::Vst2, Format::Aax];

    pub fn label(self) -> &'static str {
        match self {
            Format::Au => "AU",
            Format::Vst3 => "VST3",
            Format::Vst2 => "VST2",
            Format::Aax => "AAX",
        }
    }

    /// Bundle extension, without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            Format::Au => "component",
            Format::Vst3 => "vst3",
            Format::Vst2 => "vst",
            Format::Aax => "aaxplugin",
        }
    }

    pub fn from_extension(ext: &str) -> Option<Format> {
        Format::ALL
            .into_iter()
            .find(|f| f.extension().eq_ignore_ascii_case(ext))
    }

    /// The folder every DAW scans, for all users. Vendor installers write here.
    pub fn system_dir(self) -> PathBuf {
        PathBuf::from(match self {
            Format::Au => "/Library/Audio/Plug-Ins/Components",
            Format::Vst3 => "/Library/Audio/Plug-Ins/VST3",
            Format::Vst2 => "/Library/Audio/Plug-Ins/VST",
            Format::Aax => "/Library/Application Support/Avid/Audio/Plug-Ins",
        })
    }

    /// Per-user folder. Pro Tools has none, so AAX always goes to the system folder.
    pub fn user_dir(self) -> Option<PathBuf> {
        let home = dirs::home_dir()?;
        Some(match self {
            Format::Au => home.join("Library/Audio/Plug-Ins/Components"),
            Format::Vst3 => home.join("Library/Audio/Plug-Ins/VST3"),
            Format::Vst2 => home.join("Library/Audio/Plug-Ins/VST"),
            Format::Aax => return None,
        })
    }
}
