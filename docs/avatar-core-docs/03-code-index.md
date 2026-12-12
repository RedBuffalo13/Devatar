# avatar-core — Code Index

> Fast lookup: symbol → file. Same-iteration updates (Rule 6).

## Functions

| Symbol | File | Notes |
|---|---|---|
| `alarm_allowed` | `free_will.rs` | gate by user toggle, due timestamp and minimum interval |
| `alarm_due` | `free_will.rs` | true when stored unix timestamp is now/past |
| `base_dir` | `paths.rs` | runtime root, usually `%APPDATA%/devatar` |
| `config_path` | `paths.rs` | persisted app config path |
| `current_dir` / `versions_dir` | `appearance.rs` | appearance storage layout |
| `ensure_charter` | `charter.rs` | seed-once owner law; takes incarnation `Lang` as final parameter and never overwrites owner edits |
| `read_charter` | `charter.rs` | capped charter injection text for wake prompts |
| `embedded_model_name` | `config.rs` | validated `embedded:` namespace extraction |
| `fruit_path` / `write_fruit` / `load_fruit` | `appearance.rs` | creature-drawn harvest sign `fruit.svg` in current appearance; re-sanitized at load because it embeds into house-owned plant.svg |
| `list_versions` / `snapshot_version` | `appearance.rs` | numeric version ordering, rotation to `MAX_VERSIONS` |
| `load_appearance` / `load_raw_current` | `appearance.rs` | sanitized payload plus raw current pair for change detection |
| `write_mode_variant` / `missing_modes` / `has_base_appearance` | `appearance.rs` | stepwise mode-variant chain storage (base first, then one mode per artist pass) |
| `load_config` | `config.rs` | missing/invalid config falls back to defaults |
| `load_state` | `state.rs` | missing/invalid avatar state falls back to defaults |
| `local_model_name` / `is_local_model_id` | `config.rs` | `local:` namespace helpers |
| `mailbox_dir` | `paths.rs` | mailbox protocol root |
| `normalize_model_id` | `config.rs` | trims and rejects invalid model identifiers |
| `now_unix` | `time.rs` | current unix timestamp |
| `parse_wake_policy` | `free_will.rs` | `never` / timestamp / invalid classification |
| `revert_appearance` | `appearance.rs` | restore newest stored version and remove that version directory |
| `sanitize_css` / `sanitize_svg` | `appearance.rs` | reject scripts, external fetches/imports, truncated SVG without `</svg>` and oversize files; standard SVG xmlns is allowed |
| `save_config` | `config.rs` | atomic JSON write |
| `save_state` | `state.rs` | atomic JSON write |
| `state_path` | `paths.rs` | tamagotchi state path |
| `validate_gpu_backend` | `config.rs` | `auto`/`vulkan`/`cpu` only |
| `validate_model_id` / `validate_selected_model` | `config.rs` | ASCII id whitelist plus namespaced local/embedded ids |
| `validate_sim_name` / `validate_manifest` | `sim.rs` | sim grammar/manifest validation; final `Lang` parameter selects creature-facing error prose |
| `write_status` / `read_status` | `sim.rs` | atomic `status.json` persistence for house-written simulation state |
| `write_atomic` | `atomic.rs` | temp-write, fsync, rename |
| `write_current` | `appearance.rs` | atomically publishes supplied parts; omitted CSS/SVG parts remove stale files instead of inheriting them |

## Types / Classes

| Symbol | File | Notes |
|---|---|---|
| `AgentBubble` | `mailbox.rs` | timestamp + body parsed from `from_devin.txt` |
| `AppearancePayload` | `appearance.rs` | camelCase UI payload: css/svg/source/version_count |
| `AppConfig` | `config.rs` | selected model, free-will toggle, compact mode, embedded library, gpu backend |
| `AvatarMood` | `state.rs` | UI-legible derived mood |
| `AvatarState` | `state.rs` | energy/bond/curiosity and timestamps |
| `EmbeddedModelEntry` | `config.rs` | `{name,path}` library entry; path is a link to the source GGUF |
| `Mailbox` | `mailbox.rs` | typed access to protocol files |
| `RawAppearance` | `appearance.rs` | `(Option<css>, Option<svg>)` pair used for snapshots |
| `Signal` | `mailbox.rs` | doorbell/alarm/none |
| `WakePolicy` | `free_will.rs` | parsed free-will policy |

## Public API / Commands

| Name | Handler file | Contract |
|---|---|---|
| crate re-exports | `lib.rs` | downstream crates use root-level names for stable core primitives |
| `appearance` module | `appearance.rs` | public module because the local brain writes skins and the desktop polls/snapshots them |

*Last updated: 2026-12-03*

## ses8 additions

| Symbol | File | Notes |
|---|---|---|
| `ArtifactMeta` | `mailbox.rs` | `{name, created_unix}` parsed from `<ts>-<slug>.md` filenames; camelCase serialized |
| `Mailbox::write_artifact` | `mailbox.rs` | `artifacts/<ts>-<slug>.md`, 1 MiB cap, rotation 30, collision suffix `-N` |
| `Mailbox::list_artifacts` | `mailbox.rs` | newest-first listing |
| `Mailbox::read_artifact` | `mailbox.rs` | strict name validation: `.md` suffix, no separators/`..` |

