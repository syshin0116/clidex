use clidex::model::{Links, Tool};

pub(crate) fn parse_github_repo(url: &str) -> Option<(String, String)> {
    let url = reqwest::Url::parse(url.trim().trim_start_matches("git+")).ok()?;
    if url.host_str()? != "github.com" {
        return None;
    }
    let mut parts = url.path_segments()?;
    let owner = parts.next()?.to_lowercase();
    let repo = parts.next()?.trim_end_matches(".git").to_lowercase();
    if owner.is_empty() || repo.is_empty() {
        return None;
    }
    Some((owner, repo))
}

pub(crate) fn same_repository(a: Option<&str>, b: Option<&str>) -> bool {
    a.and_then(parse_github_repo)
        .zip(b.and_then(parse_github_repo))
        .is_some_and(|(a, b)| a == b)
}

/// A documentation link worth storing: http(s), not docs.rs (the library API
/// docs of what is a binary crate here), and not a repository root, README, or
/// a copy of the homepage or repository link the entry already has.
pub(crate) fn docs_link(url: &str, links: &Links) -> Option<String> {
    let url = url.trim();
    let parsed = reqwest::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?.trim_start_matches("www.").to_lowercase();
    if host == "docs.rs" {
        return None;
    }
    if host == "github.com" && parsed.fragment().is_none() {
        let segments: Vec<_> = parsed.path_segments()?.filter(|s| !s.is_empty()).collect();
        let readme = segments
            .last()
            .is_some_and(|s| s.to_lowercase().starts_with("readme"));
        if segments.len() <= 2 || readme {
            return None;
        }
    }
    let normalized = |link: &str| link.trim().trim_end_matches('/').to_lowercase();
    let duplicate = [links.homepage.as_deref(), links.repo.as_deref()]
        .into_iter()
        .flatten()
        .any(|link| normalized(link) == normalized(url));
    (!duplicate).then(|| url.to_owned())
}

pub(crate) fn set_docs(tool: &mut Tool, url: Option<&str>) {
    if tool.links.docs.is_none() {
        tool.links.docs = url.and_then(|url| docs_link(url, &tool.links));
    }
}

pub(crate) fn url_host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?.to_lowercase();
    Some(host.trim_start_matches("www.").to_owned())
}
