//! `yai config get | set` (`docs/plano/12-cli.md` §7).

use std::path::Path;
use std::process::ExitCode;

use yai_core::config::{Config, KEYS};
use yai_protocol::{Language, PermissionMode};

use crate::models;

fn value(config: &Config, key: &str) -> String {
    let set = match key {
        "model" => config.model.clone(),
        "profile" => config.profile.clone(),
        "language" => config.language.map(|l| match l {
            Language::PtBr => "pt-BR".into(),
            Language::En => "en".into(),
        }),
        _ => config.permission_mode.map(|mode| {
            match mode {
                PermissionMode::Plan => "plan",
                PermissionMode::Manual => "manual",
                PermissionMode::AcceptEdits => "acceptEdits",
                PermissionMode::Auto => "auto",
                PermissionMode::DontAsk => "dontAsk",
                PermissionMode::FullAccess => "fullAccess",
            }
            .into()
        }),
    };
    // A project's file is not ours to trust on a terminal.
    set.unwrap_or_default().replace(char::is_control, "?")
}

/// Prints what is in effect here: every key, or one.
pub fn get(config: &Config, key: Option<&str>, language: Language) -> ExitCode {
    match key {
        Some(key) if KEYS.contains(&key) => println!("{}", value(config, key)),
        Some(_) => return unknown(language),
        None => {
            for key in KEYS {
                let value = value(config, key);
                let unset = match language {
                    Language::PtBr => "(padrão)",
                    Language::En => "(default)",
                };
                let shown = if value.is_empty() { unset } else { &value };
                println!("{key} = {shown}");
            }
        }
    }
    ExitCode::SUCCESS
}

fn unknown(language: Language) -> ExitCode {
    let keys = KEYS.join(", ");
    match language {
        Language::PtBr => eprintln!("chave desconhecida; use: {keys}"),
        Language::En => eprintln!("unknown key; use: {keys}"),
    }
    ExitCode::from(2)
}

/// Writes to the user's file, or to the project's with `project`.
pub fn set(folder: &Path, key: &str, value: &str, project: bool, language: Language) -> ExitCode {
    if !KEYS.contains(&key) {
        return unknown(language);
    }
    let path = if project {
        folder.join(".yai").join("config.toml")
    } else {
        match models::home() {
            Some(home) => home.join("config.toml"),
            None => {
                eprintln!("não encontrei a pasta do usuário; defina YAI_HOME");
                return ExitCode::from(3);
            }
        }
    };
    let user = models::home();
    match yai_core::config::set(user.as_deref(), &path, key, value, project) {
        Ok(()) => {
            println!("{}: {key} = {value}", path.display());
            if key == "profile" {
                // Accepted and kept, but nothing reads it yet.
                match language {
                    Language::PtBr => println!("Aviso: a escolha de perfil vem em breve."),
                    Language::En => println!("Note: choosing a profile is coming soon."),
                }
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}
