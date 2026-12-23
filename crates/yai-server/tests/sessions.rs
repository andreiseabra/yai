//! What the sidebar does with saved sessions and recent folders, through a real
//! server. The model is scripted.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use yai_core::{Core, CoreClient};
use yai_inference::{ChatChunk, FakeBackend};
use yai_protocol::*;
use yai_server::Server;
use yai_server::client::Remote;

struct Case {
    base: PathBuf,
    home: PathBuf,
    remote: Remote,
    stop: tokio::sync::oneshot::Sender<()>,
}

impl Case {
    async fn new(name: &str) -> Self {
        let base = std::env::temp_dir().join(format!("yai-sessions-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let home = base.join("yai");
        fs::create_dir_all(&base).expect("dir");
        let replies = vec![vec![ChatChunk::Token("pronto".into())]; 10];
        let core = Core::new(Arc::new(FakeBackend::new(replies))).with_home(home.clone());
        let server = Server::bind(core, &home).await.expect("bind");
        let url = format!("http://{}", server.addr());
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        tokio::spawn(server.run(async {
            let _ = stopped.await;
        }));
        let remote = Remote::connect(&url, &home).await.expect("connect");
        Self {
            base,
            home,
            remote,
            stop,
        }
    }

    fn folder(&self, name: &str) -> String {
        let folder = self.base.join(name);
        fs::create_dir_all(&folder).expect("dir");
        folder.to_string_lossy().into_owned()
    }

    async fn talk(&self, folder: &str, text: &str) -> SessionId {
        let opts = SessionOpts {
            workspace: folder.to_owned(),
            ..SessionOpts::default()
        };
        let id = self.remote.start_session(opts).await.expect("start");
        let mut events = self.remote.events(id.clone());
        let input = UserInput { text: text.into() };
        self.remote.send(id.clone(), input).await.expect("send");
        tokio::time::timeout(Duration::from_secs(30), async {
            while let Some(event) = events.next().await {
                if matches!(event, Event::Result { .. } | Event::Error { .. }) {
                    break;
                }
            }
        })
        .await
        .expect("in time");
        id
    }

    async fn listed(&self, id: &SessionId) -> Option<Session> {
        let all = self.remote.sessions().await.expect("sessions");
        all.into_iter().find(|s| s.id == *id)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_is_renamed_pinned_forked_archived_and_deleted() {
    let case = Case::new("manage").await;
    let id = case.talk(&case.folder("project"), "olá").await;
    let remote = &case.remote;

    for bad in ["", "   ", "a\nb", "a\u{202e}b", &"x".repeat(81)] {
        let refused = remote.rename_session(&id, bad).await;
        assert_eq!(refused.expect_err("refused").code, "bad_request", "{bad:?}");
    }
    remote
        .rename_session(&id, "  Meu nome  ")
        .await
        .expect("rename");
    remote.pin_session(&id, true).await.expect("pin");
    let seen = case.listed(&id).await.expect("listed");
    assert_eq!(
        (seen.title.as_deref(), seen.pinned),
        (Some("Meu nome"), true)
    );

    remote
        .set_mode(id.clone(), PermissionMode::Plan)
        .await
        .expect("mode");
    let copy = remote.fork_session(&id).await.expect("fork");
    assert_ne!(copy.id, id);
    assert_eq!(copy.workspace, seen.workspace);
    assert_eq!(copy.mode, PermissionMode::Plan);
    assert!(!copy.pinned);
    let history = remote.history(id.clone()).await.expect("history");
    remote
        .resume_session(copy.id.clone(), SessionOpts::default())
        .await
        .expect("resume");
    assert_eq!(
        remote.history(copy.id.clone()).await.expect("copy"),
        history
    );

    remote.archive_session(&copy.id).await.expect("archive");
    assert!(case.listed(&copy.id).await.is_none());

    let file = case.home.join("sessions").join(format!("{}.jsonl", id.0));
    let slot = case.home.join("slots").join(format!("{}-model.bin", id.0));
    fs::create_dir_all(case.home.join("slots")).expect("dir");
    fs::write(&slot, "cache").expect("slot");
    remote.delete_session(&id).await.expect("delete");
    assert!(!file.exists() && !slot.exists());
    assert!(case.listed(&id).await.is_none());
    let gone = remote.delete_session(&id).await.expect_err("gone");
    assert_eq!(gone.code, "unknown_session");
    let _ = case.stop.send(());
}

#[tokio::test(flavor = "multi_thread")]
async fn no_id_reaches_outside_the_sessions() {
    let case = Case::new("traversal").await;
    let kept = case.base.join("kept.jsonl");
    fs::write(&kept, "x").expect("write");
    for bad in ["../../kept", "..", "a/b", ""] {
        let id = SessionId(bad.into());
        assert!(case.remote.delete_session(&id).await.is_err(), "{bad:?}");
        assert!(case.remote.fork_session(&id).await.is_err(), "{bad:?}");
        assert!(
            case.remote.rename_session(&id, "n").await.is_err(),
            "{bad:?}"
        );
    }
    assert!(kept.exists());
    let _ = case.stop.send(());
}

#[tokio::test(flavor = "multi_thread")]
async fn recent_folders_are_the_ones_sessions_used_and_open_by_id() {
    let case = Case::new("recent").await;
    let mut folders = Vec::new();
    for n in 0..7 {
        let folder = case.folder(&format!("p{n}"));
        case.talk(&folder, "olá").await;
        folders.push(folder);
    }
    fs::remove_dir_all(&folders[6]).expect("gone");
    let recent = case.remote.recent_workspaces().await.expect("recent");
    let names: Vec<_> = recent.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["p5", "p4", "p3", "p2", "p1"]);

    let opened = case.remote.open_recent(&recent[0].id).await.expect("open");
    assert_eq!(
        (opened.name.as_str(), &opened.path),
        ("p5", &recent[0].path)
    );
    let listing: FsListing = case
        .remote
        .fs(
            "list",
            &FsListRequest {
                workspace: opened.workspace,
                dir: String::new(),
            },
        )
        .await
        .expect("list");
    drop(listing);
    for bad in [folders[0].as_str(), "nope"] {
        let refused = case.remote.open_recent(bad).await.expect_err("refused");
        assert_eq!(refused.code, "unknown_workspace");
    }
    let _ = case.stop.send(());
}
