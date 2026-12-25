# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Fixed

- Short and filler words in a description or tag no longer match longer query terms. `a` had counted as a match for `archive`, and `for` for `formatter`.

## [0.5.1] - 2026-12-17

### Security

- Update rmcp, serde_json, and url to clear RUSTSEC-2026-0462, -0592, -0649, -0650, and -0659.

### Changed

- Homebrew formulae are now admitted by the commands they install, plus a minimum install count. Previously a GitHub homepage or description keywords decided, which let in unused packages and left out tools such as `caddy`, `hf`, and `poppler`. Less installed formulae get in with 1,000 GitHub stars or a place on a curated list.
- Homebrew casks must put a command on `PATH`. Matching the text "cli" had let in GUI apps such as Amazon Music and ClickUp.
- `binary` is filled in from Homebrew, so `nvim`, `delta`, and `ag` resolve to their tools.
- All of toolleeo/cli-apps and awesome-tuis is indexed. Most of awesome-tuis had failed to parse. modern-unix is no longer a source; its tools are covered by the others.
- Tools that share a name are listed as `owner/name`, except the most popular one.
- `info` and the MCP lookup prefer a tool's own name over another tool's command.
- Search gives popularity more weight and reads it on a log scale. On 60 everyday queries in `tests/data/search_benchmark.tsv`, the expected tool is first for 41 instead of 29.
- The index builder is split into modules and carries state between builds in `collect-state.json`. The `*_LIMIT` variables are gone.

### Fixed

- Category keywords match whole words or word starts. `age ` had matched "manage " and "package ", which filed `uv`, `go`, and `nvm` under encryption.
- One missing tool no longer blocks the daily index build. A source that breaks is served from its last good result for up to seven days, and then fails the build.
- crates.io, npm, and llms.txt lookups now rotate through every tool. Each build used to start again from the top of the list and never reached the rest.
- Keep Hurl in the index when its Homebrew install count falls below the discovery threshold.
- `links.docs` was set for only 2 tools. The index builder now fills it from crates.io `documentation`, PyPI `project_urls`, and the "More information" link of a matching tldr page, skipping docs.rs, README files, and copies of the repository or homepage link.

## [0.5.0] - 2026-11-03

### Security

- Update rustls, rustls-webpki, quinn-proto, and webpki roots to clear RUSTSEC-2026-0285, -0338 to -0342, -0346, -0348, -0349, and -0381 to -0383.
- Resolve dependencies against the declared MSRV (`resolver = "3"`) and build release binaries with `--locked`.
- Replace the deprecated `serde_yaml` (unmaintained `unsafe-libyaml`, RUSTSEC-2024-0449) with the API-compatible `serde_norway`; YAML output is unchanged.
- Audit dependencies weekly so advisories published between code changes surface as issues.
- Report a missing home directory as an error that points to `CLIDEX_INDEX_PATH` instead of panicking.
- Round the README tool count down to the hundred so the index job stops committing daily.
- Verify downloaded indexes against a published SHA-256 checksum and attest index provenance (`gh attestation verify index.yaml -R syshin0116/clidex`).

### Fixed

- Return empty arrays for empty JSON/YAML searches, categories, and trending results.
- Preserve small semantic relevance scores in structured output.
- Share search behavior between positional queries and the search subcommand; honor common flags on either side of subcommands.
- Verify npm and Cargo binary metadata and project identity before adding install commands; distinguish Homebrew's yq implementations.
- Preserve cached GitHub metadata on refresh failure and expire it by fetch time.
- Fail explicit real-index tests on missing, malformed, or undersized inputs; test the builder in PR CI and search rankings before index publication.
- Validate semantic vectors without unsafe reads and bind published embeddings to their model and ordered input texts.
- Reject `-n 0`, empty queries, and malformed `trending --updated-since` dates as usage errors (exit 2) instead of returning empty results.
- Every index command, not only search, downloads a missing index in interactive terminals.

### Added

- `batch` searches multiple queries with one index load and engine build.
- `CLIDEX_INDEX_PATH` selects an isolated index and adjacent embeddings file.
- Structured stats output and semantic embedding downloads for semantic builds.
- `clidex update` sends `If-None-Match` and skips the download when the index is unchanged.
- Warn on stderr when the index is more than 14 days old; set `CLIDEX_NO_STALE_WARNING` to silence it.
- `--fields name,install,...` limits JSON/YAML tool output to the listed fields.
- Distinct exit codes (3 index unavailable, 4 tool not found, 5 update failed) and a structured error object on stderr in JSON/YAML mode. See the output contract in `docs/agent-integration.md`.
- `stats` reports the output `schema_version`.
- `clidex update` downloads the zstd-compressed index (about 330 KB instead of 2 MB) and falls back to plain YAML.
- Tools carry up to three usage `examples` from tldr-pages when the page links to the tool's own repository or homepage.
- `pacman`, `apk`, and `scoop` install commands from Repology for Homebrew formulae whose Repology project contains the same formula.
- An agent skill in `skills/clidex` for clients that load SKILL.md files.
- `clidex mcp` serves `search_tools`, `tool_info`, `compare_tools`, `trending_tools`, and `list_categories` to MCP clients over stdio, with output schemas and structured results. It downloads a missing index on startup.

### Changed

- Minimum supported Rust version is now 1.88 (from 1.86), required by `ruzstd` 0.9.1 (RUSTSEC-2026-0344) and the MCP SDK.

