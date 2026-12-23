//! Installing skills from a folder, a `.zip` or a git address
//! (`docs/plano/04-agente.md` §8.3). What comes in is first put aside and
//! described; only a yes moves it into place. Nothing in it is ever run.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::skills::{header, valid_name, visible};

/// Bounds on what is brought in.
const ENTRIES: usize = 2_000;
const BYTES: u64 = 50_000_000;
const DEPTH: usize = 20;
const CLONE: Duration = Duration::from_secs(120);
const SCRIPTS: [&str; 18] = [
    "sh", "bash", "zsh", "fish", "py", "js", "mjs", "cjs", "ts", "rb", "pl", "php", "lua", "ps1",
    "psm1", "bat", "cmd", "command",
];

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("could not use the files: {0}")]
    File(#[from] io::Error),
    #[error("could not read the zip: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("git could not fetch it")]
    Git,
    #[error("not a folder, a .zip or an https or ssh git address: {0}")]
    Source(String),
    #[error("too large: over {ENTRIES} files or {BYTES} bytes")]
    TooLarge,
    #[error("no skill was found{0}")]
    Nothing(String),
    #[error("`{0}` is already installed; remove it first")]
    Installed(String),
    #[error("`{0}` is not a valid skill name")]
    Name(String),
    #[error("there is no skill `{0}` installed")]
    Unknown(String),
    #[error("the files changed after they were reviewed; nothing was installed")]
    Changed,
}

/// What a skill would bring, to be read before saying yes.
#[derive(Debug, Clone)]
pub struct Review {
    pub name: String,
    pub description: String,
    pub files: Vec<String>,
    /// The files that are programs.
    pub scripts: Vec<String>,
    /// Where it waits, for the user to read before saying yes.
    pub folder: PathBuf,
    /// What the skill says it would use. Yai grants nothing because of it.
    pub allowed_tools: Option<String>,
    dir: PathBuf,
    /// The content of each file as it was when brought in.
    digests: Digests,
}

type Digests = BTreeMap<String, [u8; 32]>;

impl Review {
    /// One of `files`, only while it is still what was brought in.
    pub fn read(&self, file: &str) -> Result<Vec<u8>, InstallError> {
        let digest = self.digests.get(file).ok_or(InstallError::Changed)?;
        let path = self.dir.join(file);
        if !path.symlink_metadata()?.is_file() {
            return Err(InstallError::Changed);
        }
        let content = fs::read(path)?;
        if *digest != <[u8; 32]>::from(Sha256::digest(&content)) {
            return Err(InstallError::Changed);
        }
        Ok(content)
    }
}

/// Every file below `dir`; anything that is not a file or a folder is refused.
fn digests(root: &Path, dir: &Path, found: &mut Digests) -> Result<(), InstallError> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            digests(root, &path, found)?;
        } else if kind.is_file() {
            let relative = path.strip_prefix(root).map_err(|_| InstallError::Changed)?;
            found.insert(
                relative.to_string_lossy().replace('\\', "/"),
                Sha256::digest(fs::read(&path)?).into(),
            );
        } else {
            return Err(InstallError::Changed);
        }
    }
    Ok(())
}

/// Skills put aside. Dropping this removes what was not installed.
#[derive(Debug)]
pub struct Staged {
    folder: PathBuf,
    skills: Vec<Review>,
    problems: Vec<String>,
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

struct Room {
    entries: usize,
    bytes: u64,
}

impl Room {
    fn take(&mut self) -> Result<(), InstallError> {
        self.entries = self.entries.checked_sub(1).ok_or(InstallError::TooLarge)?;
        Ok(())
    }

    /// Writes what `from` gives, counting what really comes out of it.
    fn write(&mut self, from: impl Read, to: &Path) -> Result<(), InstallError> {
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(to)?;
        let copied = io::copy(&mut from.take(self.bytes + 1), &mut file)?;
        self.bytes = self
            .bytes
            .checked_sub(copied)
            .ok_or(InstallError::TooLarge)?;
        file.flush()?;
        Ok(())
    }
}

fn is_git(name: &std::ffi::OsStr) -> bool {
    name.eq_ignore_ascii_case(".git")
}

/// Files and folders only: links and `.git` stay behind.
fn copy(from: &Path, to: &Path, room: &mut Room) -> Result<(), InstallError> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        room.take()?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if is_git(&entry.file_name()) {
            continue;
        }
        if kind.is_dir() {
            copy(&entry.path(), &target, room)?;
        } else if kind.is_file() {
            room.write(fs::File::open(entry.path())?, &target)?;
        }
    }
    Ok(())
}

