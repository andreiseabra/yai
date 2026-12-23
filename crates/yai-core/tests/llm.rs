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
            Event::Error { message, .. } => panic!("{message}"),
            _ => {}
        }
    }
    let code = std::fs::read_to_string(root.join("main.rs")).expect("main.rs");
    assert!(code.contains("fn main"), "{code}");
}

/// `docs/plano/etapas/01`, "Definição de pronto": with the grammar on, calls the
/// tools cannot read should be close to none. Commands are refused: nothing a
/// small model makes up runs on this machine.
#[tokio::test(flavor = "multi_thread")]
async fn twenty_tasks_produce_no_unreadable_tool_calls() {
    const TASKS: [&str; 20] = [
        "Leia o arquivo notas.txt e diga o que há nele.",
        "Liste os arquivos do projeto.",
        "Procure a palavra alfa no projeto.",
        "Encontre os arquivos .rs.",
        "Crie o arquivo ola.txt com a palavra olá.",
        "No arquivo notas.txt, troque alfa por beta.",
        "Crie src/soma.rs com uma função que soma dois números.",
        "Em main.rs, troque a mensagem por Oi.",
        "Faça uma lista de tarefas com três passos para criar uma calculadora.",
        "Quantas linhas tem main.rs?",
        "Read notas.txt and summarize it.",
        "List the files in the src folder.",
        "Create a README.md with a title.",
        "Add a comment to the top of main.rs.",
        "Find where main is defined.",
        "Create a .gitignore that ignores target.",
        "Crie config.json com o campo nome igual a yai.",
        "Pergunte-me qual linguagem usar antes de criar o projeto.",
        "Mostre a árvore de pastas do projeto.",
        "Apague o conteúdo de notas.txt e escreva vazio.",
    ];
    let gguf = PathBuf::from(std::env::var_os("YAI_TEST_GGUF").expect("YAI_TEST_GGUF"));
    let base = std::env::temp_dir().join(format!("yai-twenty-{}", std::process::id()));
    let home = base.join("yai");
    std::fs::create_dir_all(&home).expect("dir");
    let hardware = yai_runtime::hardware::detect().expect("hardware");
    let binary = yai_runtime::llama::locate(&home, &hardware).expect("llama-server");
    let args = ["-m".into(), gguf.into(), "-c".into(), "8192".into()];
    let server =
        yai_runtime::llama::start(binary, args.to_vec(), &home, Vec::new()).expect("start");
    let key = server.api_key.clone();
    let backend = LlamaServerBackend::new(move || server.process.url(), &key, 8192);
    let client = InProcess(Core::new(Arc::new(backend)).with_home(home));

    let (mut calls, mut invalid, mut failed_turns) = (0, Vec::new(), Vec::new());
    for (number, task) in TASKS.iter().enumerate() {
        let root = base.join(format!("p{number}"));
        std::fs::create_dir_all(root.join("src")).expect("dir");
        std::fs::write(root.join("notas.txt"), "alfa\n").expect("write");
        std::fs::write(
            root.join("main.rs"),
            "fn main() {\n    println!(\"a\");\n}\n",
        )
        .expect("write");
        let opts = SessionOpts {
            workspace: root.to_string_lossy().into_owned(),
            on_question: yai_protocol::OnQuestion::Skip,
            ..SessionOpts::default()
        };
        let id = client.start_session(opts).await.expect("session");
        let mut events = client.events(id.clone());
        client
            .send(
                id.clone(),
                UserInput {
                    text: (*task).into(),
                },
            )
            .await
            .expect("send");
        loop {
            let event = tokio::time::timeout(Duration::from_secs(300), events.next())
                .await
                .expect("in time")
                .expect("event");
            match event {
                Event::ApprovalNeeded { request } => {
                    let decision = if request.call.name == "run_command" {
                        Decision::Deny { instruction: None }
                    } else {
                        Decision::AllowOnce
                    };
                    client
                        .respond_approval(id.clone(), request.id, decision)
                        .await
                        .expect("respond");
                }
                Event::ToolCall { .. } => calls += 1,
                Event::ToolResult { result }
                    if result.content.starts_with("invalid arguments")
                        || result.content.starts_with("unknown tool") =>
                {
                    invalid.push(result.content);
                }
                Event::Result { .. } => break,
                Event::Error { message, .. } => {
                    failed_turns.push(format!("{number}: {message}"));
                    break;
                }
                _ => {}
            }
        }
    }
    println!("calls: {calls}; invalid: {invalid:#?}; turns that failed: {failed_turns:#?}");
    assert!(invalid.len() * 20 <= calls, "more than 5% invalid");
}
