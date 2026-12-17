//! Packages that Homebrew and the curated lists may miss. Every one is checked
//! for a command before it is listed.

use crate::candidate::{Candidate, Origin};
use crate::http::{fetch_json, require};
use serde_json::Value;
use std::time::Duration;

pub(crate) const CRATES_IO_API: &str = "https://crates.io/api/v1/crates";
/// crates.io asks crawlers for at most one request per second.
pub(crate) const CRATES_IO_PACE: Duration = Duration::from_millis(1_050);
const CRATES_PER_PAGE: usize = 50;
const MIN_CRATE_DOWNLOADS: u64 = 10_000;

/// npm search ranks libraries that merely have a `bin`, so npm tools are named.
pub(crate) const NPM_SEEDS: &[&str] = &[
    "@angular/cli",
    "@biomejs/biome",
    "@google/gemini-cli",
    "@nestjs/cli",
    "@openapitools/openapi-generator-cli",
    "@redocly/cli",
    "@usebruno/cli",
    "clipboard-cli",
    "concurrently",
    "create-vite",
    "depcheck",
    "diff2html-cli",
    "doctoc",
    "dotenv-cli",
    "eas-cli",
    "fkill-cli",
    "gitmoji-cli",
    "http-server",
    "knip",
    "license-checker",
    "lighthouse",
    "live-server",
    "localtunnel",
    "madge",
    "newman",
    "nodemon",
    "np",
    "npkill",
    "npm-check",
    "npm-check-updates",
    "nx",
    "pm2",
    "public-ip-cli",
    "release-it",
    "rimraf",
    "serve",
    "sort-package-json",
    "speed-test",
    "strip-json-comments-cli",
    "svgo",
    "tldr",
    "trash-cli",
    "tsx",
    "turbo",
    "typescript",
    "vite",
    "vtop",
    "wrangler",
];

const PYPI_SEEDS: &[&str] = &[
    "ansible",
    "asciinema",
    "bandit",
    "bpython",
    "cookiecutter",
    "copier",
    "dooit",
    "dvc",
    "flake8",
    "grip",
    "hatch",
    "howdoi",
    "httpx",
    "iredis",
    "isort",
    "jupyterlab",
    "litecli",
    "maturin",
    "mkdocs",
    "mycli",
    "mypy",
    "nox",
    "pdm",
    "posting",
    "pre-commit",
    "ptpython",
    "pylint",
    "pytest",
    "ranger-fm",
    "rich-cli",
    "ruff",
    "sphinx",
    "streamlit",
    "supervisor",
    "textual-dev",
    "thefuck",
    "tox",
    "twine",
    "uv",
];

/// Crates whose command is behind a feature that is off by default.
pub(crate) fn cargo_install(name: &str) -> String {
    match name {
        "hayagriva" => "cargo install hayagriva --features cli".into(),
        "human_name" => "cargo install human_name --features serialization".into(),
        _ => format!("cargo install {name}"),
    }
}

/// Projects whose command needs an extra, or comes from a dependency.
pub(crate) fn pipx_install(name: &str) -> String {
    match name {
        "ansible" => format!("pipx install --include-deps {name}"),
        "httpx" => "pipx install 'httpx[cli]'".into(),
        _ => format!("pipx install {name}"),
    }
}

pub(crate) fn crate_binaries(data: &Value) -> Vec<String> {
    let Some(version) = data["crate"]["max_stable_version"]
        .as_str()
        .or_else(|| data["crate"]["max_version"].as_str())
    else {
        return Vec::new();
    };
    data["versions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|candidate| candidate["num"] == version)
        .and_then(|candidate| candidate["bin_names"].as_array())
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|name| !name.is_empty())
        .map(String::from)
        .collect()
}

pub(crate) fn npm_binaries(data: &Value) -> Vec<String> {
    match &data["bin"] {
        Value::String(path) if !path.is_empty() => data["name"]
            .as_str()
            .and_then(|name| name.rsplit('/').next())
            .map(String::from)
            .into_iter()
            .collect(),
        Value::Object(bins) => bins
            .iter()
            .filter(|(name, path)| !name.is_empty() && path.as_str().is_some_and(|p| !p.is_empty()))
            .map(|(name, _)| name.clone())
            .collect(),
        _ => Vec::new(),
    }
}

pub(crate) fn npm_repository(data: &Value) -> Option<String> {
    let url = data["repository"]["url"]
        .as_str()
        .or_else(|| data["repository"].as_str())?;
    let (owner, repo) = crate::links::parse_github_repo(url)?;
    Some(format!("https://github.com/{owner}/{repo}"))
}

