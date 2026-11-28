//! Sonnox downloads through a real browser window.
//!
//! Sonnox's download server refuses plain requests (401), so the app downloads
//! the way the website does: a window (hidden unless you need to sign in)
//! opens sonnox.com/installer-database and clicks the product's own download
//! link, using your sonnox.com sign-in. The app catches the file and installs it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::webview::{DownloadEvent, PageLoadEvent};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::oneshot;

pub const LABEL: &str = "sonnox-web";
const INSTALLERS_URL: &str = "https://sonnox.com/installer-database";
const LOGIN_URL: &str = "https://sonnox.com/login.php";

struct Pending {
    key: String,
    dest: PathBuf,
    active_url: Option<String>,
    started: Option<oneshot::Sender<()>>,
    done: Option<oneshot::Sender<Result<PathBuf, String>>>,
}

#[derive(Default, Clone)]
pub struct WebDownloads {
    pending: Arc<Mutex<Vec<Pending>>>,
    page_ready: Arc<AtomicBool>,
}

fn key_of(url: &str) -> String {
    pm_core::sonnox::file_name_from_url(url.split('?').next().unwrap_or(url)).to_ascii_lowercase()
}

/// The Sonnox window, created hidden on the installers page if needed.
fn window(app: &AppHandle, visible: bool, url: &str) -> Result<tauri::WebviewWindow, String> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Ok(w);
    }
    let dl = app.state::<crate::ctx::AppCtx>().sonnox_web.clone();
    dl.page_ready.store(false, Ordering::SeqCst);
    let on_dl = dl.clone();
    let on_load = dl.page_ready.clone();
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(url.parse().map_err(|e| format!("{e}"))?))
        .title("Sonnox")
        .inner_size(1100.0, 780.0)
        .visible(visible)
        .on_page_load(move |_w, payload| {
            if payload.event() == PageLoadEvent::Finished {
                on_load.store(true, Ordering::SeqCst);
            }
        })
        .on_download(move |_w, event| {
            let mut pending = on_dl.pending.lock().expect("downloads lock");
            match event {
                DownloadEvent::Requested { url, destination } => {
                    let key = key_of(url.as_str());
                    let idx = pending
                        .iter()
                        .position(|p| p.active_url.is_none() && p.key == key)
                        .or_else(|| pending.iter().position(|p| p.active_url.is_none()));
                    if let Some(i) = idx {
                        let p = &mut pending[i];
                        *destination = p.dest.clone();
                        p.active_url = Some(url.to_string());
                        if let Some(tx) = p.started.take() {
                            let _ = tx.send(());
                        }
                    }
                    true
                }
                DownloadEvent::Finished { url, path, success } => {
                    let url = url.to_string();
                    if let Some(i) = pending.iter().position(|p| p.active_url.as_deref() == Some(url.as_str())) {
                        let mut p = pending.remove(i);
                        let result = if success {
                            Ok(path.unwrap_or(p.dest.clone()))
                        } else {
                            Err("the download did not finish".to_string())
                        };
                        if let Some(tx) = p.done.take() {
                            let _ = tx.send(result);
                        }
                    }
                    true
                }
                _ => true,
            }
        })
        .build()
        .map_err(|e| e.to_string())
}

/// Show sonnox.com so you can sign in. Close the window when done.
pub fn sign_in(app: &AppHandle) -> Result<(), String> {
    let w = window(app, true, LOGIN_URL)?;
    let _ = w.navigate(LOGIN_URL.parse().expect("static url"));
    let _ = w.show();
    let _ = w.set_focus();
    Ok(())
}

/// Download one Sonnox installer to `dest` by clicking its link on the installers page.
pub async fn download(app: &AppHandle, url: &str, dest: &Path) -> Result<PathBuf, String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let _ = std::fs::remove_file(dest);

    let dl = app.state::<crate::ctx::AppCtx>().sonnox_web.clone();
    let w = window(app, false, INSTALLERS_URL)?;
    let on_installers = w.url().map(|u| u.as_str().contains("installer-database")).unwrap_or(false);
    if !on_installers {
        dl.page_ready.store(false, Ordering::SeqCst);
        w.navigate(INSTALLERS_URL.parse().expect("static url")).map_err(|e| e.to_string())?;
    }
    for _ in 0..60 {
        if dl.page_ready.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    let (started_tx, started_rx) = oneshot::channel();
    let (done_tx, done_rx) = oneshot::channel();
    dl.pending.lock().expect("downloads lock").push(Pending {
        key: key_of(url),
        dest: dest.to_path_buf(),
        active_url: None,
        started: Some(started_tx),
        done: Some(done_tx),
    });

    // Click the product's own link once the list has loaded.
    let js = format!(
        r#"(function (u) {{
  function go() {{
    var a = Array.prototype.find.call(document.querySelectorAll("a[href]"), function (x) {{ return x.href === u; }});
    if (a) {{ a.click(); return true; }}
    return false;
  }}
  if (go()) return;
  var n = 0;
  var t = setInterval(function () {{
    if (go()) {{ clearInterval(t); }}
    else if (++n > 40) {{ clearInterval(t); window.location.href = u; }}
  }}, 500);
}})({});"#,
        serde_json::to_string(url).expect("string")
    );
    w.eval(&js).map_err(|e| e.to_string())?;

    let forget = || {
        dl.pending.lock().expect("downloads lock").retain(|p| p.dest != dest);
    };
    if tokio::time::timeout(Duration::from_secs(60), started_rx).await.is_err() {
        forget();
        return Err("Sonnox did not start the download. Click Sign in on the Sonnox tab, sign in to sonnox.com, close that window and try again. You can also download the installer yourself and use Install from file.".into());
    }
    match tokio::time::timeout(Duration::from_secs(45 * 60), done_rx).await {
        Ok(Ok(r)) => r,
        _ => {
            forget();
            Err("the Sonnox download did not finish".into())
        }
    }
}
