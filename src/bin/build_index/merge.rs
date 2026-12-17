//! Turn candidates into one entry per tool.
//!
//! Names collide (there are several `yq`s), so a name alone never merges two
//! candidates. They must also share a repository or a homepage.

use crate::candidate::{primary_command, Candidate, Origin};
use crate::classify::{auto_categorize, generate_tags};
use crate::enrich::github::Repos;
use crate::links::{set_docs, site_key, url_host};
use clidex::model::{Links, Tool};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Stars a GitHub project needs when a curated list is all that vouches for it.
const MIN_LISTED_STARS: u64 = 20;
/// Stars that make up for few Homebrew installs. Server tools such as s3fs are
/// installed from elsewhere.
const MIN_UNCOMMON_STARS: u64 = 1_000;
/// Commands of a suite that become search tags. Covers coreutils; the few larger
/// packages are toolchains that repeat one prefix.
const MAX_COMMAND_TAGS: usize = 150;

struct Group {
    /// Highest-priority candidate first.
    members: Vec<Candidate>,
    repo: Option<String>,
    /// [`site_key`] of every link known for the tool.
    sites: HashSet<String>,
    packages: HashSet<String>,
    /// Lowercased names and commands.
    labels: HashSet<String>,
}

fn labels(candidate: &Candidate) -> impl Iterator<Item = String> + '_ {
    std::iter::once(candidate.name.as_str())
        .chain(candidate.primary_command())
        .map(|label| label.to_lowercase().replace([' ', '_'], "-"))
}

/// Homebrew often knows only a project's site, and lists only its repository.
/// The homepage set on the repository connects the two.
fn sites(candidate: &Candidate, repo: Option<&str>, repos: &Repos) -> HashSet<String> {
    let declared = repo
        .and_then(|repo| repos.info(repo))
        .and_then(|info| info.homepage.as_deref());
    candidate
        .homepage
        .as_deref()
        .into_iter()
        .chain(candidate.other_links.iter().map(String::as_str))
        .chain(declared)
        .filter_map(site_key)
        .collect()
}

impl Group {
    fn new(candidate: Candidate, repo: Option<String>, sites: HashSet<String>) -> Self {
        Self {
            packages: candidate.package.clone().into_iter().collect(),
            sites,
            labels: labels(&candidate).collect(),
            members: vec![candidate],
            repo,
        }
    }

    fn is_package(&self) -> bool {
        self.members
            .iter()
            .any(|member| member.origin != Origin::List && !member.uncommon)
    }

    fn is_listed(&self) -> bool {
        self.members.iter().any(|m| m.origin == Origin::List)
    }

    fn add(&mut self, candidate: Candidate, repo: Option<String>, sites: HashSet<String>) {
        self.labels.extend(labels(&candidate));
        if self.repo.is_none() {
            self.repo = repo;
        }
        self.sites.extend(sites);
        self.packages.extend(candidate.package.clone());
        self.members.push(candidate);
    }
}

/// Group candidates that describe the same tool, then build the index entries,
/// most used first.
pub(crate) fn merge(mut candidates: Vec<Candidate>, repos: &Repos) -> Vec<Tool> {
    candidates.sort_by_key(|candidate| candidate.origin);
    let mut groups: Vec<Group> = Vec::new();
    let mut by_repo: HashMap<String, Vec<usize>> = HashMap::new();
    let mut by_label: HashMap<String, Vec<usize>> = HashMap::new();
    for mut candidate in candidates {
        let repo = candidate
            .repo
            .as_deref()
            .and_then(|url| repos.canonical(url));
        if candidate.repo.is_some() && repo.is_none() {
            // The repository is gone. Without another link there is nothing
            // left to point an agent at.
            candidate.repo = None;
            if candidate.install.is_none() && candidate.homepage.is_none() {
                continue;
            }
        }
        let sites = sites(&candidate, repo.as_deref(), repos);
        let target = find_group(
            &candidate,
            repo.as_deref(),
            &sites,
            &groups,
            &by_repo,
            &by_label,
        );
        let index = target.unwrap_or(groups.len());
        let names: Vec<String> = labels(&candidate).collect();
        match target {
            Some(index) => groups[index].add(candidate, repo, sites),
            None => groups.push(Group::new(candidate, repo, sites)),
        }
        if let Some(repo) = &groups[index].repo {
            let entry = by_repo.entry(repo.clone()).or_default();
            if !entry.contains(&index) {
                entry.push(index);
            }
        }
        for name in names {
            let entry = by_label.entry(name).or_default();
            if !entry.contains(&index) {
                entry.push(index);
            }
        }
    }
    let mut tools: Vec<Tool> = groups
        .into_iter()
        .filter(|group| {
            let info = group.repo.as_deref().and_then(|repo| repos.info(repo));
            group.is_package()
                || match info {
                    Some(info) if group.is_listed() => info.stars >= MIN_LISTED_STARS,
                    Some(info) => info.stars >= MIN_UNCOMMON_STARS,
                    None => group.is_listed(),
                }
        })
        .map(|group| build(group, repos))
        .collect();
    // Clients resolve a name or command to the first match, so popular tools
    // come first.
    tools.sort_by(|a, b| {
        (b.brew_installs_365d, b.stars)
            .cmp(&(a.brew_installs_365d, a.stars))
            .then_with(|| a.name.cmp(&b.name))
    });
    make_names_unique(&mut tools);
    tools
}

