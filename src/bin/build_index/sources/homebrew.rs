use crate::classify::{auto_categorize, generate_tags};
use crate::links::same_repository;
use clidex::model::{Links, Tool};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

pub(crate) const HOMEBREW_FORMULA_URL: &str = "https://formulae.brew.sh/api/formula.json";

pub(crate) const BREW_ANALYTICS_URL: &str =
    "https://formulae.brew.sh/api/analytics/install-on-request/365d.json";

pub(crate) const HOMEBREW_CASK_URL: &str = "https://formulae.brew.sh/api/cask.json";

#[derive(Debug, Deserialize)]
pub(crate) struct BrewFormula {
    pub(crate) name: String,
    pub(crate) desc: Option<String>,
    pub(crate) homepage: Option<String>,
    #[serde(default)]
    pub(crate) keg_only: bool,
    #[serde(default)]
    pub(crate) urls: serde_json::Value,
}

#[derive(Debug, Deserialize)]
pub(crate) struct BrewCask {
    pub(crate) token: String,
    pub(crate) name: Vec<String>,
    pub(crate) desc: Option<String>,
    pub(crate) homepage: Option<String>,
}

/// Enrich tools with Homebrew data
pub(crate) fn enrich_with_homebrew(tools: &mut [Tool], brew_data: &[BrewFormula]) {
    let brew_map: HashMap<String, &BrewFormula> =
        brew_data.iter().map(|f| (f.name.clone(), f)).collect();

    for tool in tools.iter_mut() {
        let name_lower = tool.name.to_lowercase();
        let candidates = [
            name_lower.clone(),
            name_lower.replace('-', ""),
            name_lower.replace('_', "-"),
            format!("python-{name_lower}"),
        ];

        for candidate in &candidates {
            if let Some(formula) = brew_map.get(candidate.as_str()) {
                let matches =
                    same_repository(tool.links.repo.as_deref(), formula.homepage.as_deref())
                        || same_repository(
                            tool.links.repo.as_deref(),
                            formula.urls["stable"]["url"].as_str(),
                        )
                        || tool
                            .links
                            .homepage
                            .as_ref()
                            .zip(formula.homepage.as_ref())
                            .is_some_and(|(a, b)| {
                                a.trim_end_matches('/') == b.trim_end_matches('/')
                            });
                if !matches {
                    continue;
                }
                tool.install
                    .insert("brew".to_string(), format!("brew install {}", formula.name));

                if tool.links.homepage.is_none() {
                    if let Some(ref hp) = formula.homepage {
                        if !hp.starts_with("https://github.com/") {
                            tool.links.homepage = Some(hp.clone());
                        }
                    }
                }

                break;
            }
        }
    }
}

