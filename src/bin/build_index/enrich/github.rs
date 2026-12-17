//! Repository facts from the GitHub GraphQL API, a hundred repositories per
//! request. Renamed repositories resolve to their current name, which lets
//! sources that still use the old one merge.

use crate::links::parse_github_repo;
use crate::state::Lookups;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::time::Duration;

const GRAPHQL_URL: &str = "https://api.github.com/graphql";
const BATCH: usize = 100;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct RepoInfo {
    /// Current `Owner/name`, with GitHub's capitalization.
    pub(crate) full_name: String,
    pub(crate) stars: u64,
    pub(crate) pushed_at: Option<String>,
    pub(crate) homepage: Option<String>,
    pub(crate) language: Option<String>,
    pub(crate) fetched_at: u64,
}

/// Repository lookups keyed by lowercase `owner/name` as sources spell it.
pub(crate) struct Repos(std::collections::HashMap<String, Option<RepoInfo>>);

pub(crate) fn repo_key(url: &str) -> Option<String> {
    parse_github_repo(url).map(|(owner, name)| format!("{owner}/{name}"))
}

impl Repos {
    pub(crate) fn from_lookups(lookups: &Lookups) -> Self {
        let mut repos = std::collections::HashMap::new();
        for (key, entry) in &lookups.0 {
            let info: Option<RepoInfo> = entry
                .data
                .clone()
                .and_then(|data| serde_json::from_value(data).ok());
            if let Some(info) = &info {
                repos.insert(info.full_name.to_lowercase(), Some(info.clone()));
            }
            if info.is_some() || entry.checked_at.is_some() {
                repos.insert(key.clone(), info);
            }
        }
        Self(repos)
    }

    /// The current key of a repository URL, or `None` when the repository is
    /// known to be gone. A repository that was never resolved keeps its key.
    pub(crate) fn canonical(&self, url: &str) -> Option<String> {
        let key = repo_key(url)?;
        match self.0.get(&key) {
            Some(Some(info)) => Some(info.full_name.to_lowercase()),
            Some(None) => None,
            None => Some(key),
        }
    }

    pub(crate) fn info(&self, key: &str) -> Option<&RepoInfo> {
        self.0.get(key)?.as_ref()
    }

    pub(crate) fn url(&self, key: &str) -> String {
        let name = self.info(key).map_or(key, |info| &info.full_name);
        format!("https://github.com/{name}")
    }
}

/// Refresh every repository. A failed batch keeps its previous facts.
pub(crate) async fn refresh(
    client: &reqwest::Client,
    token: Option<&str>,
    urls: impl Iterator<Item = &str>,
    lookups: &mut Lookups,
    now: u64,
) -> Result<(), String> {
    let keys: Vec<String> = urls
        .filter_map(repo_key)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    lookups.retain_keys(&keys);
    let Some(token) = token else {
        println!(
            "::warning title=GitHub::GITHUB_TOKEN is not set; keeping earlier repository data"
        );
        return Ok(());
    };
    let mut failed = 0;
    for batch in keys.chunks(BATCH) {
        let mut answer = query(client, token, batch).await;
        for _ in 0..2 {
            if answer.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_secs(10)).await;
            answer = query(client, token, batch).await;
        }
        match answer {
            Ok(body) => record(&body, batch, lookups, now),
            Err(error) => {
                eprintln!("GitHub batch failed: {error}");
                failed += batch.len();
            }
        }
    }
    eprintln!(
        "GitHub: {} repositories, {failed} not refreshed",
        keys.len()
    );
    if failed > 0 {
        println!("::warning title=GitHub::{failed} repositories kept earlier data");
    }
    let known = keys
        .iter()
        .filter(|key| lookups.data(key).is_some())
        .count();
    if known * 10 < keys.len() * 8 {
        return Err(format!(
            "GitHub data is known for only {known} of {} repositories",
            keys.len()
        ));
    }
    Ok(())
}

async fn query(client: &reqwest::Client, token: &str, batch: &[String]) -> Result<Value, String> {
    let fields = "nameWithOwner stargazerCount pushedAt homepageUrl primaryLanguage{name}";
    let selections: String = batch
        .iter()
        .enumerate()
        .filter_map(|(index, key)| {
            let (owner, name) = key.split_once('/')?;
            let (owner, name) = (Value::from(owner), Value::from(name));
            Some(format!(
                "r{index}:repository(owner:{owner},name:{name}){{{fields}}} "
            ))
        })
        .collect();
    let body: Value = client
        .post(GRAPHQL_URL)
        .bearer_auth(token)
        .json(&serde_json::json!({ "query": format!("{{{selections}}}") }))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| error.to_string())?
        .json()
        .await
        .map_err(|error| error.to_string())?;
    if body["data"].is_object() {
        Ok(body)
    } else {
        Err(body["errors"].to_string())
    }
}

/// A null repository is gone only when GitHub says NOT_FOUND; other errors,
/// such as a timeout on one field, prove nothing.
pub(crate) fn record(body: &Value, batch: &[String], lookups: &mut Lookups, now: u64) {
    let missing: BTreeSet<&str> = body["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|error| error["type"] == "NOT_FOUND")
        .filter_map(|error| error["path"][0].as_str())
        .collect();
    for (index, key) in batch.iter().enumerate() {
        let alias = format!("r{index}");
        let repo = &body["data"][&alias];
        if let Some(full_name) = repo["nameWithOwner"].as_str() {
            let text = |value: &Value| value.as_str().filter(|s| !s.is_empty()).map(String::from);
            let info = RepoInfo {
                full_name: full_name.to_owned(),
                stars: repo["stargazerCount"].as_u64().unwrap_or(0),
                pushed_at: text(&repo["pushedAt"]),
                homepage: text(&repo["homepageUrl"])
                    .filter(|url| url.starts_with("http") && repo_key(url).is_none()),
                language: text(&repo["primaryLanguage"]["name"]),
                fetched_at: now,
            };
            lookups.record(key, now, serde_json::to_value(info).ok());
        } else if missing.contains(alias.as_str()) {
            lookups.record(key, now, None);
        } else {
            lookups.record_failure(key, now);
        }
    }
}
