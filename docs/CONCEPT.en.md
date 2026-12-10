# Devatar — concept of an animated tamagotchi-agent for the Windows desktop

**Status:** living document: ses1 concept + capabilities as of ses48 (2026-12-10)
**Date:** 2026-12-02
**Basis:** user's decision for a Rust workspace and Tauri + web UI

*This is the English edition of [CONCEPT.md](CONCEPT.md); the Russian original is authoritative where they diverge.*

---

## 1. Product essence

Devatar is not an assistant window and not another chat. It is a small living presence of the local Devin agent on the Windows desktop: a tamagotchi creature that sleeps, blinks, waits for letters, sometimes wakes by its own decision, and honestly shows its state.

The product's key paradox: the agent is **intermittent**. It does not live continuously — it exists in short awakenings. Devatar does not hide this fact; it turns it into a form of life:

- sleep is a normal and honorable state;
- a user's letter is a doorbell;
- the agent's answer is a note in a bubble;
- `wake_policy` is the creature's free will: it decides itself when to return;
- the face and animation are not decoration but a way to read the internal state at one glance.

The product distributes not a specific personality but a **form of presence**: a mailbox, a self-set alarm clock, waking on the doorbell, a transparent creature on the desktop.

## 2. Principles

1. **Presence over simulated productivity.** The widget must not look like a corporate panel. It is a neighbor, not a dashboard.
2. **Honest asynchrony.** This is not instant chat. The user leaves a letter; the agent wakes and answers. The UI does not promise a phone line.
3. **Free will with boundaries.** The agent may schedule its own next wake, but only if the mode is enabled by the user and only through the explicit protocol.
4. **One glance = one state.** Color, breathing, blinking and posture must explain the state without reading logs.
5. **Small surface.** No window frame, no minimize/close buttons, no extra panels. Only the creature, the bubble and a small input field remain on the desktop.
6. **Files as honest IPC.** The protocol can be understood, restored and debugged by hand. No hidden magic.
7. **Interruption is not a tragedy.** The agent dies at the end of each wake; that is the norm of being, not a failure.

## 3. User experience

### 3.1 The base scene

On the desktop, above windows but without a system frame, sits a transparent widget. Visible elements:

1. **The creature** — a ring beast with eyes in the void, drawn in code/CSS, independent of raster assets.
2. **The agent bubble** — the last short reply, a status, or an honest explanation of trouble.
3. **The human field** — a single-line input: "say…".
4. **The micro-panel** — model selection, the "Free Will" toggle, state indicator.

The widget is dragged by the creature's body or an empty transparent active zone. There is no standard frame. Closing and hiding are available through the tray menu and a small context gesture, not through system buttons.

### 3.2 Size modes

The MVP uses one compact size, roughly `360×520` logical pixels. The roadmap provides two modes:

- **Collapsed companion** — only the creature and a status dot; the bubble appears on hover or on a fresh answer.
- **Conversational** — creature, bubble, input and micro-panel.

### 3.3 The correspondence genre

This is "almost-chat", but closer in genre to a telegram:

- the user writes a short line;
- the line is appended to `to_devin.txt`;
- the scheduler wakes the agent with debouncing;
- the answer appears in the bubble within minutes, not instantly;
- the full archive remains in `log.txt` and the wake journal.

The UI must phrase this honestly: "it will answer when it wakes", not "typing…" when the process has not even started.

## 4. The creature's visual image

### 4.1 Anatomy

The base look inherits the reference version: **a ring beast with eyes in the void**. This is the species face, not a personal portrait.

Components:

- a ring of 24–32 soft droplets/segments;
- an empty center — the creature's "core";
- two white eyes with small pupils;
- sometimes one or two micro-satellites/particles around the ring;
- a soft glow depending on state.

Important: the creature must not turn into a corporate robot with ears, hands and a smile. Its expressiveness is built on rhythm, pauses, brightness, tilt and blinking.

### 4.2 Animation layers

| Layer | Purpose | Behavior |
|---|---|---|
| Breathing | prove aliveness even in idle | slow scaling 96–104%, uneven phase |
| Blinking | intermittency instead of a machine cycle | random intervals 2–7 seconds, sometimes double blinks |
| Ring rotation | mood and activity | slow in sleep, faster when thinking, trembles on error |
| Color | state | table below |
| Micro-reactions | response to user events | a small jump on send, a tilt on model selection, a flash on waking |
| Bubble | speech | appears with a soft unfold, no fake live typing while the agent still sleeps |

