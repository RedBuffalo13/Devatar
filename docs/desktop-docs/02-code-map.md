# desktop — Code Map

> Updated **in the same iteration** as any file change (Rule 6).

## apps/desktop

| File | Owns | Depends on | Depended on by |
|---|---|---|---|
| `build.rs` | Tauri build-time codegen hook | `tauri-build` | Cargo build |
| `capabilities/default.json` | main-window Tauri capability surface | Tauri ACL | runtime permissions |
| `frontend/index.html` | widget DOM anatomy: bubble, creature (`creature` + compatibility alias `devatar-creature`), input, micro-panel | `styles.css`, `main.js` | Tauri webview |
| `frontend/styles.css` | transparent visual system, kernel creature anatomy, mood palettes, animations, attachment/micro-panel styling | CSS only | `index.html` |
| `frontend/main.js` | Tauri command calls, polling, ring construction, model picker/filter, attachment picker, appearance hot-apply/revert UI | `window.__TAURI__.core.invoke` | `index.html` |
| `frontend/settings.html` | settings-window DOM, tab panes, embedded-model catalog container, first-run wizard overlay/styles | `settings.js`, `wizard.js` | Tauri settings window |
| `frontend/settings.js` | settings state, runtime/model downloads, data-driven embedded catalog rows, model/image library controls, generic download progress slots | `window.__TAURI__.core.invoke` | `settings.html` |
| `frontend/wizard.js` | first-run wizard flow and download watchers; default embedded download remains `gemma-1b` but any catalog model satisfies readiness | `window.__TAURI__.core.invoke` | `settings.html` |
| `frontend/artifact.html` + `artifact.js` | artifact viewer window: artifact list, markdown-subset renderer (DOM-built, no innerHTML injection), image/audio rendering, external-link command bridge | `window.__TAURI__.core.invoke` | artifact window |
| `frontend/deep-progress.html` + `deep-progress.js` | deep-form live progress child window, 2s polling of capped `progress.md` tail | `window.__TAURI__.core.invoke` | deep progress window |
| `icons/icon.ico` | generated Windows/tray icon asset | generated procedurally in ses1 | Tauri build resource |
| `src/main.rs` | Tauri commands, runtime state, scheduler host, Devin/local/embedded wake dispatch, tray, close-to-hide behavior, appearance snapshots, embedded-model download/status commands | `avatar-core`, `avatar-devin`, `avatar-local`, `embedded_catalog`, Tauri | application entrypoint |
| `src/embedded_catalog.rs` | pinned embedded-model catalog (Gemma 3 1B + Gemma 3n E4B), adoption candidate discovery, exact-size and SHA256 verification helpers | `avatar-core` download/models helpers | `src/main.rs` embedded download/status commands |
| `tauri.conf.json` | frameless transparent always-on-top window config | Tauri config schema | `tauri-build` |

## Metrics

- Tracked source/config rows: 16 · Tests: 12 in this crate · LOC: ~8814 rs+frontend excluding generated schemas and binary icons

*Last updated: 2026-12-08*

## ses26 additions

| File | Responsibility |
|---|---|
| `frontend/index.html` | additionally carries `#plant` inside `.creature-stage` — house-owned garden organism beside the creature, not part of the creature skin |
| `frontend/main.js` | polls `read_plant_svg` every 30s and hash-avoids redundant DOM replacement; plant click with fruits opens artifact window (orbiting icon removed ses28) |
| `frontend/styles.css` | plant placement/palette styling inside the widget stage |
| `src/main.rs` | additionally owns explicit selected-model routing, garden-action consumption, minute-capped `plant.svg` publication composited with artifact-count fruits, legacy garden-frame migration, LM Studio vision/MCP context wiring |

## ses32 adjustments

| Area | Owns additionally |
|---|---|
| `src/main.rs` deep scheduler | local/embedded deep launch routing, cooperative cancellation finalization, owner-vs-timeout outcome distinction, interrupted-debris injection and the live-checkpoint short cooldown |
| `src/main.rs` deep viewing | capped live `progress.md` tail command and progress child window |
| `frontend/deep-progress.*` | two-second polling owner-facing deep progress viewer |
| `frontend/index/main/styles` | active-deep «смотреть» control in the existing deep row |

## ses33 additions

| Area | Owns additionally |
|---|---|
| `src/main.rs` draw bridge | detection of cloud `draw_request.json`, single diffusion worker, crash-provenanced consumption, artifact/result/trigger writes, journal outcome |
| `src/main.rs` scheduler wake reasons | ready draw result bypasses ordinary wake-signal starvation for cloud route and triggers the creature instead of waiting for random/free-will wake |

## ses43 additions

| Area | Owns additionally |
|---|---|
| `src/main.rs` MCP settings | `validate_mcp_server_entry` (flatten-viability probe through `flat_server_tool(name, "x")` — the 48-char budget stays owned by mcp.rs; flattened-namespace collision rejection across sibling entries), `upsert_mcp_server`/`remove_mcp_server` commands, `mcp_servers` in UiSnapshot |
| `frontend/settings.html` | MCP servers card in the pet pane: server rows, add/edit form (args one-per-line, allowlist comma-separated), `.row[hidden]` specificity fix |
| `frontend/settings.js` | `mcpServersCache` + synchronous `renderMcpServers` rebuild, quick enabled toggle through upsert, add/edit form with validation errors surfaced inside the form |
