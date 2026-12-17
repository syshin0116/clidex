use serde::{Deserialize, Serialize};

/// Where a candidate was found. Packages come first: an install command ties a
/// tool to a project more reliably than a list entry does, so `merge` starts
/// from them and attaches list entries afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Origin {
    Manual,
    Formula,
    Cask,
    Npm,
    Crate,
    Pypi,
    List,
}

/// One tool as one source describes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Candidate {
    pub(crate) origin: Origin,
    pub(crate) name: String,
    pub(crate) desc: String,
    /// Set by curated sources; packages are classified from their description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) repo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) homepage: Option<String>,
    /// Further links that identify the project, such as a non-GitHub repository.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) other_links: Vec<String>,
    /// Registry package this is, or is built from: `npm:vite`, `pypi:pytest`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) package: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) docs: Option<String>,
    /// Package manager and its full install command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) install: Option<(String, String)>,
    /// Other names the package manager accepts, such as `mvn` for `maven`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) aliases: Vec<String>,
    /// Commands the package puts on PATH.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) commands: Vec<String>,
    /// Too few installs to be listed on the package manager's word alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) uncommon: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) installs_365d: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) tags: Vec<String>,
}

impl Candidate {
    pub(crate) fn new(origin: Origin, name: &str, desc: &str) -> Self {
        Self {
            origin,
            name: name.trim().to_owned(),
            desc: desc.split_whitespace().collect::<Vec<_>>().join(" "),
            category: None,
            repo: None,
            homepage: None,
            other_links: Vec::new(),
            package: None,
            docs: None,
            install: None,
            aliases: Vec::new(),
            commands: Vec::new(),
            uncommon: false,
            installs_365d: None,
            tags: Vec::new(),
        }
    }

    /// Store `url` as the repository when it is a GitHub repository, and as the
    /// homepage otherwise. The first of each kind is the one shown.
    pub(crate) fn link(mut self, url: Option<&str>) -> Self {
        let Some(url) = url.map(str::trim).filter(|url| url.starts_with("http")) else {
            return self;
        };
        if crate::links::parse_github_repo(url).is_some() {
            self.repo.get_or_insert_with(|| url.to_owned());
        } else if self.homepage.is_none() {
            self.homepage = Some(url.to_owned());
        } else {
            self.other_links.push(url.to_owned());
        }
        self
    }

    pub(crate) fn install(mut self, manager: &str, command: String) -> Self {
        self.install = Some((manager.to_owned(), command));
        self
    }

    pub(crate) fn primary_command(&self) -> Option<&str> {
        primary_command(&self.name, &self.aliases, &self.commands)
    }
}

/// The command that stands for a package: the one named like it, the only one
/// it has, the one it is also known by (`mvn` for `maven`), or the one all others
/// extend (`borg` beside `borgfs`). Suites such as imagemagick have none.
pub(crate) fn primary_command<'a>(
    name: &str,
    aliases: &[String],
    commands: &'a [String],
) -> Option<&'a str> {
    let named = |name: &str| {
        commands
            .iter()
            .find(|command| command.eq_ignore_ascii_case(name))
    };
    named(name)
        .or(match commands {
            [only] => Some(only),
            _ => None,
        })
        .or_else(|| aliases.iter().find_map(|alias| named(alias)))
        .or_else(|| {
            let shortest = commands.iter().min_by_key(|command| command.len())?;
            let extended = |command: &String| command.starts_with(shortest.as_str());
            commands.iter().all(extended).then_some(shortest)
        })
        .map(String::as_str)
}
