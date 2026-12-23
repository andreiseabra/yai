//! Attached files and the activity panel through a real server.

use std::fs;
use std::sync::Arc;

use yai_core::{Core, CoreClient, CoreError};
use yai_inference::{ChatChunk, FakeBackend, FinishReason};
use yai_protocol::*;
use yai_server::Server;
use yai_server::attach::Attachments;
use yai_server::client::Remote;

#[tokio::test(flavor = "multi_thread")]
async fn picked_files_reach_the_session_and_activity_answers() {
    let base = std::env::temp_dir().join(format!("yai-server-attach-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (root, home) = (base.join("project"), base.join("yai"));
    fs::create_dir_all(&root).expect("dir");
    fs::write(base.join("note.md"), "conteudo").expect("write");
    let script = vec![vec![
        ChatChunk::Token("ok".into()),
        ChatChunk::Done {
            finish: FinishReason::Stop,
            usage: Usage::default(),
        },
    ]];
    let core = Core::new(Arc::new(FakeBackend::new(script))).with_home(home.clone());
    let server = Server::bind(core, &home).await.expect("bind");
    let url = format!("http://{}", server.addr());
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let running = tokio::spawn(server.run(async {
        let _ = stopped.await;
    }));
    let remote = Remote::connect(&url, &home).await.expect("connect");

    let opened: FsOpened = remote
        .fs(
            "open",
            &FsOpenRequest {
                path: root.to_string_lossy().into_owned(),
            },
        )
        .await
        .expect("open");
    let of_folder = ActivityRequest {
        session: None,
        workspace: Some(opened.workspace),
    };
    let found = remote.activity(&of_folder).await.expect("activity");
    assert_eq!(found.folder.map(|f| f.name).as_deref(), Some("project"));
    let gone = ActivityRequest {
        session: None,
        workspace: Some(99),
    };
    let refused = remote.activity(&gone).await.expect_err("gone");
    assert_eq!(refused.code, "unknown_workspace");

    let opts = SessionOpts {
        workspace: root.to_string_lossy().into_owned(),
        ..SessionOpts::default()
    };
    let id = remote.start_session(opts).await.expect("start");
    let store = Attachments::default();
    let picked = store.add(&[base.join("note.md")], Some(8192));
    let files = store.get(&[picked.files[0].id.clone()]).expect("held");

    let huge = SendRequest {
        queue: false,
        text: "leia".into(),
        attachments: vec![AttachedText {
            name: "big".into(),
            body: "x".repeat(60_000),
        }],
    };
    let refused = remote.send_attached(id.clone(), huge).await;
    assert!(matches!(refused, Err(CoreError::Attachments(m)) if m.contains("do not fit")));

    let body = SendRequest {
        queue: false,
        text: "leia".into(),
        attachments: files,
    };
    remote.send_attached(id.clone(), body).await.expect("send");
    let history = remote.history(id.clone()).await.expect("history");
    assert_eq!(history[0].content, "leia");
    assert_eq!(history[0].attachments, ["note.md"]);

    let _ = stop.send(());
    let _ = running.await;
}
