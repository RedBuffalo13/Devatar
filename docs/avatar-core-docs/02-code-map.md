# avatar-core — Code Map

> Updated **in the same iteration** as any file change (Rule 6).

## crates/avatar-core/src

| File | Owns | Depends on | Depended on by |
|---|---|---|---|
| `appearance.rs` | creature appearance payload, CSS/SVG sanitizers, current→versions→kernel fallback, version rotation, atomic skin publication | serde, std fs/path | desktop snapshot, `avatar-local` artist/wake path |
| `atomic.rs` | write-temp-then-rename persistence primitive | std fs/io | `config.rs`, `state.rs`, `mailbox.rs`, `appearance.rs`, downstream wake code |
| `charter.rs` | owner law seeded once into mailbox in the incarnation language (`DEFAULT_CHARTER_RU`/`DEFAULT_CHARTER_EN`), never rewritten by the creature | `config::Lang`, std fs | wake prompts both brains |
| `config.rs` | `AppConfig`, embedded-model library, config load/save, model-id validation including `local:`/`embedded:` namespaces | serde, `atomic.rs` | desktop commands, scheduler |
| `deep.rs` | deep-form request validation/consume-once, budget bookkeeping (`history.json`/`active.json` outside creature reach), minute-honest cooldown rejections in the incarnation language, interrupted-session debris scan (`checkpoint-*.md` live/stale windows) and continuation-cooldown helpers | serde, `atomic.rs`, `config::Lang` | desktop deep scheduler, `avatar-local` deep_request tool, `avatar-devin` deep fate framing |
| `download.rs` | cancelable SHA256-verified download pipeline shared by runtime/model downloads | std net/fs | desktop download commands |
| `draw_bridge.rs` | cloud image-order mailbox contract: validation, consume-once, in-flight crash provenance, result/trigger files | serde, `atomic.rs` | desktop draw worker, `avatar-devin` prompt notice |
| `free_will.rs` | wake-policy parsing, due-alarm and minimum-interval rules | std | `mailbox.rs`, scheduler |
| `garden.rs` | companion statphysics (wanderer/Vicsek/foragers), `PlantState` morphology, fruit composition, bounded creature actions | serde, `atomic.rs` | desktop garden heartbeat, wake framing |
| `lib.rs` | public API re-exports | all core modules | downstream crates |
| `mailbox.rs` | mailbox files, doorbell/response/status/lock/signal behavior, attachment storage, artifact store (long-form brain results) | serde, `atomic.rs`, `free_will.rs` | desktop runtime, `avatar-devin` wake launcher, `avatar-local` wake pipeline |
| `models.rs` | GGUF header scan — trained context length per embedded model | std fs | desktop embedded server spawn clamp |
| `paths.rs` | runtime paths under `%APPDATA%/devatar` or fallback | std env/path | desktop runtime |
| `proc.rs` | silent child process spawning without console windows | std process | downstream crates spawning children |
| `reminders.rs` | durable reminder storage, add/list/remove/take_due, cap 20 active | serde, `atomic.rs` | desktop reminder heartbeat, wake prompts |
| `sim.rs` | creature-authored simulation contract (`sim.json`/`status.json`/`sim.stop`), name/manifest validation in the incarnation language, status persistence | serde, `atomic.rs`, `config::Lang` | desktop sim supervisor, `avatar-local` sim tool |
| `state.rs` | tamagotchi energy/bond/curiosity and mood derivation | serde, `atomic.rs` | desktop snapshot and scheduler |
| `time.rs` | unix-time helper | std time | scheduler and wake code |

## Metrics

- Source files: 17 · Tests: 82 · LOC: ~4830

*Last updated: 2026-12-10*

## ses23 — новые модули

| Module | Responsibility |
|---|---|
| `reminders.rs` | reminders.json store: add/list/remove/take_due, ≤20 active, atomic |

## ses26 additions

| Module | Responsibility |
|---|---|
| `garden.rs` | companion physics plus `PlantState`: deterministic growth morphology, bounded creature-action modifiers, plant SVG render with artifact-count fruits (`svg_render_fruits`, `FruitArt`/`prepare_fruit_art`, MAX_FRUITS=12), garden metrics line |
| `config.rs` | additionally owns `McpServerEntry`, owner-only `AppConfig.mcp_servers`, and experimental owner opt-in `mcp_embedded_enabled` for embedded MCP use |

## ses32 adjustments

| Module | Owns additionally |
|---|---|
| `deep.rs` | house-side atomic validated `write_deep_request` used by the local `deep_request` tool path; cooldown rejection reasons are minute-honest rather than misleading integer hours |

## ses33 additions

| Module | Responsibility |
|---|---|
| `draw_bridge.rs` | `DrawRequest`/`DrawResult` contract for cloud image generation: prompt cap 1200, semantic outcome validation, rename-aside consumption with `.processing` retained during execution, explicit interrupted recovery, atomic result + consume-once trigger |
