# desktop — Code Index

> Fast lookup: symbol → file. Same-iteration updates (Rule 6).

## Functions

| Symbol | File | Notes |
|---|---|---|
| `build_runtime` | `src/main.rs` | creates runtime dirs, loads config/state, discovers CLI, initializes LM/embedded clients |
| `creature_icon` | `src/main.rs` | procedural RGBA ring-creature tray icon |
| `dot` | `src/main.rs` | icon pixel helper |
| `get_snapshot` | `src/main.rs` | Tauri command: bubble/status/mood/config/CLI diagnostics/appearance payload |
| `hide_window` | `src/main.rs` | Tauri command: hide main widget window |
| `launch_embedded_wake` | `src/main.rs` | resolves library GGUF, starts local wake thread through embedded pipeline |
| `launch_local_wake` | `src/main.rs` | spawns the LM Studio wake thread, atomic `local_wake_running` guard |
| `list_models` | `src/main.rs` | Tauri command: merged Devin/LM Studio/embedded model list with cache |
| `main` | `src/main.rs` | Tauri application entrypoint |
| `pick_embedded_model` | `src/main.rs` | native GGUF picker, sanitizes library name, selects `embedded:<name>` |
| `quit_application` | `src/main.rs` | Tauri command: stop embedded server and exit app |
| `refresh_appearance` | `src/main.rs` | polls current skin, snapshots the previous observed skin into versions on change |
| `revert_appearance` | `src/main.rs` | Tauri command: restore newest stored skin version |
| `run_embedded_pipeline` | `src/main.rs` | ensure runtime/server then call `avatar_local::run_local_wake` against `127.0.0.1:12429` |
| `send_message` | `src/main.rs` | Tauri command: append user message/attachment to mailbox, update bond, trigger immediate wake |
| `set_free_will` | `src/main.rs` | Tauri command: persist Free Will toggle |
| `validate_mcp_server_entry` | `src/main.rs` | pure owner-facing MCP entry validation: flatten viability probe through `flat_server_tool(name, "x")`, flattened-namespace collision rejection across sibling entries |
| `upsert_mcp_server` | `src/main.rs` | Tauri command: validated add/replace of an MCP server entry keyed by `originalName`, persists config |
| `remove_mcp_server` | `src/main.rs` | Tauri command: remove MCP server entry by exact name, honest error when absent |
| `set_gpu_backend` | `src/main.rs` | Tauri command: persist gpu preference and restart embedded server lazily |
| `set_model` | `src/main.rs` | Tauri command: persist normalized model selection |
| `setup_tray` | `src/main.rs` | tray menu and show/hide/quit events |
| `spawn_scheduler` | `src/main.rs` | polling loop, lock/debounce, re-fire once on unread mail after wake end |
| `stop_embedded_server` | `src/main.rs` | shared explicit shutdown path |
| `try_launch_wake` | `src/main.rs` | mutex-serialized wake attempt; dispatches bare/`local:`/`embedded:` model namespaces |

## Types / Classes

| Symbol | File | Notes |
|---|---|---|
| `AttachmentIn` | `src/main.rs` | camelCase serde payload: name + dataBase64 (8 MiB decoded cap) |
| `RuntimeState` | `src/main.rs` | shared state for commands, scheduler, embedded server and appearance memory |
| `UiSnapshot` | `src/main.rs` | serialized frontend state snapshot |
| `WakeAttempt` | `src/main.rs` | Started/AlreadyRunning/NoCli/Failed outcome enum |

## Frontend contracts

| Name | File | Contract |
|---|---|---|
| `#creature` | `frontend/index.html` | carries `.creature` as the primary skin hook and `.devatar-creature` as compatibility alias for already-authored skins |
| `applyAppearance` | `frontend/main.js` | injects sanitized css, swaps svg innerHTML or restores kernel DOM, tracks source changes |
| mood classes | `frontend/main.js` + `styles.css` | `body` receives exactly one `mood-*` class per snapshot |

## Public API / Commands

