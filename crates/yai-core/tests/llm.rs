//! The loop with a real model:
//! `YAI_TEST_GGUF=... cargo test -p yai-core --features llm-tests --test llm -- --nocapture`.

#![cfg(feature = "llm-tests")]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use yai_core::{Core, CoreClient, InProcess};
use yai_inference::LlamaServerBackend;
use yai_protocol::{Decision, Event, SessionOpts, UserInput};

#[tokio::test(flavor = "multi_thread")]
async fn a_local_model_writes_and_runs_a_hello_world() {
    let gguf = PathBuf::from(std::env::var_os("YAI_TEST_GGUF").expect("YAI_TEST_GGUF"));
    let base = std::env::temp_dir().join(format!("yai-hello-{}", std::process::id()));
    let (home, root) = (base.join("yai"), base.join("project"));
    std::fs::create_dir_all(&root).expect("dir");
    let hardware = yai_runtime::hardware::detect().expect("hardware");
    let binary = yai_runtime::llama::locate(&home, &hardware).expect("llama-server");
    let args = ["-m".into(), gguf.into(), "-c".into(), "8192".into()];
    let server =
        yai_runtime::llama::start(binary, args.to_vec(), &home, Vec::new()).expect("start");
    let key = server.api_key.clone();
    let backend = LlamaServerBackend::new(move || server.process.url(), &key, 8192);

    let client = InProcess(Core::new(Arc::new(backend)).with_home(home));
    let opts = SessionOpts {
        workspace: root.to_string_lossy().into_owned(),
        ..SessionOpts::default()
    };
    let id = client.start_session(opts).await.expect("session");
    let mut events = client.events(id.clone());
    let text = "Crie um hello world em Rust no arquivo main.rs e rode com rustc.";
    client
        .send(id.clone(), UserInput { text: text.into() })
        .await
        .expect("send");
    loop {
        let event = tokio::time::timeout(Duration::from_secs(300), events.next())
            .await
            .expect("in time")
            .expect("event");
        match event {
            // The folder is disposable and the model small: everything is allowed.
            Event::ApprovalNeeded { request } => {
                println!("approve: {}", request.summary);
                client
                    .respond_approval(id.clone(), request.id, Decision::AllowOnce)
                    .await
                    .expect("respond");
            }
            Event::ToolCall { call } => println!("call: {} {}", call.name, call.arguments),
            Event::ToolResult { result } => println!("result: {}", result.content),
            Event::Result { text, .. } => {
                println!("answer: {text}");
                break;
            }
            Event::Error { message } => panic!("{message}"),
            _ => {}
        }
    }
    let code = std::fs::read_to_string(root.join("main.rs")).expect("main.rs");
    assert!(code.contains("fn main"), "{code}");
}
