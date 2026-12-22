//! `yai eval run`: the tasks of a folder, one at a time, and their report.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::ArgMatches;
use yai_core::audit::printable;
use yai_protocol::Language;

pub fn run(matches: &ArgMatches, language: Language) -> ExitCode {
    let fail = |message: String| {
        eprintln!("{}", printable(&message));
        ExitCode::from(1)
    };
    let Some(("run", m)) = matches.subcommand() else {
        return fail("yai eval run".into());
    };
    let pt = language == Language::PtBr;
    if cfg!(windows) {
        return fail(match pt {
            true => "A avaliação ainda não roda no Windows.".into(),
            false => "Evaluation does not run on Windows yet.".into(),
        });
    }
    let tasks = m.get_one::<String>("tasks").map(PathBuf::from);
    let tasks = tasks.unwrap_or_else(|| "evals/tasks".into());
    let tasks = match yai_eval::load(&tasks, m.get_one::<String>("task").map(String::as_str)) {
        Ok(tasks) if tasks.is_empty() => {
            return fail(if pt { "Nenhuma tarefa." } else { "No tasks." }.into());
        }
        Ok(tasks) => tasks,
        Err(error) => return fail(error),
    };
    let yai = match std::env::current_exe() {
        Ok(yai) => yai,
        Err(error) => return fail(error.to_string()),
    };
    let asked = m.get_one::<Language>("lang").map(|language| {
        let code = match language {
            Language::PtBr => "pt-BR",
            Language::En => "en",
        };
        code.to_owned()
    });
    let settings = yai_eval::Settings {
        yai,
        model: m.get_one::<String>("model").cloned(),
        language: asked,
        home: crate::models::home(),
    };
    let outcomes: Vec<_> = tasks
        .iter()
        .map(|task| {
            let outcome = yai_eval::run(task, &settings);
            let verdict = if outcome.solved { "✓" } else { "✗" };
            eprintln!("{verdict} {} ({:.0} s)", task.id, outcome.seconds);
            outcome
        })
        .collect();
    let model = settings.model.as_deref().unwrap_or("padrão");
    let report = yai_eval::markdown(model, &outcomes);
    match m.get_one::<String>("out") {
        None => print!("{report}"),
        Some(path) => {
            if let Err(error) = std::fs::write(path, report) {
                return fail(format!("{path}: {error}"));
            }
        }
    }
    // Nothing ran: a failure of the setup, not of the model.
    if outcomes.iter().all(|outcome| !outcome.finished) {
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
