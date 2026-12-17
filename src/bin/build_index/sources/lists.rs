use crate::candidate::{Candidate, Origin};
use crate::classify::auto_categorize;
use crate::http::fetch_text;
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

const AWESOME_CLI_APPS_URL: &str =
    "https://raw.githubusercontent.com/agarrharr/awesome-cli-apps/master/readme.md";
const AWESOME_TUIS_URL: &str =
    "https://raw.githubusercontent.com/rothgar/awesome-tuis/main/README.md";
const TOOLLEEO_APPS_URL: &str =
    "https://raw.githubusercontent.com/toolleeo/cli-apps/master/data/apps.csv";
const TOOLLEEO_CATEGORIES_URL: &str =
    "https://raw.githubusercontent.com/toolleeo/cli-apps/master/data/categories.csv";

static HEADING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:(#{2,4})\s+(.+?)|.*<h([2-4])>(.+?)</h[2-4]>.*)$").expect("valid regex")
});
static ENTRY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*[-*]\s+(\[[^\]]+\]\([^)]+\)(?:,\s*\[[^\]]+\]\([^)]+\))*)\s*(.*)$")
        .expect("valid regex")
});
static LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[([^\]]+)\]\(([^)\s]+)[^)]*\)").expect("valid regex"));

pub(crate) async fn awesome_cli_apps(client: &reqwest::Client) -> Result<Vec<Candidate>, String> {
    let markdown = fetch_text(client, AWESOME_CLI_APPS_URL).await?;
    Ok(parse_awesome_list(&markdown))
}

pub(crate) async fn awesome_tuis(client: &reqwest::Client) -> Result<Vec<Candidate>, String> {
    let markdown = fetch_text(client, AWESOME_TUIS_URL).await?;
    let mut candidates = parse_awesome_list(&markdown);
    // Its sections ("Miscellaneous", "Web") say little, so describe the tool by
    // its text first and fall back to the section.
    for candidate in &mut candidates {
        let guess = auto_categorize(&candidate.desc, &candidate.name);
        if guess != crate::classify::UNCATEGORIZED {
            candidate.category = Some(guess);
        } else if let Some(section) = candidate.category.take() {
            candidate.category = Some(format!("Terminal UI > {section}"));
        }
        candidate.tags.push("tui".into());
    }
    Ok(candidates)
}

pub(crate) async fn toolleeo(client: &reqwest::Client) -> Result<Vec<Candidate>, String> {
    let apps = fetch_text(client, TOOLLEEO_APPS_URL).await?;
    let categories = fetch_text(client, TOOLLEEO_CATEGORIES_URL).await?;
    Ok(parse_toolleeo_csv(&apps, &categories))
}

/// Parse `- [name](url) - description` entries under markdown or HTML headings.
/// The dash is optional, and one line may link several tools.
pub(crate) fn parse_awesome_list(markdown: &str) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    let mut section = String::new();
    let mut subsection: Option<String> = None;
    for line in markdown.lines() {
        if let Some(captures) = HEADING.captures(line) {
            let text = |index| captures.get(index).map(|group| group.as_str());
            let level = text(1)
                .map(str::len)
                .or_else(|| text(3)?.parse().ok())
                .unwrap_or(2);
            let heading = text(2).or(text(4)).unwrap_or_default().trim().to_owned();
            if level == 2 {
                section = heading;
                subsection = None;
            } else {
                subsection = Some(heading);
            }
            continue;
        }
        // Libraries are not tools, and the rest is not a list of them.
        if section.is_empty()
            || ["Contents", "Table of Contents", "License", "Libraries"].contains(&section.as_str())
            || section.starts_with("Related")
            || section.starts_with("Other Awesome")
        {
            continue;
        }
        let Some(captures) = ENTRY.captures(line) else {
            continue;
        };
        let desc = captures[2]
            .trim_start_matches(['-', '\u{2013}', '\u{2014}', ':', ' '])
            .trim()
            .trim_end_matches('.');
        let category = match &subsection {
            Some(subsection) => format!("{section} > {subsection}"),
            None => section.clone(),
        };
        for link in LINK.captures_iter(&captures[1]) {
            if !link[2].starts_with("http") {
                continue;
            }
            let desc = if desc.is_empty() {
                subsection.as_deref().unwrap_or(&section)
            } else {
                desc
            };
            let mut candidate =
                Candidate::new(Origin::List, link[1].trim_matches('`'), desc).link(Some(&link[2]));
            candidate.category = Some(category.clone());
            candidates.push(candidate);
        }
    }
    candidates
}

/// Parse one CSV line with quoted fields.
fn parse_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if in_quotes && chars.peek() == Some(&'"') => {
                current.push('"');
                chars.next();
            }
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => fields.push(std::mem::take(&mut current).trim().to_owned()),
            c => current.push(c),
        }
    }
    fields.push(current.trim().to_owned());
    fields
}

/// Columns: category, name, homepage, git, description.
pub(crate) fn parse_toolleeo_csv(apps: &str, categories: &str) -> Vec<Candidate> {
    let names: HashMap<String, String> = categories
        .lines()
        .skip(1)
        .map(parse_csv_line)
        .filter(|fields| fields.len() >= 2)
        .map(|fields| (fields[0].clone(), fields[1].clone()))
        .collect();
    apps.lines()
        .skip(1)
        .map(parse_csv_line)
        .filter(|fields| fields.len() >= 5 && !fields[1].is_empty())
        .filter(|fields| fields[2..4].iter().any(|url| url.starts_with("http")))
        .map(|fields| {
            let mut candidate = Candidate::new(Origin::List, &fields[1], &fields[4])
                .link(Some(&fields[2]))
                .link(Some(&fields[3]));
            candidate.category = Some(names.get(&fields[0]).unwrap_or(&fields[0]).clone());
            candidate
        })
        .collect()
}
