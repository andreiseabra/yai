//! `mcp.json`, in the format other programs use.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// A configuration is a few lines; anything larger is not one.
const MAX_FILE: u64 = 256 * 1024;
/// What the model's tool names may have.
const NAME: usize = 64;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerConfig {
    /// A program spoken to over its input and output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// Or a server over HTTP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
}

#[derive(Debug)]
pub struct ConfigError(pub String);

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}

fn failed(path: &Path, what: impl std::fmt::Display) -> ConfigError {
    ConfigError(format!("{}: {what}", path.display()))
}

/// Server names go into tool names, between `__`.
fn valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && !name.contains("__")
        && !name.ends_with('_')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// `mcp__<server>__<tool>`, or nothing when the tool's name cannot be one.
pub fn tool_name(server: &str, tool: &str) -> Option<String> {
    let plain = !tool.is_empty()
        && tool
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let name = format!("mcp__{server}__{tool}");
    (plain && name.len() <= NAME).then_some(name)
}

fn document(path: &Path) -> Result<Map<String, Value>, ConfigError> {
    let file = match fs::File::open(path) {
        Ok(file) if file.metadata().is_ok_and(|m| m.is_file()) => file,
        Ok(_) => return Err(failed(path, "not a file")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(error) => return Err(failed(path, error)),
    };
    let mut text = String::new();
    file.take(MAX_FILE)
        .read_to_string(&mut text)
        .map_err(|error| failed(path, error))?;
    match serde_json::from_str(&text) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(failed(path, "not a JSON object")),
        Err(error) => Err(failed(path, error)),
    }
}

/// The servers of one file; a missing file has none.
pub fn read(path: &Path) -> Result<BTreeMap<String, ServerConfig>, ConfigError> {
    let mut document = document(path)?;
    let Some(servers) = document.remove("mcpServers") else {
        return Ok(BTreeMap::new());
    };
    let servers: BTreeMap<String, ServerConfig> =
        serde_json::from_value(servers).map_err(|error| failed(path, error))?;
    for (name, server) in &servers {
        if !valid(name) {
            return Err(failed(path, format!("`{name}` is not a server name")));
        }
        if server.command.is_some() == server.url.is_some() {
            return Err(failed(path, format!("`{name}` needs `command` or `url`")));
        }
    }
    Ok(servers)
}

fn write(path: &Path, document: &Map<String, Value>) -> Result<(), ConfigError> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|error| failed(path, error))?;
    }
    let text = serde_json::to_string_pretty(document).map_err(|error| failed(path, error))?;
    let link = |path: &Path| path.symlink_metadata().is_ok_and(|m| m.is_symlink());
    if link(path) || path.parent().is_some_and(link) {
        return Err(failed(path, "it is a link"));
    }
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    // Never through something left in its place.
    let _ = fs::remove_file(&temporary);
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .and_then(|mut file| file.write_all((text + "\n").as_bytes()))
        .map_err(|error| failed(path, error))?;
    fs::rename(&temporary, path).map_err(|error| failed(path, error))
}

pub fn add(path: &Path, name: &str, server: &ServerConfig) -> Result<(), ConfigError> {
    if !valid(name) {
        return Err(failed(path, format!("`{name}` is not a server name")));
    }
    if read(path)?.contains_key(name) {
        return Err(failed(path, format!("`{name}` is already there")));
    }
    let mut document = document(path)?;
    let servers = document.entry("mcpServers").or_insert_with(|| json!({}));
    let server = serde_json::to_value(server).map_err(|error| failed(path, error))?;
    servers[name] = server;
    write(path, &document)
}

/// Returns whether there was one.
pub fn remove(path: &Path, name: &str) -> Result<bool, ConfigError> {
    let mut document = document(path)?;
    let removed = document
        .get_mut("mcpServers")
        .and_then(Value::as_object_mut)
        .and_then(|servers| servers.remove(name))
        .is_some();
    if removed {
        write(path, &document)?;
    }
    Ok(removed)
}