## ses23 additions

| Symbol | File | Notes |
|---|---|---|
| `reminders.rs` | `reminders.rs` | reminders.json store: add/list/remove/take_due, ≤20 active, atomic writes; due items surface independent of free_will |
| `consume_mail` / `mail_io_lock` | `mailbox.rs` | atomic mail consumption — mail arriving mid-wake is no longer eaten |

## ses50 additions

| Symbol | File | Notes |
|---|---|---|
| `is_checkpoint_file` | `deep.rs` | `checkpoint-<slug>.md` basename pattern of the deep-thread discipline; archived (`checkpoint-archive-`) and lookalike names excluded — a closed thread buys no exemptions |
| `InterruptedDebris` / `CheckpointDebris` | `deep.rs` | house-truth snapshot of an interrupted deep session: summary/duration/outcome, live checkpoints with mtime+minutes-into-session+excerpt, stale-open count, progress tail fallback when the discipline died early |
| `scan_interrupted_debris` | `deep.rs` | assembles debris from history plus workdir; `Some` only when the last session is timeout/failed — completed/killed leave silence upstream |
| `has_live_checkpoints` | `deep.rs` | true when any checkpoint mtime falls inside the interrupted session window — the short cooldown rewards the discipline, never the interrupt itself |
| `continuation_cooldown_unix` | `deep.rs` | fixed short gap (`now + hours*3600`) replacing the random long roll for continuable threads |
| `AppConfig.deep_continuation_gap_hours` / `DEEP_CONTINUATION_GAP_HOURS_RANGE` / `default_deep_continuation_gap_hours` | `config.rs` | owner knob 1..=24 hours, default 3 |

## ses32 additions

| Symbol | File | Notes |
|---|---|---|
| `write_deep_request` | `deep.rs` | atomic validated write of one pending creature deep request; final `Lang` parameter selects validation prose |
| `budget_check` | `deep.rs` | enabled/cooldown/weekly budget gate; final `Lang` parameter selects rejection prose; cooldown uses rounded-up minutes so `~0ч` never means almost an hour |
| `peek_deep_request` / `take_deep_request` | `deep.rs` | non-consuming/consume-once request reads; final `Lang` parameter selects parse/validation error prose |

## ses26 additions

| Symbol | File | Notes |
|---|---|---|
| `PlantState` / `PlantBranch` | `garden.rs` | serde plant morphology inside `Garden`; caps: 64 branches, 120 leaves, 24 flowers |
| `PlantState::grow` | `garden.rs` | metrics mapping: wanderer diffusion → vegetative branching, forage success → leaves, swarm order → flowering; slowed tempos (BIOMASS/LENGTH/LEAF_SLOWDOWN consts), bloom cycle: flowers age out, fall, branch cools down and reblooms; garden RNG deterministic/persisted |
| `PlantState::svg_render` / `svg_render_fruits` | `garden.rs` | transparent 80×90 widget SVG; bounded output, no external references; fruits variant hangs up to MAX_FRUITS (12) harvest signs on branch tips, deterministic jitter/scaling |
| `FruitArt` / `prepare_fruit_art` / `MAX_FRUITS` | `garden.rs` | creature fruit svg inner+viewBox extraction (input pre-sanitized); house default berry when creature art absent |
| `Garden::apply_action` | `garden.rs` | feed/disturb/water/watch validation and bounded tick modifiers; invalid actions rejected without mutation |
| `McpServerEntry` | `config.rs` | owner-configured stdio MCP server `{name,command,args,enabled}`; creature cannot edit it |
| `AppConfig.mcp_embedded_enabled` | `config.rs` | experimental owner opt-in; false by default, so embedded minds do not receive MCP unless explicitly enabled |

## ses33 additions

| Symbol | File | Notes |
|---|---|---|
| `DrawRequest` / `DrawResult` | `draw_bridge.rs` | cloud image-order/result payloads; completed requires artifact, failed requires error |
| `take_draw_request` | `draw_bridge.rs` | rename-aside consume-once; `.processing` survives as the in-flight crash marker and recovery is explicit |
| `clear_draw_processing` | `draw_bridge.rs` | caller-owned cleanup after outcome/notification write attempt |
| `write_draw_result` / `read_draw_result` | `draw_bridge.rs` | validated atomic outcome persistence |
| `write_draw_trigger` | `draw_bridge.rs` | consume-once result-ready wake marker |
| `substitute_owner` | `src/lib.rs` | single-pass `{owner}` marker substitution — the only substitution path for creature-facing text (ses45) |
| `grace_minutes` / `hard_wall_unix` | `src/deep.rs` | advisory-cap math: grace = clamp(cap/4, 5, 20); hard wall recovers the cap exactly from the ActiveDeep snapshot — single source of truth for prompt, watchdog and loop notification (ses46) |
