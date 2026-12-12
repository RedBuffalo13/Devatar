# avatar-local — Code Index

> Fast lookup: symbol → file. Same-iteration updates (Rule 6).

## Functions

| Symbol | File | Notes |
|---|---|---|
| `LmStudioClient::new` / `default_localhost` | `client.rs` | base url config; localhost:1234 default |
| `LmStudioClient::list_models` | `client.rs` | GET `/v1/models`, 4s timeout |
| `LmStudioClient::probe` | `client.rs` | availability check |
| `LmStudioClient::chat` | `client.rs` | system+user convenience wrapper |
| `LmStudioClient::chat_messages` | `client.rs` | POST `/v1/chat/completions`, 420s timeout, temp 0.7, max_tokens 900 |
| `LmStudioClient::chat_messages_with_max_tokens` | `client.rs` | same call with explicit token budget; artist wake uses 900 |
| `detect_backend` | `server.rs` | `cpu`/`vulkan` preference, otherwise auto-detect by `vulkan-1.dll` |
| `ensure_runtime` | `server.rs` | downloads pinned llama.cpp artifact, verifies SHA256, extracts with System32 bsdtar |
| `server_exe` | `server.rs` | runtime layout path |
| `verify_sha256` | `server.rs` | mismatch deletes the downloaded file |
| `EmbeddedServer::base_url` | `server.rs` | dynamic loopback port (`127.0.0.1:0` allocation, identity check) OpenAI-compatible endpoint |
| `EmbeddedServer::ensure_running` | `server.rs` | one server process, kill+respawn on model change, health probe up to 120s, reasoning disabled so hidden thinking cannot eat the structured-answer token budget |
| `EmbeddedServer::stop` | `server.rs` | explicit child termination; Drop calls it too |
| `extract_json_object` | `reply.rs` | brace-matching extraction tolerant to prose/fences/strings |
| `extract_field_value` | `reply.rs` | salvages a string field from malformed JSON |
| `extract_sections` | `reply.rs` | lenient `===NAME===` sections; case-insensitive markers, markdown fences ignored, final EOF section salvaged |
| `strip_reasoning_channels` | `reply.rs` | removes Gemma `<|channel>thought ... <channel|>` segments before extraction/fallback; unterminated reasoning becomes an honest truncation fallback, not private user-visible text |
| `parse_wake_reply` | `reply.rs` | lenient WakeReply parse with raw-text fallback and boolean/string `redraw`; operates on reasoning-stripped text |
| `sanitize_wake_policy` | `reply.rs` | never or unix > now+300 |
| `iso_utc_now` | `wake.rs` | Rfc3339/ISO via time crate — never hand-roll calendars |
| `read_attachments_mentioned` | `wake.rs` | inline text ≤4KiB, name-only otherwise, traversal-safe |
| `strip_attachment_markers` | `wake.rs` | removes `[вложение: …]` spans before prompting |
| `consume_read_mail` | `wake.rs` | race-free consumption: prefix strip → line subtraction fallback |
| `history_from_log` | `wake.rs` | reconstructs up to N user/assistant pairs; unanswered trailing question excluded; degenerate assistant repetition is replaced with a fixed placeholder |
| `repetition_degenerate` | `wake.rs` | dominant repeated-word detector for small-model repetition loops |
| `quarantine_degenerate_reply` | `wake.rs` | converts a repetition-loop reply into an honest house diagnostic and clears every executable order/memory write |
| `run_local_wake` | `wake.rs` | full pipeline (ctx: WakeContext — pet/sandbox/notes/freewill): read → conversation JSON → protocol files → guarded draw execution → optional separate artist wake; degenerate replies are quarantined before any tool execution |
| `notes_search_feedback` | `wake.rs` | read-only search over the owner-selected notes dir via recall::search_dir_readonly; honest not-configured when None |
| `draw_order_allowed` | `wake.rs` | execution guard: user-mail draw orders require explicit image intent in that mail; mail-free autonomous wakes may draw |
| `run_artist_wake` | `wake.rs` | private sections-only second inference; triggered by `redraw` or explicit appearance request; stepwise chain base → modes → fruit; `ArtistRequest` groups mail/self-request/intent and `lang` selects prompt/feedback language |
| `apply_appearance_sections` | `wake.rs` | sanitizes and publishes CSS/SVG/mode-variant/FRUIT sections; FRUIT stored via appearance::write_fruit, rejected fruit rejects whole pass |

