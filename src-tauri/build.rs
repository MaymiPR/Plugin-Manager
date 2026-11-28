fn main() {
    // Every app command gets a permission ("allow-install", ...). The main
    // window gets them through permissions/main-window.toml; the Ample Sound
    // sign-in window (a remote site) only gets the two capture commands.
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "get_overview",
            "get_settings",
            "save_settings",
            "check_library_path",
            "ample_sign_in",
            "ample_refresh",
            "ample_import_html",
            "ample_sign_out",
            "install",
            "cancel_install",
            "ample_mark_library_current",
            "last_install_log",
            "sonnox_refresh",
            "ample_link_library",
            "uninstall_preview",
            "uninstall",
            "measure_sizes",
            "remote_sizes",
            "ample_open_activation",
            "sonnox_sign_in",
            "drive_report",
            "open_privacy_settings",
            "sonnox_assign",
            "sonnox_aliases",
            "ample_page_captured",
            "ample_needs_login",
        ]),
    ))
    .expect("failed to run tauri-build");
}
