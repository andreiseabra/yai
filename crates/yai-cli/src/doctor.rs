//! `yai doctor`: what is wrong on this machine and how to fix it.

use std::io::Read;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use yai_core::config::Config;
use yai_protocol::Language;
use yai_runtime::hardware::{self, GIB};
use yai_runtime::llama;
use yai_runtime::profiles::Catalog;
use yai_runtime::store::ModelStore;

use crate::models;

struct Report {
    language: Language,
    problems: u32,
}

impl Report {
    fn text(&self, pt: &str, en: &str) -> String {
        match self.language {
            Language::PtBr => pt.to_owned(),
            Language::En => en.to_owned(),
        }
    }

    fn line(&mut self, mark: &str, what: &str, detail: &str) {
        // Paths and errors are not ours to trust on a terminal.
        let detail = detail.replace(char::is_control, " ");
        println!("{mark} {what}: {detail}");
    }

    fn ok(&mut self, what: &str, detail: &str) {
        self.line("✓", what, detail);
    }

    fn note(&mut self, what: &str, detail: &str) {
        self.line("-", what, detail);
    }

    fn bad(&mut self, what: &str, detail: &str) {
        self.problems += 1;
        self.line("✗", what, detail);
    }
}

/// Reads on the side: a chatty program must not fill the pipe and stop.
fn drain(stream: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut stream = stream.take(64 * 1024);
        let _ = stream.read_to_end(&mut bytes);
        let _ = sender.send(bytes);
        let _ = std::io::copy(&mut stream.into_inner(), &mut std::io::sink());
    });
    receiver
}

/// The first line `program --version` prints, given a few seconds to do so.
fn version(program: &Path) -> Result<String, String> {
    let mut child = Command::new(program)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let out = child.stdout.take().map(drain);
    let errors = child.stderr.take().map(drain);
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if started.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("timeout".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if !status.success() {
        return Err(status.to_string());
    }
    // Something left running may hold a pipe open: do not wait for it for long.
    let read = |receiver: Option<Receiver<Vec<u8>>>| {
        receiver
            .and_then(|r| r.recv_timeout(Duration::from_secs(2)).ok())
            .unwrap_or_default()
    };
    // llama-server writes its version to the error stream.
    let all = [read(out), read(errors)].concat();
    let text = String::from_utf8_lossy(&all);
    Ok(text
        .lines()
        .find(|line| line.contains("version"))
        .or_else(|| text.lines().next())
        .unwrap_or_default()
        .to_owned())
}

/// Exit code 1 when something has to be fixed.
pub fn run(folder: &Path, config: Result<Config, String>, language: Language) -> ExitCode {
    let mut report = Report {
        language,
        problems: 0,
    };
    let version_label = report.text("Versão", "Version");
    report.ok(
        &version_label,
        &format!(
            "yai {} ({}, {})",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
    );
    let what = report.text("Configuração", "Settings");
    let config = match config {
        Ok(config) => {
            let fine = report.text("lida sem erros", "read without errors");
            report.ok(&what, &fine);
            config
        }
        Err(error) => {
            report.bad(&what, &error);
            Config::default()
        }
    };
    let hardware = match hardware::detect() {
        Ok(hardware) => Some(hardware),
        Err(error) => {
            report.bad("Hardware", &error.to_string());
            None
        }
    };
    let home = models::home();
    if let (Some(hardware), Ok(catalog)) = (&hardware, Catalog::builtin()) {
        let selection = catalog.select(hardware);
        let gpu = hardware
            .gpus
            .first()
            .map_or_else(|| report.text("sem GPU", "no GPU"), |gpu| gpu.name.clone());
        let detail = format!(
            "{:.0} GiB, {gpu}, {} {}",
            hardware.ram_total_bytes as f64 / GIB as f64,
            report.text("perfil", "profile"),
            selection.profile.id
        );
        if selection.fits {
            report.ok("Hardware", &detail);
        } else {
            let low = report.text("memória abaixo do mínimo", "memory below the minimum");
            report.bad("Hardware", &format!("{detail}: {low}"));
        }
    }
    if let (Some(home), Some(hardware)) = (&home, &hardware) {
        match llama::locate(home, hardware) {
            None => {
                let fix = report.text(
                    "não encontrado; rode `yai server install`",
                    "not found; run `yai server install`",
                );
                report.bad("llama-server", &fix);
            }
            Some(path) => match version(&path) {
                Ok(found) => report.ok("llama-server", &format!("{} ({found})", path.display())),
                Err(error) => {
                    let fix = report.text(
                        "não roda; confira YAI_LLAMA_SERVER ou rode `yai server install`",
                        "does not run; check YAI_LLAMA_SERVER or run `yai server install`",
                    );
                    report.bad(
                        "llama-server",
                        &format!("{}: {error}; {fix}", path.display()),
                    );
                }
            },
        }
    }
    let what = report.text("Modelos", "Models");
    match home
        .as_deref()
        .ok_or_else(|| "YAI_HOME".to_owned())
        .and_then(|home| ModelStore::open(home).map_err(models::describe))
        .and_then(|store| {
            let records = store.list().map_err(models::describe)?;
            let broken: Vec<String> = records
                .iter()
                .filter(|record| store.gguf(&record.id).is_err())
                .map(|record| record.id.clone())
                .collect();
            Ok((records, broken))
        }) {
        Err(error) => report.bad(&what, &error),
        Ok((records, _)) if records.is_empty() => {
            let fix = report.text(
                "nenhum instalado; rode `yai models pull <id>`",
                "none installed; run `yai models pull <id>`",
            );
            report.bad(&what, &fix);
        }
        Ok((records, broken)) if broken.is_empty() => {
            let ids: Vec<&str> = records.iter().map(|r| r.id.as_str()).collect();
            report.ok(&what, &ids.join(", "));
            if let Some(asked) = &config.model
                && !ids.contains(&asked.as_str())
            {
                let missing = report.text(
                    "o modelo configurado não está instalado",
                    "the configured model is not installed",
                );
                report.bad(&what, &format!("{missing}: {asked}"));
            }
        }
        Ok((_, broken)) => {
            let fix = report.text(
                "sem o arquivo; rode `yai models rm` e baixe de novo",
                "file missing; run `yai models rm` and pull again",
            );
            report.bad(&what, &format!("{}: {fix}", broken.join(", ")));
        }
    }
    match version(Path::new("git")) {
        Ok(found) => report.ok("git", &found),
        Err(_) => {
            let without = report.text(
                "não encontrado: pastas sem git abrem em Planejar",
                "not found: folders without git open in Plan",
            );
            report.note("git", &without);
        }
    }
    let sandbox = report.text(
        "ainda não existe (Etapa 04): comandos aprovados rodam com o seu acesso",
        "not there yet (stage 04): approved commands run with your access",
    );
    report.note("Sandbox", &sandbox);
    let folder_label = report.text("Pasta", "Folder");
    report.note(&folder_label, &folder.display().to_string());
    if report.problems == 0 {
        println!("{}", report.text("Tudo certo.", "All good."));
        ExitCode::SUCCESS
    } else {
        let label = report.text("problema(s)", "problem(s)");
        println!("{} {label}", report.problems);
        ExitCode::from(1)
    }
}
