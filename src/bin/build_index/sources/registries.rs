use crate::classify::{auto_categorize, generate_tags};
use crate::enrich::registries::{crate_binary, npm_binary, npm_repository};
use crate::links::set_docs;
use clidex::model::{Links, Tool};
use std::collections::BTreeMap;

pub(crate) const NPM_SEARCH_URL: &str = "https://registry.npmjs.org/-/v1/search";

pub(crate) const CRATES_IO_API: &str = "https://crates.io/api/v1/crates";

pub(crate) const PYPI_SEARCH_URL: &str = "https://pypi.org/pypi";

pub(crate) async fn discover_from_npm(existing: &mut Vec<Tool>, client: &reqwest::Client) {
    let existing_names: std::collections::HashSet<String> =
        existing.iter().map(|t| t.name.to_lowercase()).collect();

    // Search for popular CLI packages on npm
    let queries = ["keywords:cli", "keywords:command-line-tool"];
    let mut added = 0;

    for query in &queries {
        let url = format!(
            "{}?text={}&size=50&quality=0.0&popularity=1.0&maintenance=0.0",
            NPM_SEARCH_URL, query
        );
        let resp = match client.get(&url).send().await {
            Ok(r) => r,
            Err(_) => continue,
        };
        let data: serde_json::Value = match resp.json().await {
            Ok(d) => d,
            Err(_) => continue,
        };

        if let Some(objects) = data["objects"].as_array() {
            for obj in objects {
                let pkg = &obj["package"];
                let name = match pkg["name"].as_str() {
                    Some(n) => n,
                    None => continue,
                };

                // Skip scoped packages (like @anthropic-ai/claude-code) - use unscoped name
                let display_name = if name.contains('/') {
                    name.split('/').next_back().unwrap_or(name)
                } else {
                    name
                };

                if existing_names.contains(&display_name.to_lowercase()) {
                    continue;
                }

                let desc = pkg["description"].as_str().unwrap_or("").to_string();
                if desc.is_empty() {
                    continue;
                }

                let metadata = match client
                    .get(format!("https://registry.npmjs.org/{name}/latest"))
                    .send()
                    .await
                {
                    Ok(response) if response.status().is_success() => {
                        response.json::<serde_json::Value>().await.ok()
                    }
                    _ => None,
                };
                let Some(metadata) = metadata else {
                    continue;
                };
                let Some(binary) = npm_binary(&metadata) else {
                    continue;
                };
                let homepage = metadata["homepage"].as_str().map(String::from);
                let repo_url = npm_repository(&metadata).map(String::from);

                let category = auto_categorize(&desc, display_name);
                let tags = generate_tags(display_name, &desc, &category);

                let mut install = BTreeMap::new();
                install.insert("npm".to_string(), format!("npm install -g {}", name));

                existing.push(Tool {
                    name: display_name.to_string(),
                    binary: Some(binary),
                    desc,
                    category,
                    tags,
                    install,
                    stars: None,
                    brew_installs_365d: None,
                    links: Links {
                        repo: repo_url,
                        homepage,
                        docs: None,
                        llms_txt: None,
                    },
                    last_updated: None,
                    github_fetched_at: None,
                    examples: Vec::new(),
                    repology_fetched_at: None,
                });
                added += 1;
            }
        }
    }
    eprintln!("Discovered {} CLI packages from npm", added);
}

/// Discover new CLI tools from crates.io by searching categories/keywords.
/// Unlike enrich_with_crates_io (which adds `cargo install` to existing tools),
/// this function discovers tools that aren't in the index yet.
pub(crate) async fn discover_from_crates_io(existing: &mut Vec<Tool>, client: &reqwest::Client) {
    let existing_names: std::collections::HashSet<String> =
        existing.iter().map(|t| t.name.to_lowercase()).collect();

    let categories = ["command-line-utilities"];
    let mut added = 0;
    let per_category = 25; // top 25 per category by downloads

    for category in &categories {
        let url = format!(
            "{}?category={}&per_page={}&sort=downloads",
            CRATES_IO_API, category, per_category
        );
        let resp = match client
            .get(&url)
            .header(
                "User-Agent",
                "clidex-build/0.2 (https://github.com/syshin0116/clidex)",
            )
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r,
            Ok(r) if r.status().as_u16() == 429 => {
                eprintln!("crates.io discovery: rate limited at category {}", category);
                break;
            }
            _ => continue,
        };

        let data: serde_json::Value = match resp.json().await {
            Ok(d) => d,
            Err(_) => continue,
        };

        if let Some(crates) = data["crates"].as_array() {
            for krate in crates {
                let name = match krate["id"].as_str() {
                    Some(n) => n,
                    None => continue,
                };

                // Use the crate name as display name, skip if already exists
                if existing_names.contains(&name.to_lowercase()) {
                    continue;
                }

                let desc = krate["description"]
                    .as_str()
                    .unwrap_or("")
                    .to_string()
                    .replace('\n', " ");
                if desc.is_empty() {
                    continue;
                }

                let metadata = match client
                    .get(format!("{CRATES_IO_API}/{name}"))
                    .header(
                        "User-Agent",
                        "clidex-build (https://github.com/syshin0116/clidex)",
                    )
                    .send()
                    .await
                {
                    Ok(response) if response.status().is_success() => {
                        response.json::<serde_json::Value>().await.ok()
                    }
                    _ => None,
                };
                let Some(metadata) = metadata else {
                    continue;
                };
                let Some(binary) = crate_binary(&metadata) else {
                    continue;
                };

                let repo = krate["repository"].as_str().map(String::from);
                let homepage = krate["homepage"].as_str().map(String::from);
                let downloads = krate["downloads"].as_u64().unwrap_or(0);

                // Skip low-download crates
                if downloads < 10000 {
                    continue;
                }

                let category_str = auto_categorize(&desc, name);
                let tags = generate_tags(name, &desc, &category_str);

                let mut install = BTreeMap::new();
                install.insert("cargo".to_string(), format!("cargo install {}", name));

                existing.push(Tool {
                    name: name.to_string(),
                    binary: Some(binary),
                    desc,
                    category: category_str,
                    tags,
                    install,
                    stars: None,
                    brew_installs_365d: None,
                    links: Links {
                        repo,
                        homepage,
                        docs: None,
                        llms_txt: None,
                    },
                    last_updated: None,
                    github_fetched_at: None,
                    examples: Vec::new(),
                    repology_fetched_at: None,
                });
                set_docs(
                    existing.last_mut().expect("just pushed"),
                    krate["documentation"].as_str(),
                );
                added += 1;
            }
        }

        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
    }
    eprintln!("Discovered {} new CLI tools from crates.io", added);
}