/// Add popular Homebrew-only CLI tools not in awesome-cli-apps
pub(crate) fn add_homebrew_cli_tools(existing: &mut Vec<Tool>, brew_data: &[BrewFormula]) {
    let existing_names: std::collections::HashSet<String> =
        existing.iter().map(|t| t.name.to_lowercase()).collect();

    // Well-known CLI tools that should be in the index
    let wanted: HashMap<&str, &str> = [
        ("tmux", "Terminal Multiplexer"),
        ("hyperfine", "Development > Benchmarking"),
        ("tokei", "Development > Code Statistics"),
        ("git-delta", "Version Control > Git"),
        ("bottom", "Utilities > System Monitoring"),
        ("procs", "Utilities > System Monitoring"),
        ("htop", "Utilities > System Monitoring"),
        ("wget", "Utilities > Networking"),
        ("watch", "Utilities > Shell Utilities"),
        ("tree", "Files and Directories > Directory Listing"),
        ("jc", "Data Manipulation > Processors"),
        ("glow", "Utilities > Terminal Rendering"),
        ("xh", "Development > HTTP Client"),
        ("hurl", "Development > HTTP Client"),
        ("zellij", "Terminal Multiplexer"),
        ("nushell", "Utilities > Shell"),
        ("fish", "Utilities > Shell"),
        ("helix", "Development > Editor"),
        ("neovim", "Development > Editor"),
        ("micro", "Development > Editor"),
    ]
    .iter()
    .copied()
    .collect();

    let brew_map: HashMap<String, &BrewFormula> =
        brew_data.iter().map(|f| (f.name.clone(), f)).collect();

    for (name, category) in &wanted {
        if existing_names.contains(&name.to_lowercase()) {
            continue;
        }

        if let Some(formula) = brew_map.get(*name) {
            let desc = formula.desc.clone().unwrap_or_default();
            let tags = generate_tags(name, &desc, category);

            let homepage = formula.homepage.as_ref().and_then(|hp| {
                if hp.starts_with("https://github.com/") {
                    None
                } else {
                    Some(hp.clone())
                }
            });

            let repo = formula.homepage.as_ref().and_then(|hp| {
                if hp.starts_with("https://github.com/") {
                    Some(hp.clone())
                } else {
                    None
                }
            });

            let mut install = BTreeMap::new();
            install.insert("brew".to_string(), format!("brew install {}", formula.name));

            existing.push(Tool {
                name: name.to_string(),
                binary: None,
                desc,
                category: category.to_string(),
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
        }
    }
}

/// Discover CLI tools from Homebrew formulae not already in the index
pub(crate) fn discover_from_homebrew(
    existing: &mut Vec<Tool>,
    brew_data: &[BrewFormula],
    analytics: &HashMap<String, u64>,
) {
    let existing_names: std::collections::HashSet<String> =
        existing.iter().map(|t| t.name.to_lowercase()).collect();

    // Only hard-exclude things that are definitely NOT tools
    let hard_exclude = [
        "programming language",
        "runtime environment",
        "object-relational database",
        "relational database",
        "database system",
        "message queue",
        "message broker",
        "web server",
        "proxy server",
        "http server",
        "smtp server",
        "compiler collection",
        "compiler infrastructure",
        "x11 ",
        "x.org",
        "protocol buffers",
    ];

    let mut added = 0;
    for formula in brew_data {
        let name = &formula.name;
        if existing_names.contains(&name.to_lowercase()) {
            continue;
        }
        if formula.keg_only {
            continue;
        }
        if name.contains('@') {
            continue;
        }

        let desc = formula.desc.as_deref().unwrap_or("").to_lowercase();
        let library_only = ["library", "libraries", "bindings", "header files"]
            .iter()
            .any(|kw| desc.contains(kw))
            && ![" tool", "command-line", "command line", "utility"]
                .iter()
                .any(|kw| desc.contains(kw));
        if library_only || hard_exclude.iter().any(|kw| desc.contains(kw)) {
            continue;
        }

        // Require minimum popularity: either in analytics with >5000 installs/year,
        // OR has a GitHub homepage (suggests it's a maintained project)
        let installs = analytics.get(name).copied().unwrap_or(0);
        let has_github = formula
            .homepage
            .as_ref()
            .is_some_and(|h| h.starts_with("https://github.com/"));

        if installs < 5000 && !has_github {
            continue;
        }

        let desc_str = formula.desc.clone().unwrap_or_default();
        let category = auto_categorize(&desc_str, name);
        let tags = generate_tags(name, &desc_str, &category);

        let homepage = formula.homepage.as_ref().and_then(|hp| {
            if hp.starts_with("https://github.com/") {
                None
            } else {
                Some(hp.clone())
            }
        });
        let repo = formula.homepage.as_ref().and_then(|hp| {
            if hp.starts_with("https://github.com/") {
                Some(hp.clone())
            } else {
                None
            }
        });

        let mut install = BTreeMap::new();
        install.insert("brew".to_string(), format!("brew install {}", name));

        existing.push(Tool {
            name: name.to_string(),
            binary: None,
            desc: desc_str,
            category,
            tags,
            install,
            stars: None,
            brew_installs_365d: if installs > 0 { Some(installs) } else { None },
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
        added += 1;
    }
    eprintln!("Discovered {} new tools from Homebrew", added);
}

pub(crate) fn discover_from_homebrew_casks(existing: &mut Vec<Tool>, cask_data: &[BrewCask]) {
    let existing_names: std::collections::HashSet<String> =
        existing.iter().map(|t| t.name.to_lowercase()).collect();

    // Only include casks that are terminal/CLI related
    let cli_cask_keywords = [
        "terminal",
        "shell",
        "command-line",
        "cli",
        "console",
        "emulator",
        "tui",
        "tmux",
        "multiplexer",
    ];

    let mut added = 0;
    for cask in cask_data {
        if existing_names.contains(&cask.token.to_lowercase()) {
            continue;
        }

        let desc = cask.desc.as_deref().unwrap_or("").to_lowercase();
        let name_str = cask.name.first().map(|s| s.as_str()).unwrap_or("");
        let combined = format!("{} {} {}", cask.token, name_str, desc);
        let combined_lower = combined.to_lowercase();

        if !cli_cask_keywords
            .iter()
            .any(|kw| combined_lower.contains(kw))
        {
            continue;
        }

        let desc_str = cask.desc.clone().unwrap_or_else(|| name_str.to_string());
        let category = auto_categorize(&desc_str, &cask.token);
        let tags = generate_tags(&cask.token, &desc_str, &category);

        let repo = cask.homepage.as_ref().and_then(|hp| {
            if hp.starts_with("https://github.com/") {
                Some(hp.clone())
            } else {
                None
            }
        });
        let homepage = cask.homepage.as_ref().and_then(|hp| {
            if hp.starts_with("https://github.com/") {
                None
            } else {
                Some(hp.clone())
            }
        });

        let mut install = BTreeMap::new();
        install.insert(
            "brew".to_string(),
            format!("brew install --cask {}", cask.token),
        );

        existing.push(Tool {
            name: cask.token.clone(),
            binary: None,
            desc: desc_str,
            category,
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
        added += 1;
    }
    eprintln!("Discovered {} CLI-related casks from Homebrew", added);
}
