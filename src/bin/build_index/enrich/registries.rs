//! `cargo`, `npm`, and `pipx` commands for tools found elsewhere. A package is
//! attached only when it declares the tool's repository.

use crate::enrich::github::Repos;
use crate::http::{lookup, Lookup, TIME_BUDGET};
use crate::links::set_docs;
use crate::sources::registries::{
    cargo_install, crate_binaries, npm_binaries, npm_repository, npm_url, pipx_install, pypi_docs,
    pypi_repository, pypi_url, CRATES_IO_API, CRATES_IO_PACE,
};
use crate::state::Lookups;
use clidex::model::Tool;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Registry {
    CratesIo,
    Npm,
    Pypi,
}

/// Crates whose name is neither the tool's name nor its command.
const CRATE_NAMES: &[(&str, &str)] = &[
    ("fd", "fd-find"),
    ("dust", "du-dust"),
    ("delta", "git-delta"),
    ("nushell", "nu"),
    ("helix", "helix-term"),
];

impl Registry {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::CratesIo => "crates.io",
            Self::Npm => "npm",
            Self::Pypi => "pypi",
        }
    }

    /// Requests per build. With a 30-day refresh this covers every candidate
    /// within a few days of it appearing.
    fn budget(self) -> usize {
        match self {
            Self::CratesIo => 500,
            Self::Npm | Self::Pypi => 600,
        }
    }

    fn pace(self) -> Duration {
        match self {
            Self::CratesIo => CRATES_IO_PACE,
            Self::Npm | Self::Pypi => Duration::from_millis(100),
        }
    }

    fn speaks(self, language: &str) -> bool {
        match self {
            Self::CratesIo => language == "Rust",
            Self::Npm => matches!(language, "JavaScript" | "TypeScript"),
            Self::Pypi => language == "Python",
        }
    }

    fn url(self, package: &str) -> String {
        match self {
            Self::CratesIo => format!("{CRATES_IO_API}/{package}"),
            Self::Npm => npm_url(package),
            Self::Pypi => pypi_url(package),
        }
    }

    fn manager(self) -> &'static str {
        match self {
            Self::CratesIo => "cargo",
            Self::Npm => "npm",
            Self::Pypi => "pipx",
        }
    }

    fn command(self, package: &str) -> String {
        match self {
            Self::CratesIo => cargo_install(package),
            Self::Npm => format!("npm install -g {package}"),
            Self::Pypi => pipx_install(package),
        }
    }

    /// Keep what `apply` needs, or `None` for a package without a command.
    /// PyPI does not expose entry points, so there the repository has to do.
    fn digest(self, body: &Value) -> Option<Value> {
        let (repo, commands, docs) = match self {
            Self::CratesIo => (
                body["crate"]["repository"].as_str().map(String::from),
                crate_binaries(body),
                body["crate"]["documentation"].as_str(),
            ),
            Self::Npm => (npm_repository(body), npm_binaries(body), None),
            Self::Pypi => (
                pypi_repository(&body["info"]),
                Vec::new(),
                pypi_docs(&body["info"]),
            ),
        };
        if commands.is_empty() && self != Self::Pypi {
            return None;
        }
        Some(json!({ "repo": repo?, "commands": commands, "docs": docs }))
    }

    /// Package names worth trying for a tool, best first.
    fn packages(self, tool: &Tool) -> Vec<String> {
        // Contested names carry an `owner/` prefix that no package has.
        let name = tool.name.rsplit('/').next().unwrap_or(&tool.name);
        let name = name.to_lowercase();
        if self == Self::CratesIo {
            if let Some((_, package)) = CRATE_NAMES.iter().find(|(tool, _)| *tool == name) {
                return vec![(*package).to_owned()];
            }
        }
        let mut packages = vec![name];
        // The install name can differ from the display name: `git-delta`.
        let formula = tool
            .install
            .get("brew")
            .and_then(|command| command.rsplit([' ', '/']).next());
        packages.extend(formula.map(str::to_lowercase));
        packages.retain(|package| {
            !package.is_empty()
                && package
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        });
        packages.dedup();
        packages
    }

    fn candidates(self, tool: &Tool, repos: &Repos) -> Vec<String> {
        let language = tool
            .links
            .repo
            .as_deref()
            .and_then(|url| repos.canonical(url))
            .and_then(|key| repos.info(&key)?.language.clone());
        let wanted = !tool.install.contains_key(self.manager())
            && language.is_some_and(|language| self.speaks(&language));
        if wanted {
            self.packages(tool)
        } else {
            Vec::new()
        }
    }
}

pub(crate) async fn refresh(
    registry: Registry,
    client: &reqwest::Client,
    tools: &[Tool],
    repos: &Repos,
    lookups: &mut Lookups,
    now: u64,
) {
    let keys: Vec<String> = tools
        .iter()
        .flat_map(|tool| registry.candidates(tool, repos))
        .collect();
    lookups.retain_keys(&keys);
    let due = lookups.due(&keys, now, registry.budget());
    let started = Instant::now();
    let mut looked_up = 0;
    for package in &due {
        if started.elapsed() > TIME_BUDGET {
            break;
        }
        looked_up += 1;
        match lookup(client, &registry.url(package)).await {
            Lookup::Found(body) => lookups.record(package, now, registry.digest(&body)),
            Lookup::Missing => lookups.record(package, now, None),
            Lookup::Failed => lookups.record_failure(package, now),
            Lookup::RateLimited => {
                println!(
                    "::warning title=Enrichment::{} is rate limiting",
                    registry.name()
                );
                break;
            }
        }
        tokio::time::sleep(registry.pace()).await;
    }
    eprintln!(
        "{}: {} packages known, {looked_up} of {} due looked up",
        registry.name(),
        lookups.0.len(),
        due.len()
    );
}

pub(crate) fn apply(registry: Registry, tools: &mut [Tool], repos: &Repos, lookups: &Lookups) {
    for tool in tools {
        let Some(repo) = tool
            .links
            .repo
            .as_deref()
            .and_then(|url| repos.canonical(url))
        else {
            continue;
        };
        for package in registry.candidates(tool, repos) {
            let Some(data) = lookups.data(&package) else {
                continue;
            };
            let declared = data["repo"].as_str().and_then(|url| repos.canonical(url));
            if declared.as_ref() != Some(&repo) {
                continue;
            }
            tool.install
                .insert(registry.manager().to_owned(), registry.command(&package));
            if tool.binary.is_none() {
                let commands: Vec<String> =
                    serde_json::from_value(data["commands"].clone()).unwrap_or_default();
                tool.binary =
                    crate::candidate::primary_command(&tool.name, &[], &commands).map(String::from);
            }
            set_docs(tool, data["docs"].as_str());
            break;
        }
    }
}
