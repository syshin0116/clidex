use super::homebrew::{admit_cask, admit_formula, registry_package};
use super::lists::{parse_awesome_list, parse_toolleeo_csv};
use super::registries::{crate_binaries, npm_candidate, pypi_repository};
use crate::candidate::Candidate;
use serde_json::json;

fn formula(name: &str, executables: &[&str], installs: u64) -> Option<Candidate> {
    let formula = json!({
        "name": name,
        "desc": "PDF rendering library",
        "homepage": "https://example.org",
        "executables": executables,
        "urls": {"stable": {"url": "https://github.com/Owner/repo/archive/v1.tar.gz"}},
    });
    admit_formula(serde_json::from_value(formula).unwrap(), installs)
}

#[test]
fn formulae_are_admitted_by_commands_and_installs() {
    // Named after its command, or with a single command.
    assert!(formula("hurl", &["hurl", "hurlfmt"], 100).is_some());
    assert!(formula("neovim", &["nvim"], 100).is_some());
    assert!(formula("hurl", &["hurl"], 99).unwrap().uncommon);
    // Suites need more installs; what the description says does not matter.
    assert!(formula("poppler", &["pdftotext", "pdfinfo"], 1_000).is_some());
    assert!(
        formula("poppler", &["pdftotext", "pdfinfo"], 999)
            .unwrap()
            .uncommon
    );
    // nvm is a shell function, so it has no executables.
    assert!(formula("nvm", &[], 500_000).is_some());
    assert!(formula("nvm", &[], 999).unwrap().uncommon);
    // Libraries without commands, or with build helpers only.
    assert!(formula("boost", &[], 120_000).is_none());
    assert!(formula("freetype", &["freetype-config"], 75_000).is_none());
    assert!(formula("libpng", &["libpng16-config"], 97_000).is_none());
    assert!(formula("python@3.13", &["python3.13"], 900_000).is_none());
}

#[test]
fn aliases_name_the_main_command_and_the_current_version() {
    let formula = |name: &str, aliases: &[&str], executables: &[&str]| {
        let formula = json!({"name": name, "aliases": aliases, "executables": executables});
        admit_formula(serde_json::from_value(formula).unwrap(), 500)
    };
    let maven = formula("maven", &["mvn"], &["mvn", "mvnDebug"]).unwrap();
    assert_eq!(maven.primary_command(), Some("mvn"));
    let borg = formula("borgbackup", &[], &["borgfs", "borg"]).unwrap();
    assert_eq!(borg.primary_command(), Some("borg"));
    let python = formula("python@3.15", &["python", "python3"], &["python3", "pip3"]).unwrap();
    assert_eq!(python.name, "python");
    assert_eq!(python.primary_command(), Some("python3"));
    assert_eq!(python.install.unwrap().1, "brew install python");
    assert!(formula("python@3.14", &[], &["python3.14"]).is_none());
    let named_config = formula("x-config", &[], &["x-config"]);
    assert!(named_config.is_some());
    assert!(formula("gflags", &[], &["gflags_completions.sh"]).is_none());
}

#[test]
fn formula_repository_comes_from_the_source_archive() {
    let candidate = formula("neovim", &["nvim"], 500).unwrap();
    assert_eq!(candidate.homepage.as_deref(), Some("https://example.org"));
    assert!(candidate
        .repo
        .unwrap()
        .starts_with("https://github.com/Owner/repo"));
    assert_eq!(candidate.installs_365d, Some(500));
}

#[test]
fn casks_need_a_command_and_apps_must_be_command_line_tools() {
    let cask = |token: &str, desc: &str, artifacts: serde_json::Value| {
        let cask = json!({"token": token, "name": [token], "desc": desc, "artifacts": artifacts});
        admit_cask(serde_json::from_value(cask).unwrap())
    };
    let codex = cask("codex", "Coding agent", json!([{"binary": ["bin/codex"]}])).unwrap();
    assert_eq!(codex.commands, ["codex"]);
    assert_eq!(codex.install.unwrap().1, "brew install --cask codex");
    let renamed = json!([{"binary": ["ngrok-v3", {"target": "ngrok"}]}]);
    assert_eq!(
        cask("ngrok", "Tunnel", renamed).unwrap().commands,
        ["ngrok"]
    );

    let app = json!([{"app": ["X.app"]}, {"binary": ["$APPDIR/X.app/Contents/MacOS/x"]}]);
    assert!(cask("x", "GPU terminal emulator", app.clone()).is_some());
    // "client" contains "cli" but is not a command-line tool.
    assert!(cask("x", "Database client", app).is_none());
    assert!(cask(
        "clickup",
        "Project management CLI",
        json!([{"app": ["C.app"]}])
    )
    .is_none());
    let profile = json!([{"binary": ["x.sh", {"target": "$HOMEBREW_PREFIX/etc/profile.d/x.sh"}]}]);
    assert!(cask("x", "CLI", profile).is_none());
}

