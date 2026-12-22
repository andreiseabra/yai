//! Skeletons of new servers, each with one tool to start from.

use std::fs;
use std::io;
use std::path::Path;

use crate::config::ServerConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Rust,
    TypeScript,
    Python,
}

macro_rules! template {
    ($file:literal) => {
        include_str!(concat!("../../../resources/templates/mcp/", $file))
    };
}

/// Writes a new server to `mcp/<name>/` under `root`, never over one. Gives
/// how to run it, and the command that prepares it, if it needs one.
pub fn create(root: &Path, name: &str, kind: Kind) -> io::Result<(ServerConfig, Option<String>)> {
    let folder = format!("mcp/{name}");
    let (files, command, args, prepare): (&[(&str, &str)], &str, Vec<String>, _) = match kind {
        Kind::Rust => (
            &[
                ("Cargo.toml", template!("cargo.toml.txt")),
                ("src/main.rs", template!("main.rs.txt")),
            ],
            "cargo",
            ["run", "--release", "-q", "--manifest-path"]
                .map(String::from)
                .into_iter()
                .chain([format!("{folder}/Cargo.toml")])
                .collect(),
            Some(format!(
                "cargo build --release --manifest-path {folder}/Cargo.toml"
            )),
        ),
        Kind::TypeScript => (
            &[
                ("server.ts", template!("typescript.ts")),
                ("package.json", template!("package.json")),
                ("tsconfig.json", template!("tsconfig.json")),
            ],
            "node",
            vec![format!("{folder}/dist/server.js")],
            Some(format!(
                "npm --prefix {folder} install && npm --prefix {folder} run build"
            )),
        ),
        Kind::Python => (
            &[("server.py", template!("python.py"))],
            if cfg!(windows) { "python" } else { "python3" },
            vec![format!("{folder}/server.py")],
            Some("pip install mcp".to_owned()),
        ),
    };
    if root.join("mcp").is_symlink() {
        return Err(io::Error::other("mcp/ is a link"));
    }
    let target = root.join(&folder);
    if target.symlink_metadata().is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{folder} already exists"),
        ));
    }
    for (file, text) in files {
        let path = target.join(file);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, text.replace("{name}", name))?;
    }
    let server = ServerConfig {
        command: Some(command.to_owned()),
        args,
        ..ServerConfig::default()
    };
    Ok((server, prepare))
}

/// Arguments to try a tool with, from what its schema asks for.
pub fn example(schema: &serde_json::Value) -> serde_json::Value {
    use serde_json::{Value, json};
    let value = |property: &Value| {
        if let Some(first) = property.get("enum").and_then(|e| e.get(0)) {
            return first.clone();
        }
        match property.get("type").and_then(Value::as_str) {
            Some("integer" | "number") => json!(1),
            Some("boolean") => json!(true),
            Some("array") => json!([]),
            Some("object") => json!({}),
            _ => json!("teste"),
        }
    };
    let properties = schema.get("properties").and_then(Value::as_object);
    let arguments = properties
        .into_iter()
        .flatten()
        .map(|(name, property)| (name.clone(), value(property)))
        .collect();
    Value::Object(arguments)
}