## Types

| Symbol | File | Notes |
|---|---|---|
| `Backend` | `server.rs` | `Cpu`/`Vulkan`/`Cuda`; pinned artifact metadata |
| `EmbeddedServer` | `server.rs` | child process, active model, crash-loop guard |
| `LmStudioClient` | `client.rs` | base_url holder, Clone |
| `LocalWakeOutcome` | `wake.rs` | bubble + status returned to host |
| `WakeReply` | `reply.rs` | core conversation fields plus optional tool, content, work and memory keys |

## Prompt contracts

| Prompt | File | Contract |
|---|---|---|
| `SYSTEM_PROMPT_BASE_RU` / `SYSTEM_PROMPT_BASE_EN` | `wake.rs` | conversation only: strict JSON keys for status plus tool/memory orders; `draw` only for explicit image requests; no CSS/SVG in this response; selected by incarnation language |
| `ARTIST_SYSTEM_PROMPT_RU` / `ARTIST_SYSTEM_PROMPT_EN` | `wake.rs` | artist only: sections-only CSS/SVG output or exact `NO`; exact DOM classes and mood selectors; FRUIT section contract (viewBox 0 0 20 20, 3-5 shapes); mini CSS example; selected by incarnation language |

*Last updated: 2026-12-10*

## ses8 additions

| Symbol | File | Notes |
|---|---|---|
| `duckduckgo_search` | `search.rs` | keyless DDG html endpoint, browser UA, 15s timeout; errors are honest strings |
| `parse_results` | `search.rs` | `result__a`/`result__snippet` extraction, uddg redirect decode, entity decode; offline-testable |
| `results_to_markdown` | `search.rs` | deterministic artifact body — Rust writes links, never the model |
| `WakeReply.search` | `reply.rs` | optional query string ordered by the mind; salvaged like other fields |
| `mail_requests_search` | `wake.rs` | explicit-wish detector fallback (найди/поищи/search) with negation guards |
| `run_search_wake` | `wake.rs` | search → artifact → digest inference (300 tokens) → bubble overwrite; failure path is honest |

## ses23 additions (Phase 3/4)

| Symbol | File | Notes |
|---|---|---|
| `ToolKind` / `ToolCall` | `reply.rs` | one-action protocol enum (16 variants); single internal representation |
| `normalize_protocol` | `reply.rs` | new wire format → legacy fields (wake_in_minutes→wake_policy, memory_op+body→memory files incl. threads) |
| `ProtocolSchemaOptions` / `build_protocol_schema` | `client.rs` | dynamic GBNF: availability-filtered tool enum, search removed after 2 uses |
| `ContextBudget` / `fit_messages` | `context.rs` | chars/3 token estimate; sheds oldest history pairs then memory tail |
| `execute_work` / `work_list_feedback` / `work_read_feedback` | `sandbox.rs` | canonical path guard; workshop no longer write-only |
| `memory_recall_feedback` | `recall.rs` | full-text search over archive/journal/log/artifacts, ±200 char windows |
| `calc_feedback` / `datetime_feedback` | `calc.rs` | pure-Rust arithmetic parser + unit conversions + local datetime |
| `feed_read_feedback` / `parse_feed` | `feeds.rs` | wiki/arxiv/gh/hn JSON APIs + RSS/Atom scanner, SSRF-guarded |
| `remind_feedback` / `attachment_read_feedback` | `wake.rs` | reminder parsing (+40m/2h/HH:MM); chunked attachment reads via «name:offset» |
| `execute_read` paging | `wake.rs` | «URL page:N»/«URL find:term», 2000-char pages from 12000-char fetch |
| `SdServer` | `draw.rs` | managed diffusion server: lazy start, dynamic port, kill-on-close, 15-min idle unload |

## ses26 additions

