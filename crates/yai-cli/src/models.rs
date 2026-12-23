//! `yai models`: download, import, list and delete local models.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use yai_protocol::Language;
use yai_runtime::hardware;
use yai_runtime::profiles::{Profile, Tiers};

use yai_runtime::hardware::GIB;
use yai_runtime::profiles::Catalog;
use yai_runtime::store::{HUGGING_FACE, ModelStore, Progress, StoreError};

const USAGE: &str = "uso: yai models list | pull <id> | import <arquivo.gguf> | rm <id>";

/// `~/.yai`, or the folder in `YAI_HOME`.
pub fn home() -> Option<PathBuf> {
    // A relative folder would be whatever project Yai is started in.
    std::env::var_os("YAI_HOME")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .or_else(|| std::env::home_dir().map(|home| home.join(".yai")))
}

pub fn run(args: &[&str]) -> ExitCode {
    if !matches!(
        args,
        ["list"] | ["list", "--real"] | ["pull", _] | ["import", _] | ["rm", _]
    ) {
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
        ["list"] => list(&store, false).map_err(describe),
        ["list", "--real"] => list(&store, true).map_err(describe),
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

fn list(store: &ModelStore, real: bool) -> Result<(), StoreError> {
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
        // The real name is for `pull`, `rm` and the configuration.
        let name = match real {
            true => format!("{} ({})", record.display_name, record.id),
            false => record.display_name.clone(),
        };
        println!(
            "{name}  {:.1} GiB  licença {}{checked}\n  origem: {}",
            record.size_bytes as f64 / GIB as f64,
            record.license,
            // A file path may carry control characters a terminal would obey.
            record.source.replace(char::is_control, "?")
        );
    }
    Ok(())
}

/// `yai models tiers`: what does each kind of work on this machine.
pub fn tiers(user: &Tiers, language: Language) -> ExitCode {
    let found = Catalog::builtin()
        .map_err(|e| e.to_string())
        .and_then(|catalog| {
            let hardware = hardware::detect().map_err(|e| e.to_string())?;
            Ok((catalog, hardware))
        });
    let (catalog, hardware) = match found {
        Ok(found) => found,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(3);
        }
    };
    let installed: Vec<String> = home()
        .and_then(|home| ModelStore::open(&home).ok())
        .and_then(|store| store.list().ok())
        .map(|all| all.into_iter().map(|record| record.id).collect())
        .unwrap_or_default();
    let profile = catalog.select(&hardware).profile;
    print!("{}", table(&catalog, profile, user, &installed, language));
    ExitCode::SUCCESS
}

/// One line per tier, under the profile's name.
pub fn table(
    catalog: &Catalog,
    profile: &Profile,
    user: &Tiers,
    installed: &[String],
    language: Language,
) -> String {
    let chosen = profile.resolve(user);
    let pt = language == Language::PtBr;
    let names = match pt {
        true => ["Rápido", "Padrão", "Profundo"],
        false => ["Fast", "Standard", "Deep"],
    };
    let mut out = match pt {
        true => format!("Perfil {}\n", profile.id),
        false => format!("Profile {}\n", profile.id),
    };
    for (tier, id) in names
        .iter()
        .zip([chosen.fast, chosen.standard, chosen.deep])
    {
        let name = catalog
            .model(&id)
            .map_or(id.as_str(), |model| model.display_name.as_str());
        let missing = match (installed.contains(&id), pt) {
            (true, _) => "",
            (false, true) => "  (não instalado)",
            (false, false) => "  (not installed)",
        };
        // An id from the user's file may carry what a terminal would obey.
        let line = format!("{tier}: {name} [{id}]{missing}");
        out.push_str(&line.replace(char::is_control, "?"));
        out.push('\n');
    }
    out
}

/// `yai about`, with the licenses and credits of what Yai runs.
pub fn about(licenses: bool, language: Language) -> ExitCode {
    let pt = language == Language::PtBr;
    println!("Yai {}  MIT OR Apache-2.0", env!("CARGO_PKG_VERSION"));
    if !licenses {
        return ExitCode::SUCCESS;
    }
    let catalog = match Catalog::builtin() {
        Ok(catalog) => catalog,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(3);
        }
    };
    println!("\nllama.cpp (llama-server): MIT, https://github.com/ggml-org/llama.cpp");
    for model in &catalog.models {
        let (name, base) = (&model.display_name, &model.base_model);
        let (license, checked) = (&model.license, &model.license_checked);
        match pt {
            true => {
                println!("{name}: baseado em {base}, licença {license} (verificada em {checked})")
            }
            false => println!("{name}: based on {base}, license {license} (checked on {checked})"),
        }
    }
    ExitCode::SUCCESS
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
    let result = yai_core::models::pull(
        store,
        model,
        llm,
        HUGGING_FACE,
        &AtomicBool::new(false),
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
        StoreError::Cancelled => "download cancelado; rode de novo para continuar".into(),
    }
}
