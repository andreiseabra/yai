//! Starts the runtime: hardware, profile, model and `llama-server`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures_util::StreamExt;
use tokio::sync::watch;
use yai_inference::{
    BackendCaps, ChatChunk, ChatRequest, ChatStream, InferenceBackend, InferenceError,
    LlamaServerBackend,
};
use yai_runtime::hardware;
use yai_runtime::llama::{self, LlamaServer};
use yai_runtime::profiles::Catalog;
use yai_runtime::store::ModelStore;
use yai_runtime::tuning;
pub use yai_runtime::tuning::Tuning;

use crate::{Core, CoreError, Switch, Task};

pub struct LocalOptions {
    /// Yai's folder, normally `~/.yai`.
    pub home: PathBuf,
    /// A specific installed model; otherwise the machine's profile decides.
    pub model: Option<String>,
    /// Command that keeps the server from outliving the program (`sidecar::guard`).
    pub guard: Vec<OsString>,
    /// Tries these values; otherwise what `yai models bench` saved.
    pub tuning: Option<Tuning>,
}

#[derive(Clone)]
pub struct LocalModel {
    pub id: String,
    pub context: u32,
    pub(crate) suggestions: bool,
    pub(crate) repo_map_tokens: usize,
    pub(crate) compact_at: u32,
    server: Arc<dyn ModelServer>,
}

/// The process behind a model.
pub trait ModelServer: Send + Sync {
    /// `None` while it restarts, and once it was stopped.
    fn url(&self) -> Option<String>;
    /// Ends the process and returns when it is gone.
    fn stop(&self);
}

struct Sidecar(Mutex<Option<LlamaServer>>);

impl ModelServer for Sidecar {
    fn url(&self) -> Option<String> {
        let server = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        server.as_ref().and_then(|server| server.process.url())
    }

    fn stop(&self) {
        let server = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        // Outside the lock: ending the process may take seconds.
        drop(server);
    }
}

impl LocalModel {
    /// Address of the running server, `None` while it restarts.
    pub fn url(&self) -> Option<String> {
        self.server.url()
    }

    /// A model served by something else than a `llama-server` of ours.
    pub fn served_by(id: impl Into<String>, context: u32, server: Arc<dyn ModelServer>) -> Self {
        Self {
            id: id.into(),
            context,
            suggestions: false,
            repo_map_tokens: 0,
            compact_at: 0,
            server,
        }
    }
}

/// A model ready to answer.
pub struct Loaded {
    pub model: LocalModel,
    pub backend: Arc<dyn InferenceBackend>,
}

/// What starts models, so that the one in use can be exchanged. Both block.
pub trait Loader: Send + Sync {
    /// The asked-for model; without one, the machine's.
    fn load(&self, model: Option<&str>) -> Result<Loaded, CoreError>;
    /// Times the model on this machine and keeps what is faster. No server may
    /// be running meanwhile: it needs the memory.
    fn calibrate(&self, model: &str) -> Result<Calibration, CoreError>;
}

struct LlamaLoader {
    home: PathBuf,
    guard: Vec<OsString>,
    tuning: Option<Tuning>,
}

impl Loader for LlamaLoader {
    fn load(&self, model: Option<&str>) -> Result<Loaded, CoreError> {
        let (model, backend) = load(LocalOptions {
            home: self.home.clone(),
            model: model.map(str::to_owned),
            guard: self.guard.clone(),
            tuning: self.tuning,
        })?;
        let backend: Arc<dyn InferenceBackend> = Arc::new(backend);
        Ok(Loaded { model, backend })
    }

    fn calibrate(&self, model: &str) -> Result<Calibration, CoreError> {
        calibrate(&self.home, Some(model), &self.guard, &mut |_, _| {})
    }
}

/// The asked-for model, or the profile's one, or whatever is installed.
pub fn pick_model<'a>(
    asked: Option<&str>,
    wanted: &str,
    installed: &'a [String],
) -> Option<&'a str> {
    let find = |id: &str| installed.iter().find(|other| *other == id);
    match asked {
        Some(id) => find(id),
        None => find(wanted).or_else(|| installed.first()),
    }
    .map(String::as_str)
}

