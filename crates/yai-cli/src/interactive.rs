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
    let versioned = under_git(Path::new(&workspace));
    let opts = SessionOpts {
        workspace,
        mode: config.permission_mode.unwrap_or(match versioned {
            true => PermissionMode::Manual,
            // Nothing there to undo with: start read-only.
            false => PermissionMode::Plan,
        }),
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
    let model = core.model().cloned();
    let entry = model.as_ref().and_then(|model| {
        let catalog = Catalog::builtin().ok()?;
        catalog.model(&model.id).map(|m| m.display_name.clone())
    });
    let ready = || model.as_ref().is_none_or(|model| model.url().is_some());
    let status = tui::run::Status {
        name: entry
            .or_else(|| model.as_ref().map(|model| model.id.clone()))
            .unwrap_or_default(),
        window: model.as_ref().map(|model| model.context),
        ready: &ready,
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
            tui::run::run(&client, language, first, opts, status).await
        }
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(error.to_string()),
    }
}

/// Whether the folder or one above it is a git repository.
fn under_git(folder: &Path) -> bool {
    folder
        .ancestors()
        .any(|folder| folder.join(".git").exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_without_git_is_told_apart() {
        let root = std::env::temp_dir().join(format!("yai-git-{}", std::process::id()));
        std::fs::create_dir_all(root.join("sub")).expect("dir");
        assert!(!under_git(&root.join("sub")));
        std::fs::create_dir_all(root.join(".git")).expect("dir");
        assert!(under_git(&root.join("sub")));
        let _ = std::fs::remove_dir_all(root);
    }
}
