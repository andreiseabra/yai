//! `yai models bench`: how fast a model reads and writes on this machine.

use std::process::ExitCode;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use yai_core::{
    ChatChunk, Core, LocalOptions, Tuning, calibration_candidates, fastest, save_tuning,
};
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

/// Calibration stops trying further values past this.
const BUDGET: Duration = Duration::from_secs(100);

/// One start of the model with some values, and what it did.
struct Run {
    id: String,
    loaded: f64,
    read: u64,
    first: f64,
    written: u64,
    speed: f64,
}

fn bench(model: Option<String>, language: Language) -> Result<(), String> {
    let home = models::home().ok_or("não encontrei a pasta do usuário; defina YAI_HOME")?;
    let guard = std::env::current_exe().map_err(|e| e.to_string())?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let start = |tuning: Tuning| -> Result<Run, String> {
        let loading = Instant::now();
        let core = Core::local(LocalOptions {
            home: home.clone(),
            model: model.clone(),
            guard: vec![guard.clone().into(), "__guard".into()],
            tuning: Some(tuning),
        })
        .map_err(chat::describe)?;
        let loaded = loading.elapsed().as_secs_f64();
        let id = core.model().map(|m| m.id.clone()).unwrap_or_default();
        let (read, first, written, speed) = runtime.block_on(measure(&core))?;
        Ok(Run {
            id,
            loaded,
            read,
            first,
            written,
            speed,
        })
    };
    let say = |pt: String, en: String| match language {
        Language::PtBr => eprintln!("{pt}"),
        Language::En => eprintln!("{en}"),
    };
    say(
        "Carregando o modelo...".into(),
        "Loading the model...".into(),
    );
    let began = Instant::now();
    let mut runs = vec![(Tuning::default(), start(Tuning::default())?)];
    let id = runs[0].1.id.clone();
    let candidates = calibration_candidates(&id).map_err(chat::describe)?;
    let total = candidates.len();
    for (i, tuning) in candidates.into_iter().enumerate().skip(1) {
        if began.elapsed() > BUDGET {
            break;
        }
        let n = i + 1;
        say(
            format!("Calibrando {n} de {total}..."),
            format!("Calibrating {n} of {total}..."),
        );
        // A value the machine cannot take is just not a candidate.
        if let Ok(run) = start(tuning) {
            runs.push((tuning, run));
        }
    }
    let speeds: Vec<(Tuning, f64)> = runs.iter().map(|(t, r)| (*t, r.speed)).collect();
    let chosen = fastest(&speeds).unwrap_or_default();
    save_tuning(&home, &id, chosen).map_err(|e| format!("calibration.json: {e}"))?;
    let Some((_, run)) = runs.iter().find(|(tuning, _)| *tuning == chosen) else {
        return Err("nothing was measured".into());
    };
    let Run {
        loaded,
        read,
        first,
        written,
        speed,
        ..
    } = *run;
    let usual = speeds[0].1;
    let id = id.replace(char::is_control, "?");
    let settings = describe(chosen, language);
    match language {
        Language::PtBr => println!(
            "{id}\ncarregou em {loaded:.1} s\nleitura: {read} tokens, primeira palavra em {first:.2} s\nescrita: {written} tokens, {speed:.0} tok/s\najuste: {settings} (padrão: {usual:.0} tok/s)"
        ),
        Language::En => println!(
            "{id}\nloaded in {loaded:.1} s\nreading: {read} tokens, first word after {first:.2} s\nwriting: {written} tokens, {speed:.0} tok/s\ntuning: {settings} (default: {usual:.0} tok/s)"
        ),
    }
    let saved = serde_json::json!({
        "model": id,
        "load_seconds": loaded,
        "prompt_tokens": read,
        "first_token_seconds": first,
        "output_tokens": written,
        "tokens_per_second": speed,
        "threads": chosen.threads,
        "n_cpu_moe": chosen.n_cpu_moe,
    });
    std::fs::write(home.join("bench.json"), format!("{saved:#}\n"))
        .map_err(|e| format!("bench.json: {e}"))
}

fn describe(tuning: Tuning, language: Language) -> String {
    let mut parts = Vec::new();
    if let Some(threads) = tuning.threads {
        parts.push(format!("{threads} threads"));
    }
    if let Some(layers) = tuning.n_cpu_moe {
        parts.push(format!("n-cpu-moe {layers}"));
    }
    match (parts.is_empty(), language) {
        (true, Language::PtBr) => "o do llama-server".into(),
        (true, Language::En) => "llama-server's own".into(),
        (false, _) => parts.join(", "),
    }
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
