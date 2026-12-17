use crate::cache::is_cache_fresh;
use crate::links::parse_github_repo;
use clidex::model::{Index, Tool};
use std::collections::HashMap;

pub(crate) fn load_stars_cache(path: &str) -> HashMap<(String, String), Tool> {
    let index: Index = match std::fs::read_to_string(path)
        .ok()
        .and_then(|content| serde_norway::from_str(&content).ok())
    {
        Some(index) => index,
        None => return HashMap::new(),
    };
    index
        .tools
        .into_iter()
        .filter_map(|tool| {
            let repo = parse_github_repo(tool.links.repo.as_deref()?)?;
            tool.stars?;
            Some((repo, tool))
        })
        .collect()
}

/// Fetch GitHub stars for a single tool, returning updated fields
pub(crate) async fn fetch_single_github(
    owner: String,
    repo: String,
    token: Option<String>,
    client: reqwest::Client,
) -> Option<(u64, Option<String>, Option<String>)> {
    let api_url = format!("https://api.github.com/repos/{}/{}", owner, repo);
    let mut req = client
        .get(&api_url)
        .header("User-Agent", "clidex-build/0.1")
        .header("Accept", "application/vnd.github.v3+json");
    if let Some(ref t) = token {
        req = req.header("Authorization", format!("Bearer {}", t));
    }

    match req.send().await {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                let stars = json["stargazers_count"].as_u64();
                let pushed = json["pushed_at"].as_str().map(String::from);
                let homepage = json["homepage"].as_str().and_then(|hp| {
                    if !hp.is_empty() && !hp.starts_with("https://github.com/") {
                        Some(hp.to_string())
                    } else {
                        None
                    }
                });
                return stars.map(|s| (s, pushed, homepage));
            }
            None
        }
        _ => None,
    }
}

/// Enrich tools with GitHub stars using a previous-index cache and parallel fetching.
pub(crate) async fn enrich_with_github(
    tools: &mut [Tool],
    client: &reqwest::Client,
    max_requests: usize,
    stars_cache: &HashMap<(String, String), Tool>,
    cache_max_age_days: u64,
) {
    let token = std::env::var("GITHUB_TOKEN").ok();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut to_fetch = Vec::new();
    for (i, tool) in tools.iter_mut().enumerate() {
        let Some(repo) = tool.links.repo.as_deref().and_then(parse_github_repo) else {
            continue;
        };
        if let Some(cached) = stars_cache.get(&repo) {
            tool.stars = cached.stars;
            tool.last_updated = cached.last_updated.clone();
            tool.github_fetched_at = cached.github_fetched_at;
            if tool.links.homepage.is_none() {
                tool.links.homepage = cached.links.homepage.clone();
            }
        }
        if !is_cache_fresh(tool.github_fetched_at, now, cache_max_age_days)
            && to_fetch.len() < max_requests
        {
            to_fetch.push((i, repo));
        }
    }
    let mut fetched = 0;
    for chunk in to_fetch.chunks(10) {
        let results = futures::future::join_all(chunk.iter().map(|(_, (owner, repo))| {
            fetch_single_github(owner.clone(), repo.clone(), token.clone(), client.clone())
        }))
        .await;
        for (result, (idx, _)) in results.into_iter().zip(chunk) {
            if let Some((stars, pushed, homepage)) = result {
                let tool = &mut tools[*idx];
                tool.stars = Some(stars);
                tool.last_updated = pushed;
                tool.github_fetched_at = Some(now);
                if tool.links.homepage.is_none() {
                    tool.links.homepage = homepage;
                }
                fetched += 1;
            }
        }
    }
    eprintln!(
        "GitHub stars: {} refreshed; cached values retained on failure",
        fetched
    );
}
