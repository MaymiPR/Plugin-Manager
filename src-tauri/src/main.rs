// Prevents an extra console window on Windows release builds; harmless on macOS.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ample_login;
mod commands;
mod ctx;
mod installer;
mod remover;
mod sonnox_web;

use tauri::Manager;

fn main() {
    // Started by the app itself, as root, for one install session.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--root-worker") {
        let dir = std::path::PathBuf::from(args.get(2).expect("--root-worker needs a folder"));
        let code = match pm_core::worker::run(&dir) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("root worker: {e}");
                1
            }
        };
        std::process::exit(code);
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let ctx = ctx::AppCtx::new(data_dir);
            // Leftovers from an interrupted batch: job folders, and the old
            // library unpack folder older versions put on the library drive.
            let work = ctx.paths.work.clone();
            let roots: Vec<std::path::PathBuf> = ctx
                .settings()
                .vendors
                .values()
                .filter_map(|v| v.library_root.clone())
                .chain(std::iter::once(pm_core::plan::DEFAULT_LIBRARY_ROOT.into()))
                .collect();
            std::thread::spawn(move || {
                if let Ok(entries) = std::fs::read_dir(&work) {
                    for e in entries.flatten() {
                        let n = e.file_name().to_string_lossy().to_string();
                        if n.starts_with("job-") || n.starts_with("session-") || n.starts_with("batch-") || n.starts_with("remove-") {
                            let _ = std::fs::remove_dir_all(e.path());
                        }
                    }
                }
                for r in roots {
                    let _ = std::fs::remove_dir_all(r.join(".plugin-manager-staging"));
                }
            });
            app.manage(ctx);
            // Ask for external-drive access at launch, not mid-install.
            std::thread::spawn(pm_core::library::touch_drives);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_overview,
            commands::get_settings,
            commands::save_settings,
            commands::check_library_path,
            commands::ample_sign_in,
            commands::ample_refresh,
            commands::ample_import_html,
            commands::ample_sign_out,
            commands::install,
            commands::cancel_install,
            commands::ample_mark_library_current,
            commands::last_install_log,
            commands::sonnox_refresh,
            commands::ample_link_library,
            commands::uninstall_preview,
            commands::uninstall,
            commands::measure_sizes,
            commands::remote_sizes,
            commands::ample_open_activation,
            commands::sonnox_sign_in,
            commands::drive_report,
            commands::open_privacy_settings,
            commands::sonnox_assign,
            commands::sonnox_aliases,
            ample_login::ample_page_captured,
            ample_login::ample_needs_login,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Plugin Manager");
}
