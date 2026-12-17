use crate::candidate::{Candidate, Origin};

/// Tools no source lists with the right install command: vendor taps, and
/// CLIs bundled with a desktop app.
pub(crate) fn tools() -> Vec<Candidate> {
    let mut terraform = Candidate::new(
        Origin::Manual,
        "terraform",
        "Infrastructure as code CLI for building, changing, and versioning cloud and on-premises resources",
    )
    .link(Some("https://github.com/hashicorp/terraform"))
    .link(Some("https://developer.hashicorp.com/terraform"))
    .install("brew", "brew install hashicorp/tap/terraform".into());
    terraform.category = Some("Development > Cloud Infrastructure".into());
    terraform.docs = Some("https://developer.hashicorp.com/terraform/docs".into());
    terraform.commands = vec!["terraform".into()];
    terraform.tags = tags(&[
        "infrastructure-as-code",
        "iac",
        "cloud",
        "provisioning",
        "automation",
        "aws",
        "azure",
        "gcp",
    ]);

    let mut obsidian = Candidate::new(
        Origin::Manual,
        "obsidian",
        "Knowledge base CLI for managing vaults, notes, daily notes, search, tasks, tags, properties, and plugins from the terminal",
    )
    .link(Some("https://obsidian.md"))
    .install("brew", "brew install --cask obsidian".into());
    obsidian.category = Some("Productivity > Note Taking".into());
    obsidian.docs = Some("https://help.obsidian.md".into());
    obsidian.commands = vec!["obsidian".into()];
    obsidian.tags = tags(&[
        "notes",
        "knowledge-base",
        "vault",
        "markdown",
        "daily-notes",
        "pkm",
        "zettelkasten",
        "wiki",
        "bookmarks",
        "sync",
    ]);
    vec![terraform, obsidian]
}

fn tags(tags: &[&str]) -> Vec<String> {
    tags.iter().map(|tag| (*tag).to_owned()).collect()
}
