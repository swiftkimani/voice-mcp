//! The MCP surface. Every tool is thin: parse parameters, call a module,
//! return text the model can read.

use std::sync::Arc;
use std::time::Duration;

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};
use rmcp::{ServerHandler, tool, tool_handler, tool_router};
use serde::Deserialize;
use tokio::sync::Mutex;

use crate::audio::{self, ListenOptions};
use crate::plan::{self, Step};
use crate::stt::Stt;
use crate::{config, desktop, history, tts};

#[derive(Clone)]
pub struct VoiceServer {
    stt: Arc<Mutex<Option<Arc<Stt>>>>,
}

impl Default for VoiceServer {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ListenParams {
    /// Say this out loud before listening, e.g. a question for the user.
    pub prompt: Option<String>,
    /// Give up if nobody speaks within this many seconds (default 8).
    pub wait_seconds: Option<f32>,
    /// Stop after this much silence once speech started (default 1.5).
    pub pause_seconds: Option<f32>,
    /// Hard limit for the recording in seconds (default 20).
    pub max_seconds: Option<f32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SpeakParams {
    /// What to say.
    pub text: String,
    /// Voice name as the OS knows it (optional).
    pub voice: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TypeParams {
    /// Text to type as keystrokes.
    pub text: String,
    /// Press Enter afterwards (default false).
    pub press_enter: Option<bool>,
    /// Only type once this application is in front, e.g. "Hyper".
    pub target_app: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct KeysParams {
    /// Key combination such as "cmd+t", "ctrl+shift+e" or "enter".
    pub keys: String,
    /// Only press once this application is in front.
    pub target_app: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PlanParams {
    /// Steps to perform in order.
    pub steps: Vec<Step>,
    /// Application that must be in front before any keystroke is sent, e.g. "Hyper".
    pub target_app: Option<String>,
    /// Allow risky `run` steps (rm, git push, sudo…) to press Enter. Default false: they are typed only.
    pub allow_risky: Option<bool>,
    /// Say a short confirmation afterwards (default true).
    pub speak: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FileParams {
    /// Path to a WAV file.
    pub path: String,
}

#[tool_router]
impl VoiceServer {
    pub fn new() -> Self {
        Self {
            stt: Arc::new(Mutex::new(None)),
        }
    }

    async fn engine(&self) -> Result<Arc<Stt>, String> {
        let mut guard = self.stt.lock().await;
        if let Some(engine) = guard.as_ref() {
            return Ok(engine.clone());
        }
        let name = config::model_name();
        let path = config::model_path(&name);
        if !path.exists() {
            return Err(format!(
                "speech model {} is not downloaded. Run `voice-mcp setup` once.",
                path.display()
            ));
        }
        let engine = tokio::task::spawn_blocking(move || Stt::load(&path))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let engine = Arc::new(engine);
        *guard = Some(engine.clone());
        Ok(engine)
    }

    #[tool(
        description = "Listen on the microphone until the person pauses, and return what they said as text. Optionally speak a prompt first, so you can ask a question and hear the answer in one call. Returns an empty string if nobody spoke."
    )]
    async fn listen(&self, Parameters(p): Parameters<ListenParams>) -> Result<String, String> {
        if let Some(prompt) = p.prompt.as_deref() {
            let prompt = prompt.to_string();
            tokio::task::spawn_blocking(move || tts::speak(&prompt, None))
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?;
        }
        let mut opts = ListenOptions::default();
        if let Some(v) = p.wait_seconds {
            opts.wait_for_speech_secs = v.clamp(1.0, 120.0);
        }
        if let Some(v) = p.pause_seconds {
            opts.pause_secs = v.clamp(0.3, 10.0);
        }
        if let Some(v) = p.max_seconds {
            opts.max_secs = v.clamp(1.0, 300.0);
        }

        let captured = tokio::task::spawn_blocking(move || audio::record(&opts))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        if !captured.heard_speech || captured.samples.is_empty() {
            history::log("listen", "", "silence");
            return Ok(String::new());
        }
        let _ = audio::write_wav(&config::last_recording_path(), &captured.samples);
        let engine = self.engine().await?;
        let samples = captured.samples;
        let text = tokio::task::spawn_blocking(move || engine.transcribe(&samples))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        history::log(
            "listen",
            &text,
            format!("{:.1}s", captured.seconds).as_str(),
        );
        Ok(text)
    }

    #[tool(description = "Say text out loud using the operating system's voice.")]
    async fn speak(&self, Parameters(p): Parameters<SpeakParams>) -> Result<String, String> {
        let (text, voice) = (p.text, p.voice);
        tokio::task::spawn_blocking(move || tts::speak(&text, voice.as_deref()))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        Ok("spoken".into())
    }

    #[tool(
        description = "Type text as keystrokes into the application in front (or into target_app once it is in front). Use press_enter to submit."
    )]
    async fn type_text(&self, Parameters(p): Parameters<TypeParams>) -> Result<String, String> {
        let enter = p.press_enter.unwrap_or(false);
        let step = if enter {
            Step::Run {
                command: p.text.clone(),
            }
        } else {
            Step::Type {
                text: p.text.clone(),
            }
        };
        self.perform(vec![step], p.target_app.as_deref(), false, false)
            .await
    }

    #[tool(
        description = "Press a key combination such as \"cmd+t\" or \"ctrl+shift+e\" in the application in front (or target_app)."
    )]
    async fn press_keys(&self, Parameters(p): Parameters<KeysParams>) -> Result<String, String> {
        self.perform(
            vec![Step::Keys {
                keys: p.keys.clone(),
            }],
            p.target_app.as_deref(),
            false,
            false,
        )
        .await
    }

