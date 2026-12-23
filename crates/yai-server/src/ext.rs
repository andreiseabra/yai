//! Skills, agents, MCP servers and hooks: what the CLI does with them, over
//! HTTP. Nothing of what is listed or installed is run here.

use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde::Serialize;
use yai_core::audit::printable;
use yai_core::extensions::{self, Listed};
use yai_core::mask;
use yai_ext::agents::{self, Agents};
use yai_ext::install::{self, InstallError, Review, Staged};
use yai_ext::skills::{self, Skills};
use yai_mcp::ServerConfig;
use yai_protocol::*;

use crate::routes::{Body, Shared, refuse, unknown_workspace};

/// Most of one file, and of all of one skill, shown in a review.
const FILE: u64 = 200_000;
const TOTAL: u64 = 2_000_000;

/// One review at a time: a new one drops what the last put aside.
#[derive(Default)]
pub(crate) struct Staging {
    last: u32,
    waiting: Option<Waiting>,
}

struct Waiting {
    id: u32,
    staged: Staged,
    /// Some file of it was not shown.
    unseen: bool,
}

pub(crate) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/ext", post(overview))
        .route("/api/ext/skills/stage", post(stage))
        .route("/api/ext/skills/install", post(install_staged))
        .route("/api/ext/skills/discard", post(discard))
        .route("/api/ext/skills/remove", post(remove_skill))
        .route("/api/ext/mcp/remove", post(remove_server))
        .route("/api/ext/accept", post(accept))
}

type Refusal = (StatusCode, &'static str, String);

fn failed(what: impl std::fmt::Display) -> Refusal {
    let status = StatusCode::UNPROCESSABLE_ENTITY;
    (status, "failed", what.to_string())
}

fn refused(error: InstallError) -> Refusal {
    let (status, code) = match &error {
        InstallError::Installed(_) => (StatusCode::CONFLICT, "installed"),
        InstallError::Changed => (StatusCode::CONFLICT, "changed"),
        InstallError::Nothing(_) => (StatusCode::UNPROCESSABLE_ENTITY, "no_skill"),
        InstallError::TooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "too_large"),
        InstallError::Unknown(_) => (StatusCode::NOT_FOUND, "unknown_skill"),
        _ => (StatusCode::UNPROCESSABLE_ENTITY, "failed"),
    };
    (status, code, error.to_string())
}

/// Disks may be slow: all of it runs off the async threads.
async fn blocking<T: Serialize + Send + 'static>(
    app: Shared,
    work: impl FnOnce(&Shared) -> Result<T, Refusal> + Send + 'static,
) -> Response {
    let shared = app.clone();
    match tokio::task::spawn_blocking(move || work(&shared)).await {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err((status, code, message))) => refuse(status, code, app.redact(&printable(&message))),
        Err(error) => {
            tracing::error!(%error, "request about extensions failed");
            refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "the server failed; see its log",
            )
        }
    }
}

fn origin(of_project: bool, builtin: bool) -> ExtOrigin {
    match (builtin, of_project) {
        (true, _) => ExtOrigin::Builtin,
        (false, true) => ExtOrigin::Project,
        (false, false) => ExtOrigin::User,
    }
}

/// What may hold a key is masked here, before anything is sent.
fn server_info(listed: Listed<(String, ServerConfig)>, shadowed: bool) -> McpInfo {
    let (name, server) = listed.item;
    McpInfo {
        name,
        origin: origin(listed.of_project, false),
        command: server.command.as_deref().map(mask::command),
        args: mask::args(&server.args),
        url: server.url.as_deref().map(mask::url),
        env: server.env.into_keys().collect(),
        headers: server.headers.into_keys().collect(),
        status: match (shadowed, listed.waiting) {
            (true, _) => ExtStatus::Shadowed,
            (false, true) => ExtStatus::Waiting,
            (false, false) => ExtStatus::Active,
        },
        accept: listed.id.filter(|_| !shadowed),
    }
}