| Name | Handler file | Contract |
|---|---|---|
| `get_snapshot` | `src/main.rs` | returns camelCase UI snapshot every poll |
| `hide_window` | `src/main.rs` | hides `main` window without exiting |
| `list_models` | `src/main.rs` | accepts optional `refresh`, returns `ModelInfo[]` |
| `pick_embedded_model` | `src/main.rs` | opens file picker; returns selected `embedded:<name>` or null |
| `quit_application` | `src/main.rs` | terminates app |
| `revert_appearance` | `src/main.rs` | restores latest stored skin version or errors when none exist |
| `send_message` | `src/main.rs` | accepts `message` + optional `attachment{name,dataBase64}`; appends line then triggers immediate wake |
| `set_free_will` | `src/main.rs` | accepts `enabled`, persists config |
| `set_gpu_backend` | `src/main.rs` | accepts `enabled`; `true` means auto/vulkan-if-present, `false` means cpu |
| `set_mcp_embedded_enabled` | `src/main.rs` | persists owner opt-in that lets embedded minds use configured MCP servers; servers themselves remain manual config |
| `set_model` | `src/main.rs` | accepts nullable `model`, persists normalized selection |

*Last updated: 2026-12-03*

## ses8 additions

| Symbol | File | Notes |
|---|---|---|
| `open_artifact_window` | `main.rs` | get-or-create `artifact` window (680×560, centered); hidden-not-closed on X, reused |
| `list_artifact_files` / `read_artifact` | `main.rs` | viewer data bridge; read validates name core-side |
| `open_external_url` | `main.rs` | http/https-only, `open` crate detached — links leave the webview for the system browser |
| artifact opening | `main.js` | results never open themselves: click on the fruited plant (`.plant.has-fruits`) or the results button opens the artifact window; orbiting file icon removed in ses28 |

## ses19 additions

|| Symbol | File | Notes |
|---|---|---|---|
|| `EMBEDDED_MODEL_CATALOG` | `src/embedded_catalog.rs` | pinned two-entry catalog: `gemma-1b` and `gemma-e4b`, with URL/SHA256/exact byte size/homepage/description |
|| `spec_by_key` | `src/embedded_catalog.rs` | validated catalog lookup; unknown keys are rejected before filesystem/network work |
|| `catalog_copy_candidates` | `src/embedded_catalog.rs` | pinned destination + registered copies + optional recursive scan; dedupes through `same_path` |
|| `verified_catalog_copy` | `src/embedded_catalog.rs` | adoption probe: exact byte size + pinned SHA256, includes nested library scan |
|| `sized_catalog_copy` | `src/embedded_catalog.rs` | cheap UI presence probe by exact byte size, no 4 GiB re-hash on every settings refresh |
|| `start_embedded_model_download` | `src/main.rs` | Tauri command accepting catalog `key`; adopts verified existing copy or starts cancellable SHA256 download and registers it |
|| `embedded_model_statuses` | `src/main.rs` | Tauri command returning catalog metadata plus downloaded/inLibrary/active/modelId/path for data-driven settings rows |
|| `refreshEmbeddedModels` | `frontend/settings.js` | serialized data-driven render/update of the two catalog rows; activation uses the real registered `modelId` |
|| `downloadSlotFor` | `frontend/settings.js` | progress-slot lookup covers catalog ids through `data-progress-for` as well as fixed runtime/image slots |
| `set_notes_dir` | `main.rs` | validates the owner notes dir exists (read-only, never created by the creature) |
| `cloud_wake_request` | `main.rs` | shared cloud WakeRequest constructor: owner dirs, freewill, random/first-boot facts |
| `refreshCloudModels` | `frontend/settings.js` | rebuilds cloud handoff options under `freeOnly` while preserving a saved unavailable/filtered selection as a labelled option instead of resetting it |

## ses26 additions

| Symbol | File | Notes |
|---|---|---|
| `route_selected_model` | `src/main.rs` | central selected-model routing invariant: `local:`/`embedded:` explicit namespaces, bare valid CLI id = explicit cloud, missing/broken = `NoModel` never implicit cloud |
| `read_plant_svg` | `src/main.rs` | Tauri command reading `mailbox/plant.svg` for the widget |
| `spawn_scheduler` garden block | `src/main.rs` | consumes `garden_action.txt` at most once, writes `plant.svg` no more than once/minute composited with artifact-count fruits (creature fruit.svg or house berry), appends fruit count to garden metrics; garden frames never shelved to artifacts (ses28) |
| `remove_legacy_garden_frames` | `src/main.rs` | one-time startup migration removing house-written `<stamp>-garden*.svg` frames from the creature results shelf; exact slug match, creature artifacts untouched |
| `WakeAttempt::NoModel` | `src/main.rs` | honest no-brain outcome instead of silent cloud fallback |

## ses32 additions