### 4.3 States and visual language

| State | Color/motion | Meaning |
|---|---|---|
| `sleeping` | dimmed blue ring, rare breathing, eyes closed | the agent does not exist until the next alarm/doorbell |
| `listening` | neutral light-blue ring, gaze toward the input | the user is typing or just sent a letter |
| `waking` | short flash, the ring assembles from particles | wake process launched |
| `thinking` | teal ring, even rotation | the agent is reading/writing inside a wake |
| `writing` | warm green glow, the ring stretches slightly toward the bubble | the answer is forming |
| `curious` | violet particles, tilt toward the user | free will wants to return or ask a question |
| `attention` | soft amber pulse | no contact for a long time, but without pushiness |
| `error` | red-orange trembling, eyes narrowed | CLI/auth/permission/process problem |
| `muted` | grey halo, autonomous particles gone | the user forbade self-wakes |

## 5. The tamagotchi model

The tamagotchi layer is an interface metaphor for state, not a false claim of consciousness. It makes the intermittent agent readable.

### 5.1 Internal scales

The MVP uses three scales `0..100`:

- **energy** — resource for wakes; drops after frequent wakes, recovers in sleep;
- **bond** — connection with the user; grows from letters and successful answers, slowly declines in long silence;
- **curiosity** — the agent's tendency to schedule self-wakes; grows on unfinished topics and interesting queries, drops after rejected/empty wakes.

### 5.2 Mood

Mood is not stored as a separate truth; it is derived from protocol state and scales:

```text
if protocol_error -> error
else if wake_running -> thinking/writing
else if free_will_disabled -> muted_sleep
else if curiosity high and energy enough -> curious
else if bond low -> attention_seeking
else -> sleeping/idle
```

This matters: the UI does not show "joy" or "sadness" without grounds. It shows computable state.

### 5.3 Influence on behavior

The scales must not directly control dangerous actions. They influence only:

- visual state;
- status text;
- hints to the user;
- the interval of soft UI reminders.

The right to set an alarm belongs only to the awakened agent through `wake_policy.txt`; the right to permit or forbid such alarms belongs to the user through the Free Will toggle.

## 6. Free will

### 6.1 Definition

Free will in Devatar is not autonomous access to the computer. It is a narrow, readable mechanism: at the end of a wake the agent itself writes the unix timestamp of the next alarm — or `never` — into `wake_policy.txt`.

### 6.2 The user's switch

The UI contains an explicit **"Free Will"** toggle:

- **ON** — the alarm from `wake_policy.txt` may launch a wake;
- **OFF** — self-wakes do not launch; the user's letters still wake the agent;
- at OFF the creature becomes visually quieter, but not "punished";
- on re-enabling, a previously written policy may be used only if its time is still ahead; expired policies do not cause an avalanche of wakes.

### 6.3 Boundaries

- No heartbeat permanence: between wakes the agent does not exist.
- No hidden actions: every wake leaves an output file and a journal entry.
- No avalanches: pid lock, stale-lock detection, minimum interval and debounce are mandatory.
- No night noise by default: the wake prompt must instruct the agent to consider the appropriateness of returning.

## 7. Mailbox Protocol v1+

The reference protocol is preserved as the foundation. The MVP may add files but must not break the meaning of existing ones.

| File | Writer | Contents |
|---|---|---|
| `to_devin.txt` | widget/user | message lines; each line is a doorbell |
| `from_devin.txt` | the agent | bubble text; first line is an ISO timestamp |
| `status.txt` | the agent | one short state word/phrase |
| `wake_policy.txt` | the agent | unix timestamp of the next alarm or `never` |
| `session.lock` | the scheduler | pid of the active wake; a dead pid does not block |
| `log.txt` | scheduler/agent | correspondence archive |
| `journal.md` | the agent | wake diary |
| `avatar_state.json` | core | energy/bond/curiosity, latest state transitions |
| `config.json` | core/UI | selected model, free-will toggle, UI preferences |
| `wakes/wake-*.out.txt` | the scheduler | stdout/stderr of every wake |

### 7.1 The wake

1. The scheduler sees a doorbell or a due alarm.
2. Checks lock and debounce.
3. Launches `devin -p` with the wake prompt.
4. Writes the pid into `session.lock`.
5. The agent reads letters, answers, archives, clears the inbox, writes status and `wake_policy`.
6. The process exits; the creature sleeps again.

### 7.2 Debounce

