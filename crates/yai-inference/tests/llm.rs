//! A real model: `YAI_TEST_GGUF=... cargo test -p yai-inference --features llm-tests`.

#![cfg(feature = "llm-tests")]

use std::path::PathBuf;

use futures_util::StreamExt;
use yai_inference::*;
use yai_protocol::{Message, Role};

#[tokio::test(flavor = "multi_thread")]
async fn a_local_model_answers_in_a_stream() {
    let gguf = PathBuf::from(std::env::var_os("YAI_TEST_GGUF").expect("YAI_TEST_GGUF"));
    let home = std::env::temp_dir().join(format!("yai-llm-{}", std::process::id()));
    let hardware = yai_runtime::hardware::detect().expect("hardware");
    let binary = yai_runtime::llama::locate(&home, &hardware).expect("llama-server");
    let args = ["-m".into(), gguf.into(), "-c".into(), "4096".into()];
    let server =
        yai_runtime::llama::start(binary, args.to_vec(), &home, Vec::new()).expect("start");
    let key = server.api_key.clone();
    let backend = LlamaServerBackend::new(move || server.process.url(), &key, 4096);

    assert!(
        !backend
            .tokenize("olá mundo")
            .await
            .expect("tokens")
            .is_empty()
    );
    let request = ChatRequest {
        messages: vec![Message {
            role: Role::User,
            content: "Responda apenas: olá".into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            attachments: Vec::new(),
        }],
        max_tokens: Some(512),
        ..ChatRequest::default()
    };
    let chunks: Vec<_> = backend.chat(request).await.expect("chat").collect().await;
    let mut pieces = 0;
    for chunk in &chunks {
        if matches!(chunk, Ok(ChatChunk::Token(_) | ChatChunk::Reasoning(_))) {
            pieces += 1;
        }
    }
    assert!(pieces > 1, "not streamed: {chunks:?}");
    assert!(
        matches!(chunks.last(), Some(Ok(ChatChunk::Done { .. }))),
        "{chunks:?}"
    );
}