/// The GitHub repository a PyPI project declares, under whatever label.
pub(crate) fn pypi_repository(info: &Value) -> Option<String> {
    let urls = info["project_urls"].as_object();
    let labelled = |label: &str| {
        urls?
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(label))
            .and_then(|(_, url)| url.as_str())
    };
    [
        "source",
        "repository",
        "source code",
        "github",
        "code",
        "homepage",
    ]
    .into_iter()
    .filter_map(labelled)
    .chain(info["home_page"].as_str())
    .find_map(crate::links::parse_github_repo)
    .map(|(owner, repo)| format!("https://github.com/{owner}/{repo}"))
}

pub(crate) fn pypi_docs(info: &Value) -> Option<&str> {
    info["project_urls"]
        .as_object()?
        .iter()
        .find(|(key, _)| matches!(key.to_lowercase().as_str(), "documentation" | "docs"))
        .and_then(|(_, url)| url.as_str())
}

pub(crate) async fn npm(client: &reqwest::Client) -> Result<Vec<Candidate>, String> {
    let mut candidates = Vec::new();
    for name in NPM_SEEDS {
        if let Some(data) = require(client, &npm_url(name)).await? {
            candidates.extend(npm_candidate(name, &data));
        }
    }
    Ok(candidates)
}

pub(crate) fn npm_url(name: &str) -> String {
    format!("https://registry.npmjs.org/{name}/latest")
}

pub(crate) fn npm_candidate(package: &str, data: &Value) -> Option<Candidate> {
    let commands = npm_binaries(data);
    let desc = data["description"]
        .as_str()
        .filter(|desc| !desc.is_empty())?;
    // `@angular/cli` installs `ng`; a scoped package's last segment is often
    // just "cli", so the command is the better name.
    let name = match package.strip_prefix('@') {
        Some(_) => commands.first()?.as_str(),
        None => package,
    };
    let mut candidate = Candidate::new(Origin::Npm, name, desc)
        .link(npm_repository(data).as_deref())
        .link(data["homepage"].as_str())
        .install("npm", format!("npm install -g {package}"));
    candidate.tags = vec![package.to_lowercase()];
    candidate.package = Some(format!("npm:{}", package.to_lowercase()));
    if commands.is_empty() {
        return None;
    }
    candidate.commands = commands;
    Some(candidate)
}

pub(crate) async fn crates_io(client: &reqwest::Client) -> Result<Vec<Candidate>, String> {
    let url = format!(
        "{CRATES_IO_API}?category=command-line-utilities&per_page={CRATES_PER_PAGE}&sort=downloads"
    );
    let page: Value = fetch_json(client, &url).await?;
    let mut candidates = Vec::new();
    for krate in page["crates"].as_array().into_iter().flatten() {
        let Some(name) = krate["id"].as_str() else {
            continue;
        };
        if krate["downloads"].as_u64().unwrap_or(0) < MIN_CRATE_DOWNLOADS {
            continue;
        }
        tokio::time::sleep(CRATES_IO_PACE).await;
        if let Some(data) = require(client, &format!("{CRATES_IO_API}/{name}")).await? {
            let commands = crate_binaries(&data);
            if commands.is_empty() {
                continue;
            }
            let desc = krate["description"].as_str().unwrap_or_default();
            let mut candidate = Candidate::new(Origin::Crate, name, desc)
                .link(krate["repository"].as_str())
                .link(krate["homepage"].as_str())
                .install("cargo", cargo_install(name));
            candidate.docs = krate["documentation"].as_str().map(String::from);
            candidate.commands = commands;
            candidates.push(candidate);
        }
    }
    Ok(candidates)
}

pub(crate) async fn pypi(client: &reqwest::Client) -> Result<Vec<Candidate>, String> {
    let mut candidates = Vec::new();
    for name in PYPI_SEEDS {
        let Some(data) = require(client, &pypi_url(name)).await? else {
            continue;
        };
        let info = &data["info"];
        let mut candidate = Candidate::new(
            Origin::Pypi,
            name,
            info["summary"].as_str().unwrap_or_default(),
        )
        .link(pypi_repository(info).as_deref())
        .link(info["home_page"].as_str())
        .install("pipx", pipx_install(name));
        candidate.docs = pypi_docs(info).map(String::from);
        candidate.package = Some(super::homebrew::pypi_package(name));
        candidates.push(candidate);
    }
    Ok(candidates)
}

pub(crate) fn pypi_url(name: &str) -> String {
    format!("https://pypi.org/pypi/{name}/json")
}