type Outcome = Option<Result<Arc<dyn InferenceBackend>, String>>;

/// The server once it is up; until then, requests wait for it.
pub(crate) struct Deferred(Mutex<watch::Receiver<Outcome>>);

impl Deferred {
    fn current(&self) -> watch::Receiver<Outcome> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// From now on, requests wait for what the sender says.
    fn replace(&self) -> watch::Sender<Outcome> {
        let (sender, receiver) = watch::channel(None);
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = receiver;
        sender
    }

    async fn ready(&self) -> Result<Arc<dyn InferenceBackend>, InferenceError> {
        let mut receiver = self.current();
        let found = receiver
            .wait_for(Option::is_some)
            .await
            .map_err(|_| InferenceError::Unavailable)?;
        match found.as_ref() {
            Some(Ok(backend)) => Ok(backend.clone()),
            Some(Err(message)) => Err(InferenceError::Server(message.clone())),
            None => Err(InferenceError::Unavailable),
        }
    }
}

#[async_trait]
impl InferenceBackend for Deferred {
    async fn chat(&self, request: ChatRequest) -> Result<ChatStream, InferenceError> {
        self.ready().await?.chat(request).await
    }

    async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, InferenceError> {
        self.ready().await?.embed(inputs).await
    }

    async fn ready(&self) -> Result<(), InferenceError> {
        Deferred::ready(self).await.map(|_| ())
    }

    async fn save_cache(&self, name: &str) -> Result<(), InferenceError> {
        // Still loading: there is nothing to save, and leaving must not wait.
        let backend = match self.current().borrow().as_ref() {
            Some(Ok(backend)) => backend.clone(),
            _ => return Ok(()),
        };
        backend.save_cache(name).await
    }

    async fn restore_cache(&self, name: &str) -> Result<(), InferenceError> {
        self.ready().await?.restore_cache(name).await
    }

    async fn tokenize(&self, text: &str) -> Result<Vec<u32>, InferenceError> {
        self.ready().await?.tokenize(text).await
    }

    fn capabilities(&self) -> BackendCaps {
        match self.current().borrow().as_ref() {
            Some(Ok(backend)) => backend.capabilities(),
            // Unknown until it is up.
            _ => BackendCaps {
                context: None,
                vision: false,
                native_tools: false,
                grammar: false,
            },
        }
    }
}

/// Picks the model for this machine and starts its server. Blocks.
fn load(options: LocalOptions) -> Result<(LocalModel, LlamaServerBackend), CoreError> {
    let hardware = hardware::detect().map_err(|e| CoreError::Hardware(e.to_string()))?;
    let catalog = Catalog::builtin()?;
    let selected = catalog.select(&hardware).profile;
    let profile = &selected.llm;
    let store = ModelStore::open(&options.home)?;
    let installed: Vec<String> = store.list()?.into_iter().map(|r| r.id).collect();
    let id = pick_model(options.model.as_deref(), &profile.model, &installed)
        .ok_or_else(|| CoreError::NoModel {
            suggested: options.model.clone().unwrap_or(profile.model.clone()),
        })?
        .to_owned();
    // An imported model has no parameters of its own: use the machine's profile.
    let llm = catalog.download(&id).map_or(profile, |(_, llm)| llm);
    let binary = llama::locate(&options.home, &hardware).ok_or(CoreError::NoServer)?;
    let mut args = llama::server_args(&store.gguf(&id)?, llm);
    let tuning = options
        .tuning
        .unwrap_or_else(|| tuning::load(&options.home, &id));
    args.extend(tuning.args());
    let slots = slot_folder(&options.home, selected.prompt_cache_mb);
    if let Some(folder) = &slots {
        args.extend(llama::slot_args(folder));
    }
    let started = llama::start(binary, args, &options.home, options.guard)?;
    let api_key = started.api_key.clone();
    let server = Arc::new(Sidecar(Mutex::new(Some(started))));
    let running = server.clone();
    let mut backend = LlamaServerBackend::new(move || running.url(), &api_key, llm.ctx);
    if let Some(folder) = slots {
        let limit = selected.prompt_cache_mb.saturating_mul(1024 * 1024);
        backend = backend.with_slots(folder, limit, &id);
    }
    let model = LocalModel {
        id,
        context: llm.ctx,
        suggestions: selected.suggestions,
        compact_at: std::env::var("YAI_COMPACT_AT")
            .ok()
            .and_then(|tokens| tokens.parse().ok())
            .unwrap_or_else(|| (f64::from(llm.ctx) * selected.compact_at.clamp(0.0, 1.0)) as u32),
        repo_map_tokens: match std::env::var("YAI_REPO_MAP").as_deref() {
            Ok("0") => 0,
            _ => selected.repo_map_tokens,
        },
        server,
    };
    Ok((model, backend))
}

