//! Text-to-speech through the voice each OS already ships, so no extra
//! runtime or model is needed: `say` on macOS, `spd-say`/`espeak-ng` on
//! Linux, System.Speech on Windows.

use std::process::Command;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum TtsError {
    #[error("no text-to-speech tool found; install espeak-ng or speech-dispatcher")]
    NoBackend,
    #[error("speech failed: {0}")]
    Failed(String),
}

/// Speak `text` and return once it has been said.
pub fn speak(text: &str, voice: Option<&str>) -> Result<(), TtsError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(());
    }
    let status = if cfg!(target_os = "macos") {
        let mut cmd = Command::new("say");
        if let Some(v) = voice {
            cmd.arg("-v").arg(v);
        }
        cmd.arg(text).status()
    } else if cfg!(target_os = "windows") {
        let escaped = text.replace('\'', "''");
        let mut script = String::from(
            "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; ",
        );
        if let Some(v) = voice {
            script.push_str(&format!("$s.SelectVoice('{}'); ", v.replace('\'', "''")));
        }
        script.push_str(&format!("$s.Speak('{escaped}')"));
        Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .status()
    } else {
        linux_speak(text, voice)
    };
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(TtsError::Failed(format!("exit status {s}"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(TtsError::NoBackend),
        Err(e) => Err(TtsError::Failed(e.to_string())),
    }
}

fn linux_speak(text: &str, voice: Option<&str>) -> std::io::Result<std::process::ExitStatus> {
    let mut spd = Command::new("spd-say");
    spd.arg("--wait");
    if let Some(v) = voice {
        spd.arg("-y").arg(v);
    }
    match spd.arg(text).status() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut esp = Command::new("espeak-ng");
            if let Some(v) = voice {
                esp.arg("-v").arg(v);
            }
            esp.arg(text).status()
        }
        other => other,
    }
}

/// True when a speech backend is available on this machine.
pub fn available() -> bool {
    if cfg!(target_os = "macos") || cfg!(target_os = "windows") {
        return true;
    }
    ["spd-say", "espeak-ng"].iter().any(|b| which(b))
}

pub fn which(binary: &str) -> bool {
    Command::new("sh")
        .args(["-c", &format!("command -v {binary} >/dev/null 2>&1")])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}
