use crate::cache::is_cache_fresh;
use crate::enrich::github::enrich_with_github;
use crate::enrich::registries::{crate_binary, npm_binary};
use crate::enrich::repology::{homebrew_formula, repology_installs};
use crate::enrich::tldr::{enrich_with_tldr, parse_tldr_page, tldr_page_matches};
use crate::links::{docs_link, same_repository};
use crate::merge::deduplicate;
use crate::sources::homebrew::{
    add_homebrew_cli_tools, discover_from_homebrew, enrich_with_homebrew, BrewFormula,
};
use crate::sources::manual::add_manual_tools;
use clidex::model::{Example, Links, Tool};
use std::collections::{BTreeMap, HashMap};

#[test]
fn hurl_remains_indexed_below_homebrew_discovery_threshold() {
    let formula: BrewFormula = serde_json::from_value(serde_json::json!({
        "name": "hurl",
        "desc": "Run and Test HTTP Requests with plain text and curl",
        "homepage": "https://hurl.dev"
    }))
    .unwrap();
    let analytics = HashMap::from([("hurl".into(), 4_981)]);
    let mut tools = Vec::new();
    let formulae = std::slice::from_ref(&formula);

    add_homebrew_cli_tools(&mut tools, formulae);
    discover_from_homebrew(&mut tools, formulae, &analytics);

    assert_eq!(
        tools.len(),
        1,
        "hurl should appear once in the generated index"
    );
    let hurl = &tools[0];
    assert_eq!(hurl.name, "hurl");
    assert_eq!(hurl.install["brew"], "brew install hurl");
}