/// Clients up to 0.5.0 resolve a lookup to the first tool with that name *or*
/// command, so the tool named `tldr` has to precede others that install `tldr`.
/// Call this last: enrichment fills in commands too.
pub(crate) fn names_before_commands(tools: Vec<Tool>) -> Vec<Tool> {
    let by_name: HashMap<String, usize> = tools
        .iter()
        .enumerate()
        .map(|(index, tool)| (tool.name.to_lowercase(), index))
        .collect();
    let mut order = Vec::with_capacity(tools.len());
    let mut placed = vec![false; tools.len()];
    for start in 0..tools.len() {
        let mut chain = Vec::new();
        let mut next = Some(start);
        while let Some(index) = next.filter(|&index| !placed[index]) {
            placed[index] = true;
            chain.push(index);
            next = tools[index]
                .binary
                .as_ref()
                .and_then(|binary| by_name.get(&binary.to_lowercase()).copied());
        }
        order.extend(chain.into_iter().rev());
    }
    let mut tools: Vec<Option<Tool>> = tools.into_iter().map(Some).collect();
    order
        .into_iter()
        .filter_map(|index| tools[index].take())
        .collect()
}

fn find_group(
    candidate: &Candidate,
    repo: Option<&str>,
    sites: &HashSet<String>,
    groups: &[Group],
    by_repo: &HashMap<String, Vec<usize>>,
    by_label: &HashMap<String, Vec<usize>>,
) -> Option<usize> {
    // Each formula is its own tool, even when several share a repository.
    if matches!(candidate.origin, Origin::Manual | Origin::Formula) {
        return None;
    }
    if let Some(package) = &candidate.package {
        let same = |group: &Group| group.packages.contains(package);
        if let Some(index) = groups.iter().position(same) {
            return Some(index);
        }
    }
    let names: Vec<String> = labels(candidate).collect();
    let same_label = |group: &Group| names.iter().any(|name| group.labels.contains(name));
    let shared = repo.and_then(|repo| by_repo.get(repo));
    let in_repo = shared
        .into_iter()
        .flatten()
        .copied()
        .find(|&index| same_label(&groups[index]));
    let on_site = || {
        names
            .iter()
            .filter_map(|name| by_label.get(name))
            .flatten()
            .copied()
            .find(|&index| {
                let group = &groups[index];
                // One site can host several clients of the same command, each
                // with its own repository, as tldr.sh does.
                let apart = repo.is_some() && group.repo.is_some();
                let same_name = group.members[0].name.eq_ignore_ascii_case(&candidate.name);
                (!apart || same_name) && !group.sites.is_disjoint(sites)
            })
    };
    // "Taskwarrior" on a list is the formula `task` when that is the only
    // thing the repository ships.
    let only_one = || match shared.map(Vec::as_slice) {
        Some([only]) if candidate.origin == Origin::List => Some(*only),
        _ => None,
    };
    in_repo.or_else(on_site).or_else(only_one)
}

/// Words of `category` that `desc` uses too, plurals included.
fn shared_words(category: &str, desc: &str) -> usize {
    let words = |text: &str| -> HashSet<String> {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| word.len() > 3)
            .map(|word| word.trim_end_matches('s').to_owned())
            .collect()
    };
    // The first clause says what a tool is; what follows lists uses of it.
    let clause = desc.split([',', ';', ':', '(']).next().unwrap_or(desc);
    words(category).intersection(&words(clause)).count()
}

