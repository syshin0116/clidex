use crate::links::same_repository;
use clidex::model::Tool;
use std::collections::HashMap;

/// Deduplicate tools by repo URL and name, merging data from duplicates
pub(crate) fn deduplicate(tools: &mut Vec<Tool>) {
    // Phase 1: collect merge pairs, then merge by repository URL.
    let mut by_repo: HashMap<String, usize> = HashMap::new();
    let mut to_remove = Vec::new();
    // (target_idx, source_idx) pairs for merging
    let mut merge_pairs: Vec<(usize, usize)> = Vec::new();

    for (i, tool) in tools.iter().enumerate() {
        if let Some(ref repo) = tool.links.repo {
            let key = repo
                .trim_end_matches('/')
                .trim_end_matches(".git")
                .to_lowercase();
            if let Some(&prev_idx) = by_repo.get(&key) {
                merge_pairs.push((prev_idx, i));
                to_remove.push(i);
            } else {
                by_repo.insert(key, i);
            }
        }
    }

    // Apply merges (source into target)
    for (target_idx, source_idx) in &merge_pairs {
        let other = tools[*source_idx].clone();
        let base = &mut tools[*target_idx];

        // Keep longer description
        if other.desc.len() > base.desc.len() {
            base.desc = other.desc;
        }
        // Merge install methods
        for (k, v) in other.install {
            base.install.entry(k).or_insert(v);
        }
        // Merge tags
        for tag in other.tags {
            if !base.tags.contains(&tag) {
                base.tags.push(tag);
            }
        }
        // Keep higher stars
        match (base.stars, other.stars) {
            (None, Some(s)) => base.stars = Some(s),
            (Some(a), Some(b)) if b > a => base.stars = Some(b),
            _ => {}
        }
        if base.binary.is_none() {
            base.binary = other.binary;
        }
        if base.last_updated.is_none() {
            base.last_updated = other.last_updated;
        }
        if base.github_fetched_at.is_none() {
            base.github_fetched_at = other.github_fetched_at;
        }
        if base.links.llms_txt.is_none() {
            base.links.llms_txt = other.links.llms_txt;
        }
        // Fill empty links
        if base.links.homepage.is_none() {
            base.links.homepage = other.links.homepage;
        }
        if base.links.docs.is_none() {
            base.links.docs = other.links.docs;
        }
        // Keep brew_installs_365d
        if base.brew_installs_365d.is_none() {
            base.brew_installs_365d = other.brew_installs_365d;
        }
    }

    // Phase 2: Merge by name (for entries without repo URL)
    let mut by_name: HashMap<String, usize> = HashMap::new();
    for (i, tool) in tools.iter().enumerate() {
        if to_remove.contains(&i) {
            continue;
        }
        let key = tool.name.to_lowercase();
        if let Some(&prev_idx) = by_name.get(&key) {
            if to_remove.contains(&prev_idx) {
                by_name.insert(key, i);
                continue;
            }
            let prev = &tools[prev_idx];
            if let (Some(a), Some(b)) = (&prev.links.repo, &tool.links.repo) {
                if !same_repository(Some(a), Some(b))
                    && a.trim_end_matches('/') != b.trim_end_matches('/')
                {
                    continue;
                }
            }
            let prev_score = prev.install.len() + prev.tags.len() + prev.stars.is_some() as usize;
            let cur_score = tool.install.len() + tool.tags.len() + tool.stars.is_some() as usize;
            if cur_score > prev_score {
                to_remove.push(prev_idx);
                by_name.insert(key, i);
            } else {
                to_remove.push(i);
            }
        } else {
            by_name.insert(key, i);
        }
    }

    to_remove.sort_unstable();
    to_remove.dedup();
    for idx in to_remove.into_iter().rev() {
        tools.remove(idx);
    }
}
