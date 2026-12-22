//! Newer releases of `yai` itself. Nothing is used before its signature is
//! checked, and the signed comment (`yai <version> <target>`) is what stops an
//! old or foreign binary from being passed off as the update.

use minisign_verify::{PublicKey, Signature};

pub const RELEASES: &str = "https://github.com/andreiseabra/yai/releases/latest/download";

const MAX_SIGNATURE: u64 = 4 * 1024;
const MAX_BINARY: u64 = 256 * 1024 * 1024;
/// A download that stalls must not hang the command.
const MAX_BODY_TIME: std::time::Duration = std::time::Duration::from_secs(15 * 60);

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("could not download the release: {0}")]
    Http(#[from] ureq::Error),
    #[error("the signature does not match; nothing was changed")]
    Signature,
    #[error("the signed release is not for this program or platform")]
    Mismatch,
}

#[derive(Debug)]
pub struct Update {
    pub version: String,
    pub binary: Vec<u8>,
}

/// The key in a minisign `.pub` file, if there is one.
pub fn public_key(file: &str) -> Option<PublicKey> {
    let line = file
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("untrusted comment:"))?;
    PublicKey::from_base64(line).ok()
}

/// How the binary for `target` is called in a release.
pub fn asset_name(target: &str) -> String {
    let extension = match target.contains("windows") {
        true => ".exe",
        false => "",
    };
    format!("yai-{target}{extension}")
}

fn number(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.').map(|part| part.parse().ok());
    let found = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(found)
}

/// The release at `base`, when it is newer than `current`.
pub fn fetch(
    base: &str,
    key: &PublicKey,
    current: &str,
    target: &str,
) -> Result<Option<Update>, UpdateError> {
    let agent = crate::store::agent();
    let url = format!("{base}/{}", asset_name(target));
    let text = agent
        .get(format!("{url}.minisig"))
        .config()
        .timeout_recv_body(Some(MAX_BODY_TIME))
        .build()
        .call()?
        .into_body()
        .into_with_config()
        .limit(MAX_SIGNATURE)
        .read_to_string()?;
    let signature = Signature::decode(&text).map_err(|_| UpdateError::Signature)?;
    let words: Vec<&str> = signature.trusted_comment().split(' ').collect();
    let &["yai", version, signed_for] = words.as_slice() else {
        return Err(UpdateError::Mismatch);
    };
    let (Some(new), Some(old)) = (number(version), number(current)) else {
        return Err(UpdateError::Mismatch);
    };
    if signed_for != target {
        return Err(UpdateError::Mismatch);
    }
    if new <= old {
        return Ok(None);
    }
    let binary = agent
        .get(&url)
        .config()
        .timeout_recv_body(Some(MAX_BODY_TIME))
        .build()
        .call()?
        .into_body()
        .into_with_config()
        .limit(MAX_BINARY)
        .read_to_vec()?;
    // Covers the file and the comment read above.
    key.verify(&binary, &signature, false)
        .map_err(|_| UpdateError::Signature)?;
    Ok(Some(Update {
        version: version.to_owned(),
        binary,
    }))
}

/// Puts `binary` in the place of the program that is running.
pub fn replace_current(binary: &[u8]) -> std::io::Result<()> {
    // Through any link, to the file itself.
    replace(&std::env::current_exe()?.canonicalize()?, binary)
}

/// `target` is left as it was unless the whole new file could be written.
fn replace(target: &std::path::Path, binary: &[u8]) -> std::io::Result<()> {
    let staged = target.with_extension(format!("new-{}", std::process::id()));
    let result = std::fs::write(&staged, binary).and_then(|()| install(&staged, target));
    let _ = std::fs::remove_file(&staged);
    result
}

#[cfg(unix)]
fn install(staged: &std::path::Path, target: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(staged, std::fs::Permissions::from_mode(0o755))?;
    // Atomic, and the running program keeps the old file.
    std::fs::rename(staged, target)
}

/// Windows does not let a running program be overwritten.
#[cfg(windows)]
fn install(staged: &std::path::Path, _: &std::path::Path) -> std::io::Result<()> {
    self_replace::self_replace(staged)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_file_behind_a_relative_link_is_the_one_replaced() {
        let dir = std::env::temp_dir().join(format!("yai-replace-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("real")).expect("dir");
        std::fs::write(dir.join("real/yai"), b"old").expect("old");
        let link = dir.join("yai");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink("real/yai", &link).expect("link");
        replace(&link.canonicalize().expect("target"), b"new").expect("replace");
        assert_eq!(std::fs::read(dir.join("real/yai")).expect("read"), b"new");
        assert!(link.symlink_metadata().expect("link").is_symlink());
        assert_eq!(
            std::fs::read_dir(dir.join("real")).expect("list").count(),
            1
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
