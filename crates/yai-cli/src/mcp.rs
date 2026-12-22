//! `yai mcp`: the servers in `mcp.json`, the user's or the project's.

use std::collections::BTreeMap;
use std::process::ExitCode;

use clap::ArgMatches;
use yai_core::audit::printable;
use yai_mcp::ServerConfig;
use yai_protocol::Language;

use crate::models;

fn pairs(matches: &ArgMatches, name: &str) -> Result<BTreeMap<String, String>, String> {
    matches
        .get_many::<String>(name)
        .into_iter()
        .flatten()
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => Ok((key.to_owned(), value.to_owned())),
            None => Err(format!("`--{name}` needs name=value")),
        })
        .collect()
}

pub fn run(matches: &ArgMatches, language: Language) -> ExitCode {
    let Some(home) = models::home() else {
        eprintln!("não encontrei a pasta do usuário; defina YAI_HOME");
        return ExitCode::from(3);
    };
    let folder = std::env::current_dir().unwrap_or_default();
    let project = folder.join(".yai/mcp.json");
    let user = home.join("mcp.json");
    let fail = |error: String| {
        eprintln!("{}", printable(&error));
        ExitCode::from(1)
    };
    match matches.subcommand() {
        Some(("serve", _)) => crate::mcp_serve::run(),
        Some(("add", m)) => {
            let text = |name: &str| m.get_one::<String>(name).cloned();
            let mut command = m
                .get_many::<String>("command")
                .into_iter()
                .flatten()
                .cloned();
            let server = ServerConfig {
                command: command.next(),
                args: command.collect(),
                env: match pairs(m, "env") {
                    Ok(env) => env,
                    Err(error) => return fail(error),
                },
                url: text("url"),
                headers: match pairs(m, "header") {
                    Ok(headers) => headers,
                    Err(error) => return fail(error),
                },
            };
            if server.command.is_some() == server.url.is_some() {
                return fail("give a command after `--`, or `--url`".into());
            }
            let file = if m.get_flag("project") { project } else { user };
            match yai_mcp::add(&file, &text("name").unwrap_or_default(), &server) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => fail(error.to_string()),
            }
        }
        Some(("remove", m)) => {
            let name = m.get_one::<String>("name").cloned().unwrap_or_default();
            let file = if m.get_flag("project") { project } else { user };
            match yai_mcp::remove(&file, &name) {
                Ok(true) => ExitCode::SUCCESS,
                Ok(false) => fail(format!("there is no server `{name}`")),
                Err(error) => fail(error.to_string()),
            }
        }
        _ => {
            let mut none = true;
            for (file, mark) in [(user, ""), (project, " (project)")] {
                match yai_mcp::read(&file) {
                    Err(error) => eprintln!("{}", printable(&error.to_string())),
                    Ok(servers) => {
                        for (name, server) in servers {
                            none = false;
                            // Never the environment or the headers: they hold keys.
                            let what = match (&server.command, &server.url) {
                                (Some(command), _) => {
                                    format!("{command} {}", server.args.join(" "))
                                }
                                (None, url) => url.clone().unwrap_or_default(),
                            };
                            println!("{}", printable(&format!("- {name}{mark}: {what}")));
                        }
                    }
                }
            }
            if none {
                println!(
                    "{}",
                    match language {
                        Language::PtBr => "Nenhum servidor. Adicione um com `yai mcp add`.",
                        Language::En => "No servers. Add one with `yai mcp add`.",
                    }
                );
            }
            ExitCode::SUCCESS
        }
    }
}