/// Where the server saves prompt caches. They hold the conversations, so only
/// their owner reads them. `None` turns them off, also when it cannot be made.
fn slot_folder(home: &Path, limit_mb: u64) -> Option<PathBuf> {
    if limit_mb == 0 {
        return None;
    }
    let folder = home.join("slots");
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&folder).ok()?;
    // The server writes the files with its own mask: the folder is what guards them.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).ok()?;
    }
    Some(folder)
}

/// What is worth timing for this model on this machine, the server's own
/// choices first.
pub fn calibration_candidates(model: &str) -> Result<Vec<Tuning>, CoreError> {
    let hardware = hardware::detect().map_err(|e| CoreError::Hardware(e.to_string()))?;
    let catalog = Catalog::builtin()?;
    // Experts move between memory and a separate card; shared memory has no two.
    let moe = catalog
        .download(model)
        .is_some_and(|(_, llm)| llm.n_cpu_moe.is_some());
    let card = !hardware.unified_memory && hardware.gpus.iter().any(|g| g.vram_bytes.is_some());
    Ok(tuning::candidates(hardware.physical_cores, moe && card))
}

/// Keeps what calibration chose for the next starts.
pub fn save_tuning(home: &Path, model: &str, chosen: Tuning) -> std::io::Result<()> {
    tuning::save(home, model, chosen)
}

/// The fastest of the measured; `None` when nothing was.
pub fn fastest(measured: &[(Tuning, f64)]) -> Option<Tuning> {
    tuning::best(measured)
}

/// Whether there is something to load, without looking at the hardware.
pub fn has_model(home: &Path, asked: Option<&str>) -> bool {
    ModelStore::open(home)
        .and_then(|store| store.list())
        .is_ok_and(|all| {
            all.iter()
                .any(|record| asked.is_none_or(|id| record.id == id))
        })
}

impl Core {
    /// Starts the local model. Blocks while it loads: call it outside async code.
    pub fn local(options: LocalOptions) -> Result<Self, CoreError> {
        let (model, backend) = load(options)?;
        let core = Self::build(Arc::new(backend));
        core.set_model(model);
        Ok(core)
    }

    /// Returns at once and loads on a thread of its own: `model` and
    /// `load_error` say how it went, in the words of `describe`.
    pub fn local_in_background(options: LocalOptions, describe: fn(CoreError) -> String) -> Self {
        let loader = LlamaLoader {
            home: options.home,
            guard: options.guard,
            tuning: options.tuning,
        };
        let home = loader.home.clone();
        Self::switchable(Arc::new(loader), home, options.model, describe)
    }

    /// [`Self::local_in_background`] with whatever starts the models.
    pub fn switchable(
        loader: Arc<dyn Loader>,
        home: PathBuf,
        model: Option<String>,
        describe: fn(CoreError) -> String,
    ) -> Self {
        let (sender, receiver) = watch::channel(None);
        let deferred = Arc::new(Deferred(Mutex::new(receiver)));
        let mut core = Self::build(deferred.clone());
        if let Some(inner) = Arc::get_mut(&mut core.inner) {
            inner.home = Some(home);
            inner.switch = Some(Switch {
                loader,
                deferred,
                describe,
            });
        }
        core.runtime().busy = Some(Task::Loading);
        core.clone().run_loader(sender, move |switch| {
            Ok((switch.loader.load(model.as_deref())?, None))
        });
        core
    }