fn unzip(from: &Path, to: &Path, room: &mut Room) -> Result<(), InstallError> {
    let mut archive = zip::ZipArchive::new(fs::File::open(from)?)?;
    for index in 0..archive.len() {
        room.take()?;
        let entry = archive.by_index(index)?;
        // A name that leaves the folder spoils the whole archive.
        let name = entry
            .enclosed_name()
            .ok_or_else(|| InstallError::Source(format!("unsafe name in {}", from.display())))?;
        if name.components().count() > DEPTH {
            return Err(InstallError::TooLarge);
        }
        if entry.is_dir() || entry.is_symlink() || name.iter().any(is_git) {
            continue;
        }
        room.write(entry, &to.join(name))?;
    }
    Ok(())
}

fn is_git_address(source: &str) -> bool {
    let scp = source.starts_with("git@") && source.contains(':');
    source.starts_with("https://") || source.starts_with("ssh://") || scp
}

/// A clone that runs nothing of the repository: no hooks, submodules or links,
/// and no protocol that starts a program.
fn clone(address: &str, to: &Path) -> Result<(), InstallError> {
    let mut command = Command::new("git");
    if std::env::var_os("GIT_SSH_COMMAND").is_none() {
        command.env("GIT_SSH_COMMAND", "ssh -oBatchMode=yes");
    }
    let mut child = command
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.symlinks=false",
            "-c",
            "protocol.allow=never",
            "-c",
            "filter.lfs.process=",
            "-c",
            "filter.lfs.smudge=",
            "-c",
            "filter.lfs.required=false",
            "-c",
            "protocol.https.allow=always",
            "-c",
            "protocol.ssh.allow=always",
            "clone",
            "--quiet",
            "--depth=1",
            "--no-recurse-submodules",
            "--template=",
            "--",
            address,
        ])
        .arg(to)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LFS_SKIP_SMUDGE", "1")
        .stdin(Stdio::null())
        // What the server says does not reach the terminal.
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return status.success().then_some(()).ok_or(InstallError::Git);
        }
        let too_big = size(to) > 4 * BYTES;
        if too_big || started.elapsed() > CLONE {
            let _ = child.kill();
            let _ = child.wait();
            return Err(if too_big {
                InstallError::TooLarge
            } else {
                InstallError::Git
            });
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn size(folder: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(folder) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| match entry.metadata() {
            Ok(meta) if meta.is_dir() => size(&entry.path()),
            Ok(meta) => meta.len(),
            Err(_) => 0,
        })
        .sum()
}

/// The files below `dir`, by their names with `/`. A name that cannot be
/// written that way as it is (not Unicode, or with a `\`) goes to `bad`.
fn list(
    root: &Path,
    dir: &Path,
    found: &mut Vec<String>,
    bad: &mut Option<String>,
) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            list(root, &path, found, bad)?;
        } else if let Ok(relative) = path.strip_prefix(root) {
            let parts: Option<Vec<&str>> = relative
                .components()
                .map(|part| part.as_os_str().to_str().filter(|p| !p.contains('\\')))
                .collect();
            match parts {
                Some(parts) => found.push(parts.join("/")),
                None => *bad = Some(relative.to_string_lossy().into_owned()),
            }
        }
    }
    found.sort();
    Ok(())
}

/// A name that would not be read, or written, as it is.
fn is_deceptive(file: &str) -> bool {
    visible(file) != file
        || file
            .split('/')
            .any(|part| part.contains(':') || part.ends_with('.') || part.ends_with(' '))
}

fn is_script(dir: &Path, file: &str) -> bool {
    let path = Path::new(file);
    let in_scripts = path
        .parent()
        .is_some_and(|p| p.iter().any(|part| part.eq_ignore_ascii_case("scripts")));
    let named = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| SCRIPTS.contains(&e.to_ascii_lowercase().as_str()));
    let mut start = [0; 4];
    let read = fs::File::open(dir.join(file)).and_then(|mut f| f.read(&mut start));
    // A shebang or the first bytes of an executable (ELF, Mach-O, Windows).
    let program = read.is_ok()
        && (start.starts_with(b"#!")
            || start.starts_with(b"MZ")
            || start == *b"\x7fELF"
            || start == [0xcf, 0xfa, 0xed, 0xfe]
            || start == [0xca, 0xfe, 0xba, 0xbe]);
    in_scripts || named || program
}

/// The folders with a `SKILL.md`, a few levels down.
fn find(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) -> io::Result<()> {
    if dir.join("SKILL.md").is_file() {
        found.push(dir.to_owned());
        return Ok(());
    }
    if depth == 0 {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            find(&path, depth - 1, found)?;
        }
    }
    found.sort();
    Ok(())
}

