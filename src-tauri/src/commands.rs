use std::path::PathBuf;
use std::sync::atomic::Ordering;

use pm_core::settings::{Settings, AMPLE, SONNOX};
use pm_core::sonnox::{self, SonnoxStatus};
use pm_core::status::{self, ProductStatus};
use pm_core::{ample, download, library, scan};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::ample_login;
use crate::ctx::AppCtx;
use crate::installer::{self, InstallRequest};

#[derive(Serialize)]
pub struct AmpleOverview {
    signed_in_as: Option<String>,
    fetched_at: Option<String>,
    products: Vec<ProductStatus>,
    /// Folders/drives the app is not allowed to read.
    blocked: Vec<PathBuf>,
}

#[derive(Serialize)]
pub struct SonnoxOverview {
    fetched_at: Option<String>,
    products: Vec<SonnoxStatus>,
}

#[derive(Serialize)]
pub struct Overview {
    ample: AmpleOverview,
    sonnox: SonnoxOverview,
    busy: bool,
}

/// Scan this Mac and compare with the last known account page.
#[tauri::command]
pub async fn get_overview(app: AppHandle) -> Result<Overview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = app.state::<AppCtx>();
        let settings = ctx.settings();
        let bundles = scan::scan_all(&scan::dirs_to_scan(&settings));
        let s = ctx.state.lock().expect("state lock").clone();

        let av = settings.vendor(AMPLE);
        let mut search: Vec<PathBuf> = av.library_search_dirs.clone();
        search.extend(av.library_root.clone());
        search.extend(av.library_overrides.values().cloned());
        let (products, blocked) = s
            .ample_account
            .as_ref()
            .map(|a| {
                let found = status::ample_library_search(&a.products, &search);
                (
                    status::ample_statuses(&a.products, &bundles, &s.ample_installed, &av.formats, &found.found),
                    found.blocked,
                )
            })
            .unwrap_or_default();

        let sv = settings.vendor(SONNOX);
        let catalog = s.sonnox_feed.as_deref().map(sonnox::catalog).unwrap_or_default();
        Overview {
            ample: AmpleOverview {
                signed_in_as: s.ample_account.as_ref().and_then(|a| a.user_id.clone()),
                fetched_at: s.ample_fetched_at.clone(),
                products,
                blocked,
            },
            sonnox: SonnoxOverview {
                fetched_at: s.sonnox_fetched_at.clone(),
                products: sonnox::statuses(&catalog, &bundles, &sv.formats, sv.show_legacy, &s.sonnox_aliases),
            },
            busy: ctx.busy.load(Ordering::SeqCst),
        }
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_settings(ctx: State<'_, AppCtx>) -> Settings {
    ctx.settings()
}

#[tauri::command]
pub fn save_settings(ctx: State<'_, AppCtx>, settings: Settings) -> Result<Settings, String> {
    for v in settings.vendors.values() {
        for p in v.library_root.iter().chain(v.library_overrides.values()) {
            library::validate_library_path(p).map_err(|e| e.to_string())?;
        }
    }
    if settings.max_parallel_downloads == 0 || settings.max_parallel_downloads > 8 {
        return Err("Parallel downloads must be between 1 and 8.".into());
    }
    settings.save(&ctx.paths.settings).map_err(|e| e.to_string())?;
    *ctx.settings.lock().expect("settings lock") = settings.clone();
    Ok(settings)
}

/// Check one folder against Ample's path rules (for instant feedback in Settings).
#[tauri::command]
pub fn check_library_path(path: PathBuf) -> Result<(), String> {
    library::validate_library_path(&path).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn ample_sign_in(app: AppHandle) -> Result<(), String> {
    ample_login::open(&app, true)
}

/// Refresh from the website; falls back to showing the sign-in window.
#[tauri::command]
pub fn ample_refresh(app: AppHandle) -> Result<(), String> {
    ample_login::open(&app, false)
}

/// Load a page saved from the browser (File > Save Page As).
#[tauri::command]
pub fn ample_import_html(app: AppHandle, path: PathBuf) -> Result<usize, String> {
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    ample_login::store_page(&app, &String::from_utf8_lossy(&bytes))
}

#[tauri::command]
pub fn ample_sign_out(app: AppHandle, ctx: State<'_, AppCtx>) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(ample_login::LOGIN_LABEL) {
        let _ = w.close();
    }
    // Opening the logout page in a hidden window clears the site session.
    let _ = tauri::WebviewWindowBuilder::new(
        &app,
        "ample-logout",
        tauri::WebviewUrl::External(
            "https://www.amplesound.net/en/logout.asp".parse().expect("static url"),
        ),
    )
    .visible(false)
    .build()
    .map(|w| {
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            let _ = w.close();
        })
    });
    ctx.update_state(|s| {
        s.ample_account = None;
        s.ample_fetched_at = None;
    })
}

#[tauri::command]
pub fn install(app: AppHandle, request: InstallRequest) -> Result<(), String> {
    installer::start(app, request)
}

#[tauri::command]
pub fn cancel_install(ctx: State<'_, AppCtx>) {
    ctx.cancel.store(true, Ordering::SeqCst);
}

/// Treat an already-installed library as current (when it was installed
/// before this app existed and you know it is the latest).
#[tauri::command]
pub fn ample_mark_library_current(ctx: State<'_, AppCtx>, code: String) -> Result<(), String> {
    let file = {
        let s = ctx.state.lock().expect("state lock");
        s.ample_account
            .as_ref()
            .and_then(|a| a.products.iter().find(|p| p.code == code))
            .and_then(|p| p.library.as_ref())
            .map(|l| l.file_name.clone())
    };
    let file = file.ok_or("Unknown product")?;
    ctx.update_state(|s| {
        s.ample_installed.entry(code).or_default().library_file = Some(file);
    })
}

