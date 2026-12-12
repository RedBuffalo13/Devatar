# avatar-devin — Code Index

> Fast lookup: symbol → file. Same-iteration updates (Rule 6).

## Functions

| Symbol | File | Notes |
|---|---|---|
| `authenticated` | `cli.rs` | checks presence of Devin credentials file only |
| `discover` | `cli.rs` | finds CLI through PATH locator then install paths |
| `launch_wake` | `wake.rs` | writes prompt/output files and spawns non-interactive wake |
| `list_models` | `models.rs` | runs `devin models list --format json` with a 15s timeout |
| `lock_active` | `wake.rs` | true only when lock pid exists and process is alive |
| `parse_models_json` | `models.rs` | defensive parser for evolving CLI JSON shape |
| `compact_cost_label` | `models.rs` | `cost_tier:"Free"` → `free`+is_free; `cost_summary` → `$in/$out` compact label |
| `extract_price` | `models.rs` | pulls `$X` before ` / 1M Input|Output`, strips trailing `.0` |
| `pid_alive` | `wake.rs` | Windows tasklist / unix proc check |
| `render_wake_prompt` | `wake.rs` | substitutes mailbox/pet/dirs/freewill/framing/deep-fate placeholders into the language-selected prompt template (`Lang::parse(request.language)`; empty/unrecognized = Russian byte-identical default) |
| `deep_cooldown_line` | `wake.rs` | cooldown truth in rounded-up minutes plus explicit no-resubmit instruction; prevents the misleading `~0ч` knock-again loop |
| `render_continuation_block` | `wake.rs` | interrupted-depth house-truth block (summary, duration, per-thread checkpoint freshness, dead-discipline fallback) in the incarnation language; framed as facts, never an order |
| deep show bullet | `wake.rs` | conditional `{SHOW_DOCS}` slot in both deep templates — the show contract joins the depth file-contract list only while `DeepWakeRequest.show_enabled` licenses the door; caps one show per session |

## Types / Classes

| Symbol | File | Notes |
|---|---|---|
| `DevinCli` | `cli.rs` | executable path + optional version |
| `ModelInfo` (id/label/family/cost_summary/cost_label/is_free/is_beta) | `models.rs` | id/label/family/cost/beta flag for picker |
| `WakeLaunch` | `wake.rs` | pid plus prompt/output paths |
| `WakeRequest` | `wake.rs` | mailbox/workdir/model + artifacts+sandbox dirs, freewill, wake facts + `language` (`"ru"`/`"en"`, empty = Russian) |
| `DeepWakeRequest` | `wake.rs` | deep-form launch facts + `language` with the same empty-is-Russian law + `continuation` debris slot rendered into `{DEEP_CONTINUATION}` (empty when none) + `show_enabled` license for the deep show bullet |

## Public API / Commands

| Name | Handler file | Contract |
|---|---|---|
| crate re-exports | `lib.rs` | desktop imports root-level integration API |
| `wake_prompt_template_en.md` | `wake.rs` include-side template | English short-form prompt twin; exact marker inventory matches `wake_prompt_template.md` |
| `deep_prompt_template_en.md` | `wake.rs` include-side template | English deep-form prompt twin; exact marker inventory matches `deep_prompt_template.md` |

*Last updated: 2026-12-02*

## ses33 additions

| Symbol | File | Notes |
|---|---|---|
| `draw_result_block` | `wake.rs` | consumes `draw_trigger` once and injects the honest image outcome/artifact/error into the cloud wake prompt; stale results do not repeat |

## ses44 additions

| Symbol | File | Notes |
|---|---|---|
| MCP paragraph | `wake_prompt_template.md` | honest conditional line: owner-connected MCP tools (devin mcp add) are part of the house and may be used despite the «только переписка» frame; their absence is normal and must not be hallucinated. Deep template needs no line — shell is already sanctioned there |

## ses49 additions (i18n)

| Symbol | File | Notes |
|---|---|---|
| `language` field | `wake.rs` `WakeRequest`/`DeepWakeRequest` | `"ru"`/`"en"`; empty or unrecognized falls back to Russian — pre-i18n callers are byte-identical. Integrator populates it in `main.rs` `cloud_wake_request` |
| lang-parameterized blocks | `wake.rs` | `intentions_block`, `garden_block`, `compose_result_block`, `draw_result_block`, `deep_fate_block`, `deep_cooldown_line`, `deep_docs_block`, `notes_block`, `show_docs_block` all take `lang: Lang` as the last parameter; Russian strings byte-identical, English twins beside them |
| template selection | `wake.rs` `render_wake_prompt`/`render_deep_prompt` | `include_str!` of the `_en.md` twin when `Lang::En`, Russian template otherwise; `{owner}` empty-fallback is `lang.default_owner_name()` («друг»/«friend») |
| `[вложение: attachments/<name>]` | `wake_prompt_template_en.md` | the ONE intentional cyrillic survivor in the English template — avatar-local parses the marker literally, it is protocol not prose |
| i18n invariant tests | `wake.rs` tests | empty=ru byte-equality (digit-normalized), EN cyrillic-free outside the attachment marker, EN deep placeholder sweep, door discipline language-independent |
