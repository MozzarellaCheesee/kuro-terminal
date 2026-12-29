//! Zero-latency Fish/Warp-style command autosuggestion engine.
//! Loads Bash & PowerShell history once at startup and updates live in memory.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

const STARTER_COMMANDS: &[&str] = &[
    "git status",
    "git diff",
    "git add .",
    "git commit -m \"\"",
    "git push",
    "git pull",
    "git log --oneline -n 10",
    "cargo build --release",
    "cargo test",
    "cargo run",
    "ls -la",
    "ll",
    "lt",
    "fastfetch",
    "yazi",
    "yy",
    "btm",
    "rg ",
    "fd ",
    "z ",
    "clear",
    "code .",
    "npm run dev",
    "python ",
];

pub struct SuggestEngine {
    /// Newest-first deduplicated command history.
    entries: Vec<String>,
}

impl SuggestEngine {
    pub fn load() -> Self {
        let mut seen = HashSet::new();
        let mut entries = Vec::with_capacity(512);

        let home = std::env::var("USERPROFILE").unwrap_or_default();
        let appdata = std::env::var("APPDATA").unwrap_or_default();

        let sources = [
            PathBuf::from(&home).join(".bash_history"),
            PathBuf::from(&appdata)
                .join("Microsoft")
                .join("Windows")
                .join("PowerShell")
                .join("PSReadLine")
                .join("ConsoleHost_history.txt"),
        ];

        for path in sources {
            if let Ok(raw) = fs::read_to_string(&path) {
                for line in raw.lines().rev() {
                    let cmd = line.trim();
                    if Self::is_safe_entry(cmd) && seen.insert(cmd.to_string()) {
                        entries.push(cmd.to_string());
                        if entries.len() >= 3500 {
                            break;
                        }
                    }
                }
            }
        }

        for &cmd in STARTER_COMMANDS {
            if seen.insert(cmd.to_string()) {
                entries.push(cmd.to_string());
            }
        }

        Self { entries }
    }

    fn is_safe_entry(cmd: &str) -> bool {
        if cmd.len() < 2 || cmd.len() > 240 || cmd.starts_with('#') {
            return false;
        }
        let upper = cmd.to_ascii_uppercase();
        !(upper.contains("PASSWORD") || upper.contains("SECRET") || upper.contains("TOKEN="))
    }

    pub fn record(&mut self, cmd: &str) {
        let cmd = cmd.trim();
        if !Self::is_safe_entry(cmd) {
            return;
        }
        if let Some(pos) = self.entries.iter().position(|e| e == cmd) {
            self.entries.remove(pos);
        }
        self.entries.insert(0, cmd.to_string());
        if self.entries.len() > 4000 {
            self.entries.truncate(4000);
        }
    }

    /// Returns the ghost-text suffix to display after `prefix`.
    pub fn predict(&self, prefix: &str) -> Option<&str> {
        if prefix.trim().is_empty() || prefix.len() > 200 {
            return None;
        }
        // Exact case match first
        for e in &self.entries {
            if e.len() > prefix.len() && e.starts_with(prefix) {
                return Some(&e[prefix.len()..]);
            }
        }
        // ASCII case-insensitive fallback
        let p_low = prefix.to_ascii_lowercase();
        for e in &self.entries {
            if e.len() > prefix.len()
                && e.is_char_boundary(prefix.len())
                && e[..prefix.len()].to_ascii_lowercase() == p_low
            {
                return Some(&e[prefix.len()..]);
            }
        }
        None
    }

    /// Returns the leading word slice (for Ctrl+Right partial accept).
    pub fn next_word(suffix: &str) -> &str {
        let bytes = suffix.as_bytes();
        let mut i = 0;
        while i < bytes.len() && bytes[i] == b' ' {
            i += 1;
        }
        while i < bytes.len() && bytes[i] != b' ' {
            i += 1;
        }
        if i == 0 { suffix } else { &suffix[..i] }
    }
    /// Tab accepts ghost text while actively typing a word; trailing space/slash keeps shell path completion.
    pub fn should_accept_on_tab(prefix: &str) -> bool {
        !prefix.is_empty() && !prefix.ends_with([' ', '/', '\\'])
    }
}
/// Returns `None` if cursor is not at the end of line or no recognized prompt is present.
pub fn extract_command_prefix(line_before_cursor: &str, trailing_empty: bool) -> Option<String> {
    if !trailing_empty {
        return None;
    }
    let s = line_before_cursor;
    // 1. Starship / Fish / Zsh chevron prompt (`❯ `)
    if let Some(pos) = s.find("❯ ") {
        let cmd = &s[pos + "❯ ".len()..];
        if !cmd.trim().is_empty() {
            return Some(cmd.to_string());
        }
        return None;
    }
    // 2. PowerShell prompt (`PS C:\...> `)
    if s.trim_start().starts_with("PS ") {
        if let Some(pos) = s.find("> ") {
            let cmd = &s[pos + 2..];
            if !cmd.trim().is_empty() {
                return Some(cmd.to_string());
            }
            return None;
        }
    }
    // 3. Classic Bash / POSIX prompt (`$ ` or `# ` before command)
    for marker in ["$ ", "# "] {
        if let Some(pos) = s.find(marker) {
            let cmd = &s[pos + marker.len()..];
            if !cmd.trim().is_empty() {
                return Some(cmd.to_string());
            }
            return None;
        }
    }
    // 4. CMD prompt (`C:\Dir>cmd`)
    let trimmed = s.trim_start();
    if trimmed.len() > 3 && trimmed.as_bytes()[1] == b':' && trimmed.as_bytes()[2] == b'\\' {
        if let Some(pos) = trimmed.find('>') {
            let cmd = &trimmed[pos + 1..];
            if !cmd.trim().is_empty() {
                return Some(cmd.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predict_prefers_recent_exact_then_case_insensitive() {
        let mut eng = SuggestEngine { entries: vec![] };
        eng.record("git status");
        eng.record("git checkout main");
        assert_eq!(eng.predict("git ch"), Some("eckout main"));
        assert_eq!(eng.predict("GIT ST"), Some("atus"));
        assert_eq!(eng.predict("git checkout main"), None);
        assert_eq!(SuggestEngine::next_word("eckout main"), "eckout");
        assert_eq!(SuggestEngine::next_word(" --release"), " --release");
        assert!(SuggestEngine::should_accept_on_tab("git st"));
        assert!(!SuggestEngine::should_accept_on_tab("cd "));
        assert!(!SuggestEngine::should_accept_on_tab("ls ./"));
    }

    #[test]
    fn extract_handles_starship_bash_pwsh_cmd_and_ignores_midline() {
        assert_eq!(extract_command_prefix("❯ git ch", true).as_deref(), Some("git ch"));
        assert_eq!(extract_command_prefix("❯ echo a > b", true).as_deref(), Some("echo a > b"));
        assert_eq!(extract_command_prefix("user@pc ~ $ ls -l", true).as_deref(), Some("ls -l"));
        assert_eq!(extract_command_prefix("PS C:\\Users\\user> cargo b", true).as_deref(), Some("cargo b"));
        assert_eq!(extract_command_prefix("C:\\Windows>dir /w", true).as_deref(), Some("dir /w"));
        assert_eq!(extract_command_prefix("❯ git ch", false), None);
        assert_eq!(extract_command_prefix("❯ ", true), None);
    }
}