#[tauri::command]
pub fn last_install_log(ctx: State<'_, AppCtx>) -> Option<PathBuf> {
    let p = ctx.paths.work.join("last-install.log");
    p.exists().then_some(p)
}

/// Download the latest Sonnox installer list.
#[tauri::command]
pub async fn sonnox_refresh(app: AppHandle) -> Result<usize, String> {
    let feed = sonnox::fetch_feed(&download::client()).await.map_err(|e| e.to_string())?;
    let n = sonnox::catalog(&feed).len();
    let ctx = app.state::<AppCtx>();
    ctx.update_state(|s| {
        s.sonnox_feed = Some(feed);
        s.sonnox_fetched_at = Some(crate::ctx::now());
    })?;
    Ok(n)
}

/// Point an Ample plugin at a library folder that was found (e.g. on an external drive).
#[tauri::command]
pub fn ample_link_library(code: String, path: PathBuf) -> Result<(), String> {
    library::link_library(&ample::inst_plist_path(&code), &path).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn uninstall_preview(app: AppHandle, request: crate::remover::UninstallRequest) -> Result<crate::remover::Preview, String> {
    tauri::async_runtime::spawn_blocking(move || crate::remover::preview(&app, &request))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn uninstall(app: AppHandle, request: crate::remover::UninstallRequest) -> Result<(), String> {
    crate::remover::start(app, request)
}

/// Size on disk of installed files and folders, in bytes.
#[tauri::command]
pub async fn measure_sizes(paths: Vec<PathBuf>) -> Result<std::collections::BTreeMap<PathBuf, u64>, String> {
    tauri::async_runtime::spawn_blocking(move || pm_core::uninstall::sizes(&paths))
        .await
        .map_err(|e| e.to_string())
}

/// Download sizes, asked from the server once per file and remembered.
#[tauri::command]
pub async fn remote_sizes(app: AppHandle, urls: Vec<String>) -> Result<std::collections::BTreeMap<String, u64>, String> {
    let ctx = app.state::<AppCtx>();
    let known = ctx.state.lock().expect("state lock").remote_sizes.clone();
    let missing: Vec<String> = urls.iter().filter(|u| !known.contains_key(*u)).cloned().collect();
    let client = download::client();
    let mut fetched = std::collections::BTreeMap::new();
    for chunk in missing.chunks(8) {
        let futs = chunk.iter().map(|u| {
            let c = client.clone();
            let u = u.clone();
            async move { (u.clone(), download::remote_size(&c, &u).await) }
        });
        for (u, size) in futures_util::future::join_all(futs).await {
            if let Some(n) = size {
                fetched.insert(u, n);
            }
        }
    }
    if !fetched.is_empty() {
        ctx.update_state(|s| s.remote_sizes.extend(fetched.clone()))?;
    }
    Ok(urls
        .into_iter()
        .filter_map(|u| known.get(&u).or_else(|| fetched.get(&u)).map(|n| (u, *n)))
        .collect())
}

/// Open Ample Sound's Activation Manager.
#[tauri::command]
pub fn ample_open_activation() -> Result<(), String> {
    let root = PathBuf::from(ample::APP_ROOT);
    let mut candidates = vec![root.join("ActivationManager3.app")];
    if let Ok(entries) = std::fs::read_dir(&root) {
        candidates.extend(entries.flatten().map(|e| e.path()).filter(|p| {
            let n = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            n.contains("activation") && n.ends_with(".app")
        }));
    }
    let app = candidates
        .into_iter()
        .find(|p| p.exists())
        .ok_or("Ample Sound's Activation Manager is not installed. It comes with any Ample plugin; install one first.")?;
    std::process::Command::new("/usr/bin/open").arg(&app).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

/// Open sonnox.com in the app's Sonnox window so you can sign in.
#[tauri::command]
pub fn sonnox_sign_in(app: AppHandle) -> Result<(), String> {
    crate::sonnox_web::sign_in(&app)
}

/// Which drives the app can read, and the libraries on each.
#[tauri::command]
pub async fn drive_report(app: AppHandle) -> Result<Vec<library::DriveAccess>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = app.state::<AppCtx>();
        let vs = ctx.settings().vendor(AMPLE);
        let names: Vec<(String, String)> = ctx
            .state
            .lock()
            .expect("state lock")
            .ample_account
            .as_ref()
            .map(|a| a.products.iter().map(|p| (p.code.clone(), p.name.clone())).collect())
            .unwrap_or_default();
        let mut extra = vs.library_search_dirs.clone();
        extra.extend(vs.library_root.clone());
        library::drive_report(&extra, &names)
    })
    .await
    .map_err(|e| e.to_string())
}

/// Open System Settings > Privacy & Security > Files and Folders.
#[tauri::command]
pub fn open_privacy_settings() -> Result<(), String> {
    std::process::Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders")
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Say which Sonnox product an unrecognised plugin belongs to (or undo it with `None`).
#[tauri::command]
pub fn sonnox_assign(ctx: State<'_, AppCtx>, name: String, product: Option<String>) -> Result<(), String> {
    let key = sonnox::match_key(&name);
    if key.is_empty() {
        return Err("That plugin name can't be matched.".into());
    }
    ctx.update_state(|s| match product {
        Some(p) => {
            s.sonnox_aliases.insert(key, p);
        }
        None => {
            s.sonnox_aliases.remove(&key);
        }
    })
}

/// Your "plugin belongs to product" choices (plugin name key -> product id).
#[tauri::command]
pub fn sonnox_aliases(ctx: State<'_, AppCtx>) -> std::collections::BTreeMap<String, String> {
    ctx.state.lock().expect("state lock").sonnox_aliases.clone()
}
