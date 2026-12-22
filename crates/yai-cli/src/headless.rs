//! Reads the arguments, stdin and signals of `yai exec` and hands them to
//! [`yai_cli::exec`].

use std::io::{IsTerminal, Read};
use std::process::ExitCode;

use clap::ArgMatches;
use serde_json::Value;
use yai_cli::exec::{self, Format, Options, Resume};
use yai_core::config::Config;
use yai_core::{Core, InProcess, LocalOptions};
use yai_protocol::{Language, OnQuestion, PermissionMode, SessionOpts};

use crate::{connect, models};

/// Beyond this, the request should name a file instead.
const MAX_STDIN: u64 = 10 * 1024 * 1024;

/// The global options `exec` obeys.
pub fn follows(option: &str) -> bool {
    matches!(
        option,
        "permission-mode" | "allowed-tools" | "disallowed-tools" | "bare" | "continue" | "resume"
    )
}

fn stdin() -> Result<String, String> {
    if std::io::stdin().is_terminal() {
        return Ok(String::new());
    }
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(MAX_STDIN + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("could not read standard input: {e}"))?;
    if bytes.len() as u64 > MAX_STDIN {
        return Err("standard input is over 10 MB; save it to a file and name the file".into());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The turns to run: `-p` with stdin appended, or one per input line.
fn prompts(sub: &ArgMatches, input: String) -> Result<Vec<String>, String> {
    let asked = sub.get_one::<String>("print");
    if sub
        .get_one::<String>("input-format")
        .is_some_and(|f| f == "stream-json")
    {
        let mut prompts: Vec<String> = asked.cloned().into_iter().collect();
        for line in input.lines().filter(|line| !line.trim().is_empty()) {
            let value: Value =
                serde_json::from_str(line).map_err(|e| format!("invalid input line: {e}"))?;
            match (value["type"].as_str(), value["text"].as_str()) {
                (Some("user"), Some(text)) => prompts.push(text.to_owned()),
                _ => return Err("each input line must be {\"type\":\"user\",\"text\":...}".into()),
            }
        }
        return match prompts.is_empty() {
            true => Err("no message in the input".into()),
            false => Ok(prompts),
        };
    }
    let input = input.trim_end();
    match asked {
        Some(asked) if input.is_empty() => Ok(vec![asked.clone()]),
        Some(asked) => Ok(vec![format!("{asked}\n\n<stdin>\n{input}\n</stdin>")]),
        None if !input.is_empty() => Ok(vec![input.to_owned()]),
        None => Err("nothing was asked: use -p or standard input".into()),
    }
}

/// The parser keeps only one side of the command when a list is split around
/// it, and a lost `deny` is silent: refuse instead.
pub(crate) fn rules(global: &ArgMatches, name: &str) -> Result<Vec<String>, String> {
    let values: Vec<String> = global
        .get_many::<String>(name)
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    let flag = format!("--{name}");
    let assigned = format!("{flag}=");
    let written = std::env::args()
        .take_while(|arg| arg != "--")
        .filter(|arg| *arg == flag || arg.starts_with(&assigned))
        .count();
    match written == values.len() {
        true => Ok(values),
        false => Err(format!(
            "put every {flag} on the same side of `exec`, one rule each"
        )),
    }
}

fn options(
    sub: &ArgMatches,
    global: &ArgMatches,
    config: &Config,
    language: Language,
) -> Result<Options, String> {
    let schema = match sub.get_one::<String>("json-schema") {
        None => None,
        Some(path) => {
            let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
            let schema: Value = serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
            if !schema.is_object() {
                return Err(format!("{path}: the schema must be a JSON object"));
            }
            Some(schema)
        }
    };
    let flag_mode = global.get_one::<PermissionMode>("permission-mode").copied();
    let resume = match global.get_one::<String>("resume") {
        Some(id) => Some(Resume::Id(id.clone())),
        None => (global.get_flag("continue")
            || global.value_source("resume") == Some(clap::parser::ValueSource::CommandLine))
        .then_some(Resume::Latest),
    };
    let folder = std::env::current_dir().map_err(|e| e.to_string())?;
    Ok(Options {
        format: match sub.get_one::<String>("output-format").map(String::as_str) {
            Some("json") => Format::Json,
            Some("stream-json") => Format::StreamJson,
            _ => Format::Text,
        },
        resume,
        terminal: std::io::stdout().is_terminal(),
        opts: SessionOpts {
            workspace: folder
                .to_str()
                .ok_or("the folder's path is not valid UTF-8")?
                .to_owned(),
            // Nobody is there to approve.
            mode: flag_mode
                .or(config.permission_mode)
                .unwrap_or(PermissionMode::DontAsk),
            language,
            on_question: match sub.get_one::<String>("on-question").map(String::as_str) {
                Some("first") => OnQuestion::First,
                Some("skip") => OnQuestion::Skip,
                _ => OnQuestion::Fail,
            },
            allow: rules(global, "allowed-tools")?,
            deny: rules(global, "disallowed-tools")?,
            output_schema: schema,
        },
        prompts: prompts(sub, stdin()?)?,
    })
}

/// Writing or a tool may block the run: a second signal ends it at once.
fn leave_on_second_signal() {
    std::thread::spawn(|| {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        runtime.block_on(async {
            signal().await;
            std::process::exit(signal().await.into());
        });
    });
}

/// Ends with 130 on Ctrl+C and 143 when asked to terminate.
pub(crate) async fn signal() -> u8 {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            return tokio::select! {
                _ = tokio::signal::ctrl_c() => 130,
                _ = terminate.recv() => 143,
            };
        }
    }
    match tokio::signal::ctrl_c().await {
        Ok(()) => 130,
        // No signals to wait for: never stop on our own.
        Err(_) => std::future::pending().await,
    }
}

