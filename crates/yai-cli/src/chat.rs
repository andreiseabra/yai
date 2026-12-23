//! `yai chat`: one question to the local model. Provisional until the TUI.

use std::io::Write;
use std::process::ExitCode;

use futures_util::StreamExt;
use yai_core::{Core, CoreClient, CoreError, InProcess, LocalOptions};
use yai_protocol::{Event, SessionOpts, UserInput};
use yai_runtime::profiles::Catalog;

use crate::models;

pub fn run(model: Option<&str>, text: &str) -> ExitCode {
    match chat(model, text) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(3)
        }
    }
}

/// Model output is untrusted: keep it from driving the terminal.
fn printable(text: &str) -> String {
    text.replace(|c: char| c.is_control() && c != '\n' && c != '\t', "?")
}

fn chat(model: Option<&str>, text: &str) -> Result<(), String> {
    let home = models::home().ok_or("não encontrei a pasta do usuário; defina YAI_HOME")?;
    let guard = std::env::current_exe().map_err(|e| e.to_string())?;
    eprintln!("Carregando o modelo...");
    let core = Core::local(LocalOptions {
        home,
        model: model.map(str::to_owned),
        guard: vec![guard.into(), "__guard".into()],
        tuning: None,
    })
    .map_err(describe)?;
    if let Some(local) = core.model() {
        eprintln!("Modelo: {}", local.id.replace(char::is_control, "?"));
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(ask(&InProcess(core), text))
}

async fn ask(client: &dyn CoreClient, text: &str) -> Result<(), String> {
    let id = client
        .start_session(SessionOpts::default())
        .await
        .map_err(describe)?;
    let mut events = client.events(id.clone());
    let input = UserInput { text: text.into() };
    client.send(id, input).await.map_err(describe)?;
    let mut out = std::io::stdout();
    while let Some(event) = events.next().await {
        match event {
            Event::Token { text } => {
                write!(out, "{}", printable(&text))
                    .and_then(|()| out.flush())
                    .map_err(|e| e.to_string())?;
            }
            Event::Result { truncated, .. } => {
                println!();
                if truncated {
                    eprintln!("Aviso: a resposta foi cortada no limite de tokens.");
                }
                return Ok(());
            }
            Event::Interrupted => return Err("interrompido".into()),
            Event::Error { message, .. } => return Err(format!("o modelo falhou: {message}")),
            _ => {}
        }
    }
    Err("a resposta terminou antes da hora".into())
}

pub fn describe(error: CoreError) -> String {
    match error {
        // The name may come from a project file: only a known one goes into a
        // command the user is invited to copy.
        CoreError::NoModel { suggested }
            if Catalog::builtin().is_ok_and(|catalog| catalog.model(&suggested).is_some()) =>
        {
            format!("modelo não instalado. Baixe: yai models pull {suggested}")
        }
        CoreError::NoModel { .. } => "modelo desconhecido; veja `yai models list`".into(),
        CoreError::NoServer => "llama-server não encontrado; rode `yai server install`".into(),
        CoreError::Server(error) => format!("o llama-server não subiu: {error}"),
        CoreError::Store(error) => models::describe(error),
        other => other.to_string(),
    }
}
