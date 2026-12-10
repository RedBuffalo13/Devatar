# avatar-core — General Description

## Purpose

`avatar-core` owns product rules independent from the desktop shell: mailbox protocol, normalized configuration, avatar mood/needs state, free-will policy, atomic file writes and validation of external identifiers. It does not own rendering, window management, tray integration or Devin CLI process execution.

## Interfaces

| Direction | Interface | Notes |
|---|---|---|
| Inbound | UI commands and scheduler queries from `apps/desktop` | typed Rust API |
| Outbound | mailbox/config/state files under `%APPDATA%/devatar` | atomic write-temp-then-rename |

## Key structure

```
crates/avatar-core/src/
  lib.rs          # public API surface
  config.rs       # normalized persistent configuration (incl. MCP servers, embedded opt-ins)
  mailbox.rs      # mailbox protocol files, artifacts, atomic writes
  state.rs        # tamagotchi needs/mood/state model
  free_will.rs    # wake policy parsing and decisions
  appearance.rs   # creature skin storage, sanitize, versions, fruit.svg
  garden.rs       # companion statphysics models + PlantState + fruit composition
  charter.rs      # owner law seeded once, never rewritten by the creature
  reminders.rs    # durable reminder storage and due-taking
  deep.rs         # deep-form request validation, budget bookkeeping, consume-once culture
  draw_bridge.rs  # cloud image-order contract: request/result/trigger files, crash provenance
  models.rs       # GGUF header scan (trained context length)
  download.rs     # cancelable SHA256-verified download pipeline
  atomic.rs       # write-temp-then-rename primitive
  proc.rs         # silent child process spawning
```

## Technology

- Rust 1.96, library crate in the workspace
- `serde`/`serde_json` for persisted state, `tracing` for diagnostics

## Current state

- Fully implemented and in production use since ses1; the garden (three statphysics models + plant morphology + fruit composition) arrived ses25–28, deep-form bookkeeping in ses31, cloud draw bridge contract in ses33.
- The crate deliberately stays dependency-light: garden RNG is own xorshift, no rand; MCP types live in config but the client belongs to `avatar-local`.
- Invariants owned here: artifact writes are append-only for the creature, the charter file is creature-unwritable by construction, the vitrine holds creature work only (house noise migrated out in ses28), deep bookkeeping lives outside the creature's reach, draw orders are consume-once with durable crash provenance.

*Last updated: 2026-12-08*
