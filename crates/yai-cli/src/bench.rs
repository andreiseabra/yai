//! `yai models bench`: how fast a model reads and writes on this machine.

use std::process::ExitCode;
use std::time::Instant;

use futures_util::StreamExt;
use yai_core::{ChatChunk, Core, LocalOptions};
use yai_protocol::Language;

use crate::{chat, models};

pub fn run(model: Option<String>, language: Language) -> ExitCode {
    match bench(model, language) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(3)
        }
    }
}

fn bench(model: Option<String>, language: Language) -> Result<(), String> {
    let home = models::home().ok_or("não encontrei a pasta do usuário; defina YAI_HOME")?;
    let guard = std::env::current_exe().map_err(|e| e.to_string())?;
    match language {
        Language::PtBr => eprintln!("Carregando o modelo..."),
        Language::En => eprintln!("Loading the model..."),
    }
    let loading = Instant::now();
    let core = Core::local(LocalOptions {
        home: home.clone(),
        model,
        guard: vec![guard.into(), "__guard".into()],
    })
    .map_err(chat::describe)?;
    let loaded = loading.elapsed().as_secs_f64();
    let id = core.model().map(|m| m.id.clone()).unwrap_or_default();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let measured = runtime.block_on(measure(&core))?;
    let (read, first, written, speed) = measured;
    let id = id.replace(char::is_control, "?");
    match language {
        Language::PtBr => println!(
            "{id}\ncarregou em {loaded:.1} s\nleitura: {read} tokens, primeira palavra em {first:.2} s\nescrita: {written} tokens, {speed:.0} tok/s"
        ),
        Language::En => println!(
            "{id}\nloaded in {loaded:.1} s\nreading: {read} tokens, first word after {first:.2} s\nwriting: {written} tokens, {speed:.0} tok/s"
        ),
    }
    let saved = serde_json::json!({
        "model": id,
        "load_seconds": loaded,
        "prompt_tokens": read,
        "first_token_seconds": first,
        "output_tokens": written,
        "tokens_per_second": speed,
    });
    std::fs::write(home.join("bench.json"), format!("{saved:#}\n"))
        .map_err(|e| format!("bench.json: {e}"))
}

/// Tokens read, seconds to the first word, tokens written and their speed.
async fn measure(core: &Core) -> Result<(u64, f64, u64, f64), String> {
    // Free prose: a predictable text would be guessed by speculative decoding
    // and look faster than real work.
    let prompt = "Write a long and varied story about a journey through unfamiliar places.";
    let asked = Instant::now();
    let mut stream = core.generate(prompt, 256).await.map_err(chat::describe)?;
    let mut first = None;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        match chunk {
            ChatChunk::Done { usage, .. } => {
                let started = first.ok_or("the model wrote nothing")?;
                let writing = Instant::now().duration_since(started).as_secs_f64();
                let speed = usage.output as f64 / writing.max(0.001);
                let waited = started.duration_since(asked).as_secs_f64();
                return Ok((usage.input, waited, usage.output, speed));
            }
            _ => {
                first.get_or_insert_with(Instant::now);
            }
        }
    }
    Err("the answer ended early".into())
}
