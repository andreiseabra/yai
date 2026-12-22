fn main() {
    // Naming the commands makes each one need a permission (`capabilities/`).
    let app = tauri_build::AppManifest::new().commands(&[
        "server_status",
        "open_folder",
        "fs_list",
        "fs_read",
        "fs_write",
        "fs_search",
        "fs_close",
        "set_unsaved",
        "terminal_open",
        "terminal_write",
        "terminal_resize",
        "terminal_ack",
        "terminal_close",
    ]);
    if let Err(error) = tauri_build::try_build(tauri_build::Attributes::new().app_manifest(app)) {
        println!("cargo::error={error:#}");
        std::process::exit(1);
    }
}
