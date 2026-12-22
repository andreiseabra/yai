//! The examples shipped with the project are read as the user's would be.

use std::path::PathBuf;

use serde_json::Value;
use yai_ext::agents::Agents;
use yai_ext::skills::Skills;

fn examples() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

#[test]
fn the_examples_are_valid() {
    let agents = Agents::discover(&[(examples().join("agents"), None)]);
    assert!(agents.names().contains(&"tradutor"), "{:?}", agents.names());
    let skills = Skills::discover(&[(examples().join("skills"), None)]);
    assert!(skills.list_in(true).contains("notas-de-versao"));
    let text = std::fs::read_to_string(examples().join("hooks/settings.json")).expect("hooks");
    let settings: Value = serde_json::from_str(&text).expect("json");
    let hooks = yai_ext::hooks::declared(&settings).expect("declared");
    assert_eq!(hooks.len(), 1);
    let servers = yai_mcp::read(&examples().join("mcp/mcp.json")).expect("mcp.json");
    assert!(servers.contains_key("exemplo"));
}
