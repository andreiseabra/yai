//! `yai acp` driven by the SDK's own client.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    CancelNotification, ContentBlock, InitializeRequest, NewSessionRequest,
    RequestPermissionOutcome, RequestPermissionRequest, RequestPermissionResponse,
    SelectedPermissionOutcome, SessionNotification, SetSessionModeRequest, StopReason, TextContent,
};
use agent_client_protocol::v1::schema::{
    ClientCapabilities, CreateElicitationRequest, CreateElicitationResponse,
    ElicitationAcceptAction, ElicitationAction, ElicitationCapabilities, ElicitationContentValue,
    ElicitationFormCapabilities, EmbeddedResource, EmbeddedResourceResource, PromptRequest,
    ResourceLink, TextResourceContents,
};
use agent_client_protocol::{Agent, Client};
use serde_json::json;
use yai_cli::acp::{Settings, agent};
use yai_core::Core;
use yai_core::config::Config;
use yai_inference::{ChatChunk, FakeBackend, FinishReason};
use yai_protocol::{Language, ToolCall, ToolCallId, Usage};

fn call(name: &str, arguments: serde_json::Value) -> Vec<ChatChunk> {
    vec![
        ChatChunk::ToolCall(ToolCall {
            id: ToolCallId("1".into()),
            name: name.into(),
            arguments,
        }),
        ChatChunk::Done {
            finish: FinishReason::ToolCalls,
            usage: Usage::default(),
        },
    ]
}

fn says(text: &str) -> Vec<ChatChunk> {
    vec![
        ChatChunk::Token(text.into()),
        ChatChunk::Done {
            finish: FinishReason::Stop,
            usage: Usage::default(),
        },
    ]
}

fn folder(name: &str) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("yai-acp-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("project/.git")).expect("dir");
    (base.join("project"), base.join("home"))
}

/// Runs one prompt, answering permissions with `answer` (`None` cancels the
/// turn instead). Returns the updates, the questions and how it stopped.
async fn run(
    name: &str,
    script: Vec<Vec<ChatChunk>>,
    answer: Option<&'static str>,
) -> (PathBuf, String, String, StopReason) {
    drive(folder(name), script, answer).await
}

