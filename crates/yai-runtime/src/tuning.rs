//! What `yai models bench` found to be faster on this machine than the
//! server's own choices (`03-eficiencia.md` §4).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

const FILE: &str = "calibration.json";
/// Less than this faster is noise between runs.
const WORTH: f64 = 1.05;
/// Layers whose experts are kept in the processor, tried for mixture models.
const EXPERTS: [u32; 4] = [8, 16, 24, 32];

/// Values that replace the server's own; nothing set means keep them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tuning {
    pub threads: Option<u32>,
    pub n_cpu_moe: Option<u32>,
}

impl Tuning {
    /// Later flags win, so these go after the profile's.
    pub fn args(&self) -> Vec<OsString> {
        let mut args = Vec::new();
        if let Some(threads) = self.threads {
            args.extend(["-t".into(), threads.to_string().into()]);
        }
        if let Some(layers) = self.n_cpu_moe {
            args.extend(["-ngl".into(), "999".into()]);
            args.extend(["--n-cpu-moe".into(), layers.to_string().into()]);
        }
        args
    }
}

/// What is worth timing, the server's own choices first. `experts` is for a
/// mixture model on a graphics card.
pub fn candidates(cores: usize, experts: bool) -> Vec<Tuning> {
    let cores = u32::try_from(cores).unwrap_or(u32::MAX);
    let mut all = vec![Tuning::default()];
    for threads in [cores, cores * 3 / 4, cores / 2] {
        let tuning = Tuning {
            threads: Some(threads),
            ..Tuning::default()
        };
        if threads > 1 && !all.contains(&tuning) {
            all.push(tuning);
        }
    }
    if experts {
        all.extend(EXPERTS.map(|layers| Tuning {
            n_cpu_moe: Some(layers),
            ..Tuning::default()
        }));
    }
    all
}

/// The fastest of the measured, unless it barely beats the first (the default).
pub fn best(measured: &[(Tuning, f64)]) -> Option<Tuning> {
    let (first, speed) = *measured.first()?;
    let fastest = measured
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .copied()?;
    Some(if fastest.1 > speed * WORTH {
        fastest.0
    } else {
        first
    })
}

fn all(home: &Path) -> BTreeMap<String, Tuning> {
    fs::read(home.join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// What was saved for this model; the server's own choices when nothing was.
pub fn load(home: &Path, model: &str) -> Tuning {
    all(home).get(model).copied().unwrap_or_default()
}

pub fn save(home: &Path, model: &str, tuning: Tuning) -> io::Result<()> {
    let mut saved = all(home);
    saved.insert(model.to_owned(), tuning);
    let text = serde_json::to_string_pretty(&saved).map_err(io::Error::other)?;
    fs::write(home.join(FILE), text + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn threads(n: u32) -> Tuning {
        Tuning {
            threads: Some(n),
            n_cpu_moe: None,
        }
    }

    #[test]
    fn the_default_comes_first_and_experts_only_when_asked() {
        let plain = candidates(8, false);
        assert_eq!(
            plain,
            [Tuning::default(), threads(8), threads(6), threads(4)]
        );
        assert_eq!(candidates(8, true).len(), plain.len() + EXPERTS.len());
        assert_eq!(candidates(1, false), [Tuning::default()]);
    }

    #[test]
    fn only_a_clear_gain_replaces_the_default() {
        let default = (Tuning::default(), 100.0);
        assert_eq!(
            best(&[default, (threads(4), 103.0)]),
            Some(Tuning::default())
        );
        assert_eq!(best(&[default, (threads(4), 120.0)]), Some(threads(4)));
        assert_eq!(best(&[]), None);
    }

    #[test]
    fn what_is_saved_is_kept_by_model_and_a_broken_file_is_ignored() {
        let home = std::env::temp_dir().join(format!("yai-tuning-{}", std::process::id()));
        fs::create_dir_all(&home).expect("folder");
        fs::write(home.join(FILE), "nonsense").expect("write");
        assert_eq!(load(&home, "a"), Tuning::default());
        save(&home, "a", threads(4)).expect("save");
        save(&home, "b", threads(6)).expect("save");
        assert_eq!(load(&home, "a"), threads(4));
        assert_eq!(threads(4).args(), ["-t", "4"]);
        let _ = fs::remove_dir_all(&home);
    }
}
