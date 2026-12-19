# voice-mcp

Voice in and out for any MCP client, in one small Rust binary. Works with Claude Code, opencode, Cursor, Gemini CLI, a local Ollama agent, or anything else that speaks the [Model Context Protocol](https://modelcontextprotocol.io).

The LLM gets ears, a voice and hands:

| Tool | What it does |
|---|---|
| `listen` | Records from the microphone until you pause, returns the text. Pass `prompt` to have it ask a question out loud first. |
| `speak` | Says text with the voice your OS already has. |
| `run_plan` | Performs steps: press a shortcut, run a command, type text, open an app. Destructive commands are typed but not run unless you allow it. |
| `press_keys` / `type_text` | The same, one step at a time. |
| `transcribe_file` | Turns a WAV file into text. |
| `status` | Model, platform, frontmost app, speech availability. |

Speech-to-text is [whisper.cpp](https://github.com/ggerganov/whisper.cpp) compiled in, so it is offline and free. Speech output uses `say` on macOS, `spd-say` or `espeak-ng` on Linux, and System.Speech on Windows. No Python, no Node, no cloud.

## Why it is light

- One static binary, a few MB of RAM when idle, nothing running between calls.
- The speech model is memory-mapped only while transcribing. `base.en` needs about 300 MB for a second or two; `small.en` about 850 MB.
- `setup` picks the model for your RAM and you can override it. On an 8 GB laptop `base.en` is the sensible default.
- Pause detection is a few multiplications per sample. No VAD model, no wake-word engine.

## Install

One line, any OS:

```sh
curl -fsSL https://raw.githubusercontent.com/swiftkimani/voice-mcp/main/install.sh | sh
```

It downloads a prebuilt binary when one exists for your machine (otherwise builds from source, which needs [Rust](https://rustup.rs) and cmake), fetches the speech model, and prints the config for your MCP client.

The model download is built for slow or flaky connections: eight parallel range requests, automatic resume of partial chunks, exponential-backoff retries, and a SHA-256 check against the hash Hugging Face publishes. Re-run `setup` any time; a verified model is left alone.

```sh
voice-mcp setup                      # recommended model for this machine
voice-mcp setup --model small.en     # pick one: tiny.en, base.en, small.en, medium.en
voice-mcp setup --connections 16     # more parallel connections
voice-mcp setup --url https://mirror.example/ggml-base.en.bin
```

### Register with your client

```sh
# Claude Code
claude mcp add voice -- ~/.voice-mcp/bin/voice-mcp serve
```

Everything else takes the same JSON (`voice-mcp config` prints it with the right path):

```json
{ "mcpServers": { "voice": { "command": "/Users/you/.voice-mcp/bin/voice-mcp", "args": ["serve"] } } }
```

- **opencode**: `~/.config/opencode/opencode.json` → `"mcp": { "voice": { "type": "local", "command": ["/path/voice-mcp", "serve"] } }`
- **Cursor**: Settings → MCP → add the JSON above.
- **Gemini CLI**: `~/.gemini/settings.json` → `mcpServers`.

### Permissions

- macOS: allow **Microphone** and **Accessibility** for the app that launches the server (Terminal, Hyper, Cursor…). `voice-mcp doctor` tells you what is missing.
- Linux: X11 works out of the box. On Wayland, key injection depends on the compositor; `listen` and `speak` always work.
- Windows: no setup needed.

## Use it

Ask your agent things like:

- "Ask me by voice which branch to deploy, then do it."
- "Listen for my next instruction."
- "Read me the summary out loud."
- "Open a new Hyper tab and cd to the projects folder" → the agent calls `run_plan` with `target_app: "Hyper"`.

A typical exchange from the agent's side:

```
listen { "prompt": "Which folder should I clean up?" }   → "the downloads folder"
run_plan { "target_app": "Hyper", "steps": [ { "kind": "run", "command": "cd ~/Downloads" }, { "kind": "run", "command": "ls -la" } ] }
speak { "text": "Done. Forty files, the biggest is the archive from Monday." }
```

### Plan steps

```json
{ "kind": "keys", "keys": "cmd+t" }
{ "kind": "run",  "command": "cd ~/Desktop" }      // types and presses Enter
{ "kind": "type", "text": "rm -rf build" }         // types, does not press Enter
{ "kind": "open", "app": "Safari" }
```

`run` steps whose command matches the risky list (`rm`, `sudo`, `kill`, `git push`, `git reset`, `mv`, `>`, `curl | sh`, package installs…) are downgraded to `type` unless the call sets `allow_risky: true`. Keystrokes are only sent once `target_app` is confirmed to be the frontmost window; otherwise the call fails and nothing is typed.

## Command line

```sh
voice-mcp serve         # MCP over stdio (default)
voice-mcp setup         # download / verify the model
voice-mcp listen        # mic test: speak, pause, see the text
voice-mcp say "hello"   # speech output test
voice-mcp transcribe file.wav
voice-mcp doctor        # model, mic, speech, permissions
voice-mcp config        # JSON for your MCP client
```

Everything heard and done is appended to `~/.voice-mcp/history.log`; the last recording is at `~/.voice-mcp/last.wav`. `VOICE_MCP_MODEL=base.en` picks a model at runtime. `VOICE_MCP_LANGUAGE` sets the spoken language: `en` by default, a code such as `sw` for Swahili, or `auto` to let whisper detect it. Other languages need a multilingual model (`voice-mcp setup --model small`; names without `.en`), and one is picked automatically when the language is not English. Uninstall with `rm -rf ~/.voice-mcp`.

## Build from source

```sh
git clone https://github.com/swiftkimani/voice-mcp
cd voice-mcp
cargo build --release        # needs Rust stable and cmake; Linux also needs libasound2-dev libxdo-dev libx11-dev
target/release/voice-mcp setup
```

On macOS the build enables Metal for whisper automatically. If cmake fails with `ld: tapi error` or `unknown architecture`, your Command Line Tools SDK is newer than your Xcode: build with `SDKROOT=$(xcrun --sdk macosx --show-sdk-path)` or point `xcode-select` at one toolchain.

## Relationship to hyper-voice

[hyper-voice](https://github.com/swiftkimani/hyper-voice) is the macOS push-to-talk layer for the Hyper terminal (hold a key, speak, it acts). voice-mcp is the cross-platform engine any agent can call. They share the same plan-step vocabulary, so phrases and prompts carry over.

## Hire me

I build MCP servers and voice interfaces to order: [Fiverr](https://www.fiverr.com/bernard_kim/build-an-mcp-server-so-claude-or-chatgpt-can-use-your-app-database-or-api) · [Upwork](https://www.upwork.com/freelancers/benardkimani2).

## Licence

MIT. See `LICENSE`.
