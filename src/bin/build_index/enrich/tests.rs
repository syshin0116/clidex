use super::github::{record, Repos};
use super::registries::{self, Registry};
use super::repology;
use super::tldr::{enrich_with_tldr, parse_tldr_page, tldr_page_matches};
use crate::links::{docs_link, same_repository, site_key};
use crate::state::Lookups;
use clidex::model::{Example, Links, Tool};
use serde_json::json;

#[test]
fn renamed_repositories_resolve_and_only_not_found_means_gone() {
    let batch = ["stedolan/jq".to_owned(), "gone/x".into(), "slow/y".into()];
    let body = json!({
        "data": {
            "r0": {"nameWithOwner": "jqlang/jq", "stargazerCount": 7, "pushedAt": "2026-01-01T00:00:00Z",
                   "homepageUrl": "https://jqlang.org", "primaryLanguage": {"name": "C"}},
            "r1": null, "r2": null,
        },
        "errors": [
            {"type": "NOT_FOUND", "path": ["r1"]},
            {"type": "SERVICE_UNAVAILABLE", "path": ["r2"]},
        ],
    });
    let mut lookups = Lookups::default();
    record(&body, &batch, &mut lookups, 100);
    let repos = Repos::from_lookups(&lookups);
    let old = repos.canonical("https://github.com/stedolan/jq").unwrap();
    assert_eq!(old, "jqlang/jq");
    assert_eq!(
        repos.canonical("https://github.com/jqlang/jq.git").unwrap(),
        old
    );
    assert_eq!(repos.info(&old).unwrap().stars, 7);
    assert_eq!(repos.canonical("https://github.com/gone/x"), None);
    assert_eq!(
        repos.canonical("https://github.com/slow/y").unwrap(),
        "slow/y"
    );
}

#[test]
fn registry_packages_attach_only_to_their_own_repository() {
    let mut github = Lookups::default();
    let info = |name: &str| {
        json!({"full_name": name, "stars": 1, "pushed_at": null, "homepage": null,
               "language": "Rust", "fetched_at": 1})
    };
    github.record("mikefarah/yq", 1, Some(info("mikefarah/yq")));
    github.record("burntsushi/ripgrep", 1, Some(info("BurntSushi/ripgrep")));
    let repos = Repos::from_lookups(&github);
    let mut tools = vec![
        tool_with_links("yq", Some("https://github.com/mikefarah/yq"), None),
        tool_with_links(
            "ripgrep",
            Some("https://github.com/BurntSushi/ripgrep"),
            None,
        ),
    ];
    let mut crates = Lookups::default();
    let package =
        |repo: &str, command: &str| json!({"repo": repo, "commands": [command], "docs": null});
    crates.record(
        "yq",
        1,
        Some(package("https://github.com/someone/yq", "yq")),
    );
    crates.record(
        "ripgrep",
        1,
        Some(package("https://github.com/BurntSushi/ripgrep", "rg")),
    );
    registries::apply(Registry::CratesIo, &mut tools, &repos, &crates);
    assert!(tools[0].install.is_empty());
    assert_eq!(tools[1].install["cargo"], "cargo install ripgrep");
    assert_eq!(tools[1].binary.as_deref(), Some("rg"));
}

#[test]
fn repology_requires_the_same_homebrew_formula() {
    let packages: Vec<serde_json::Value> = serde_json::from_value(json!([
        {"repo": "homebrew", "srcname": "ripgrep"},
        {"repo": "arch", "srcname": "ripgrep", "binname": "ripgrep"},
        {"repo": "alpine_edge", "srcname": "ripgrep", "binname": "ripgrep-doc"},
        {"repo": "alpine_edge", "srcname": "ripgrep", "binname": "ripgrep"},
        {"repo": "scoop", "binname": "ripgrep"},
        {"repo": "debian_unstable", "srcname": "rust-ripgrep"},
    ]))
    .unwrap();
    assert!(repology::digest("other", &packages).is_none());
    let mut lookups = Lookups::default();
    lookups.record("ripgrep", 5, repology::digest("ripgrep", &packages));
    let mut tool = tool_with_links("ripgrep", None, None);
    tool.install
        .insert("brew".into(), "brew install ripgrep".into());
    repology::apply(std::slice::from_mut(&mut tool), &lookups);
    assert_eq!(tool.install["pacman"], "pacman -S ripgrep");
    assert_eq!(tool.install["apk"], "apk add ripgrep");
    assert_eq!(tool.install["scoop"], "scoop install ripgrep");

    // An index published before the state file existed seeds the same answers.
    let mut seeded = Lookups::default();
    repology::seed(std::slice::from_ref(&tool), &mut seeded);
    let mut again = tool_with_links("ripgrep", None, None);
    again
        .install
        .insert("brew".into(), "brew install ripgrep".into());
    repology::apply(std::slice::from_mut(&mut again), &seeded);
    assert_eq!(again.install, tool.install);
    assert_eq!(again.repology_fetched_at, Some(5));

    for command in [
        "brew install --cask obsidian",
        "brew install hashicorp/tap/terraform",
    ] {
        tool.install.insert("brew".into(), command.into());
        assert_eq!(repology::homebrew_formula(&tool), None);
    }
}

