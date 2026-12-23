//! Bodies of the server's HTTP API (`docs/plano/07-api-remota.md` §3).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Answer, ApprovalId, Decision, PermissionMode, QuestionId, SessionId};

/// Where a skill, agent, server or hook comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ExtOrigin {
    Builtin,
    User,
    Project,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ExtStatus {
    Active,
    /// The folder's, not accepted yet: it does not run.
    Waiting,
    /// The user's one of the same name is used instead.
    Shadowed,
}

/// How the window is being used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ContextUse {
    pub system: u32,
    pub conversation: u32,
    pub tool_results: u32,
    /// Where compaction starts; 0 when it never does.
    pub limit: u32,
    pub window: u32,
}

impl ContextUse {
    pub fn total(&self) -> u32 {
        self.system + self.conversation + self.tool_results
    }
}

/// A message of the user that can be gone back to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PastTurn {
    /// As typed, without what was attached to it.
    pub text: String,
    /// Files changed since it was sent.
    pub files: Vec<String>,
}

macro_rules! bodies {
    ($($(#[$doc:meta])* $name:ident { $($(#[$field_doc:meta])* $field:ident: $type:ty),* $(,)? })*) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
        #[ts(export)]
        pub struct $name {
            $($(#[$field_doc])* pub $field: $type,)*
        }
    )*};
}

/// The line endings of a file; the text sent to a client always uses `\n`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LineEnding {
    Lf,
    Crlf,
    Cr,
    Mixed,
}

bodies! {
    /// A folder to edit files in, as an absolute path.
    FsOpenRequest { path: String }
    FsOpened {
        workspace: u32,
        /// The folder's own name.
        name: String,
    }
    /// `dir` is relative to the folder, with `/`; empty for the folder itself.
    FsListRequest { workspace: u32, dir: String }
    FsEntry { name: String, path: String, dir: bool }
    FsListing { entries: Vec<FsEntry>, truncated: bool }
    FsReadRequest { workspace: u32, path: String }
    FsFile {
        path: String,
        /// Without the byte order mark, with `\n` as the only line break.
        text: String,
        /// Changes with the bytes on disk; a write has to show it.
        version: String,
        line_ending: LineEnding,
        bom: bool,
    }
    /// The server keeps the file's byte order mark and line endings. Without a
    /// `version` the file is recreated: only when it is gone or is no longer
    /// text, with `line_ending` and `bom` as it had them.
    FsWriteRequest {
        workspace: u32,
        path: String,
        text: String,
        version: Option<String>,
        line_ending: LineEnding,
        bom: bool,
    }
    /// The folder is no longer needed.
    FsCloseRequest { workspace: u32 }
    FsClosed {}
    FsWritten { version: String }
    /// Plain text, ignoring case.
    FsSearchRequest { workspace: u32, query: String }
    FsMatch {
        path: String,
        line: u32,
        /// From 1, in UTF-16 units, as the editor counts.
        column: u32,
        text: String,
    }
    FsSearchResult { matches: Vec<FsMatch>, truncated: bool }
    /// Sent as text on a terminal's stream; what is typed goes as binary.
    TerminalResize { cols: u16, rows: u16 }
    /// The last thing a terminal's stream says, as text; output is binary.
    TerminalExit { code: u32 }
    /// The session that was started or resumed.
    SessionRef { id: SessionId }
    ApprovalResponse { request_id: ApprovalId, decision: Decision }
    QuestionResponse { question_id: QuestionId, answers: BTreeMap<String, Answer> }
    SetModeRequest { mode: PermissionMode }
    SuggestRequest { max_tokens: u32, forced: bool }
    SuggestResponse { suggestion: Option<String> }
    /// Estimated tokens before and after a compaction.
    CompactedSizes { before_tokens: u32, after_tokens: u32 }
    CompactResponse { sizes: Option<CompactedSizes> }
    FilesResponse { files: Vec<String> }
    ShellRequest { command: String }
    TextBody { text: String }
    RewindRequest { index: u32, restore: bool }
    /// The model the server runs.
    ModelStatus {
        id: String,
        /// The name shown to the user.
        name: String,
        context: u32,
        /// Whether its server is answering.
        ready: bool,
    }
    Health {
        version: String,
        model: Option<ModelStatus>,
        loading: bool,
        /// Why the model could not be loaded.
        error: Option<String>,
    }
    /// HMAC of the client's nonce: the server knows the token.
    HandshakeResponse { proof: String }
    /// The body of every refused request. `code` is stable, `message` is not.
    ApiError { code: String, message: String }
}

/// Which kind of work a model does (`17-modelos-em-camadas.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ModelTier {
    Fast,
    Standard,
    Deep,
}

/// Work that keeps the model away for a while.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ModelTask {
    Loading,
    Calibrating,
}

