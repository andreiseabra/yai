//! Starts the runtime: hardware, profile, model and `llama-server`.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use yai_inference::LlamaServerBackend;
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

impl Core {
    /// Starts the local model. Blocks while it loads: call it outside async code.
    pub fn local(options: LocalOptions) -> Result<Self, CoreError> {
        let hardware = hardware::detect().map_err(|e| CoreError::Hardware(e.to_string()))?;
        let catalog = Catalog::builtin()?;
        let profile = &catalog.select(&hardware).profile.llm;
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
        let backend =
            LlamaServerBackend::new(move || running.process.url(), &server.api_key, llm.ctx);
        let model = LocalModel {
            id,
            context: llm.ctx,
            server,
        };
        Ok(Self::build(Arc::new(backend), Some(model)))
    }
}
