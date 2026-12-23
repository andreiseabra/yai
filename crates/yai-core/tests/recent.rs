//! Scratch folders are not offered again as the user's projects.

use std::path::PathBuf;
use std::sync::Arc;

use yai_core::{Core, CoreClient, InProcess};
use yai_inference::FakeBackend;
use yai_protocol::SessionOpts;

#[tokio::test]
async fn a_temporary_folder_is_not_a_recent_project() {
    // Under `target`, so that Yai's folder is not a temporary one.
    let base =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("recent-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let scratch = std::env::temp_dir().join(format!("yai-scratch-{}", std::process::id()));
    let project = base.join("project");
    std::fs::create_dir_all(&project).expect("dir");
    std::fs::create_dir_all(&scratch).expect("dir");
    let core = Core::new(Arc::new(FakeBackend::default())).with_home(base.join("home"));
    for folder in [&project, &scratch] {
        let opts = SessionOpts {
            workspace: folder.to_string_lossy().into_owned(),
            ..SessionOpts::default()
        };
        InProcess(core.clone())
            .start_session(opts)
            .await
            .expect("session");
    }
    let names: Vec<_> = core
        .recent_folders()
        .expect("recent")
        .iter()
        .map(|folder| folder.file_name().map(|n| n.to_owned()))
        .collect();
    assert_eq!(names, [Some("project".into())]);
}