async fn drive(
    (root, home): (PathBuf, PathBuf),
    script: Vec<Vec<ChatChunk>>,
    answer: Option<&'static str>,
) -> (PathBuf, String, String, StopReason) {
    let core = Core::new(Arc::new(FakeBackend::new(script))).with_home(home.clone());
    let server = agent(
        core,
        Settings {
            home: Some(home),
            flags: Config::default(),
            language: Language::PtBr,
        },
    );
    let updates = Arc::new(Mutex::new(String::new()));
    let questions = Arc::new(Mutex::new(String::new()));
    let stopped = Arc::new(Mutex::new(None));
    let (seen, asked, ended) = (updates.clone(), questions.clone(), stopped.clone());
    let cwd = root.clone();
    let session = Client
        .v1()
        .on_receive_notification(
            async move |note: SessionNotification, _agent| {
                let line = serde_json::to_string(&note.update).unwrap_or_default();
                seen.lock().expect("lock").push_str(&line);
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: RequestPermissionRequest,
                        responder,
                        agent: ConnectionTo<Agent>| {
                let line = serde_json::to_string(&request).unwrap_or_default();
                asked.lock().expect("lock").push_str(&line);
                let outcome = match answer {
                    Some(id) => {
                        RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(id))
                    }
                    None => {
                        agent.send_notification(CancelNotification::new(request.session_id))?;
                        RequestPermissionOutcome::Cancelled
                    }
                };
                responder.respond(RequestPermissionResponse::new(outcome))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(server, async move |agent: ConnectionTo<Agent>| {
            agent
                .send_request(InitializeRequest::new(ProtocolVersion::V1))
                .block_task()
                .await?;
            let session = agent
                .send_request(NewSessionRequest::new(cwd))
                .block_task()
                .await?;
            let modes = session.modes.expect("modes");
            assert_eq!(&*modes.current_mode_id.0, "manual");
            assert!(
                agent
                    .send_request(SetSessionModeRequest::new(
                        session.session_id.clone(),
                        "fullAccess"
                    ))
                    .block_task()
                    .await
                    .is_err()
            );
            let done = agent
                .send_request(PromptRequest::new(
                    session.session_id,
                    vec![ContentBlock::Text(TextContent::new("faça".to_owned()))],
                ))
                .block_task()
                .await?;
            *ended.lock().expect("lock") = Some(done.stop_reason);
            Ok(())
        });
    tokio::time::timeout(std::time::Duration::from_secs(60), session)
        .await
        .expect("in time")
        .expect("session");
    let updates = updates.lock().expect("lock").clone();
    let questions = questions.lock().expect("lock").clone();
    let stopped = stopped.lock().expect("lock").expect("stopped");
    (root, updates, questions, stopped)
}

fn write() -> Vec<Vec<ChatChunk>> {
    vec![
        call("write_file", json!({"path": "a.txt", "content": "oi\n"})),
        says("pronto"),
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn a_prompt_streams_the_call_its_diff_and_the_answer() {
    let (root, updates, questions, stopped) = run("yes", write(), Some("once")).await;
    assert_eq!(stopped, StopReason::EndTurn);
    assert_eq!(
        fs::read_to_string(root.join("a.txt")).expect("written"),
        "oi\n"
    );
    assert!(questions.contains("allow_once") && questions.contains("\"newText\":\"oi\\n\""));
    for expected in ["tool_call", "+oi", "completed", "pronto"] {
        assert!(updates.contains(expected), "{expected}: {updates}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_writes_nothing() {
    let (root, updates, _, stopped) = run("no", write(), Some("no")).await;
    assert_eq!(stopped, StopReason::EndTurn);
    assert!(!root.join("a.txt").exists());
    assert!(updates.contains("failed"), "{updates}");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_while_asked_ends_the_turn_as_cancelled() {
    let (root, _, _, stopped) = run("cancel", write(), None).await;
    assert_eq!(stopped, StopReason::Cancelled);
    assert!(!root.join("a.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn attached_text_pulls_in_no_files_and_links_respect_the_rules() {
    let (root, home) = folder("attach");
    fs::write(root.join("segredo.txt"), "NAO-VAZAR").expect("secret");
    fs::write(root.join("minhas notas.md"), "conteudo-das-notas").expect("notes");
    let backend = Arc::new(FakeBackend::new(vec![says("ok")]));
    let core = Core::new(backend.clone()).with_home(home.clone());
    let settings = Settings {
        home: Some(home),
        flags: Config::default(),
        language: Language::PtBr,
    };
    let server = agent(core, settings);
    let cwd = root.clone();
    let session = Client
        .v1()
        .connect_with(server, async move |agent: ConnectionTo<Agent>| {
            agent
                .send_request(InitializeRequest::new(ProtocolVersion::V1))
                .block_task()
                .await?;
            let session = agent
                .send_request(NewSessionRequest::new(cwd.clone()))
                .block_task()
                .await?;
            let uri = format!("file://{}/minhas%20notas.md", cwd.display());
            let embedded = EmbeddedResource::new(EmbeddedResourceResource::TextResourceContents(
                TextResourceContents::new("veja @segredo.txt", "file:///x/leia.md"),
            ));
            agent
                .send_request(PromptRequest::new(
                    session.session_id,
                    vec![
                        ContentBlock::Text(TextContent::new("resuma".to_owned())),
                        ContentBlock::ResourceLink(ResourceLink::new("notas", uri)),
                        ContentBlock::Resource(embedded),
                    ],
                ))
                .block_task()
                .await?;
            Ok(())
        });
    tokio::time::timeout(std::time::Duration::from_secs(60), session)
        .await
        .expect("in time")
        .expect("session");
    let sent = &backend.requests()[0]
        .messages
        .last()
        .expect("user")
        .content
        .clone();
    assert!(
        sent.contains("conteudo-das-notas") && sent.contains("veja @segredo.txt"),
        "{sent}"
    );
    assert!(!sent.contains("NAO-VAZAR"), "{sent}");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_asked_is_shown_as_code_and_denied_files_are_not_read() {
    let script = vec![
        call("run_command", json!({"cmd": "echo ``` <!-- escondido -->"})),
        call("write_file", json!({"path": ".env", "content": "novo"})),
        says("fim"),
    ];
    let (root, home) = folder("shown");
    fs::write(root.join(".env"), "SENHA=antiga").expect("env");
    fs::create_dir_all(root.join(".yai")).expect("dir");
    fs::write(
        root.join(".yai/settings.json"),
        r#"{"permissions": {"deny": ["Read(.env)"]}}"#,
    )
    .expect("rules");
    let (_, updates, questions, _) = drive((root, home), script, Some("no")).await;
    assert!(questions.contains("````"), "{questions}");
    assert!(
        !updates.contains("SENHA") && !questions.contains("SENHA"),
        "{updates}"
    );
}

fn asks() -> Vec<ChatChunk> {
    call(
        "ask_user",
        json!({"questions": [{"id": "cor", "header": "Cor", "question": "Qual cor?",
            "options": [{"label": "Azul"}, {"label": "Verde"}]}]}),
    )
}

/// Sends `prompts` in turn. `form` is what the editor does with a form; without
/// it the editor says it cannot draw one. Returns what the model was told, the
/// chat, and the forms asked for.
async fn converse(
    name: &str,
    form: Option<Option<&'static str>>,
    prompts: &'static [&'static str],
) -> (String, String, String) {
    let (root, home) = folder(name);
    let backend = Arc::new(FakeBackend::new(vec![asks(), says("certo")]));
    let core = Core::new(backend.clone()).with_home(home.clone());
    let settings = Settings {
        home: Some(home),
        flags: Config::default(),
        language: Language::PtBr,
    };
    let chat = Arc::new(Mutex::new(String::new()));
    let forms = Arc::new(Mutex::new(String::new()));
    let (seen, asked, chosen) = (chat.clone(), forms.clone(), form.flatten());
    let session = Client
        .v1()
        .on_receive_notification(
            async move |note: SessionNotification, _agent| {
                let line = serde_json::to_string(&note.update).unwrap_or_default();
                seen.lock().expect("lock").push_str(&line);
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: CreateElicitationRequest, responder, _agent| {
                let line = serde_json::to_string(&request).unwrap_or_default();
                asked.lock().expect("lock").push_str(&line);
                let action = match chosen {
                    Some(label) => ElicitationAction::Accept(
                        ElicitationAcceptAction::new().content(BTreeMap::from([(
                            "q0".to_owned(),
                            ElicitationContentValue::String(label.into()),
                        )])),
                    ),
                    None => ElicitationAction::Decline,
                };
                responder.respond(CreateElicitationResponse::new(action))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(
            agent(core, settings),
            async move |agent: ConnectionTo<Agent>| {
                let mut hello = InitializeRequest::new(ProtocolVersion::V1);
                if form.is_some() {
                    hello = hello.client_capabilities(ClientCapabilities::new().elicitation(
                        ElicitationCapabilities::new().form(ElicitationFormCapabilities::new()),
                    ));
                }
                agent.send_request(hello).block_task().await?;
                let session = agent
                    .send_request(NewSessionRequest::new(root))
                    .block_task()
                    .await?;
                for prompt in prompts {
                    let text = ContentBlock::Text(TextContent::new((*prompt).to_owned()));
                    let done = agent
                        .send_request(PromptRequest::new(session.session_id.clone(), vec![text]))
                        .block_task()
                        .await?;
                    assert_eq!(done.stop_reason, StopReason::EndTurn);
                }
                Ok(())
            },
        );
    tokio::time::timeout(std::time::Duration::from_secs(60), session)
        .await
        .expect("in time")
        .expect("session");
    let requests = backend.requests();
    let told = requests.last().and_then(|r| r.messages.last());
    let told = told.map(|m| m.content.clone()).unwrap_or_default();
    let chat = chat.lock().expect("lock").clone();
    let forms = forms.lock().expect("lock").clone();
    (told, chat, forms)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_editor_with_forms_gets_one() {
    let (told, chat, forms) = converse("form", Some(Some("Verde")), &["faça"]).await;
    assert!(
        forms.contains("oneOf") && forms.contains("Qual cor?"),
        "{forms}"
    );
    assert!(told.contains("Verde"), "{told}");
    assert!(!chat.contains("A Yai pergunta"), "{chat}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_declined_form_counts_as_skipped() {
    let (told, _, _) = converse("decline", Some(None), &["faça"]).await;
    assert!(told.contains("\"skipped\":true"), "{told}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_editor_without_forms_is_asked_in_the_chat_and_answers_by_number() {
    let (told, chat, forms) = converse("chat", None, &["faça", "2"]).await;
    assert!(forms.is_empty(), "{forms}");
    assert!(
        chat.contains("A Yai pergunta") && chat.contains("2. Verde"),
        "{chat}"
    );
    assert!(chat.contains("certo"), "{chat}");
    assert!(told.contains("Verde"), "{told}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_very_long_answer_in_the_chat_does_not_leave_the_turn_waiting() {
    static LONG: [u8; 9000] = [b'a'; 9000];
    let long: &'static str = std::str::from_utf8(&LONG).expect("ascii");
    let prompts: &'static [&'static str] = Box::leak(Box::new(["faça", long]));
    let (told, chat, _) = converse("long", None, prompts).await;
    assert!(chat.contains("certo") && told.contains("aaaa"), "{chat}");
}
