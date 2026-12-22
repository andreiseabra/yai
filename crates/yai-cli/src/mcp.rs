//! `yai mcp`: the servers in `mcp.json`, the user's or the project's.

use std::collections::BTreeMap;
use std::io::{BufRead, IsTerminal, Write, stdin, stdout};
use std::path::Path;
use std::process::ExitCode;

use crate::interactive::visible;
use clap::ArgMatches;
use yai_core::audit::printable;
use yai_core::permissions;
use yai_mcp::{Client, Kind, ServerConfig};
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

/// Shows what would run and asks; without a terminal the answer is no.
fn yes(server: &ServerConfig, language: Language) -> bool {
    if !stdin().is_terminal() || !stdout().is_terminal() {
        return false;
    }
    // All of it, the environment too, or nothing is run.
    let Ok(what) = serde_json::to_string(server) else {
        return false;
    };
    let what = visible(&what);
    if what.chars().count() > 2_000 {
        return false;
    }
    println!("{what}");
    print!(
        "{}",
        match language {
            Language::PtBr => "Rodar esse servidor deste projeto? [s/N] ",
            Language::En => "Run this server of the project? [y/N] ",
        }
    );
    let _ = stdout().flush();
    let mut answer = String::new();
    stdin().lock().read_line(&mut answer).is_ok()
        && ["s", "sim", "y", "yes"].contains(&answer.trim().to_lowercase().as_str())
}

/// Whether there are tools and every call worked.
fn test(server: &ServerConfig, folder: &Path, only_list: bool) -> Result<bool, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let client = Client::connect(server, folder, &yai_tools::environment()).await?;
        let tools = client.tools().await?;
        let mut passed = !tools.is_empty();
        for tool in &tools {
            println!(
                "{}",
                printable(&format!("- {}: {}", tool.name, tool.description))
            );
            if only_list {
                continue;
            }
            let arguments = yai_mcp::example(&tool.schema);
            let (mark, answer) = match client.call(&tool.name, &arguments).await {
                Ok(answer) => ("✓", answer),
                Err(error) => {
                    passed = false;
                    ("✗", error)
                }
            };
            let answer: String = answer.chars().take(300).collect();
            println!("{}", printable(&format!("  {mark} {arguments} → {answer}")));
        }
        Ok(passed)
    })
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
        Some(("new", m)) => {
            let name = m.get_one::<String>("name").cloned().unwrap_or_default();
            let kind = match m.get_one::<String>("language").map(String::as_str) {
                None | Some("python") => Kind::Python,
                Some("rust") => Kind::Rust,
                Some("typescript") => Kind::TypeScript,
                Some(_) => return fail("the language is rust, typescript or python".into()),
            };
            // Checked before anything is written: it also names a folder.
            let plain = !name.is_empty()
                && name.len() <= 32
                && !name.contains("__")
                && !name.ends_with('_')
                && yai_mcp::tool_name(&name, "x").is_some()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            if !plain {
                return fail("use letters, digits and single hyphens".into());
            }
            match yai_mcp::read(&project) {
                Err(error) => return fail(error.to_string()),
                Ok(servers) if servers.contains_key(&name) => {
                    return fail(format!("`{name}` is already there"));
                }
                Ok(_) => {}
            }
            let (server, prepare) = match yai_mcp::create(&folder, &name, kind) {
                Ok(created) => created,
                Err(error) => return fail(error.to_string()),
            };
            if let Err(error) = yai_mcp::add(&project, &name, &server) {
                return fail(error.to_string());
            }
            println!("mcp/{name}/");
            if let Some(prepare) = prepare {
                println!("{prepare}");
            }
            println!("yai mcp test {name}");
            ExitCode::SUCCESS
        }
        Some(("test", m)) => {
            let name = m.get_one::<String>("name").cloned().unwrap_or_default();
            let find = |file: &Path| yai_mcp::read(file).ok()?.remove(&name);
            let (server, start) = match (find(&user), find(&project)) {
                (Some(server), _) => (server, home.clone()),
                (None, Some(server)) => (server, folder.clone()),
                (None, None) => return fail(format!("there is no server `{name}`")),
            };
            // The folder's is a program someone else chose.
            if start == folder
                && !permissions::accepted_server(&folder, &home, &name, &server)
                && !yes(&server, language)
            {
                return fail("not run: the folder's server was not accepted".into());
            }
            match test(&server, &start, m.get_flag("list")) {
                Ok(true) => ExitCode::SUCCESS,
                Ok(false) => ExitCode::from(1),
                Err(error) => fail(error),
            }
        }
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
