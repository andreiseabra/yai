//! `yai` and `yai "request"`: loads the model and opens the TUI.

use std::io::{IsTerminal, stdin, stdout};
use std::process::ExitCode;

use yai_cli::tui;
use yai_core::config::Config;
use yai_core::{Core, InProcess, LocalOptions};
use yai_protocol::{Language, OnQuestion, SessionOpts};

use crate::models;

pub fn run(
    first: Option<String>,
    plain: bool,
    config: &Config,
    rules: (Vec<String>, Vec<String>),
    language: Language,
) -> ExitCode {
    let fail = |message: String| {
        eprintln!(
            "{}",
            message.replace(|c: char| c.is_control() && c != '\n', "?")
        );
        ExitCode::FAILURE
    };
    let (Some(home), Ok(guard)) = (models::home(), std::env::current_exe()) else {
        return fail("there is no home directory".into());
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => return fail(error.to_string()),
    };
    let folder = std::env::current_dir()
        .ok()
        .and_then(|folder| folder.into_os_string().into_string().ok());
    let Some(workspace) = folder else {
        return fail("the folder's path cannot be used".into());
    };
    let opts = SessionOpts {
        workspace,
        mode: config.permission_mode.unwrap_or_default(),
        language,
        // The question card is task 02.11.
        on_question: OnQuestion::Skip,
        allow: rules.0,
        deny: rules.1,
        output_schema: None,
    };
    eprintln!(
        "{}",
        match language {
            Language::PtBr => "Carregando o modelo…",
            Language::En => "Loading the model…",
        }
    );
    let core = match Core::local(LocalOptions {
        home,
        model: config.model.clone(),
        guard: vec![guard.into(), "__guard".into()],
    }) {
        Ok(core) => core,
        Err(error) => return fail(crate::chat::describe(error)),
    };
    // A screen redrawn in place needs a terminal that can do it.
    let dumb = std::env::var_os("TERM").is_some_and(|term| term == "dumb");
    let plain = plain || dumb || !stdin().is_terminal() || !stdout().is_terminal();
    let client = InProcess(core);
    let result = runtime.block_on(async {
        if plain {
            let input = stdin().lock();
            tui::plain::run(&client, language, first, opts, input, &mut stdout()).await
        } else {
            tui::run::run(&client, language, first, opts).await
        }
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(error.to_string()),
    }
}
