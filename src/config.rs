//! Paths and settings. Everything lives under one directory so uninstalling is `rm -rf`.

use std::path::PathBuf;

/// Root directory for models, logs and recordings: `~/.voice-mcp`.
pub fn root_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".voice-mcp")
}

pub fn models_dir() -> PathBuf {
    root_dir().join("models")
}

pub fn log_path() -> PathBuf {
    root_dir().join("history.log")
}

/// The last recording is kept so a misheard phrase can be played back.
pub fn last_recording_path() -> PathBuf {
    root_dir().join("last.wav")
}

/// Which whisper model to use. `VOICE_MCP_MODEL` overrides; otherwise the best
/// model already downloaded, falling back to `small.en`.
pub fn model_name() -> String {
    if let Ok(name) = std::env::var("VOICE_MCP_MODEL") {
        return name;
    }
    for candidate in ["small.en", "base.en", "tiny.en", "small", "base", "tiny"] {
        if model_path(candidate).exists() {
            return candidate.to_string();
        }
    }
    "small.en".to_string()
}

pub fn model_path(name: &str) -> PathBuf {
    models_dir().join(format!("ggml-{name}.bin"))
}

/// Sample rate whisper expects.
pub const WHISPER_SAMPLE_RATE: u32 = 16_000;