fn build(group: Group, repos: &Repos) -> Tool {
    let primary = &group.members[0];
    let commands: &[String] = group
        .members
        .iter()
        .map(|member| member.commands.as_slice())
        .find(|commands| !commands.is_empty())
        .unwrap_or_default();
    let binary = primary_command(&primary.name, &primary.aliases, commands).map(String::from);
    let name = primary.name.clone();
    let desc = group
        .members
        .iter()
        .map(|member| member.desc.as_str())
        .max_by_key(|desc| desc.len())
        .unwrap_or_default()
        .to_owned();
    // Lists file a tool differently; take the category closest to what the tool
    // says it does, and the first one on a tie.
    let category = group
        .members
        .iter()
        .filter_map(|member| member.category.as_deref())
        .rev()
        .max_by_key(|category| shared_words(category, &desc))
        .map_or_else(|| auto_categorize(&desc, &name), String::from);
    let mut tags = generate_tags(&name, &desc, &category);
    // Sources file the same tool differently, and each name helps find it.
    let filed_under = group.members.iter().filter_map(|m| m.category.as_deref());
    for tag in filed_under.flat_map(|category| generate_tags(&name, "", category)) {
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    let aliases = group.members.iter().flat_map(|member| {
        std::iter::once(&member.name)
            .chain(&member.tags)
            .chain(&member.aliases)
            .chain(member.commands.iter().take(MAX_COMMAND_TAGS))
    });
    for alias in aliases {
        let alias = alias.to_lowercase();
        if !tags.contains(&alias) {
            tags.push(alias);
        }
    }
    let mut install = BTreeMap::new();
    for (manager, command) in group.members.iter().filter_map(|m| m.install.clone()) {
        install.entry(manager).or_insert(command);
    }
    let info = group.repo.as_deref().and_then(|repo| repos.info(repo));
    let homepage = group
        .members
        .iter()
        .find_map(|member| member.homepage.clone())
        .or_else(|| info.and_then(|info| info.homepage.clone()));
    let mut tool = Tool {
        name,
        binary,
        desc,
        category,
        tags,
        install,
        stars: info.map(|info| info.stars),
        brew_installs_365d: group.members.iter().find_map(|m| m.installs_365d),
        links: Links {
            repo: group.repo.as_deref().map(|repo| repos.url(repo)),
            homepage,
            docs: None,
            llms_txt: None,
        },
        last_updated: info.and_then(|info| info.pushed_at.clone()),
        github_fetched_at: info.map(|info| info.fetched_at),
        examples: Vec::new(),
        repology_fetched_at: None,
    };
    for docs in group.members.iter().filter_map(|m| m.docs.as_deref()) {
        set_docs(&mut tool, Some(docs));
    }
    tool
}

/// The first tool keeps a contested name; later ones are qualified by their
/// repository owner or homepage host so each can be looked up.
fn make_names_unique(tools: &mut [Tool]) {
    let mut taken: HashSet<String> = HashSet::new();
    for tool in tools.iter_mut() {
        if taken.insert(tool.name.to_lowercase()) {
            continue;
        }
        let owner = tool
            .links
            .repo
            .as_deref()
            .and_then(crate::links::parse_github_repo)
            .map(|(owner, _)| owner)
            .or_else(|| tool.links.homepage.as_deref().and_then(url_host))
            .or_else(|| tool.install.keys().next().cloned())
            .unwrap_or_else(|| "other".into());
        let base = format!("{owner}/{}", tool.name);
        let mut name = base.clone();
        let mut suffix = 2;
        while !taken.insert(name.to_lowercase()) {
            name = format!("{base}-{suffix}");
            suffix += 1;
        }
        tool.name = name;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Lookups;

    fn formula(name: &str, commands: &[&str], installs: u64, repo: &str) -> Candidate {
        let mut candidate = Candidate::new(Origin::Formula, name, "From Homebrew")
            .link(Some(repo))
            .install("brew", format!("brew install {name}"));
        candidate.commands = commands.iter().map(|c| (*c).to_owned()).collect();
        candidate.installs_365d = Some(installs);
        candidate
    }

    fn listed(name: &str, url: &str) -> Candidate {
        let mut candidate =
            Candidate::new(Origin::List, name, "A longer description from a list").link(Some(url));
        candidate.category = Some("Listed".into());
        candidate
    }

    fn merged(candidates: Vec<Candidate>) -> Vec<Tool> {
        merge(candidates, &Repos::from_lookups(&Lookups::default()))
    }

    fn names(tools: &[Tool]) -> Vec<&str> {
        tools.iter().map(|tool| tool.name.as_str()).collect()
    }

    #[test]
    fn list_entries_join_the_package_of_their_repository() {
        let tools = merged(vec![
            listed("delta", "https://github.com/dandavison/delta"),
            listed(
                "Taskwarrior",
                "https://github.com/GothenburgBitFactory/taskwarrior",
            ),
            formula(
                "git-delta",
                &["delta"],
                900,
                "https://github.com/dandavison/delta",
            ),
            formula(
                "task",
                &["task"],
                800,
                "https://github.com/GothenburgBitFactory/taskwarrior",
            ),
        ]);
        assert_eq!(names(&tools), ["git-delta", "task"]);
        assert_eq!(tools[0].install["brew"], "brew install git-delta");
        assert_eq!(tools[0].binary.as_deref(), Some("delta"));
        assert_eq!(tools[0].category, "Listed");
        assert!(tools[1].tags.contains(&"taskwarrior".to_owned()));
    }

    #[test]
    fn formulae_sharing_a_repository_stay_separate() {
        let repo = "https://github.com/bazelbuild/buildtools";
        let tools = merged(vec![
            formula("buildifier", &["buildifier"], 900, repo),
            formula("buildozer", &["buildozer"], 800, repo),
            listed("buildozer", repo),
            listed("Build tools", repo),
            listed("build-tools", "https://github.com/bazelbuild/other"),
        ]);
        assert_eq!(
            names(&tools),
            ["buildifier", "buildozer", "Build tools", "build-tools"]
        );
        assert_eq!(tools[1].category, "Listed");
    }

    #[test]
    fn a_shared_name_never_merges_different_projects() {
        let tools = merged(vec![
            formula("yq", &["yq"], 900, "https://github.com/mikefarah/yq"),
            formula(
                "python-yq",
                &["yq", "xq"],
                800,
                "https://github.com/kislyuk/yq",
            ),
            listed("yq", "https://github.com/kislyuk/yq"),
            listed("yq", "https://unrelated.example/yq"),
        ]);
        assert_eq!(names(&tools), ["yq", "python-yq", "unrelated.example/yq"]);
        assert_eq!(tools[0].category, "Utilities > General");
        assert!(tools[2].install.is_empty());
    }

    #[test]
    fn homepages_match_by_site_but_not_on_shared_hosts() {
        let tools = merged(vec![
            formula("newsboat", &["newsboat"], 900, "https://newsboat.org/"),
            listed("Newsboat", "http://www.newsboat.org/index.html"),
            formula("foo", &["foo"], 800, "https://gitlab.com/a/foo"),
            listed("foo", "https://gitlab.com/b/foo"),
        ]);
        assert_eq!(names(&tools), ["newsboat", "foo", "gitlab.com/foo"]);
    }

    #[test]
    fn a_repository_homepage_links_a_list_entry_to_its_formula() {
        let mut lookups = Lookups::default();
        let info = |name: &str, stars: u64| {
            serde_json::json!({"full_name": name, "stars": stars, "pushed_at": null,
                "homepage": "http://pgcli.com", "language": "Python", "fetched_at": 1})
        };
        lookups.record("dbcli/pgcli", 1, Some(info("dbcli/pgcli", 12_000)));
        lookups.record("o/obscure", 1, Some(info("o/obscure", 19)));
        let repos = Repos::from_lookups(&lookups);
        let tools = merge(
            vec![
                formula("pgcli", &["pgcli"], 900, "https://www.pgcli.com/"),
                listed("pgcli", "https://github.com/dbcli/pgcli"),
                listed("obscure", "https://github.com/o/obscure"),
            ],
            &repos,
        );
        assert_eq!(
            names(&tools),
            ["pgcli"],
            "and little-known list entries are left out"
        );
        assert_eq!(tools[0].stars, Some(12_000));
    }

    #[test]
    fn clients_sharing_a_site_and_a_command_stay_separate() {
        let mut lookups = Lookups::default();
        for name in ["tldr-pages/tlrc", "tldr-pages/tldr-node-client"] {
            let info = serde_json::json!({"full_name": name, "stars": 900, "pushed_at": null,
                "homepage": "https://tldr.sh", "language": null, "fetched_at": 1});
            lookups.record(name, 1, Some(info));
        }
        let mut node = Candidate::new(Origin::Npm, "tldr", "Node client")
            .link(Some("https://github.com/tldr-pages/tldr-node-client"))
            .install("npm", "npm install -g tldr".into());
        node.commands = vec!["tldr".into()];
        let tlrc = formula("tlrc", &["tldr"], 900, "https://github.com/tldr-pages/tlrc");
        let tools = merge(vec![tlrc, node], &Repos::from_lookups(&lookups));
        assert_eq!(names(&tools), ["tlrc", "tldr"]);
    }

    #[test]
    fn a_registry_package_joins_the_formula_built_from_it() {
        let mut brewed = formula("vite", &["vite"], 900, "https://vitejs.dev/");
        brewed.package = Some("npm:vite".into());
        let mut package = Candidate::new(Origin::Npm, "vite", "Frontend tooling")
            .link(Some("https://github.com/vitejs/vite"))
            .install("npm", "npm install -g vite".into());
        package.package = Some("npm:vite".into());
        let list = listed("vite", "https://github.com/vitejs/vite");
        let tools = merged(vec![brewed, package, list]);
        assert_eq!(names(&tools), ["vite"]);
        assert_eq!(tools[0].install.len(), 2);
    }

    #[test]
    fn entries_whose_only_repository_is_gone_are_dropped() {
        let mut lookups = Lookups::default();
        lookups.record("gone/tool", 1, None);
        let repos = Repos::from_lookups(&lookups);
        let packaged = formula("tool", &["tool"], 100, "https://github.com/gone/tool");
        let tools = merge(
            vec![listed("other", "https://github.com/gone/tool"), packaged],
            &repos,
        );
        assert_eq!(names(&tools), ["tool"]);
        assert_eq!(tools[0].links.repo, None);
    }

    #[test]
    fn a_tool_precedes_others_that_install_a_command_of_its_name() {
        let tools = merged(vec![
            formula("tealdeer", &["tldr"], 900, "https://github.com/a/tealdeer"),
            formula("tlrc", &["tldr"], 800, "https://github.com/b/tlrc"),
            formula("jq", &["jq"], 700, "https://github.com/c/jq"),
            formula("tldr", &["tldr"], 600, "https://github.com/d/tldr"),
        ]);
        let tools = names_before_commands(tools);
        assert_eq!(names(&tools), ["tldr", "tealdeer", "tlrc", "jq"]);
    }

    #[test]
    fn uncommon_formulae_need_stars_or_a_list() {
        let mut lookups = Lookups::default();
        for (name, stars) in [("o/known", 9_000), ("o/obscure", 50), ("o/listed", 50)] {
            let info = serde_json::json!({"full_name": name, "stars": stars, "pushed_at": null,
                "homepage": null, "language": null, "fetched_at": 1});
            lookups.record(name, 1, Some(info));
        }
        let uncommon = |name: &str| {
            let mut entry = formula(name, &[name], 10, &format!("https://github.com/o/{name}"));
            entry.uncommon = true;
            entry
        };
        let candidates = vec![
            uncommon("known"),
            uncommon("listed"),
            uncommon("obscure"),
            listed("listed", "https://github.com/o/listed"),
        ];
        let tools = merge(candidates, &Repos::from_lookups(&lookups));
        assert_eq!(names(&tools), ["known", "listed"]);
    }

    #[test]
    fn the_category_closest_to_the_description_wins() {
        let entry = |category: &str| {
            let mut entry = Candidate::new(Origin::List, "fzf", "Fuzzy finder, to search files")
                .link(Some("https://github.com/junegunn/fzf"));
            entry.category = Some(category.into());
            entry
        };
        let categories = ["Files > Search", "Fuzzy finders and pickers", "Other"];
        let tools = merged(categories.map(entry).to_vec());
        assert_eq!(tools[0].category, "Fuzzy finders and pickers");
        let tools = merged(vec![entry("First"), entry("Second")]);
        assert_eq!(tools[0].category, "First");
    }

    #[test]
    fn suites_have_searchable_commands_but_no_binary() {
        let commands = ["pdftotext", "pdfinfo"];
        let tools = merged(vec![formula("poppler", &commands, 900, "https://p.org")]);
        assert_eq!(tools[0].binary, None);
        assert!(tools[0].tags.contains(&"pdftotext".to_owned()));
    }
}
