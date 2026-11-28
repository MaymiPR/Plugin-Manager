//! Sonnox: the public installer feed, matching installed plugins to it, and status.
//!
//! sonnox.com/installer-database loads its list from a public JSON feed, one
//! entry per product, platform and architecture, with a direct download link
//! (`.pkg.zip` or `.zip`). Licences live in iLok, so no sign-in is needed.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::scan::InstalledBundle;
use crate::status::{FormatInstall, PluginState};
use crate::{version, Format};

pub const FEED_URL: &str = "https://sonnox-installers.sonnox.workers.dev/";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FeedEntry {
    pub product_name: String,
    pub product_id: String,
    pub platform: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub architecture: String,
    pub formats: String,
    pub version: String,
    pub updated: String,
    pub download_url: String,
    pub legacy: bool,
    pub legacy_notes: String,
    pub release_notes: String,
    pub product_page: String,
}

impl FeedEntry {
    fn format_set(&self) -> BTreeSet<Format> {
        self.formats
            .split(',')
            .filter_map(|f| match f.trim() {
                "au" => Some(Format::Au),
                "vst3" => Some(Format::Vst3),
                "vst2" => Some(Format::Vst2),
                "aax" => Some(Format::Aax),
                _ => None,
            })
            .collect()
    }
}

pub fn parse_feed(json: &[u8]) -> crate::Result<Vec<FeedEntry>> {
    Ok(serde_json::from_slice(json)?)
}

pub async fn fetch_feed(client: &reqwest::Client) -> crate::Result<Vec<FeedEntry>> {
    let bytes = client.get(FEED_URL).send().await?.error_for_status()?.bytes().await?;
    parse_feed(&bytes)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SonnoxDownload {
    pub url: String,
    pub file_name: String,
    pub version: String,
}

/// One product as the app shows it: the newest Mac native installer, and the
/// HDX (AAX DSP) one if there is one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SonnoxProduct {
    pub id: String,
    pub name: String,
    pub latest_version: Option<String>,
    pub updated: Option<String>,
    pub formats: BTreeSet<Format>,
    pub native: Option<SonnoxDownload>,
    pub dsp: Option<SonnoxDownload>,
    pub legacy: bool,
    pub legacy_notes: String,
    pub release_notes: String,
    pub product_page: String,
}

/// Readable local file name for a download URL (`%5B` -> `[` and so on).
pub fn file_name_from_url(url: &str) -> String {
    let last = url.rsplit('/').next().unwrap_or(url);
    last.replace("%5B", "[").replace("%5D", "]").replace("%20", " ")
}

fn download(e: &FeedEntry) -> SonnoxDownload {
    SonnoxDownload {
        url: e.download_url.clone(),
        file_name: file_name_from_url(&e.download_url),
        version: e.version.clone(),
    }
}

/// Build the product list from the feed: macOS only, no bundles, newest
/// version per product. Old "last VST2 version" entries are ignored.
pub fn catalog(entries: &[FeedEntry]) -> Vec<SonnoxProduct> {
    let mut by_id: BTreeMap<String, SonnoxProduct> = BTreeMap::new();
    for e in entries {
        if e.platform != "macos" || e.kind == "bundle" || e.download_url.is_empty() || e.product_id.is_empty() {
            continue;
        }
        let fmts = e.format_set();
        let only_vst2 = !fmts.is_empty() && fmts.iter().all(|f| *f == Format::Vst2);
        if only_vst2 {
            continue;
        }
        let p = by_id.entry(e.product_id.clone()).or_insert_with(|| SonnoxProduct {
            id: e.product_id.clone(),
            name: e.product_name.clone(),
            latest_version: None,
            updated: None,
            formats: BTreeSet::new(),
            native: None,
            dsp: None,
            legacy: e.legacy,
            legacy_notes: e.legacy_notes.clone(),
            release_notes: e.release_notes.clone(),
            product_page: e.product_page.clone(),
        });
        let newer = |cur: &Option<SonnoxDownload>| {
            cur.as_ref().is_none_or(|c| version::is_newer(&e.version, &c.version))
        };
        if e.architecture == "aaxdsp" || e.kind == "dsp-only" {
            if newer(&p.dsp) {
                p.dsp = Some(download(e));
            }
        } else if newer(&p.native) {
            p.native = Some(download(e));
            p.latest_version = Some(e.version.clone());
            p.updated = Some(e.updated.clone()).filter(|u| !u.is_empty());
            p.formats = fmts;
            p.legacy = e.legacy;
            p.legacy_notes = e.legacy_notes.clone();
            p.release_notes = e.release_notes.clone();
            p.product_page = e.product_page.clone();
        }
    }
    // DSP-only products (e.g. "Oxford SuprEsser DS") keep their DSP version as latest.
    for p in by_id.values_mut() {
        if p.native.is_none() {
            if let Some(d) = &p.dsp {
                p.latest_version = Some(d.version.clone());
                p.formats = [Format::Aax].into_iter().collect();
            }
        }
    }
    let mut v: Vec<SonnoxProduct> = by_id.into_values().collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

pub fn is_sonnox(b: &InstalledBundle) -> bool {
    let id = b.bundle_id.as_deref().unwrap_or("").to_ascii_lowercase();
    let in_vendor_folder = b
        .path
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_ascii_lowercase().starts_with("sonnox"))
        .unwrap_or(false);
    id.contains("sonnox") || in_vendor_folder
}

