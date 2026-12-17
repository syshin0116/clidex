mod cache;
mod classify;
mod enrich;
mod links;
mod merge;
mod sources;
#[cfg(test)]
mod tests;

use crate::cache::load_previous_tools;
use crate::enrich::github::{enrich_with_github, load_stars_cache};
use crate::enrich::llms_txt::probe_llms_txt;
use crate::enrich::registries::{enrich_with_crates_io, enrich_with_npm};
use crate::enrich::repology::enrich_with_repology;
use crate::enrich::tldr::enrich_with_tldr;
use crate::merge::deduplicate;
use crate::sources::homebrew::{
    add_homebrew_cli_tools, discover_from_homebrew, discover_from_homebrew_casks,
    enrich_with_homebrew, BrewCask, BrewFormula, BREW_ANALYTICS_URL, HOMEBREW_CASK_URL,
    HOMEBREW_FORMULA_URL,
};
use crate::sources::lists::{
    parse_awesome_cli_apps, parse_toolleeo_csv, AWESOME_CLI_APPS_URL, AWESOME_TUIS_URL,
    MODERN_UNIX_URL, TOOLLEEO_APPS_URL, TOOLLEEO_CATEGORIES_URL,
};
use crate::sources::manual::add_manual_tools;
use crate::sources::registries::{discover_from_crates_io, discover_from_npm, discover_from_pypi};
use clidex::model::Index;
use std::collections::HashMap;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()?;

    // Step 1: Fetch awesome-cli-apps
    eprintln!("Fetching awesome-cli-apps...");
    let awesome_md = client
        .get(AWESOME_CLI_APPS_URL)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    eprintln!("Fetched {} bytes", awesome_md.len());

    let mut tools = parse_awesome_cli_apps(&awesome_md);
    eprintln!("Parsed {} tools from awesome-cli-apps", tools.len());

    // Step 1b: Fetch toolleeo/cli-apps
    eprintln!("Fetching toolleeo/cli-apps...");
    let toolleeo_apps = client
        .get(TOOLLEEO_APPS_URL)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let toolleeo_cats = client
        .get(TOOLLEEO_CATEGORIES_URL)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    eprintln!(
        "Fetched toolleeo: {} bytes apps, {} bytes categories",
        toolleeo_apps.len(),
        toolleeo_cats.len()
    );

    let mut toolleeo_tools = parse_toolleeo_csv(&toolleeo_apps, &toolleeo_cats);
    eprintln!(
        "Parsed {} tools from toolleeo/cli-apps",
        toolleeo_tools.len()
    );

    let toolleeo_limit: Option<usize> = std::env::var("TOOLLEEO_LIMIT")
        .ok()
        .and_then(|s| s.parse().ok());
    if let Some(limit) = toolleeo_limit {
        toolleeo_tools.truncate(limit);
        eprintln!("Capped toolleeo tools to {} (TOOLLEEO_LIMIT)", limit);
    }

    // Merge: only add tools not already present (case-insensitive)
    let existing_names: std::collections::HashSet<String> =
        tools.iter().map(|t| t.name.to_lowercase()).collect();
    let mut toolleeo_added = 0;
    for tool in toolleeo_tools {
        if !existing_names.contains(&tool.name.to_lowercase()) {
            tools.push(tool);
            toolleeo_added += 1;
        }
    }
    eprintln!("Added {} new tools from toolleeo/cli-apps", toolleeo_added);

    // Step 1c: Fetch additional awesome lists
    for (url, source_name) in &[
        (MODERN_UNIX_URL, "modern-unix"),
        (AWESOME_TUIS_URL, "awesome-tuis"),
    ] {
        eprintln!("Fetching {}...", source_name);
        match client.get(*url).send().await {
            Ok(resp) => match resp.text().await {
                Ok(md) => {
                    let extra_tools = parse_awesome_cli_apps(&md);
                    eprintln!("Parsed {} tools from {}", extra_tools.len(), source_name);
                    let existing_names: std::collections::HashSet<String> =
                        tools.iter().map(|t| t.name.to_lowercase()).collect();
                    let mut extra_added = 0;
                    for tool in extra_tools {
                        if !existing_names.contains(&tool.name.to_lowercase()) {
                            tools.push(tool);
                            extra_added += 1;
                        }
                    }
                    eprintln!("Added {} new tools from {}", extra_added, source_name);
                }
                Err(e) => eprintln!("Warning: Failed to read {}: {}", source_name, e),
            },
            Err(e) => eprintln!("Warning: Failed to fetch {}: {}", source_name, e),
        }
    }

    // Step 2: Fetch Homebrew data + enrich + add missing CLI tools
    eprintln!("Fetching Homebrew formula data...");
    let brew_client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()?;
    let brew_resp = brew_client
        .get(HOMEBREW_FORMULA_URL)
        .send()
        .await?
        .error_for_status()?;
    let brew_data: Vec<BrewFormula> = brew_resp.json().await?;
    eprintln!("Fetched {} Homebrew formulae", brew_data.len());

    let before = tools.len();
    add_homebrew_cli_tools(&mut tools, &brew_data);
    eprintln!(
        "Added {} popular CLI tools from Homebrew",
        tools.len() - before
    );

    // Fetch Homebrew analytics
    eprintln!("Fetching Homebrew install-on-request analytics...");
    let brew_analytics: HashMap<String, u64> = match client.get(BREW_ANALYTICS_URL).send().await {
        Ok(resp) => match resp.json::<serde_json::Value>().await {
            Ok(data) => data["items"]
                .as_array()
                .unwrap_or(&vec![])
                .iter()
                .filter_map(|item| {
                    let name = item["formula"].as_str()?;
                    let count = item["count"]
                        .as_str()?
                        .replace(',', "")
                        .parse::<u64>()
                        .ok()?;
                    Some((name.to_string(), count))
                })
                .collect(),
            Err(e) => {
                eprintln!("Warning: Failed to parse analytics: {}", e);
                HashMap::new()
            }
        },
        Err(e) => {
            eprintln!("Warning: Failed to fetch analytics: {}", e);
            HashMap::new()
        }
    };
    eprintln!("Got analytics for {} formulae", brew_analytics.len());

    // Discover new tools from Homebrew (broad inclusion)
    discover_from_homebrew(&mut tools, &brew_data, &brew_analytics);

    // Apply brew analytics to ALL tools (not just Homebrew-discovered ones)
    let mut analytics_applied = 0;
    for tool in tools.iter_mut() {
        if tool.brew_installs_365d.is_none() {
            if let Some(&count) = brew_analytics.get(&tool.name) {
                tool.brew_installs_365d = Some(count);
                analytics_applied += 1;
            } else if let Some(&count) = brew_analytics.get(&tool.name.to_lowercase()) {
                tool.brew_installs_365d = Some(count);
                analytics_applied += 1;
            }
        }
    }
    eprintln!(
        "Applied brew analytics to {} additional tools",
        analytics_applied
    );

    // Step 2b: Fetch Homebrew Cask data
    eprintln!("Fetching Homebrew cask data...");
    match brew_client.get(HOMEBREW_CASK_URL).send().await {
        Ok(resp) => match resp.json::<Vec<BrewCask>>().await {
            Ok(cask_data) => {
                eprintln!("Fetched {} Homebrew casks", cask_data.len());
                discover_from_homebrew_casks(&mut tools, &cask_data);
            }
            Err(e) => eprintln!("Warning: Failed to parse cask data: {}", e),
        },
        Err(e) => eprintln!("Warning: Failed to fetch cask data: {}", e),
    }

    // Step 2c: Discover CLI packages from npm
    eprintln!("Discovering popular CLI packages from npm...");
    discover_from_npm(&mut tools, &client).await;

    // Step 2d: Discover CLI tools from crates.io (new tools, not just enrichment)
    eprintln!("Discovering CLI tools from crates.io categories...");
    discover_from_crates_io(&mut tools, &client).await;

    // Step 2e: Discover CLI tools from PyPI
    eprintln!("Discovering CLI tools from PyPI...");
    discover_from_pypi(&mut tools, &client).await;

    // Deduplicate
    deduplicate(&mut tools);
    eprintln!("After dedup: {} tools", tools.len());

    // Step 3: GitHub stars (with cache from previous index + parallel fetching)
    let github_limit = std::env::var("GITHUB_LIMIT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(50);
    let prev_index_path = std::env::args().nth(2).unwrap_or_default();
    let stars_cache = if !prev_index_path.is_empty() {
        eprintln!("Loading stars cache from {}...", prev_index_path);
        let cache = load_stars_cache(&prev_index_path);
        eprintln!("Loaded {} cached stars entries", cache.len());
        cache
    } else {
        HashMap::new()
    };
    eprintln!(
        "Fetching GitHub stars (limit: {}, cache: {} entries)...",
        github_limit,
        stars_cache.len()
    );
    enrich_with_github(&mut tools, &client, github_limit, &stars_cache, 3).await;
    let with_stars = tools.iter().filter(|t| t.stars.is_some()).count();
    eprintln!("Got stars for {} tools", with_stars);

    enrich_with_homebrew(&mut tools, &brew_data);
    let brew_matched = tools
        .iter()
        .filter(|t| t.install.contains_key("brew"))
        .count();
    eprintln!("Matched {} tools with Homebrew", brew_matched);

    // Step 3b: Linux and Windows package managers from Repology
    let repology_limit = std::env::var("REPOLOGY_LIMIT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(20);
    let previous_tools = if prev_index_path.is_empty() {
        HashMap::new()
    } else {
        load_previous_tools(&prev_index_path)
    };
    eprintln!(
        "Checking Repology (limit: {}, set REPOLOGY_LIMIT to change)...",
        repology_limit
    );
    enrich_with_repology(&mut tools, &client, repology_limit, &previous_tools, 30).await;

    // Step 4: crates.io enrichment
    let crates_limit = std::env::var("CRATES_LIMIT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(100);
    eprintln!(
        "Checking crates.io (limit: {}, set CRATES_LIMIT to change)...",
        crates_limit
    );
    enrich_with_crates_io(&mut tools, &client, crates_limit).await;

    // Step 5: npm enrichment
    let npm_limit = std::env::var("NPM_LIMIT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(50);
    eprintln!(
        "Checking npm (limit: {}, set NPM_LIMIT to change)...",
        npm_limit
    );
    enrich_with_npm(&mut tools, &client, npm_limit).await;

    // Step 6: Probe for llms.txt
    let llms_limit = std::env::var("LLMS_LIMIT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(100);
    eprintln!(
        "Probing for llms.txt (limit: {}, set LLMS_LIMIT to change)...",
        llms_limit
    );
    probe_llms_txt(&mut tools, &client, llms_limit).await;

    // Step 6b: Add manually curated tools not discoverable via data sources
    add_manual_tools(&mut tools);

    // Step 6c: Usage examples from an unpacked tldr-pages archive
    if let Some(pages_dir) = std::env::var_os("TLDR_PAGES_DIR") {
        let matched = enrich_with_tldr(&mut tools, std::path::Path::new(&pages_dir));
        eprintln!("Added tldr examples to {matched} tools");
    }

    // Step 7: Build and save index
    let index = Index {
        version: 1,
        generated: chrono_now(),
        tools,
    };

    let output_path = match std::env::args().nth(1) {
        Some(path) => path,
        None => {
            let dir = clidex::config::clidex_dir()?;
            std::fs::create_dir_all(&dir).ok();
            dir.join("index.yaml").to_string_lossy().to_string()
        }
    };

    clidex::index::save_index(&index, std::path::Path::new(&output_path))?;

    #[cfg(feature = "semantic")]
    {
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
        let emb_path = std::path::Path::new(&output_path).with_extension("embeddings.bin");
        clidex::semantic::save_tool_embeddings(&embeddings, &index.tools, &emb_path)?;
        eprintln!("Saved semantic embeddings to {}", emb_path.display());
    }

    eprintln!("\nIndex saved to: {}", output_path);
    eprintln!("Total tools: {}", index.tools.len());
    eprintln!(
        "With install: {}",
        index.tools.iter().filter(|t| !t.install.is_empty()).count()
    );
    eprintln!(
        "With stars: {}",
        index.tools.iter().filter(|t| t.stars.is_some()).count()
    );
    eprintln!(
        "With llms.txt: {}",
        index
            .tools
            .iter()
            .filter(|t| t.links.llms_txt.is_some())
            .count()
    );

    // Print category breakdown
    let mut cats: HashMap<String, usize> = HashMap::new();
    for tool in &index.tools {
        let top = tool.category.split(" > ").next().unwrap_or(&tool.category);
        *cats.entry(top.to_string()).or_default() += 1;
    }
    let mut cats_sorted: Vec<_> = cats.into_iter().collect();
    cats_sorted.sort_by_key(|category| std::cmp::Reverse(category.1));
    eprintln!("\nCategories:");
    for (cat, count) in cats_sorted.iter().take(20) {
        eprintln!("  {:30} {}", cat, count);
    }

    Ok(())
}

fn chrono_now() -> String {
    let output = std::process::Command::new("date")
        .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default();
    output.trim().to_string()
}
