//! The models screen's side of the server: what there is, and the one download.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use yai_core::config::Config;
use yai_core::{Calibration, CoreError, models};
use yai_protocol::{ModelCalibration, ModelDownload, ModelInfo};
use yai_runtime::profiles::Catalog;
use yai_runtime::store::{HUGGING_FACE, ModelStore, StoreError};

/// The catalogue, and where its files come from.
pub struct ModelSource {
    /// Absent only if the shipped file is broken.
    pub catalog: Option<Catalog>,
    pub base_url: String,
}

impl ModelSource {
    pub fn builtin() -> Self {
        Self {
            catalog: Catalog::builtin().ok(),
            base_url: HUGGING_FACE.into(),
        }
    }
}

#[derive(Default)]
struct Current {
    download: Option<ModelDownload>,
    cancel: Arc<AtomicBool>,
}

pub(crate) struct Models {
    source: ModelSource,
    current: Arc<Mutex<Current>>,
}

pub(crate) enum Refused {
    Unknown,
    Busy,
}

fn lock(current: &Mutex<Current>) -> MutexGuard<'_, Current> {
    current.lock().unwrap_or_else(PoisonError::into_inner)
}

fn update(current: &Mutex<Current>, change: impl FnOnce(&mut ModelDownload)) {
    if let Some(download) = &mut lock(current).download {
        change(download);
    }
}

/// A download thread that panics still ends its download.
struct Ending(Arc<Mutex<Current>>);

impl Drop for Ending {
    fn drop(&mut self) {
        if std::thread::panicking() {
            update(&self.0, |download| {
                download.running = false;
                download.error = Some("the download stopped unexpectedly".into());
            });
        }
    }
}

impl Models {
    pub fn new(source: ModelSource) -> Self {
        Self {
            source,
            current: Arc::default(),
        }
    }

    pub fn download(&self) -> Option<ModelDownload> {
        lock(&self.current).download.clone()
    }

    pub fn listed(&self, home: &Path) -> Result<(String, Vec<ModelInfo>), CoreError> {
        let catalog = match &self.source.catalog {
            Some(catalog) => catalog.clone(),
            None => Catalog::builtin()?,
        };
        let env = |name: &str| std::env::var(name).ok();
        // Only the user's own file: no project is involved.
        let tiers = Config::load(Some(home), home, env, Config::default())
            .map(|config| config.tiers)
            .unwrap_or_default();
        models::overview(home, &catalog, &tiers)
    }

    /// Starts downloading a model of the catalogue on a thread of its own.
    pub fn pull(&self, home: &Path, id: &str) -> Result<(), Refused> {
        let found = self.source.catalog.as_ref().and_then(|c| c.download(id));
        let Some((model, llm)) = found else {
            return Err(Refused::Unknown);
        };
        let (model, llm) = (model.clone(), llm.clone());
        let total = llm.files.iter().map(|file| file.size).sum();
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut current = lock(&self.current);
            if current.download.as_ref().is_some_and(|d| d.running) {
                return Err(Refused::Busy);
            }
            current.cancel = cancel.clone();
            current.download = Some(ModelDownload {
                id: model.id.clone(),
                received: 0,
                total,
                running: true,
                cancelled: false,
                error: None,
            });
        }
        let current = self.current.clone();
        let home = home.to_owned();
        let base_url = self.source.base_url.clone();
        std::thread::spawn(move || {
            let _ending = Ending(current.clone());
            let outcome = ModelStore::open(&home).and_then(|store| {
                let mut progress = |progress: yai_runtime::store::Progress<'_>| {
                    // The files before this one are done.
                    let before: u64 = llm
                        .files
                        .iter()
                        .take_while(|f| f.path.rsplit('/').next() != Some(progress.file))
                        .map(|f| f.size)
                        .sum();
                    update(&current, |d| d.received = before + progress.received);
                };
                models::pull(&store, &model, &llm, &base_url, &cancel, &mut progress)
            });
            update(&current, |download| {
                download.running = false;
                match outcome {
                    Ok(()) => download.received = download.total,
                    Err(StoreError::Cancelled) => download.cancelled = true,
                    Err(error) => download.error = Some(error.to_string()),
                }
            });
        });
        Ok(())
    }

    pub fn cancel(&self) {
        lock(&self.current).cancel.store(true, Ordering::SeqCst);
    }
}

pub(crate) fn report(outcome: Result<Calibration, (String, String)>) -> ModelCalibration {
    match outcome {
        Ok(measured) => ModelCalibration {
            id: measured.model,
            load_seconds: Some(measured.load_seconds),
            first_token_seconds: Some(measured.first_token_seconds),
            tokens_per_second: Some(measured.tokens_per_second),
            default_speed: Some(measured.default_speed),
            threads: measured.threads,
            n_cpu_moe: measured.n_cpu_moe,
            error: None,
        },
        Err((id, error)) => ModelCalibration {
            id,
            load_seconds: None,
            first_token_seconds: None,
            tokens_per_second: None,
            default_speed: None,
            threads: None,
            n_cpu_moe: None,
            error: Some(error),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_thread_that_dies_does_not_stay_running() {
        let current = Arc::new(Mutex::new(Current {
            download: Some(ModelDownload {
                id: "m".into(),
                received: 0,
                total: 1,
                running: true,
                cancelled: false,
                error: None,
            }),
            ..Current::default()
        }));
        let held = current.clone();
        let died = std::thread::spawn(move || {
            let _ending = Ending(held);
            panic!("boom");
        })
        .join();
        assert!(died.is_err());
        let download = lock(&current).download.clone().expect("download");
        assert!(!download.running && download.error.is_some());
    }
}
