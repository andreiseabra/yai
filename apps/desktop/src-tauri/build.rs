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
        "agent_sessions",
        "agent_start",
        "agent_resume",
        "agent_watch",
        "agent_send",
        "agent_interrupt",
        "agent_approve",
        "agent_answer",
        "agent_mode",
        "agent_context",
        "models_overview",
        "models_pull",
        "models_cancel",
        "models_use",
        "models_bench",
        "audit_list",
        "audit_undo",
        "ext_overview",
        "skill_pick",
        "skill_install",
        "skill_discard",
        "skill_remove",
        "mcp_remove",
        "ext_accept",
    ]);
    if let Err(error) = tauri_build::try_build(tauri_build::Attributes::new().app_manifest(app)) {
        println!("cargo::error={error:#}");
        std::process::exit(1);
    }
}