/// Name reduced to what identifies the product: "Sonnox Oxford Inflator Native" -> "INFLATOR".
pub fn match_key(name: &str) -> String {
    let lowered = name.to_ascii_lowercase().replace('+', " ");
    let words: Vec<&str> = lowered
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .filter(|w| !matches!(*w, "sonnox" | "oxford" | "toolbox" | "native" | "fraunhofer" | "hdx" | "g5" | "plugin" | "mono" | "stereo"))
        .filter(|w| !(w.starts_with('v') && w[1..].chars().all(|c| c.is_ascii_digit()) && w.len() > 1))
        .collect();
    words.concat().to_ascii_uppercase()
}

/// Plugins Sonnox ships inside a product under their own names. Keys are
/// `match_key` forms of the installed plugin's name.
const BUILTIN_ALIASES: [(&str, &str); 4] = [
    ("THICKEN", "toolbox-voxdoubler"),
    ("SPREAD", "toolbox-voxdoubler"),
    ("VOXDOUBLERTHICKEN", "toolbox-voxdoubler"),
    ("VOXDOUBLERSPREAD", "toolbox-voxdoubler"),
];

/// Your own "this plugin belongs to that product" choices, by `match_key`
/// of the plugin's name, plus the built-in ones.
pub type Aliases = BTreeMap<String, String>;

/// Which product a bundle belongs to, using aliases and the bundle id before
/// falling back to name matching.
pub fn resolve_product<'a>(b: &InstalledBundle, products: &'a [SonnoxProduct], aliases: &Aliases) -> Option<&'a SonnoxProduct> {
    let key = match_key(&b.stem);
    let by_id = |id: &str| products.iter().find(|p| p.id == id);
    if let Some(p) = aliases.get(&key).and_then(|id| by_id(id)) {
        return Some(p);
    }
    if let Some(p) = match_product(b, products) {
        return Some(p);
    }
    if let Some(p) = BUILTIN_ALIASES.iter().find(|(k, _)| *k == key).and_then(|(_, id)| by_id(id)) {
        return Some(p);
    }
    // Bundle ids often carry the product name: com.sonnox.voxdoubler.thicken.
    let bid: String = b
        .bundle_id
        .as_deref()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_uppercase();
    if !bid.is_empty() {
        let mut best: Option<&SonnoxProduct> = None;
        for p in products {
            let k = match_key(&p.name);
            if k.len() >= 4 && bid.contains(&k) && best.is_none_or(|b| match_key(&b.name).len() < k.len()) {
                best = Some(p);
            }
        }
        if best.is_some() {
            return best;
        }
    }
    None
}

