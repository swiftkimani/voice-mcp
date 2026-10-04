# ADR-0001: One Rust binary, MCP over stdio
- Status: accepted
- Date: 2026-10-04

## Context
The macOS-only Hammerspoon tool (hyper-voice) proved the idea: push-to-talk,
offline whisper, an LLM turning speech into terminal actions. The next step
had to run on any OS and modest hardware, be usable from any LLM client, and
install in one step.

## Decision
A single Rust binary exposing MCP tools over stdio. The client's own model does
the planning; the binary only does ears, voice and hands.

## Consequences
- Positive: no runtime to install, a few MB idle, one file to copy; works with every MCP client.
- Negative: whisper.cpp compiles from source when no prebuilt binary matches (needs cmake); Wayland key injection is limited.
- Follow-ups: prebuilt binaries via GitHub Releases; optional global hotkey mode.

## Alternatives considered
| Option | Why not |
|---|---|
| Python daemon (pynput, sounddevice, faster-whisper) | needs Python + ~1 GB of packages; slow start on small machines |
| Node/TypeScript | same runtime burden; native audio bindings are fragile across OSes |
| Keep Hammerspoon only | macOS only; not reachable from other LLM clients |