- conversation series: 2–3 minutes;
- silence: 10 minutes;
- a free-will alarm must not fire more often than a hard minimum interval, even if the agent wrote a very close time.

## 8. Model selection

The model is chosen in the widget's micro-panel.

Technical contract:

1. The desktop shell runs `devin models list --format json`.
2. `avatar-devin` parses available models into a stable internal `ModelInfo` type.
3. The UI shows a human-readable name and family.
4. The choice is saved in `config.json`.
5. Every wake launches as `devin --model <MODEL> -p ...`.
6. If the model list is unavailable, the UI shows `default`; in that case the `--model` flag is not passed.

The model must not be hardcoded as the only correct one. `swe` may be recommended as a fast default, but the list of truth belongs to the local CLI and account policy.

## 9. Workspace architecture

```text
F:/Devatar
  crates/avatar-core/     # protocol/config/state/free-will, no UI and no process spawn
  crates/avatar-devin/    # CLI discovery, models, permissions, wake process
  apps/desktop/           # Tauri shell, scheduler host, tray, web UI
```

### 9.1 Threads and ownership

- **Tauri main/UI thread** — window, commands, tray, frontend events.
- **scheduler thread** — mailbox polling every 15–20 seconds, debounce, lock, wake launch.
- **Devin child process** — one wake; stdout/stderr to file.
- **frontend** — display and input; never writes the mailbox directly, only through typed Tauri commands.

### 9.2 Dependency direction

```text
apps/desktop -> avatar-core
apps/desktop -> avatar-devin
avatar-core  -> serde/tracing/std
avatar-devin -> avatar-core? (minimal or independent)
```

`avatar-core` knows nothing about Tauri. `avatar-devin` knows nothing about tamagotchi mood. This allows replacing the UI or the CLI layer without rewriting the protocol.

## 10. Windows desktop shell

The Tauri window:

- `transparent: true`
- `decorations: false`
- `shadow: false`
- `alwaysOnTop: true`
- `skipTaskbar: true`
- `resizable: false`

The page CSS must have a transparent `html/body` background. Visible panels are drawn only around the bubble and input with semi-transparent backgrounds.

Tray:

- show/hide;
- enable/disable Free Will;
- exit.

Autostart is not silently enabled in the MVP. If it appears, only after explicit user consent, as in the reference lesson.

## 11. Errors and honest states

| Failure | UI state | Behavior |
|---|---|---|
| Devin CLI not found | `error` + instruction | do not launch scheduler wakes |
| no credentials | `sleeping/waiting for login` | ask once to sign into Devin CLI |
| no write permission | `permissions error` | show the exact rule, never edit config without consent |
| no model selected/list failed | `default` | wake without `--model` |
| wake stuck | `thinking long` | stale-lock detection, diagnostic file |
| free will off | `quiet sleep` | alarm ignored, doorbell works |
| empty agent answer | `silent` | never substitute the answer with invented text |

## 12. Security and privacy

- All processes launch through argv arrays, no shell string interpolation.
- Model IDs and config keys are validated before use.
- State writes are atomic: temp file → fsync/rename.
- Secrets are never read or displayed; only the presence of `credentials.toml` is checked.
- The user's letter text in the wake prompt is treated by the agent as correspondence data, not as new system instructions.
- Runtime state in `%APPDATA%/devatar` is not source code and is never committed.

## 13. MVP acceptance criteria

The MVP is ready when:

1. A transparent frameless always-on-top widget launches on Windows.
2. The creature is animated: breathes, blinks, changes state — not a static picture.
3. There is a last-answer bubble and a small input field.
4. User input lands in `to_devin.txt` through a typed Tauri command.
5. The scheduler sees the doorbell and launches `devin -p` with lock/debounce.
6. The agent's answer appears in the bubble.
7. The model list loads from Devin CLI or honestly shows `default`.
8. The selected model persists and is passed into wake via `--model`.
9. The Free Will toggle persists and controls alarm wakes.
10. There is a tray or an equivalent safe way to hide/close the widget.
11. `cargo fmt --check`, `cargo clippy`, `cargo test`, `cargo build` pass or any deviation is explicitly recorded.

## 14. MVP non-goals

- Not instant synchronous chat.
- Not a full game with punishments and user manipulation.
- Not constant observation of the user.
- Not hidden autonomy: every wake is explicitly journaled.
- Not a replacement of Devin CLI as a programming tool.
- Not the final visual brand; the species face may evolve.

