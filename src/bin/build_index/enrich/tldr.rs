use crate::links::{same_repository, set_docs, url_host};
use clidex::model::{Example, Tool};

pub(crate) const MAX_EXAMPLES: usize = 3;

/// Platform directories of an unpacked tldr-pages archive, most general first.
pub(crate) const TLDR_PLATFORMS: &[&str] = &["common", "linux", "osx", "windows"];

/// A parsed tldr page: its "More information" link and its examples.
pub(crate) struct TldrPage {
    pub(crate) more_information: Option<String>,
    pub(crate) examples: Vec<Example>,
}

/// Parse tldr markdown: `- description:` lines, each followed by a backticked command.
pub(crate) fn parse_tldr_page(markdown: &str) -> TldrPage {
    let mut page = TldrPage {
        more_information: None,
        examples: Vec::new(),
    };
    let mut description: Option<String> = None;
    for line in markdown.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("> More information: <") {
            page.more_information = rest.split('>').next().map(str::to_owned);
        } else if let Some(text) = line.strip_prefix("- ") {
            description = Some(text.trim_end_matches(':').to_owned());
        } else if let Some(command) = line.strip_prefix('`').and_then(|l| l.strip_suffix('`')) {
            if let Some(description) = description.take() {
                page.examples.push(Example {
                    description,
                    command: command.to_owned(),
                });
            }
        }
    }
    page
}

/// A tldr page belongs to a tool only when its "More information" link points
/// at the tool's GitHub repository or its homepage host. Page names alone
/// collide (Taskwarrior and go-task are both `task`).
pub(crate) fn tldr_page_matches(tool: &Tool, more_information: Option<&str>) -> bool {
    let Some(url) = more_information else {
        return false;
    };
    if same_repository(Some(url), tool.links.repo.as_deref()) {
        return true;
    }
    let host = url_host(url);
    host.is_some()
        && host != Some("github.com".into())
        && [tool.links.homepage.as_deref(), tool.links.repo.as_deref()]
            .into_iter()
            .flatten()
            .any(|link| url_host(link) == host)
}

/// Attach up to [`MAX_EXAMPLES`] tldr examples to each tool whose page matches
/// it, and use the page's "More information" link as its docs link.
pub(crate) fn enrich_with_tldr(tools: &mut [Tool], pages_dir: &std::path::Path) -> usize {
    let mut matched = 0;
    for tool in tools.iter_mut() {
        let names: Vec<String> = [tool.binary.as_deref(), Some(tool.name.as_str())]
            .into_iter()
            .flatten()
            .map(str::to_lowercase)
            .collect();
        let page = names.iter().find_map(|name| {
            TLDR_PLATFORMS.iter().find_map(|platform| {
                let markdown =
                    std::fs::read_to_string(pages_dir.join(platform).join(format!("{name}.md")))
                        .ok()?;
                let page = parse_tldr_page(&markdown);
                tldr_page_matches(tool, page.more_information.as_deref()).then_some(page)
            })
        });
        let Some(page) = page else {
            continue;
        };
        set_docs(tool, page.more_information.as_deref());
        if !page.examples.is_empty() {
            tool.examples = page.examples.into_iter().take(MAX_EXAMPLES).collect();
            matched += 1;
        }
    }
    matched
}
