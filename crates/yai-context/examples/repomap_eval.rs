//! Top-10 hit rate of the repository map over labelled queries.
//! `cargo run --release -p yai-context --example repomap_eval -- queries.json A=dir B=dir`

use std::collections::HashMap;
use std::time::Instant;

use yai_context::RepoMap;

#[derive(serde::Deserialize)]
struct Query {
    repo: String,
    query: String,
    files: Vec<String>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let file = args.next().ok_or("queries file")?;
    let queries: Vec<Query> = serde_json::from_slice(&std::fs::read(file)?)?;
    let mut maps = HashMap::new();
    for arg in args {
        let (name, root) = arg.split_once('=').ok_or("name=folder")?;
        let mut map = RepoMap::default();
        let started = Instant::now();
        let parsed = map.update(std::path::Path::new(root), &|_| true);
        println!("{name}: {parsed} files in {:?}", started.elapsed());
        maps.insert(name.to_owned(), map);
    }
    // Every other query of each repository is kept out of any tuning.
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let mut score = [[0usize; 2]; 2];
    for query in &queries {
        let map = maps.get(&query.repo).ok_or("unknown repository")?;
        let n = seen.entry(&query.repo).or_default();
        let half = *n % 2;
        *n += 1;
        let top: Vec<&str> = map
            .rank(&query.query, &[])
            .iter()
            .take(10)
            .map(|f| f.path)
            .collect();
        let hit = query.files.iter().any(|f| top.contains(&f.as_str()));
        score[half][0] += usize::from(hit);
        score[half][1] += 1;
        if !hit {
            println!("miss {} {} -> {:?}", query.repo, query.query, query.files);
        }
    }
    let [[a, n], [b, m]] = score;
    println!("tuning {a}/{n}, held out {b}/{m}, all {}/{}", a + b, n + m);
    Ok(())
}