/// Which catalog product an installed bundle belongs to. Variants such as
/// "Oxford SuprEsser LL" and "Oxford SuprEsser HR" fall under "Oxford
/// SuprEsser": if the full name has no product, trailing words are dropped
/// one at a time until one matches. A product that exists in its own right
/// (like "Oxford SuprEsser DS") still matches exactly first.
pub fn match_product<'a>(b: &InstalledBundle, products: &'a [SonnoxProduct]) -> Option<&'a SonnoxProduct> {
    let mut names = vec![b.stem.clone()];
    if let Some(n) = &b.name {
        names.push(n.clone());
    }
    for name in &names {
        let words: Vec<&str> = name.split_whitespace().collect();
        for len in (1..=words.len()).rev() {
            let key = match_key(&words[..len].join(" "));
            if key.is_empty() {
                continue;
            }
            if let Some(p) = products.iter().find(|p| match_key(&p.name) == key) {
                return Some(p);
            }
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SonnoxStatus {
    pub id: String,
    pub name: String,
    pub latest_version: Option<String>,
    pub installed_version: Option<String>,
    pub installed: Vec<FormatInstall>,
    pub missing_formats: Vec<Format>,
    pub plugin_state: PluginState,
    pub updated_on: Option<String>,
    pub legacy: bool,
    pub legacy_notes: String,
    pub release_notes: String,
    pub has_dsp: bool,
    /// True for installed Sonnox plugins that are not in the feed.
    pub unknown: bool,
    pub needs_action: bool,
}

/// Status for every catalog product, plus installed plugins the feed does not list.
pub fn statuses(
    products: &[SonnoxProduct],
    bundles: &[InstalledBundle],
    wanted: &BTreeSet<Format>,
    show_legacy: bool,
    aliases: &Aliases,
) -> Vec<SonnoxStatus> {
    let mut by_product: BTreeMap<String, Vec<&InstalledBundle>> = BTreeMap::new();
    let mut unknown: BTreeMap<String, Vec<&InstalledBundle>> = BTreeMap::new();
    for b in bundles.iter().filter(|b| is_sonnox(b)) {
        match resolve_product(b, products, aliases) {
            Some(p) => by_product.entry(p.id.clone()).or_default().push(b),
            None => unknown.entry(b.stem.clone()).or_default().push(b),
        }
    }

    let to_installs = |bs: &[&InstalledBundle]| -> Vec<FormatInstall> {
        bs.iter()
            .map(|b| FormatInstall { format: b.format, version: b.version.clone(), path: b.path.clone() })
            .collect()
    };
    let oldest = |inst: &[FormatInstall]| {
        inst.iter()
            .filter_map(|i| i.version.clone())
            .min_by(|a, b| version::compare(a, b))
    };

    let mut out = Vec::new();
    for p in products {
        let installed = to_installs(by_product.get(&p.id).map(|v| v.as_slice()).unwrap_or(&[]));
        if p.legacy && !show_legacy && installed.is_empty() {
            continue;
        }
        let installed_version = oldest(&installed);
        let have: BTreeSet<Format> = installed.iter().map(|i| i.format).collect();
        let offered: BTreeSet<Format> = wanted.intersection(&p.formats).copied().collect();
        let missing_formats: Vec<Format> = if installed.is_empty() {
            Vec::new()
        } else {
            offered.difference(&have).copied().collect()
        };
        let plugin_state = match (&installed_version, &p.latest_version) {
            _ if installed.is_empty() => PluginState::NotInstalled,
            (Some(i), Some(l)) if version::is_newer(l, i) => PluginState::UpdateAvailable,
            _ if !missing_formats.is_empty() => PluginState::MissingFormats,
            _ => PluginState::UpToDate,
        };
        out.push(SonnoxStatus {
            id: p.id.clone(),
            name: p.name.clone(),
            latest_version: p.latest_version.clone(),
            installed_version,
            installed,
            missing_formats,
            needs_action: matches!(plugin_state, PluginState::UpdateAvailable | PluginState::MissingFormats),
            plugin_state,
            updated_on: p.updated.clone(),
            legacy: p.legacy,
            legacy_notes: p.legacy_notes.clone(),
            release_notes: p.release_notes.clone(),
            has_dsp: p.dsp.is_some(),
            unknown: false,
        });
    }
    for (stem, bs) in unknown {
        let installed = to_installs(&bs);
        out.push(SonnoxStatus {
            id: format!("installed:{}", match_key(&stem)),
            name: stem,
            latest_version: None,
            installed_version: oldest(&installed),
            installed,
            missing_formats: Vec::new(),
            plugin_state: PluginState::UpToDate,
            updated_on: None,
            legacy: false,
            legacy_notes: String::new(),
            release_notes: String::new(),
            has_dsp: false,
            unknown: true,
            needs_action: false,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = include_str!("../tests/fixtures/sonnox_feed.json");

    fn bundle(f: Format, stem: &str, v: &str) -> InstalledBundle {
        InstalledBundle {
            format: f,
            path: format!("{}/Sonnox/{stem}.{}", f.system_dir().display(), f.extension()).into(),
            stem: stem.into(),
            bundle_id: Some(format!("com.sonnox.{}", stem.to_lowercase().replace(' ', ""))),
            name: None,
            version: Some(v.into()),
        }
    }

    #[test]
    fn builds_catalog_from_feed() {
        let entries = parse_feed(FEED.as_bytes()).unwrap();
        let cat = catalog(&entries);
        let dynamics = cat.iter().find(|p| p.id == "oxford-dynamics").unwrap();
        assert_eq!(dynamics.latest_version.as_deref(), Some("4.06.0"));
        assert!(dynamics.native.as_ref().unwrap().url.ends_with("Native_v4.06.0%5B14167%5DP.pkg.zip"));
        assert_eq!(dynamics.native.as_ref().unwrap().file_name, "Oxford_Dynamics_Native_v4.06.0[14167]P.pkg.zip");
        assert!(dynamics.dsp.is_some());
        assert!(dynamics.formats.contains(&Format::Au));
        // Bundles and Windows entries are not products.
        assert!(cat.iter().all(|p| !p.id.contains("bundle")));
        // DSP-only product.
        let ds = cat.iter().find(|p| p.id == "oxford-supresser-ds").unwrap();
        assert!(ds.native.is_none() && ds.dsp.is_some());
        let gate = cat.iter().find(|p| p.id == "oxford-drum-gate").unwrap();
        assert!(gate.legacy);
    }

    #[test]
    fn components_by_alias_bundle_id_and_choice() {
        let mut cat = catalog(&parse_feed(FEED.as_bytes()).unwrap());
        cat.push(SonnoxProduct { id: "toolbox-voxdoubler".into(), name: "Toolbox VoxDoubler".into(), ..cat[0].clone() });
        let mut aliases = Aliases::new();
        let mk = |stem: &str, id: &str| InstalledBundle { bundle_id: Some(id.into()), ..bundle(Format::Vst3, stem, "2.2.0") };
        // Built-in alias.
        assert_eq!(resolve_product(&mk("Thicken", "com.x.a"), &cat, &aliases).unwrap().id, "toolbox-voxdoubler");
        // Bundle id carries the product name.
        assert_eq!(resolve_product(&mk("Wide", "com.sonnox.voxdoubler.wide"), &cat, &aliases).unwrap().id, "toolbox-voxdoubler");
        // Unknown until you assign it.
        let odd = mk("Mystery Tool", "com.x.b");
        assert!(resolve_product(&odd, &cat, &aliases).is_none());
        aliases.insert(match_key("Mystery Tool"), "oxford-inflator".into());
        assert_eq!(resolve_product(&odd, &cat, &aliases).unwrap().id, "oxford-inflator");
    }

    #[test]
    fn match_keys() {
        assert_eq!(match_key("Oxford Inflator"), "INFLATOR");
        assert_eq!(match_key("Sonnox Oxford Inflator Native"), "INFLATOR");
        assert_eq!(match_key("Oxford EQ + GML"), "EQGML");
        assert_ne!(match_key("Oxford Dynamic EQ"), match_key("Oxford Dynamics"));
        assert_eq!(match_key("Toolbox Claro"), match_key("Sonnox Claro"));
        assert_eq!(match_key("Oxford Fraunhofer Pro-Codec"), "PROCODEC");
    }

    #[test]
    fn statuses_detect_updates_and_unknowns() {
        let cat = catalog(&parse_feed(FEED.as_bytes()).unwrap());
        let wanted: BTreeSet<Format> = [Format::Au, Format::Vst3].into_iter().collect();
        let b = vec![
            bundle(Format::Au, "Oxford Dynamics", "4.5.0"),
            bundle(Format::Vst3, "Oxford Dynamics", "4.6.0"),
            bundle(Format::Vst3, "Oxford Inflator", "4.4.0"),
            bundle(Format::Vst3, "Sonnox Mystery", "1.0.0"),
        ];
        let st = statuses(&cat, &b, &wanted, false, &Aliases::new());
        let dyn_ = st.iter().find(|s| s.id == "oxford-dynamics").unwrap();
        assert_eq!(dyn_.plugin_state, PluginState::UpdateAvailable);
        let inf = st.iter().find(|s| s.id == "oxford-inflator").unwrap();
        assert_eq!(inf.plugin_state, PluginState::MissingFormats);
        assert_eq!(inf.missing_formats, vec![Format::Au]);
        assert!(st.iter().any(|s| s.unknown && s.name == "Sonnox Mystery"));

        // Variants fold into their main product.
        let mut cat2 = cat.clone();
        cat2.push(SonnoxProduct { id: "oxford-supresser".into(), name: "Oxford SuprEsser".into(), ..cat[0].clone() });
        let v = vec![
            bundle(Format::Vst3, "Oxford SuprEsser", "4.5.0"),
            bundle(Format::Vst3, "Oxford SuprEsser LL", "4.5.0"),
            bundle(Format::Vst3, "Oxford SuprEsser HR", "4.5.0"),
            bundle(Format::Aax, "Oxford SuprEsser DS", "4.5.0"),
        ];
        let st2 = statuses(&cat2, &v, &wanted, true, &Aliases::new());
        let sup = st2.iter().find(|s| s.id == "oxford-supresser").unwrap();
        assert_eq!(sup.installed.len(), 3);
        let ds = st2.iter().find(|s| s.id == "oxford-supresser-ds").unwrap();
        assert_eq!(ds.installed.len(), 1);
        assert!(!st2.iter().any(|s| s.unknown));
        // Discontinued and not installed: hidden unless asked for.
        assert!(!st.iter().any(|s| s.id == "oxford-drum-gate"));
        assert!(statuses(&cat, &b, &wanted, true, &Aliases::new()).iter().any(|s| s.id == "oxford-drum-gate"));
    }
}
