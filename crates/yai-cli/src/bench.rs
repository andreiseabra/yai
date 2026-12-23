//! `yai models bench`: how fast a model reads and writes on this machine.

use std::process::ExitCode;

use yai_core::{Calibration, Tuning, calibrate};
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
    let say = |pt: String, en: String| match language {
        Language::PtBr => eprintln!("{pt}"),
        Language::En => eprintln!("{en}"),
    };
    say(
        "Carregando o modelo...".into(),
        "Loading the model...".into(),
    );
    let guard = [guard.into(), "__guard".into()];
    let measured = calibrate(&home, model.as_deref(), &guard, &mut |n, total| {
        say(
            format!("Calibrando {n} de {total}..."),
            format!("Calibrating {n} of {total}..."),
        );
    })
    .map_err(chat::describe)?;
    let Calibration {
        model: id,
        load_seconds: loaded,
        prompt_tokens: read,
        first_token_seconds: first,
        output_tokens: written,
        tokens_per_second: speed,
        default_speed: usual,
        threads,
        n_cpu_moe,
    } = measured;
    let id = id.replace(char::is_control, "?");
    let settings = describe(Tuning { threads, n_cpu_moe }, language);
    match language {
        Language::PtBr => println!(
            "{id}\ncarregou em {loaded:.1} s\nleitura: {read} tokens, primeira palavra em {first:.2} s\nescrita: {written} tokens, {speed:.0} tok/s\najuste: {settings} (padrão: {usual:.0} tok/s)"
        ),
        Language::En => println!(
            "{id}\nloaded in {loaded:.1} s\nreading: {read} tokens, first word after {first:.2} s\nwriting: {written} tokens, {speed:.0} tok/s\ntuning: {settings} (default: {usual:.0} tok/s)"
        ),
    }
    Ok(())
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