fn everything(home: &Path, folder: Option<&Path>) -> ExtOverview {
    // Without a folder, only the user's: Yai's own folder is no project.
    let root = folder.unwrap_or(home);
    let skill_folders = |all: Vec<(PathBuf, Option<PathBuf>)>| {
        let project = |(_, inside): &(PathBuf, Option<PathBuf>)| inside.is_some();
        all.into_iter()
            .filter(|entry| folder.is_some() || !project(entry))
            .collect::<Vec<_>>()
    };
    let skills = Skills::discover(&skill_folders(skills::folders(home, root))).with_builtins();
    let agents = Agents::discover(&skill_folders(agents::folders(home, root))).with_builtins();
    let configured = extensions::configured(home, folder);
    let mine: Vec<String> = configured
        .servers
        .iter()
        .filter(|server| !server.of_project)
        .map(|server| server.item.0.clone())
        .collect();
    let problems = skills.problems().iter();
    let problems = problems.chain(agents.problems()).cloned();
    ExtOverview {
        problems: problems.chain(configured.problems).collect(),
        skills: skills
            .iter()
            .map(|skill| SkillInfo {
                name: skill.name.clone(),
                description: skill.description.clone(),
                origin: origin(skill.of_project, skill.is_builtin()),
            })
            .collect(),
        agents: agents
            .iter()
            .map(|agent| AgentInfo {
                name: agent.name.clone(),
                description: agent.description.clone(),
                origin: origin(agent.of_project, agent.is_builtin()),
                tools: agent.tools.clone(),
                instructions: agent.prompt.clone(),
            })
            .collect(),
        hooks: configured
            .hooks
            .into_iter()
            .map(|listed| HookInfo {
                origin: origin(listed.of_project, false),
                event: listed.item.0.name().to_owned(),
                tools: listed.item.1.tools,
                command: mask::command(&listed.item.1.command),
                status: match listed.waiting {
                    true => ExtStatus::Waiting,
                    false => ExtStatus::Active,
                },
                accept: listed.id,
            })
            .collect(),
        mcp: configured
            .servers
            .into_iter()
            .map(|server| {
                let shadowed = server.of_project && mine.contains(&server.item.0);
                server_info(server, shadowed)
            })
            .collect(),
    }
}

async fn overview(State(app): State<Shared>, Body(body): Body<ExtRequest>) -> Response {
    let folder = match body.workspace {
        None => None,
        Some(workspace) => match app.folder(workspace) {
            Some(folder) => Some(folder.root().to_owned()),
            None => return unknown_workspace(),
        },
    };
    blocking(app, move |app| Ok(everything(&app.home, folder.as_deref()))).await
}

/// Everything a skill brings, the instructions and the programs first so that
/// they are the ones shown when not all fits.
fn review(skill: &Review, left: &mut u64) -> Result<SkillReview, InstallError> {
    let mut names: Vec<&String> = skill.files.iter().collect();
    names.sort_by_key(|name| (*name != "SKILL.md", !skill.scripts.contains(name)));
    let mut files = Vec::new();
    for name in names {
        let size = skill.folder.join(name).symlink_metadata()?.len();
        let content = match size <= FILE.min(*left) {
            true => String::from_utf8(skill.read(name)?)
                .ok()
                .filter(|text| !text.contains('\0')),
            false => None,
        };
        *left -= content.as_ref().map_or(0, |text| text.len() as u64);
        files.push(SkillFile {
            path: name.clone(),
            size,
            script: skill.scripts.contains(name),
            content,
        });
    }
    Ok(SkillReview {
        name: skill.name.clone(),
        description: skill.description.clone(),
        allowed_tools: skill.allowed_tools.clone(),
        files,
        replaces_builtin: skills::is_builtin_name(&skill.name),
    })
}

