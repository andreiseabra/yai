//! `yai` and `yai "request"`: loads the model and opens the TUI.

use std::io::{IsTerminal, stdin, stdout};
use std::path::Path;
use std::process::ExitCode;

use yai_cli::tui;
use yai_core::config::Config;
use yai_core::{Core, InProcess, LocalOptions};
use yai_protocol::{Language, OnQuestion, PermissionMode, SessionOpts};
use yai_runtime::profiles::Catalog;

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
    let versioned = yai_cli::acp::under_git(Path::new(&workspace));
    let opts = SessionOpts {
        workspace,
        mode: config.permission_mode.unwrap_or(match versioned {
            true => PermissionMode::Manual,
            // Nothing there to undo with: start read-only.
            false => PermissionMode::Plan,
        }),
        language,
        // Without the screen there is no card: the agent goes on by itself.
        on_question: OnQuestion::Skip,
        allow: rules.0,
        deny: rules.1,
        output_schema: None,
    };
    // A screen redrawn in place needs a terminal that can do it.
    let dumb = std::env::var_os("TERM").is_some_and(|term| term == "dumb");
    let plain = plain || dumb || !stdin().is_terminal() || !stdout().is_terminal();
    // The interface opens first. With nothing to load, the load itself says why.
    let later = !plain && yai_core::has_model(&home, config.model.as_deref());
    let options = LocalOptions {
        home,
        model: config.model.clone(),
        guard: vec![guard.into(), "__guard".into()],
        tuning: None,
    };
    let core = if later {
        Core::local_in_background(options, crate::chat::describe)
    } else {
        eprintln!(
            "{}",
            match language {
                Language::PtBr => "Carregando o modelo…",
                Language::En => "Loading the model…",
            }
        );
        match Core::local(options) {
            Ok(core) => core,
            Err(error) => return fail(crate::chat::describe(error)),
        }
    };
    let watched = core.clone();
    let status = move || {
        let model = watched.model();
        let name = model.map(|model| {
            let entry = Catalog::builtin()
                .ok()
                .and_then(|catalog| catalog.model(&model.id).map(|m| m.display_name.clone()));
            entry.unwrap_or_else(|| model.id.clone())
        });
        let failed = watched.load_error();
        tui::run::Status {
            name: name.unwrap_or_default(),
            window: model.map(|model| model.context),
            ready: model.is_some_and(|model| model.url().is_some()),
            loading: model.is_none() && failed.is_none(),
            failed: failed.map(str::to_owned),
        }
    };
    let client = InProcess(core);
    let result = runtime.block_on(async {
        if plain {
            let input = stdin().lock();
            let by_hand = stdin().is_terminal();
            tui::plain::run(
                &client,
                language,
                first,
                opts,
                input,
                by_hand,
                &mut stdout(),
            )
            .await
        } else {
            let opts = SessionOpts {
                on_question: OnQuestion::Ask,
                ..opts
            };
            tui::run::run(&client, language, first, opts, &status, config.suggestions).await
        }
    });
    // While the server is still up: reopening the session skips the prefill.
    runtime.block_on(client.0.save_cache());
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(error.to_string()),
    }
}
