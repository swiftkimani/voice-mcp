# ADR-0002: Energy-based pause detection, no wake word
- Status: accepted
- Date: 2026-10-04

## Context
`listen` must know when the person has finished speaking, in rooms with music
or meetings, without extra models or CPU.

## Decision
Record until RMS energy stays below an adaptive threshold (3× the observed
noise floor, at least 2%) for `pause_seconds`, with a 0.4 s pre-roll and a hard
`max_seconds`. The client starts listening deliberately; there is no wake word.

## Consequences
- Positive: zero extra models, microseconds of CPU, works offline, nothing can trigger it by accident.
- Negative: in a very loud room it may run to `max_seconds`; the client can lower `max_seconds` or ask to repeat.

## Alternatives considered
| Option | Why not |
|---|---|
| Silero VAD model | 2 MB model plus ONNX runtime, more to ship and build |
| Wake word (Porcupine, openWakeWord) | licensing or Python; triggers on meeting audio |
