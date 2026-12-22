//! `yai serve`: the core behind the local API, for the app and `--connect`.

use std::process::ExitCode;

use yai_core::config::Config;
use yai_core::{Core, LocalOptions};
use yai_protocol::Language;

use crate::{chat, models};

pub fn run(config: &Config, language: Language) -> ExitCode {
    let fail = |message: String| {
        eprintln!(
            "{}",
            message.replace(|c: char| c.is_control() && c != '\n', "?")
        );
        ExitCode::from(3)
    };
    let (Some(home), Ok(guard)) = (models::home(), std::env::current_exe()) else {
        return fail("there is no home directory".into());
    };
    let later = yai_core::has_model(&home, config.model.as_deref());
    let options = LocalOptions {
        home: home.clone(),
        model: config.model.clone(),
        guard: vec![guard.into(), "__guard".into()],
        tuning: None,
    };
    // The address comes at once when there is a model to load.
    let core = match later {
        true => Core::local_in_background(options, chat::describe),
        false => match Core::local(options) {
            Ok(core) => core,
            Err(error) => return fail(chat::describe(error)),
        },
    };
    eprintln!(
        "{}",
        match language {
            Language::PtBr => "yai serve: só neste computador. Ctrl+C para parar.",
            Language::En => "yai serve: this computer only. Ctrl+C to stop.",
        }
    );
    match yai_server::run_blocking(core, &home) {
        Ok(()) => ExitCode::SUCCESS,
        Err(yai_server::ServerError::HomeOutsideProfile) => fail(
            match language {
                Language::PtBr => "`yai serve` não roda com o YAI_HOME fora do seu perfil: outros usuários poderiam ler o token",
                Language::En => "`yai serve` does not run with YAI_HOME outside your profile: other users could read the token",
            }
            .to_owned(),
        ),
        Err(error) => fail(error.to_string()),
    }
}
