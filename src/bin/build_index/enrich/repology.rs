//! `pacman`, `apk`, and `scoop` commands from Repology.

use crate::http::{lookup, Lookup, TIME_BUDGET};
use crate::state::Lookups;
use clidex::model::Tool;
use serde_json::Value;
use std::time::{Duration, Instant};

/// Repology asks for at most one request per second.
const PACE: Duration = Duration::from_millis(1_100);
const BUDGET: usize = 600;

/// Repology repository, key in `Tool::install`, and install command.
const REPOSITORIES: &[(&str, &str, &str)] = &[
    ("arch", "pacman", "pacman -S"),
    ("alpine_edge", "apk", "apk add"),
    ("scoop", "scoop", "scoop install"),
];

pub(crate) fn homebrew_formula(tool: &Tool) -> Option<&str> {
    let formula = tool.install.get("brew")?.strip_prefix("brew install ")?;
    (!formula.starts_with('-') && !formula.contains([' ', '/'])).then_some(formula)
}

/// Package names per repository. The Repology project must contain the exact
/// Homebrew formula the tool uses, which ties it to this tool instead of to
/// another package with the same name.
pub(crate) fn digest(formula: &str, packages: &[Value]) -> Option<Value> {
    let same_project = packages.iter().any(|package| {
        package["repo"] == "homebrew" && package["srcname"].as_str() == Some(formula)
    });
    if !same_project {
        return None;
    }
    let names = |repository: &str| -> Vec<&str> {
        let mut names: Vec<&str> = packages
            .iter()
            .filter(|package| package["repo"] == repository)
            .filter_map(|package| package["binname"].as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    };
    Some(
        REPOSITORIES
            .iter()
            .map(|(repository, manager, _)| ((*manager).to_owned(), names(repository).into()))
            .collect::<serde_json::Map<String, Value>>()
            .into(),
    )
}

/// Seed the lookups from an index published before the state file existed, so
/// commands collected over weeks of rate-limited requests are not lost.
pub(crate) fn seed(previous: &[Tool], lookups: &mut Lookups) {
    if !lookups.0.is_empty() {
        return;
    }
    for tool in previous {
        let (Some(formula), Some(at)) = (homebrew_formula(tool), tool.repology_fetched_at) else {
            continue;
        };
        let names: serde_json::Map<String, Value> = REPOSITORIES
            .iter()
            .filter_map(|(_, manager, command)| {
                let name = tool.install.get(*manager)?.strip_prefix(command)?.trim();
                Some(((*manager).to_owned(), vec![name].into()))
            })
            .collect();
        lookups.record(formula, at, Some(names.into()));
    }
}

pub(crate) async fn refresh(
    client: &reqwest::Client,
    tools: &[Tool],
    lookups: &mut Lookups,
    now: u64,
) {
    let keys: Vec<String> = tools
        .iter()
        .filter_map(|tool| homebrew_formula(tool).map(String::from))
        .collect();
    lookups.retain_keys(&keys);
    let due = lookups.due(&keys, now, BUDGET);
    let started = Instant::now();
    let mut looked_up = 0;
    for formula in &due {
        if started.elapsed() > TIME_BUDGET {
            break;
        }
        looked_up += 1;
        let url = format!("https://repology.org/api/v1/project/{formula}");
        match lookup(client, &url).await {
            Lookup::Found(Value::Array(packages)) => {
                lookups.record(formula, now, digest(formula, &packages));
            }
            Lookup::Missing => lookups.record(formula, now, None),
            Lookup::Found(_) | Lookup::Failed => lookups.record_failure(formula, now),
            Lookup::RateLimited => {
                println!("::warning title=Enrichment::Repology is rate limiting");
                break;
            }
        }
        tokio::time::sleep(PACE).await;
    }
    eprintln!(
        "Repology: {} formulae known, {looked_up} of {} due looked up",
        lookups.0.len(),
        due.len()
    );
}

pub(crate) fn apply(tools: &mut [Tool], lookups: &Lookups) {
    for tool in tools {
        let Some(formula) = homebrew_formula(tool).map(str::to_owned) else {
            continue;
        };
        tool.repology_fetched_at = lookups.0.get(&formula).and_then(|entry| entry.checked_at);
        let Some(data) = lookups.data(&formula) else {
            continue;
        };
        for (_, manager, command) in REPOSITORIES {
            let package = data[*manager]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .find(|name| *name == formula || Some(*name) == tool.binary.as_deref());
            if let Some(package) = package {
                tool.install
                    .insert((*manager).to_owned(), format!("{command} {package}"));
            }
        }
    }
}
