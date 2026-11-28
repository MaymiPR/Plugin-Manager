//! Parse the logged-in MyAmpleSound page (`account-list.asp?id=...`).
//!
//! The page holds several tabs in one HTML document. We only need:
//! - "My Products": the owned product codes.
//! - "My Installers": one library .zip and one Mac plugin .pkg per product.
//! - "My Updates": release dates per installer.
//!
//! Download links are public object-storage URLs whose file names carry the
//! product code, the version and a random token, e.g.
//! `.../p/ACX_4_1_0_Installer_IKD97X.pkg` and
//! `.../lib/ACX_Library_Installer_202609_Q8DP8Z.zip`. We read versions from the
//! file name, not the link text, because the text is sometimes wrong
//! (AASH is labelled "4.0" but its file is 4_1_0).
//!
//! Personal fields on the page (email, address, phone) are never extracted.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::{family_of, Family};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteFile {
    pub url: String,
    pub file_name: String,
    /// Plugin version from the file name ("4.1.0"), or the library build tag ("202609").
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmpleProduct {
    pub code: String,
    pub name: String,
    pub family: Family,
    pub owned: bool,
    pub mac_plugin: Option<RemoteFile>,
    pub library: Option<RemoteFile>,
    /// Date of the newest Mac entry on the "My Updates" tab, as shown (M/D/YYYY).
    pub updated_on: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmpleAccount {
    pub user_id: Option<String>,
    /// Numeric id used in `account-list.asp?id=...`.
    pub account_id: Option<String>,
    pub products: Vec<AmpleProduct>,
}

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("valid regex"))
}

