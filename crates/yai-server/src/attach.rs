//! The files the user picked to attach, held by the app until sent. The
//! webview knows each by a random id, its name and its size: never its path,
//! never its text.
//!
//! The user picking a file is the user's own act, so no permission rule of the
//! project is asked, secret files included; the rules govern what the agent's
//! tools read on their own (`docs/plano/10-permissoes.md`).

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use yai_protocol::{
    ApiError, AttachPicked, AttachedFile, AttachedText, RejectReason, RejectedFile,
};

/// Files held at once.
const COUNT: usize = 10;
/// Whatever the window, no more than this in all.
const MOST: usize = 2 * 1024 * 1024;

/// Bytes all the files may take together: about half the window, at three
/// bytes to a token. With the window unknown, the send decides.
fn budget(window: Option<u32>) -> usize {
    match window.filter(|&tokens| tokens > 0) {
        Some(window) => (window as usize).saturating_mul(3).min(MOST * 2) / 2,
        None => MOST,
    }
}

#[derive(Default)]
pub struct Attachments(Mutex<Vec<(String, AttachedText)>>);

/// Opens without waiting for a writer, should the file have become a pipe, and
/// without following a link.
#[cfg(unix)]
fn open(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
}

#[cfg(not(unix))]
fn open(path: &Path) -> io::Result<File> {
    File::open(path)
}

/// The text of a regular file of at most `most` bytes.
fn text_of(path: &Path, most: usize) -> Result<String, RejectReason> {
    let unreadable = |_: io::Error| RejectReason::Unreadable;
    // A link is refused: what is read is what was picked.
    if !path.symlink_metadata().map_err(unreadable)?.is_file() {
        return Err(RejectReason::Unreadable);
    }
    let file = open(path).map_err(unreadable)?;
    // Of what was opened: the path may have changed since.
    if !file.metadata().map_err(unreadable)?.is_file() {
        return Err(RejectReason::Unreadable);
    }
    let mut bytes = Vec::new();
    file.take(most as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    // Told apart before the size: a large binary is binary first.
    if bytes.contains(&0) {
        return Err(RejectReason::Binary);
    }
    if bytes.len() > most {
        return Err(RejectReason::TooLarge);
    }
    let mut text = String::from_utf8(bytes).map_err(|_| RejectReason::Binary)?;
    if text.starts_with('\u{feff}') {
        text.drain(..'\u{feff}'.len_utf8());
    }
    Ok(text)
}

fn random_id() -> Option<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).ok()?;
    Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

impl Attachments {
    fn held(&self) -> MutexGuard<'_, Vec<(String, AttachedText)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads and keeps what fits, for a model with a window of `window` tokens.
    /// Blocks on the disk.
    pub fn add<P: AsRef<Path>>(&self, paths: &[P], window: Option<u32>) -> AttachPicked {
        let total = budget(window);
        let mut picked = AttachPicked::default();
        for path in paths {
            let path = path.as_ref();
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy())
                .unwrap_or_default();
            let name: String = yai_ext::skills::visible(&name)
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            let (count, used) = {
                let held = self.held();
                let used: usize = held.iter().map(|(_, file)| file.body.len()).sum();
                (held.len(), used)
            };
            let read = match count >= COUNT {
                true => Err(RejectReason::TooMany),
                false => text_of(path, total.saturating_sub(used)),
            };
            let kept = read.and_then(|body| {
                let id = random_id().ok_or(RejectReason::Unreadable)?;
                Ok((id, body))
            });
            match kept {
                Ok((id, body)) => {
                    picked.files.push(AttachedFile {
                        id: id.clone(),
                        name: name.clone(),
                        size: body.len() as u64,
                    });
                    self.held().push((id, AttachedText { name, body }));
                }
                Err(reason) => picked.rejected.push(RejectedFile { name, reason }),
            }
        }
        picked
    }

    /// What goes with a message, in the order asked. They stay held until
    /// [`Self::remove`]: a send that fails can be tried again.
    pub fn get(&self, ids: &[String]) -> Result<Vec<AttachedText>, ApiError> {
        let held = self.held();
        let mut seen: Vec<&String> = Vec::new();
        let mut files = Vec::new();
        for id in ids {
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            let file = held.iter().find(|(held, _)| held == id);
            let (_, file) = file.ok_or_else(|| ApiError {
                code: "unknown_attachment".into(),
                message: "that file is no longer attached: pick it again".into(),
            })?;
            files.push(file.clone());
        }
        Ok(files)
    }

    pub fn remove(&self, id: &str) {
        self.held().retain(|(held, _)| held != id);
    }

    pub fn clear(&self) {
        self.held().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_text_that_fits_is_kept_and_named_by_id() {
        let base = std::env::temp_dir().join(format!("yai-attach-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("dir");
        let file = |name: &str, bytes: &[u8]| {
            let path = base.join(name);
            fs::write(&path, bytes).expect("write");
            path
        };
        let paths = [
            file("a.txt", "\u{feff}olá".as_bytes()),
            file("b.bin", b"a\0b"),
            file("c.latin1", b"ol\xe1"),
            file("big.txt", &[b'x'; 200]),
            base.clone(),
            base.join("gone"),
        ];
        let store = Attachments::default();
        // A window of 100 tokens: 150 bytes.
        let picked = store.add(&paths, Some(100));
        assert_eq!(picked.files.len(), 1);
        assert_eq!(
            (picked.files[0].name.as_str(), picked.files[0].size),
            ("a.txt", 4)
        );
        let reasons: Vec<_> = picked.rejected.iter().map(|r| r.reason).collect();
        use RejectReason::*;
        assert_eq!(reasons, [Binary, Binary, TooLarge, Unreadable, Unreadable]);
        // What is held counts against the next pick.
        let half = file("half.txt", &[b'y'; 149]);
        assert_eq!(store.add(&[&half], Some(100)).rejected[0].reason, TooLarge);

        let id = picked.files[0].id.clone();
        let got = store.get(&[id.clone(), id.clone()]).expect("held");
        assert_eq!((got.len(), got[0].body.as_str()), (1, "olá"));
        store.remove(&id);
        assert_eq!(
            store.get(&[id]).expect_err("gone").code,
            "unknown_attachment"
        );

        #[cfg(unix)]
        {
            let link = base.join("link");
            std::os::unix::fs::symlink(base.join("a.txt"), &link).expect("link");
            assert_eq!(store.add(&[link], None).rejected[0].reason, Unreadable);
            let pipe = base.join("pipe");
            let made = std::process::Command::new("mkfifo").arg(&pipe).status();
            assert!(made.expect("mkfifo").success());
            assert_eq!(store.add(&[pipe], None).rejected[0].reason, Unreadable);
        }
        // An unknown window is not guessed: the send decides.
        let large = file("large", &[b'z'; 20_000]);
        assert_eq!(Attachments::default().add(&[large], None).files.len(), 1);
        let small = file("s", b"s");
        let many = vec![small; COUNT + 1];
        let picked = store.add(&many, None);
        assert_eq!(picked.files.len(), COUNT);
        assert_eq!(picked.rejected[0].reason, TooMany);
    }
}
