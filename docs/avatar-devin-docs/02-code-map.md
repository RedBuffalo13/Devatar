# avatar-devin — Code Map

> Updated **in the same iteration** as any file change (Rule 6).

## crates/avatar-devin/src

| File | Owns | Depends on | Depended on by |
|---|---|---|---|
| `cli.rs` | Devin CLI discovery, version check, auth detection | std process/env/fs | desktop runtime |
| `deep_prompt_template.md` | Russian deep-form genre walls for the cloud mind: project read-only, no auto-apply, depth never spawns depth, `progress.md` + `deep_final.md` contract, per-thread `checkpoint-<slug>.md` discipline with startup reading and archive ritual, `{DEEP_CONTINUATION}` slot | none | included into `wake.rs` deep launch |
| `deep_prompt_template_en.md` | English deep-form twin with identical substitution markers, file-contract shapes and the same per-thread checkpoint discipline plus continuation slot | none | selected by language in `wake.rs` deep launch |
| `lib.rs` | public API re-exports | all module files | downstream crates |
| `models.rs` | parse `devin models list --format json`; list runtime models | serde_json, `avatar-core` validation | desktop model picker |
| `wake.rs` | wake prompt rendering (incl. consume-once `draw_trigger` injection), print-mode correspondence launch, deep-form smart-permission launch with ATIF export, pid lock checks | `avatar-core` mailbox/time/atomic/deep/draw_bridge, std process | desktop scheduler |
| `wake_prompt_template.md` | Russian agent-visible wake protocol prompt incl. mailbox file contracts (garden, reminders, deep requests, draw orders, sims manifest ordering in the short form) | none | included into `wake.rs` |
| `wake_prompt_template_en.md` | English wake protocol twin with identical substitution markers, protocol filenames and file-contract shapes | none | selected by language in `wake.rs` |

## Metrics

- Source files: 4 rs + 4 prompt templates (RU/EN twins) · Tests: 34 · LOC: ~1956 (rs)

*Last updated: 2026-12-10*

## ses49 adjustments (i18n)

| Module | Owns additionally |
|---|---|
| `wake.rs` | language selection everywhere the cloud creature reads prose: `WakeRequest.language`/`DeepWakeRequest.language` (`"ru"`/`"en"`, empty/unrecognized = Russian byte-identical default); template twin selection in `render_wake_prompt`/`render_deep_prompt`; every runtime block (`intentions`, `garden`, `compose`/`draw` results, `deep_fate`, `deep_cooldown`, `deep_docs`, `notes`, `show_docs`) takes `lang: Lang` as last parameter with English beside byte-identical Russian |

## ses32 adjustments

| Module | Owns additionally |
|---|---|
| `wake.rs` | deep request fate framing now attributes the mind of each recorded session and states cooldown in minutes with an explicit no-resubmit instruction |

## ses33 additions

| Module | Owns additionally |
|---|---|
| `wake_prompt_template.md` | cloud-visible `draw_request.json`/`draw_result.json` contract: no shell/localhost, owner image settings gate, async generation, house-triggered wake on readiness |
| `wake.rs` | consume-once `draw_result_block` injection into the first cloud prompt that picks up `draw_trigger` |
