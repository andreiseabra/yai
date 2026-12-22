fn main() {
    // Naming the commands makes each one need a permission (`capabilities/`).
    let app = tauri_build::AppManifest::new().commands(&["server_status"]);
    if let Err(error) = tauri_build::try_build(tauri_build::Attributes::new().app_manifest(app)) {
        println!("cargo::error={error:#}");
        std::process::exit(1);
    }
}
