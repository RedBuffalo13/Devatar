# SPEC — Devatar appearance: the contract for artist agents

This document is everything an agent needs to create or change the Devatar
creature's appearance. Read it fully before your first work.

*English edition of [SPEC.md](SPEC.md); the Russian original is authoritative
where they diverge.*

## Where to write

```
%APPDATA%/devatar/appearance/current/
  skin.json              — manifest (required)
  creature.css           — appearance and animations (required if no svg)
  creature.svg           — vector body (optional)
  creature-sleeping.svg  — body variants per mode (optional,
  creature-idle.svg        one per artist pass)
  creature-thinking.svg
  creature-result.svg
  fruit.svg              — the fruit for the house plant (optional)
```

Write files whole and atomically: first to a temp name, then rename over.
The widget picks up changes itself, without a restart — usually within seconds.
Never touch the `versions/` folder — it is managed by the widget.

## skin.json

```json
{
  "author": "<artist agent name>",
  "created_unix": 1796294518,
  "title": "<appearance title, one line>",
  "mood_coverage": ["sleeping", "thinking"]
}
```

## The DOM skeleton you style

```html
<main id="widget">
  <section class="creature-stage">
    <div class="aura"></div>
    <div id="creature" class="creature devatar-creature">
      <div id="ring" class="ring"></div>
      <div class="void"></div>
      <div class="eye eye-left"><span></span></div>
      <div class="eye eye-right"><span></span></div>
    </div>
  </section>
  ...
</main>
```

The main body class is `.creature`. The `.devatar-creature` class exists only
as a compatibility alias for old appearances; write new styles through
`.creature` and the real nodes `.aura`, `.ring`, `.void`, `.eye-left`,
`.eye-right`.

The widget window is roughly 240×300 px, the background transparent: anything
without an explicit background shows the owner's desktop. Never set a
background on body/main — it kills the transparency.

## Moods — the main nerve of appearance

A `mood-<name>` class hangs on `<body>`. The creature lives through them —
the appearance must respond. All nine:

| class | meaning | what the viewer feels |
|---|---|---|
| mood-sleeping | dozing, nothing happening | slow breathing, dimness |
| mood-listening | the owner is near, writing | light attention |
| mood-waking | a wake has begun | a shake, gathering itself |
| mood-thinking | the mind is working on the answer | concentration, rotation, pulse |
| mood-writing | the answer is almost ready | anticipation |
| mood-curious | the free-will alarm is calling | excitement, quick motion |
| mood-attention | the owner has been away long | calling, longing, beaconing |
| mood-error | something broke | red/alarmed accent |
| mood-muted | free will is off | static, awake sleepiness |

Write styles as `.mood-thinking .ring { ... }` etc. The widget's base styles
already exist — your css loads AFTER them; at equal specificity you win.
You may override everything: ring geometry (it is a border-radius shape),
eyes, aura, keyframe animations (define your own @keyframes with unique
names). The single hard limit: `.creature-stage` is only 194×186 px. Never
set `width`/`height` on `.creature` or `.devatar-creature` and never use
`vw`/`vh` — a creature wider than the stage stretches and breaks the whole
widget.

## creature.svg (optional)

If the file exists, its content replaces the internals of `#creature` whole
(ring/void/eyes disappear, your svg takes their place). If the new svg is
gone, delete the old `creature.svg`: then the widget returns to the DOM
skeleton ring/void/eyes rather than to a past vector body. Requirements:
a root `<svg>`, no `<script>`, no external references (http/https are
forbidden everywhere — css and svg containing them are rejected whole).
Mood styling — through css classes inside the svg and the same `mood-*`
rules in creature.css; address the svg's own classes directly (e.g. `.wing`,
`.glow`), without an invented outer wrapper.

## Hard bans (verified)

- No JavaScript — files with `javascript:` or `<script` are rejected whole.
- No external resources: `url(http…)`, `@import` — the whole file fails.
- No more than 2 MB per file.
- Never override `.input-row`, `.micro-panel`, `.bubble-wrap` — they are not yours.

## Battle-tested advice

- Start with a repaint: one hue-rotate/filter + aura colors — already a new beast.
- Transparency is your friend: the creature floats above the desktop; hard
  rectangle edges look alien.
- Breathing beats jerking: 3–5 seconds per cycle for sleeping, faster for curious.
- Check contrast: the appearance must be visible on a white window and on a
  black one — the owner does not know what is behind their wallpaper.
- Error is not scary: the previous version is kept, the owner rolls back with
  one button. Create boldly.

## Display modes — the second nerve of appearance

On top of the nine moods, a `mode-<name>` class hangs on `<body>` — the
creature's animation state, four in total:

| class | meaning |
|---|---|
| mode-sleeping | the creature sleeps |
| mode-idle | awake and waiting |
| mode-thinking | thinking (a wake in flight) |
| mode-result | a result is ready — the creature presents it in the bubble |

Style them the same way as moods: `.mode-thinking .ring { ... }`.

### Per-mode body variants — the stepwise contract

Next to `creature.svg` there may be body variants for specific modes:

```
creature-sleeping.svg
creature-idle.svg
creature-thinking.svg
creature-result.svg
```

If a variant exists, the widget shows it instead of the base while that mode
is active. If not — it quietly uses the base body. The hard stepwise rule:
**one artist pass draws at most one variant** — a small model's context does
not fit four SVGs at once. The house itself names which mode to draw next
(the first missing one), in the `SVG-SLEEPING`, `SVG-IDLE`, `SVG-THINKING`
or `SVG-RESULT` section — containing only that mode's body, no CSS and no
other modes.

## fruit.svg — the plant's fruit, the chain's final step

Next to the body lies `fruit.svg` — the mark of the creature's results. Every
artifact from the shelf hangs on the house plant as a fruit, and this file
defines the look of all fruits; without it the house hangs its own berry.
Rules:

- The root `<svg>` strictly with `viewBox="0 0 20 20"` — the house extracts
  the inner content and scales by this frame; any other frame distorts the drawing.
- 3–5 simple colorful shapes, large on the whole canvas: the fruit shrinks
  to ~7 px on the branch; small details and thin lines will not survive.
- No background (transparent), no eyes, no `<script>` or external references —
  the same bans as the body; a drawing containing them is rejected together
  with the whole publication.
- In the artist chain the fruit is drawn LAST — when the base and all four
  mode variants are ready; in its pass this is the `FRUIT` section, no CSS
  and no body.

## Eyes that follow the owner

The kernel skeleton's pupils already follow the mouse cursor. In an SVG body
this magic is opt-in: give the eye groups the identifiers `id="eye-left"` and
`id="eye-right"` — the widget will shift these groups after the cursor through
transform. Rules:

- The widget shifts the group through a `<g class="eye-track-wrap">` wrapper,
  so the eyes' own transform animations (blinking scaleY and similar) do NOT
  conflict with tracking — transforms composite themselves.
- Tracking is global: the gaze follows the cursor even when it is over other
  windows — draw the eyes as if the creature always watches the owner.
- The shift range is small (up to ~4.5px) — draw the eye socket with margin
  so the pupil never leaves the edge at an extreme gaze.
- Without the ids the eyes are simply static — not an error.