#[test]
fn awesome_lists_parse_in_every_layout_in_use() {
    let markdown = "\
- [Contents](#contents)
## Files
### Search
- [rg](https://github.com/BurntSushi/ripgrep) - Fast search.
- [a](https://a.dev), [b](https://github.com/o/b) \u{2013} Two tools.
<details open><summary><h2>Dashboards</h2></summary>

- [AdGuardian-Term](https://github.com/lissy93/AdGuardian-Term) A TUI dashboard
<details open><summary><h2>Libraries</h2></summary>
<h3>Python</h3>
- [textual](https://github.com/Textualize/textual) TUI framework
";
    let parsed: Vec<_> = parse_awesome_list(markdown)
        .into_iter()
        .map(|c| (c.name, c.desc, c.category.unwrap()))
        .collect();
    let row = |name: &str, desc: &str, category: &str| {
        (name.to_owned(), desc.to_owned(), category.to_owned())
    };
    assert_eq!(
        parsed,
        [
            row("rg", "Fast search", "Files > Search"),
            row("a", "Two tools", "Files > Search"),
            row("b", "Two tools", "Files > Search"),
            row("AdGuardian-Term", "A TUI dashboard", "Dashboards"),
        ]
    );
}

#[test]
fn toolleeo_rows_need_a_link() {
    let apps = "category,name,homepage,git,description\n\
        calc,h-m-m,,https://github.com/nadrad/h-m-m,\"The \"\"hmm\"\" tool, fast\"\n\
        calc,nowhere,,,No link\n";
    let parsed = parse_toolleeo_csv(apps, "label,name,description\ncalc,Calculators,x\n");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].desc, "The \"hmm\" tool, fast");
    assert_eq!(parsed[0].category.as_deref(), Some("Calculators"));
}

#[test]
fn registry_packages_need_a_command() {
    let scoped = json!({
        "name": "@angular/cli", "description": "CLI tool for Angular",
        "bin": {"ng": "bin/ng.js"},
        "repository": {"url": "git+https://github.com/angular/angular-cli.git"},
    });
    let candidate = npm_candidate("@angular/cli", &scoped).unwrap();
    assert_eq!(candidate.name, "ng");
    assert_eq!(candidate.install.unwrap().1, "npm install -g @angular/cli");
    let library = json!({"name": "chalk", "description": "Colors"});
    assert!(npm_candidate("chalk", &library).is_none());

    let krate = |bins: serde_json::Value| json!({"crate": {"max_stable_version": "1.0"}, "versions": [{"num": "1.0", "bin_names": bins}]});
    assert!(crate_binaries(&krate(json!([]))).is_empty());
    assert_eq!(crate_binaries(&krate(json!(["rg"]))), ["rg"]);

    let info = json!({"project_urls": {"Issues": "https://github.com/o/other/issues", "Source Code": "https://github.com/O/Tool/"}});
    assert_eq!(
        pypi_repository(&info).as_deref(),
        Some("https://github.com/o/tool")
    );
}

#[test]
fn source_archives_name_their_registry_package() {
    let package = |url: &str| registry_package(url);
    assert_eq!(
        package("https://registry.npmjs.org/@google/gemini-cli/-/gemini-cli-0.7.0.tgz").as_deref(),
        Some("npm:@google/gemini-cli")
    );
    assert_eq!(
        package("https://files.pythonhosted.org/packages/7a/4b/ab/pre_commit-4.0.1.tar.gz")
            .as_deref(),
        Some("pypi:pre-commit")
    );
    assert_eq!(package("https://github.com/o/r/archive/v1.tar.gz"), None);
}
