//! Evaluation harness (`docs/plano/04-agente.md` §12): each task is done by
//! `yai exec` on a copy of its repository, then judged by its `verify.sh`.

mod language;
mod report;
mod run;
mod task;

pub use language::mixing;
pub use report::markdown;
pub use run::{Outcome, Settings, run, verify, workspace};
pub use task::{Task, load};
