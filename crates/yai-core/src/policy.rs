//! What whoever manages the machine forbids (`10-permissoes.md` §2): a file
//! only an administrator writes, which no setting of the user's can override.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

fn file() -> Option<PathBuf> {
    if cfg!(windows) {
        let data = std::env::var_os("ProgramData")?;
        Some(Path::new(&data).join("Yai").join("policy.json"))
    } else if cfg!(target_os = "macos") {
        Some("/Library/Application Support/Yai/policy.json".into())
    } else {
        Some("/etc/yai/policy.json".into())
    }
}

/// Whether the policy of this machine turns the full access mode off.
pub fn full_access_disabled() -> bool {
    file().is_some_and(|path| disabled_by(&path))
}

/// A policy that is there but cannot be read forbids: the administrator meant
/// to restrict something.
fn disabled_by(path: &Path) -> bool {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => return error.kind() != ErrorKind::NotFound,
    };
    serde_json::from_str::<serde_json::Value>(&text).map_or(true, |policy| {
        match policy.get("disableFullAccess") {
            None => !policy.is_object(),
            Some(value) => value != &serde_json::Value::Bool(false),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_absent_policy_or_one_that_says_so_leaves_full_access_on() {
        let path = std::env::temp_dir().join(format!("yai-policy-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert!(!disabled_by(&path));
        for (text, disabled) in [
            (r#"{"disableFullAccess": true}"#, true),
            (r#"{"disableFullAccess": false}"#, false),
            ("{}", false),
            (r#"{"disableFullAccess": "no"}"#, true),
            ("[]", true),
            ("{ broken", true),
        ] {
            std::fs::write(&path, text).expect("write");
            assert_eq!(disabled_by(&path), disabled, "{text}");
        }
        let _ = std::fs::remove_file(&path);
    }
}
