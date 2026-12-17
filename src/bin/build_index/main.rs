//! Builds the published index: collect candidates from every source, merge them
//! into tools, enrich the tools, and refuse to publish a broken result.
//!
//! Usage: `build_index [index.yaml [previous-index.yaml]]`

mod candidate;
mod classify;
mod enrich;
mod http;
mod links;
mod merge;
mod sources;
mod state;

use clidex::model::{Index, Tool};
use enrich::registries::Registry;
use enrich::{github, llms_txt, registries, repology, tldr};
use state::State;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Refuse to publish an index that lost more than this share of its tools.
const MAX_SHRINK_PERCENT: usize = 10;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let output = match args.next() {
        Some(path) => PathBuf::from(path),
        None => {
            let directory = clidex::config::clidex_dir()?;
            std::fs::create_dir_all(&directory)?;
            directory.join("index.yaml")
        }
    };
    let previous = match args.next() {
        Some(path) => load_tools(Path::new(&path))?,
        None => Vec::new(),
    };
    let state_path = output.with_file_name("collect-state.json");
    let mut state = State::load(&state_path)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let client = http::client()?;

    let candidates = sources::collect(&client, &mut state, now).await?;
    let token = std::env::var("GITHUB_TOKEN").ok();
    let mut repositories = state.lookups.remove("github").unwrap_or_default();
    github::refresh(
        &client,
        token.as_deref().filter(|token| !token.is_empty()),
        candidates.iter().filter_map(|c| c.repo.as_deref()),
        &mut repositories,
        now,
    )
    .await?;
    let repos = github::Repos::from_lookups(&repositories);
    state.lookups.insert("github".into(), repositories);

    let mut tools = merge::merge(candidates, &repos);
    eprintln!("Merged into {} tools", tools.len());
    enrich(&client, &mut tools, &previous, &repos, &mut state, now).await;
    let tools = merge::names_before_commands(tools);

    check_size(tools.len(), previous.len())?;
    let index = Index {
        version: 1,
        generated: timestamp()?,
        tools,
    };
    clidex::index::save_index(&index, &output)?;
    state.save(&state_path)?;
    #[cfg(feature = "semantic")]
    save_embeddings(&index, &output)?;
    report(&index.tools);
    eprintln!("Index saved to {}", output.display());
    Ok(())
}

/// Registries are independent and mostly wait on rate limits, so they run
/// together. Each reads the tools as merged; results are applied afterwards.
async fn enrich(
    client: &reqwest::Client,
    tools: &mut [Tool],
    previous: &[Tool],
    repos: &github::Repos,
    state: &mut State,
    now: u64,
) {
    let mut take = |name: &str| state.lookups.remove(name).unwrap_or_default();
    let (mut crates, mut npm, mut pypi) = (
        take(Registry::CratesIo.name()),
        take(Registry::Npm.name()),
        take(Registry::Pypi.name()),
    );
    let (mut repology, mut llms) = (take("repology"), take("llms.txt"));
    repology::seed(previous, &mut repology);
    // For trying out admission and merge rules without waiting on rate limits.
    if std::env::var_os("SKIP_LOOKUPS").is_none() {
        tokio::join!(
            registries::refresh(Registry::CratesIo, client, tools, repos, &mut crates, now),
            registries::refresh(Registry::Npm, client, tools, repos, &mut npm, now),
            registries::refresh(Registry::Pypi, client, tools, repos, &mut pypi, now),
            repology::refresh(client, tools, &mut repology, now),
            llms_txt::refresh(client, tools, &mut llms, now),
        );
    }
    registries::apply(Registry::CratesIo, tools, repos, &crates);
    registries::apply(Registry::Npm, tools, repos, &npm);
    registries::apply(Registry::Pypi, tools, repos, &pypi);
    repology::apply(tools, &repology);
    llms_txt::apply(tools, &llms);
    if let Some(pages) = std::env::var_os("TLDR_PAGES_DIR") {
        let matched = tldr::enrich_with_tldr(tools, Path::new(&pages));
        eprintln!("tldr: examples for {matched} tools");
    }
    for (name, lookups) in [
        (Registry::CratesIo.name(), crates),
        (Registry::Npm.name(), npm),
        (Registry::Pypi.name(), pypi),
        ("repology", repology),
        ("llms.txt", llms),
    ] {
        state.lookups.insert(name.to_owned(), lookups);
    }
}

fn load_tools(path: &Path) -> Result<Vec<Tool>, String> {
    let content =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let index: Index =
        serde_norway::from_str(&content).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(index.tools)
}

fn check_size(tools: usize, previous: usize) -> Result<(), String> {
    let allowed = std::env::var_os("ALLOW_INDEX_SHRINK").is_some();
    if !allowed && tools * 100 < previous * (100 - MAX_SHRINK_PERCENT) {
        return Err(format!(
            "the index would shrink from {previous} to {tools} tools; set ALLOW_INDEX_SHRINK=1 if that is intended"
        ));
    }
    Ok(())
}

#[cfg(feature = "semantic")]
fn save_embeddings(index: &Index, output: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let model = model2vec_rs::model::StaticModel::from_pretrained(
        clidex::semantic::MODEL_ID,
        None,
        None,
        None,
    )?;
    let texts: Vec<_> = index
        .tools
        .iter()
        .map(clidex::semantic::embedding_text)
        .collect();
    let embeddings = model.encode(&texts);
    let path = output.with_extension("embeddings.bin");
    clidex::semantic::save_tool_embeddings(&embeddings, &index.tools, &path)?;
    Ok(())
}

fn report(tools: &[Tool]) {
    let count = |predicate: fn(&Tool) -> bool| tools.iter().filter(|tool| predicate(tool)).count();
    eprintln!("Tools: {}", tools.len());
    eprintln!(
        "  with install command: {}",
        count(|t| !t.install.is_empty())
    );
    eprintln!("  with binary: {}", count(|t| t.binary.is_some()));
    eprintln!("  with stars: {}", count(|t| t.stars.is_some()));
    eprintln!("  with examples: {}", count(|t| !t.examples.is_empty()));
    eprintln!("  with docs: {}", count(|t| t.links.docs.is_some()));
    eprintln!("  with llms.txt: {}", count(|t| t.links.llms_txt.is_some()));
    let mut managers: BTreeMap<&str, usize> = BTreeMap::new();
    for manager in tools.iter().flat_map(|tool| tool.install.keys()) {
        *managers.entry(manager).or_default() += 1;
    }
    eprintln!("  install managers: {managers:?}");
}

fn timestamp() -> Result<String, String> {
    let output = std::process::Command::new("date")
        .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .map_err(|error| format!("date: {error}"))?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
