//! `cargo run -p pm-core --example parse_page -- saved_page.html`
fn main() {
    let path = std::env::args().nth(1).expect("path to saved account page");
    let bytes = std::fs::read(path).expect("read file");
    let acc = pm_core::ample::parse_account_page(&String::from_utf8_lossy(&bytes));
    println!("user: {:?}  products: {}", acc.user_id, acc.products.len());
    for p in &acc.products {
        println!(
            "{:6} {:30} {:8} owned={} plugin={:?} lib={:?} updated={:?}",
            p.code, p.name, p.family.label(), p.owned,
            p.mac_plugin.as_ref().and_then(|f| f.version.clone()),
            p.library.as_ref().map(|l| l.version.clone().unwrap_or_else(|| "-".into())),
            p.updated_on
        );
    }
}
