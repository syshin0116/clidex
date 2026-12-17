/// Well-known CLI tool aliases (tool name → common binary/alias names)
pub(crate) const KNOWN_ALIASES: &[(&str, &[&str])] = &[
    ("ripgrep", &["rg"]),
    ("fd", &["fd-find"]),
    ("bat", &["batcat"]),
    ("eza", &["exa"]),
    ("dust", &["du-dust"]),
    ("bottom", &["btm"]),
    ("procs", &["ps"]),
    ("tokei", &["cloc", "loc"]),
    ("hyperfine", &["bench"]),
    ("delta", &["git-delta"]),
    ("zoxide", &["z", "cd"]),
    ("The Fuck", &["thefuck", "fuck"]),
    ("youtube-dl", &["ytdl"]),
    ("yt-dlp", &["ytdlp"]),
    ("tmux", &["multiplexer"]),
    ("dog", &["dns"]),
    ("htop", &["top", "process-monitor"]),
    ("lazygit", &["lgit"]),
    ("lazydocker", &["ldocker"]),
    ("navi", &["cheatsheet"]),
    ("tldr", &["manpage", "man"]),
    ("starship", &["prompt"]),
    ("fzf", &["fuzzy-finder"]),
];

/// Generate search tags from tool metadata
pub(crate) fn generate_tags(name: &str, desc: &str, category: &str) -> Vec<String> {
    let mut tags = Vec::new();

    for part in category.split(['>', ' ']) {
        let part = part.trim().to_lowercase();
        if part.len() > 2 && !["and", "the", "for", "with"].contains(&part.as_str()) {
            tags.push(part);
        }
    }

    let stopwords: &[&str] = &[
        "a", "an", "the", "and", "or", "but", "in", "on", "at", "to", "for", "of", "with", "by",
        "from", "is", "it", "that", "this", "as", "are", "was", "be", "has", "had", "have", "do",
        "does", "did", "will", "would", "could", "should", "may", "might", "your", "you", "its",
        "like", "into", "than", "more", "very", "just", "also", "such", "which", "their", "them",
        "been", "being", "through", "between",
    ];

    for word in desc.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_') {
        let w = word.to_lowercase();
        if w.len() > 2 && !stopwords.contains(&w.as_str()) && !tags.contains(&w) {
            tags.push(w);
        }
    }

    let name_lower = name.to_lowercase();
    if !tags.contains(&name_lower) {
        tags.push(name_lower.clone());
    }

    for (tool_name, aliases) in KNOWN_ALIASES {
        if name.eq_ignore_ascii_case(tool_name) || name_lower == tool_name.to_lowercase() {
            for alias in *aliases {
                let a = alias.to_lowercase();
                if !tags.contains(&a) {
                    tags.push(a);
                }
            }
            break;
        }
    }

    tags
}

/// Category of a tool whose description matches no rule.
pub(crate) const UNCATEGORIZED: &str = "Utilities > General";

/// Whether a word of `text` starts with `keyword`, so `test` covers "testing"
/// but not "latest". A trailing space asks for the whole word: `age ` is the
/// encryption tool, not the end of "manage" or the start of "agent".
fn has_keyword(text: &str, keyword: &str) -> bool {
    let stem = keyword.trim();
    text.match_indices(stem).any(|(start, _)| {
        let after = text[start + stem.len()..].chars().next();
        !text[..start].ends_with(char::is_alphanumeric)
            && !(keyword.ends_with(' ') && after.is_some_and(char::is_alphanumeric))
    })
}

