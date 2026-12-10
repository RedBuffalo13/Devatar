# avatar-local — General Description

## Purpose

`avatar-local` is the home mind for LM Studio and embedded llama.cpp brains. Local models are too weak for direct tool-use, so the crate implements a **structured wake**: Rust reads the mail, the model answers strict JSON, Rust validates and executes the ordered actions itself. Mailbox semantics stay identical across brains — the rest of the system cannot tell which mind answered.

## Interfaces

| Direction | Interface | Notes |
|---|---|---|
| Inbound | `run_local_wake(client, mailbox, model, ctx: WakeContext)` | called on a dedicated thread per wake; ctx carries pet/sandbox/notes/freewill/vision/exec/MCP capability flags |
| Outbound | OpenAI-compatible HTTP (`GET /v1/models`, `POST /v1/chat/completions`) | LM Studio or embedded llama-server |
| Owned process | embedded `llama-server` on a dynamic loopback port | spawned from the pinned llama.cpp runtime; mmproj auto-attached when present |
| Owned process | diffusion `sd-server` on a dynamic loopback port | lazy spawn for a validated draw order, idle-unload after 15 min |
| Owned process | MCP server child processes | one per wake, owner-configured stdio servers only |

## Key structure

```
crates/avatar-local/
  src/client.rs   # OpenAI-compatible blocking client, dynamic GBNF grammar per availability
  src/reply.rs    # WakeReply + lenient JSON extraction + reasoning-channel strip + policy sanitization
  src/wake.rs     # wake pipeline, agent loop, tool execution, artist stepwise chain, MCP canary/execution
  src/mcp.rs      # dependency-free NDJSON stdio JSON-RPC client + input-schema validation
  src/search.rs   # keyless web search artifacts
  src/fetch.rs    # SSRF-guarded page fetching/extraction
  src/server.rs   # pinned llama.cpp runtime and embedded server lifecycle
  src/draw.rs     # pinned sd.cpp runtime and real image generation
  src/music.rs    # score-text to WAV synthesis, pure phase math
  src/exec.rs     # sandboxed command execution under double gate
  src/recall.rs   # recursive read-only memory/workshop/notes search
  src/calc.rs     # arithmetic/datetime evaluation
  src/feeds.rs    # wiki/arxiv/gh/hn/RSS digest fetching
  src/sandbox.rs  # workshop path containment
```

## Protocol notes

- Conversation contract: one strict JSON object. Core fields are `bubble`, `status`, `wake_policy`, `journal`; optional fields order tools (`search`, `read`, `file`, `draw`, `work`) or update creature memory (`memory`, `me`, `interests`, `archive`).
- Grammar-mode inference cannot emit sections after the closing JSON object, so file/workshop contents travel inside JSON keys such as `file_content` and `work_content`. `===...===` sections remain a cloud/fallback format.
- The agent loop is bounded: Rust executes at most one ordered action per model reply, feeds the real result back, caps iterations and repeated orders, and never lets the model claim success before execution.
- Image generation is not a side effect of ordinary conversation: with owner mail present, a `draw` order is valid only when that mail contains explicit image intent. Otherwise Rust rejects it with feedback and does not call sd.cpp. Mail-free autonomous wakes may still choose drawing as free-time activity.
- Dominant repetition is treated as model failure, not output: such a reply is quarantined before tool execution, executable and memory fields are discarded, and repetitive assistant entries already stored in `log.txt` are hidden from future prompt history.
- `wake_policy` is sanitized to `never` or a unix timestamp sufficiently in the future.
- Attachments: text up to 4 KiB is inlined; binary/oversize files are noted by name only.
- Consumption is race-free: only the exact lines read are removed from `to_devin.txt`; mid-wake arrivals survive.
- Reasoning channels (`<|channel>thought … <channel|>`) are stripped before parsing, quarantine, history replay and continuations — Gemma's private reasoning never becomes protocol or bubble (ses27).
- The artist is a separate sections-only inference for weak minds: base skin first, then one mode variant per pass, then the harvest fruit — house law since ses6, extended in ses28.
- MCP is a prototype door: the client discovers tools per wake, validates arguments against the server schema before any side effect, and a per-model capability canary (`mcp-canary-v5`) hides the door from minds that cannot hold the shape. Embedded brains enter only through the owner's explicit opt-in.
- Deep form (ses32) is a mode of the same agent loop: 24 iterations, the request framing replaces free-time framing, cooperative cancellation is checked each iteration, write/delete budget widens 3→12, appearance/artist orders are genre-walled off, and completion is stepwise — one `progress.md` write, then exactly one `deep_final.md` write. `deep_request` itself is a short-form tool, grammar-gated by the owner's `deep_enabled` switch and hidden inside depth — depth never spawns depth. Embedded deep exec is limited to a pre-spawn-validated inspect-only whitelist; LM Studio full exec requires the owner opt-in.

*Last updated: 2026-12-08*
