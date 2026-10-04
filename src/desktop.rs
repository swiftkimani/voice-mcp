//! Acting on the desktop: key presses, typing, opening apps, and the guard
//! that refuses to send keystrokes unless the intended app is in front.

use std::process::Command;
use std::time::{Duration, Instant};

use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use thiserror::Error;

use crate::plan::Step;

#[derive(Debug, Error)]
pub enum DesktopError {
    #[error("could not connect to the input system: {0}")]
    Input(String),
    #[error("unknown key \"{0}\"")]
    UnknownKey(String),
    #[error("{0} did not come to the front within {1:.0} s, nothing was sent")]
    NotFrontmost(String, f32),
    #[error("could not open {0}: {1}")]
    Open(String, String),
}

/// Name of the application that currently has focus, if it can be determined.
pub fn frontmost_app() -> Option<String> {
    active_win_pos_rs::get_active_window()
        .ok()
        .map(|w| w.app_name)
}

/// Open an application by name, or bring it to the front if it is running.
pub fn open_app(name: &str) -> Result<(), DesktopError> {
    let status = if cfg!(target_os = "macos") {
        Command::new("open").arg("-a").arg(name).status()
    } else if cfg!(target_os = "windows") {
        let script = format!(
            "if (-not (Get-Process -Name '{n}' -ErrorAction SilentlyContinue)) {{ Start-Process '{n}' }}; \
             (New-Object -ComObject WScript.Shell).AppActivate('{n}') | Out-Null",
            n = name.replace('\'', "''")
        );
        Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .status()
    } else {
        linux_open(name)
    };
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(DesktopError::Open(
            name.to_string(),
            format!("exit status {s}"),
        )),
        Err(e) => Err(DesktopError::Open(name.to_string(), e.to_string())),
    }
}

fn linux_open(name: &str) -> std::io::Result<std::process::ExitStatus> {
    // Try to raise an existing window first, then launch.
    if let Ok(s) = Command::new("wmctrl").args(["-a", name]).status()
        && s.success()
    {
        return Ok(s);
    }
    match Command::new("gtk-launch").arg(name).status() {
        Ok(s) if s.success() => Ok(s),
        _ => Command::new("sh")
            .args([
                "-c",
                &format!("nohup {} >/dev/null 2>&1 &", shell_word(name)),
            ])
            .status(),
    }
}

fn shell_word(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Bring `app` to the front and wait until it really is, so keystrokes go
/// where they are meant to.
pub fn ensure_frontmost(app: &str, timeout: Duration) -> Result<(), DesktopError> {
    if frontmost_matches(app) {
        return Ok(());
    }
    open_app(app)?;
    let start = Instant::now();
    while start.elapsed() < timeout {
        if frontmost_matches(app) {
            std::thread::sleep(Duration::from_millis(150));
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(DesktopError::NotFrontmost(
        app.to_string(),
        timeout.as_secs_f32(),
    ))
}

fn frontmost_matches(app: &str) -> bool {
    frontmost_app()
        .map(|f| f.eq_ignore_ascii_case(app) || f.to_lowercase().contains(&app.to_lowercase()))
        .unwrap_or(false)
}

fn connect() -> Result<Enigo, DesktopError> {
    Enigo::new(&Settings::default()).map_err(|e| DesktopError::Input(format!("{e:?}")))
}

/// Type `text` as keystrokes, optionally followed by Enter.
pub fn type_text(text: &str, press_enter: bool) -> Result<(), DesktopError> {
    let mut enigo = connect()?;
    enigo
        .text(text)
        .map_err(|e| DesktopError::Input(e.to_string()))?;
    if press_enter {
        enigo
            .key(Key::Return, Direction::Click)
            .map_err(|e| DesktopError::Input(e.to_string()))?;
    }
    Ok(())
}

/// Press a combination such as "cmd+t", "ctrl+shift+e" or "enter".
pub fn press_keys(combo: &str) -> Result<(), DesktopError> {
    let mut enigo = connect()?;
    let parts: Vec<&str> = combo
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return Err(DesktopError::UnknownKey(combo.to_string()));
    }
    let (last, mods) = parts.split_last().expect("checked non-empty");
    let mod_keys: Vec<Key> = mods
        .iter()
        .map(|m| parse_key(m))
        .collect::<Result<_, _>>()?;
    let key = parse_key(last)?;
    for m in &mod_keys {
        enigo
            .key(*m, Direction::Press)
            .map_err(|e| DesktopError::Input(e.to_string()))?;
    }
    let result = enigo
        .key(key, Direction::Click)
        .map_err(|e| DesktopError::Input(e.to_string()));
    for m in mod_keys.iter().rev() {
        let _ = enigo.key(*m, Direction::Release);
    }
    result
}

fn parse_key(name: &str) -> Result<Key, DesktopError> {
    let n = name.to_lowercase();
    Ok(match n.as_str() {
        "cmd" | "command" | "super" | "win" | "meta" => Key::Meta,
        "ctrl" | "control" => Key::Control,
        "alt" | "option" | "opt" => Key::Alt,
        "shift" => Key::Shift,
        "enter" | "return" => Key::Return,
        "tab" => Key::Tab,
        "esc" | "escape" => Key::Escape,
        "space" => Key::Space,
        "backspace" | "delete" => Key::Backspace,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        _ => {
            let mut chars = n.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Key::Unicode(c),
                _ => return Err(DesktopError::UnknownKey(name.to_string())),
            }
        }
    })
}

/// Execute plan steps in order. When `target_app` is given, keystrokes are
/// only sent once that app is frontmost.
pub fn run_plan(
    steps: &[Step],
    target_app: Option<&str>,
    step_delay: Duration,
) -> Result<(), DesktopError> {
    let needs_focus = steps.iter().any(|s| !matches!(s, Step::Open { .. }));
    if let (true, Some(app)) = (needs_focus, target_app) {
        ensure_frontmost(app, Duration::from_secs(4))?;
    }
    for step in steps {
        match step {
            Step::Keys { keys } => press_keys(keys)?,
            Step::Run { command } => type_text(command, true)?,
            Step::Type { text } => type_text(text, false)?,
            Step::Open { app } => open_app(app)?,
        }
        std::thread::sleep(step_delay);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modifier_names() {
        assert!(matches!(parse_key("cmd"), Ok(Key::Meta)));
        assert!(matches!(parse_key("Control"), Ok(Key::Control)));
        assert!(matches!(parse_key("t"), Ok(Key::Unicode('t'))));
        assert!(parse_key("flux-capacitor").is_err());
    }
}
