//! `yai` command line interface. Provisional: the real CLI arrives in stage 02.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["hw"] => match yai_runtime::hardware::detect() {
            Ok(hardware) => {
                println!("{hardware}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("não foi possível ler o hardware: {error}");
                ExitCode::from(3)
            }
        },
        _ => {
            eprintln!("uso: yai hw");
            ExitCode::from(2)
        }
    }
}
