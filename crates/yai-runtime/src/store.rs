//! Models on disk: download with resume, import, list and delete.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig};

use crate::profiles::{Model, ModelFile};

pub const HUGGING_FACE: &str = "https://huggingface.co";
/// License recorded for imported files, whose origin we cannot know.
pub const UNKNOWN_LICENSE: &str = "desconhecida";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("model database: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("download failed: {0}")]
    Http(#[from] ureq::Error),
    #[error("download of {file} stopped at {received} of {expected} bytes; run it again to resume")]
    Incomplete {
        file: String,
        received: u64,
        expected: u64,
    },
    #[error("{file} does not match its SHA-256; the download was discarded")]
    HashMismatch { file: String },
    #[error("{0} is already being downloaded by another process")]
    Busy(String),
    #[error("not a valid model or file name: {0:?}")]
    InvalidName(String),
    #[error("{0} is not a GGUF file")]
    NotGguf(PathBuf),
    #[error("a model named {0} already exists")]
    AlreadyExists(String),
    #[error("no model named {0}")]
    NotFound(String),
    #[error("the download was cancelled; run it again to resume")]
    Cancelled,
}

/// Where the files of one model come from.
pub struct Source<'a> {
    pub base_url: &'a str,
    pub repo: &'a str,
    pub revision: &'a str,
    pub files: &'a [ModelFile],
}

#[derive(Debug)]
pub struct Progress<'a> {
    pub file: &'a str,
    pub received: u64,
    pub total: u64,
}

#[derive(Debug, Clone)]
pub struct Record {
    pub id: String,
    pub display_name: String,
    pub license: String,
    pub license_checked: String,
    /// `repo@revision`, or the path an imported file came from.
    pub source: String,
    pub size_bytes: u64,
}

pub struct ModelStore {
    models: PathBuf,
    db: Connection,
    /// How long a download may receive nothing before giving up.
    idle_timeout: Duration,
}

