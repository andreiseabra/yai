//! The `llama-server` sidecar: the OpenAI API plus tokenization and prefix caching.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

use crate::openai::{Api, chat_body, decode, embed};
use crate::{BackendCaps, ChatRequest, ChatStream, InferenceBackend, InferenceError};

/// `llama-server` serves one model and ignores the name.
const MODEL: &str = "local";

struct Slots {
    folder: PathBuf,
    limit: u64,
    /// Another model could not read a slot, so its name is part of the file's.
    model: String,
}

impl Slots {
    fn file(&self, name: &str) -> String {
        let safe = |c: char| match c.is_ascii_alphanumeric() || c == '.' {
            true => c,
            false => '-',
        };
        let model: String = self.model.chars().map(safe).collect();
        format!("{name}-{model}.bin")
    }
}

pub struct LlamaServerBackend {
    api: Api,
    /// Asked before every request: a restart may move the server to another port.
    address: Box<dyn Fn() -> Option<String> + Send + Sync>,
    context: u32,
    /// Where the server writes saved slots, and how many bytes they may take.
    slots: Option<Slots>,
}

/// Removes the oldest saved slots until they fit, always keeping `newest`.
fn prune(folder: &Path, limit: u64, newest: &str) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let mut saved: Vec<(SystemTime, u64, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|e| e == "bin"))
        .filter_map(|entry| {
            let data = entry.metadata().ok()?;
            Some((data.modified().ok()?, data.len(), entry.path()))
        })
        .collect();
    // The newest first: what no longer fits is at the end.
    saved.sort_by_key(|slot| std::cmp::Reverse(slot.0));
    let mut used = 0;
    for (_, size, path) in saved {
        used += size;
        if used > limit && path.file_name().is_none_or(|name| name != newest) {
            // Only a cache: failing to remove it is not worth an error.
            let _ = fs::remove_file(path);
        }
    }
}

impl LlamaServerBackend {
    pub fn new(
        address: impl Fn() -> Option<String> + Send + Sync + 'static,
        api_key: &str,
        context: u32,
    ) -> Self {
        Self {
            api: Api::new(Some(api_key.into())),
            address: Box::new(address),
            context,
            slots: None,
        }
    }

    /// The server was started with `--slot-save-path folder`.
    pub fn with_slots(mut self, folder: PathBuf, limit: u64, model: &str) -> Self {
        self.slots = Some(Slots {
            folder,
            limit,
            model: model.into(),
        });
        self
    }

    async fn slot(&self, action: &str, name: &str) -> Result<(), InferenceError> {
        let url = format!("{}/slots/0?action={action}", self.base()?);
        let body = json!({ "filename": name });
        self.api.post_json::<serde_json::Value>(url, &body).await?;
        Ok(())
    }

    fn base(&self) -> Result<String, InferenceError> {
        (self.address)().ok_or(InferenceError::Unavailable)
    }
}

#[async_trait]
impl InferenceBackend for LlamaServerBackend {
    async fn chat(&self, request: ChatRequest) -> Result<ChatStream, InferenceError> {
        let url = format!("{}/v1/chat/completions", self.base()?);
        let mut body = chat_body(MODEL, &request);
        body["cache_prompt"] = json!(true);
        Ok(decode(self.api.post(url, &body).await?))
    }

    async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, InferenceError> {
        embed(&self.api, &self.base()?, MODEL, inputs).await
    }

    async fn save_cache(&self, name: &str) -> Result<(), InferenceError> {
        let Some(slots) = &self.slots else {
            return Ok(());
        };
        let file = slots.file(name);
        self.slot("save", &file).await?;
        prune(&slots.folder, slots.limit, &file);
        Ok(())
    }

    async fn restore_cache(&self, name: &str) -> Result<(), InferenceError> {
        let Some(slots) = &self.slots else {
            return Ok(());
        };
        let file = slots.file(name);
        match slots.folder.join(&file).is_file() {
            true => self.slot("restore", &file).await,
            false => Ok(()),
        }
    }

    async fn tokenize(&self, text: &str) -> Result<Vec<u32>, InferenceError> {
        #[derive(Deserialize)]
        struct Tokens {
            tokens: Vec<u32>,
        }
        let url = format!("{}/tokenize", self.base()?);
        let answer: Tokens = self.api.post_json(url, &json!({ "content": text })).await?;
        Ok(answer.tokens)
    }

    fn capabilities(&self) -> BackendCaps {
        BackendCaps {
            context: Some(self.context),
            // Needs a projector file, which no profile loads yet.
            vision: false,
            native_tools: true,
            grammar: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_slot_file_is_named_after_the_session_and_the_model() {
        let slots = Slots {
            folder: PathBuf::new(),
            limit: 0,
            model: "Qwen3.5-0.8B-Q4_K_M".into(),
        };
        assert_eq!(slots.file("1a-2"), "1a-2-Qwen3.5-0.8B-Q4-K-M.bin");
    }

    #[test]
    fn the_oldest_saved_slots_go_first() {
        let folder = std::env::temp_dir().join(format!("yai-slots-{}", std::process::id()));
        fs::create_dir_all(&folder).expect("folder");
        let now = SystemTime::now();
        for (name, age) in [
            ("old.bin", 300),
            ("mid.bin", 200),
            ("new.bin", 100),
            ("x.txt", 900),
        ] {
            let file = fs::File::create(folder.join(name)).expect("file");
            file.set_len(10).expect("size");
            file.set_modified(now - Duration::from_secs(age))
                .expect("time");
        }
        prune(&folder, 25, "new.bin");
        let left = |name: &str| folder.join(name).exists();
        assert!(!left("old.bin") && left("mid.bin") && left("new.bin") && left("x.txt"));
        // Even alone over the limit, the one just saved stays.
        prune(&folder, 5, "new.bin");
        assert!(left("new.bin") && !left("mid.bin"));
        fs::remove_dir_all(&folder).expect("clean");
    }
}