#[test]
fn repositories_compare_by_owner_and_name() {
    assert!(same_repository(
        Some("git+https://github.com/Owner/Repo.git"),
        Some("https://github.com/owner/repo/releases/v1")
    ));
    assert!(!same_repository(
        Some("https://github.com/kislyuk/yq"),
        Some("https://github.com/mikefarah/yq")
    ));
}

#[test]
fn docs_link_keeps_usage_pages_and_drops_duplicates() {
    let links = Links {
        repo: Some("https://github.com/owner/tool".into()),
        homepage: Some("https://tool.dev/".into()),
        docs: None,
        llms_txt: None,
    };
    for kept in [
        "https://tool.dev/docs/cli",
        "https://github.com/owner/tool#usage",
        "https://github.com/owner/tool/blob/main/GUIDE.md",
    ] {
        assert_eq!(docs_link(kept, &links).as_deref(), Some(kept));
    }
    for dropped in [
        "https://tool.dev",
        "https://github.com/Owner/Tool/",
        "https://github.com/owner/tool/blob/main/README.md",
        "https://docs.rs/tool",
        "ftp://tool.dev/docs",
        "not a url",
    ] {
        assert_eq!(docs_link(dropped, &links), None, "{dropped}");
    }
}

fn tool_with_links(name: &str, repo: Option<&str>, homepage: Option<&str>) -> Tool {
    let mut tool: Tool =
        serde_norway::from_str(&format!("name: {name}\ndesc: test\ncategory: Test\n")).unwrap();
    tool.links.repo = repo.map(String::from);
    tool.links.homepage = homepage.map(String::from);
    tool
}

#[test]
fn tldr_pages_parse_and_match_only_their_own_tool() {
    let page = parse_tldr_page(
        "# rg\n\n> Ripgrep.\n> More information: <https://github.com/BurntSushi/ripgrep/blob/master/GUIDE.md>.\n\n\
         - Search for a pattern:\n\n`rg {{pattern}}`\n\n- Search a path:\n\n`rg {{pattern}} {{path}}`\n",
    );
    assert_eq!(
        page.examples,
        vec![
            Example {
                description: "Search for a pattern".into(),
                command: "rg {{pattern}}".into()
            },
            Example {
                description: "Search a path".into(),
                command: "rg {{pattern}} {{path}}".into()
            },
        ]
    );
    let info = page.more_information.as_deref();
    let ripgrep = tool_with_links(
        "ripgrep",
        Some("https://github.com/BurntSushi/ripgrep"),
        None,
    );
    let other = tool_with_links("rg", Some("https://github.com/someone/rg"), None);
    assert!(tldr_page_matches(&ripgrep, info));
    assert!(!tldr_page_matches(&other, info));
    let site = tool_with_links("task", None, Some("https://taskfile.dev/"));
    assert!(tldr_page_matches(&site, Some("https://taskfile.dev/usage")));
    assert!(!tldr_page_matches(
        &site,
        Some("https://taskwarrior.org/docs")
    ));
    assert!(!tldr_page_matches(&site, None));
}

#[test]
fn tldr_link_becomes_docs_only_for_the_matching_tool() {
    let pages = std::env::temp_dir().join(format!("clidex-tldr-{}", std::process::id()));
    std::fs::create_dir_all(pages.join("common")).unwrap();
    std::fs::write(
        pages.join("common/task.md"),
        "# task\n\n> More information: <https://taskfile.dev/usage>.\n",
    )
    .unwrap();
    let mut tools = vec![
        tool_with_links("task", None, Some("https://taskfile.dev/")),
        tool_with_links("task", None, Some("https://taskwarrior.org/")),
    ];
    assert_eq!(enrich_with_tldr(&mut tools, &pages), 0);
    assert_eq!(
        tools[0].links.docs.as_deref(),
        Some("https://taskfile.dev/usage")
    );
    assert_eq!(tools[1].links.docs, None);
    std::fs::remove_dir_all(pages).unwrap();
}

#[test]
fn links_identify_projects_by_site() {
    let same = |a: &str, b: &str| site_key(a).unwrap() == site_key(b).unwrap();
    assert!(same(
        "https://docs.pytest.org/en/latest/",
        "https://pytest.org"
    ));
    assert!(same(
        "https://sourceforge.net/projects/joe-editor/",
        "https://joe-editor.sourceforge.io/"
    ));
    assert!(same(
        "https://mdformat.rtfd.io",
        "https://mdformat.readthedocs.io/en/stable/"
    ));
    assert!(same(
        "https://gitlab.com/a/b.git",
        "https://gitlab.com/A/b/"
    ));
    for (a, b) in [
        ("https://gitlab.com/a/foo", "https://gitlab.com/b/foo"),
        ("https://me.github.io/a", "https://me.github.io/b"),
        ("https://a.github.io", "https://b.github.io"),
        (
            "https://www.gnu.org/software/ed/",
            "https://www.gnu.org/software/nano/",
        ),
        ("https://a.co.uk", "https://b.co.uk"),
    ] {
        assert!(!same(a, b), "{a} {b}");
    }
}
