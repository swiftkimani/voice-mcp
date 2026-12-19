# CONTEXT — voice-mcp
_Last updated: 2026-12-19_

## Current goal
A single Rust binary that gives any MCP client voice input, voice output and
desktop control, light enough for an 8 GB laptop, installable in one line.

## Status at a glance
| Area | State | Notes |
|---|---|---|
| MCP server (rmcp 3.5, stdio) with 7 tools | ✅ done | listen, speak, type_text, press_keys, run_plan, transcribe_file, status |
| Mic capture + energy VAD + resample | ✅ done | cpal; pre-roll 0.4 s; adaptive threshold |
| whisper.cpp transcription (whisper-rs 0.16, Metal on macOS) | ✅ done | model loaded once, state per call |
| OS text-to-speech | ✅ done | say / spd-say / espeak-ng / System.Speech |
| Keystrokes + frontmost guard | ✅ done | enigo + active-win-pos-rs |
| Model download: parallel, resumable, sha256-verified | ✅ done | 8 range requests, HF tree API for the hash |
| CLI: setup, listen, say, transcribe, doctor, config | ✅ done | |
| install.sh (prebuilt or cargo install) | ✅ done | untested on Linux/Windows; no release tag yet so it falls back to cargo |
| CI + release workflows | 🟡 written | not yet run on GitHub |
| Global hotkey mode (push-to-talk inside the daemon) | ⬜ | see Next |

## Done (most recent first)
- 2026-12-19 `VOICE_MCP_LANGUAGE` (en default, a code like `sw`, or `auto`); non-English picks a multilingual model; `doctor` shows the language. Not yet tried on real Swahili speech.
- 2026-10-04 first version: all modules, docs, ADRs, installer, workflows

## Verified on macOS (M1 Air, 8 GB)
- `cargo test` 9/9, clippy clean, fmt clean.
- stdio handshake: initialize, tools/list (7 tools), tools/call status.
- `doctor`: model ok, mic ok, speech ok, frontmost app detected.
- `transcribe` on a synthesized clip: small.en 1.3 s (660 MB peak), tiny.en 1.2 s; text exact.
- `setup --model tiny.en`: 8 parallel chunks, one chunk retried after a dropped connection, sha256 verified.
- `serve` idle: 6.4 MB RSS, 0% CPU. Binary 7.3 MB.
- Not yet verified: a live `listen` through the mic from an MCP client; Linux and Windows builds.

## Next (ordered)
1. Tag v0.1.0 so the release workflow publishes prebuilt binaries; confirm install.sh finds them.
2. Run CI on Linux and Windows; fix platform-specific build deps.
3. Optional push-to-talk: a `--hotkey` flag that records on a key hold and sends the text to the
   client via an MCP notification or a `wait_for_phrase` tool.

## Decisions (link ADRs)
- ADR-0001 One Rust binary, MCP over stdio; the client's model plans, the binary acts.
- ADR-0002 Energy-based pause detection, no wake word.

## Assumptions
- Clients call `listen` deliberately; there is no always-on listening.
- `target_app` names match what the OS reports as the frontmost app name (case-insensitive, substring).

## Known issues / deferred
- macOS: when the Command Line Tools SDK is newer than Xcode, cmake fails to link; build with `SDKROOT` set to Xcode's SDK (documented in README).
- Wayland: key injection depends on the compositor.
- Windows speech uses PowerShell start-up (~0.5 s latency per `speak`).

## How to run right now
- `cargo build --release && target/release/voice-mcp setup && target/release/voice-mcp doctor`
- `claude mcp add voice -- $PWD/target/release/voice-mcp serve`

## Dependencies and why
| Crate | Why |
|---|---|
| rmcp | official MCP SDK |
| whisper-rs | whisper.cpp bindings, offline STT |
| cpal | cross-platform mic capture |
| enigo | cross-platform keystrokes |
| active-win-pos-rs | frontmost app name for the keystroke guard |
| reqwest (rustls) + indicatif + sha2 | model download with progress and verification |
| sysinfo | RAM size to pick a model |
| hound | WAV read/write for last.wav and transcribe_file |
| clap, tokio, serde, schemars, anyhow, thiserror, tracing | CLI, runtime, types, errors, logs |