    /// Exchanges the model in use. Returns at once: the old server is stopped,
    /// the new one loads, and messages sent meanwhile wait for it. Refused
    /// while a turn runs. One that does not load gives the previous one back.
    pub fn switch_model(&self, id: &str) -> Result<(), CoreError> {
        let id = id.to_owned();
        let home = self.inner.home.clone();
        self.exchange(Task::Loading, move |switch, previous| {
            match switch.loader.load(Some(&id)) {
                Ok(loaded) => {
                    if let Some(home) = &home
                        && let Err(error) = crate::config::remember_model(home, &id)
                    {
                        tracing::warn!(%error, "could not remember the model");
                    }
                    Ok((loaded, None))
                }
                Err(error) => match previous.and_then(|old| switch.loader.load(Some(&old)).ok()) {
                    Some(old) => Ok((old, Some(error))),
                    None => Err(error),
                },
            }
        })
    }

    /// Calibrates `id` with no other server running, then loads again the model
    /// that was in use, or `id` when none was.
    pub fn calibrate_model(&self, id: &str) -> Result<(), CoreError> {
        let id = id.to_owned();
        let core = self.clone();
        self.exchange(Task::Calibrating, move |switch, previous| {
            let measured = switch.loader.calibrate(&id);
            core.runtime().calibration =
                Some(measured.map_err(|error| (id.clone(), (switch.describe)(error))));
            core.runtime().busy = Some(Task::Loading);
            let loaded = switch
                .loader
                .load(Some(previous.as_deref().unwrap_or(&id)))?;
            Ok((loaded, None))
        })
    }

    /// What is being done to the model, if anything.
    pub fn model_task(&self) -> Option<Task> {
        self.runtime().busy
    }

    /// How the last calibration asked of this core went: what it measured, or
    /// the model and why not.
    pub fn last_calibration(&self) -> Option<Result<Calibration, (String, String)>> {
        self.runtime().calibration.clone()
    }

    fn exchange(
        &self,
        task: Task,
        work: impl FnOnce(&Switch, Option<String>) -> Loading + Send + 'static,
    ) -> Result<(), CoreError> {
        let Some(switch) = &self.inner.switch else {
            return Err(CoreError::NotSwitchable);
        };
        // Held until requests wait for the new model: no turn starts in between.
        let sessions = self.inner.sessions();
        if sessions.open.values().any(|session| session.turn.is_some()) {
            return Err(CoreError::Busy);
        }
        let old = {
            let mut runtime = self.runtime();
            if runtime.busy.is_some() {
                return Err(CoreError::Busy);
            }
            runtime.busy = Some(task);
            runtime.error = None;
            runtime.model.take()
        };
        // Its cache means nothing to another model.
        *self
            .inner
            .slot
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        let sender = switch.deferred.replace();
        drop(sessions);
        // Taken with the model: nothing changes it in between.
        let previous = old.as_ref().map(|model| model.id.clone());
        self.clone().run_loader(sender, move |switch| {
            // Stopped before the next one starts: two would not fit in memory.
            if let Some(old) = old {
                old.server.stop();
            }
            work(switch, previous)
        });
        Ok(())
    }

    fn run_loader(
        self,
        sender: watch::Sender<Outcome>,
        work: impl FnOnce(&Switch) -> Loading + Send + 'static,
    ) {
        std::thread::spawn(move || {
            let Some(switch) = &self.inner.switch else {
                return;
            };
            // A panic must not leave the interface waiting for ever.
            let loaded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(switch)))
                .unwrap_or_else(|_| Err(CoreError::Hardware("loading the model failed".into())));
            let outcome = {
                let mut runtime = self.runtime();
                runtime.busy = None;
                match loaded {
                    Ok((Loaded { model, backend }, failed)) => {
                        runtime.error = failed.map(switch.describe);
                        runtime.model = Some(model);
                        Ok(backend)
                    }
                    Err(error) => {
                        let message = (switch.describe)(error);
                        runtime.error = Some(message.clone());
                        Err(message)
                    }
                }
            };
            sender.send_replace(Some(outcome));
        });
    }
}

/// The model that came up, and why the one asked for did not when it is another.
type Loading = Result<(Loaded, Option<CoreError>), CoreError>;

