# AGENTS.md — voice-mcp

## Read first
1. ~/.engineering/STANDARDS.md (if present) — global rules
2. This file
3. docs/CONTEXT.md — where the work stands
4. docs/adr/ — why things are the way they are

## Project in one paragraph
A single Rust binary that gives any MCP client voice input and output plus
desktop control: `listen` (offline whisper.cpp), `speak` (the OS voice),
`type_text`, `press_keys`, `run_plan`, `transcribe_file`, `status`. Must stay
small, offline, and dependency-light so it runs on modest machines.

## Stack
Rust 2024, rmcp (official MCP SDK, stdio transport), whisper-rs, cpal, enigo,
active-win-pos-rs, reqwest + indicatif for the model download. No runtime deps
beyond the OS speech tool (`say` / `spd-say` / System.Speech).

## Commands
| Task | Command |
|---|---|
| Build | `cargo build --release` |
| Test | `cargo test` |
| Lint / format | `cargo clippy --all-targets -- -D warnings` / `cargo fmt` |
| Fetch model | `target/release/voice-mcp setup` |
| Health check | `target/release/voice-mcp doctor` |
| Mic test | `target/release/voice-mcp listen` |
| Run server | `target/release/voice-mcp serve` (stdio) |

## Rules
- stdout is the MCP transport. Never `println!` from server code paths; log to stderr via `tracing`.
- Blocking work (mic, whisper, keystrokes) runs in `spawn_blocking`, never on the async runtime.
- `plan::is_risky` is the last line of defence: `run` steps matching it are typed, not executed, unless `allow_risky` is explicitly true.
- Keystrokes to a `target_app` are only sent after `desktop::ensure_frontmost` confirms it is in front.
- Each module is one concern and stays under ~300 lines. No `unwrap()` outside tests.
- New dependency = note in docs/CONTEXT.md with size and reason.

## Do not touch without asking
- The risky-command list (loosening it).
- The MCP tool names and parameter shapes (clients depend on them).
