use clidex::model::{Index, Tool};
use std::collections::HashMap;

pub(crate) fn is_cache_fresh(fetched_at: Option<u64>, now: u64, max_age_days: u64) -> bool {
    fetched_at
        .and_then(|fetched| now.checked_sub(fetched))
        .is_some_and(|age| age < max_age_days.saturating_mul(86400))
}

pub(crate) fn load_previous_tools(path: &str) -> HashMap<String, Tool> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|content| serde_norway::from_str::<Index>(&content).ok())
        .map(|index| {
            index
                .tools
                .into_iter()
                .map(|tool| (tool.name.clone(), tool))
                .collect()
        })
        .unwrap_or_default()
}
