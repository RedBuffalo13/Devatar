# avatar-devin — General Description

## Purpose

`avatar-devin` owns integration with the local Devin CLI: executable discovery, authentication checks, machine-readable model listing, and bounded non-interactive wake processes. It does not decide when the avatar should wake; that policy belongs to `avatar-core`.

## Interfaces

| Direction | Interface | Notes |
|---|---|---|
| Inbound | wake requests from `apps/desktop` scheduler host | typed Rust API with explicit model and prompt input |
| Outbound | `devin` child processes, wake output files | stdout/stderr redirected to files |

## Key structure

```
crates/avatar-devin/src/
  lib.rs                    # public API surface
  cli.rs                    # CLI discovery/version/auth checks
  models.rs                 # `devin models list --format json` parser
  wake.rs                   # print-mode wake process launcher + draw-result notice injection
  wake_prompt_template.md   # cloud correspondence protocol incl. mailbox file contracts
  deep_prompt_template.md   # deep-form genre walls for the cloud mind
```

## Technology

- Rust 1.96, library crate in the workspace
- std process/filesystem plus `serde_json`; no async runtime requirement

## Current state

- Fully implemented since ses1; cloud wake reached parity with the local pipeline in ses23 — the prompt template carries the same framing placeholders (intentions, garden, alarm, becoming) so the creature reads as one mind regardless of which brain answers.
- Deep form arrived in ses31: `launch_deep_wake` runs the cloud mind in smart permission mode with ATIF export, a dedicated `deep/work` episode directory and genre walls (project read-only, no auto-apply, depth never spawns depth, `progress.md` + `deep_final.md` contract).
- Cloud draw bridge arrived in ses33: the template documents the `draw_request.json`/`draw_result.json` mailbox contract, and `draw_result_block` injects the finished outcome into the first cloud wake that picks up the consume-once `draw_trigger` — the house wakes the creature when the image is ready instead of waiting for a random wake.
- Model listing is bounded by a 15s timeout; missing CLI never masks a missing explicit brain choice (`NoModel` routing invariant of ses26 lives in the desktop host).
- Cloud wake is one of three brain families; it never fires implicitly — owner-selected cloud brain or one-shot handoff click only.

*Last updated: 2026-12-08*
