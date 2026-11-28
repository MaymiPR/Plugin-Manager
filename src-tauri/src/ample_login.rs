//! Signing in to MyAmpleSound.
//!
//! The app never sees your password. It opens amplesound.net in its own
//! window, you sign in there, and when the account page loads a small script
//! hands that page's HTML back to the app. The window keeps its cookies, so
//! later refreshes usually happen in a hidden window without signing in again.

use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::ctx::{now, AppCtx};

pub const LOGIN_LABEL: &str = "ample-login";

/// Runs inside amplesound.net pages loaded in the sign-in window.
const CAPTURE_SCRIPT: &str = r#"
(function () {
  if (!/(^|\.)amplesound\.net$/i.test(location.hostname)) return;
  function report() {
    var text = document.body ? document.body.innerText : "";
    var ipc = window.__TAURI_INTERNALS__;
    if (!ipc) return;
    if (text.indexOf("My Installers") !== -1 && document.querySelector('a[href*="logout.asp"]')) {
      ipc.invoke("ample_page_captured", { html: document.documentElement.outerHTML });
    } else if (document.querySelector('input[type="password"]')) {
      ipc.invoke("ample_needs_login", {});
    }
  }
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", report);
  } else {
    report();
  }
})();
"#;

fn account_list_url(account_id: Option<&str>) -> String {
    match account_id {
        Some(id) => format!("https://www.amplesound.net/en/account-list.asp?id={id}"),
        None => pm_core::ample::ACCOUNT_URL.to_string(),
    }
}

/// Open (or reuse) the sign-in window. `visible = false` tries a silent refresh first.
pub fn open(app: &AppHandle, visible: bool) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(LOGIN_LABEL) {
        if visible {
            let _ = w.show();
            let _ = w.set_focus();
        }
        return Ok(());
    }
    let account_id = {
        let ctx = app.state::<AppCtx>();
        let s = ctx.state.lock().expect("state lock");
        s.ample_account.as_ref().and_then(|a| a.account_id.clone())
    };
    let url = account_list_url(account_id.as_deref());
    let w = WebviewWindowBuilder::new(
        app,
        LOGIN_LABEL,
        WebviewUrl::External(url.parse().map_err(|e| format!("bad url: {e}"))?),
    )
    .title("Sign in to Ample Sound")
    .inner_size(1050.0, 760.0)
    .visible(visible)
    .initialization_script(CAPTURE_SCRIPT)
    .build()
    .map_err(|e| e.to_string())?;

    if !visible {
        // If nothing came back (slow site, unexpected page), show the window.
        let handle = app.clone();
        let label = w.label().to_string();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(20)).await;
            if let Some(w) = handle.get_webview_window(&label) {
                let _ = w.show();
                let _ = w.set_focus();
            }
        });
    }
    Ok(())
}

#[tauri::command]
pub fn ample_needs_login(app: AppHandle) {
    if let Some(w) = app.get_webview_window(LOGIN_LABEL) {
        let _ = w.show();
        let _ = w.set_focus();
    }
    let _ = app.emit("ample-login-required", ());
}

#[tauri::command]
pub fn ample_page_captured(app: AppHandle, html: String) -> Result<(), String> {
    store_page(&app, &html)?;
    if let Some(w) = app.get_webview_window(LOGIN_LABEL) {
        let _ = w.close();
    }
    Ok(())
}

/// Parse an account page (captured or imported) and remember it.
pub fn store_page(app: &AppHandle, html: &str) -> Result<usize, String> {
    if !pm_core::ample::parse::looks_logged_in(html) {
        return Err("That is not the MyAmpleSound account page (sign in first).".into());
    }
    let account = pm_core::ample::parse_account_page(html);
    let count = account.products.len();
    if count == 0 {
        return Err("Signed in, but no products were found on the account page.".into());
    }
    let ctx = app.state::<AppCtx>();
    ctx.update_state(|s| {
        s.ample_account = Some(account);
        s.ample_fetched_at = Some(now());
    })?;
    let _ = app.emit("ample-account-updated", count);
    Ok(count)
}
