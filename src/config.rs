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
/// model already downloaded, falling back to `small.en` (or `small` when the
/// language is not English, since `.en` models only understand English).
pub fn model_name() -> String {
    if let Ok(name) = std::env::var("VOICE_MCP_MODEL") {
        return name;
    }
    let english = matches!(language(), Ok(Some(code)) if code == "en");
    let candidates = model_candidates(english);
    for candidate in candidates {
        if model_path(candidate).exists() {
            return candidate.to_string();
        }
    }
    candidates[0].to_string()
}

/// Models to look for, best first. English prefers the smaller, more accurate
/// `.en` models; any other language (or auto-detect) needs a multilingual one.
fn model_candidates(english: bool) -> &'static [&'static str] {
    if english {
        &["small.en", "base.en", "tiny.en", "small", "base", "tiny"]
    } else {
        &["small", "base", "tiny"]
    }
}

/// `VOICE_MCP_LANGUAGE` was not a language code whisper can take.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "VOICE_MCP_LANGUAGE must be a 2-3 letter language code such as en or sw, or auto; got {0:?}"
)]
pub struct InvalidLanguage(pub String);

/// Spoken language from `VOICE_MCP_LANGUAGE`: `Some("en")` when unset,
/// `None` for `auto` (whisper detects it), otherwise the lower-cased code.
pub fn language() -> Result<Option<String>, InvalidLanguage> {
    parse_language(std::env::var("VOICE_MCP_LANGUAGE").ok().as_deref())
}

fn parse_language(value: Option<&str>) -> Result<Option<String>, InvalidLanguage> {
    let code = value.map(str::trim).unwrap_or("").to_ascii_lowercase();
    match code.as_str() {
        "" => Ok(Some("en".to_string())),
        "auto" => Ok(None),
        c if (2..=3).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_lowercase()) => {
            Ok(Some(code))
        }
        _ => Err(InvalidLanguage(value.unwrap_or("").to_string())),
    }
}

pub fn model_path(name: &str) -> PathBuf {
    models_dir().join(format!("ggml-{name}.bin"))
}

/// Sample rate whisper expects.
pub const WHISPER_SAMPLE_RATE: u32 = 16_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_or_blank_language_means_english() {
        assert_eq!(parse_language(None), Ok(Some("en".into())));
        assert_eq!(parse_language(Some("  ")), Ok(Some("en".into())));
    }

    #[test]
    fn auto_lets_whisper_detect_the_language() {
        assert_eq!(parse_language(Some("auto")), Ok(None));
        assert_eq!(parse_language(Some("AUTO")), Ok(None));
    }

    #[test]
    fn language_codes_are_trimmed_and_lower_cased() {
        assert_eq!(parse_language(Some(" SW ")), Ok(Some("sw".into())));
        assert_eq!(parse_language(Some("haw")), Ok(Some("haw".into())));
    }

    #[test]
    fn rejects_anything_that_is_not_a_language_code() {
        for bad in ["swahili", "s", "e1", "en-US"] {
            assert_eq!(parse_language(Some(bad)), Err(InvalidLanguage(bad.into())));
        }
    }

    #[test]
    fn other_languages_never_pick_an_english_only_model() {
        assert!(model_candidates(false).iter().all(|m| !m.ends_with(".en")));
        assert_eq!(model_candidates(true)[0], "small.en");
    }
}
