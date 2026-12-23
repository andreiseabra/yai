//! Each built-in skill used in a small task by a real model (task 05.3):
//! `YAI_TEST_GGUF=... cargo test -p yai-core --features llm-tests --test builtin_skills -- --nocapture`.
//! `YAI_TEST_SKILL=<name>` runs one of them.

#![cfg(feature = "llm-tests")]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use yai_core::{Core, CoreClient, InProcess};
use yai_inference::LlamaServerBackend;
use yai_protocol::{Decision, Event, OnQuestion, PermissionMode, SessionOpts, UserInput};

struct Case {
    skill: &'static str,
    request: &'static str,
    /// Whether the folder and the answer show the task was done.
    done: fn(&Path, &str) -> bool,
}

fn any_file(folder: &Path, test: &dyn Fn(&str, &str) -> bool) -> bool {
    let Ok(entries) = fs::read_dir(folder) else {
        return false;
    };
    entries.filter_map(Result::ok).any(|entry| {
        let path = entry.path();
        if path.is_dir() {
            any_file(&path, test)
        } else {
            let name = path.to_string_lossy();
            fs::read_to_string(&path).is_ok_and(|text| test(&name, &text))
        }
    })
}

const CASES: [Case; 6] = [
    Case {
        skill: "arquitetura-de-software",
        request: "Proponha a arquitetura de um encurtador de links pequeno e grave em docs/arquitetura.md.",
        done: |root, _| {
            fs::read_to_string(root.join("docs/arquitetura.md"))
                .is_ok_and(|t| t.to_lowercase().contains("decis"))
        },
    },
    Case {
        skill: "plano-de-implementacao",
        // The model did not open this one by itself: it is asked for by name.
        request: "Use a skill plano-de-implementacao para planejar uma função de subtração neste projeto.",
        done: |root, _| any_file(&root.join("docs/plans"), &|_, t| t.contains("lib.rs")),
    },
    Case {
        skill: "revisao-de-codigo",
        request: "Revise o código de src/lib.rs.",
        done: |_, answer| {
            let answer = answer.to_lowercase();
            answer.contains("zero") || answer.contains("vazi")
        },
    },
    Case {
        skill: "testes",
        // Asked for by name, as above.
        request: "Use a skill testes para adicionar testes à função media em src/lib.rs.",
        done: |root, _| {
            any_file(root, &|name, t| {
                name.ends_with(".rs") && t.contains("#[test]")
            })
        },
    },
    Case {
        skill: "criar-skill",
        request: "Crie uma skill chamada mensagem-de-commit que ensina a escrever mensagens de commit curtas em inglês.",
        done: |root, _| {
            yai_ext::skills::Skills::discover(&[(root.join("skills"), None)])
                .names()
                .contains(&"mensagem-de-commit")
        },
    },
    Case {
        skill: "criar-servidor-mcp",
        request: "Crie um servidor MCP em Python com uma ferramenta que soma dois números.",
        done: |root, _| {
            any_file(root, &|name, t| {
                name.ends_with(".py") && t.contains("FastMCP")
            })
        },
    },
];

#[tokio::test(flavor = "multi_thread")]
async fn each_built_in_skill_is_used_and_the_task_done() {
    let gguf = PathBuf::from(std::env::var_os("YAI_TEST_GGUF").expect("YAI_TEST_GGUF"));
    let only = std::env::var("YAI_TEST_SKILL").ok();
    let base = std::env::temp_dir().join(format!("yai-builtin-{}", std::process::id()));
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

    let mut failed = Vec::new();
    for case in CASES
        .iter()
        .filter(|c| only.as_deref().is_none_or(|only| only == c.skill))
    {
        let root = base.join(case.skill);
        fs::create_dir_all(root.join("src")).expect("dir");
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"contas\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .expect("write");
        fs::write(
            root.join("src/lib.rs"),
            "pub fn media(v: &[i32]) -> i32 {\n    v.iter().sum::<i32>() / v.len() as i32\n}\n",
        )
        .expect("write");
        let opts = SessionOpts {
            workspace: root.to_string_lossy().into_owned(),
            mode: PermissionMode::AcceptEdits,
            on_question: OnQuestion::Skip,
            ..SessionOpts::default()
        };
        let id = client.start_session(opts).await.expect("session");
        let mut events = client.events(id.clone());
        client
            .send(
                id.clone(),
                UserInput {
                    text: case.request.into(),
                },
            )
            .await
            .expect("send");
        let mut used = false;
        let answer = loop {
            let event = tokio::time::timeout(Duration::from_secs(900), events.next())
                .await
                .expect("in time")
                .expect("event");
            match event {
                Event::ApprovalNeeded { request } => client
                    .respond_approval(id.clone(), request.id, Decision::Deny { instruction: None })
                    .await
                    .expect("respond"),
                Event::ToolCall { call } => {
                    println!("  {} {}", call.name, call.arguments);
                    used |= call.name == "skill" && call.arguments["name"] == case.skill;
                }
                Event::Result { text, .. } => break text,
                Event::Error { message, .. } => break message,
                _ => {}
            }
        };
        let done = (case.done)(&root, &answer);
        println!("SKILL {}: used {used}, done {done}\n{answer}", case.skill);
        if !(used && done) {
            failed.push(case.skill);
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}
