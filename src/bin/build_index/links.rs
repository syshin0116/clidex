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

/// Domains under which every host or path is a different project.
const SHARED_DOMAINS: &[&str] = &[
    "apache.org",
    "bitbucket.org",
    "codeberg.org",
    "codeberg.page",
    "crates.io",
    "debian.org",
    "freedesktop.org",
    "github.com",
    "github.io",
    "gitlab.com",
    "gitlab.io",
    "gnome.org",
    "gnu.org",
    "google.com",
    "herokuapp.com",
    "invisible-island.net",
    "kde.org",
    "kernel.org",
    "microsoft.com",
    "mozilla.org",
    "netlify.app",
    "nongnu.org",
    "npmjs.com",
    "pages.dev",
    "pypi.org",
    "readthedocs.io",
    "sourceforge.net",
    "sr.ht",
    "suckless.org",
    "vercel.app",
    "wikipedia.org",
];

fn under(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain)
        .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// Whether the host itself serves many projects, told apart by path.
pub(crate) fn forge_host(host: &str) -> bool {
    SHARED_DOMAINS.contains(&host)
        || ["gist.github.com", "git.sr.ht", "sites.google.com"].contains(&host)
}

/// What a link says about which project it belongs to. Two links with the same
/// key belong to the same project or at least to the same site: subdomains of a
/// project's own domain are equal, projects on a shared host are not.
pub(crate) fn site_key(url: &str) -> Option<String> {
    let host = url_host(url)?
        .replace(".sourceforge.io", ".sourceforge.net")
        .replace(".rtfd.io", ".readthedocs.io")
        .replace("git.sr.ht", "sr.ht");
    let path = url.split_once("://")?.1;
    let path = path.split(['?', '#']).next()?.trim_end_matches('/');
    let path = path.trim_end_matches(".git").to_lowercase();
    let segments: Vec<&str> = path.split('/').skip(1).collect();
    if let ("sourceforge.net", ["projects" | "p", project, ..]) = (&*host, &*segments) {
        return Some(format!("{project}.sourceforge.net"));
    }
    if let ("gnu.org", ["software", project, ..]) = (&*host, &*segments) {
        return Some(format!("gnu.org/software/{project}"));
    }
    if SHARED_DOMAINS.iter().any(|domain| under(&host, domain)) {
        // `name.github.io` is one project's host only together with its path.
        let own_host = under(&host, "sourceforge.net") || under(&host, "readthedocs.io");
        return Some(if own_host && !forge_host(&host) {
            host
        } else {
            format!("{host}/{}", segments.join("/"))
        });
    }
    let labels: Vec<&str> = host.split('.').collect();
    // `example.co.uk` needs three labels, `example.org` two.
    let country = labels.len() > 2
        && labels[labels.len() - 1].len() == 2
        && labels[labels.len() - 2].len() <= 3;
    let keep = if country { 3 } else { 2 };
    Some(labels[labels.len().saturating_sub(keep)..].join("."))
}
