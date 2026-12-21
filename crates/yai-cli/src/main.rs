//! `yai` command line interface. Provisional: the real CLI arrives in stage 02.

mod models;

use std::process::ExitCode;

use yai_runtime::hardware::{GIB, Hardware};
use yai_runtime::profiles::Catalog;

fn print_profile(hardware: &Hardware) -> ExitCode {
    let catalog = match Catalog::builtin() {
        Ok(catalog) => catalog,
        Err(error) => {
            eprintln!("catálogo de perfis inválido: {error}");
            return ExitCode::from(3);
        }
    };
    let selection = catalog.select(hardware);
    println!(
        "Orçamento de IA: {:.1} GiB",
        catalog.budget_bytes(hardware) as f64 / GIB as f64
    );
    println!(
        "Perfil:         {}: {} ({}, contexto {})",
        selection.profile.id,
        selection.model.display_name,
        selection.model.base_model,
        selection.profile.llm.ctx
    );
    if !selection.fits {
        println!("Aviso:          memória abaixo do mínimo; o modelo pode não rodar");
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["hw"] => match yai_runtime::hardware::detect() {
            Ok(hardware) => {
                println!("{hardware}");
                print_profile(&hardware)
            }
            Err(error) => {
                eprintln!("não foi possível ler o hardware: {error}");
                ExitCode::from(3)
            }
        },
        ["models", ref rest @ ..] => models::run(rest),
        _ => {
            eprintln!("uso: yai hw | yai models <list|pull|import|rm>");
            ExitCode::from(2)
        }
    }
}