/// A single path component that cannot leave the folder it is joined to.
fn safe_name(name: &str) -> Result<&str, StoreError> {
    // Windows drops a trailing dot or space and treats device names as devices.
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let device = ["CON", "PRN", "AUX", "NUL"]
        .iter()
        .any(|reserved| stem.eq_ignore_ascii_case(reserved))
        || (stem.len() == 4
            && ["COM", "LPT"]
                .iter()
                .any(|port| stem.get(..3).is_some_and(|p| p.eq_ignore_ascii_case(port)))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    if name.is_empty()
        || name.starts_with('.')
        || name.ends_with(['.', ' '])
        || name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
        || name.contains(char::is_control)
        || device
    {
        return Err(StoreError::InvalidName(name.into()));
    }
    Ok(name)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn sha256_of(path: &Path, cancel: &AtomicBool) -> Result<String, StoreError> {
    let mut hasher = Sha256::new();
    let mut file = File::open(path)?;
    let mut buffer = vec![0; 1 << 20];
    loop {
        // Tens of GiB take a while: leaving is possible here too.
        if cancel.load(Ordering::SeqCst) {
            return Err(StoreError::Cancelled);
        }
        match file.read(&mut buffer)? {
            0 => return Ok(hex(&hasher.finalize())),
            read => hasher.update(&buffer[..read]),
        }
    }
}

// rustls deprecates its ring provider for lacking post-quantum key exchange. The
// replacement, aws-lc-rs, needs extra build tools on Windows, and downloads are
// public files checked against a pinned SHA-256.
#[allow(deprecated)]
pub(crate) fn agent() -> ureq::Agent {
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .build()
        .new_agent()
}

impl ModelStore {
    /// Opens (creating if needed) the store under `home`, normally `~/.yai`.
    pub fn open(home: &Path) -> Result<Self, StoreError> {
        let models = home.join("models");
        fs::create_dir_all(&models)?;
        let db = Connection::open(home.join("yai.db"))?;
        db.busy_timeout(Duration::from_secs(5))?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS models (
                id TEXT PRIMARY KEY,
                display_name TEXT NOT NULL,
                license TEXT NOT NULL,
                license_checked TEXT NOT NULL,
                source TEXT NOT NULL,
                size_bytes INTEGER NOT NULL
            )",
        )?;
        Ok(Self {
            models,
            db,
            idle_timeout: Duration::from_secs(60),
        })
    }

    pub fn list(&self) -> Result<Vec<Record>, StoreError> {
        let mut statement = self.db.prepare(
            "SELECT id, display_name, license, license_checked, source, size_bytes
             FROM models ORDER BY id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(Record {
                id: row.get(0)?,
                display_name: row.get(1)?,
                license: row.get(2)?,
                license_checked: row.get(3)?,
                source: row.get(4)?,
                size_bytes: row.get::<_, i64>(5)?.unsigned_abs(),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn save(&self, record: &Record) -> Result<(), StoreError> {
        self.db.execute(
            "INSERT OR REPLACE INTO models VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                record.id,
                record.display_name,
                record.license,
                record.license_checked,
                record.source,
                i64::try_from(record.size_bytes).unwrap_or(i64::MAX),
            ],
        )?;
        Ok(())
    }

    /// Downloads what is missing and records the model once every file checks out.
    pub fn pull(
        &self,
        model: &Model,
        source: &Source<'_>,
        progress: &mut dyn FnMut(Progress<'_>),
    ) -> Result<(), StoreError> {
        self.pull_cancellable(model, source, &AtomicBool::new(false), progress)
    }

    /// [`Self::pull`] that stops when `cancel` is set, keeping what arrived.
    pub fn pull_cancellable(
        &self,
        model: &Model,
        source: &Source<'_>,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(Progress<'_>),
    ) -> Result<(), StoreError> {
        let folder = self.models.join(safe_name(&model.id)?);
        // Imported files have no checked license: never write over them.
        let imported = self
            .db
            .query_row(
                "SELECT 1 FROM models WHERE id = ?1 COLLATE NOCASE AND license_checked = ''",
                [&model.id],
                |_| Ok(()),
            )
            .optional()?;
        if imported.is_some() {
            return Err(StoreError::AlreadyExists(model.id.clone()));
        }
        fs::create_dir_all(&folder)?;
        let agent = agent();
        for file in source.files {
            let name = safe_name(file.path.rsplit('/').next().unwrap_or_default())?;
            let url = format!(
                "{}/{}/resolve/{}/{}",
                source.base_url, source.repo, source.revision, file.path
            );
            fetch(
                &agent,
                &url,
                &folder.join(name),
                file,
                self.idle_timeout,
                cancel,
                progress,
            )?;
        }
        self.save(&Record {
            id: model.id.clone(),
            display_name: model.display_name.clone(),
            license: model.license.clone(),
            license_checked: model.license_checked.clone(),
            source: format!("{}@{}", source.repo, source.revision),
            size_bytes: source.files.iter().map(|file| file.size).sum(),
        })
    }

    /// Copies a GGUF file the user already has into the store.
    pub fn import(&self, path: &Path) -> Result<Record, StoreError> {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| StoreError::InvalidName(path.display().to_string()))?;
        let id = safe_name(name.strip_suffix(".gguf").unwrap_or(name))?.to_owned();
        let mut magic = [0; 4];
        if File::open(path)?.read_exact(&mut magic).is_err() || &magic != b"GGUF" {
            return Err(StoreError::NotGguf(path.into()));
        }
        let folder = self.models.join(&id);
        let known = self
            .db
            .query_row("SELECT 1 FROM models WHERE id = ?1", [&id], |_| Ok(()))
            .optional()?;
        if known.is_some() || folder.exists() {
            return Err(StoreError::AlreadyExists(id));
        }
        fs::create_dir_all(&folder)?;
        let size_bytes = match fs::copy(path, folder.join(name)) {
            Ok(size) => size,
            Err(error) => {
                let _ = fs::remove_dir_all(&folder);
                return Err(error.into());
            }
        };
        let record = Record {
            display_name: id.clone(),
            id,
            license: UNKNOWN_LICENSE.into(),
            license_checked: String::new(),
            source: path.display().to_string(),
            size_bytes,
        };
        self.save(&record)?;
        Ok(record)
    }

    /// The GGUF to load: for a split model, the first part.
    pub fn gguf(&self, id: &str) -> Result<PathBuf, StoreError> {
        let known = self.list()?.into_iter().any(|record| record.id == id);
        let folder = self.models.join(safe_name(id)?);
        let mut files = Vec::new();
        if known {
            for entry in fs::read_dir(folder)? {
                let path = entry?.path();
                if path
                    .extension()
                    .is_some_and(|extension| extension == "gguf")
                {
                    files.push(path);
                }
            }
        }
        files.sort();
        files
            .into_iter()
            .next()
            .ok_or_else(|| StoreError::NotFound(id.into()))
    }

    /// Deletes the store's copy of a model, including a half-finished download.
    pub fn remove(&self, id: &str) -> Result<(), StoreError> {
        let folder = self.models.join(safe_name(id)?);
        // Compare names exactly: macOS and Windows would open `MINE` as `mine`.
        let mut had_files = false;
        for entry in fs::read_dir(&self.models)? {
            had_files |= entry?.file_name() == id;
        }
        if had_files {
            fs::remove_dir_all(&folder)?;
        }
        let rows = self.db.execute("DELETE FROM models WHERE id = ?1", [id])?;
        if rows == 0 && !had_files {
            return Err(StoreError::NotFound(id.into()));
        }
        Ok(())
    }
}

/// Releases the lock explicitly: a process being spawned by another thread holds
/// a copy of the handle for an instant, which would keep the lock past `close`.
struct Unlock(File);

impl Drop for Unlock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// `dest` plus a suffix, keeping the original extension.
fn sibling(dest: &Path, suffix: &str) -> PathBuf {
    let mut name = dest.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Reads the body on another thread so a silent connection cannot hang the download.
fn read_in_background(mut body: impl Read + Send + 'static) -> mpsc::Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::sync_channel(4);
    std::thread::spawn(move || {
        let mut buffer = vec![0; 1 << 16];
        // A dropped connection ends the loop; what arrived stays for the next run.
        while let Ok(read @ 1..) = body.read(&mut buffer) {
            if sender.send(buffer[..read].to_vec()).is_err() {
                break;
            }
        }
    });
    receiver
}

/// Fetches one file into `dest`, continuing a previous `.part` when the server allows it.
pub(crate) fn fetch(
    agent: &ureq::Agent,
    url: &str,
    dest: &Path,
    file: &ModelFile,
    idle_timeout: Duration,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress<'_>),
) -> Result<(), StoreError> {
    let name = dest
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    // A separate lock file, held until the end: Windows locks block other handles.
    let lock = File::create(sibling(dest, ".lock"))?;
    let lock = Unlock(lock);
    match lock.0.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Err(StoreError::Busy(name)),
        Err(TryLockError::Error(error)) => return Err(error.into()),
    }
    // The note says which hash a finished file passed, so 40 GB is not re-read.
    let verified = sibling(dest, ".sha256");
    if fs::metadata(dest).is_ok_and(|meta| meta.len() == file.size) {
        let noted = fs::read_to_string(&verified).unwrap_or_default();
        if noted == file.sha256 || sha256_of(dest, cancel)?.eq_ignore_ascii_case(&file.sha256) {
            fs::write(&verified, &file.sha256)?;
            return Ok(());
        }
    }
    let part = sibling(dest, ".part");
    // Not append mode: Windows refuses to truncate a file opened that way.
    let mut out = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&part)?;

    let mut received = out.metadata()?.len();
    if received > file.size {
        out.set_len(0)?;
        received = 0;
    }
    if received < file.size {
        if cancel.load(Ordering::SeqCst) {
            return Err(StoreError::Cancelled);
        }
        let mut request = agent.get(url);
        if received > 0 {
            request = request.header("Range", format!("bytes={received}-"));
        }
        let response = request.call()?;
        let resumes = response.status() == 206
            && response
                .headers()
                .get("content-range")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.starts_with(&format!("bytes {received}-")));
        if !resumes {
            out.set_len(0)?;
            received = 0;
        }
        out.seek(SeekFrom::Start(received))?;
        let chunks = read_in_background(response.into_body().into_reader());
        // Waits in short steps, so a cancel is heard on a quiet connection.
        let step = idle_timeout.min(Duration::from_millis(200));
        let mut idle = Duration::ZERO;
        while received < file.size {
            if cancel.load(Ordering::SeqCst) {
                return Err(StoreError::Cancelled);
            }
            let chunk = match chunks.recv_timeout(step) {
                Ok(chunk) => chunk,
                Err(mpsc::RecvTimeoutError::Timeout) if idle + step < idle_timeout => {
                    idle += step;
                    continue;
                }
                Err(_) => break,
            };
            idle = Duration::ZERO;
            let read = chunk.len().min((file.size - received) as usize);
            out.write_all(&chunk[..read])?;
            received += read as u64;
            progress(Progress {
                file: &name,
                received,
                total: file.size,
            });
        }
    }
    out.flush()?;
    if received < file.size {
        return Err(StoreError::Incomplete {
            file: name,
            received,
            expected: file.size,
        });
    }
    if !sha256_of(&part, cancel)?.eq_ignore_ascii_case(&file.sha256) {
        drop(out);
        fs::remove_file(&part)?;
        return Err(StoreError::HashMismatch { file: name });
    }
    out.sync_all()?;
    drop(out);
    fs::rename(&part, dest)?;
    fs::write(&verified, &file.sha256)?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    use super::*;

    /// Serves `body`, cutting the first `cuts` responses in half. Records each `Range`.
    pub(crate) fn serve(
        body: Vec<u8>,
        cuts: usize,
        ranges: bool,
    ) -> (String, Arc<Mutex<Vec<Option<u64>>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!("http://{}", listener.local_addr().expect("address"));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for (number, stream) in listener.incoming().enumerate() {
                let mut stream = stream.expect("connection");
                let mut start = None;
                for line in BufReader::new(&stream).lines() {
                    let line = line.expect("request").to_ascii_lowercase();
                    if let Some(range) = line.strip_prefix("range: bytes=") {
                        start = range.trim_end_matches('-').parse::<u64>().ok();
                    }
                    if line.is_empty() {
                        break;
                    }
                }
                log.lock().expect("log").push(start);
                let from = start.filter(|_| ranges).unwrap_or(0) as usize;
                let rest = &body[from..];
                let status = if from > 0 {
                    format!(
                        "206 Partial Content\r\nContent-Range: bytes {from}-{}/{}",
                        body.len() - 1,
                        body.len()
                    )
                } else {
                    "200 OK".into()
                };
                let send = if number < cuts {
                    rest.len() / 2
                } else {
                    rest.len()
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    rest.len()
                );
                let _ = stream.write_all(&rest[..send]);
            }
        });
        (url, seen)
    }

    pub(crate) fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("yai-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn body() -> Vec<u8> {
        (0..200_000u32).map(|i| (i % 251) as u8).collect()
    }

    fn model() -> Model {
        Model {
            id: "Test-1B".into(),
            display_name: "Teste".into(),
            base_model: "Test-1B".into(),
            license: "Apache-2.0".into(),
            license_checked: "2026-12-21".into(),
        }
    }

    fn file(body: &[u8]) -> ModelFile {
        ModelFile {
            path: "sub/test.gguf".into(),
            size: body.len() as u64,
            sha256: hex(&Sha256::digest(body)),
        }
    }

    fn pull(store: &ModelStore, url: &str, file: &ModelFile) -> Result<(), StoreError> {
        store.pull(
            &model(),
            &Source {
                base_url: url,
                repo: "org/repo",
                revision: "abc",
                files: std::slice::from_ref(file),
            },
            &mut |_| {},
        )
    }

    #[test]
    fn an_interrupted_download_resumes_and_matches_the_hash() {
        let (body, dir) = (body(), scratch("resume"));
        let (url, seen) = serve(body.clone(), 1, true);
        let store = ModelStore::open(&dir).expect("store");
        let file = file(&body);

        assert!(matches!(
            pull(&store, &url, &file),
            Err(StoreError::Incomplete { .. })
        ));
        assert!(store.list().expect("list").is_empty());
        pull(&store, &url, &file).expect("second attempt");

        let ranges = seen.lock().expect("log").clone();
        assert_eq!(ranges[0], None);
        assert!(ranges[1].is_some_and(|start| start > 0), "{ranges:?}");
        let saved = dir.join("models/Test-1B/test.gguf");
        assert_eq!(std::fs::read(saved).expect("saved"), body);

        let listed = store.list().expect("list");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].license, "Apache-2.0");
        assert_eq!(listed[0].license_checked, "2026-12-21");
        assert_eq!(listed[0].size_bytes, body.len() as u64);
        assert!(store.gguf("Test-1B").expect("gguf").ends_with("test.gguf"));
        assert!(matches!(store.gguf("other"), Err(StoreError::NotFound(_))));

        // Nothing left to fetch.
        pull(&store, &url, &file).expect("third attempt");
        assert_eq!(seen.lock().expect("log").len(), 2);
    }

    #[test]
    fn a_server_without_ranges_restarts_from_zero() {
        let (body, dir) = (body(), scratch("noranges"));
        let (url, _) = serve(body.clone(), 1, false);
        let store = ModelStore::open(&dir).expect("store");
        let file = file(&body);
        assert!(pull(&store, &url, &file).is_err());
        pull(&store, &url, &file).expect("restart");
    }

    #[test]
    fn a_wrong_hash_is_rejected_and_discarded() {
        let (body, dir) = (body(), scratch("hash"));
        let (url, _) = serve(body.clone(), 0, true);
        let store = ModelStore::open(&dir).expect("store");
        let mut file = file(&body);
        file.sha256 = "0".repeat(64);
        assert!(matches!(
            pull(&store, &url, &file),
            Err(StoreError::HashMismatch { .. })
        ));
        assert!(!dir.join("models/Test-1B/test.gguf").exists());
        assert!(!dir.join("models/Test-1B/test.gguf.part").exists());
        assert!(store.list().expect("list").is_empty());
    }

    /// Needs the network: TLS, the redirect to the CDN, and `Range` surviving it.
    #[test]
    #[ignore = "reaches huggingface.co; run with --ignored"]
    fn hugging_face_resumes_through_its_redirect() {
        let url = format!(
            "{HUGGING_FACE}/unsloth/Qwen3.5-4B-GGUF/resolve/\
             e87f176479d0855a907a41277aca2f8ee7a09523/Qwen3.5-4B-Q5_K_M.gguf"
        );
        let response = agent()
            .get(&url)
            .header("Range", "bytes=3143656600-")
            .call()
            .expect("request");
        assert_eq!(response.status(), 206);
        let range = response.headers().get("content-range").expect("range");
        assert_eq!(range, "bytes 3143656600-3143656607/3143656608");
    }

    #[test]
    fn a_download_never_replaces_an_imported_model() {
        let (body, dir) = (body(), scratch("clash"));
        std::fs::create_dir_all(&dir).expect("dir");
        let source = dir.join("Test-1B.gguf");
        std::fs::write(&source, b"GGUF mine").expect("write");
        let (url, seen) = serve(body.clone(), 0, true);
        let store = ModelStore::open(&dir.join("home")).expect("store");
        store.import(&source).expect("import");

        let result = pull(&store, &url, &file(&body));
        assert!(matches!(result, Err(StoreError::AlreadyExists(_))));
        assert!(seen.lock().expect("log").is_empty());
        assert_eq!(store.list().expect("list")[0].license, UNKNOWN_LICENSE);
    }

    #[test]
    fn a_file_of_the_right_size_but_other_content_is_fetched_again() {
        let (old, dir) = (body(), scratch("stale"));
        let mut new = old.clone();
        new.reverse();
        let store = ModelStore::open(&dir).expect("store");
        let (url, _) = serve(old.clone(), 0, true);
        pull(&store, &url, &file(&old)).expect("old");
        let (url, _) = serve(new.clone(), 0, true);
        pull(&store, &url, &file(&new)).expect("new");
        let saved = dir.join("models/Test-1B/test.gguf");
        assert_eq!(std::fs::read(saved).expect("saved"), new);
    }

    #[test]
    fn a_stalled_connection_gives_up_and_can_resume() {
        let (body, dir) = (body(), scratch("stall"));
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!("http://{}", listener.local_addr().expect("address"));
        let length = body.len();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("connection");
            for line in BufReader::new(&stream).lines() {
                if line.expect("request").is_empty() {
                    break;
                }
            }
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\nGGUF"
            );
            std::thread::sleep(Duration::from_secs(30));
        });
        let mut store = ModelStore::open(&dir).expect("store");
        store.idle_timeout = Duration::from_millis(300);
        let result = pull(&store, &url, &file(&body));
        assert!(
            matches!(result, Err(StoreError::Incomplete { received: 4, .. })),
            "{result:?}"
        );
    }

    #[test]
    fn a_second_download_of_the_same_file_is_refused() {
        let (body, dir) = (body(), scratch("busy"));
        let store = ModelStore::open(&dir).expect("store");
        let folder = dir.join("models/Test-1B");
        std::fs::create_dir_all(&folder).expect("dir");
        let lock = File::create(folder.join("test.gguf.lock")).expect("lock file");
        lock.try_lock().expect("lock");
        let result = pull(&store, "http://127.0.0.1:9", &file(&body));
        assert!(matches!(result, Err(StoreError::Busy(_))), "{result:?}");
    }

    #[test]
    fn remove_needs_the_exact_name() {
        let dir = scratch("case");
        std::fs::create_dir_all(&dir).expect("dir");
        let source = dir.join("mine.gguf");
        std::fs::write(&source, b"GGUF").expect("write");
        let store = ModelStore::open(&dir.join("home")).expect("store");
        store.import(&source).expect("import");
        assert!(matches!(store.remove("MINE"), Err(StoreError::NotFound(_))));
        assert_eq!(store.list().expect("list").len(), 1);
        assert!(dir.join("home/models/mine/mine.gguf").exists());
    }

    #[test]
    fn names_windows_would_alias_or_a_terminal_would_obey_are_refused() {
        for name in [
            "mine.",
            "mine ",
            "a\nb",
            "a\u{1b}[2J",
            "a*b",
            "a|b",
            "CON",
            "nul.gguf",
            "Com1",
        ] {
            assert!(safe_name(name).is_err(), "{name:?}");
        }
        for name in ["Qwen3.5-4B", "mine v2", "modelo-é", "console"] {
            assert!(safe_name(name).is_ok(), "{name:?}");
        }
    }

    #[test]
    fn imports_lists_and_removes_a_local_file() {
        let dir = scratch("import");
        std::fs::create_dir_all(&dir).expect("dir");
        let source = dir.join("mine.gguf");
        std::fs::write(&source, b"GGUF rest of the model").expect("write");
        let store = ModelStore::open(&dir.join("home")).expect("store");

        let record = store.import(&source).expect("import");
        assert_eq!(record.id, "mine");
        assert_eq!(record.license, UNKNOWN_LICENSE);
        assert!(matches!(
            store.import(&source),
            Err(StoreError::AlreadyExists(_))
        ));

        store.remove("mine").expect("remove");
        assert!(store.list().expect("list").is_empty());
        assert!(source.exists(), "the user's own file stays");
        assert!(matches!(store.remove("mine"), Err(StoreError::NotFound(_))));
    }

    #[test]
    fn refuses_what_is_not_a_model_or_would_escape_the_folder() {
        let dir = scratch("refuse");
        std::fs::create_dir_all(&dir).expect("dir");
        let text = dir.join("notes.gguf");
        std::fs::write(&text, b"hello").expect("write");
        let store = ModelStore::open(&dir.join("home")).expect("store");
        assert!(matches!(store.import(&text), Err(StoreError::NotGguf(_))));

        let mut model = model();
        for id in ["..", "a/b", "a\\b", ""] {
            model.id = id.into();
            let result = store.pull(
                &model,
                &Source {
                    base_url: "http://127.0.0.1:9",
                    repo: "r",
                    revision: "v",
                    files: &[],
                },
                &mut |_| {},
            );
            assert!(matches!(result, Err(StoreError::InvalidName(_))), "{id:?}");
        }
    }

    #[test]
    fn a_cancel_is_heard_while_the_hash_is_checked_and_nothing_is_lost() {
        let body = body();
        let (url, _) = serve(body.clone(), 0, true);
        let folder = scratch("cancel-hash");
        fs::create_dir_all(&folder).expect("folder");
        let dest = folder.join("m.gguf");
        let file = ModelFile {
            path: "m.gguf".into(),
            size: body.len() as u64,
            sha256: hex(&Sha256::digest(&body)),
        };
        let cancel = AtomicBool::new(false);
        // Set with the last bytes: only the verification is left.
        let outcome = fetch(
            &agent(),
            &url,
            &dest,
            &file,
            Duration::from_secs(5),
            &cancel,
            &mut |p| cancel.store(p.received == p.total, Ordering::SeqCst),
        );
        assert!(matches!(outcome, Err(StoreError::Cancelled)), "{outcome:?}");
        assert!(!dest.exists());
        assert!(sibling(&dest, ".part").exists());
    }
}
