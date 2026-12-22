//! The session token: who may drive the agent.

use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;

/// Under Yai's folder. The agent's tools and sandbox keep away from it by this
/// name (`yai-tools`, `confine.rs`).
const FOLDER: &str = "server-auth";
const BYTES: usize = 32;

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        // Writing to a string does not fail.
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// A secret, or a number used once, from the system's own random source.
pub(crate) fn random() -> io::Result<String> {
    let mut bytes = [0u8; BYTES];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(hex(&bytes))
}

/// Whether `text` has the shape of what [`random`] gives.
pub(crate) fn well_formed(text: &str) -> bool {
    text.len() == BYTES * 2 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Never printed: it has no `Display`, and `Debug` hides it.
#[derive(Clone)]
pub(crate) struct Token(String);

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(hidden)")
    }
}

fn file_of(home: &Path, port: u16) -> PathBuf {
    home.join(FOLDER).join(format!("{port}.token"))
}

impl Token {
    /// From the system's own random source.
    pub(crate) fn new() -> io::Result<Self> {
        random().map(Self)
    }

    /// Whether `given` is the token, in a time that does not tell how close.
    pub(crate) fn matches(&self, given: &[u8]) -> bool {
        self.0.as_bytes().ct_eq(given).into()
    }

    fn mac(&self, port: u16, nonce: &str) -> Option<Hmac<Sha256>> {
        let mut mac = Hmac::<Sha256>::new_from_slice(self.0.as_bytes()).ok()?;
        mac.update(format!("yai-server|{port}|{nonce}").as_bytes());
        Some(mac)
    }

    /// Shows that the token is known without showing it.
    pub(crate) fn proof(&self, port: u16, nonce: &str) -> Option<String> {
        Some(hex(&self.mac(port, nonce)?.finalize().into_bytes()))
    }

    /// Whether `proof` is this token's for `nonce`, in constant time.
    pub(crate) fn proves(&self, port: u16, nonce: &str, proof: &str) -> bool {
        self.proof(port, nonce)
            .is_some_and(|ours| ours.as_bytes().ct_eq(proof.as_bytes()).into())
    }

    pub(crate) fn reveal(&self) -> &str {
        &self.0
    }

    /// Where the clients of this user find it, readable by its owner only. On
    /// Windows that comes from the folder, which is under the user's profile.
    pub(crate) fn write(&self, home: &Path, port: u16) -> io::Result<TokenFile> {
        let folder = home.join(FOLDER);
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&folder)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o700))?;
        }
        let path = file_of(home, port);
        // Left by a server that was killed: the port is ours now.
        match fs::remove_file(&path) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&path)?;
        let written = TokenFile(path);
        file.write_all(self.0.as_bytes())?;
        Ok(written)
    }

    /// The token of the server on `port`.
    pub(crate) fn read(home: &Path, port: u16) -> io::Result<Self> {
        let path = file_of(home, port);
        if !fs::symlink_metadata(&path)?.is_file() {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut text = String::new();
        fs::File::open(path)?
            .take(BYTES as u64 * 2 + 1)
            .read_to_string(&mut text)?;
        match well_formed(&text) {
            true => Ok(Self(text)),
            false => Err(ErrorKind::InvalidData.into()),
        }
    }
}

/// Removes the file when dropped.
pub(crate) struct TokenFile(PathBuf);

impl TokenFile {
    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TokenFile {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_file(&self.0) {
            tracing::warn!(%error, "could not remove the access token");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_differ_match_only_themselves_and_are_not_printed() {
        let (one, two) = (Token::new().expect("one"), Token::new().expect("two"));
        assert_ne!(one.reveal(), two.reveal());
        assert!(one.matches(one.reveal().as_bytes()));
        assert!(!one.matches(two.reveal().as_bytes()));
        assert!(!one.matches(b""));
        assert!(!format!("{one:?}").contains(one.reveal()));
    }
}