pub(crate) fn auto_categorize(desc: &str, name: &str) -> String {
    let desc_lower = desc.to_lowercase();
    let name_lower = name.to_lowercase();
    let text = format!("{} {}", name_lower, desc_lower);

    let rules: &[(&[&str], &str)] = &[
        // --- Containers & Orchestration ---
        (
            &["docker", "container", "podman", "image layer"],
            "Development > Docker",
        ),
        (
            &["kubernetes", "k8s", "kubectl", "helm"],
            "Development > Kubernetes",
        ),
        // --- Version Control ---
        (
            &["git ", "git-", "commit", "branch", "version control"],
            "Version Control > Git",
        ),
        // --- Development Tools ---
        (
            &[
                "linter",
                "lint ",
                "linting",
                "code quality",
                "static analysis",
            ],
            "Development > Linting",
        ),
        (
            &[
                "formatter",
                "formatting",
                "prettify",
                "beautif",
                "code format",
            ],
            "Development > Formatting",
        ),
        (
            &["http client", "http request", "curl", "api client"],
            "Development > HTTP Client",
        ),
        (
            &["http test", "api test", "load test", "stress test"],
            "Development > Testing",
        ),
        (
            &["test ", "testing", "test framework", "unit test", "spec "],
            "Development > Testing",
        ),
        (
            &["benchmark", "timing", "performance", "profil"],
            "Development > Benchmarking",
        ),
        (
            &["editor", "text editor", "vim", "neovim", "nano", "ide "],
            "Development > Editor",
        ),
        (
            &["diff", "compare", "merge", "patch "],
            "Development > Diff",
        ),
        (
            &["debug", "debugger", "breakpoint", "inspect"],
            "Development > Debugging",
        ),
        (
            &["ci/cd", "ci cd", "deploy", "devops", "release", "pipeline"],
            "Development > DevOps",
        ),
        (
            &[
                "package manage",
                "package and project manage",
                "package installer",
                "dependency manage",
            ],
            "Development > Package Manager",
        ),
        (
            &[
                "version manager",
                "node.js version",
                "node manager",
                "python manager",
                "runtime manager",
            ],
            "Development > Version Manager",
        ),
        (
            &["programming language", "language server"],
            "Development > Languages",
        ),
        (
            &[
                "database", "sql", "sqlite", "postgres", "mysql", "redis", "mongo",
            ],
            "Development > Database",
        ),
        (
            &[
                "compiler",
                "transpil",
                "build tool",
                "build system",
                "makefile",
            ],
            "Development > Build",
        ),
        (
            &["documentation", "doc gen", "docstring", "apidoc"],
            "Development > Documentation",
        ),
        (
            &["repl ", "interactive interpreter", "playground"],
            "Development > REPL",
        ),
        (
            &[
                "scaffold",
                "boilerplate",
                "template",
                "cookiecutter",
                "project init",
            ],
            "Development > Scaffolding",
        ),
        (
            &["api ", "rest ", "graphql", "grpc", "protobuf"],
            "Development > API",
        ),
        // --- Files and Directories ---
        (
            &["file manager", "file explorer", "file browser"],
            "Files and Directories > File Managers",
        ),
        (
            &["search", "grep", "find files", "regex", "code search"],
            "Files and Directories > Search",
        ),
        (
            &["rename", "batch rename", "bulk rename"],
            "Files and Directories > Renaming",
        ),
        (
            &["file sync", "rsync", "backup", "mirror", "replicate"],
            "Files and Directories > Sync",
        ),
        (
            &["ls ", "list files", "list director", "directory list"],
            "Files and Directories > Listing",
        ),
        (
            &["cat ", "file viewer", "pager", "less ", "more "],
            "Files and Directories > Viewer",
        ),
        (
            &["tree ", "directory tree", "folder tree"],
            "Files and Directories > Tree",
        ),
        (
            &["file transfer", "upload", "scp ", "sftp"],
            "Files and Directories > Transfer",
        ),
        // --- Shell ---
        (
            &["shell history", "history search"],
            "Utilities > Shell History",
        ),
        (&["shell ", "bash ", "zsh ", "fish "], "Utilities > Shell"),
        (
            &["prompt", "starship", "powerline", "ps1"],
            "Utilities > Shell Prompt",
        ),
        (&["alias", "abbreviation", "shortcut"], "Utilities > Shell"),
        // --- System ---
        (
            &["monitor", "system monitor", "top ", "htop", "process"],
            "Utilities > System Monitoring",
        ),
        (
            &["disk usage", "disk space", " du "],
            "Utilities > Disk Usage",
        ),
        (
            &[
                "system info",
                "sysinfo",
                "hardware info",
                "cpu info",
                "neofetch",
            ],
            "Utilities > System Info",
        ),
        (
            &["cron", "schedule", "periodic", "timer"],
            "Utilities > Scheduling",
        ),
        (
            &["service", "daemon", "systemd", "init "],
            "Utilities > Services",
        ),
        // --- Data ---
        (
            &[
                "json",
                "yaml",
                "toml",
                "csv",
                "data process",
                "data transform",
            ],
            "Data Manipulation > Processors",
        ),
        (
            &["xml ", "xpath", "xslt", "html pars"],
            "Data Manipulation > XML",
        ),
        (
            &["convert", "transform", "translate", "encode", "decode"],
            "Data Manipulation > Conversion",
        ),
        // --- Security ---
        (
            &[
                "encrypt", "decrypt", "cipher", "crypto", "gpg", "gnupg", "pgp", "age ", "tls",
                "ssl", "openssl",
            ],
            "Security > Encryption",
        ),
        (
            &["password", "secret", "vault", "credential", "keychain"],
            "Security > Password",
        ),
        (
            &["scan", "vulnerab", "cve", "audit", "security scan"],
            "Security > Scanning",
        ),
        (
            &["firewall", "iptables", "nftables", "packet filter"],
            "Security > Firewall",
        ),
        (
            &[
                "auth ", "authent", "authoriz", "oauth", "jwt", "token", "saml",
            ],
            "Security > Authentication",
        ),
        // --- Network ---
        (
            &["network", "dns", "ping", "traceroute", "ip ", "subnet"],
            "Utilities > Networking",
        ),
        (&["ssh ", "ssh-", "remote", "tunnel"], "Utilities > SSH"),
        (
            &["proxy", "vpn", "socks", "reverse proxy"],
            "Utilities > Proxy",
        ),
        (
            &["port scan", "nmap", "netcat", "socket"],
            "Utilities > Network Tools",
        ),
        (
            &["bandwidth", "speed test", "throughput", "traffic"],
            "Utilities > Network Monitor",
        ),
        // --- Terminal ---
        (
            &["terminal emulator", "term emu"],
            "Utilities > Terminal Emulator",
        ),
        (
            &["multiplexer", "tmux", "terminal workspace", "session"],
            "Utilities > Terminal Multiplexer",
        ),
        (
            &[
                "tui ",
                "terminal ui",
                "terminal interface",
                "ncurses",
                "textual",
            ],
            "Utilities > TUI",
        ),
        (
            &["color", "colour", "ansi", "theme", "syntax highlight"],
            "Utilities > Terminal Styling",
        ),
        // --- Utilities ---
        (
            &["download", "wget", "fetch", "scrape", "crawl"],
            "Utilities > Download",
        ),
        (
            &[
                "compress",
                "decompress",
                "archive",
                "zip",
                "tar ",
                "gzip",
                "brotli",
                "zstd",
            ],
            "Utilities > Compression",
        ),
        (
            &["clipboard", "copy", "paste", "pbcopy"],
            "Utilities > Clipboard",
        ),
        (
            &[
                "log ",
                "logging",
                "log viewer",
                "log file",
                "structured log",
            ],
            "Utilities > Log Viewer",
        ),
        (
            &[
                "hex ",
                "hex viewer",
                "hexdump",
                "binary viewer",
                "binary editor",
            ],
            "Utilities > Hex Viewer",
        ),
        (
            &["watch ", "file watch", "file change", "inotify", "fswatch"],
            "Utilities > File Watching",
        ),
        (
            &["calculator", "calc ", "math", "arithmetic", "compute"],
            "Utilities > Calculator",
        ),
        (
            &["clock", "time ", "timezone", "date ", "calendar"],
            "Utilities > Time",
        ),
        (
            &["weather", "forecast", "temperature"],
            "Utilities > Weather",
        ),
        (
            &["notification", "alert", "notify"],
            "Utilities > Notification",
        ),
        (&["qrcode", "barcode", "qr "], "Utilities > QR Code"),
        // --- Media ---
        (
            &[
                "image",
                "photo",
                "picture",
                "png",
                "jpg",
                "svg",
                "screenshot",
            ],
            "Utilities > Image Processing",
        ),
        (
            &[
                "video",
                "media player",
                "stream",
                "mp4",
                "ffmpeg",
                "transcode",
            ],
            "Utilities > Media",
        ),
        (
            &["audio", "music", "sound", "mp3", "podcast", "radio"],
            "Utilities > Audio",
        ),
        (&["pdf ", "pdf-", "portable document"], "Utilities > PDF"),
        // --- Productivity ---
        (
            &["note", "todo", "task", "productivity", "kanban"],
            "Productivity > Note Taking",
        ),
        (&["presentation", "slides"], "Productivity > Presentations"),
        (
            &["email", "mail ", "smtp", "imap", "inbox"],
            "Productivity > Email",
        ),
        (
            &["chat ", "messaging", "slack", "discord", "irc"],
            "Productivity > Chat",
        ),
        (
            &["calendar", "event", "schedule", "agenda"],
            "Productivity > Calendar",
        ),
        (
            &["bookmark", "link manager", "url "],
            "Productivity > Bookmarks",
        ),
        // --- Document ---
        (&["markdown", "md "], "Utilities > Markdown"),
        (
            &["typesett", "latex", "tex ", "document", "pandoc"],
            "Utilities > Document Processing",
        ),
        (
            &["spell", "grammar", "typo", "proofread"],
            "Development > Spell Check",
        ),
        (
            &["diagram", "graph ", "chart", "plot", "visuali"],
            "Utilities > Visualization",
        ),
        // --- AI ---
        (
            &[
                "ai ",
                "llm",
                "gpt",
                "claude",
                "openai",
                "gemini",
                "copilot",
                "coding assistant",
                "machine learn",
            ],
            "AI > LLM Interaction",
        ),
        // --- Cloud & Infrastructure ---
        (&["aws ", "amazon", "s3 "], "Cloud > AWS"),
        (&["gcloud", "google cloud", "gcp"], "Cloud > GCP"),
        (&["azure", "microsoft cloud"], "Cloud > Azure"),
        (
            &[
                "terraform",
                "pulumi",
                "cloudformation",
                "infrastructure as code",
            ],
            "Cloud > IaC",
        ),
        (
            &["serverless", "lambda", "function as a service"],
            "Cloud > Serverless",
        ),
        // --- Misc ---
        (
            &["game", "entertainment", "fun ", "ascii art", "screensaver"],
            "Entertainment > Games",
        ),
        (
            &[
                "finance", "stock", "crypto", "bitcoin", "trading", "currency",
            ],
            "Utilities > Finance",
        ),
        (
            &["education", "learning", "tutorial", "flashcard"],
            "Utilities > Education",
        ),
        (&["font ", "typography"], "Utilities > Fonts"),
        (
            &["config", "dotfile", "settings", "preference"],
            "Utilities > Configuration",
        ),
        (
            &["man ", "manpage", "help ", "cheatsheet", "tldr"],
            "Utilities > Help",
        ),
    ];

    for (keywords, category) in rules {
        if keywords.iter().any(|keyword| has_keyword(&text, keyword)) {
            return category.to_string();
        }
    }

    UNCATEGORIZED.to_string()
}

#[cfg(test)]
mod tests {
    use super::auto_categorize;

    #[test]
    fn keywords_match_words_not_their_insides() {
        for (name, desc) in [
            ("nvm", "Manage multiple Node.js versions"),
            ("uv", "Extremely fast Python package and project manager"),
            ("zig", "Programming language designed for robustness"),
        ] {
            assert_ne!(auto_categorize(desc, name), "Security > Encryption");
        }
        assert_eq!(
            auto_categorize("Manage multiple Node.js versions", "nvm"),
            "Development > Version Manager"
        );
        assert_eq!(
            auto_categorize("Simple, modern file tool", "age"),
            "Security > Encryption"
        );
        assert_eq!(
            auto_categorize("Encrypts files", "x"),
            "Security > Encryption"
        );
    }
}
