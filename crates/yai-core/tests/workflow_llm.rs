//! Plan, implement and review a task with a real model (task 05.5):
//! `YAI_TEST_GGUF=... cargo test -p yai-core --features llm-tests --test workflow_llm -- --nocapture`.

#![cfg(feature = "llm-tests")]

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use yai_core::workflow::{self, Stage};
use yai_core::{Core, CoreClient, InProcess};
use yai_inference::LlamaServerBackend;
use yai_protocol::Language;
use yai_protocol::{Decision, Event, OnQuestion, PermissionMode, SessionOpts, UserInput};

#[tokio::test(flavor = "multi_thread")]
async fn a_task_is_planned_approved_implemented_and_reviewed() {
    let gguf = PathBuf::from(std::env::var_os("YAI_TEST_GGUF").expect("YAI_TEST_GGUF"));
    let base = std::env::temp_dir().join(format!("yai-workflow-{}", std::process::id()));
    let home = base.join("yai");
    fs::create_dir_all(&home).expect("dir");
    let hardware = yai_runtime::hardware::detect().expect("hardware");
    let binary = yai_runtime::llama::locate(&home, &hardware).expect("llama-server");
    let args = ["-m".into(), gguf.into(), "-c".into(), "16384".into()];
    let server =
        yai_runtime::llama::start(binary, args.to_vec(), &home, Vec::new()).expect("start");
    let key = server.api_key.clone();
    let backend = LlamaServerBackend::new(move || server.process.url(), &key, 16384);
    let client = InProcess(Core::new(Arc::new(backend)).with_home(home));

    let root = base.join("project");
    fs::create_dir_all(root.join("src")).expect("dir");
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"contas\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("write");
    let original =
        "pub fn media(v: &[i32]) -> i32 {\n    v.iter().sum::<i32>() / v.len() as i32\n}\n";
    fs::write(root.join("src/lib.rs"), original).expect("write");
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
            .args(args)
            .current_dir(&root)
            .status()
            .expect("git")
            .success();
        assert!(ok, "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&["commit", "-qm", "start"]);
    let opts = SessionOpts {
        workspace: root.to_string_lossy().into_owned(),
        on_question: OnQuestion::Skip,
        ..SessionOpts::default()
    };
    let id = client.start_session(opts).await.expect("session");
    let mut events = client.events(id.clone());
    let task = "em src/lib.rs, `media` deve devolver Option<i32>, com None para uma lista vazia, e ganhar testes";
    let mut mode = PermissionMode::Manual;
    let mut reviewed = false;
    for (stage, request) in [
        (Stage::Plan, task),
        (Stage::Implement, ""),
        (Stage::Review, task),
    ] {
        let (next, text) = workflow::start(stage, request, Language::PtBr, mode);
        if let Some(next) = next {
            mode = next;
            client.set_mode(id.clone(), next).await.expect("mode");
        }
        println!("== {stage:?} in {mode:?}");
        client
            .send(id.clone(), UserInput { text })
            .await
            .expect("send");
        let answer = loop {
            let event = tokio::time::timeout(Duration::from_secs(900), events.next())
                .await
                .expect("in time")
                .expect("event");
            match event {
                // The user approves what is asked while implementing.
                Event::ApprovalNeeded { request } => {
                    println!("  approve {}", request.summary);
                    client
                        .respond_approval(id.clone(), request.id, Decision::AllowOnce)
                        .await
                        .expect("respond");
                }
                Event::ToolCall { call } => {
                    println!("  {} {} {}", call.id.0, call.name, call.arguments);
                    reviewed |= call.name == "task" && call.arguments["agent"] == "revisor";
                }
                Event::Result { text, .. } => break text,
                Event::Error { message, .. } => break message,
                _ => {}
            }
        };
        println!("{answer}");
        if stage == Stage::Plan {
            let plans = root.join("docs/plans");
            assert!(fs::read_dir(plans).is_ok_and(|d| d.count() > 0), "no plan");
            let code = fs::read_to_string(root.join("src/lib.rs")).expect("read");
            assert_eq!(code, original, "planning changed the code");
        }
    }
    let code = fs::read_to_string(root.join("src/lib.rs")).expect("read");
    println!("{code}");
    assert!(code.contains("Option<i32>") && code.contains("#[test]"));
    assert!(reviewed, "no independent review");
}
