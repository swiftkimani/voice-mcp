//! Plan steps shared by every tool that acts on the desktop. The same four
//! step kinds are used by the `hyper-voice` Hammerspoon module, so phrases and
//! prompts carry over between the two projects.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Step {
    /// Press a key combination, e.g. "cmd+t" or "ctrl+shift+e".
    Keys { keys: String },
    /// Type a shell command and press Enter.
    Run { command: String },
    /// Type text without pressing Enter.
    Type { text: String },
    /// Open or focus an application by name.
    Open { app: String },
}

/// Commands that must never be executed unattended, whatever a model says.
const RISKY: &[&str] = &[
    "rm ",
    "sudo",
    "kill",
    "pkill",
    "killall",
    "git push",
    "git reset",
    "git checkout",
    "git clean",
    "git rebase",
    "mv ",
    ">",
    "dd ",
    "chmod",
    "chown",
    "mkfs",
    "shutdown",
    "reboot",
    "curl",
    "wget",
    "brew ",
    "apt ",
    "npm i",
    "pnpm ",
    "yarn ",
    "pip ",
    "cargo install",
    "eval",
    "diskutil",
    "truncate",
    "format ",
    "del ",
    "rmdir",
    "Remove-Item",
];

/// True when `command` matches the risky list (case-insensitive, word-ish).
pub fn is_risky(command: &str) -> bool {
    let padded = format!(" {} ", command.to_lowercase());
    RISKY.iter().any(|r| padded.contains(&r.to_lowercase()))
}

/// Downgrade risky `Run` steps to `Type` so the user has to press Enter.
pub fn make_safe(steps: Vec<Step>) -> Vec<Step> {
    steps
        .into_iter()
        .map(|s| match s {
            Step::Run { command } if is_risky(&command) => Step::Type { text: command },
            other => other,
        })
        .collect()
}

/// One-line human description, used for logs and the spoken confirmation.
pub fn describe(steps: &[Step]) -> String {
    steps
        .iter()
        .map(|s| match s {
            Step::Keys { keys } => keys.clone(),
            Step::Run { command } => format!("{command} ↵"),
            Step::Type { text } => text.clone(),
            Step::Open { app } => format!("open {app}"),
        })
        .collect::<Vec<_>>()
        .join("  ·  ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_destructive_commands() {
        assert!(is_risky("rm -rf build"));
        assert!(is_risky("git push origin main"));
        assert!(is_risky("echo hi > file"));
        assert!(!is_risky("cd ~/Desktop"));
        assert!(!is_risky("git status"));
    }

    #[test]
    fn downgrades_risky_run_to_type() {
        let steps = vec![
            Step::Run {
                command: "cd ~".into(),
            },
            Step::Run {
                command: "rm -rf node_modules".into(),
            },
        ];
        let safe = make_safe(steps);
        assert_eq!(
            safe[0],
            Step::Run {
                command: "cd ~".into()
            }
        );
        assert_eq!(
            safe[1],
            Step::Type {
                text: "rm -rf node_modules".into()
            }
        );
    }
}