fn staging(app: &Shared) -> std::sync::MutexGuard<'_, Staging> {
    app.staged.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn stage(State(app): State<Shared>, Body(body): Body<SkillStageRequest>) -> Response {
    blocking(app, move |app| {
        // A git address is never absolute: nothing is fetched from here.
        if !Path::new(&body.path).is_absolute() {
            return Err(failed("choose a folder or a .zip of this computer"));
        }
        staging(app).waiting = None;
        let staged = install::stage(&body.path, &app.home).map_err(refused)?;
        let skills = staged
            .skills()
            .iter()
            .map(|skill| review(skill, &mut { TOTAL }))
            .collect::<Result<Vec<_>, _>>()
            .map_err(refused)?;
        // The instructions and the programs are never installed unread.
        let hidden = |file: &&SkillFile| file.content.is_none();
        let needed = skills
            .iter()
            .flat_map(|skill| &skill.files)
            .filter(hidden)
            .find(|file| file.script || file.path == "SKILL.md");
        if let Some(file) = needed {
            return Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                "unreadable",
                format!(
                    "`{}` cannot be shown (not text, or too large); nothing was installed",
                    file.path
                ),
            ));
        }
        let unseen = skills.iter().flat_map(|s| &s.files).any(|f| hidden(&f));
        let problems = staged.problems().to_vec();
        let mut waiting = staging(app);
        waiting.last += 1;
        let stage = waiting.last;
        waiting.waiting = Some(Waiting {
            id: stage,
            staged,
            unseen,
        });
        Ok(SkillStaged {
            stage,
            skills,
            problems,
        })
    })
    .await
}

/// Takes the review asked for, if it is still the one waiting.
fn take(app: &Shared, stage: u32) -> Option<Staged> {
    let mut staging = staging(app);
    let same = staging.waiting.as_ref().is_some_and(|w| w.id == stage);
    same.then(|| staging.waiting.take())
        .flatten()
        .map(|waiting| waiting.staged)
}

async fn install_staged(State(app): State<Shared>, Body(body): Body<SkillInstall>) -> Response {
    blocking(app, move |app| {
        let asks = staging(app)
            .waiting
            .as_ref()
            .is_some_and(|w| w.id == body.stage && w.unseen && !body.unseen);
        if asks {
            return Err((
                StatusCode::CONFLICT,
                "unseen",
                "some files were not shown; say yes to them too".to_owned(),
            ));
        }
        let staged = take(app, body.stage).ok_or((
            StatusCode::NOT_FOUND,
            "expired",
            "review the skill again".to_owned(),
        ))?;
        let names = staged.install(&app.home).map_err(refused)?;
        Ok(SkillInstalled { names })
    })
    .await
}

async fn discard(State(app): State<Shared>, Body(body): Body<SkillStageRef>) -> Response {
    blocking(app, move |app| {
        drop(take(app, body.stage));
        Ok(ExtDone {})
    })
    .await
}

async fn remove_skill(State(app): State<Shared>, Body(body): Body<ExtName>) -> Response {
    blocking(app, move |app| {
        install::remove(&app.home, &body.name).map_err(refused)?;
        Ok(ExtDone {})
    })
    .await
}

/// The user's own only: the folder's files are not edited from here.
async fn remove_server(State(app): State<Shared>, Body(body): Body<ExtName>) -> Response {
    blocking(app, move |app| {
        match yai_mcp::remove(&app.home.join("mcp.json"), &body.name) {
            Ok(true) => Ok(ExtDone {}),
            Ok(false) => Err((
                StatusCode::NOT_FOUND,
                "unknown_server",
                "there is no such server".to_owned(),
            )),
            Err(error) => Err(failed(error)),
        }
    })
    .await
}

async fn accept(State(app): State<Shared>, Body(body): Body<ExtAccept>) -> Response {
    let Some(folder) = app.folder(body.workspace) else {
        return unknown_workspace();
    };
    blocking(app, move |app| {
        match extensions::accept(&app.home, folder.root(), &body.id) {
            Ok(true) => Ok(ExtDone {}),
            Ok(false) => Err((
                StatusCode::CONFLICT,
                "changed",
                "it is not what was shown; look again".to_owned(),
            )),
            Err(error) => Err(failed(error)),
        }
    })
    .await
}
