//! `yai server`: install and run the local inference server. Provisional.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use yai_runtime::hardware::{self, Hardware};
use yai_runtime::llama::{self, DOWNLOADS, Releases};
use yai_runtime::profiles::Catalog;
use yai_runtime::store::ModelStore;

use crate::models;

const USAGE: &str = "uso: yai server install | start <modelo>";

pub fn guard(mut args: Vec<OsString>) -> ExitCode {
    if args.is_empty() {
        return ExitCode::from(2);
    }
    let program = PathBuf::from(args.remove(0));
    let code = yai_runtime::sidecar::guard(&program, &args);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

pub fn run(args: &[&str]) -> ExitCode {
    let result = match args {
        ["install"] => setup().and_then(|(home, hw)| install(&home, &hw)),
        ["start", id] => setup().and_then(|(home, hw)| start(&home, &hw, id)),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(3)
        }
    }
}

fn setup() -> Result<(PathBuf, Hardware), String> {
    let home = models::home().ok_or("não encontrei a pasta do usuário; defina YAI_HOME")?;
    let hw = hardware::detect().map_err(|e| format!("não foi possível ler o hardware: {e}"))?;
    Ok((home, hw))
}

fn install(home: &Path, hw: &Hardware) -> Result<(), String> {
    let releases = Releases::builtin().map_err(|e| e.to_string())?;
    let (os, arch, backend) = llama::wanted(hw);
    let build = releases.build(os, arch, backend).ok_or_else(|| {
        format!(
            "não há binário oficial para {os}/{arch}; instale o llama.cpp e defina YAI_LLAMA_SERVER"
        )
    })?;
    let size: u64 = build.files.iter().map(|f| f.size).sum();
    println!(
        "llama.cpp {} ({}), {:.0} MB de github.com/ggml-org/llama.cpp",
        releases.tag,
        build.backend,
        size as f64 / 1e6
    );
    let binary = releases
        .install(home, build, DOWNLOADS, &mut |p| {
            eprint!("\r{}: {}%", p.file, p.received * 100 / p.total.max(1));
            let _ = std::io::stderr().flush();
        })
        .map_err(|e| format!("falha na instalação: {e}"))?;
    println!("\nInstalado em {}", binary.display());
    Ok(())
}

fn start(home: &Path, hw: &Hardware, id: &str) -> Result<(), String> {
    let catalog = Catalog::builtin().map_err(|e| format!("catálogo de perfis inválido: {e}"))?;
    // An imported model has no parameters of its own: use the machine's profile.
    let llm = match catalog.download(id) {
        Some((_, llm)) => llm,
        None => &catalog.select(hw).profile.llm,
    };
    let store = ModelStore::open(home).map_err(models::describe)?;
    let gguf = store.gguf(id).map_err(models::describe)?;
    let binary =
        llama::locate(home, hw).ok_or("llama-server não encontrado; rode `yai server install`")?;
    let guard = std::env::current_exe().map_err(|e| e.to_string())?;
    let server = llama::start(
        binary,
        llama::server_args(&gguf, llm),
        home,
        vec![guard.into(), "__guard".into()],
    )
    .map_err(|e| format!("o llama-server não subiu: {e}"))?;
    let url = server.process.url().unwrap_or_default();
    println!("Pronto em {url}. Enter para parar.");
    let _ = std::io::stdin().read_line(&mut String::new());
    Ok(())
}
