use std::time::Duration;

const USER_AGENT: &str = "clidex-index-builder (+https://github.com/syshin0116/clidex)";
const ATTEMPTS: u32 = 3;
/// Longest one registry may hold up a build. Slow days do fewer lookups, and the
/// rotation picks up the rest next time.
pub(crate) const TIME_BUDGET: Duration = Duration::from_secs(12 * 60);

pub(crate) fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|error| error.to_string())
}

/// GET a required document. Error statuses are failures, and transient ones are
/// retried, so a moved file cannot pass as an empty source.
pub(crate) async fn fetch(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let mut attempt = 1;
    loop {
        let result = async {
            let response = client.get(url).send().await?.error_for_status()?;
            response.bytes().await
        }
        .await;
        match result {
            Ok(body) => return Ok(body.to_vec()),
            Err(error) => {
                let permanent = error.status().is_some_and(|status| {
                    status.is_client_error() && status.as_u16() != 429 && status.as_u16() != 408
                });
                if permanent || attempt == ATTEMPTS {
                    return Err(format!("{url}: {error}"));
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(2u64.pow(attempt))).await;
        attempt += 1;
    }
}

pub(crate) async fn fetch_text(client: &reqwest::Client, url: &str) -> Result<String, String> {
    String::from_utf8(fetch(client, url).await?).map_err(|error| format!("{url}: {error}"))
}

pub(crate) async fn fetch_json<T: serde::de::DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
) -> Result<T, String> {
    serde_json::from_slice(&fetch(client, url).await?).map_err(|error| format!("{url}: {error}"))
}

/// Result of looking one key up in a registry.
pub(crate) enum Lookup {
    Found(serde_json::Value),
    Missing,
    /// Timeout, server error, or malformed body: says nothing about the key.
    Failed,
    RateLimited,
}

pub(crate) async fn lookup(client: &reqwest::Client, url: &str) -> Lookup {
    let request = client.get(url).timeout(Duration::from_secs(20));
    match request.send().await {
        Ok(response) if response.status().is_success() => match response.json().await {
            Ok(body) => Lookup::Found(body),
            Err(_) => Lookup::Failed,
        },
        Ok(response) if matches!(response.status().as_u16(), 404 | 410) => Lookup::Missing,
        Ok(response) if matches!(response.status().as_u16(), 403 | 429) => Lookup::RateLimited,
        _ => Lookup::Failed,
    }
}

/// [`lookup`] for a package that must be accounted for: `None` means it does
/// not exist, and anything inconclusive is an error after a few attempts.
pub(crate) async fn require(
    client: &reqwest::Client,
    url: &str,
) -> Result<Option<serde_json::Value>, String> {
    for attempt in 1..=ATTEMPTS {
        match lookup(client, url).await {
            Lookup::Found(body) => return Ok(Some(body)),
            Lookup::Missing => return Ok(None),
            Lookup::Failed | Lookup::RateLimited => {
                tokio::time::sleep(Duration::from_secs(2u64.pow(attempt))).await;
            }
        }
    }
    Err(format!("{url}: no answer after {ATTEMPTS} attempts"))
}