| Symbol | File | Notes |
|---|---|---|
| `McpBridge` | `mcp.rs` | wake-owned stdio server process; NDJSON JSON-RPC, 8s request timeout, max 8 discovered tools, 3000-char output cap |
| `flat_tool_name` | `mcp.rs` | server tool name → grammar-safe `mcp_<name>`; flattening is only for schema, original spelling stays in discovery map |
| `McpBridge::call` | `mcp.rs` | resolves exact original, flat spelling, or prefixless flattened spelling through the explicit discovery map |
| `LmStudioClient::detect_vision_capability` | `client.rs` | two-stage multimodality verdict; cache key `(base_url, model)` in `vision_cache.json`; network failures never cache |
| `ProtocolSchemaOptions::mcp_tools` | `client.rs` | dynamic MCP tool names enter the grammar only after server discovery plus canary |
| `mcp_capability_probe` | `wake.rs` | per-model constrained canary with generic few-shot example, exact original name plus schema-valid JSON arguments, up to 3 semantic samples, `mcp-canary-v6` cache versioning (`-en` split for English probes); transport/server failure stays unconcluded; `McpProbeTool` groups the probed tool metadata |
| `flat_server_tool` | `mcp.rs` | ses42 multi-server spelling: server+tool → `mcp_<server>_<tool>` inside the 48-char budget, tool part truncates; None when either piece flattens empty or the server leaves no tool budget |
| `flat_server_name` | `mcp.rs` | ses43: flattened namespace identity of a server alone; None for names without any latin letter/digit — desktop settings validation compares entries by this spelling |
| `McpBridge::owns_tool` | `mcp.rs` | ses42: multi-server dispatch routing — does this bridge serve the ordered tool by original or flat spelling |
| `arguments_match_schema` | `mcp.rs` | conservative validation of the common JSON-schema object/required/property/type plus string/number bound core; used by the canary and again before `tools/call` so schema-invalid arguments never cause side effects |
| `garden_feedback` | `wake.rs` | validates feed/disturb/water/watch and atomically writes `mailbox/garden_action.txt`; scheduler, not the mind, mutates garden state |
| `write_house_bubble` | `wake.rs` | final user-bubble containment boundary for repetition and protocol debris |

## ses32 additions

| Symbol | File | Notes |
|---|---|---|
| `write_deep_request` | `avatar-core/deep.rs` | atomic validated house-side write of the creature's deep request |
| `exec_in_sandbox_with_timeout` | `exec.rs` | parameterized command ceiling; deep uses 300s without changing the 30s short reflex |
| `ToolKind::DeepRequest` | `reply.rs` | parsed tool order: `tool_arg=summary`, `tool_body=plan`, both mandatory |
| `ProtocolSchemaOptions::allow_deep` | `client.rs` | grammar gate for `deep_request`; permissive schema regression covers it |
| `LocalDeepWake` / `LocalDeepOutcome` | `wake.rs` | deep framing plus cooperative cancellation, fresh-final verdict and optional `continuation` debris for the interrupted-depth truth block |
| `run_local_deep_wake` | `wake.rs` | deep mode of the shared local agent pipeline, 60 iterations, progress/final contract |
| `deep_request_feedback` | `wake.rs` | house-validates and writes exactly one pending request; malformed orders never reach scheduler |
| `deep_missing_final_feedback` | `wake.rs` | stepwise completion nudge: fresh `progress.md` first, then exactly one `deep_final.md` write; never both actions in one order |
| `SHORT_MAX_WORK_OPS` / `DEEP_MAX_WORK_OPS` | `wake.rs` | write/delete spam walls: 3 in short reflex, 30 in deep where file work is the genre itself; `checkpoint-*.md` writes are exempt by owner decision — thread discipline never competes with results for the budget |
| `appearance_allowed_in_wake` | `wake.rs` | genre wall: direct appearance sections and second artist inference exist only outside deep sessions |

## ses51 additions

| Symbol | File | Notes |
|---|---|---|
| `PromptCapabilities.allow_show` / `PetContext.allow_show` | `wake.rs` | owner license threading for the show bridge — tool docs render the order only while the door is licensed, closing the undocumented-vs-wall-knocking gap |
| `free_time_menu_knows_real_capabilities` | `wake.rs` | menu must mention compose/garden/feed_read/memory_recall/file/redraw/search/sim; the no-draw guard is word-exact because «redraw» legitimately carries the substring |

