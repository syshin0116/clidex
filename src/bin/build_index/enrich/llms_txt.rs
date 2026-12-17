use crate::links::parse_github_repo;
use clidex::model::Tool;

/// Probe for llms.txt at known locations for tools with GitHub repos
pub(crate) async fn probe_llms_txt(
    tools: &mut [Tool],
    client: &reqwest::Client,
    max_probes: usize,
) {
    let mut probed = 0;
    let mut found = 0;

    for tool in tools.iter_mut() {
        if probed >= max_probes {
            break;
        }

        // Skip if already has llms.txt
        if tool.links.llms_txt.is_some() {
            continue;
        }

        // Try homepage/llms.txt first, then common patterns
        let mut urls_to_try = Vec::new();

        if let Some(ref hp) = tool.links.homepage {
            let base = hp.trim_end_matches('/');
            urls_to_try.push(format!("{}/llms.txt", base));
        }

        // Try docs site patterns
        if let Some(ref repo) = tool.links.repo {
            if let Some((owner, name)) = parse_github_repo(repo) {
                // GitHub Pages pattern
                urls_to_try.push(format!("https://{}.github.io/{}/llms.txt", owner, name));
                // readthedocs pattern
                urls_to_try.push(format!("https://{}.readthedocs.io/llms.txt", name));
            }
        }

        for url in &urls_to_try {
            probed += 1;
            if probed > max_probes {
                break;
            }

            match client
                .head(url)
                .header("User-Agent", "clidex-build/0.1")
                .timeout(std::time::Duration::from_secs(5))
                .send()
                .await
            {
                Ok(resp) if resp.status().is_success() => {
                    // Verify it's text content, not an HTML error page
                    let content_type = resp
                        .headers()
                        .get("content-type")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    if content_type.contains("text/plain")
                        || content_type.contains("text/markdown")
                        || !content_type.contains("text/html")
                    {
                        tool.links.llms_txt = Some(url.clone());
                        found += 1;
                        eprintln!("  llms.txt found: {} -> {}", tool.name, url);
                        break;
                    }
                }
                _ => {}
            }
        }
    }

    eprintln!("llms.txt: probed {} URLs, found {}", probed, found);
}
