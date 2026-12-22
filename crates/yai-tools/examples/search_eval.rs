//! Top-10 hit rate and indexing time of the `search` tool over labelled queries.
//! `cargo run --release -p yai-tools --example search_eval -- queries.json A=dir B=dir`

use std::collections::HashMap;
use std::time::Instant;

use serde_json::json;
use yai_tools::{Workspace, run};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let queries: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(args.next().ok_or("queries file")?)?)?;
    let mut repos = HashMap::new();
    for arg in args {
        let (name, root) = arg.split_once('=').ok_or("name=folder")?;
        let workspace = Workspace::new(root.into());
        let lines: usize = workspace
            .files(20_000)
            .iter()
            .filter_map(|path| std::fs::read_to_string(std::path::Path::new(root).join(path)).ok())
            .map(|text| text.lines().count())
            .sum();
        for turn in ["first search", "next search"] {
            let started = Instant::now();
            run(&workspace, "search", &json!({"query": "configuration"})).map_err(|e| e.0)?;
            println!("{name}: {lines} lines, {turn} in {:?}", started.elapsed());
        }
        repos.insert(name.to_owned(), workspace);
    }
    let (mut hits, mut total) = (0, 0);
    for query in &queries {
        let workspace = repos
            .get(query["repo"].as_str().unwrap_or_default())
            .ok_or("unknown repository")?;
        let out = run(workspace, "search", &json!({"query": query["query"]})).map_err(|e| e.0)?;
        let found = |file: &serde_json::Value| {
            let start = format!("{}:", file.as_str().unwrap_or_default());
            out.lines().any(|line| line.starts_with(&start))
        };
        total += 1;
        match query["files"]
            .as_array()
            .is_some_and(|files| files.iter().any(found))
        {
            true => hits += 1,
            false => println!("miss {} {}", query["repo"], query["query"]),
        }
    }
    println!("hits {hits}/{total}");
    Ok(())
}
