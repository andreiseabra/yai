//! `yai models`: download, import, list and delete local models.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use yai_runtime::hardware::GIB;
use yai_runtime::profiles::Catalog;
use yai_runtime::store::{HUGGING_FACE, ModelStore, Progress, Source, StoreError};

const USAGE: &str = "uso: yai models list | pull <id> | import <arquivo.gguf> | rm <id>";

/// `~/.yai`, or the folder in `YAI_HOME`.
pub fn home() -> Option<PathBuf> {
    std::env::var_os("YAI_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".yai")))
}

pub fn run(args: &[&str]) -> ExitCode {
    if !matches!(args, ["list"] | ["pull", _] | ["import", _] | ["rm", _]) {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    let Some(home) = home() else {
        eprintln!("não encontrei a pasta do usuário; defina YAI_HOME");
        return ExitCode::from(3);
    };
    match execute(&home, args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(3)
        }
    }
}

fn execute(home: &Path, args: &[&str]) -> Result<(), String> {
    let store = ModelStore::open(home).map_err(describe)?;
    match args {
        ["list"] => list(&store).map_err(describe),
        ["pull", id] => pull(&store, id),
        ["import", path] => {
            let record = store.import(Path::new(path)).map_err(describe)?;
            println!("Importado: {}", record.id);
            Ok(())
        }
        ["rm", id] => {
            store.remove(id).map_err(describe)?;
            println!("Apagado: {}", id.replace(char::is_control, "?"));
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

fn list(store: &ModelStore) -> Result<(), StoreError> {
    let records = store.list()?;
    if records.is_empty() {
        println!("Nenhum modelo instalado.");
    }
    for record in records {
        let checked = if record.license_checked.is_empty() {
            String::new()
        } else {
            format!(" (verificada em {})", record.license_checked)
        };
        println!(
            "{} ({})  {:.1} GiB  licença {}{checked}\n  origem: {}",
            record.display_name,
            record.id,
            record.size_bytes as f64 / GIB as f64,
            record.license,
            // A file path may carry control characters a terminal would obey.
            record.source.replace(char::is_control, "?")
        );
    }
    Ok(())
}

fn pull(store: &ModelStore, id: &str) -> Result<(), String> {
    let catalog = Catalog::builtin().map_err(|e| format!("catálogo de perfis inválido: {e}"))?;
    let Some((model, llm)) = catalog.download(id) else {
        let known: Vec<&str> = catalog.models.iter().map(|m| m.id.as_str()).collect();
        return Err(format!(
            "modelo desconhecido: {id}. Disponíveis: {}",
            known.join(", ")
        ));
    };
    let total: u64 = llm.files.iter().map(|file| file.size).sum();
    println!(
        "{} ({id}): {:.1} GiB de {}, licença {}",
        model.display_name,
        total as f64 / GIB as f64,
        llm.repo,
        model.license
    );
    let mut shown = u64::MAX;
    let result = store.pull(
        model,
        &Source {
            base_url: HUGGING_FACE,
            repo: &llm.repo,
            revision: &llm.revision,
            files: &llm.files,
        },
        &mut |Progress {
                  file,
                  received,
                  total,
              }| {
            let percent = received * 100 / total.max(1);
            if percent != shown {
                shown = percent;
                eprint!("\r{file}: {percent}%");
                let _ = std::io::stderr().flush();
            }
        },
    );
    eprintln!();
    result.map_err(describe)?;
    println!("Pronto.");
    Ok(())
}

pub fn describe(error: StoreError) -> String {
    match error {
        StoreError::Incomplete {
            file,
            received,
            expected,
        } => format!(
            "o download de {file} parou em {received} de {expected} bytes; rode de novo para continuar"
        ),
        StoreError::HashMismatch { file } => {
            format!("{file} não confere com o SHA-256 e foi descartado")
        }
        StoreError::Busy(file) => format!("{file} já está sendo baixado por outro processo"),
        StoreError::InvalidName(name) => format!("nome inválido: {name:?}"),
        StoreError::NotGguf(path) => format!("{path:?} não é um arquivo GGUF"),
        StoreError::AlreadyExists(id) => format!("já existe um modelo chamado {id}"),
        StoreError::NotFound(id) => format!("não há modelo chamado {id:?}"),
        StoreError::Io(error) => format!("erro de arquivo: {error}"),
        StoreError::Database(error) => format!("erro no banco de modelos: {error}"),
        StoreError::Http(error) => format!("falha no download: {error}"),
    }
}
