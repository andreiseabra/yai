//! The models and audit screens, through a real server. No model is downloaded
//! or started: the loader is a fake and the download site is local.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;
use yai_core::config::remembered_model;
use yai_core::{Calibration, Core, CoreClient, CoreError, Loaded, Loader, LocalModel, ModelServer};
use yai_inference::{
    BackendCaps, ChatChunk, ChatRequest, ChatStream, FakeBackend, FinishReason, InferenceBackend,
    InferenceError,
};
use yai_protocol::*;
use yai_runtime::llama::{Build, Releases};
use yai_runtime::profiles::{Catalog, ModelFile};
use yai_runtime::store::ModelStore;
use yai_server::client::Remote;
use yai_server::{ModelSource, RuntimeSource, Server};

type Log = Arc<Mutex<Vec<String>>>;

fn scratch(name: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("yai-server-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).expect("dir");
    base
}

async fn serve(core: Core, home: &Path, models: ModelSource) -> Remote {
    let server = Server::bind_from(core, home, false, models)
        .await
        .expect("bind");
    let url = format!("http://{}", server.addr());
    tokio::spawn(server.run(std::future::pending()));
    Remote::connect(&url, home).await.expect("connect")
}

/// A turn that asks this backend for anything never ends.
struct Silent;

#[async_trait]
impl InferenceBackend for Silent {
    async fn chat(&self, _: ChatRequest) -> Result<ChatStream, InferenceError> {
        std::future::pending().await
    }

    async fn embed(&self, _: &[String]) -> Result<Vec<Vec<f32>>, InferenceError> {
        Err(InferenceError::Unavailable)
    }

    async fn tokenize(&self, _: &str) -> Result<Vec<u32>, InferenceError> {
        Err(InferenceError::Unavailable)
    }

    fn capabilities(&self) -> BackendCaps {
        BackendCaps {
            context: Some(1000),
            vision: false,
            native_tools: false,
            grammar: false,
        }
    }
}

struct Process(String, Log);

impl ModelServer for Process {
    fn url(&self) -> Option<String> {
        Some("fake".into())
    }

    fn stop(&self) {
        self.1.lock().expect("log").push(format!("stop {}", self.0));
    }
}

struct Fake(Log);

impl Loader for Fake {
    fn load(&self, model: Option<&str>) -> Result<Loaded, CoreError> {
        let id = model.unwrap_or("first").to_owned();
        self.0.lock().expect("log").push(format!("load {id}"));
        if id == "broken" {
            return Err(CoreError::Turn("it does not load".into()));
        }
        let server = Arc::new(Process(id.clone(), self.0.clone()));
        Ok(Loaded {
            model: LocalModel::served_by(id, 1000, server),
            backend: Arc::new(Silent),
        })
    }

    fn calibrate(&self, model: &str) -> Result<Calibration, CoreError> {
        self.0.lock().expect("log").push(format!("bench {model}"));
        Ok(Calibration {
            model: model.into(),
            load_seconds: 1.0,
            prompt_tokens: 1,
            first_token_seconds: 0.5,
            output_tokens: 10,
            tokens_per_second: 20.0,
            default_speed: 10.0,
            threads: Some(4),
            n_cpu_moe: None,
        })
    }
}

async fn settled(remote: &Remote) -> ModelsOverview {
    for _ in 0..500 {
        let all = remote.models().await.expect("models");
        if all.task.is_none() && !all.download.as_ref().is_some_and(|d| d.running) {
            return all;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("still working");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_model_is_exchanged_without_restarting_and_never_during_a_turn() {
    let home = scratch("switch");
    let store = ModelStore::open(&home).expect("store");
    for name in ["first", "second", "broken"] {
        let file = home.join(format!("{name}.gguf"));
        fs::write(&file, b"GGUF").expect("file");
        store.import(&file).expect("import");
    }
    let log = Log::default();
    let core = Core::switchable(Arc::new(Fake(log.clone())), home.clone(), None, |e| {
        e.to_string()
    });
    let remote = serve(core, &home, ModelSource::builtin()).await;
    assert_eq!(settled(&remote).await.current.as_deref(), Some("first"));

    let refused = remote.model("use", "nothing".into()).await;
    assert_eq!(refused.expect_err("unknown").code, "unknown_model");

    remote.model("use", "second".into()).await.expect("use");
    let all = settled(&remote).await;
    assert_eq!(all.current.as_deref(), Some("second"));
    let health = remote.health().await.expect("health");
    assert_eq!(health.model.expect("model").id, "second");
    // The old server is gone before the new one starts.
    assert_eq!(
        *log.lock().expect("log"),
        ["load first", "stop first", "load second"]
    );

    // Remembered for the next start, unless it is gone by then.
    assert_eq!(remembered_model(&home).as_deref(), Some("second"));

    // One that does not load gives the previous one back, and says why.
    remote.model("use", "broken".into()).await.expect("use");
    let all = settled(&remote).await;
    assert_eq!(all.current.as_deref(), Some("second"));
    assert!(all.error.expect("error").contains("does not load"));
    assert_eq!(remembered_model(&home).as_deref(), Some("second"));
    assert_eq!(
        log.lock().expect("log")[3..],
        ["stop second", "load broken", "load second"]
    );
    store.remove("second").expect("remove");
    assert_eq!(remembered_model(&home), None);
    let file = home.join("second.gguf");
    store.import(&file).expect("import");
    log.lock().expect("log").truncate(3);

    remote.model("bench", "first".into()).await.expect("bench");
    let all = settled(&remote).await;
    assert_eq!(all.current.as_deref(), Some("second"));
    let report = all.calibration.expect("report");
    assert_eq!(report.tokens_per_second, Some(20.0));
    assert_eq!(
        log.lock().expect("log")[3..],
        ["stop second", "bench first", "load second"]
    );

    let id = remote
        .start_session(SessionOpts::default())
        .await
        .expect("session");
    let input = UserInput { text: "oi".into() };
    remote.send(id.clone(), input).await.expect("send");
    for action in ["use", "bench"] {
        let refused = remote.model(action, "first".into()).await;
        assert_eq!(refused.expect_err("during a turn").code, "busy");
    }
    remote.interrupt(id).await.expect("interrupt");
}

/// Answers every request with `body`; with `stall`, sends half and then nothing.
fn site(body: Vec<u8>, stall: bool) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("address"));
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for stream in listener.incoming() {
            let mut stream = stream.expect("connection");
            for line in BufReader::new(&stream).lines() {
                if line.expect("request").is_empty() {
                    break;
                }
            }
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let send = if stall { body.len() / 2 } else { body.len() };
            let _ = stream.write_all(&body[..send]);
            if stall {
                held.push(stream);
            }
        }
    });
    url
}

