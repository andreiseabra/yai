//! Picks the model profile for a machine from `resources/profiles.toml`.

use serde::Deserialize;

use crate::hardware::{GIB, Hardware};
use crate::residency::{self, Residency};

const BUILTIN: &str = include_str!("../../../resources/profiles.toml");

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error("invalid profiles file: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("profile {profile} uses model {model}, which is not listed")]
    UnknownModel { profile: String, model: String },
    #[error("the first profile must match any machine")]
    NoFallback,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    budget: Budget,
    pub models: Vec<Model>,
    /// Ordered from the smallest to the largest.
    #[serde(rename = "profile")]
    pub profiles: Vec<Profile>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Budget {
    os_reserve_gb: f64,
    app_reserve_gb: f64,
    margin: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    /// Real identifier, used in logs and configuration.
    pub id: String,
    /// Name shown in the interface (`docs/plano/18-nomes-dos-modelos.md`).
    pub display_name: String,
    pub base_model: String,
    pub license: String,
    pub license_checked: String,
}

/// Which model does each kind of work (`17-modelos-em-camadas.md`), by real id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tiers {
    /// Background work and subagents.
    pub fast: Option<String>,
    /// The main agent.
    pub standard: Option<String>,
    /// Hard reasoning, on demand.
    pub deep: Option<String>,
}

impl Tiers {
    /// `self` over `below`, one tier at a time.
    pub fn over(self, below: Self) -> Self {
        Self {
            fast: self.fast.or(below.fast),
            standard: self.standard.or(below.standard),
            deep: self.deep.or(below.deep),
        }
    }
}

/// The three tiers with nothing left to choose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub fast: String,
    pub standard: String,
    pub deep: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: String,
    when: Vec<Condition>,
    pub llm: Llm,
    /// Whether guessing the next prompt is worth its cost here.
    #[serde(default = "yes")]
    pub suggestions: bool,
    /// Disk for saved prompt caches, in MiB; 0 saves none.
    #[serde(default = "prompt_cache")]
    pub prompt_cache_mb: u64,
    /// Size of the repository map sent with the first request; 0 sends none.
    #[serde(default = "repo_map")]
    pub repo_map_tokens: usize,
    /// Share of the context window past which the conversation is compacted;
    /// 0 never does.
    #[serde(default = "compact_at")]
    pub compact_at: f64,
    /// Where one model is all that fits, every tier is that one.
    #[serde(default)]
    pub tiers: Tiers,
}

impl Profile {
    /// What the user chose over what the profile says; an unsaid tier is the
    /// standard one, and an unsaid standard is the profile's model.
    pub fn resolve(&self, user: &Tiers) -> Resolved {
        let tiers = user.clone().over(self.tiers.clone());
        let standard = tiers.standard.unwrap_or_else(|| self.llm.model.clone());
        Resolved {
            fast: tiers.fast.unwrap_or_else(|| standard.clone()),
            deep: tiers.deep.unwrap_or_else(|| standard.clone()),
            standard,
        }
    }
}

fn compact_at() -> f64 {
    0.6
}

fn repo_map() -> usize {
    2048
}