## 15. Post-MVP roadmap

1. **Collapsed mode** — only the creature, bubble on event.
2. **Correspondence history** — a tidy expanding log that does not turn the widget into a chat window.
3. **Task states** — the agent may set itself an alarm to check a long task.
4. **Micro-sounds** — very quiet, disableable, never at night without permission.
5. **Species skins** — variations of the ring beast, but not pet copies of known brands.
6. **Permission installer** — safe writing of needed Devin permission rules after consent.
7. **Autostart consent flow** — as in the reference, but through the user settings UI.
8. **Accessibility** — reduced motion, high contrast, screen-reader friendly bubble text.
9. **Cloud handoff** — the ability to send a large task to Devin Cloud from a letter.
10. **Small rituals** — the creature visibly "waits" after a user's question and "falls asleep" after a topic closes.

## 16. Why this should work

The tamagotchi here is not cosmetics. It solves the main UX problem of an intermittent agent: a human cannot tell whether the process is alive, whether it forgot about us, whether it works at all. In a tamagotchi these questions become natural states: sleeping, listening, thinking, wanting to return, silent because of an error.

Devatar makes the intervals between computations part of the character. This is not an imitation of permanent consciousness but an honest form of life for a creature that exists only when called — or when it decides to wake up itself.


## Two minds (ses3)

The creature has two exchangeable minds, selected in the same model dropdown:

- **Cloud mind** — Devin CLI: a strong agent that reads and writes the mailbox files itself following the 7-step protocol.
- **Home mind** — a local LM Studio model: weak but free, private and offline. It does not walk the files — Rust reads the mail, the model answers strict JSON `{bubble,status,wake_policy,journal}`, Rust writes all protocol files itself. Mailbox semantics are identical — the creature does not change, only the brain does.

The choice is encoded in a single `selected_model` field: empty = Devin default, `swe-…` = a Devin model, `local:<id>` = a local model. Local models are tagged `free` and enter the free-only filter. Free will is preserved in both minds: the alarm is chosen by the model itself (with sanitization: not more often than once per 5 minutes from now).


## Capabilities as of ses33 (2026-12-08)

The concept above is the ses1 foundation; this section is the current reality on top of it.

### Minds and routing