/// What times a model on this machine.
#[derive(Debug, Clone, PartialEq)]
pub struct Calibration {
    pub model: String,
    pub load_seconds: f64,
    pub prompt_tokens: u64,
    pub first_token_seconds: f64,
    pub output_tokens: u64,
    pub tokens_per_second: f64,
    /// Speed with the server's own choices.
    pub default_speed: f64,
    pub threads: Option<u32>,
    pub n_cpu_moe: Option<u32>,
}

/// Calibration stops trying further values past this.
const BUDGET: Duration = Duration::from_secs(100);

/// Starts the model with each candidate, keeps the fastest in
/// `calibration.json` and writes what it did to `bench.json`. Blocks: call it
/// outside async code. `progress` hears which of how many is starting.
pub fn calibrate(
    home: &Path,
    model: Option<&str>,
    guard: &[OsString],
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Calibration, CoreError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| CoreError::Turn(e.to_string()))?;
    let start = |tuning: Tuning| -> Result<Calibration, CoreError> {
        let loading = Instant::now();
        let core = Core::local(LocalOptions {
            home: home.to_owned(),
            model: model.map(str::to_owned),
            guard: guard.to_vec(),
            tuning: Some(tuning),
        })?;
        let load_seconds = loading.elapsed().as_secs_f64();
        let id = core.model().map(|m| m.id).unwrap_or_default();
        let measured = runtime.block_on(measure_within(&core, PER_CANDIDATE));
        if let Some(model) = core.model() {
            model.server.stop();
        }
        let (prompt_tokens, first_token_seconds, output_tokens, tokens_per_second) = measured?;
        Ok(Calibration {
            model: id,
            load_seconds,
            prompt_tokens,
            first_token_seconds,
            output_tokens,
            tokens_per_second,
            default_speed: tokens_per_second,
            threads: tuning.threads,
            n_cpu_moe: tuning.n_cpu_moe,
        })
    };
    let began = Instant::now();
    let mut runs = vec![(Tuning::default(), start(Tuning::default())?)];
    let id = runs[0].1.model.clone();
    let candidates = calibration_candidates(&id)?;
    let total = candidates.len();
    for (at, tuning) in candidates.into_iter().enumerate().skip(1) {
        if began.elapsed() > BUDGET {
            break;
        }
        progress(at + 1, total);
        // A value the machine cannot take is just not a candidate.
        if let Ok(run) = start(tuning) {
            runs.push((tuning, run));
        }
    }
    let speeds: Vec<(Tuning, f64)> = runs
        .iter()
        .map(|(tuning, run)| (*tuning, run.tokens_per_second))
        .collect();
    let chosen = fastest(&speeds).unwrap_or_default();
    save_tuning(home, &id, chosen)
        .map_err(|e| CoreError::Turn(format!("calibration.json: {e}")))?;
    let usual = speeds[0].1;
    let mut result = runs
        .into_iter()
        .find(|(tuning, _)| *tuning == chosen)
        .map(|(_, run)| run)
        .ok_or_else(|| CoreError::Turn("nothing was measured".into()))?;
    result.default_speed = usual;
    let saved = serde_json::json!({
        "model": result.model,
        "load_seconds": result.load_seconds,
        "prompt_tokens": result.prompt_tokens,
        "first_token_seconds": result.first_token_seconds,
        "output_tokens": result.output_tokens,
        "tokens_per_second": result.tokens_per_second,
        "threads": result.threads,
        "n_cpu_moe": result.n_cpu_moe,
    });
    std::fs::write(home.join("bench.json"), format!("{saved:#}\n"))
        .map_err(|e| CoreError::Turn(format!("bench.json: {e}")))?;
    Ok(result)
}

/// A candidate that has not finished answering by then has failed.
const PER_CANDIDATE: Duration = Duration::from_secs(120);

async fn measure_within(core: &Core, within: Duration) -> Result<(u64, f64, u64, f64), CoreError> {
    tokio::time::timeout(within, measure(core))
        .await
        .map_err(|_| CoreError::Turn("the model took too long to answer".into()))?
}