pub fn run(sub: &ArgMatches, global: &ArgMatches, config: &Config, language: Language) -> ExitCode {
    let fail = |code: u8, message: String| {
        eprintln!(
            "{}",
            message.replace(|c: char| c.is_control() && c != '\n', "?")
        );
        ExitCode::from(code)
    };
    let options = match options(sub, global, config, language) {
        Ok(options) => options,
        Err(message) => return fail(exec::USAGE, message),
    };
    let (Some(home), Ok(guard)) = (models::home(), std::env::current_exe()) else {
        return fail(exec::UNAVAILABLE, "there is no home directory".into());
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => return fail(exec::FAILED, error.to_string()),
    };
    if let Some(url) = global.get_one::<String>("connect") {
        let remote = match runtime.block_on(connect::open(url, &home, language)) {
            Ok(remote) => remote,
            Err((code, message)) => return fail(code, message),
        };
        // The same exit code as a model that does not load here.
        if let Ok(yai_protocol::Health {
            error: Some(error), ..
        }) = runtime.block_on(remote.health())
        {
            return fail(exec::UNAVAILABLE, error);
        }
        leave_on_second_signal();
        let (out, err) = (&mut std::io::stdout(), &mut std::io::stderr());
        let code = runtime.block_on(exec::run(&remote, options, out, err, signal()));
        return ExitCode::from(code);
    }
    let core = match Core::local(LocalOptions {
        home,
        model: config.model.clone(),
        guard: vec![guard.into(), "__guard".into()],
        tuning: None,
    }) {
        Ok(core) => core,
        Err(error) => return fail(exec::UNAVAILABLE, crate::chat::describe(error)),
    };
    leave_on_second_signal();
    let code = runtime.block_on(async {
        let (out, err) = (&mut std::io::stdout(), &mut std::io::stderr());
        let code = exec::run(&InProcess(core.clone()), options, out, err, signal()).await;
        core.save_cache().await;
        code
    });
    ExitCode::from(code)
}
