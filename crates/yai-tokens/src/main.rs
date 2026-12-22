//! `cargo xtask tokens`: rewrites the generated palette and stylesheet.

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
    let css = yai_tokens::stylesheet(&root.join("design-system/tokens"))?;
    let path = root.join(yai_tokens::STYLESHEET);
    std::fs::create_dir_all(path.parent().context("stylesheet has no folder")?)?;
    std::fs::write(&path, css).with_context(|| path.display().to_string())?;
    println!("{}", yai_tokens::STYLESHEET);
    Ok(())
}
