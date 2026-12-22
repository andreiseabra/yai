//! What stays in memory when more than one model is wanted
//! (`17-modelos-em-camadas.md` §5 and §6).

/// What to do about the fast model when there is a standard one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Residency {
    /// Both tiers are the same model.
    Single,
    /// Both fit: each has its server and neither waits for the other.
    Both,
    /// They do not fit together: background work runs on the standard model
    /// rather than pushing it out of memory in the middle of a turn.
    Shared,
}

/// Sizes in GiB, as `memory_gb` and the budget of `profiles.toml` are.
/// `reserved` is what else must fit, such as the browser.
pub fn decide(budget: f64, standard: f64, fast: Option<f64>, reserved: f64) -> Residency {
    match fast {
        None => Residency::Single,
        Some(fast) if standard + fast + reserved <= budget => Residency::Both,
        Some(_) => Residency::Shared,
    }
}