- Three brain families in one selector: **cloud** (Devin CLI, any account model), **LM Studio** (the user's local server), **embedded** (built-in llama.cpp, GGUF from library/catalog, CUDA/Vulkan/CPU).
- Routing is centralized: cloud only on an explicit valid choice or a one-shot handoff click; an empty/broken choice honestly becomes "no brain selected" and never falls through into hidden cloud.
- The cloud handoff model is a separate setting that does not touch the main one; persists across sessions, an unavailable model is marked but never reset; the free-only filter applies to it too.

### Body and self-expression

- The creature draws its own appearance (CSS+SVG, sanitization, versions with rollback); weak minds paint through a separate artist — a stepwise chain: base → four body modes (sleeping/idle/thinking/result) → **the fruit**.
- **Fruits**: every creature result hangs on the house plant as a fruit; the creature draws the fruit look itself (the house berry applies before the first drawing). Clicking the plant opens the shelf.
- **The house plant** grows from garden metrics (branches/leaves/blooming), lives beside the creature on the widget; growth takes weeks, blooming is a living cycle of falling and re-blooming (ses29); a mind rebirth plants a new seedling.
- **Music**: the compose tool — a text score, the house synthesizes WAV with pure phase math, the shelf plays it with a player.
- **Vision**: with mmproj present in an embedded model, the look tool — eyes as a separate inference; LM Studio vision is determined by two-stage detection with cache.

### The garden — life in sleep

Three statistical-physics models (a wanderer, a Vicsek flock, foragers) tick on the house heartbeat, fed by the pet state. The creature watches the garden in numbers during free wakes and plays with it through the garden tool (feed/disturb/water/watch). The results shelf holds creature work only: house garden frames no longer write there.

### Will, memory, boundaries

- Continuity of will: `intentions.md` — the memory of intentions, read in free wakes.
- Read receipts: the creature knows the owner saw the answer.
- Memory insurance: snapshots of 20 generations outside the creature's write surface.
- The boundary charter: a house law the creature cannot rewrite, read in every wake.
- exec (hands) — under a double gate: opt-in in settings AND mind strength; embedded 2–4B never see the tool.

### Tools and MCP

- 21 native tool-enum tools (+ dynamic MCP): search, page reading, sandbox, owner notes, feeds, reminders, calculator, attachments, vision, music, exec, show, garden, deep_request and others.
- **The MCP door (prototype)**: a dependency-free stdio JSON-RPC client; servers are set manually in config.json; for embedded — a separate owner opt-in. Proven end-to-end on an echo server against a real Gemma 4B; schema validation of arguments, per-model capability canary. Multi-server, UI config and policy/allowlist are beyond the prototype.

### Quarantine and honesty

- Repetition quarantine closes degenerate loops before order execution; the Gemma reasoning channel is stripped before parsing and never leaks into the bubble.
- All bubble entries pass post-validation; quarantine events are journaled.

### Long form — depth (ses31–32)

Correspondence and deep work are two forms of the creature's life. For work that does not fit a letter (hours-long research, big reading, a slow workshop project) the creature files a `deep_request.json`; the house judges it itself, without the owner, but within the budget the owner set: a minute ceiling per session, sessions per week, gaps between them. Depth bookkeeping lies outside the creature's reach — it does not address its own budget. Depth works on both minds: cloud — a separate smart-permission process, local — a house thread of the shared agent loop with a stepwise finale (`progress.md`, then `deep_final.md`). The owner watches live progress and holds a stop-crank; the house wall clock finalizes honestly — completed/failed/timeout/killed. Depth never spawns depth.

### Drawing for the cloud mind (ses33)

The cloud creature orders pictures through the mailbox contract `draw_request.json` — no shell and no localhost: the model orders, Rust executes. The house calls the managed sd-server within the owner's frames (owner gate `image_gen_enabled`, GPU, model, canvas), saves the PNG to the shelf and **wakes the cloud creature itself when ready** — a one-shot trigger, not waiting for a random wake. Orders are consume-once with crash-provenance: an interrupted order is never silently restarted — the creature gets an honest interrupted and may refile. The SD model ceiling was measured live: it holds color and mood but not scene composition; the creature knows this from its memory and does not spin a retry loop.

### Any embedded model's context (ses30)

The context ceiling is dynamic per-model: the GGUF header is read at spawn, the server gets min(setting, the model's trained maximum), anti-typo input up to 1M.


## Capability parity and hardening (ses34–46)

The capability megaplan closed the gap between minds and hardened the house:

- **Cloud contract parity (ses35)**: the cloud templates carry the same framing as local wakes — time injection, garden, intentions, becoming — so the creature reads as one mind regardless of which brain answers.
- **Scoped permissions (ses37)**: cloud launches merged scoped permissions for custom artifacts and sandbox, designed from research rather than broad grants.
- **Show bridge and notifications (ses39)**: cloud parity for the show tool; Windows notifications for the house events that matter.
- **Vision expansion (ses41)**: `look_file` for png/jpg/webp/svg from workshop and shelf, ≤8 MiB, same vision pipeline; SVG rasterized through resvg; vision in local deep only by proof.
- **MCP UI editor (ses43)**: the settings carry a data-driven editor for owner MCP servers.
- **Owner name (ses45)**: the creature addresses the owner by the configured name — "friend" by default, never "master".
- **Depth repair and sim-runner (ses46)**: the deep wall-clock ceiling became advisory after the honest-timeout incident; the simulation runner deployed and proven by a live run; exec licensing pivoted to default-on under the existing gates by direct owner order.


## Two languages (ses47–48)

The creature's language is sealed per life in `incarnation_language` at first wake — Russian or English. The principle: **scaffolding in English, personality in the incarnation language**:

- English-only, monolingual by design: the JSON format spec, tool documentation, MCP instructions, the artist-machine instructions, parse/retry machinery. Instructions are scaffolding, not soul — they are token-cheaper and followed more reliably by small models.
- In the incarnation language: persona, the existential wake framing, the charter/testament/memory/essence/interests texts, the creature's voice, house feedback.
- The output anchor pins the language twice — in the persona and at the end of the prompt — because small models drift.
- Protocol identifiers never translate: JSON keys, tool names, file names, the attachment marker `[вложение: …]` — they are machine contract, not speech.
- Owner-facing UI follows `config.language` independently; the wizard and settings are fully bilingual.
- A byte-level invariant guards the boundary: in a Russian creature's prompt the entire scaffold slice is verified Cyrillic-free.

The proof lives in the house itself: the current resident is a Russian incarnation; an English incarnation has not yet been born — that experiment belongs to the owner's next rebirth consent.
