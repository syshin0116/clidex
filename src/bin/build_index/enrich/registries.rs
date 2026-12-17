use crate::links::{same_repository, set_docs};
use clidex::model::Tool;
use std::collections::HashMap;

pub(crate) fn crate_binary(data: &serde_json::Value) -> Option<String> {
    let version = data["crate"]["max_stable_version"]
        .as_str()
        .or_else(|| data["crate"]["max_version"].as_str())?;
    data["versions"]
        .as_array()?
        .iter()
        .find(|v| v["num"] == version)?["bin_names"]
        .as_array()?
        .iter()
        .find_map(|name| name.as_str().filter(|s| !s.is_empty()).map(String::from))
}

pub(crate) fn npm_binary(data: &serde_json::Value) -> Option<String> {
    match &data["bin"] {
        serde_json::Value::String(path) if !path.is_empty() => {
            data["name"].as_str()?.rsplit('/').next().map(String::from)
        }
        serde_json::Value::Object(bins) => bins
            .iter()
            .find(|(name, path)| !name.is_empty() && path.as_str().is_some_and(|s| !s.is_empty()))
            .map(|(name, _)| name.clone()),
        _ => None,
    }
}

pub(crate) fn npm_repository(data: &serde_json::Value) -> Option<&str> {
    data["repository"]["url"]
        .as_str()
        .or_else(|| data["repository"].as_str())
}

/// Enrich tools with crates.io install commands
/// Checks if tool name (or known crate name) exists on crates.io and has a binary target
pub(crate) async fn enrich_with_crates_io(
    tools: &mut [Tool],
    client: &reqwest::Client,
    max_requests: usize,
) {
    // Map of tool names to their crate names (when different)
    let crate_overrides: HashMap<&str, &str> = [
        ("ripgrep", "ripgrep"),
        ("fd", "fd-find"),
        ("bat", "bat"),
        ("dust", "du-dust"),
        ("bottom", "bottom"),
        ("procs", "procs"),
        ("tokei", "tokei"),
        ("hyperfine", "hyperfine"),
        ("delta", "git-delta"),
        ("zoxide", "zoxide"),
        ("eza", "eza"),
        ("sd", "sd"),
        ("choose", "choose"),
        ("grex", "grex"),
        ("tealdeer", "tealdeer"),
        ("starship", "starship"),
        ("zellij", "zellij"),
        ("nushell", "nu"),
        ("helix", "helix-term"),
        ("gitui", "gitui"),
        ("broot", "broot"),
        ("xh", "xh"),
        ("dog", "dog"),
        ("lsd", "lsd"),
        ("bandwhich", "bandwhich"),
        ("diskonaut", "diskonaut"),
        ("xsv", "xsv"),
    ]
    .iter()
    .copied()
    .collect();

    let mut requests_made = 0;
    let mut found = 0;

    let mut candidates: Vec<_> = tools.iter_mut().collect();
    candidates.sort_by_key(|tool| !crate_overrides.contains_key(tool.name.to_lowercase().as_str()));
    for tool in candidates {
        if requests_made >= max_requests {
            break;
        }

        // Skip if already has cargo install
        if tool.install.contains_key("cargo") {
            continue;
        }

        // Determine crate name to look up
        let tool_lower = tool.name.to_lowercase();
        let crate_name = crate_overrides
            .get(tool_lower.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| tool_lower.clone());

        let api_url = format!("https://crates.io/api/v1/crates/{}", crate_name);
        requests_made += 1;

        match client
            .get(&api_url)
            .header(
                "User-Agent",
                "clidex-build/0.1 (https://github.com/syshin0116/clidex)",
            )
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    if let Some(binary) = crate_binary(&json) {
                        if same_repository(
                            tool.links.repo.as_deref(),
                            json["crate"]["repository"].as_str(),
                        ) {
                            tool.install.insert(
                                "cargo".to_string(),
                                format!("cargo install {}", crate_name),
                            );
                            tool.binary.get_or_insert(binary);
                            set_docs(tool, json["crate"]["documentation"].as_str());
                            found += 1;
                        }
                    }
                }
            }
            Ok(resp) if resp.status().as_u16() == 429 => {
                eprintln!("crates.io: rate limited after {} requests", requests_made);
                break;
            }
            _ => {}
        }

        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;
    }

    eprintln!(
        "crates.io: checked {} tools, added cargo install for {}",
        requests_made, found
    );
}

/// Enrich tools with npm install commands
/// Checks if tool name exists on npm and has a bin field
pub(crate) async fn enrich_with_npm(
    tools: &mut [Tool],
    client: &reqwest::Client,
    max_requests: usize,
) {
    // Map of tool names to npm package names (when different)
    let npm_overrides: HashMap<&str, &str> = [
        ("tldr", "tldr"),
        ("trash-cli", "trash-cli"),
        ("empty-trash-cli", "empty-trash-cli"),
        ("np", "np"),
        ("npm-name-cli", "npm-name-cli"),
        ("speed-test", "speed-test"),
        ("emoj", "emoj"),
        ("pageres-cli", "pageres-cli"),
        ("vtop", "vtop"),
        ("tmpin", "tmpin"),
        ("cpy-cli", "cpy-cli"),
        ("clipboard-cli", "clipboard-cli"),
        ("live-server", "live-server"),
        ("strip-json-comments-cli", "strip-json-comments-cli"),
        ("is-online-cli", "is-online-cli"),
        ("is-up-cli", "is-up-cli"),
        ("public-ip-cli", "public-ip-cli"),
        ("pen.md", "pen.md"),
        ("gist-cli", "gist-cli"),
        ("diff2html-cli", "diff2html-cli"),
    ]
    .iter()
    .copied()
    .collect();

    let mut requests_made = 0;
    let mut found = 0;

    for tool in tools.iter_mut() {
        if requests_made >= max_requests {
            break;
        }

        // Skip if already has npm install
        if tool.install.contains_key("npm") {
            continue;
        }

        let tool_lower = tool.name.to_lowercase();
        let pkg_name = npm_overrides
            .get(tool_lower.as_str())
            .map(|s| s.to_string());

        // Only check known npm packages or tools from npm-heavy categories
        let should_check = pkg_name.is_some()
            || tool
                .links
                .repo
                .as_deref()
                .map(|r| r.contains("npmjs.com"))
                .unwrap_or(false)
            || tool
                .links
                .homepage
                .as_deref()
                .map(|h| h.contains("npmjs.com"))
                .unwrap_or(false);

        if !should_check {
            continue;
        }

        let pkg = pkg_name.unwrap_or_else(|| tool_lower.clone());
        let api_url = format!("https://registry.npmjs.org/{}/latest", pkg);
        requests_made += 1;

        match client
            .get(&api_url)
            .header("User-Agent", "clidex-build/0.1")
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    if let Some(binary) = npm_binary(&json) {
                        if same_repository(tool.links.repo.as_deref(), npm_repository(&json)) {
                            tool.install
                                .insert("npm".to_string(), format!("npm install -g {}", pkg));
                            tool.binary.get_or_insert(binary);
                            found += 1;
                        }
                    }
                }
            }
            Ok(resp) if resp.status().as_u16() == 429 => {
                eprintln!("npm: rate limited after {} requests", requests_made);
                break;
            }
            _ => {}
        }

        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;
    }

    eprintln!(
        "npm: checked {} tools, added npm install -g for {}",
        requests_made, found
    );
}
