# avatar-local — Code Map

> Updated **in the same iteration** as any file change (Rule 6).

## crates/avatar-local/src

| File | Owns | Depends on | Depended on by |
|---|---|---|---|
| `calc.rs` | arithmetic and datetime evaluation without a parser dependency | std | `wake.rs` agent loop |
| `client.rs` | OpenAI-compatible HTTP client for LM Studio and embedded llama-server, dynamic GBNF grammar per tool availability (incl. `allow_deep` gate) | ureq, serde_json | `wake.rs`, desktop model merge/embedded pipeline |
| `context.rs` | context budget manager: measures every prompt block, sheds lowest-value cargo before silent server truncation eats protocol instructions | std | `wake.rs` |
| `draw.rs` | pinned sd.cpp runtime acquisition, managed `SdServer` (dynamic port, config-key respawn, 15-min idle unload), real PNG generation, runtime download | ureq, serde_json | `wake.rs` draw tool, desktop cloud draw bridge |
| `exec.rs` | sandboxed command execution under double gate; parameterized timeout (30s short / 300s deep); pre-spawn embedded-deep inspect-only whitelist validation | std process | `wake.rs` exec tool |
| `feeds.rs` | wiki/arxiv/github/hackernews/RSS digest fetching for free-time research | ureq | `wake.rs` feed tool |
| `fetch.rs` | page fetching for the agent loop: SSRF guard (no private/loopback hosts, no credentials), script/style stripping, article/main preference, entity decoding, capped extraction | ureq | `wake.rs` |
| `lib.rs` | re-exports | client/server/wake | desktop |
| `mcp.rs` | dependency-free NDJSON stdio JSON-RPC client, initialize/list/call, input-schema validation before any side effect | serde_json, std process | `wake.rs` MCP door |
| `music.rs` | score-text to WAV synthesis, pure phase math (sine + harmonic, AD envelope), caps 200 notes/30s | std | `wake.rs` compose tool |
| `project.rs` | read-only owner-project search/read inside explicitly configured roots | std fs | `wake.rs` deep project tools |
| `recall.rs` | recursive read-only memory/workshop/notes search, depth 4, cap 100 files | std fs | `wake.rs` memory_recall tool |
| `reply.rs` | `ToolKind` enum (21 native + dynamic MCP), reasoning-channel stripping before protocol parsing, lenient JSON extraction, sentinel-junk detection, memory keys, wake-policy sanitization, section extraction | serde_json | `wake.rs` |
| `sandbox.rs` | workshop path containment — creature writes never escape the sandbox root | std path | `wake.rs` work tools |
| `search.rs` | keyless DuckDuckGo web search: fetch, redirect/entity decoding, result parsing, markdown composition | ureq | `wake.rs` |
| `server.rs` | pinned llama.cpp runtime acquisition, checksum verification, backend detection, embedded server lifecycle and kill-on-close job binding | ureq, sha2, windows-sys, tracing | desktop embedded brain |
| `wake.rs` | shared short/deep agent pipeline: race-free consume, one order per iteration executed by Rust and fed back (cap 8 short / 24 deep), repetition quarantine, artist stepwise chain, deep framing/cancellation/stepwise completion/write budget/genre walls, MCP canary/execution, appearance publication, incarnation-language selection of creature-facing prompts and house feedback | client, reply, search, fetch, draw, exec, sandbox, recall, calc, feeds, project, mcp, avatar-core, tracing | desktop scheduler/send path |

## Metrics

- Source files: 17 rs + bin · Tests: 177 passed unit (+1 ignored live-only) + 2 active MCP integration (live-network/model tests ignored by default) · LOC: ~14728

*Last updated: 2026-12-10*

## ses23 — новые модули

| Module | Responsibility |
|---|---|
| `context.rs` | бюджет контекста: estimate chars/3, fit_messages (сброс oldest пар → хвост memory) |
| `sandbox.rs` | canonical path guard + work_list/read/write/delete мастерской |
| `recall.rs` | memory_recall: полнотекстовый поиск по archive/journal/log/artifacts |
| `calc.rs` | calc/datetime: арифметический парсер, конвертации единиц, локальное время |
| `feeds.rs` | feed_read: wiki/arxiv/gh/hn JSON API + RSS/Atom scanner (SSRF-guarded) |

## ses26 additions

| Module | Responsibility |
|---|---|
| `mcp.rs` | dependency-free MCP stdio prototype: newline-delimited JSON-RPC, initialize/tools/list/tools/call, per-request timeout, output cap, explicit flat→original tool map |
| `src/bin/mcp_echo_server.rs` | CI/test MCP server speaking NDJSON stdio, exposing hyphenated `echo-tool`, and optionally writing each echoed text to a receipt path for live end-to-end proof |
| `client.rs` | additionally owns LM Studio multimodality detection (`/v1/models` metadata then one-pixel probe, semantic verdict cache) and dynamic `mcp_*` schema projection |
| `wake.rs` | additionally owns final bubble containment, garden tool execution, MCP capability canary and MCP execution feedback, artist stepwise chain incl. FRUIT section |

## ses32 adjustments

| Module | Owns additionally |
|---|---|
| `exec.rs` | parameterized exec timeout (30s short / 300s deep) and pre-spawn embedded-deep whitelist validation |
| `reply.rs` | `ToolKind::DeepRequest` parsing with mandatory summary plus plan |
| `client.rs` | `allow_deep` grammar gate for the `deep_request` enum value |
| `wake.rs` | shared short/deep agent pipeline, local deep framing/cancellation/final-artifact verdict, deep request house-write execution, stepwise deep completion feedback, deep write budget, short-form-only appearance/artist wall |

## ses42 adjustments

| Module | Owns additionally |
|---|---|
| `mcp.rs` | multi-server lifecycle: always-namespaced `mcp_<server>_<tool>` spelling inside the 48-char budget, per-server tool_allowlist filtering at discovery, duplicate flat-name skip, owns_tool dispatch routing |

## ses43 adjustments

| Module | Owns additionally |
|---|---|
| `mcp.rs` | `flat_server_name` — pub namespace-identity helper over flatten (empty for Cyrillic-only names), used by desktop settings validation to reject flattened-namespace collisions between server entries |

## ses48 adjustments

| Module | Owns additionally |
|---|---|
| `wake.rs` | incarnation-language rendering for the local creature world: RU/EN system/tool/artist prompts, wake framing, deep framing, house feedback, journals, memory/quarantine notices, sim/workbench/look/show/search/read/file/draw/compose/garden/MCP feedback, and widget phase labels; English input intent/sentinel detection is additive and protocol markers stay fixed |
