use crate::classify::generate_tags;
use clidex::model::{Links, Tool};
use regex::Regex;
use std::collections::{BTreeMap, HashMap};

pub(crate) const AWESOME_CLI_APPS_URL: &str =
    "https://raw.githubusercontent.com/agarrharr/awesome-cli-apps/master/readme.md";

pub(crate) const TOOLLEEO_APPS_URL: &str =
    "https://raw.githubusercontent.com/toolleeo/cli-apps/master/data/apps.csv";

pub(crate) const TOOLLEEO_CATEGORIES_URL: &str =
    "https://raw.githubusercontent.com/toolleeo/cli-apps/master/data/categories.csv";

pub(crate) const MODERN_UNIX_URL: &str =
    "https://raw.githubusercontent.com/ibraheemdev/modern-unix/master/readme.md";

pub(crate) const AWESOME_TUIS_URL: &str =
    "https://raw.githubusercontent.com/rothgar/awesome-tuis/main/README.md";

/// Parse awesome-cli-apps markdown into tools
pub(crate) fn parse_awesome_cli_apps(markdown: &str) -> Vec<Tool> {
    let mut tools = Vec::new();
    let mut current_category = String::new();
    let mut current_subcategory: Option<String> = None;

    let link_re =
        Regex::new(r"^\s*-\s+\[([^\]]+)\]\(([^)]+)\)\s*[-\u{2013}\u{2014}]\s*(.+)$").unwrap();
    let link_no_desc_re = Regex::new(r"^\s*-\s+\[([^\]]+)\]\(([^)]+)\)\s*$").unwrap();
    let multi_link_re = Regex::new(
        r"^\s*-\s+\[([^\]]+)\]\(([^)]+)\),\s*\[([^\]]+)\]\(([^)]+)\)\s*[-\u{2013}\u{2014}]\s*(.+)$",
    )
    .unwrap();
    let heading_re = Regex::new(r"^(#{2,4})\s+(.+)$").unwrap();

    for line in markdown.lines() {
        if let Some(caps) = heading_re.captures(line) {
            let level = caps[1].len();
            let heading = caps[2].trim().to_string();

            if matches!(
                heading.as_str(),
                "Contents" | "Related" | "License" | "Other Awesome Lists"
            ) || heading.starts_with("Related")
            {
                continue;
            }

            match level {
                2 => {
                    current_category = heading;
                    current_subcategory = None;
                }
                3 | 4 => {
                    current_subcategory = Some(heading);
                }
                _ => {}
            }
            continue;
        }

        let entries: Vec<(String, String, String)> =
            if let Some(caps) = multi_link_re.captures(line) {
                let desc = caps[5].trim().trim_end_matches('.').to_string();
                vec![
                    (
                        caps[1].trim().to_string(),
                        caps[2].trim().to_string(),
                        desc.clone(),
                    ),
                    (caps[3].trim().to_string(), caps[4].trim().to_string(), desc),
                ]
            } else if let Some(caps) = link_re.captures(line) {
                vec![(
                    caps[1].trim().to_string(),
                    caps[2].trim().to_string(),
                    caps[3].trim().trim_end_matches('.').to_string(),
                )]
            } else if let Some(caps) = link_no_desc_re.captures(line) {
                let url = caps[2].trim().to_string();
                if url.starts_with("http") {
                    vec![(
                        caps[1].trim().to_string(),
                        url,
                        current_subcategory
                            .clone()
                            .unwrap_or_else(|| current_category.clone()),
                    )]
                } else {
                    vec![]
                }
            } else {
                vec![]
            };

        for (name, url, desc) in entries {
            if current_category.is_empty() {
                continue;
            }

            let category = if let Some(ref sub) = current_subcategory {
                format!("{} > {}", current_category, sub)
            } else {
                current_category.clone()
            };

            let repo = if url.starts_with("https://github.com/") {
                Some(url.clone())
            } else {
                None
            };

            let homepage = if !url.starts_with("https://github.com/") {
                Some(url.clone())
            } else {
                None
            };

            let tags = generate_tags(&name, &desc, &category);

            tools.push(Tool {
                name,
                binary: None,
                desc,
                category,
                tags,
                install: BTreeMap::new(),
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

    tools
}

/// Parse a single CSV line handling quoted fields
pub(crate) fn parse_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                // Check for escaped quote (double quote)
                if chars.peek() == Some(&'"') {
                    current.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                current.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == ',' {
            fields.push(current.trim().to_string());
            current = String::new();
        } else {
            current.push(c);
        }
    }
    fields.push(current.trim().to_string());
    fields
}

/// Parse toolleeo/cli-apps CSV data into tools
pub(crate) fn parse_toolleeo_csv(apps_csv: &str, categories_csv: &str) -> Vec<Tool> {
    // Build label → name mapping from categories CSV
    let mut category_map: HashMap<String, String> = HashMap::new();
    for line in categories_csv.lines().skip(1) {
        let fields = parse_csv_line(line);
        if fields.len() >= 2 {
            let label = fields[0].clone();
            let name = fields[1].clone();
            if !label.is_empty() && !name.is_empty() {
                category_map.insert(label, name);
            }
        }
    }

    let mut tools = Vec::new();

    for line in apps_csv.lines().skip(1) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        let fields = parse_csv_line(line);
        // columns: category,name,homepage,git,description
        if fields.len() < 5 {
            continue;
        }

        let cat_label = &fields[0];
        let name = &fields[1];
        let homepage = &fields[2];
        let git = &fields[3];
        let desc = &fields[4];

        if name.is_empty() {
            continue;
        }

        let category = category_map
            .get(cat_label.as_str())
            .cloned()
            .unwrap_or_else(|| cat_label.clone());

        let repo = if git.starts_with("https://github.com/") {
            Some(git.clone())
        } else {
            None
        };

        let tool_homepage = if !homepage.is_empty() && !homepage.starts_with("https://github.com/")
        {
            Some(homepage.clone())
        } else {
            None
        };

        let tags = generate_tags(name, desc, &category);

        tools.push(Tool {
            name: name.clone(),
            binary: None,
            desc: desc.clone(),
            category,
            tags,
            install: BTreeMap::new(),
            stars: None,
            brew_installs_365d: None,
            links: Links {
                repo,
                homepage: tool_homepage,
                docs: None,
                llms_txt: None,
            },
            last_updated: None,
            github_fetched_at: None,
            examples: Vec::new(),
            repology_fetched_at: None,
        });
    }

    tools
}