## [0.4.0] - 2026-04-07

### Added

- TTY auto-detection: pretty output in terminal, YAML in pipes (like `ls`, `grep`)
- `--score` flag: include relevance scores in search results
- `--yaml` flag: force YAML output (complement to `--json` and `--pretty`)
- `search` subcommand: explicit alternative to positional query (`clidex search "csv" --category data`)
- `categories` subcommand with name filter (`clidex categories git`)
- `trending --updated-since` filter: show popular tools updated after a given date
- Auto-download index on first search in interactive terminals
- Empty result suggestions: "Did you mean:", partial word re-search tips
- Install command shown in pretty search output (`$ brew install jq`)
- Description truncation based on terminal width
- Compare table adapts column width to terminal size
- 34 unit tests for core functions (edit_distance, word_boundary_match, intent_coverage, popularity_boost, etc.)
- `SearchIndex::hybrid_search()` method: semantic path now uses cached BM25 engine

### Fixed

- Category filter false positives: `contains()` → word-prefix + hierarchical + leaf segment matching
  - "File" no longer matches "Text Filters"
  - "docker" now matches "Development > Docker" (leaf segment)
- Exit code semantics: empty search/browse results → exit 0, lookup not-found → exit 1
- Non-interactive auto-download: CI/pipes get error message instead of silent network calls
- `to_lowercase()` cached outside per-tool loop (avoids redundant computation)
- Standalone `hybrid_search()` deprecated in favor of `SearchIndex::hybrid_search()`

### Changed

- Default output: TTY → pretty, pipe → YAML (previously always YAML)
- Score output uses `SearchResultOutput` wrapper instead of injecting into Tool schema
- `trending --since` renamed to `--updated-since` for clarity (filters by repo activity, not popularity growth)
- `trending` description changed to "Show popular tools (sorted by GitHub stars)"
- README rewritten: quickstart section, unified tool count (5,000+), new features documented
- Cargo installs only the user-facing `clidex` binary; the index builder is now an internal feature
- Release archives include SHA-256 checksums, which the install script verifies
- CI now checks Rust 1.86 MSRV, dependencies, semantic builds, formatting, and search quality
- GitHub Actions are commit-pinned and Dependabot monitors Rust and workflow dependencies
- Replaced the unmaintained `atty` dependency with the standard library and updated vulnerable transitive dependencies
- Updated direct Rust dependencies and GitHub Actions to their current stable releases
- Guaranteed Terraform is present in generated indexes and added a pre-publish index quality gate
- Added contribution, security, issue, pull request, and agent integration documentation
- SearchIndex used in CLI main entry point (both lexical and semantic paths)

## [0.3.0] - 2026-04-05

### Added

- Levenshtein edit distance for typo correction (`ripgrpe` → `ripgrep`, `zoxdie` → `zoxide`)
- crates.io category-based discovery (command-line-utilities, development-tools, etc.)
- PyPI/pipx discovery with 39 seed Python CLI tools
- `pipx` install method in output schema
- Real index integration tests (5,277 tools): ranking, precision, typo, relevance, performance
- Index coverage tests: 67 must-have tools, category breadth, ecosystem presence, regression guard
- Adversarial test fixtures: 8 competing tools (ag, gitui, lsd, curlie, difftastic, dasel, yq, navi)
- `assert_ranks_above` helper for ranking order verification

### Fixed

- Fuzzy anchor too strict: high-confidence fuzzy matches now pass without substring anchor
- Synonym-only matches killed by `covered == 0` gate: now checks expanded terms
- `intent_coverage` substring matching: replaced with token-aware `word_boundary_match`
- `desc_bonus` aligned with `word_boundary_match` for scoring consistency
- Edit distance skipped for multi-word queries (performance: prevents O(n*m) on 5,000+ tools)

### Changed

- Recall test threshold raised from 85% to 95%
- Test fixture expanded from 20 to 28 tools (with adversarial competitors)
- Many `top 5` assertions tightened to `top 3`
- Synonym scoring reflected in ranking (0.5x weight), not just gate pass
- Edit distance threshold scaled by query length (4-5 chars: ≤1, 6+ chars: ≤2)
- README and llms.txt updated with current search algorithm and data sources

## [0.2.0] - 2026-03-14

### Added

- crates.io enrichment (42 cargo install commands)
- npm enrichment (12 npm install -g commands)
- Published to crates.io
- Windows installation support
- `--pretty` flag for human-readable output

### Changed

- Default output format from Pretty to YAML (agent-first design)
- Replaced `--yaml` flag with `--pretty` flag
- Improved install.sh to detect ~/.cargo/bin and warn about duplicate binaries

## [0.1.0] - 2026-03-14

### Added

- BM25 search with synonym expansion, category boost, and popularity boost
- awesome-cli-apps parser (427 tools)
- Homebrew enrichment (brew install commands)
- GitHub API integration (stars, last_updated)
- Pretty-printed output format
- Subcommands: search, info, compare, trending, categories, stats, update
- Cross-platform binaries (Linux x86/arm, macOS x86/arm, Windows)
- install.sh for Linux/macOS
- MIT license

[Unreleased]: https://github.com/syshin0116/clidex/compare/v0.5.1...HEAD
[0.5.1]: https://github.com/syshin0116/clidex/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/syshin0116/clidex/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/syshin0116/clidex/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/syshin0116/clidex/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/syshin0116/clidex/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/syshin0116/clidex/releases/tag/v0.1.0