fn decode_entities(s: &str) -> String {
    s.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn file_name_of(url: &str) -> String {
    url.rsplit('/').next().unwrap_or(url).to_string()
}

/// Strip a trailing version from link text: "Ample Guitar WF v4.1" -> "Ample Guitar WF".
fn clean_name(text: &str) -> String {
    static V: OnceLock<Regex> = OnceLock::new();
    let v = re(&V, r"(?i)\s+v?\d+(\.\d+)*[a-z]?\s*$");
    let t = decode_entities(text);
    let t = t.trim_end_matches(" Library").trim();
    v.replace(t, "").trim().to_string()
}

pub fn parse_account_page(html: &str) -> AmpleAccount {
    static ANCHOR: OnceLock<Regex> = OnceLock::new();
    static PKG: OnceLock<Regex> = OnceLock::new();
    static LIB: OnceLock<Regex> = OnceLock::new();
    static OWNED_BLOCK: OnceLock<Regex> = OnceLock::new();
    static STRONG: OnceLock<Regex> = OnceLock::new();
    static USER: OnceLock<Regex> = OnceLock::new();
    static ACCOUNT: OnceLock<Regex> = OnceLock::new();
    static UPDATE_ROW: OnceLock<Regex> = OnceLock::new();

    let anchor = re(&ANCHOR, r#"(?is)<a\s+[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#);
    let pkg_name = re(
        &PKG,
        r"^([A-Z0-9]+)_(\d+)_(\d+)_(\d+)_Installer_[A-Za-z0-9]+\.pkg$",
    );
    let lib_name = re(
        &LIB,
        r"(?i)^([A-Z0-9]+)_Library_Installer_(?:(\d{6})_)?[A-Za-z0-9]+\.zip$",
    );
    let owned_block = re(&OWNED_BLOCK, r"(?is)My Products:</td>\s*<td[^>]*>(.*?)</td>");
    let strong = re(&STRONG, r"(?is)<strong>\s*([A-Z0-9]+)\s*</strong>");
    let user = re(&USER, r"(?i)Welcome\s+([A-Za-z0-9_.\-]+)\s*\|");
    let account = re(&ACCOUNT, r"(?i)(?:account-list|purchase|account-ud)\.asp\?id=(\d+)");
    let update_row = re(
        &UPDATE_ROW,
        r#"(?is)<td class="l1[^"]*">\s*([^<]+?)\s*</td>\s*<td[^>]*>\s*([0-9/]+)\s*</td>\s*<td[^>]*>\s*<a\s+href="([^"]+)""#,
    );

    let owned: Vec<String> = owned_block
        .captures(html)
        .map(|c| {
            strong
                .captures_iter(&c[1])
                .map(|s| s[1].to_string())
                .collect()
        })
        .unwrap_or_default();

    // Newest date per Mac .pkg URL, from the "My Updates" table.
    let mut dates: BTreeMap<String, String> = BTreeMap::new();
    for c in update_row.captures_iter(html) {
        let url = c[3].to_string();
        if url.ends_with(".pkg") {
            dates.entry(url).or_insert_with(|| c[2].to_string());
        }
    }

    let mut products: BTreeMap<String, AmpleProduct> = BTreeMap::new();
    let entry = |products: &mut BTreeMap<String, AmpleProduct>, code: &str| {
        products
            .entry(code.to_string())
            .or_insert_with(|| AmpleProduct {
                code: code.to_string(),
                name: code.to_string(),
                family: family_of(code),
                owned: false,
                mac_plugin: None,
                library: None,
                updated_on: None,
            })
            .code
            .clone()
    };

    for c in anchor.captures_iter(html) {
        let url = c[1].trim().to_string();
        let text = c[2].to_string();
        let file = file_name_of(&url);

        if let Some(m) = pkg_name.captures(&file) {
            let code = entry(&mut products, &m[1]);
            let p = products.get_mut(&code).expect("inserted");
            let version = format!("{}.{}.{}", &m[2], &m[3], &m[4]);
            let better = p
                .mac_plugin
                .as_ref()
                .and_then(|f| f.version.as_deref())
                .is_none_or(|old| crate::version::is_newer(&version, old));
            if better {
                p.mac_plugin = Some(RemoteFile {
                    url: url.clone(),
                    file_name: file.clone(),
                    version: Some(version),
                });
            }
            let name = clean_name(&text);
            if name.starts_with("Ample") {
                p.name = name;
            }
        } else if let Some(m) = lib_name.captures(&file) {
            let code = entry(&mut products, &m[1].to_ascii_uppercase());
            let p = products.get_mut(&code).expect("inserted");
            if p.library.is_none() {
                p.library = Some(RemoteFile {
                    url: url.clone(),
                    file_name: file.clone(),
                    version: m.get(2).map(|b| b.as_str().to_string()),
                });
            }
            let name = clean_name(&text);
            if p.name == p.code && name.starts_with("Ample") {
                p.name = name;
            }
        }
    }

    for p in products.values_mut() {
        p.owned = owned.iter().any(|o| o == &p.code);
        if let Some(f) = &p.mac_plugin {
            p.updated_on = dates.get(&f.url).cloned();
        }
    }
    // Owned codes with no links yet still show up, so nothing silently disappears.
    for code in &owned {
        if !products.contains_key(code) {
            entry(&mut products, code);
            products.get_mut(code).expect("inserted").owned = true;
        }
    }

    let mut products: Vec<AmpleProduct> = products.into_values().collect();
    products.sort_by(|a, b| {
        (a.family as u8, a.name.as_str()).cmp(&(b.family as u8, b.name.as_str()))
    });

    AmpleAccount {
        user_id: user.captures(html).map(|c| c[1].to_string()),
        account_id: account.captures(html).map(|c| c[1].to_string()),
        products,
    }
}

/// True when the HTML is the logged-in account page (not the login form).
pub fn looks_logged_in(html: &str) -> bool {
    html.contains("My Installers") && html.contains("logout.asp")
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/account_list.html");

    #[test]
    fn parses_fixture() {
        let acc = parse_account_page(FIXTURE);
        assert!(looks_logged_in(FIXTURE));
        assert_eq!(acc.user_id.as_deref(), Some("TestUser"));
        assert_eq!(acc.account_id.as_deref(), Some("12345"));

        let acx = acc.products.iter().find(|p| p.code == "ACX").unwrap();
        assert!(acx.owned);
        assert_eq!(acx.name, "Ample China Xun");
        assert_eq!(acx.family, Family::China);
        let pkg = acx.mac_plugin.as_ref().unwrap();
        assert_eq!(pkg.version.as_deref(), Some("4.1.0"));
        assert_eq!(pkg.file_name, "ACX_4_1_0_Installer_IKD97X.pkg");
        let lib = acx.library.as_ref().unwrap();
        assert_eq!(lib.version.as_deref(), Some("202609"));

        // Link text says 4.0, file says 4.1.0: trust the file.
        let aash = acc.products.iter().find(|p| p.code == "AASH").unwrap();
        assert_eq!(aash.mac_plugin.as_ref().unwrap().version.as_deref(), Some("4.1.0"));
        assert_eq!(aash.name, "Ample Asia Shakuhachi");

        // Lower-case "installer" in ABU's library file name.
        let abu = acc.products.iter().find(|p| p.code == "ABU").unwrap();
        assert!(abu.library.is_some());
        assert_eq!(abu.updated_on.as_deref(), Some("3/13/2026"));

        // Windows .zip installers are ignored.
        assert!(acc
            .products
            .iter()
            .all(|p| p.mac_plugin.as_ref().is_none_or(|f| f.url.ends_with(".pkg"))));

        // Library without a build tag.
        let agm = acc.products.iter().find(|p| p.code == "AGM").unwrap();
        assert_eq!(agm.library.as_ref().unwrap().version, None);
        assert_eq!(agm.updated_on.as_deref(), Some("6/18/2026"));
    }

    #[test]
    fn login_page_is_not_logged_in() {
        assert!(!looks_logged_in("<form action='login.asp'>User ID</form>"));
    }

    #[test]
    fn cleans_names() {
        assert_eq!(clean_name("Ample Guitar WF v4.1"), "Ample Guitar WF");
        assert_eq!(clean_name("Ample Asia Shakuhachi 4.0"), "Ample Asia Shakuhachi");
        assert_eq!(clean_name("Ample Bass TR6 Library"), "Ample Bass TR6");
    }
}
