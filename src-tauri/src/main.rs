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
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            app.manage(ctx::AppCtx::new(data_dir));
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
