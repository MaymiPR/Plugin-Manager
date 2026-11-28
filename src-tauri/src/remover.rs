//! Uninstall: work out what each selected product put on this Mac, show it,
//! then remove it after one password prompt.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use pm_core::settings::{AMPLE, SONNOX};
use pm_core::uninstall::{self, UninstallTarget};
use pm_core::{library, scan, sonnox};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::ctx::AppCtx;
use crate::installer::{phase, run_batch, with_output, Failure, Finished};

#[derive(Debug, Clone, Deserialize)]
pub struct UninstallRequest {
    pub vendor: String,
    pub codes: Vec<String>,
    pub libraries: bool,
    /// Delete instead of moving to the Trash.
    #[serde(default)]
    pub permanent: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PreviewItem {
    path: PathBuf,
    kind: &'static str,
    bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    products: usize,
    items: Vec<PreviewItem>,
    plugin_bytes: u64,
    library_bytes: u64,
}

/// Find everything the selected products put on this Mac (runs as the user).
pub fn targets(app: &AppHandle, vendor: &str, codes: &[String]) -> Result<Vec<UninstallTarget>, String> {
    let ctx = app.state::<AppCtx>();
    let settings = ctx.settings();
    let bundles = scan::scan_all(&scan::dirs_to_scan(&settings));
    let s = ctx.state.lock().expect("state lock").clone();
    match vendor {
        AMPLE => {
            let acc = s.ample_account.as_ref().ok_or("Sign in to Ample Sound first.")?;
            let chosen: Vec<_> = acc.products.iter().filter(|p| codes.contains(&p.code)).collect();
            let names: Vec<(String, String)> = chosen.iter().map(|p| (p.code.clone(), p.name.clone())).collect();
            let vs = settings.vendor(AMPLE);
            let mut extra = vs.library_search_dirs.clone();
            extra.extend(vs.library_root.clone());
            extra.extend(vs.library_overrides.values().cloned());
            let found = library::find_libraries(&library::search_roots(&extra), &names);
            Ok(chosen
                .iter()
                .map(|p| uninstall::ample_target(&p.code, &p.name, &bundles, found.get(&p.code).map(|v| v.as_slice()).unwrap_or(&[])))
                .collect())
        }
        SONNOX => {
            let feed = s.sonnox_feed.as_ref().ok_or("Check Sonnox for updates first.")?;
            let cat = sonnox::catalog(feed);
            Ok(cat
                .iter()
                .filter(|p| codes.contains(&p.id))
                .map(|p| uninstall::sonnox_target(p, &cat, &bundles, &s.sonnox_aliases))
                .collect())
        }
        other => Err(format!("Unknown brand: {other}")),
    }
}

pub fn preview(app: &AppHandle, req: &UninstallRequest) -> Result<Preview, String> {
    let ts = targets(app, &req.vendor, &req.codes)?;
    let mut items: Vec<PreviewItem> = Vec::new();
    for t in &ts {
        items.extend(t.paths.iter().map(|p| PreviewItem { path: p.clone(), kind: "plugin", bytes: None }));
        if req.libraries {
            items.extend(t.libraries.iter().map(|p| PreviewItem { path: p.clone(), kind: "library", bytes: None }));
        }
    }
    let paths: Vec<PathBuf> = items.iter().map(|i| i.path.clone()).collect();
    let sizes = uninstall::sizes(&paths);
    for i in &mut items {
        i.bytes = sizes.get(&i.path).copied();
    }
    let sum = |k: &str| items.iter().filter(|i| i.kind == k).filter_map(|i| i.bytes).sum();
    Ok(Preview {
        products: ts.len(),
        plugin_bytes: sum("plugin"),
        library_bytes: sum("library"),
        items,
    })
}

pub fn start(app: AppHandle, req: UninstallRequest) -> Result<(), String> {
    let ctx = app.state::<AppCtx>();
    if ctx.busy.swap(true, Ordering::SeqCst) {
        return Err("Something is already running.".into());
    }
    tauri::async_runtime::spawn(async move {
        let vendor = req.vendor.clone();
        let result = run(&app, req).await;
        app.state::<AppCtx>().busy.store(false, Ordering::SeqCst);
        let done = result.unwrap_or_else(|e| Finished {
            vendor,
            failed: vec![Failure { code: String::new(), reason: e }],
            ..Default::default()
        });
        let _ = app.emit("install-finished", done);
        phase(&app, "idle", "");
    });
    Ok(())
}

async fn run(app: &AppHandle, req: UninstallRequest) -> Result<Finished, String> {
    phase(app, "preparing", "Finding installed files");
    let (app_c, vendor, codes) = (app.clone(), req.vendor.clone(), req.codes.clone());
    let ts = tauri::async_runtime::spawn_blocking(move || targets(&app_c, &vendor, &codes))
        .await
        .map_err(|e| e.to_string())??;
    let user = std::env::var("USER").map_err(|_| "Could not tell which Mac user you are.".to_string())?;
    let home = dirs::home_dir().ok_or("Could not find your home folder.")?;
    let ctx = app.state::<AppCtx>();
    let mut finished = Finished { vendor: req.vendor.clone(), ..Default::default() };

    // Libraries first, as you (the app has access to your drives; the admin
    // helper may not). Whatever cannot be removed this way goes to the batch.
    let mut ts = ts;
    let mut user_errors: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    if req.libraries {
        phase(app, "installing", "Removing libraries");
        let uid = std::process::Command::new("/usr/bin/id")
            .arg("-u")
            .output()
            .ok()
            .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u32>().ok())
            .unwrap_or(501);
        for t in &mut ts {
            let mut left = Vec::new();
            for lib in std::mem::take(&mut t.libraries) {
                let (l, perm, h) = (lib.clone(), req.permanent, home.clone());
                let r = tauri::async_runtime::spawn_blocking(move || uninstall::remove_as_user(&l, perm, &h, uid))
                    .await
                    .map_err(|e| e.to_string())?;
                if let Err(e) = r {
                    user_errors.entry(t.code.clone()).or_default().push(format!("{}: {e}", lib.display()));
                    left.push(lib);
                }
            }
            t.libraries = left;
        }
    }
    let steps = uninstall::plan_uninstall(&ts, req.libraries, req.permanent, &user, &home);
    if steps.is_empty() && user_errors.is_empty() {
        finished.notes.push("Nothing to remove: none of the selected items are installed.".into());
        return Ok(finished);
    }
    let work = ctx.paths.work.join(chrono::Local::now().format("remove-%Y%m%d-%H%M%S").to_string());
    let (ok, outputs) = run_batch(app, &steps, &work).await?;
    let _ = std::fs::remove_dir_all(&work);

