//! Links to `llms.txt` files on project homepages.

use crate::links::{forge_host, url_host};
use crate::state::Lookups;
use clidex::model::Tool;
use futures::StreamExt;
use std::time::Duration;

const BUDGET: usize = 1_500;
const CONCURRENCY: usize = 20;

fn llms_txt_url(tool: &Tool) -> Option<String> {
    let homepage = tool.links.homepage.as_deref()?;
    let host = url_host(homepage)?;
    let base = homepage.split(['#', '?']).next()?.trim_end_matches('/');
    (!forge_host(&host)).then(|| format!("{base}/llms.txt"))
}

/// `Some(found)` when the server gave a clear answer. Sites that serve their
/// home page for every path answer 200 with HTML, which is a no.
async fn probe(client: &reqwest::Client, url: &str) -> Option<bool> {
    let request = client.head(url).timeout(Duration::from_secs(8));
    let response = request.send().await.ok()?;
    if response.status().is_server_error() || response.status().as_u16() == 429 {
        return None;
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let text = ["text/plain", "text/markdown"]
        .iter()
        .any(|kind| content_type.starts_with(kind));
    Some(response.status().is_success() && text)
}

pub(crate) async fn refresh(
    client: &reqwest::Client,
    tools: &[Tool],
    lookups: &mut Lookups,
    now: u64,
) {
    let keys: Vec<String> = tools.iter().filter_map(llms_txt_url).collect();
    lookups.retain_keys(&keys);
    let due = lookups.due(&keys, now, BUDGET);
    let looked_up = due.len();
    let answers: Vec<(String, Option<bool>)> = futures::stream::iter(due)
        .map(|url| async move {
            let answer = probe(client, &url).await;
            (url, answer)
        })
        .buffer_unordered(CONCURRENCY)
        .collect()
        .await;
    for (url, answer) in answers {
        match answer {
            Some(found) => lookups.record(&url, now, found.then_some(true.into())),
            None => lookups.record_failure(&url, now),
        }
    }
    eprintln!("llms.txt: {looked_up} sites probed");
}

pub(crate) fn apply(tools: &mut [Tool], lookups: &Lookups) {
    for tool in tools {
        tool.links.llms_txt = llms_txt_url(tool).filter(|url| lookups.data(url).is_some());
    }
}
