use crate::candidate::{primary_command, Candidate, Origin};
use crate::http::fetch_json;
use regex::Regex;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::LazyLock;

const FORMULA_URL: &str = "https://formulae.brew.sh/api/formula.json";
const ANALYTICS_URL: &str = "https://formulae.brew.sh/api/analytics/install-on-request/365d.json";
const CASK_URL: &str = "https://formulae.brew.sh/api/cask.json";

/// Yearly installs for a formula whose command is unambiguous.
const MIN_INSTALLS: u64 = 100;
/// Yearly installs for a suite without a command of its own name. Higher,
/// because libraries that ship a few helper programs look the same.
const MIN_SUITE_INSTALLS: u64 = 1_000;
/// Shell extensions people install by name. They load functions into the shell
/// instead of installing a command.
const SHELL_EXTENSIONS: &[&str] = &[
    "antidote",
    "antigen",
    "bash-git-prompt",
    "bash-preexec",
    "chruby",
    "fisher",
    "fzf-tab",
    "kube-ps1",
    "nvm",
    "powerlevel10k",
    "pure",
    "spaceship",
    "tpm",
    "zplug",
    "zsh-autocomplete",
    "zsh-autosuggestions",
    "zsh-completions",
    "zsh-history-substring-search",
    "zsh-syntax-highlighting",
    "zsh-vi-mode",
];
/// Below this many formulae with counts, the analytics feed is broken.
const MIN_ANALYTICS: usize = 7_000;

#[derive(Debug, Deserialize)]
pub(crate) struct Formula {
    name: String,
    desc: Option<String>,
    homepage: Option<String>,
    #[serde(default)]
    disabled: bool,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    executables: Vec<String>,
    #[serde(default)]
    urls: serde_json::Value,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Cask {
    token: String,
    #[serde(default)]
    name: Vec<String>,
    desc: Option<String>,
    homepage: Option<String>,
    #[serde(default)]
    disabled: bool,
    #[serde(default)]
    artifacts: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct Analytics {
    items: Vec<AnalyticsItem>,
}

#[derive(Deserialize)]
struct AnalyticsItem {
    formula: String,
    count: String,
}

/// Build helpers such as `freetype-config`, completion scripts, and test
/// programs, which nobody runs by hand.
static HELPER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"([-_]config(-?\d+(\.\d+)*)?|_completer|_completions?(\.\w+)?)$|^test[-_]")
        .expect("valid regex")
});
static CLI_WORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(cli|tui|command[- ]line|terminal)\b").expect("valid regex")
});

pub(crate) async fn formulae(client: &reqwest::Client) -> Result<Vec<Candidate>, String> {
    let formulae: Vec<Formula> = fetch_json(client, FORMULA_URL).await?;
    let analytics: Analytics = fetch_json(client, ANALYTICS_URL).await?;
    let installs: HashMap<String, u64> = analytics
        .items
        .into_iter()
        .filter_map(|item| Some((item.formula, item.count.replace(',', "").parse().ok()?)))
        .collect();
    let counted = formulae
        .iter()
        .filter(|formula| installs.contains_key(&formula.name))
        .count();
    if counted < MIN_ANALYTICS {
        return Err(format!(
            "analytics cover {counted} formulae, expected at least {MIN_ANALYTICS}"
        ));
    }
    Ok(formulae
        .into_iter()
        .filter_map(|formula| {
            let count = installs.get(&formula.name).copied().unwrap_or(0);
            admit_formula(formula, count)
        })
        .collect())
}