    for t in &ts {
        let mine: Vec<usize> = steps.iter().enumerate().filter(|(_, s)| s.product == t.code).map(|(i, _)| i).collect();
        if mine.is_empty() && !user_errors.contains_key(&t.code) {
            finished.succeeded.push(t.code.clone());
            continue;
        }
        if mine.iter().all(|i| ok[*i] == Some(true)) {
            finished.succeeded.push(t.code.clone());
            if req.vendor == AMPLE {
                ctx.update_state(|s| {
                    let rec = s.ample_installed.entry(t.code.clone()).or_default();
                    rec.plugin_version = None;
                    if req.libraries {
                        rec.library_file = None;
                    }
                })?;
            }
        } else {
            let mut failed: Vec<String> = mine
                .iter()
                .filter(|i| ok[**i] != Some(true))
                .map(|i| with_output(&steps[*i].label, outputs.get(i)))
                .collect();
            if failed.is_empty() {
                failed = user_errors.get(&t.code).cloned().unwrap_or_default();
            }
            finished.failed.push(Failure { code: t.code.clone(), reason: format!("failed: {}", failed.join("; ")) });
        }
    }
    finished.notes.push(if req.permanent {
        "Removed permanently.".into()
    } else {
        "Moved to the Trash. Empty the Trash to free the space (items on an external drive go to that drive's Trash).".into()
    });
    Ok(finished)
}