| Symbol | File | Notes |
|---|---|---|
| `launch_local_deep_session` | `src/main.rs` | active marker + cooperative local deep thread + exactly-once outcome finalization; moves the owned `InterruptedDebris` into the thread for the wake framing borrow |
| `run_lmstudio_deep_pipeline` | `src/main.rs` | LM Studio deep context in `deep/work`, owner-gated full exec at 300s |
| `run_embedded_deep_pipeline` | `src/main.rs` | embedded deep context, whitelist-only exec at 300s |
| `read_deep_progress` | `src/main.rs` | capped tail of `deep/work/progress.md` for live owner viewing |
| `open_deep_progress_window` | `src/main.rs` | dedicated deep progress child window |
| `deep-progress.html/js` | `frontend/` | polling progress viewer, refresh 2s, close through `close_child_window` |

## ses33 additions

| Symbol | File | Notes |
|---|---|---|
| `draw_bridge_tick` | `src/main.rs` | heartbeat detection for cloud image orders; at most one worker, no new consumption while result notification is pending |
| `execute_draw_bridge_request` | `src/main.rs` | validates interrupted provenance, calls managed sd generation, writes PNG artifact through `Mailbox::write_artifact_bytes` |
| `spawn_draw_bridge_worker` | `src/main.rs` | catch-unwind worker; writes result/trigger, journal line, clears in-flight marker only after trigger durability |
| `draw_notice_due` | `src/main.rs` | pure gate: trigger exists + CLI ready + selected route is explicit cloud |
| `draw_worker_running` | `src/main.rs` | atomic single-diffusion-job guard in `RuntimeState` |

## ses51 additions

|---|---|
| freewill prompt control | `frontend/settings.html`/`settings.js`/`i18n.js` | textarea row for the owner line-of-will — the backend command and snapshot field existed unwired since the freewill feature; empty saves as None |
| `allow_show` threading | `src/main.rs` | all four PetContext construction sites pass the owner bridge license into the local prompt pipeline; cloud deep passes `show_enabled` into DeepWakeRequest |
| `scripts/install-release.ps1` | repo root script | build-release + stop widget + install outside target/ + autostart registration + start — the release update procedure as code |

## ses50 additions

|---|---|
| deep continuation debris assembly | `src/main.rs` `deep_tick` | one `scan_interrupted_debris` per accepted launch, cloned into the cloud request and moved into local minds — outcome-honest upstream, so both genres render identical truth |
| short cooldown in `finalize_deep` | `src/main.rs` | timeout/failed with live checkpoints rolls the fixed owner gap (`deep_continuation_gap_hours`) instead of the random long roll; completed/killed always the long roll — the reward belongs to the discipline, never to the interrupt |
| `set_deep_budget` continuation param | `src/main.rs` | sixth validated field, range 1..=24; `DeepSnapshot.continuation_gap_hours` feeds the settings editor |
| settings continuation control | `frontend/settings.html`/`settings.js`/`i18n.js` | «Разрыв продолжения, часов» number row wired through apply/snapshot with an English dictionary twin |

## ses44 additions

|---|---|
| `validate_project_root` / `project_root_key` | `src/main.rs` | pure validation: existing directory, spelling-insensitive dedupe (case + slash direction + trailing separator fold on Windows) — owner spelling preserved for display |
| `add_project_root` / `remove_project_root` / `pick_project_root` | `src/main.rs` | Tauri commands: validated append, key-matched removal, native folder picker (rfd) — the project_roots editor backend |
| MCP collision enforcement | `src/main.rs` wake prep | enabled entries pass `avatar_local::mcp::unique_namespace_entries` before the wake — manual config.json edits can no longer shadow tools silently; dropped servers are tracing-warned |
| `projectRoots` in UiSnapshot | `src/main.rs` | snapshot carries configured roots for the settings editor |
| `set_owner_name` | `main.rs` | persists the owner word; refuses ':' / newlines (log-parse corruption) and «devatar» (signature collision) rather than sanitizing (ses45) |

## ses46 additions

|---|---|
| `reconcile_sims` | `src/main.rs` | heartbeat sim supervisor: consumes sim.json orders, spawns house-nannied processes in sims/<name>, honors sim.stop markers, reaps dead pids into honest status.json endings; cap two concurrent, owner-stop bypasses nothing — stop is a marker, not a kill license |
| sim tracking in RuntimeState | `src/main.rs` | live pid map the supervisor reaps against |
| embedded deep exec tier | `src/main.rs` | embedded deep minds ride the baseline floor (allow_exec=false) — full shell stays owner-licensed strong-mind territory |