fn catalog(body: &[u8], sha: Option<&str>) -> Catalog {
    let real: String = Sha256::digest(body)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let sha = sha.map_or(real, str::to_owned);
    Catalog::parse(&format!(
        r#"
[budget]
os_reserve_gb = 0.0
app_reserve_gb = 0.0
margin = 0.0

[[models]]
id = "tiny"
display_name = "Pulga"
base_model = "tiny"
license = "Apache-2.0"
license_checked = "2026-01-01"

[[profile]]
id = "P0"
when = [{{ ram_gb_min = 0 }}]
[profile.llm]
model = "tiny"
repo = "x/tiny"
revision = "abc"
files = [{{ path = "tiny.gguf", size = {}, sha256 = "{sha}" }}]
ctx = 100
memory_gb = 0.1
kv_cache_type = "q8_0"
reasoning_budget = 1
spec = {{ type = "ngram-mod", draft_max = 1 }}
"#,
        body.len()
    ))
    .expect("catalogue")
}

async fn downloading(name: &str, stall: bool, sha: Option<&str>) -> Remote {
    let home = scratch(name);
    let body = vec![7; 100_000];
    let source = ModelSource {
        catalog: Some(catalog(&body, sha)),
        base_url: site(body, stall),
        runtime: RuntimeSource::builtin(),
    };
    let core = Core::new(Arc::new(FakeBackend::new(Vec::new()))).with_home(home.clone());
    serve(core, &home, source).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_download_is_asked_by_id_checked_and_can_be_cancelled() {
    let remote = downloading("pull", false, None).await;
    let refused = remote.model("pull", "http://elsewhere/model".into()).await;
    assert_eq!(refused.expect_err("unknown").code, "unknown_model");
    let before = remote.models().await.expect("models");
    let listed = &before.models[0];
    assert_eq!(
        (
            listed.name.as_str(),
            listed.download_bytes,
            listed.installed
        ),
        ("Pulga", Some(100_000), false)
    );
    // Nothing comes down until asked.
    assert_eq!(before.download, None);
    remote.model("pull", "tiny".into()).await.expect("pull");
    let all = settled(&remote).await;
    assert!(all.models[0].installed);
    assert_eq!(all.download.expect("download").received, 100_000);

    let wrong = "0".repeat(64);
    let remote = downloading("hash", false, Some(&wrong)).await;
    remote.model("pull", "tiny".into()).await.expect("pull");
    let all = settled(&remote).await;
    assert!(!all.models[0].installed);
    let error = all.download.expect("download").error.expect("error");
    assert!(error.contains("SHA-256"), "{error}");

    let remote = downloading("cancel", true, None).await;
    remote.model("pull", "tiny".into()).await.expect("pull");
    let second = remote.model("pull", "tiny".into()).await;
    assert_eq!(second.expect_err("one at a time").code, "busy");
    remote.cancel_download().await.expect("cancel");
    let all = settled(&remote).await;
    let download = all.download.expect("download");
    assert!(download.cancelled && download.error.is_none());
    assert!(!all.models[0].installed);
}

/// A release of one archive for this platform, holding a fake `llama-server`.
async fn runtime(name: &str, stall: bool) -> Remote {
    let home = scratch(name);
    let binary = if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    };
    fs::create_dir_all(home.join("src/llama-b1")).expect("dir");
    fs::write(home.join("src/llama-b1").join(binary), b"fake").expect("binary");
    let archive = home.join("llama.tar.gz");
    let packed = std::process::Command::new("tar")
        .arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(home.join("src"))
        .arg("llama-b1")
        .status()
        .expect("tar");
    assert!(packed.success());
    let body = fs::read(&archive).expect("archive");
    let build = |backend: &str| Build {
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        backend: backend.into(),
        files: vec![ModelFile {
            path: "llama.tar.gz".into(),
            size: body.len() as u64,
            sha256: Sha256::digest(&body)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
        }],
    };
    let releases = Releases {
        tag: "b1".into(),
        builds: vec![build("cpu")],
    };
    let installed = releases.clone();
    let source = ModelSource {
        runtime: RuntimeSource {
            releases: Some(releases),
            base_url: site(body.clone(), stall),
            // Only what was installed here counts: not the machine's own.
            found: Arc::new(move |home, _| {
                installed
                    .builds
                    .iter()
                    .any(|build| installed.installed(home, build).is_some())
            }),
        },
        ..ModelSource::builtin()
    };
    let core = Core::new(Arc::new(FakeBackend::new(Vec::new()))).with_home(home.clone());
    serve(core, &home, source).await
}

