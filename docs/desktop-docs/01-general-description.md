# desktop — General Description

## Purpose

`desktop` owns the Windows desktop presence: a frameless transparent Tauri widget, animated web-layer creature, bubble text, user input, model/library settings, first-run wizard, tray/hide/exit controls and the host loop that connects UI commands to `avatar-core`, `avatar-devin` and `avatar-local`.

## Interfaces

| Direction | Interface | Notes |
|---|---|---|
| Inbound | user input, drag, model selection, settings controls, tray menu | no native titlebar or window buttons |
| Outbound | Tauri commands/events, filesystem mailbox through `avatar-core`, wake dispatch through `avatar-devin`/`avatar-local` | UI remains a thin shell over typed core APIs |
| Owned downloads | llama.cpp runtime, embedded GGUF catalog, sd.cpp runtime/model | shared cancelable progress/SHA256 pipeline |

## Key structure

```
apps/desktop/
  tauri.conf.json              # frameless transparent window config
  build.rs                     # Tauri build script
  src/main.rs                  # Rust shell, commands, scheduler host, tray, wake dispatch
  src/embedded_catalog.rs      # pinned Gemma 1B/E4B catalog and adoption helpers
  frontend/index.html          # widget
  frontend/settings.html       # settings + wizard overlay
  frontend/settings.js         # settings and data-driven embedded catalog rows
  frontend/wizard.js           # first-run flow
  frontend/artifact.html/js    # artifact viewer
```

## Technology

- Rust + Tauri 2; static HTML/CSS/JS frontend with no Node build step.
- Frontend assets are baked into the binary: after editing them, `cargo build -p devin-avatar` is required before relaunching.

## Current state

- Three brain source families are merged in the UI: Devin cloud, LM Studio/local and embedded llama.cpp GGUF models. Model routing is centralized (`route_selected_model`): cloud is never a silent fallback — an empty/broken selection honestly becomes «разум не выбран».
- Embedded catalog contains Gemma 3 1B as the lightweight wizard default and Gemma 3n E4B as a heavier pinned alternative. Existing verified files are adopted without redundant download.
- Settings include runtime backends, embedded model catalog, GGUF library scan/add, stable-diffusion image-generation controls, cloud handoff model selection (persistent, unavailable models shown but never reset, free-only filter applies) and the experimental embedded-MCP opt-in.
- The scheduler heartbeat (20s) drives the garden physics, consumes creature garden actions once, fires reminders exactly once, recovers rest energy, unloads idle diffusion servers, runs the deep-form watchdog (`deep_tick` — budget consumption, wall-clock enforcement, outcome finalization) and the cloud draw bridge (`draw_bridge_tick` — one diffusion worker off the heartbeat, artifact/result/trigger writes), and publishes `plant.svg` at most once a minute — composited with artifact-count fruits.
- Deep form UI: the widget carries a depth row (pending age + cancel / «в глубине M/Cap мин» + owner stop-crank) and a live progress child window polling the capped tail of `deep/work/progress.md`; settings carry the depth budget card with anti-typo validation.
- Cloud draw bridge (ses33): a ready image result is a wake reason of its own — the house wakes the explicit-cloud brain as soon as generation finishes instead of waiting for random/free-will wake, bypassing failure backoff as a one-shot notification.
- The widget shows the house plant beside the creature: fruit-bearing plants are clickable and open the artifact window; the results shelf holds creature work only (house garden frames migrated out, ses28).
- Windows transparency requirement remains `transparent: true`, `decorations: false`, `shadow: false`, transparent page background.

*Last updated: 2026-12-08*
