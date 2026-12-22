//! `yai mcp serve`: the folder's reading tools, and the local model as a cheap
//! helper, offered over MCP on this program's input and output.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::Semaphore;
use yai_core::serve::Exposed;
use yai_core::{Core, LocalOptions};
use yai_mcp::Tool;

use crate::models;

const ASK: &str = "ask_local_model";

/// The model is loaded at the first question, not before.
type Model = Arc<tokio::sync::OnceCell<Core>>;

/// Longest a question may be, in characters, and take to be answered.
const PROMPT: usize = 8_000;
const ANSWER: Duration = Duration::from_secs(600);

async fn ask(model: Model, home: PathBuf, folder: String, args: Value) -> Result<String, String> {
    let Some(prompt) = args["prompt"].as_str() else {
        return Err("`prompt` is missing".into());
    };
    if prompt.chars().count() > PROMPT {
        return Err(format!("`prompt` may have at most {PROMPT} characters"));
    }
    let core = model
        .get_or_try_init(|| async {
            let guard = std::env::current_exe().map_err(|e| e.to_string())?;
            let options = LocalOptions {
                home,
                model: None,
                guard: vec![guard.into(), "__guard".into()],
                tuning: None,
            };
            tokio::task::spawn_blocking(move || Core::local(options))
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())
        })
        .await?;
    tokio::time::timeout(ANSWER, core.ask_unattended(&folder, prompt))
        .await
        .map_err(|_| "the model took too long".to_owned())?
        .map_err(|e| e.to_string())
}

pub fn run() -> ExitCode {
    match serve() {
        Ok(()) => ExitCode::SUCCESS,
        // The input and output are the protocol's.
        Err(message) => {
            eprintln!("{}", yai_core::audit::printable(&message));
            ExitCode::from(3)
        }
    }
}

fn serve() -> Result<(), String> {
    let home = models::home().ok_or("não encontrei a pasta do usuário; defina YAI_HOME")?;
    let folder = std::env::current_dir().map_err(|e| e.to_string())?;
    let exposed = Exposed::open(&folder, &home).map_err(|e| e.to_string())?;
    let mut tools: Vec<Tool> = exposed
        .tools()
        .into_iter()
        .map(|tool| Tool {
            name: tool.name,
            description: tool.description,
            schema: tool.input_schema,
        })
        .collect();
    if yai_core::has_model(&home, None) {
        tools.push(Tool {
            name: ASK.into(),
            description: "Ask a model running on this machine, which can read this repository. Cheap, and smaller than you: give it one clear question.".into(),
            schema: json!({"type": "object", "properties": {"prompt": {"type": "string"}},
                "required": ["prompt"], "additionalProperties": false}),
        });
    }
    let model = Model::default();
    let folder = folder.to_string_lossy().into_owned();
    // One question at a time, and a few readings.
    let asking = Arc::new(Semaphore::new(1));
    let reading = Arc::new(Semaphore::new(4));
    let call: yai_mcp::Call = Arc::new(move |name, args| {
        let (exposed, model) = (exposed.clone(), model.clone());
        let (home, folder) = (home.clone(), folder.clone());
        let (asking, reading) = (asking.clone(), reading.clone());
        Box::pin(async move {
            let queue = if name == ASK { &asking } else { &reading };
            let _turn = queue.acquire().await.map_err(|e| e.to_string())?;
            match name.as_str() {
                ASK => ask(model, home, folder, args).await,
                _ => exposed.call(name, args).await,
            }
        })
    });
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?
        .block_on(yai_mcp::serve_stdio(tools, call))
}
