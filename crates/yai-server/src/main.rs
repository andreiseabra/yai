//! Standalone server binary: `yai-server [--model ID]`.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, bail};
use yai_core::{Core, LocalOptions};

fn home() -> Option<PathBuf> {
    std::env::var_os("YAI_HOME")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .or_else(|| Some(std::env::home_dir()?.join(".yai")))
}

fn run(args: &[OsString]) -> anyhow::Result<()> {
    let model = match args {
        [] => std::env::var("YAI_MODEL").ok(),
        [flag, id] if flag == "--model" => Some(id.to_string_lossy().into_owned()),
        _ => bail!("usage: yai-server [--model ID]"),
    };
    let home = home().context("there is no home directory")?;
    let guard = std::env::current_exe()?;
    let options = LocalOptions {
        home: home.clone(),
        model,
        guard: vec![guard.into(), "__guard".into()],
        tuning: None,
    };
    // The address comes at once when there is a model to load.
    let core = match yai_core::has_model(&home, options.model.as_deref()) {
        true => Core::local_in_background(options, |error| error.to_string()),
        false => Core::local(options)?,
    };
    yai_server::run_blocking(core, &home)?;
    Ok(())
}

fn main() -> ExitCode {
    let mut args: Vec<OsString> = std::env::args_os().skip(1).collect();
    // Internal: keeps `llama-server` from outliving this program.
    if args.first().is_some_and(|first| first == "__guard") {
        args.remove(0);
        if args.is_empty() {
            return ExitCode::from(2);
        }
        let program = PathBuf::from(args.remove(0));
        let code = yai_runtime::sidecar::guard(&program, &args);
        return ExitCode::from(u8::try_from(code).unwrap_or(1));
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::from(3)
        }
    }
}