/// A formula is a CLI tool when it installs a command people would run, and is
/// listed when enough people ask for it.
pub(crate) fn admit_formula(formula: Formula, installs: u64) -> Option<Candidate> {
    if formula.disabled {
        return None;
    }
    let mut aliases = formula.aliases;
    aliases.retain(|alias| !alias.contains('@'));
    // `name@version` is an older release of `name`, unless Homebrew has only
    // versioned formulae and points `name` at this one, as it does for python.
    let name = match formula.name.split_once('@') {
        None => formula.name,
        Some((name, _)) if aliases.iter().any(|alias| alias == name) => name.to_owned(),
        Some(_) => return None,
    };
    let commands: Vec<String> = formula
        .executables
        .into_iter()
        .filter(|command| *command == name || !HELPER.is_match(command))
        .collect();
    let needed = match primary_command(&name, &aliases, &commands) {
        Some(_) => MIN_INSTALLS,
        None => MIN_SUITE_INSTALLS,
    };
    let runnable = !commands.is_empty() || SHELL_EXTENSIONS.contains(&name.as_str());
    if !runnable {
        return None;
    }
    let source_url = ["head", "stable"]
        .into_iter()
        .filter_map(|spec| formula.urls[spec]["url"].as_str())
        .find(|url| crate::links::parse_github_repo(url).is_some());
    let mut candidate = Candidate::new(
        Origin::Formula,
        &name,
        formula.desc.as_deref().unwrap_or_default(),
    )
    .link(formula.homepage.as_deref())
    .link(source_url)
    .install("brew", format!("brew install {name}"));
    candidate.package = formula.urls["stable"]["url"]
        .as_str()
        .and_then(registry_package);
    candidate.aliases = aliases;
    candidate.commands = commands;
    candidate.installs_365d = Some(installs);
    candidate.uncommon = installs < needed;
    Some(candidate)
}

/// The npm or PyPI package behind a source archive, such as
/// `registry.npmjs.org/vite/-/vite-8.4.4.tgz`.
pub(crate) fn registry_package(url: &str) -> Option<String> {
    if let Some(path) = url.strip_prefix("https://registry.npmjs.org/") {
        return Some(format!("npm:{}", path.split_once("/-/")?.0.to_lowercase()));
    }
    let path = url.strip_prefix("https://files.pythonhosted.org/")?;
    let (name, version) = path.rsplit('/').next()?.rsplit_once('-')?;
    version
        .starts_with(|c: char| c.is_ascii_digit())
        .then(|| pypi_package(name))
}

/// PyPI treats case, `-`, `_`, and `.` as equal in names.
pub(crate) fn pypi_package(name: &str) -> String {
    format!("pypi:{}", name.to_lowercase().replace(['_', '.'], "-"))
}

pub(crate) async fn casks(client: &reqwest::Client) -> Result<Vec<Candidate>, String> {
    let casks: Vec<Cask> = fetch_json(client, CASK_URL).await?;
    Ok(casks.into_iter().filter_map(admit_cask).collect())
}

/// A cask must put a command on PATH. Many GUI apps ship a small launcher too,
/// so a cask with an app must also describe itself as a command-line tool.
pub(crate) fn admit_cask(cask: Cask) -> Option<Candidate> {
    if cask.disabled || cask.token.contains('@') {
        return None;
    }
    let commands: Vec<String> = cask.artifacts.iter().filter_map(cask_command).collect();
    let desc = cask.desc.as_deref().unwrap_or_default();
    let has_app = cask
        .artifacts
        .iter()
        .any(|artifact| artifact.get("app").is_some() || artifact.get("suite").is_some());
    let about = format!("{} {} {desc}", cask.token, cask.name.join(" "));
    if commands.is_empty() || (has_app && !CLI_WORD.is_match(&about)) {
        return None;
    }
    let mut candidate = Candidate::new(Origin::Cask, &cask.token, desc)
        .link(cask.homepage.as_deref())
        .install("brew", format!("brew install --cask {}", cask.token));
    candidate.commands = commands;
    candidate.tags = cask.name.iter().map(|name| name.to_lowercase()).collect();
    Some(candidate)
}

/// The command a `binary` or `command_wrapper` artifact links onto PATH. Other
/// targets, such as `etc/profile.d` scripts, are not commands.
fn cask_command(artifact: &serde_json::Value) -> Option<String> {
    let stanza = artifact
        .get("binary")
        .or_else(|| artifact.get("command_wrapper"))?
        .as_array()?;
    let explicit = stanza
        .iter()
        .find_map(|argument| argument.get("target")?.as_str());
    let path = explicit.or_else(|| stanza.first()?.as_str())?;
    let (directory, command) = path.rsplit_once('/').unwrap_or(("", path));
    let on_path = explicit.is_none() || directory.is_empty() || directory.ends_with("/bin");
    (on_path && !command.is_empty()).then(|| command.to_owned())
}