/// Discover CLI tools from PyPI.
/// Uses a seed list of well-known Python CLI tools + searches for popular console_scripts packages.
pub(crate) async fn discover_from_pypi(existing: &mut Vec<Tool>, client: &reqwest::Client) {
    let existing_names: std::collections::HashSet<String> =
        existing.iter().map(|t| t.name.to_lowercase()).collect();

    // Seed list: popular Python CLI tools that might not be in other sources
    let seed_tools: &[(&str, &str)] = &[
        ("uv", "uv"),
        ("ruff", "ruff"),
        ("mypy", "mypy"),
        ("pytest", "pytest"),
        ("tox", "tox"),
        ("pre-commit", "pre-commit"),
        ("cookiecutter", "cookiecutter"),
        ("rich-cli", "rich-cli"),
        ("textual", "textual"),
        ("litecli", "litecli"),
        ("mycli", "mycli"),
        ("iredis", "iredis"),
        ("ranger-fm", "ranger-fm"),
        ("thefuck", "thefuck"),
        ("howdoi", "howdoi"),
        ("asciinema", "asciinema"),
        ("ansible", "ansible"),
        ("httpx", "httpx"),
        ("supervisor", "supervisor"),
        ("twine", "twine"),
        ("bandit", "bandit"),
        ("flake8", "flake8"),
        ("isort", "isort"),
        ("pylint", "pylint"),
        ("sphinx", "sphinx"),
        ("mkdocs", "mkdocs"),
        ("jupyterlab", "jupyterlab"),
        ("streamlit", "streamlit"),
        ("dvc", "dvc"),
        ("copier", "copier"),
        ("nox", "nox"),
        ("pdm", "pdm"),
        ("hatch", "hatch"),
        ("maturin", "maturin"),
        ("bpython", "bpython"),
        ("ptpython", "ptpython"),
        ("grip", "grip"),
        ("dooit", "dooit"),
        ("posting", "posting"),
    ];

    let mut added = 0;

    for (name, pypi_name) in seed_tools {
        if existing_names.contains(&name.to_lowercase()) {
            continue;
        }

        let url = format!("{}/{}/json", PYPI_SEARCH_URL, pypi_name);
        let resp = match client.get(&url).send().await {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };

        let data: serde_json::Value = match resp.json().await {
            Ok(d) => d,
            Err(_) => continue,
        };

        let info = &data["info"];
        let desc = info["summary"].as_str().unwrap_or("").to_string();
        if desc.is_empty() {
            continue;
        }

        let homepage = info["home_page"]
            .as_str()
            .filter(|h| !h.is_empty())
            .map(String::from);
        let project_url = info["project_url"].as_str().map(String::from);
        let repo = info["project_urls"]["Source"]
            .as_str()
            .or_else(|| info["project_urls"]["Repository"].as_str())
            .or_else(|| info["project_urls"]["GitHub"].as_str())
            .or_else(|| info["project_urls"]["Homepage"].as_str())
            .map(String::from)
            .or_else(|| {
                homepage
                    .as_ref()
                    .filter(|h| h.contains("github.com"))
                    .cloned()
            });

        let category = auto_categorize(&desc, name);
        let tags = generate_tags(name, &desc, &category);

        let mut install = BTreeMap::new();
        install.insert("pipx".to_string(), format!("pipx install {}", pypi_name));

        existing.push(Tool {
            name: name.to_string(),
            binary: None,
            desc,
            category,
            tags,
            install,
            stars: None,
            brew_installs_365d: None,
            links: Links {
                repo,
                homepage: homepage.or(project_url),
                docs: None,
                llms_txt: None,
            },
            last_updated: None,
            github_fetched_at: None,
            examples: Vec::new(),
            repology_fetched_at: None,
        });
        let documentation = info["project_urls"].as_object().and_then(|urls| {
            urls.iter()
                .find(|(key, _)| matches!(key.to_lowercase().as_str(), "documentation" | "docs"))
                .and_then(|(_, url)| url.as_str())
        });
        set_docs(existing.last_mut().expect("just pushed"), documentation);
        added += 1;

        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;
    }

    eprintln!("Discovered {} new CLI tools from PyPI", added);
}
