//! Starts the runtime: hardware, profile, model and `llama-server`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::watch;
use yai_inference::{
    BackendCaps, ChatRequest, ChatStream, InferenceBackend, InferenceError, LlamaServerBackend,
};
use yai_runtime::hardware;
use yai_runtime::llama::{self, LlamaServer};
use yai_runtime::profiles::Catalog;
use yai_runtime::store::ModelStore;

use crate::{Core, CoreError};

pub struct LocalOptions {
    /// Yai's folder, normally `~/.yai`.
    pub home: PathBuf,
    /// A specific installed model; otherwise the machine's profile decides.
    pub model: Option<String>,
    /// Command that keeps the server from outliving the program (`sidecar::guard`).
    pub guard: Vec<OsString>,
}

#[derive(Clone)]
pub struct LocalModel {
    pub id: String,
    pub context: u32,
    pub(crate) suggestions: bool,
    server: Arc<LlamaServer>,
}

impl LocalModel {
    /// Address of the running server, `None` while it restarts.
    pub fn url(&self) -> Option<String> {
        self.server.process.url()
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

/// The server once it is up; until then, requests wait for it.
struct Deferred(watch::Receiver<Option<Result<Arc<LlamaServerBackend>, String>>>);

impl Deferred {
    async fn ready(&self) -> Result<Arc<LlamaServerBackend>, InferenceError> {
        let mut receiver = self.0.clone();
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

    async fn tokenize(&self, text: &str) -> Result<Vec<u32>, InferenceError> {
        self.ready().await?.tokenize(text).await
    }

    fn capabilities(&self) -> BackendCaps {
        match self.0.borrow().as_ref() {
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
    let args = llama::server_args(&store.gguf(&id)?, llm);
    let server = Arc::new(llama::start(binary, args, &options.home, options.guard)?);
    let running = server.clone();
    let backend = LlamaServerBackend::new(move || running.process.url(), &server.api_key, llm.ctx);
    let model = LocalModel {
        id,
        context: llm.ctx,
        suggestions: selected.suggestions,
        server,
    };
    Ok((model, backend))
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
        let (sender, receiver) = watch::channel(None);
        let core = Self::build(Arc::new(Deferred(receiver)));
        let loading = core.clone();
        std::thread::spawn(move || {
            // A panic must not leave the interface waiting for ever.
            let loaded = std::panic::catch_unwind(|| load(options))
                .unwrap_or_else(|_| Err(CoreError::Hardware("loading the model failed".into())));
            let outcome = match loaded {
                Ok((model, backend)) => {
                    loading.set_model(model);
                    Ok(Arc::new(backend))
                }
                Err(error) => {
                    let message = describe(error);
                    loading.set_load_error(message.clone());
                    Err(message)
                }
            };
            sender.send_replace(Some(outcome));
        });
        core
    }
}

#[cfg(test)]
mod loading_tests {
    use std::time::Duration;

    use futures_util::StreamExt;
    use yai_protocol::{Event, SessionOpts, UserInput};

    use super::*;
    use crate::{CoreClient, InProcess};

    #[tokio::test(flavor = "multi_thread")]
    async fn a_message_sent_while_loading_can_be_cancelled() {
        // Kept, so the load never ends.
        let (_sender, receiver) = watch::channel(None);
        let client = InProcess(Core::build(Arc::new(Deferred(receiver))));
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
}