bodies! {
    /// A model of the catalogue or one imported.
    ModelInfo {
        /// The real identifier: what logs, configuration and the details show.
        id: String,
        /// The name users see.
        name: String,
        base_model: String,
        license: String,
        license_checked: String,
        repo: Option<String>,
        revision: Option<String>,
        files: Vec<String>,
        /// Absent for what cannot be downloaded.
        #[ts(type = "number | null")]
        download_bytes: Option<u64>,
        #[ts(type = "number | null")]
        disk_bytes: Option<u64>,
        installed: bool,
        memory_gb: Option<f64>,
        context: Option<u32>,
        /// What this machine uses it for.
        tiers: Vec<ModelTier>,
        /// The one this machine's profile picks.
        recommended: bool,
        /// Whether this machine has the memory its parameters ask for.
        fits: bool,
    }
    /// What was detected of this machine.
    MachineInfo {
        cpu: String,
        cores: u32,
        #[ts(type = "number")]
        ram_bytes: u64,
        gpus: Vec<String>,
        /// The GPU shares the RAM.
        unified_memory: bool,
    }
    /// The `llama-server` that runs the models.
    RuntimeInfo {
        installed: bool,
        /// The pinned release, and what downloading it takes; both absent when
        /// there is none for this platform.
        version: Option<String>,
        #[ts(type = "number | null")]
        download_bytes: Option<u64>,
    }
    /// The download asked of this server, running or ended.
    ModelDownload {
        id: String,
        #[ts(type = "number")]
        received: u64,
        #[ts(type = "number")]
        total: u64,
        running: bool,
        cancelled: bool,
        error: Option<String>,
    }
    /// How the last calibration went; the numbers are absent when it failed.
    ModelCalibration {
        id: String,
        load_seconds: Option<f64>,
        first_token_seconds: Option<f64>,
        tokens_per_second: Option<f64>,
        /// With the server's own choices.
        default_speed: Option<f64>,
        threads: Option<u32>,
        n_cpu_moe: Option<u32>,
        error: Option<String>,
    }
    ModelsOverview {
        /// The machine's hardware profile.
        profile: String,
        machine: MachineInfo,
        runtime: RuntimeInfo,
        models: Vec<ModelInfo>,
        /// The model in use, by id.
        current: Option<String>,
        task: Option<ModelTask>,
        download: Option<ModelDownload>,
        calibration: Option<ModelCalibration>,
        /// Why the last load gave up.
        error: Option<String>,
    }
    /// A model, by id alone: no client names a file or an address.
    ModelRef {
        id: String,
    }
    /// Which actions of the audit log to show.
    AuditQuery {
        session: Option<String>,
        tool: Option<String>,
        /// `ok`, `error` or `denied`.
        outcome: Option<String>,
        /// Only those of this folder open in the editor.
        workspace: Option<u32>,
        limit: u32,
    }
    AuditEntry {
        #[ts(type = "number")]
        id: i64,
        /// In this computer's time.
        at: String,
        session: String,
        workspace: String,
        mode: String,
        tool: String,
        subject: String,
        allowed: bool,
        rule: String,
        /// No mode releases it by itself, or it left the sandbox.
        flagged: bool,
        outcome: Option<String>,
        undoable: bool,
    }
    AuditUndo {
        #[ts(type = "number")]
        id: i64,
    }
    AuditRestored {
        files: Vec<String>,
    }
    /// Skills, agents, MCP servers and hooks: the user's, and those of a
    /// folder open in the editor.
    ExtRequest {
        workspace: Option<u32>,
    }
    SkillInfo {
        name: String,
        description: String,
        origin: ExtOrigin,
    }
    AgentInfo {
        name: String,
        description: String,
        origin: ExtOrigin,
        /// Absent: the read-only ones.
        tools: Option<Vec<String>>,
        instructions: String,
    }
    /// An MCP server as configured. Values of its environment and headers
    /// hold keys: only their names are here.
    McpInfo {
        name: String,
        origin: ExtOrigin,
        command: Option<String>,
        args: Vec<String>,
        /// Without user, query or fragment.
        url: Option<String>,
        env: Vec<String>,
        headers: Vec<String>,
        status: ExtStatus,
        /// What accepts it; absent when it cannot be accepted here, because
        /// not all of it can be shown.
        accept: Option<String>,
    }
    HookInfo {
        origin: ExtOrigin,
        event: String,
        /// The tools it applies to; absent: all.
        tools: Option<String>,
        command: String,
        status: ExtStatus,
        accept: Option<String>,
    }
    ExtOverview {
        skills: Vec<SkillInfo>,
        agents: Vec<AgentInfo>,
        mcp: Vec<McpInfo>,
        hooks: Vec<HookInfo>,
        problems: Vec<String>,
    }
    /// A folder or a `.zip` of this computer with skills to review.
    SkillStageRequest {
        path: String,
    }
    SkillFile {
        path: String,
        #[ts(type = "number")]
        size: u64,
        /// It is a program.
        script: bool,
        /// Absent when it is not text or too large to show.
        content: Option<String>,
    }
    SkillReview {
        name: String,
        description: String,
        /// What the skill says it would use; nothing is granted because of it.
        allowed_tools: Option<String>,
        files: Vec<SkillFile>,
        /// It would be used in place of one that comes inside Yai.
        replaces_builtin: bool,
    }
    /// Skills put aside, waiting for a yes.
    SkillStaged {
        stage: u32,
        skills: Vec<SkillReview>,
        problems: Vec<String>,
    }
    SkillStageRef {
        stage: u32,
    }
    /// The yes to a review; `unseen` says yes also to the files not shown.
    SkillInstall {
        stage: u32,
        unseen: bool,
    }
    SkillInstalled {
        names: Vec<String>,
    }
    ExtName {
        name: String,
    }
    /// Accepts one hook or server of the folder's, exactly as it was listed.
    ExtAccept {
        workspace: u32,
        id: String,
    }
    ExtDone {}
}

