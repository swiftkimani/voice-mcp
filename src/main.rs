//! voice-mcp: voice input and output for any MCP client, in one small binary.

mod audio;
mod config;
mod desktop;
mod history;
mod models;
mod plan;
mod server;
mod stt;
mod tts;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use rmcp::{ServiceExt, transport::stdio};

#[derive(Parser)]
#[command(
    name = "voice-mcp",
    version,
    about = "Voice in and out for any MCP client"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the MCP server over stdio (the default when no command is given).
    Serve,
    /// Download the speech model, picking one that fits this machine.
    Setup {
        /// Model name: tiny.en, base.en, small.en or medium.en.
        #[arg(long)]
        model: Option<String>,
        /// Parallel connections for the download (1–16).
        #[arg(long, default_value_t = 8)]
        connections: u64,
        /// Download from a mirror instead of Hugging Face.
        #[arg(long)]
        url: Option<String>,
    },
    /// Record from the microphone until you pause, then print what was heard.
    Listen,
    /// Say something out loud.
    Say { text: Vec<String> },
    /// Transcribe a WAV file.
    Transcribe { path: String },
    /// Check microphone, model, speech output and permissions.
    Doctor,
    /// Print the JSON snippet that registers this server with an MCP client.
    Config,
}

#[tokio::main]
async fn main() -> Result<()> {
    // stdout is the MCP transport, so every log line goes to stderr.
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env().add_directive("info".parse()?),
        )
        .with_writer(std::io::stderr)
        .with_target(false)
        .init();

    match Cli::parse().command.unwrap_or(Command::Serve) {
        Command::Serve => serve().await,
        Command::Setup {
            model,
            connections,
            url,
        } => setup(model, connections, url).await,
        Command::Listen => listen().await,
        Command::Say { text } => {
            tts::speak(&text.join(" "), None)?;
            Ok(())
        }
        Command::Transcribe { path } => {
            let samples = audio::read_wav(std::path::Path::new(&path))?;
            let engine = stt::Stt::load(&config::model_path(&config::model_name()))?;
            println!("{}", engine.transcribe(&samples)?);
            Ok(())
        }
        Command::Doctor => doctor(),
        Command::Config => {
            println!("{}", config_snippet()?);
            Ok(())
        }
    }
}

async fn serve() -> Result<()> {
    let service = server::VoiceServer::new()
        .serve(stdio())
        .await
        .context("failed to start the MCP server")?;
    service.waiting().await?;
    Ok(())
}

async fn setup(model: Option<String>, connections: u64, url: Option<String>) -> Result<()> {
    let name = model.unwrap_or_else(|| models::recommend_for_this_machine().to_string());
    println!("Model: {name} (override with --model). Options:");
    for (n, note, _) in models::MODELS {
        println!("  {n:<10} {note}");
    }
    let path = models::download(&name, url.as_deref(), connections).await?;
    println!("\nReady. Model at {}", path.display());
    println!("Add this to your MCP client:\n{}", config_snippet()?);
    Ok(())
}

async fn listen() -> Result<()> {
    eprintln!("Listening… speak, then pause.");
    let captured =
        tokio::task::spawn_blocking(|| audio::record(&audio::ListenOptions::default())).await??;
    if !captured.heard_speech {
        eprintln!("Heard nothing.");
        return Ok(());
    }
    audio::write_wav(&config::last_recording_path(), &captured.samples)?;
    let engine = stt::Stt::load(&config::model_path(&config::model_name()))?;
    println!("{}", engine.transcribe(&captured.samples)?);
    Ok(())
}

fn doctor() -> Result<()> {
    let name = config::model_name();
    let path = config::model_path(&name);
    println!("voice-mcp {}", env!("CARGO_PKG_VERSION"));
    println!(
        "platform        {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    println!("data dir        {}", config::root_dir().display());
    println!(
        "model           {} — {}",
        name,
        if path.exists() {
            "ok"
        } else {
            "missing, run `voice-mcp setup`"
        }
    );
    println!(
        "language        {}",
        match config::language() {
            Ok(Some(code)) => code,
            Ok(None) => "auto-detect".to_string(),
            Err(e) => e.to_string(),
        }
    );
    println!(
        "speech output   {}",
        if tts::available() {
            "ok"
        } else {
            "none (install espeak-ng)"
        }
    );
    println!(
        "frontmost app   {}",
        desktop::frontmost_app().unwrap_or_else(|| "unknown (Accessibility permission?)".into())
    );
    match audio::record(&audio::ListenOptions {
        wait_for_speech_secs: 0.5,
        ..Default::default()
    }) {
        Ok(_) => println!("microphone      ok"),
        Err(e) => println!("microphone      {e}"),
    }
    Ok(())
}

fn config_snippet() -> Result<String> {
    let exe = std::env::current_exe()?;
    Ok(serde_json::to_string_pretty(&serde_json::json!({
        "mcpServers": { "voice": { "command": exe.to_string_lossy(), "args": ["serve"] } }
    }))?)
}
