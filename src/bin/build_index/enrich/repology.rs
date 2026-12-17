use crate::cache::is_cache_fresh;
use clidex::model::Tool;
use std::collections::HashMap;

/// Install methods added from Repology, keyed like `Tool::install`.
pub(crate) const REPOLOGY_INSTALLS: &[(&str, &str, &str)] = &[
    ("arch", "pacman", "pacman -S"),
    ("alpine_edge", "apk", "apk add"),
    ("scoop", "scoop", "scoop install"),
];

pub(crate) fn homebrew_formula(tool: &Tool) -> Option<&str> {
    let formula = tool.install.get("brew")?.strip_prefix("brew install ")?;
    (!formula.starts_with('-') && !formula.contains(' ')).then_some(formula)
}

/// Map a Repology project to install commands. The project must contain the
/// exact Homebrew formula the tool already uses, which ties the project to
/// this tool instead of to another package with the same name.
pub(crate) fn repology_installs(
    formula: &str,
    binary: Option<&str>,
    packages: &[serde_json::Value],
) -> Option<Vec<(String, String)>> {
    let has_formula = packages.iter().any(|package| {
        package["repo"] == "homebrew" && package["srcname"].as_str() == Some(formula)
    });
    if !has_formula {
        return None;
    }
    let accepted = |name: &str| name == formula || Some(name) == binary;
    let installs = REPOLOGY_INSTALLS
        .iter()
        .filter_map(|(repo, key, command)| {
            packages
                .iter()
                .filter(|package| package["repo"] == *repo)
                .filter_map(|package| package["binname"].as_str())
                .find(|name| accepted(name))
                .map(|name| (key.to_string(), format!("{command} {name}")))
        })
        .collect();
    Some(installs)
}

/// Add pacman, apk, and scoop install commands from Repology for Homebrew
/// formulae. Repology allows about one request per second, so results are
/// cached in the previous index and refreshed after `cache_max_age_days`.
pub(crate) async fn enrich_with_repology(
    tools: &mut [Tool],
    client: &reqwest::Client,
    max_requests: usize,
    previous: &HashMap<String, Tool>,
    cache_max_age_days: u64,
) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut requests = 0;
    let mut refreshed = 0;
    for tool in tools.iter_mut() {
        let Some(formula) = homebrew_formula(tool).map(str::to_owned) else {
            continue;
        };
        if let Some(cached) = previous.get(&tool.name) {
            if homebrew_formula(cached) == Some(formula.as_str()) {
                tool.repology_fetched_at = cached.repology_fetched_at;
                for (_, key, _) in REPOLOGY_INSTALLS {
                    if let Some(command) = cached.install.get(*key) {
                        tool.install
                            .entry(key.to_string())
                            .or_insert_with(|| command.clone());
                    }
                }
            }
        }
        if is_cache_fresh(tool.repology_fetched_at, now, cache_max_age_days)
            || requests >= max_requests
        {
            continue;
        }
        if requests > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
        }
        requests += 1;
        let url = format!("https://repology.org/api/v1/project/{formula}");
        let packages = match client
            .get(&url)
            .header(
                "User-Agent",
                "clidex-index-builder (+https://github.com/syshin0116/clidex)",
            )
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
        {
            Ok(response) => response.json::<Vec<serde_json::Value>>().await.ok(),
            Err(_) => None,
        };
        let Some(packages) = packages else {
            continue;
        };
        if let Some(installs) = repology_installs(&formula, tool.binary.as_deref(), &packages) {
            for (_, key, _) in REPOLOGY_INSTALLS {
                tool.install.remove(*key);
            }
            tool.install.extend(installs);
        }
        tool.repology_fetched_at = Some(now);
        refreshed += 1;
    }
    eprintln!(
        "Repology: {refreshed} refreshed ({requests} requests); cached values kept otherwise"
    );
}