/// Tokens read, seconds to the first word, tokens written and their speed.
async fn measure(core: &Core) -> Result<(u64, f64, u64, f64), CoreError> {
    // Free prose: a predictable text would be guessed by speculative decoding
    // and look faster than real work.
    let prompt = "Write a long and varied story about a journey through unfamiliar places.";
    let asked = Instant::now();
    let mut stream = core.generate(prompt, 256).await?;
    let mut first = None;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| CoreError::Turn(e.to_string()))?;
        match chunk {
            ChatChunk::Done { usage, .. } => {
                let started =
                    first.ok_or_else(|| CoreError::Turn("the model wrote nothing".into()))?;
                let writing = Instant::now().duration_since(started).as_secs_f64();
                let speed = usage.output as f64 / writing.max(0.001);
                let waited = started.duration_since(asked).as_secs_f64();
                return Ok((usage.input, waited, usage.output, speed));
            }
            _ => {
                first.get_or_insert_with(Instant::now);
            }
        }
    }
    Err(CoreError::Turn("the answer ended early".into()))
}

#[cfg(test)]
mod loading_tests {
    use std::time::Duration;

    use yai_protocol::{Event, SessionOpts, UserInput};

    use super::*;
    use crate::{CoreClient, InProcess};

    #[tokio::test]
    async fn a_model_that_never_answers_fails_the_measurement() {
        // Kept, so the model never comes.
        let (_sender, receiver) = watch::channel(None);
        let core = Core::build(Arc::new(Deferred(Mutex::new(receiver))));
        let outcome = measure_within(&core, Duration::from_millis(50)).await;
        assert!(matches!(outcome, Err(CoreError::Turn(_))));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_message_sent_while_loading_can_be_cancelled() {
        // Kept, so the load never ends.
        let (_sender, receiver) = watch::channel(None);
        let client = InProcess(Core::build(Arc::new(Deferred(Mutex::new(receiver)))));
        let opts: SessionOpts =
            serde_json::from_value(serde_json::json!({"workspace": "", "mode": "manual",
                "language": "pt-BR", "on_question": "skip", "allow": [], "deny": []}))
            .expect("opts");
        let id = client.start_session(opts).await.expect("session");
        let mut events = client.events(id.clone());
        let input = UserInput { text: "oi".into() };
        client.send(id.clone(), input).await.expect("send");
        tokio::time::sleep(Duration::from_millis(100)).await;
        client.interrupt(id).await.expect("interrupt");
        let ended = async {
            while let Some(event) = events.next().await {
                if event == Event::Interrupted {
                    return true;
                }
            }
            false
        };
        let stopped = tokio::time::timeout(Duration::from_secs(5), ended).await;
        assert!(stopped.expect("in time"));
    }

    /// Loads only once told to, and then fails.
    struct Held(std::sync::Mutex<std::sync::mpsc::Receiver<()>>);

    impl Loader for Held {
        fn load(&self, _: Option<&str>) -> Result<Loaded, CoreError> {
            let _ = self.0.lock().expect("lock").recv();
            Err(CoreError::NoServer)
        }

        fn calibrate(&self, _: &str) -> Result<Calibration, CoreError> {
            Err(CoreError::NoServer)
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn files_wait_for_a_window_to_be_measured_against() {
        let (release, held) = std::sync::mpsc::channel();
        let loader = Arc::new(Held(std::sync::Mutex::new(held)));
        let home = std::env::temp_dir().join(format!("yai-held-{}", std::process::id()));
        let core = Core::switchable(loader, home, None, |error| error.to_string());
        let opts: SessionOpts =
            serde_json::from_value(serde_json::json!({"workspace": "", "mode": "manual",
                "language": "pt-BR", "on_question": "skip", "allow": [], "deny": []}))
            .expect("opts");
        let id = InProcess(core.clone())
            .start_session(opts)
            .await
            .expect("session");
        let file = crate::Attachment::Upload {
            name: "a".into(),
            body: "b".into(),
        };
        let input = UserInput { text: "oi".into() };
        let refused = core.send_attached(id, input, &[file]);
        assert!(matches!(refused, Err(CoreError::ModelLoading)));
        drop(release);
    }
}
