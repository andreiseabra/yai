//! `yai skills`: what is installed, and installing after showing what comes in.

use std::io::{IsTerminal, Write};
use std::process::ExitCode;

use clap::ArgMatches;
use yai_core::audit::printable;
use yai_ext::install::{self, InstallError, Review};
use yai_ext::skills::{Skills, folders};
use yai_protocol::Language;

use crate::models;

pub fn run(matches: &ArgMatches, language: Language) -> ExitCode {
    let pt = language == Language::PtBr;
    let t = |portuguese: &'static str, english: &'static str| if pt { portuguese } else { english };
    let Some(home) = models::home() else {
        eprintln!("não encontrei a pasta do usuário; defina YAI_HOME");
        return ExitCode::from(3);
    };
    let failed = |error: InstallError| {
        eprintln!("{}", printable(&error.to_string()));
        ExitCode::from(1)
    };
    let text = |m: &ArgMatches, name: &str| m.get_one::<String>(name).cloned().unwrap_or_default();
    match matches.subcommand() {
        Some(("add", m)) => {
            let staged = match install::stage(&text(m, "source"), &home) {
                Ok(staged) => staged,
                Err(error) => return failed(error),
            };
            for problem in staged.problems() {
                eprintln!("{}", printable(problem));
            }
            for skill in staged.skills() {
                review(skill, pt);
            }
            println!(
                "{}",
                t(
                    "Nada disso foi executado. Os scripts só rodam se o agente pedir e as permissões deixarem.",
                    "None of it was run. Scripts run only if the agent asks and permissions let it.",
                )
            );
            if !m.get_flag("yes") {
                if !std::io::stdin().is_terminal() {
                    eprintln!(
                        "{}",
                        t(
                            "Sem terminal para confirmar; use --yes.",
                            "No terminal to confirm on; use --yes."
                        )
                    );
                    return ExitCode::from(1);
                }
                print!("{}", t("Instalar? [s/N] ", "Install? [y/N] "));
                let mut answer = String::new();
                let read = std::io::stdout()
                    .flush()
                    .and_then(|()| std::io::stdin().read_line(&mut answer));
                let answer = answer.trim().to_lowercase();
                if read.is_err() || !matches!(answer.as_str(), "s" | "sim" | "y" | "yes") {
                    println!("{}", t("Nada foi instalado.", "Nothing was installed."));
                    return ExitCode::from(1);
                }
            }
            match staged.install(&home) {
                Ok(names) => {
                    println!("{}: {}", t("Instalado", "Installed"), names.join(", "));
                    ExitCode::SUCCESS
                }
                Err(error) => failed(error),
            }
        }
        Some(("remove", m)) => match install::remove(&home, &text(m, "name")) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => failed(error),
        },
        Some(("new", m)) => match install::create(&home, &text(m, "name")) {
            Ok(file) => {
                println!("{}", file.display());
                ExitCode::SUCCESS
            }
            Err(error) => failed(error),
        },
        _ => {
            let folder = std::env::current_dir().unwrap_or_default();
            let found = Skills::discover(&folders(&home, &folder)).with_builtins();
            if found.is_empty() {
                println!("{}", t("Nenhuma skill.", "No skills."));
            } else {
                println!("{}", found.list_in(pt));
            }
            for problem in found.problems() {
                eprintln!("{}", printable(problem));
            }
            ExitCode::SUCCESS
        }
    }
}

/// Files listed one per line; the programs are all shown.
const SHOWN: usize = 50;

fn review(skill: &Review, pt: bool) {
    let t = |portuguese: &'static str, english: &'static str| if pt { portuguese } else { english };
    println!("\n{}: {}", skill.name, skill.description);
    println!(
        "  {}: {}",
        t(
            "Diz que usaria (a Yai não libera nada por isso)",
            "Says it would use (Yai grants nothing for it)"
        ),
        skill.allowed_tools.as_deref().unwrap_or("-")
    );
    let others: Vec<_> = skill
        .files
        .iter()
        .filter(|file| !skill.scripts.contains(file))
        .collect();
    for file in others.iter().take(SHOWN) {
        println!("    \"{file}\"");
    }
    if others.len() > SHOWN {
        println!("    … +{}", others.len() - SHOWN);
    }
    println!("  {}: {}", t("Scripts", "Scripts"), skill.scripts.len());
    for script in &skill.scripts {
        println!("    ! \"{script}\"");
    }
    println!(
        "  {} {}",
        t("Para ler antes de aceitar:", "To read before saying yes:"),
        skill.folder.display(),
    );
}