#[tokio::test(flavor = "multi_thread")]
async fn llama_server_is_installed_only_when_asked_and_can_be_cancelled() {
    let remote = runtime("runtime", false).await;
    let before = remote.models().await.expect("models");
    assert!(!before.runtime.installed);
    assert!(before.runtime.download_bytes.is_some_and(|size| size > 0));
    assert_eq!(before.runtime.version.as_deref(), Some("b1"));
    assert!(before.machine.ram_bytes > 0);
    // Nothing comes down until asked.
    assert_eq!(before.download, None);
    remote.install_runtime().await.expect("install");
    let all = settled(&remote).await;
    let download = all.download.expect("download");
    assert_eq!(download.id, "llama.cpp");
    assert_eq!(download.error, None);
    assert!(all.runtime.installed);

    let remote = runtime("runtime-cancel", true).await;
    remote.install_runtime().await.expect("install");
    let second = remote.install_runtime().await;
    assert_eq!(second.expect_err("one at a time").code, "busy");
    remote.cancel_download().await.expect("cancel");
    let all = settled(&remote).await;
    assert!(all.download.expect("download").cancelled);
    assert!(!all.runtime.installed);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_agent_did_is_listed_filtered_and_undone_once() {
    let base = scratch("audit");
    let (root, home) = (base.join("project"), base.join("yai"));
    fs::create_dir_all(&root).expect("dir");
    let done = |finish| ChatChunk::Done {
        finish,
        usage: Usage::default(),
    };
    let call = ToolCall {
        id: ToolCallId("1".into()),
        name: "write_file".into(),
        arguments: json!({"path": "a.txt", "content": "um\n"}),
    };
    let script = vec![
        vec![ChatChunk::ToolCall(call), done(FinishReason::ToolCalls)],
        vec![ChatChunk::Token("Feito.".into()), done(FinishReason::Stop)],
    ];
    let core = Core::new(Arc::new(FakeBackend::new(script))).with_home(home.clone());
    let remote = serve(core, &home, ModelSource::builtin()).await;
    let opts = SessionOpts {
        workspace: root.to_string_lossy().into_owned(),
        ..SessionOpts::default()
    };
    let id = remote.start_session(opts).await.expect("start");
    let feed = yai_server::feed::Feed::default();
    let (sender, mut events) = mpsc::unbounded_channel();
    assert!(
        feed.watch(&remote, id.clone(), feed.generation(), move |event| {
            sender.send(event).is_ok()
        })
    );
    let input = UserInput {
        text: "crie".into(),
    };
    remote.send(id.clone(), input).await.expect("send");
    loop {
        let event = tokio::time::timeout(Duration::from_secs(30), events.recv());
        match event.await.expect("in time").expect("event") {
            Event::ApprovalNeeded { request } => remote
                .respond_approval(id.clone(), request.id, Decision::AllowOnce)
                .await
                .expect("approve"),
            Event::Result { .. } => break,
            _ => {}
        }
    }
    assert!(root.join("a.txt").exists());

    let mut query = AuditQuery {
        session: Some(id.0.clone()),
        tool: Some("write_file".into()),
        outcome: Some("ok".into()),
        workspace: None,
        limit: 50,
    };
    let entries = remote.audit(&query).await.expect("audit");
    assert_eq!(entries.len(), 1);
    assert!(entries[0].undoable);
    query.outcome = Some("denied".into());
    assert!(remote.audit(&query).await.expect("audit").is_empty());

    let restored = remote.audit_undo(entries[0].id).await.expect("undo");
    assert_eq!(restored.files.len(), 1);
    assert!(!root.join("a.txt").exists());
    let again = remote.audit_undo(entries[0].id).await;
    assert_eq!(again.expect_err("twice").code, "nothing_to_undo");
    let unknown = remote.audit_undo(999).await;
    assert_eq!(unknown.expect_err("unknown").code, "unknown_action");
}
