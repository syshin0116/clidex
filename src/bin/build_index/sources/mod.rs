//! Where tools come from. Each source returns candidates or an error; `collect`
//! decides whether an error or a thin result is survivable.

mod homebrew;
mod lists;
mod manual;
pub(crate) mod registries;

#[cfg(test)]
mod tests;

use crate::candidate::Candidate;
use crate::state::State;

/// Fetch every source. Floors sit well below today's yield (in comments), so
/// they catch outages and format changes, not drift.
pub(crate) async fn collect(
    client: &reqwest::Client,
    state: &mut State,
    now: u64,
) -> Result<Vec<Candidate>, String> {
    let (formulae, casks, npm, crates, pypi, cli_apps, toolleeo, tuis) = tokio::join!(
        homebrew::formulae(client),
        homebrew::casks(client),
        registries::npm(client),
        registries::crates_io(client),
        registries::pypi(client),
        lists::awesome_cli_apps(client),
        lists::toolleeo(client),
        lists::awesome_tuis(client),
    );
    let mut candidates = manual::tools();
    for (source, floor, result) in [
        ("homebrew-formulae", 4_000, formulae), // 5,195
        ("homebrew-casks", 90, casks),          // 139
        ("npm", 30, npm),                       // 47
        ("crates.io", 10, crates),              // 22
        ("pypi", 25, pypi),                     // 38
        ("awesome-cli-apps", 400, cli_apps),    // 551
        ("toolleeo", 1_700, toolleeo),          // 2,224
        ("awesome-tuis", 500, tuis),            // 676
    ] {
        candidates.extend(state.settle(source, floor, result, now)?);
    }
    Ok(candidates)
}