/// Brings `source` in and describes its skills. Nothing is installed yet.
pub fn stage(source: &str, home: &Path) -> Result<Staged, InstallError> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let folder = home
        .join("tmp")
        .join(format!("skill-{}-{nanos:x}", std::process::id()));
    fs::create_dir_all(&folder)?;
    let mut staged = Staged {
        folder: folder.clone(),
        skills: Vec::new(),
        problems: Vec::new(),
    };
    let mut room = Room {
        entries: ENTRIES,
        bytes: BYTES,
    };
    let raw = folder.join("raw");
    fs::create_dir(&raw)?;
    let path = Path::new(source);
    if is_git_address(source) {
        let cloned = folder.join("clone");
        clone(source, &cloned)?;
        copy(&cloned, &raw, &mut room)?;
    } else if source.starts_with('-') || source.contains("://") || source.contains("::") {
        return Err(InstallError::Source(source.to_owned()));
    } else if path.is_dir() {
        copy(path, &raw, &mut room)?;
    } else if path.is_file()
        && path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
    {
        unzip(path, &raw, &mut room)?;
    } else {
        return Err(InstallError::Source(source.to_owned()));
    }
    let mut dirs = Vec::new();
    find(&raw, 3, &mut dirs)?;
    for dir in dirs {
        let (name, description, allowed_tools) = match header(&dir) {
            Ok(header) => header,
            Err(problem) => {
                staged.problems.push(problem);
                continue;
            }
        };
        if staged.skills.iter().any(|s| s.name == name) {
            staged
                .problems
                .push(format!("two skills are named `{name}`"));
            continue;
        }
        let mut files = Vec::new();
        let mut bad = None;
        list(&dir, &dir, &mut files, &mut bad)?;
        if let Some(bad) = bad.or_else(|| files.iter().find(|f| is_deceptive(f)).cloned()) {
            staged.problems.push(format!(
                "`{name}` has a file whose name hides something: {}",
                visible(&bad)
            ));
            continue;
        }
        let mut hashed = Digests::new();
        digests(&dir, &dir, &mut hashed)?;
        staged.skills.push(Review {
            digests: hashed,
            name,
            description,
            scripts: files
                .iter()
                .filter(|f| is_script(&dir, f))
                .cloned()
                .collect(),
            files,
            allowed_tools,
            folder: dir.clone(),
            dir,
        });
    }
    if staged.skills.is_empty() {
        let why: String = staged.problems.iter().map(|p| format!("; {p}")).collect();
        return Err(InstallError::Nothing(why));
    }
    Ok(staged)
}

impl Staged {
    pub fn skills(&self) -> &[Review] {
        &self.skills
    }

    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    /// Moves what was reviewed into the user's skills. Returns the names.
    pub fn install(self, home: &Path) -> Result<Vec<String>, InstallError> {
        let skills = home.join("skills");
        fs::create_dir_all(&skills)?;
        // All or none: an existing one stops it before anything moves.
        if let Some(taken) = self
            .skills
            .iter()
            .find(|s| skills.join(&s.name).symlink_metadata().is_ok())
        {
            return Err(InstallError::Installed(taken.name.clone()));
        }
        for (done, skill) in self.skills.iter().enumerate() {
            if let Err(error) = fs::rename(&skill.dir, skills.join(&skill.name)) {
                // All or none.
                for moved in &self.skills[..done] {
                    let _ = fs::remove_dir_all(skills.join(&moved.name));
                }
                return Err(error.into());
            }
        }
        // Checked where they ended up: what is there is what was shown.
        let same = |skill: &Review| {
            let dir = skills.join(&skill.name);
            let mut now = Digests::new();
            digests(&dir, &dir, &mut now).is_ok() && now == skill.digests
        };
        if !self.skills.iter().all(same) {
            for moved in &self.skills {
                let _ = fs::remove_dir_all(skills.join(&moved.name));
            }
            return Err(InstallError::Changed);
        }
        Ok(self.skills.iter().map(|s| s.name.clone()).collect())
    }
}

fn installed(home: &Path, name: &str) -> Result<PathBuf, InstallError> {
    if !valid_name(name) {
        return Err(InstallError::Name(name.to_owned()));
    }
    Ok(home.join("skills").join(name))
}

/// Removes an installed skill. A linked one loses the link, not what it points to.
pub fn remove(home: &Path, name: &str) -> Result<(), InstallError> {
    let dir = installed(home, name)?;
    let kind = dir
        .symlink_metadata()
        .map_err(|_| InstallError::Unknown(name.to_owned()))?;
    if kind.is_dir() {
        fs::remove_dir_all(dir)?;
    } else {
        // On Windows a linked folder is removed as a folder.
        fs::remove_file(&dir).or_else(|_| fs::remove_dir(&dir))?;
    }
    Ok(())
}

/// A skeleton to write a new skill on. Returns its `SKILL.md`.
pub fn create(home: &Path, name: &str) -> Result<PathBuf, InstallError> {
    let dir = installed(home, name)?;
    fs::create_dir_all(home.join("skills"))?;
    fs::create_dir(&dir).map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => InstallError::Installed(name.to_owned()),
        _ => error.into(),
    })?;
    let file = dir.join("SKILL.md");
    fs::write(
        &file,
        format!(
            "---\nname: {name}\ndescription: Say here what this skill does and when to use it.\n---\n\n# {name}\n\nWrite the steps here.\n"
        ),
    )?;
    Ok(file)
}
