//! What Yai offers to other programs over MCP (`docs/plano/04-agente.md`
//! §9.3): reading the folder, under the same rules as the agent. Nothing that
//! changes it.

use std::path::Path;

use serde_json::{Value, json};
use yai_context::RepoMap;
use yai_protocol::{PermissionMode, PermissionRule, SessionOpts, ToolDefinition};

use crate::{CoreError, agent::Project};

const READS: [&str; 5] = ["read_file", "list_dir", "glob", "grep", "search"];
/// Of the repository map, in tokens.
const MAP: usize = 2_000;

#[derive(Clone)]
pub struct Exposed(std::sync::Arc<Project>);

impl Exposed {
    pub fn open(folder: &Path, home: &Path) -> Result<Self, CoreError> {
        let opts = SessionOpts {
            workspace: folder.to_string_lossy().into_owned(),
            // Nobody to ask: what would is refused.
            mode: PermissionMode::DontAsk,
            ..SessionOpts::default()
        };
        // Clients start servers in odd places: not all of a home or a disk.
        let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
        let root = real(folder);
        let wide = std::env::home_dir().is_some_and(|user| real(&user).starts_with(&root));
        if wide || root.parent().is_none() {
            return Err(CoreError::Project(
                "start it inside a project, not in the home folder or above".into(),
            ));
        }
        let project = Project::open(&opts, Some(home))?;
        project.unattended();
        Ok(Self(std::sync::Arc::new(project)))
    }

    pub fn tools(&self) -> Vec<ToolDefinition> {
        let mut tools: Vec<_> = yai_tools::definitions()
            .into_iter()
            .filter(|tool| READS.contains(&tool.name.as_str()))
            .collect();
        tools.push(ToolDefinition {
            name: "repo_map".into(),
            description: "The most important files and signatures of the repository.".into(),
            input_schema: json!({"type": "object", "properties": {
                "focus": {"type": "string", "description": "What you are looking for."}},
                "additionalProperties": false}),
            default_permission: PermissionRule::Allow,
        });
        tools
    }

    pub async fn call(&self, name: String, args: Value) -> Result<String, String> {
        if name != "repo_map" && !READS.contains(&name.as_str()) {
            return Err("there is no such tool".into());
        }
        let project = self.0.clone();
        tokio::task::spawn_blocking(move || {
            if name == "repo_map" {
                let focus = args["focus"].as_str().unwrap_or_default();
                let mut map = RepoMap::default();
                map.update(project.root(), &|path| !project.denies_read(path));
                return Ok(map.render(focus, &[], MAP));
            }
            if project.judge(&name, &args) != PermissionRule::Allow {
                return Err("not allowed by the permission rules".into());
            }
            project.read(&name, &args)
        })
        .await
        .map_err(|_| "the tool stopped unexpectedly".to_owned())?
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[tokio::test]
    async fn only_reading_is_offered_and_the_rules_hold() {
        let base = std::env::temp_dir().join(format!("yai-serve-{}", std::process::id()));
        let (root, home) = (base.join("project"), base.join("yai"));
        fs::create_dir_all(&root).expect("dir");
        fs::create_dir_all(&home).expect("dir");
        fs::write(root.join("lib.rs"), "pub fn answer() -> u8 { 42 }\n").expect("write");
        fs::write(root.join("secret.txt"), "hunter2\n").expect("write");
        fs::write(
            home.join("settings.json"),
            r#"{"permissions":{"deny":["Read(secret.txt)"]}}"#,
        )
        .expect("write");
        let exposed = Exposed::open(&root, &home).expect("open");
        let names: Vec<_> = exposed.tools().into_iter().map(|t| t.name).collect();
        assert!(
            names.contains(&"repo_map".to_owned()) && !names.contains(&"write_file".to_owned())
        );
        let call = |name: &str, args| exposed.call(name.into(), args);
        let read = call("read_file", json!({"path": "lib.rs"}))
            .await
            .expect("read");
        assert!(read.contains("answer"));
        let map = call("repo_map", json!({})).await.expect("map");
        assert!(map.contains("answer") && !map.contains("hunter2"), "{map}");
        assert!(
            call("read_file", json!({"path": "secret.txt"}))
                .await
                .is_err()
        );
        assert!(
            call("read_file", json!({"path": "../yai/settings.json"}))
                .await
                .is_err()
        );
        let write = json!({"path": "x", "content": ""});
        assert!(call("write_file", write).await.is_err());
        // What would ask is refused, searches included.
        fs::write(root.join(".env"), "PASSWORD=hunter2\n").expect("write");
        fs::write(
            home.join("settings.json"),
            r#"{"permissions":{"ask":["Read(.env)"]}}"#,
        )
        .expect("write");
        let exposed = Exposed::open(&root, &home).expect("open");
        let call = |name: &str, args| exposed.call(name.into(), args);
        assert!(call("read_file", json!({"path": ".env"})).await.is_err());
        let found = call("grep", json!({"pattern": "PASSWORD"})).await;
        assert!(!format!("{found:?}").contains("hunter2"), "{found:?}");
        let user = std::env::home_dir().expect("home");
        assert!(Exposed::open(&user, &home).is_err());
    }
}
