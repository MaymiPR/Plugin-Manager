//! Builds the JSON the UI receives from `get_overview`, using a saved account
//! page, the Sonnox feed fixture, a fake library drive and a few made-up
//! installed bundles. Used to preview the UI in a browser.
use pm_core::scan::InstalledBundle;
use pm_core::{sonnox, status, Format};

fn fake(id: &str, stem: &str, f: Format, v: &str, sub: &str) -> InstalledBundle {
    InstalledBundle {
        format: f,
        path: format!("{}/{sub}{stem}.{}", f.system_dir().display(), f.extension()).into(),
        stem: stem.into(),
        bundle_id: Some(id.into()),
        name: None,
        version: Some(v.into()),
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("saved page");
    let html = String::from_utf8_lossy(&std::fs::read(path).unwrap()).to_string();
    let acc = pm_core::ample::parse_account_page(&html);

    let drive = std::env::temp_dir().join("pm-preview/SampleDrive");
    std::fs::create_dir_all(drive.join("Ample/AGM_Library")).unwrap();
    std::fs::create_dir_all(drive.join("Ample/ABP_Library")).unwrap();
    std::fs::write(drive.join("Ample/AGM_Library/Version.txt"), "4.1.0").unwrap();

    let bundles = vec![
        fake("com.amplesound.AGM", "AGM", Format::Au, "4.1.0", ""),
        fake("com.amplesound.AGM", "AGM", Format::Vst3, "4.1.0", ""),
        fake("com.amplesound.ABP", "ABP", Format::Au, "4.0.0", ""),
        fake("com.amplesound.ABP", "ABP", Format::Vst3, "4.0.0", ""),
        fake("com.amplesound.ACX", "ACX", Format::Au, "4.1.0", ""),
        fake("com.sonnox.dynamics", "Oxford Dynamics", Format::Au, "4.5.0", ""),
        fake("com.sonnox.dynamics", "Oxford Dynamics", Format::Vst3, "4.5.0", "Sonnox/"),
        fake("com.sonnox.inflator", "Oxford Inflator", Format::Au, "4.4.0", ""),
        fake("com.sonnox.inflator", "Oxford Inflator", Format::Vst3, "4.4.0", "Sonnox/"),
        fake("com.sonnox.claro", "Sonnox Claro", Format::Vst3, "2.4.0", "Sonnox/"),
    ];
    let wanted = [Format::Au, Format::Vst3].into_iter().collect();
    let search = status::ample_library_search(&acc.products, &[drive]);
    let products = status::ample_statuses(&acc.products, &bundles, &Default::default(), &wanted, &search.found);
    let feed = sonnox::parse_feed(include_bytes!("../tests/fixtures/sonnox_feed.json")).unwrap();
    let cat = sonnox::catalog(&feed);
    let out = serde_json::json!({
        "ample": { "signed_in_as": "TestUser", "fetched_at": "2026-11-27T18:00:00-07:00", "products": products },
        "sonnox": { "fetched_at": "2026-11-27T19:00:00-07:00", "products": sonnox::statuses(&cat, &bundles, &wanted, false, &Default::default()) },
        "busy": false
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
}
