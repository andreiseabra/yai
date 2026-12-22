//! `yai agents`: the custom agents there are, and a skeleton for a new one.

use std::process::ExitCode;

use clap::ArgMatches;
use yai_core::audit::printable;
use yai_ext::agents::{self, Agents};
use yai_protocol::Language;

use crate::models;

pub fn run(matches: &ArgMatches, language: Language) -> ExitCode {
    let Some(home) = models::home() else {
        eprintln!("não encontrei a pasta do usuário; defina YAI_HOME");
        return ExitCode::from(3);
    };
    if let Some(("new", m)) = matches.subcommand() {
        let name = m.get_one::<String>("name").cloned().unwrap_or_default();
        return match agents::create(&home, &name) {
            Ok(file) => {
                println!("{}", file.display());
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{}", printable(&error.to_string()));
                ExitCode::from(1)
            }
        };
    }
    let folder = std::env::current_dir().unwrap_or_default();
    let found = Agents::discover(&agents::folders(&home, &folder));
    if found.is_empty() {
        println!(
            "{}",
            match language {
                Language::PtBr => "Nenhum agente. Crie um com `yai agents new <nome>`.",
                Language::En => "No agents. Make one with `yai agents new <name>`.",
            }
        );
    } else {
        println!("{}", found.list());
    }
    for problem in found.problems() {
        eprintln!("{}", printable(problem));
    }
    ExitCode::SUCCESS
}