#[tokio::test]
async fn metadata_validation_rejects_libraries_and_preserves_stale_stars() {
    assert_eq!(npm_binary(&serde_json::json!({"name":"chalk"})), None);
    assert_eq!(
        npm_binary(&serde_json::json!({"name":"@scope/cli", "bin":{"run-cli":"index.js"}})),
        Some("run-cli".into())
    );
    assert_eq!(
        crate_binary(
            &serde_json::json!({"crate":{"max_stable_version":"1.0"},"versions":[{"num":"1.0","bin_names":[]}]})
        ),
        None
    );
    assert_eq!(
        crate_binary(
            &serde_json::json!({"crate":{"max_stable_version":"1.0"},"versions":[{"num":"1.0","bin_names":["rg"]}]})
        ),
        Some("rg".into())
    );
    assert!(same_repository(
        Some("git+https://github.com/Owner/Repo.git"),
        Some("https://github.com/owner/repo/releases/v1")
    ));
    assert!(!same_repository(
        Some("https://github.com/kislyuk/yq"),
        Some("https://github.com/mikefarah/yq")
    ));
    let mut tool: Tool = serde_json::from_value(serde_json::json!({
        "name":"yq", "desc":"YAML processor", "category":"Data",
        "links":{"repo":"https://github.com/kislyuk/yq"}
    }))
    .unwrap();
    let formula: BrewFormula = serde_json::from_value(serde_json::json!({
        "name":"yq", "homepage":"https://github.com/mikefarah/yq"
    }))
    .unwrap();
    enrich_with_homebrew(std::slice::from_mut(&mut tool), &[formula]);
    assert!(tool.install.is_empty());
    let correct: BrewFormula = serde_json::from_value(serde_json::json!({
        "name":"python-yq", "homepage":"https://github.com/kislyuk/yq"
    }))
    .unwrap();
    enrich_with_homebrew(std::slice::from_mut(&mut tool), &[correct]);
    assert_eq!(tool.install["brew"], "brew install python-yq");
    let formulae: Vec<BrewFormula> = serde_json::from_value(serde_json::json!([
        {"name":"vegeta","desc":"HTTP load testing tool and library","homepage":"https://github.com/tsenart/vegeta"},
        {"name":"libuv","desc":"Multi-platform support library","homepage":"https://github.com/libuv/libuv"}
    ])).unwrap();
    let mut discovered = Vec::new();
    discover_from_homebrew(&mut discovered, &formulae, &HashMap::new());
    assert_eq!(
        discovered
            .iter()
            .map(|tool| tool.name.as_str())
            .collect::<Vec<_>>(),
        vec!["vegeta"]
    );

    let mut other = tool.clone();
    other.links.repo = Some("https://github.com/mikefarah/yq".into());
    let mut distinct = vec![tool.clone(), other];
    deduplicate(&mut distinct);
    assert_eq!(distinct.len(), 2);
    assert!(is_cache_fresh(Some(1000), 1001, 3));
    assert!(!is_cache_fresh(Some(1000), 1000 + 3 * 86400, 3));
    assert!(!is_cache_fresh(None, 1001, 3));
    tool.stars = Some(42);
    tool.last_updated = Some("2020-01-01T00:00:00Z".into());
    let cache = HashMap::from([(("kislyuk".into(), "yq".into()), tool.clone())]);
    tool.stars = None;
    enrich_with_github(
        std::slice::from_mut(&mut tool),
        &reqwest::Client::new(),
        0,
        &cache,
        3,
    )
    .await;
    assert_eq!(tool.stars, Some(42));
    assert_eq!(tool.last_updated.as_deref(), Some("2020-01-01T00:00:00Z"));
    assert_eq!(tool.github_fetched_at, None);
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
fn repology_installs_require_the_same_homebrew_formula() {
    let packages: Vec<serde_json::Value> = serde_json::from_str(
        r#"[
            {"repo": "homebrew", "srcname": "ripgrep"},
            {"repo": "arch", "srcname": "ripgrep", "binname": "ripgrep"},
            {"repo": "alpine_edge", "srcname": "ripgrep", "binname": "ripgrep-doc"},
            {"repo": "alpine_edge", "srcname": "ripgrep", "binname": "ripgrep"},
            {"repo": "scoop", "binname": "ripgrep"},
            {"repo": "debian_unstable", "srcname": "rust-ripgrep"}
        ]"#,
    )
    .unwrap();
    assert_eq!(
        repology_installs("ripgrep", Some("rg"), &packages).unwrap(),
        vec![
            ("pacman".into(), "pacman -S ripgrep".into()),
            ("apk".into(), "apk add ripgrep".into()),
            ("scoop".into(), "scoop install ripgrep".into()),
        ]
    );
    assert!(repology_installs("other", None, &packages).is_none());
    let mut cask = tool_with_links("obsidian", None, None);
    cask.install
        .insert("brew".into(), "brew install --cask obsidian".into());
    assert_eq!(homebrew_formula(&cask), None);
}

#[test]
fn add_manual_tools_includes_required_terraform_metadata() {
    let mut tools = Vec::new();

    add_manual_tools(&mut tools);

    let terraform = tools
        .iter()
        .find(|tool| tool.name == "terraform")
        .expect("terraform should be present in every generated index");
    assert_eq!(terraform.binary.as_deref(), Some("terraform"));
    assert_eq!(
        terraform.install.get("brew").map(String::as_str),
        Some("brew install hashicorp/tap/terraform")
    );
    assert_eq!(
        terraform.links.repo.as_deref(),
        Some("https://github.com/hashicorp/terraform")
    );
}

#[test]
fn add_manual_tools_does_not_duplicate_existing_terraform() {
    let mut tools = vec![Tool {
        name: "Terraform".to_string(),
        binary: Some("terraform".to_string()),
        desc: "existing".to_string(),
        category: "Cloud".to_string(),
        tags: Vec::new(),
        install: BTreeMap::new(),
        stars: None,
        brew_installs_365d: None,
        links: Links::default(),
        last_updated: None,
        github_fetched_at: None,
        examples: Vec::new(),
        repology_fetched_at: None,
    }];

    add_manual_tools(&mut tools);

    assert_eq!(
        tools
            .iter()
            .filter(|tool| tool.name.eq_ignore_ascii_case("terraform"))
            .count(),
        1
    );
}
