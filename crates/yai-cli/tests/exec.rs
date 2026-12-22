//! `yai exec` end to end with a scripted model.

use std::fs;
use std::future::pending;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};
use yai_cli::exec::{Format, Options, Resume, run};
use yai_core::{Core, InProcess};
use yai_inference::{ChatChunk, FakeBackend, FakeReply, FinishReason, InferenceError};
use yai_protocol::{OnQuestion, PermissionMode, SessionOpts, ToolCall, ToolCallId, Usage};

fn done(finish: FinishReason) -> ChatChunk {
    let usage = Usage {
        input: 7,
        output: 3,
        reasoning: 0,
        ..Usage::default()
    };
    ChatChunk::Done { finish, usage }
}

fn says(text: &str) -> Vec<ChatChunk> {
    vec![ChatChunk::Token(text.into()), done(FinishReason::Stop)]
}

fn calls(name: &str, arguments: Value) -> Vec<ChatChunk> {
    let call = ToolCall {
        id: ToolCallId("1".into()),
        name: name.into(),
        arguments,
    };
    vec![ChatChunk::ToolCall(call), done(FinishReason::ToolCalls)]
}

struct Case {
    root: PathBuf,
    home: PathBuf,
}

impl Case {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().join(format!("yai-exec-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("project")).expect("dir");
        Self {
            root: base.join("project"),
            home: base.join("yai"),
        }
    }

    fn options(&self, format: Format) -> Options {
        Options {
            prompts: vec!["faça".into()],
            format,
            resume: None,
            terminal: false,
            opts: SessionOpts {
                workspace: self.root.to_string_lossy().into_owned(),
                mode: PermissionMode::DontAsk,
                on_question: OnQuestion::Fail,
                ..SessionOpts::default()
            },
        }
    }

    /// Exit code, stdout and stderr.
    async fn run(&self, backend: Arc<FakeBackend>, options: Options) -> (u8, String, String) {
        let client = InProcess(Core::new(backend).with_home(self.home.clone()));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&client, options, &mut out, &mut err, pending()).await;
        let text = |bytes| String::from_utf8(bytes).expect("utf-8");
        (code, text(out), text(err))
    }
}

fn model(replies: Vec<Vec<ChatChunk>>) -> Arc<FakeBackend> {
    Arc::new(FakeBackend::new(replies))
}

