//! Standalone server binary: `yai-server [--model ID] [--parent-pipe |
//! --background]`. The last two are how the app starts it.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, bail};
use yai_core::{Core, LocalOptions};
use yai_server::Lifetime;

fn run(args: &[OsString]) -> anyhow::Result<()> {
    let mut model = std::env::var("YAI_MODEL").ok();
    let mut lifetime = Lifetime::UntilSignal;
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        match flag.to_str() {
            Some("--model") => {
                let id = rest.next().context("--model needs an id")?;
                model = Some(id.to_string_lossy().into_owned());
            }
            Some("--parent-pipe") => lifetime = Lifetime::UntilParentGone,
            Some("--background") => lifetime = Lifetime::UntilAsked,
            _ => bail!("usage: yai-server [--model ID] [--parent-pipe | --background]"),
        }
    }
    let home = yai_server::host::default_home().context("there is no home directory")?;
    // The one chosen in the app last time, unless one was asked for now.
    let model = model.or_else(|| yai_core::config::remembered_model(&home));
    // Before the model: a second server would load it for nothing.
    let claim = match lifetime {
        Lifetime::UntilAsked => Some(yai_server::Claim::new(&home)?),
        _ => None,
    };
    let guard = std::env::current_exe()?;
    let options = LocalOptions {
        home: home.clone(),
        model,
        guard: vec![guard.into(), "__guard".into()],
        tuning: None,
    };
    // The address comes at once when there is a model to load. Under the app it
    // comes even without one: what is wrong is then said by `/api/health`.
    let later =
        lifetime != Lifetime::UntilSignal || yai_core::has_model(&home, options.model.as_deref());
    let core = match later {
        true => Core::local_in_background(options, |error| error.to_string()),
        false => Core::local(options)?,
    };
    yai_server::run_blocking_with(core, &home, lifetime, claim)?;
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
