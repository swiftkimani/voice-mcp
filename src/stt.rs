//! Speech-to-text with whisper.cpp, linked in through `whisper-rs`.
//! The model is loaded once and shared; each transcription gets its own state.

use std::path::Path;

use thiserror::Error;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

#[derive(Debug, Error)]
pub enum SttError {
    #[error("could not load speech model {path}: {source}")]
    Load {
        path: String,
        source: whisper_rs::WhisperError,
    },
    #[error("transcription failed: {0}")]
    Run(whisper_rs::WhisperError),
    #[error(transparent)]
    Language(#[from] crate::config::InvalidLanguage),
}

pub struct Stt {
    ctx: WhisperContext,
    threads: i32,
    /// Whisper language code; `None` lets whisper detect it.
    language: Option<String>,
}

impl Stt {
    /// Load the model at `path`, reading the spoken language from
    /// `VOICE_MCP_LANGUAGE` (see `config::language`).
    pub fn load(path: &Path) -> Result<Self, SttError> {
        let language = crate::config::language()?;
        let ctx = WhisperContext::new_with_params(path, WhisperContextParameters::default())
            .map_err(|source| SttError::Load {
                path: path.display().to_string(),
                source,
            })?;
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .min(8) as i32;
        Ok(Self {
            ctx,
            threads,
            language,
        })
    }

    /// Transcribe 16 kHz mono samples. Returns trimmed text, empty for silence.
    pub fn transcribe(&self, samples: &[f32]) -> Result<String, SttError> {
        if samples.len() < 1600 {
            return Ok(String::new());
        }
        let mut state = self.ctx.create_state().map_err(SttError::Run)?;
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(Some(self.language.as_deref().unwrap_or("auto")));
        params.set_n_threads(self.threads);
        params.set_translate(false);
        params.set_no_context(true);
        params.set_single_segment(false);
        params.set_suppress_blank(true);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        state.full(params, samples).map_err(SttError::Run)?;

        let mut text = String::new();
        for segment in state.as_iter() {
            if let Ok(s) = segment.to_str_lossy() {
                text.push_str(&s);
                text.push(' ');
            }
        }
        Ok(clean(&text))
    }
}

/// Strip whisper's bracketed markers such as [BLANK_AUDIO] and collapse spaces.
fn clean(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth = 0usize;
    for c in raw.chars() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn removes_markers_and_extra_spaces() {
        assert_eq!(
            clean(" [BLANK_AUDIO]  Go to   downloads. (laughs) "),
            "Go to downloads."
        );
    }
}