fn lines(out: &str) -> Vec<Value> {
    out.lines()
        .map(|line| serde_json::from_str(line).expect(line))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn text_prints_only_the_answer() {
    let case = Case::new("text");
    let (code, out, err) = case
        .run(model(vec![says("pronto")]), case.options(Format::Text))
        .await;
    assert_eq!((code, out.as_str(), err.as_str()), (0, "pronto\n", ""));
}

#[tokio::test(flavor = "multi_thread")]
async fn json_tells_what_happened_and_what_was_denied() {
    let case = Case::new("json");
    let backend = model(vec![
        calls("write_file", json!({"path": "a", "content": "x"})),
        says("não pude"),
    ]);
    let (code, out, _) = case.run(backend.clone(), case.options(Format::Json)).await;
    assert_eq!(code, 0);
    let result: Value = serde_json::from_str(&out).expect("json");
    assert_eq!(result["result"], "não pude");
    assert_eq!(result["is_error"], false);
    assert_eq!(result["tool_calls"], 1);
    assert_eq!(
        result["usage"],
        json!({"input": 14, "output": 6, "reasoning": 0,
        "cached": 0, "prompt_ms": 0, "output_ms": 0})
    );
    assert!(result["duration_ms"].is_u64() && result["session_id"].is_string());
    assert_eq!(result["permission_denials"][0]["name"], "write_file");
    assert!(!case.root.join("a").exists());
    let sent = backend.requests()[1].messages.clone();
    let told = &sent.last().expect("result").content;
    assert!(told.contains("do not try"), "{told}");
}

#[tokio::test(flavor = "multi_thread")]
async fn allowed_and_disallowed_tools_are_rules() {
    let case = Case::new("rules");
    let write = || calls("write_file", json!({"path": "a", "content": "x"}));
    let mut options = case.options(Format::Json);
    options.opts.allow = vec!["Edit".into()];
    let (_, out, _) = case.run(model(vec![write(), says("ok")]), options).await;
    assert!(case.root.join("a").exists(), "{out}");
    fs::remove_file(case.root.join("a")).expect("remove");

    let mut options = case.options(Format::Json);
    options.opts.mode = PermissionMode::FullAccess;
    options.opts.deny = vec!["Edit(a)".into()];
    let (_, out, _) = case.run(model(vec![write(), says("ok")]), options).await;
    assert!(!case.root.join("a").exists());
    assert!(out.contains("\"permission_denials\":[{"), "{out}");

    let mut options = case.options(Format::Text);
    options.opts.allow = vec!["Nope(".into()];
    let (code, _, err) = case.run(model(vec![]), options).await;
    assert_eq!(code, 2);
    assert!(err.contains("Nope("), "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn stream_json_is_one_event_per_line() {
    let case = Case::new("stream");
    let mut options = case.options(Format::StreamJson);
    options.prompts = vec!["um".into(), "dois".into()];
    let backend = model(vec![
        calls("list_dir", json!({"path": "."})),
        says("um"),
        says("dois"),
    ]);
    let (code, out, _) = case.run(backend, options).await;
    assert_eq!(code, 0);
    let events = lines(&out);
    let kinds: Vec<&str> = events
        .iter()
        .map(|e| e["type"].as_str().expect("type"))
        .filter(|kind| *kind != "progress")
        .collect();
    assert_eq!(
        kinds,
        [
            "init",
            "tool_call",
            "tool_result",
            "token",
            "result",
            "token",
            "result"
        ]
    );
    assert_eq!(events[events.len() - 1]["result"], "dois");
    assert_eq!(
        events[0]["session_id"],
        events[events.len() - 1]["session_id"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn failures_and_questions_have_their_own_codes() {
    let case = Case::new("codes");
    let broken = Arc::new(FakeBackend::replies([FakeReply::Fail(
        InferenceError::Unavailable,
    )]));
    let (code, out, _) = case.run(broken, case.options(Format::Json)).await;
    assert_eq!(code, 1);
    assert_eq!(
        serde_json::from_str::<Value>(&out).expect("json")["is_error"],
        true
    );

    let ask = json!({"questions": [{"id": "q", "header": "H", "question": "Qual?",
        "options": [{"label": "a"}, {"label": "b"}]}]});
    let (code, out, _) = case
        .run(
            model(vec![calls("ask_user", ask)]),
            case.options(Format::Json),
        )
        .await;
    assert_eq!(code, 4, "{out}");
    let result: Value = serde_json::from_str(&out).expect("json");
    assert_eq!(result["question"]["questions"][0]["question"], "Qual?");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_signal_stops_the_turn_with_its_code() {
    let case = Case::new("signal");
    // A turn that would take long: the signal is already there.
    let cmd = if cfg!(windows) {
        "Start-Sleep 20"
    } else {
        "sleep 20"
    };
    let backend = model(vec![calls("run_command", json!({ "cmd": cmd }))]);
    let client = InProcess(Core::new(backend).with_home(case.home.clone()));
    let mut options = case.options(Format::Json);
    options.opts.mode = PermissionMode::FullAccess;
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let stop = tokio::time::sleep(std::time::Duration::from_millis(500));
    let code = run(&client, options, &mut out, &mut err, async {
        stop.await;
        143
    })
    .await;
    assert_eq!(code, 143);
    let result: Value = serde_json::from_slice(&out).expect("json");
    assert_eq!(result["is_error"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_is_continued() {
    let case = Case::new("resume");
    let (_, out, _) = case
        .run(model(vec![says("um")]), case.options(Format::Json))
        .await;
    let id = serde_json::from_str::<Value>(&out).expect("json")["session_id"]
        .as_str()
        .expect("id")
        .to_owned();
    for resume in [Resume::Latest, Resume::Id(id.clone())] {
        let backend = model(vec![says("dois")]);
        let mut options = case.options(Format::Json);
        options.resume = Some(resume);
        // The task of the previous run may hold the file for a moment.
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let (code, out, err) = case.run(backend.clone(), options).await;
        assert_eq!(code, 0, "{err}");
        assert!(out.contains(&id), "{out}");
        assert!(backend.requests()[0].messages.len() > 2);
    }
    let mut options = case.options(Format::Text);
    options.resume = Some(Resume::Id("abc".into()));
    assert_eq!(case.run(model(vec![]), options).await.0, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_json_schema_shapes_the_final_answer() {
    let case = Case::new("schema");
    let schema = json!({"type": "object", "properties": {"n": {"type": "integer"}}});
    let mut options = case.options(Format::Json);
    options.opts.output_schema = Some(schema.clone());
    let backend = model(vec![says("são três"), says("{\"n\": 3}")]);
    let (code, out, _) = case.run(backend.clone(), options).await;
    assert_eq!(code, 0);
    let result: Value = serde_json::from_str(&out).expect("json");
    assert_eq!(result["structured_output"], json!({"n": 3}));
    let last = &backend.requests()[1];
    assert_eq!(last.response_schema.as_ref(), Some(&schema));
    assert!(last.tools.is_empty());

    let mut options = case.options(Format::Json);
    options.opts.output_schema = Some(schema);
    let (code, _, _) = case
        .run(model(vec![says("x"), says("not json")]), options)
        .await;
    assert_eq!(code, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_comma_list_of_rules_is_refused_instead_of_matching_nothing() {
    let case = Case::new("list");
    let mut options = case.options(Format::Text);
    options.opts.deny = vec!["Shell(rm *),Shell(curl *)".into()];
    assert_eq!(case.run(model(vec![]), options).await.0, 2);
    // Parentheses inside one command stay valid.
    let mut options = case.options(Format::Text);
    options.opts.deny = vec!["Shell(echo $(date) *)".into()];
    assert_eq!(case.run(model(vec![says("ok")]), options).await.0, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_turn_does_not_show_the_previous_answer() {
    let case = Case::new("turns");
    let backend = Arc::new(FakeBackend::replies([
        FakeReply::Answer(says("um")),
        FakeReply::Fail(InferenceError::Unavailable),
    ]));
    let mut options = case.options(Format::Json);
    options.prompts = vec!["um".into(), "dois".into()];
    let (code, out, _) = case.run(backend, options).await;
    assert_eq!(code, 1);
    let result: Value = serde_json::from_str(&out).expect("json");
    assert_eq!(result["result"], "");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_schema_request_keeps_the_answer_in_the_session() {
    let case = Case::new("schema-fail");
    let backend = Arc::new(FakeBackend::replies([
        FakeReply::Answer(says("são três")),
        FakeReply::Fail(InferenceError::Unavailable),
        FakeReply::Answer(says("depois")),
    ]));
    let mut options = case.options(Format::Json);
    options.opts.output_schema = Some(json!({"type": "object"}));
    let (code, out, _) = case.run(backend.clone(), options).await;
    assert_eq!(code, 1);
    let id = serde_json::from_str::<Value>(&out).expect("json")["session_id"]
        .as_str()
        .expect("id")
        .to_owned();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let mut options = case.options(Format::Text);
    options.resume = Some(Resume::Id(id));
    assert_eq!(case.run(backend.clone(), options).await.0, 0);
    let sent = backend.requests()[2].messages.clone();
    assert_eq!(sent[sent.len() - 2].content, "são três");
}

#[tokio::test(flavor = "multi_thread")]
async fn control_characters_never_reach_the_terminal_raw() {
    let case = Case::new("c1");
    for format in [Format::Json, Format::StreamJson] {
        let (_, out, _) = case
            .run(model(vec![says("a\u{9b}2Jb\u{7f}")]), case.options(format))
            .await;
        assert!(!out.contains(['\u{9b}', '\u{7f}']), "{out:?}");
        let last = out.lines().last().expect("line");
        let value: Value = serde_json::from_str(last).expect("json");
        assert_eq!(value["result"], "a\u{9b}2Jb\u{7f}");
    }
}
