//! `cargo xtask tokens`: rewrites the generated palette.

use std::path::Path;

use anyhow::{Context, bail};

fn main() -> anyhow::Result<()> {
    if std::env::args().nth(1).as_deref() != Some("tokens") {
        bail!("usage: cargo xtask tokens");
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let tokens = yai_tokens::load(&root.join("design-system/tokens"))?;
    let path = root.join(yai_tokens::PALETTE);
    std::fs::write(&path, yai_tokens::generate(&tokens))
        .with_context(|| path.display().to_string())?;
    println!("{}", yai_tokens::PALETTE);
    Ok(())
}