fn prompt_cache() -> u64 {
    2048
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Condition {
    #[serde(default)]
    ram_gb_min: f64,
    #[serde(default)]
    vram_gb_min: f64,
    /// Restricts to unified or separate GPU memory.
    unified: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Llm {
    pub model: String,
    pub repo: String,
    /// Commit of the repository, so a later change upstream cannot mix into a download.
    pub revision: String,
    /// GGUF parts, in order.
    pub files: Vec<ModelFile>,
    pub ctx: u32,
    pub memory_gb: f64,
    pub kv_cache_type: String,
    pub reasoning_budget: u32,
    pub spec: Speculation,
    pub n_gpu_layers: Option<u32>,
    pub n_cpu_moe: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelFile {
    /// Path inside the repository.
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Speculation {
    #[serde(rename = "type")]
    pub kind: String,
    pub draft_max: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct Selection<'a> {
    pub profile: &'a Profile,
    pub model: &'a Model,
    /// False when not even this profile fits the memory budget.
    pub fits: bool,
}

/// Memory of the largest single GPU; splitting a model across GPUs is not assumed.
fn vram_bytes(hardware: &Hardware) -> u64 {
    hardware
        .gpus
        .iter()
        .filter_map(|gpu| gpu.vram_bytes)
        .max()
        .unwrap_or(0)
}

fn gib(bytes: u64) -> f64 {
    bytes as f64 / GIB as f64
}

impl Condition {
    fn matches(&self, hardware: &Hardware) -> bool {
        gib(hardware.ram_total_bytes) >= self.ram_gb_min
            && gib(vram_bytes(hardware)) >= self.vram_gb_min
            && self.unified.is_none_or(|u| u == hardware.unified_memory)
    }

    fn matches_anything(&self) -> bool {
        self.ram_gb_min <= 0.0 && self.vram_gb_min <= 0.0 && self.unified.is_none()
    }
}

impl Catalog {
    /// The catalog shipped with this build.
    pub fn builtin() -> Result<Self, CatalogError> {
        Self::parse(BUILTIN)
    }

    pub fn parse(text: &str) -> Result<Self, CatalogError> {
        let catalog: Self = toml::from_str(text)?;
        if !catalog
            .profiles
            .first()
            .is_some_and(|p| p.when.iter().any(Condition::matches_anything))
        {
            return Err(CatalogError::NoFallback);
        }
        for profile in &catalog.profiles {
            let Resolved {
                fast,
                standard,
                deep,
            } = profile.resolve(&Tiers::default());
            for model in [&profile.llm.model, &fast, &standard, &deep] {
                if catalog.model(model).is_none() {
                    return Err(CatalogError::UnknownModel {
                        profile: profile.id.clone(),
                        model: model.clone(),
                    });
                }
            }
        }
        Ok(catalog)
    }

    pub fn model(&self, id: &str) -> Option<&Model> {
        self.models.iter().find(|model| model.id == id)
    }

    /// Memory the machine can give to models. Based on installed memory, so the
    /// profile does not change with whatever else happens to be open.
    pub fn budget_bytes(&self, hardware: &Hardware) -> u64 {
        let separate_vram = if hardware.unified_memory {
            0
        } else {
            vram_bytes(hardware)
        };
        let capacity = gib(hardware.ram_total_bytes + separate_vram);
        let budget = capacity * (1.0 - self.budget.margin)
            - self.budget.os_reserve_gb
            - self.budget.app_reserve_gb;
        (budget.max(0.0) * GIB as f64) as u64
    }

    /// Whether the fast tier of this choice gets a server of its own here.
    pub fn residency(&self, hardware: &Hardware, chosen: &Resolved) -> Residency {
        let mut budget = gib(self.budget_bytes(hardware));
        // On unified memory the GPU only gets its share of the RAM.
        if hardware.unified_memory && vram_bytes(hardware) > 0 {
            budget = budget.min(gib(vram_bytes(hardware)));
        }
        // A model nobody can download has no known size: it is not counted on.
        let size = |id: &str| {
            self.download(id)
                .map_or(f64::INFINITY, |(_, llm)| llm.memory_gb)
        };
        let fast = (chosen.fast != chosen.standard).then(|| size(&chosen.fast));
        residency::decide(budget, size(&chosen.standard), fast, 0.0)
    }

    /// A downloadable model and where its files are, by real id.
    pub fn download(&self, id: &str) -> Option<(&Model, &Llm)> {
        let llm = &self.profiles.iter().find(|p| p.llm.model == id)?.llm;
        Some((self.model(id)?, llm))
    }

    /// The largest profile that matches the machine and fits its budget.
    pub fn select(&self, hardware: &Hardware) -> Selection<'_> {
        let budget = gib(self.budget_bytes(hardware));
        let fits = |profile: &Profile| {
            let need = profile.llm.memory_gb;
            // On unified memory the GPU can only use its share of the RAM.
            let llm = &profile.llm;
            // The GPU has to hold everything on unified memory (it only gets a share of
            // the RAM) and when the profile offloads the whole model to a separate card.
            let gpu_only =
                hardware.unified_memory || (llm.n_gpu_layers.is_some() && llm.n_cpu_moe.is_none());
            need <= budget && (!gpu_only || need <= gib(vram_bytes(hardware)))
        };
        let chosen = self
            .profiles
            .iter()
            .rev()
            .find(|p| p.when.iter().any(|c| c.matches(hardware)) && fits(p));
        // `parse` guarantees a first profile, and that every model is listed.
        let profile = chosen.unwrap_or(&self.profiles[0]);
        let model = self
            .models
            .iter()
            .find(|model| model.id == profile.llm.model)
            .unwrap_or(&self.models[0]);
        Selection {
            profile,
            model,
            fits: chosen.is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::{Backend, Gpu, Vendor};

    fn gib(value: f64) -> u64 {
        (value * GIB as f64) as u64
    }

    fn machine(ram: f64, vram: Option<f64>, unified: bool) -> Hardware {
        Hardware {
            cpu: "test".into(),
            physical_cores: 8,
            isa: vec![],
            ram_total_bytes: gib(ram),
            ram_available_bytes: gib(ram / 2.0),
            gpus: vram
                .map(|v| Gpu {
                    vendor: Vendor::Nvidia,
                    name: "gpu".into(),
                    vram_bytes: Some(gib(v)),
                    backend: Backend::Cuda,
                })
                .into_iter()
                .collect(),
            unified_memory: unified,
            memory_bandwidth_bytes_per_sec: 1,
        }
    }

    fn mac(ram: u64) -> Hardware {
        let share = if ram <= 36 { 2.0 / 3.0 } else { 0.75 };
        machine(ram as f64, Some(ram as f64 * share), true)
    }

    #[test]
    fn builtin_catalog_picks_the_expected_profile() {
        let catalog = Catalog::builtin().expect("valid catalog");
        // RAM and VRAM as systems report them, a bit under the advertised size.
        let cases = [
            ("8 GB laptop", machine(7.7, None, false), "P0"),
            ("CI Linux runner", machine(15.6, None, false), "P1"),
            ("Mac 8 GB", mac(8), "P0"),
            ("32 GB, no GPU", machine(31.7, None, false), "P1"),
            ("16 GB + 12 GB GPU", machine(15.8, Some(12.0), false), "P1"),
            ("32 GB + 8 GB GPU", machine(31.7, Some(7.99), false), "P2"),
            ("32 GB + 16 GB GPU", machine(31.7, Some(15.99), false), "P2"),
            ("16 GB + 24 GB GPU", machine(15.8, Some(23.99), false), "P3"),
            ("64 GB + 48 GB GPU", machine(63.7, Some(47.99), false), "P4"),
            (
                "32 GB as Linux reports it + 8 GB GPU",
                machine(31.2, Some(7.99), false),
                "P2",
            ),
            // A fully offloaded model has to fit in the card, not just in RAM + VRAM.
            ("64 GB + 46 GB GPU", machine(63.7, Some(46.0), false), "P3"),
            ("Mac 16 GB", mac(16), "P1"),
            ("Mac 24 GB", mac(24), "P1"),
            ("Mac 32 GB", mac(32), "P3"),
            ("Mac 64 GB", mac(64), "P4"),
        ];
        for (name, hardware, expected) in cases {
            let selection = catalog.select(&hardware);
            assert_eq!(selection.profile.id, expected, "{name}");
            assert!(selection.fits, "{name} should fit its profile");
        }
    }

    #[test]
    fn a_machine_too_small_for_everything_gets_the_smallest_profile_flagged() {
        let catalog = Catalog::builtin().expect("valid catalog");
        // The second is the 7 GiB macOS VM that CI runs on.
        for hardware in [machine(4.0, None, false), mac(7)] {
            let selection = catalog.select(&hardware);
            assert_eq!(selection.profile.id, "P0");
            assert!(!selection.fits);
        }
    }

    #[test]
    fn budget_subtracts_reserves_and_margin() {
        let catalog = Catalog::builtin().expect("valid catalog");
        // 32 RAM + 8 VRAM - 2 (system) - 0.5 (app) - 10% of 40
        let budget = catalog.budget_bytes(&machine(32.0, Some(8.0), false));
        assert!(budget.abs_diff(gib(33.5)) < gib(0.01), "{budget}");
        // Unified memory is not counted twice.
        let budget = catalog.budget_bytes(&mac(32));
        assert!(budget.abs_diff(gib(26.3)) < gib(0.01), "{budget}");
    }

    #[test]
    fn every_model_has_a_checked_license_and_a_yai_name() {
        let catalog = Catalog::builtin().expect("valid catalog");
        for model in &catalog.models {
            assert!(!model.display_name.is_empty(), "{}", model.id);
            assert_eq!(model.license, "Apache-2.0", "{}", model.id);
            assert_eq!(model.license_checked.len(), 10, "{}", model.id);
        }
    }

    #[test]
    fn rejects_broken_catalogs() {
        let good = include_str!("../../../resources/profiles.toml");
        let unknown_model = good.replacen("\nmodel = \"Qwen3.5-9B\"", "\nmodel = \"nope\"", 1);
        assert!(matches!(
            Catalog::parse(&unknown_model),
            Err(CatalogError::UnknownModel { .. })
        ));
        let typo = good.replacen("ctx = ", "contxt = ", 1);
        assert!(matches!(Catalog::parse(&typo), Err(CatalogError::Toml(_))));
        let no_fallback = good.replacen("ram_gb_min = 0", "ram_gb_min = 6", 1);
        assert!(matches!(
            Catalog::parse(&no_fallback),
            Err(CatalogError::NoFallback)
        ));
    }
}

#[cfg(test)]
mod tier_tests {
    use super::*;
    use crate::hardware::{Backend, Gpu, Vendor};

    #[test]
    fn what_is_not_said_is_the_standard_model_and_the_user_wins() {
        let catalog = Catalog::builtin().expect("catalog");
        let of = |id: &str| {
            catalog
                .profiles
                .iter()
                .find(|p| p.id == id)
                .expect("profile")
        };
        let small = of("P0").resolve(&Tiers::default());
        assert_eq!(
            [&small.fast, &small.deep],
            [&small.standard, &small.standard]
        );
        assert_eq!(of("P1").resolve(&Tiers::default()).fast, "Qwen3.5-4B");

        let user = Tiers {
            standard: Some("Qwen3.5-4B".into()),
            ..Tiers::default()
        };
        let chosen = of("P1").resolve(&user);
        assert_eq!(chosen.standard, "Qwen3.5-4B");
        // The deep tier follows the standard one when nobody names it.
        assert_eq!(chosen.deep, "Qwen3.5-4B");
    }

    #[test]
    fn a_second_server_only_where_both_models_fit() {
        let catalog = Catalog::builtin().expect("catalog");
        let machine = |ram: u64, vram: Option<u64>, unified: bool| Hardware {
            cpu: "test".into(),
            physical_cores: 8,
            isa: Vec::new(),
            ram_total_bytes: ram * GIB,
            ram_available_bytes: ram * GIB,
            gpus: vram
                .map(|gb| Gpu {
                    vendor: Vendor::Nvidia,
                    name: "gpu".into(),
                    vram_bytes: Some(gb * GIB),
                    backend: Backend::Cuda,
                })
                .into_iter()
                .collect(),
            unified_memory: unified,
            memory_bandwidth_bytes_per_sec: 1,
        };
        let of = |hardware: Hardware| {
            let profile = catalog.select(&hardware).profile;
            let chosen = profile.resolve(&Tiers::default());
            (profile.id.clone(), catalog.residency(&hardware, &chosen))
        };
        // P0: one model for everything. P1: the 4B fits beside the 9B in 16 GB
        // of RAM, but not in the share a Mac's GPU gets of it.
        let p1 = |residency| ("P1".to_owned(), residency);
        assert_eq!(
            of(machine(8, None, false)),
            ("P0".into(), Residency::Single)
        );
        assert_eq!(of(machine(16, None, false)), p1(Residency::Both));
        assert_eq!(of(machine(16, Some(11), true)), p1(Residency::Shared));
        // P2 and P3 have room for a small model beside the main one.
        assert_eq!(
            of(machine(64, Some(12), false)),
            ("P2".into(), Residency::Both)
        );
        assert_eq!(
            of(machine(64, Some(24), false)),
            ("P3".into(), Residency::Both)
        );
    }
}