/// The new name of a saved session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct TitleRequest {
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct PinRequest {
    pub pinned: bool,
}

/// A folder saved sessions worked in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RecentWorkspace {
    pub id: String,
    pub name: String,
    pub path: String,
    /// It is the folder open in the app.
    pub current: bool,
}

/// Names a recent folder by its id: no client names a path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RecentRef {
    pub id: String,
}

/// A recent folder, open for the file routes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RecentOpened {
    pub workspace: u32,
    pub name: String,
    pub path: String,
}

/// A file the user attached: its name and its text. Between the app and its
/// server only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct AttachedText {
    pub name: String,
    pub body: String,
}

/// The body of a message: what was typed and what goes attached to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SendRequest {
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<AttachedText>>", optional)]
    pub attachments: Vec<AttachedText>,
    /// While a turn runs, keep the message for its next step instead of
    /// refusing it; the answer is then a [`SendReply`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub queue: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SendReply {
    pub queued: bool,
}

/// A picked file, held by the app until it is sent. Named by `id` alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AttachedFile {
    pub id: String,
    pub name: String,
    #[ts(type = "number")]
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum RejectReason {
    Binary,
    TooLarge,
    Unreadable,
    TooMany,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RejectedFile {
    pub name: String,
    pub reason: RejectReason,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AttachPicked {
    pub files: Vec<AttachedFile>,
    pub rejected: Vec<RejectedFile>,
}

/// What the activity panel asks about: a session, or else a folder open in
/// the editor.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ActivityRequest {
    pub session: Option<String>,
    pub workspace: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ActivityFolder {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ConnectorState {
    Connected,
    /// Configured; no connection was tried yet.
    Configured,
    /// The folder's, not accepted by the user: it does not run.
    Waiting,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Connector {
    pub name: String,
    pub state: ConnectorState,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionActivity {
    pub folder: Option<ActivityFolder>,
    pub branch: Option<String>,
    /// Instruction files that are in the session's prompt.
    pub instructions: Vec<String>,
    /// Memory files that are in the session's prompt.
    pub memory: Vec<String>,
    pub connectors: Vec<Connector>,
    /// Files the session's tools wrote, the latest first.
    pub outputs: Vec<String>,
}
