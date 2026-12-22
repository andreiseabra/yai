//! `yai update`: the newest signed release, in place of this program.

use std::path::Path;
use std::process::ExitCode;

use yai_protocol::Language;
use yai_runtime::update::{RELEASES, fetch, public_key, replace_current};

const KEY: &str = include_str!("../../../resources/release.pub");

/// The release built for this machine, if releases cover it.
fn target() -> Option<&'static str> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        ("windows", "x86_64") => "x86_64-pc-windows-msvc",
        ("windows", "aarch64") => "aarch64-pc-windows-msvc",
        _ => return None,
    })
}

/// The command of the package manager that owns this copy, which has to do the
/// update itself.
fn managed(program: &Path) -> Option<&'static str> {
    let has = |name: &str| {
        program
            .components()
            .any(|part| part.as_os_str().eq_ignore_ascii_case(name))
    };
    [
        ("Cellar", "brew upgrade yai"),
        ("scoop", "scoop update yai"),
        ("WinGet", "winget upgrade yai"),
    ]
    .into_iter()
    .find_map(|(folder, command)| has(folder).then_some(command))
}

pub fn run(check: bool, language: Language) -> ExitCode {
    let say = |pt: String, en: String| match language {
        Language::PtBr => pt,
        Language::En => en,
    };
    let fail = |message: String| {
        eprintln!("{message}");
        ExitCode::FAILURE
    };
    let current = env!("CARGO_PKG_VERSION");
    let (Some(key), Some(target)) = (public_key(KEY), target()) else {
        return fail(say(
            "Atualização automática: em breve (ainda não há versão assinada para esta máquina)."
                .into(),
            "Automatic update: coming soon (no signed release for this machine yet).".into(),
        ));
    };
    let program = std::env::current_exe().and_then(|path| path.canonicalize());
    if !check && let Some(command) = program.ok().as_deref().and_then(managed) {
        return fail(say(
            format!("Esta cópia veio de um gerenciador de pacotes: use `{command}`."),
            format!("This copy came from a package manager: use `{command}`."),
        ));
    }
    let failed = |error: &dyn std::fmt::Display| {
        say(
            format!("não deu para atualizar: {error}"),
            format!("could not update: {error}"),
        )
    };
    let update = match fetch(RELEASES, &key, current, target) {
        Ok(Some(update)) => update,
        Ok(None) => {
            println!(
                "{}",
                say(
                    format!("Você já tem a versão mais nova ({current})."),
                    format!("You already have the newest version ({current})."),
                )
            );
            return ExitCode::SUCCESS;
        }
        Err(error) => return fail(failed(&error)),
    };
    let version = update.version;
    if check {
        println!(
            "{}",
            say(
                format!("Há a versão {version}; rode `yai update` para instalar."),
                format!("Version {version} is out; run `yai update` to install it."),
            )
        );
        return ExitCode::SUCCESS;
    }
    if let Err(error) = replace_current(&update.binary) {
        return fail(failed(&error));
    }
    println!(
        "{}",
        say(
            format!("Atualizado: {current} → {version}."),
            format!("Updated: {current} → {version}."),
        )
    );
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packaged_copy_is_left_to_its_package_manager() {
        let brew = Path::new("/opt/homebrew/Cellar/yai/0.1.0/bin/yai");
        assert_eq!(managed(brew), Some("brew upgrade yai"));
        assert_eq!(managed(Path::new("/home/a/.local/bin/yai")), None);
    }
}
