//! The one server a folder of Yai may have in the background, and where it says
//! it is.

use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};

use crate::ServerError;
use crate::host::url_file;

/// Held for as long as the server lives; the system releases it however the
/// process ends.
pub struct Claim {
    _lock: File,
    url: PathBuf,
}

impl Claim {
    /// Takes the folder, or says another server has it.
    pub fn new(home: &Path) -> Result<Self, ServerError> {
        let url = url_file(home);
        let lock = url.with_file_name("server.lock");
        let folder = url.parent().unwrap_or(home);
        let file = fs::create_dir_all(folder)
            .and_then(|()| {
                File::options()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(lock)
            })
            .map_err(ServerError::Serve)?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _lock: file, url }),
            Err(TryLockError::WouldBlock) => Err(ServerError::AlreadyRunning),
            Err(TryLockError::Error(error)) => Err(ServerError::Serve(error)),
        }
    }

    /// Whole or not at all: written beside the file, then put in its place.
    pub(crate) fn publish(&self, address: &str) -> std::io::Result<()> {
        let temporary = self.url.with_extension("new");
        fs::write(&temporary, address)?;
        fs::rename(temporary, &self.url)
    }

    pub(crate) fn url_file(&self) -> &Path {
        &self.url
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        // While the folder is still ours.
        let _ = fs::remove_file(&self.url);
    }
}
