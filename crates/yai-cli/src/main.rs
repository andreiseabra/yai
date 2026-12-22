//! `yai` command line interface (`docs/plano/12-cli.md`).

mod agents;
mod audit;
mod bench;
mod chat;
mod cli;
mod config;
mod connect;
mod doctor;
mod eval;
mod headless;
mod interactive;
mod mcp;
mod mcp_serve;
mod models;
mod serve;
mod server;
mod skills;
mod update;

use std::process::ExitCode;

use clap::ArgMatches;
use clap::parser::ValueSource;
use yai_core::config::Config;
use yai_protocol::Language;
use yai_runtime::hardware::{GIB, Hardware};
use yai_runtime::profiles::Catalog;

fn print_profile(hardware: &Hardware) -> ExitCode {
    let catalog = match Catalog::builtin() {
        Ok(catalog) => catalog,
        Err(error) => {
            eprintln!("catálogo de perfis inválido: {error}");
            return ExitCode::from(3);
        }
    };
    let selection = catalog.select(hardware);
    println!(
        "Orçamento de IA: {:.1} GiB",
        catalog.budget_bytes(hardware) as f64 / GIB as f64
    );
    println!(
        "Perfil:         {}: {} ({}, contexto {})",
        selection.profile.id,
        selection.model.display_name,
        selection.model.base_model,
        selection.profile.llm.ctx
    );
    if !selection.fits {
        println!("Aviso:          memória abaixo do mínimo; o modelo pode não rodar");
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    // Internal: keeps `llama-server` from outliving this program. Paths may not be UTF-8.
    let mut raw = std::env::args_os().skip(1);
    if raw.next().is_some_and(|first| first == "__guard") {
        return server::guard(raw.collect());
    }
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let language = language_hint(&args);
    let matches = match cli::command(language).try_get_matches_from(args) {
        Ok(matches) => matches,
        Err(error) => {
            // Help and version also come this way, with exit code 0.
            let _ = error.print();
            return ExitCode::from(u8::try_from(error.exit_code()).unwrap_or(2));
        }
    };
    dispatch(&matches, language)
}

/// The language of the help, needed before the arguments can be read.
fn language_hint(args: &[std::ffi::OsString]) -> Language {
    let mut args = args.iter().filter_map(|a| a.to_str());
    let mut flag = None;
    // What follows `--` is text, not an option.
    while let Some(arg) = args.next().filter(|arg| *arg != "--") {
        if arg == "--lang" {
            flag = args.next();
        } else if let Some(value) = arg.strip_prefix("--lang=") {
            flag = Some(value);
        }
    }
    let flags = Config {
        language: flag.and_then(yai_core::config::parse_language),
        ..Config::default()
    };
    // A broken file is reported later; the help still has to come out.
    let folder = std::env::current_dir().unwrap_or_default();
    Config::load(models::home().as_deref(), &folder, env, flags)
        .ok()
        .and_then(|config| config.language)
        // With a broken file, what was asked for still holds.
        .or_else(|| flag.and_then(yai_core::config::parse_language))
        .or_else(|| env("YAI_LANG").and_then(|v| yai_core::config::parse_language(&v)))
        .unwrap_or_default()
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn soon(what: &str, language: Language) -> ExitCode {
    match language {
        Language::PtBr => eprintln!("{what}: ainda não disponível (em breve)."),
        Language::En => eprintln!("{what}: not available yet (coming soon)."),
    }
    ExitCode::from(2)
}

fn dispatch(matches: &ArgMatches, language: Language) -> ExitCode {
    // An option that is ignored would look like it worked.
    let deepest = std::iter::successors(Some(matches), |m| m.subcommand().map(|(_, s)| s))
        .last()
        .unwrap_or(matches);
    for name in cli::NOT_YET {
        let followed = match matches.subcommand_name() {
            Some("exec") => name == "connect" || headless::follows(name),
            Some("acp") => name == "permission-mode",
            None => matches!(
                name,
                "permission-mode" | "allowed-tools" | "disallowed-tools" | "connect"
            ),
            _ => false,
        };
        if !followed && deepest.value_source(name) == Some(ValueSource::CommandLine) {
            return soon(&format!("--{name}"), language);
        }
    }
    let name = matches.subcommand_name();
    if let Some(name) = name
        && matches.get_one::<String>("prompt").is_some()
    {
        eprintln!("yai {name}: o pedido não pode vir antes do comando");
        return ExitCode::from(2);
    }
    if deepest.value_source("connect") == Some(ValueSource::CommandLine)
        && deepest.value_source("model") == Some(ValueSource::CommandLine)
    {
        eprintln!(
            "{}",
            match language {
                Language::PtBr => "--model não vale com --connect: o modelo é o do servidor",
                Language::En => "--model does not go with --connect: the server has its own",
            }
        );
        return ExitCode::from(2);
    }
    if deepest.value_source("model") == Some(ValueSource::CommandLine)
        && !matches!(
            name,
            None | Some("acp" | "chat" | "eval" | "exec" | "serve")
        )
    {
        eprintln!("--model não vale para `yai {}`", name.unwrap_or_default());
        return ExitCode::from(2);
    }
    if deepest.value_source("plain") == Some(ValueSource::CommandLine) && name.is_some() {
        eprintln!("--plain só vale para `yai` sem comando");
        return ExitCode::from(2);
    }
    let flags = Config {
        model: deepest.get_one::<String>("model").cloned(),
        permission_mode: deepest
            .get_one::<yai_protocol::PermissionMode>("permission-mode")
            .copied(),
        ..Config::default()
    };
    let folder = std::env::current_dir().unwrap_or_default();
    let loaded = Config::load(models::home().as_deref(), &folder, env, flags);
    // Diagnosis and repair must work with a broken file.
    match matches.subcommand() {
        Some(("doctor", _)) => {
            return doctor::run(&folder, loaded.map_err(|e| e.to_string()), language);
        }
        Some(("about", m)) => return models::about(m.get_flag("licenses"), language),
        Some(("audit", sub)) => return audit::run(sub, language),
        Some(("skills", sub)) => return skills::run(sub, language),
        Some(("eval", sub)) => return eval::run(sub, language),
        Some(("agents", sub)) => return agents::run(sub),
        Some(("mcp", sub)) => return mcp::run(sub, language),
        Some(("config", sub)) => {
            if let Some(("set", m)) = sub.subcommand() {
                let text = |name: &str| m.get_one::<String>(name).cloned().unwrap_or_default();
                return config::set(
                    &folder,
                    &text("key"),
                    &text("value"),
                    m.get_flag("project"),
                    language,
                );
            }
        }
        // Also the way out of a broken configuration.
        Some(("update", sub)) => return update::run(sub.get_flag("check"), language),
        _ => {}
    }
    let config = match loaded {
        Ok(config) => config,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(2);
        }
    };
    let text = |m: &ArgMatches, name: &str| m.get_one::<String>(name).cloned().unwrap_or_default();
    match matches.subcommand() {
        Some(("hw", _)) => hw(),
        Some(("models", sub)) => match sub.subcommand() {
            Some(("list", m)) => match m.get_flag("real") {
                true => models::run(&["list", "--real"]),
                false => models::run(&["list"]),
            },
            Some(("tiers", _)) => models::tiers(&config.tiers, language),
            Some((command @ ("pull" | "rm"), m)) => models::run(&[command, &text(m, "id")]),
            Some(("import", m)) => models::run(&["import", &text(m, "file")]),
            Some(("bench", m)) => bench::run(
                m.get_one::<String>("id")
                    .cloned()
                    .or_else(|| config.model.clone()),
                language,
            ),
            _ => soon("yai models", language),
        },
        Some(("config", sub)) => config::get(
            &config,
            sub.subcommand()
                .and_then(|(_, m)| m.get_one::<String>("key"))
                .map(String::as_str),
            language,
        ),
        Some(("acp", _)) => serve_acp(
            &config,
            deepest
                .get_one::<yai_protocol::PermissionMode>("permission-mode")
                .copied(),
            language,
        ),
        Some(("exec", sub)) => headless::run(sub, deepest, &config, language),
        Some(("serve", _)) => serve::run(&config, language),
        Some(("chat", sub)) => chat::run(config.model.as_deref(), &text(sub, "text")),
        Some(("server", sub)) => match sub.subcommand() {
            Some(("start", m)) => server::run(&["start", &text(m, "id")]),
            _ => server::run(&["install"]),
        },
        Some((name, _)) => soon(&format!("yai {name}"), language),
        None => {
            let rules = headless::rules(matches, "allowed-tools")
                .and_then(|allow| Ok((allow, headless::rules(matches, "disallowed-tools")?)));
            match rules {
                Ok(rules) => interactive::run(
                    matches.get_one::<String>("prompt").cloned(),
                    matches.get_flag("plain"),
                    matches.get_one::<String>("connect").map(String::as_str),
                    &config,
                    rules,
                    language,
                ),
                Err(message) => {
                    eprintln!("{message}");
                    ExitCode::from(2)
                }
            }
        }
    }
}

/// Standard output belongs to the protocol: everything else goes to the errors.
fn serve_acp(
    config: &Config,
    deepest_mode: Option<yai_protocol::PermissionMode>,
    language: Language,
) -> ExitCode {
    let run = || -> Result<(), String> {
        let home = models::home().ok_or("não encontrei a pasta do usuário; defina YAI_HOME")?;
        let guard = std::env::current_exe().map_err(|e| e.to_string())?;
        eprintln!("yai acp: carregando o modelo...");
        let core = yai_core::Core::local(yai_core::LocalOptions {
            home: home.clone(),
            model: config.model.clone(),
            guard: vec![guard.into(), "__guard".into()],
            tuning: None,
        })
        .map_err(chat::describe)?;
        let settings = yai_cli::acp::Settings {
            home: Some(home),
            flags: Config {
                model: config.model.clone(),
                permission_mode: deepest_mode,
                ..Config::default()
            },
            language,
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        runtime
            .block_on(yai_cli::acp::serve(core, settings))
            .map_err(|e| e.to_string())
    };
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(3)
        }
    }
}

fn hw() -> ExitCode {
    match yai_runtime::hardware::detect() {
        Ok(hardware) => {
            println!("{hardware}");
            print_profile(&hardware)
        }
        Err(error) => {
            eprintln!("não foi possível ler o hardware: {error}");
            ExitCode::from(3)
        }
    }
}
