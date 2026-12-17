use clidex::model::{Links, Tool};
use std::collections::BTreeMap;

/// Manually curated tools that aren't discoverable via automated data sources.
/// These are app-bundled CLIs, proprietary tools, or tools with unusual distribution.
pub(crate) fn add_manual_tools(tools: &mut Vec<Tool>) {
    let existing: std::collections::HashSet<String> =
        tools.iter().map(|t| t.name.to_lowercase()).collect();

    let manual: Vec<Tool> = vec![
        Tool {
            name: "terraform".to_string(),
            binary: Some("terraform".to_string()),
            desc: "Infrastructure as code CLI for building, changing, and versioning cloud and on-premises resources".to_string(),
            category: "Development > Cloud Infrastructure".to_string(),
            tags: vec![
                "infrastructure-as-code", "iac", "cloud", "provisioning",
                "automation", "aws", "azure", "gcp", "terraform",
            ].into_iter().map(|s| s.to_string()).collect(),
            install: {
                let mut m = BTreeMap::new();
                m.insert(
                    "brew".to_string(),
                    "brew install hashicorp/tap/terraform".to_string(),
                );
                m
            },
            stars: None,
            brew_installs_365d: None,
            links: Links {
                repo: Some("https://github.com/hashicorp/terraform".to_string()),
                homepage: Some("https://developer.hashicorp.com/terraform".to_string()),
                docs: Some("https://developer.hashicorp.com/terraform/docs".to_string()),
                llms_txt: None,
            },
            last_updated: None,
            github_fetched_at: None,
            examples: Vec::new(),
            repology_fetched_at: None,
        },
        Tool {
            name: "obsidian".to_string(),
            binary: Some("obsidian".to_string()),
            desc: "Knowledge base CLI for managing vaults, notes, daily notes, search, tasks, tags, properties, and plugins from the terminal".to_string(),
            category: "Productivity > Note Taking".to_string(),
            tags: vec![
                "notes", "knowledge-base", "vault", "markdown", "daily-notes",
                "pkm", "zettelkasten", "wiki", "search", "tasks", "tags",
                "bookmarks", "sync", "plugins", "obsidian",
            ].into_iter().map(|s| s.to_string()).collect(),
            install: {
                let mut m = BTreeMap::new();
                m.insert("brew".to_string(), "brew install --cask obsidian".to_string());
                m
            },
            stars: None,
            brew_installs_365d: None,
            links: Links {
                repo: None,
                homepage: Some("https://obsidian.md".to_string()),
                docs: Some("https://help.obsidian.md".to_string()),
                llms_txt: None,
            },
            last_updated: None,
            github_fetched_at: None,
            examples: Vec::new(),
            repology_fetched_at: None,
        },
    ];

    let mut added = 0;
    for tool in manual {
        if !existing.contains(&tool.name.to_lowercase()) {
            tools.push(tool);
            added += 1;
        }
    }
    if added > 0 {
        eprintln!("Added {} manually curated tools", added);
    }
}