    #[tool(
        description = "Run a plan of steps: keys (press a shortcut), run (type a command and press Enter), type (type without Enter), open (open an app). Risky commands are typed but not run unless allow_risky is true."
    )]
    async fn run_plan(&self, Parameters(p): Parameters<PlanParams>) -> Result<String, String> {
        let steps = if p.allow_risky.unwrap_or(false) {
            p.steps
        } else {
            plan::make_safe(p.steps)
        };
        self.perform(
            steps,
            p.target_app.as_deref(),
            p.speak.unwrap_or(true),
            true,
        )
        .await
    }

    #[tool(description = "Transcribe a WAV file to text with the local speech model.")]
    async fn transcribe_file(
        &self,
        Parameters(p): Parameters<FileParams>,
    ) -> Result<String, String> {
        let samples = audio::read_wav(std::path::Path::new(&p.path)).map_err(|e| e.to_string())?;
        let engine = self.engine().await?;
        tokio::task::spawn_blocking(move || engine.transcribe(&samples))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    #[tool(
        description = "Report the speech model, platform, frontmost app and whether speech output is available."
    )]
    async fn status(&self) -> String {
        let name = config::model_name();
        let path = config::model_path(&name);
        format!(
            "platform: {} {}\nmodel: {} ({})\nspeech output: {}\nfrontmost app: {}\nlog: {}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            name,
            if path.exists() {
                "downloaded"
            } else {
                "missing — run `voice-mcp setup`"
            },
            if tts::available() {
                "available"
            } else {
                "no backend found"
            },
            desktop::frontmost_app().unwrap_or_else(|| "unknown".into()),
            config::log_path().display(),
        )
    }

    async fn perform(
        &self,
        steps: Vec<Step>,
        target_app: Option<&str>,
        speak: bool,
        log: bool,
    ) -> Result<String, String> {
        let summary = plan::describe(&steps);
        let target = target_app.map(str::to_string);
        let steps_for_thread = steps.clone();
        tokio::task::spawn_blocking(move || {
            desktop::run_plan(
                &steps_for_thread,
                target.as_deref(),
                Duration::from_millis(350),
            )
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        if log {
            history::log("plan", "", &summary);
        }
        if speak {
            let spoken = spoken_summary(&steps);
            tokio::task::spawn_blocking(move || tts::speak(&spoken, None))
                .await
                .ok();
        }
        Ok(format!("done: {summary}"))
    }
}

fn spoken_summary(steps: &[Step]) -> String {
    steps
        .iter()
        .map(|s| match s {
            Step::Keys { keys } => keys.replace('+', " "),
            Step::Run { command } => command
                .replace("~/", "")
                .replace(|c: char| c.is_ascii_punctuation(), " "),
            Step::Type { .. } => "typed, press return to run".to_string(),
            Step::Open { app } => format!("opening {app}"),
        })
        .collect::<Vec<_>>()
        .join(", then ")
}

#[tool_handler]
impl ServerHandler for VoiceServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("voice-mcp", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "Voice in and out for the person at the keyboard. Use `listen` to hear them \
                 (pass `prompt` to ask a question aloud first), `speak` to talk, and `run_plan`, \
                 `press_keys` or `type_text` to act on their desktop. Always set target_app when \
                 sending keystrokes to a terminal, and never set allow_risky without the person's say-so.",
            )
    }
}
