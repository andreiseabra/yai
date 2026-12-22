//! `yai` and `yai "request"`: loads the model and opens the TUI.

use std::io::{BufRead, Write};
use std::io::{IsTerminal, stdin, stdout};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use yai_core::permissions;

use yai_cli::tui;
use yai_core::config::Config;
use yai_core::{Core, CoreClient, InProcess, LocalOptions};
use yai_protocol::{Language, OnQuestion, PermissionMode, SessionOpts};
use yai_runtime::profiles::Catalog;

use crate::{connect, models};

pub fn run(
    first: Option<String>,
    plain: bool,
    connect: Option<&str>,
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
    ask_trust(Path::new(&workspace), &home, language);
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
    // In process, or a server that is already running.
    let mut local = None;
    let (client, status): (Box<dyn CoreClient>, Box<dyn Fn() -> tui::run::Status>) = match connect {
        Some(url) => {
            let remote = match runtime.block_on(connect::open(url, &home, language)) {
                Ok(remote) => remote,
                Err((code, message)) => {
                    eprintln!("{message}");
                    return ExitCode::from(code);
                }
            };
            let (remote, status) = connect::watch(&runtime, remote);
            (Box::new(remote), Box::new(status))
        }
        None => {
            let core = match start(home, guard, plain, config, language) {
                Ok(core) => core,
                Err(message) => return fail(message),
            };
            local = Some(core.clone());
            (Box::new(InProcess(core.clone())), Box::new(status_of(core)))
        }
    };
    let result = runtime.block_on(async {
        if plain {
            let input = stdin().lock();
            let by_hand = stdin().is_terminal();
            tui::plain::run(
                client.as_ref(),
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
            let client = client.as_ref();
            tui::run::run(client, language, first, opts, &status, config.suggestions).await
        }
    });
    // While the server is still up: reopening the session skips the prefill.
    if let Some(core) = local {
        runtime.block_on(core.save_cache());
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(error.to_string()),
    }
}

/// Loads the model in this process.
fn start(
    home: PathBuf,
    guard: PathBuf,
    plain: bool,
    config: &Config,
    language: Language,
) -> Result<Core, String> {
    // The interface opens first. With nothing to load, the load itself says why.
    let later = !plain && yai_core::has_model(&home, config.model.as_deref());
    let options = LocalOptions {
        home,
        model: config.model.clone(),
        guard: vec![guard.into(), "__guard".into()],
        tuning: None,
    };
    if later {
        return Ok(Core::local_in_background(options, crate::chat::describe));
    }
    eprintln!(
        "{}",
        match language {
            Language::PtBr => "Carregando o modelo…",
            Language::En => "Loading the model…",
        }
    );
    Core::local(options).map_err(crate::chat::describe)
}

fn status_of(core: Core) -> impl Fn() -> tui::run::Status {
    move || {
        let model = core.model();
        let name = model.map(|model| {
            let entry = Catalog::builtin()
                .ok()
                .and_then(|catalog| catalog.model(&model.id).map(|m| m.display_name.clone()));
            entry.unwrap_or_else(|| model.id.clone())
        });
        let failed = core.load_error();
        tui::run::Status {
            name: name.unwrap_or_default(),
            window: model.map(|model| model.context),
            ready: model.is_some_and(|model| model.url().is_some()),
            loading: model.is_none() && failed.is_none(),
            failed: failed.map(str::to_owned),
        }
    }
}

/// The folder's own `allow` rules only count after a yes (`10` §2). Without
/// someone to ask, they stay waiting.
fn ask_trust(workspace: &Path, home: &Path, language: Language) {
    if !stdin().is_terminal() || !stdout().is_terminal() {
        return;
    }
    // A broken file is reported by the session, with its path.
    let Ok(waiting) = permissions::pending(workspace, home) else {
        return;
    };
    if waiting.is_empty() {
        return;
    }
    let pt = language == Language::PtBr;
    println!(
        "{}",
        match pt {
            true =>
                "Esta pasta traz regras que liberam ações sem perguntar ou comandos (hooks e servidores MCP) que rodariam sozinhos:",
            false =>
                "This folder brings rules that let actions run without asking, or commands (hooks and MCP servers) that would run by themselves:",
        }
    );
    // Past this the dangerous one scrolls out of sight: the file is the place.
    if waiting.len() > MOST_RULES || waiting.iter().any(|r| r.chars().count() > LONGEST_RULE) {
        println!(
            "{}",
            match pt {
                true =>
                    "São itens demais ou longos demais para conferir aqui. Nada foi aceito: veja .yai/settings.json e .yai/mcp.json.",
                false =>
                    "Too many or too long to check here. None was accepted: see .yai/settings.json and .yai/mcp.json.",
            }
        );
        return;
    }
    for (n, rule) in waiting.iter().enumerate() {
        println!("  {}. {}", n + 1, visible(rule));
    }
    print!(
        "{}",
        match pt {
            true => "Aceitar? [s/N] ",
            false => "Accept? [y/N] ",
        }
    );
    let _ = stdout().flush();
    let mut answer = String::new();
    let read = stdin().lock().read_line(&mut answer);
    let yes = ["s", "sim", "y", "yes"].contains(&answer.trim().to_lowercase().as_str());
    if read.is_ok()
        && yes
        && let Err(error) = permissions::approve(workspace, home, &waiting)
    {
        eprintln!("{error}");
    }
}

const MOST_RULES: usize = 20;
const LONGEST_RULE: usize = 200;

/// Anything that could hide or reorder text is shown by its code.
pub(crate) fn visible(rule: &str) -> String {
    rule.chars()
        .map(|c| match c {
            ' ' => c.to_string(),
            c if c.is_ascii_graphic() || c.is_alphanumeric() => c.to_string(),
            c => c.escape_unicode().to_string(),
        })
        .collect()
}
