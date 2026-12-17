//! What one build leaves for the next: the last good result of every source and
//! the registry lookups made so far. Published beside the index as
//! `collect-state.json`; clients never download it.

use crate::candidate::Candidate;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(crate) const DAY: u64 = 86_400;
/// How long a broken source may be served from its last good result.
pub(crate) const MAX_CARRY_DAYS: u64 = 7;
/// How long a registry lookup stays valid.
const REFRESH_DAYS: u64 = 30;

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct State {
    #[serde(default)]
    pub(crate) sources: BTreeMap<String, Snapshot>,
    #[serde(default)]
    pub(crate) lookups: BTreeMap<String, Lookups>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Snapshot {
    pub(crate) fetched_at: u64,
    pub(crate) candidates: Vec<Candidate>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Lookups(pub(crate) BTreeMap<String, Entry>);

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Entry {
    /// Last attempt, successful or not. Orders the rotation.
    pub(crate) attempted_at: u64,
    /// Last conclusive answer; `None` until there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) checked_at: Option<u64>,
    /// The answer; `None` when the key does not exist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) data: Option<serde_json::Value>,
}

impl Lookups {
    /// Keys to look up now: never attempted first, in the given order, then the
    /// longest waiting. Every key gets its turn however long the list is.
    pub(crate) fn due(&self, keys: &[String], now: u64, budget: usize) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let mut due: Vec<(u64, &String)> = keys
            .iter()
            .filter(|key| seen.insert(*key))
            .filter_map(|key| match self.0.get(key) {
                None => Some((0, key)),
                Some(entry) => {
                    let fresh = entry
                        .checked_at
                        .is_some_and(|at| now.saturating_sub(at) < REFRESH_DAYS * DAY);
                    (!fresh).then_some((entry.attempted_at, key))
                }
            })
            .collect();
        due.sort_by_key(|(attempted_at, _)| *attempted_at);
        due.into_iter()
            .take(budget)
            .map(|(_, key)| key.clone())
            .collect()
    }

    pub(crate) fn record(&mut self, key: &str, now: u64, data: Option<serde_json::Value>) {
        self.0.insert(
            key.to_owned(),
            Entry {
                attempted_at: now,
                checked_at: Some(now),
                data,
            },
        );
    }

    /// An inconclusive attempt keeps the previous answer.
    pub(crate) fn record_failure(&mut self, key: &str, now: u64) {
        self.0.entry(key.to_owned()).or_default().attempted_at = now;
    }

    pub(crate) fn data(&self, key: &str) -> Option<&serde_json::Value> {
        self.0.get(key)?.data.as_ref()
    }

    /// Forget keys no tool asks for any more.
    pub(crate) fn retain_keys(&mut self, keys: &[String]) {
        let wanted: BTreeSet<&String> = keys.iter().collect();
        self.0.retain(|key, _| wanted.contains(key));
    }
}

impl State {
    /// A missing file is a first run. An unreadable one is an error, because
    /// treating it as empty would silently drop the carry-over.
    pub(crate) fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|error| format!("{}: {error}", path.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("{}: {error}", path.display())),
        }
    }

    pub(crate) fn save(&self, path: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec(self).map_err(|error| error.to_string())?;
        std::fs::write(path, bytes).map_err(|error| format!("{}: {error}", path.display()))
    }

    /// Accept a source's result, or fall back to its last good one for up to
    /// [`MAX_CARRY_DAYS`]. A result below `floor` counts as an outage: formats
    /// change without an HTTP error.
    pub(crate) fn settle(
        &mut self,
        source: &str,
        floor: usize,
        result: Result<Vec<Candidate>, String>,
        now: u64,
    ) -> Result<Vec<Candidate>, String> {
        let reason = match result {
            Ok(candidates) if candidates.len() >= floor => {
                eprintln!("{source}: {} tools", candidates.len());
                self.sources.insert(
                    source.to_owned(),
                    Snapshot {
                        fetched_at: now,
                        candidates: candidates.clone(),
                    },
                );
                return Ok(candidates);
            }
            Ok(candidates) => format!(
                "returned {} tools, expected at least {floor}",
                candidates.len()
            ),
            Err(error) => error,
        };
        let Some(snapshot) = self.sources.get(source) else {
            return Err(format!("{source} failed with no earlier result: {reason}"));
        };
        let age = now.saturating_sub(snapshot.fetched_at) / DAY;
        if age >= MAX_CARRY_DAYS {
            return Err(format!("{source} has failed for {age} days: {reason}"));
        }
        println!(
            "::warning title=Index source degraded::{source}: {reason}. Using {} tools from {age} days ago.",
            snapshot.candidates.len()
        );
        Ok(snapshot.candidates.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::candidate::Origin;

    fn tools(count: usize) -> Vec<Candidate> {
        vec![Candidate::new(Origin::List, "x", "y"); count]
    }

    #[test]
    fn a_broken_source_is_carried_for_a_week_and_then_fails() {
        let mut state = State::default();
        let down = || Err("404".to_owned());
        assert!(state.settle("list", 5, down(), 0).is_err(), "no history");
        assert_eq!(state.settle("list", 5, Ok(tools(6)), 0).unwrap().len(), 6);
        // Too few results is an outage as well, and must not become the new baseline.
        let thin = state.settle("list", 5, Ok(tools(1)), DAY).unwrap();
        assert_eq!(thin.len(), 6);
        assert!(state.settle("list", 5, down(), 6 * DAY).is_ok());
        assert!(state.settle("list", 5, down(), 7 * DAY).is_err());
        assert!(state.settle("list", 5, Ok(tools(5)), 8 * DAY).is_ok());
        assert!(state.settle("list", 5, down(), 9 * DAY).is_ok());
    }

    #[test]
    fn lookups_rotate_through_every_key() {
        let keys: Vec<String> = ["a", "b", "c", "a"].map(String::from).to_vec();
        let mut lookups = Lookups::default();
        assert_eq!(lookups.due(&keys, 0, 2), ["a", "b"]);
        lookups.record("a", 10, Some(1.into()));
        lookups.record_failure("b", 20);
        assert_eq!(lookups.due(&keys, 30, 9), ["c", "b"]);
        lookups.record("c", 30, None);
        // A failed attempt is retried; answers, including misses, expire.
        let later = 10 + REFRESH_DAYS * DAY;
        assert_eq!(lookups.due(&keys, later, 9), ["a", "b"]);
        lookups.record_failure("a", later);
        assert_eq!(
            lookups.data("a"),
            Some(&1.into()),
            "answer survives a failure"
        );
        lookups.retain_keys(&keys[2..3]);
        assert_eq!(lookups.0.len(), 1);
    }
}
