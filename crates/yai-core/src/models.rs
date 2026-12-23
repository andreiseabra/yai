//! The models of this machine, as `yai models` and the app's screen see them.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use yai_protocol::{ModelInfo, ModelTier};
use yai_runtime::hardware;
use yai_runtime::profiles::{Catalog, Llm, Model, Tiers};
use yai_runtime::store::{ModelStore, Progress, Source, StoreError};

use crate::CoreError;

/// Downloads a catalogue model from `base_url`: the pinned revision, resumed
/// where it stopped, each file checked against its SHA-256.
pub fn pull(
    store: &ModelStore,
    model: &Model,
    llm: &Llm,
    base_url: &str,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress<'_>),
) -> Result<(), StoreError> {
    let source = Source {
        base_url,
        repo: &llm.repo,
        revision: &llm.revision,
        files: &llm.files,
    };
    store.pull_cancellable(model, &source, cancel, progress)
}

/// The machine's profile and every model: the catalogue's, then the imported.
pub fn overview(
    home: &Path,
    catalog: &Catalog,
    user: &Tiers,
) -> Result<(String, Vec<ModelInfo>), CoreError> {
    let hardware = hardware::detect_once().map_err(|e| CoreError::Hardware(e.to_string()))?;
    let profile = catalog.select(hardware).profile;
    let chosen = profile.resolve(user);
    let installed = ModelStore::open(home)?.list()?;
    let tiers = |id: &str| {
        [
            (&chosen.fast, ModelTier::Fast),
            (&chosen.standard, ModelTier::Standard),
            (&chosen.deep, ModelTier::Deep),
        ]
        .into_iter()
        .filter(|(model, _)| *model == id)
        .map(|(_, tier)| tier)
        .collect()
    };
    let mut models: Vec<ModelInfo> = catalog
        .models
        .iter()
        .map(|model| {
            let llm = catalog.download(&model.id).map(|(_, llm)| llm);
            let record = installed.iter().find(|record| record.id == model.id);
            ModelInfo {
                id: model.id.clone(),
                name: model.display_name.clone(),
                base_model: model.base_model.clone(),
                license: model.license.clone(),
                license_checked: model.license_checked.clone(),
                repo: llm.map(|llm| llm.repo.clone()),
                revision: llm.map(|llm| llm.revision.clone()),
                files: llm.map_or_else(Vec::new, |llm| {
                    llm.files.iter().map(|file| file.path.clone()).collect()
                }),
                download_bytes: llm.map(|llm| llm.files.iter().map(|file| file.size).sum()),
                disk_bytes: record.map(|record| record.size_bytes),
                installed: record.is_some(),
                memory_gb: llm.map(|llm| llm.memory_gb),
                context: llm.map(|llm| llm.ctx),
                tiers: tiers(&model.id),
                recommended: model.id == profile.llm.model,
                fits: llm.is_none_or(|llm| catalog.runs(llm, hardware)),
            }
        })
        .collect();
    for record in installed {
        if catalog.model(&record.id).is_none() {
            models.push(ModelInfo {
                tiers: tiers(&record.id),
                base_model: record.display_name.clone(),
                name: record.display_name,
                license: record.license,
                license_checked: record.license_checked,
                repo: None,
                revision: None,
                files: Vec::new(),
                download_bytes: None,
                disk_bytes: Some(record.size_bytes),
                installed: true,
                memory_gb: None,
                context: None,
                recommended: false,
                fits: true,
                id: record.id,
            });
        }
    }
    Ok((profile.id.clone(), models))
}