## ses50 additions

| Symbol | File | Notes |
|---|---|---|
| `render_local_continuation` | `wake.rs` | local twin of the cloud continuation renderer — same house-truth block in the incarnation language, woven into `deep_wake_framing` |
| checkpoint contract in deep framing | `wake.rs` | per-thread `checkpoint-<нить>.md` rules, startup discipline («карта открытых нитей»), archive ritual and the write-cap exemption fact, RU/EN paired |

## ses44 additions

|---|---|
| `unique_namespace_entries` | `mcp.rs` | first-wins dedupe of MCP entries by flattened namespace; drops collisions and unspellable (e.g. Cyrillic-only) names, returns dropped names for honest warnings — wake-time enforcement for manual config.json edits |
| `redraw_intent` parse | `reply.rs` | optional creature-formulated appearance concept, 300-char cap, salvaged from malformed JSON like every protocol field |
| `ArtistRequest.redraw_intent` | `wake.rs` | the creature's `redraw_intent` reaches the artist prompt as the creature's binding intent; absent intent keeps the artist's free choice |
| `memory_recall_feedback` coverage | `recall.rs` | scan list extended with threads.md/intentions.md — the creature can recall its own open loops full-text, not only curated memory |
| owner substitution funnel | `wake.rs` | one `substitute_owner` pass over the assembled system text / user prompt / continuation feedback; `PetContext.owner_name` carries the word; log parse is generic over owner labels (ses45) |

## ses46 additions

| Symbol | File | Notes |
|---|---|---|
| `exec_in_sandbox_baseline` | `exec.rs` | default-on work set for every mind: validated flat-token commands — inspection verbs plus copy/move/ren/del and the py/python/node interpreters; rejects composition, quotes, substitutions and out-of-sandbox paths before spawn |
| `validate_baseline_exec` / `validate_interpreter_args` | `exec.rs` | pre-spawn validator; interpreter flags `-c`/`-e`/`-m`/`-p`/`--eval`/`--print` denied by name — module execution would be arbitrary code, not a grammar accident |
| `ToolKind::Sim` / `execute_sim_op` | `reply.rs` / `wake.rs` | sim orders: launch (writes sim.json order), stop (marker or order removal), list, status — honest «order accepted», never «started» |
| two-tier exec dispatch | `wake.rs` | `allow_exec` selects full shell vs baseline floor; baseline is always documented and always executable, the license only upgrades |
| `grace_minutes` | `avatar-core/deep.rs` | deep cap becomes advisory: watchdog kills at cap+grace, prompt framing and mid-loop notice tell the creature the ceiling is a recommendation with a grace tail |

## ses48 additions

| Symbol | File | Notes |
|---|---|---|
| `PetContext.lang` | `wake.rs` | incarnation-language stamp threaded through prompt assembly, tool feedback, journals, artist/MCP probes and deep framing; never chosen by the creature |
| `tool_docs` / `system_prompt` | `wake.rs` | select RU/EN prompt documentation and capability lines without changing protocol keys or grammar names |
| `random_wake_framing` / `first_boot_framing` / `deep_wake_framing` | `wake.rs` | language-selected wake framing while `{owner}`, `NOWSTAMP` and protocol markers remain substitution/protocol constants |
| `mail_requests_*` detectors | `wake.rs` | English appearance/draw/research/search intent clauses added as a union; Russian owner input remains accepted |
| `memory_value_is_sentinel` | `wake.rs` | bilingual sentinel values guard memory files against accidental wipes |
| `set_phase` | `wake.rs` | widget phase file now uses ASCII activity keys internally and renders them in the incarnation language; RU output strings are preserved through the RU mapping |
| `ArtistRequest` / `McpProbeTool` | `wake.rs` | parameter groups added when language threading pushed the artist wake and MCP canary past the clippy argument ceiling |
| `english_prompt_surfaces_have_no_cyrillic` / `english_house_feedback_surfaces_have_no_cyrillic` | `wake.rs` | invariant coverage for English prompt, framing, degenerate, deep and representative house-feedback surfaces |
