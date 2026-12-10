const invoke = window.__TAURI__?.core?.invoke;
if (window.I18N) window.I18N.init();
const t = (ru) => (window.I18N ? window.I18N.t(ru) : ru);

const ring = document.getElementById('ring');
const creature = document.getElementById('creature');
const bubbleText = document.getElementById('bubbleText');
const statusText = document.getElementById('statusText');
const wakeBadge = document.getElementById('wakeBadge');
const messageForm = document.getElementById('messageForm');
const messageInput = document.getElementById('messageInput');
const modelSelect = document.getElementById('modelSelect');
const settingsButton = document.getElementById('settingsButton');
const creatureEl = document.getElementById('creature');
const kernelCreatureHtml = creatureEl ? creatureEl.innerHTML : '';
let lastAppearanceSource = '';
let lastAppliedSvg = null;
let snapshotDisplayMode = 'idle';
const hideButton = document.getElementById('hideButton');
const errorBar = document.getElementById('errorBar');
const attachButton = document.getElementById('attachButton');
const pasteButton = document.getElementById('pasteButton');
const copyBubble = document.getElementById('copyBubble');
const fileInput = document.getElementById('fileInput');
const attachChip = document.getElementById('attachChip');
const attachName = document.getElementById('attachName');
const attachRemove = document.getElementById('attachRemove');
const artifactRow = document.getElementById('artifactRow');
const artifactButton = document.getElementById('artifactButton');
const handoffRow = document.getElementById('handoffRow');
const handoffGo = document.getElementById('handoffGo');
const handoffDismiss = document.getElementById('handoffDismiss');
const plantEl = document.getElementById('plant');
let lastPlantSvg = '';

let modelTouched = false;
let modelsLoading = false;
let lastSelectedModel = '';
let allModels = [];
let pendingAttachment = null;
let lastArtifactName;
let artifactCount = 0;

for (let index = 0; index < 28; index += 1) {
  const drop = document.createElement('span');
  const angle = (index / 28) * 360;
  const scale = 0.82 + ((index * 37) % 9) / 28;
  drop.style.setProperty('--angle', `${angle}deg`);
  drop.style.setProperty('--scale', scale.toFixed(2));
  drop.style.setProperty('--delay', `${((index % 9) * 0.17).toFixed(2)}s`);
  ring.appendChild(drop);
}

function showError(message) {
  if (!message) {
    errorBar.hidden = true;
    return;
  }
  errorBar.textContent = message;
  errorBar.hidden = false;
}

function fallbackText(snapshot) {
  // Embedded/LM Studio brains never depend on the cloud CLI — greeting them
  // with a Devin CLI error would be a lie about why the pet is quiet.
  if (snapshot.localBrain) return t('Я здесь. Напиши — я проснусь и отвечу.');
  if (snapshot.cliError) return t('Devin CLI пока не найден. Установи его и войди — я подожду здесь.');
  if (!snapshot.cliReady) return t('Devin CLI найден, но вход ещё не подтверждён.');
  return t('Я здесь. Напиши — я проснусь и отвечу.');
}

function updateSnapshot(snapshot) {
  const mood = snapshot.mood || 'sleeping';
  const mode = snapshot.displayMode || 'idle';
  snapshotDisplayMode = mode;
  const collapsed = document.body.classList.contains('chrome-collapsed') ? ' chrome-collapsed' : '';
  document.body.className = `mood-${mood} mode-${mode}${collapsed}`;
  statusText.textContent = snapshot.status || t('сплю');
  wakeBadge.textContent = snapshot.wakeRunning
    ? (snapshot.wakePhase ? (window.I18N ? window.I18N.tp('бужусь · {v0}', {v0: (snapshot.wakePhase)}) : `бужусь · ${snapshot.wakePhase}`) : t('бужусь'))
    : (snapshot.freeWillEnabled ? t('воля') : t('тихо'));

  const body = snapshot.bubble?.body?.trim();
  bubbleText.textContent = body || fallbackText(snapshot);
  noteBubbleActivity(snapshot, Boolean(body));
  const artifacts = snapshot.artifacts || [];
  if (artifactRow) {
    artifactRow.hidden = artifacts.length === 0;
    if (artifactButton) {
      artifactButton.textContent = artifacts.length > 1 ? (window.I18N ? window.I18N.tp('результат · {v0}', {v0: (artifacts.length)}) : `результат · ${artifacts.length}`) : t('результат');
    }
  }
  // Results never open themselves: the fruits hanging on the house plant
  // are the notification, and the artifact viewer unfolds only when the
  // user clicks the plant (or the results button). Tracking the newest
  // name stays — it is how the result mode knows there is something new.
  const newestArtifact = artifacts.length ? artifacts[0].name : null;
  if (newestArtifact !== lastArtifactName) {
    lastArtifactName = newestArtifact;
  }
  artifactCount = artifacts.length;
  if (plantEl) {
    plantEl.classList.toggle('has-fruits', artifactCount > 0);
    plantEl.title = artifactCount > 0 ? t('Плоды — результаты существа. Нажми, чтобы открыть.') : '';
  }
  applyAppearance(snapshot.appearance);

  lastSelectedModel = snapshot.selectedModel || '';
  if (!modelTouched) {
    modelSelect.value = lastSelectedModel;
  }

  // Fired reminders unfold the chrome and stay pinned as a badge until the
  // owner clicks «ок» — dismissing writes active_reminder.txt away, so the
  // badge never resurfaces for the same reminder.
  if (snapshot.activeReminder) {
    expandChrome('reminder');
    let badge = document.getElementById('reminderBadge');
    if (!badge) {
      badge = document.createElement('div');
      badge.id = 'reminderBadge';
      badge.className = 'reminder-badge';
      const text = document.createElement('span');
      text.className = 'reminder-text';
      const ok = document.createElement('button');
      ok.type = 'button';
      ok.className = 'reminder-ok';
      ok.textContent = t('ок');
      ok.addEventListener('click', () => {
        if (invoke) invoke('dismiss_reminder').catch(() => {});
        badge.remove();
      });
      badge.appendChild(text);
      badge.appendChild(ok);
      if (bubbleWrap && bubbleWrap.parentNode) {
        bubbleWrap.parentNode.insertBefore(badge, bubbleWrap.nextSibling);
      } else {
        document.body.appendChild(badge);
      }
    }
    badge.querySelector('.reminder-text').textContent = `⏰ ${snapshot.activeReminder}`;
  } else {
    const badge = document.getElementById('reminderBadge');
    if (badge) badge.remove();
  }

  // The deep form surfaces its whole lifecycle in one row: a pending request
  // waits for its budget window (the owner may cancel it), a running session
  // shows its elapsed time against the cap and the stop-crank. Both unfold
  // the chrome — depth is a house event, not background noise.
  const deepRow = document.getElementById('deepRow');
  if (deepRow && snapshot.deep) {
    const deep = snapshot.deep;
    const active = deep.activeSummary != null;
    const pending = !active && deep.pendingSummary != null;
    deepRow.hidden = !(active || pending);
    if (active || pending) {
      expandChrome('deep');
      const deepText = document.getElementById('deepText');
      const deepStop = document.getElementById('deepStop');
      const deepWatch = document.getElementById('deepWatch');
      const deepCancel = document.getElementById('deepCancel');
      if (active) {
        const elapsed = Math.floor((deep.activeElapsedSecs || 0) / 60);
        const cap = Math.floor((deep.activeCapSecs || 0) / 60);
        deepText.textContent = (window.I18N ? window.I18N.tp('в глубине {v0}/{v1} мин: {v2}', {v0: (elapsed), v1: (cap), v2: (deep.activeSummary)}) : `в глубине ${elapsed}/${cap} мин: ${deep.activeSummary}`);
        deepText.title = deep.activeSummary;
        deepStop.hidden = false;
        if (deepWatch) deepWatch.hidden = false;
        deepCancel.hidden = true;
      } else {
        const ageHours = Math.floor((deep.pendingAgeSecs || 0) / 3600);
        const ageSuffix = window.I18N ? window.I18N.t('ч') : 'ч';
        const ageFrag = ageHours > 0 ? ' ' + ageHours + ageSuffix : '';
        deepText.textContent = window.I18N
          ? window.I18N.tp('глубина ждёт окна{age}: {summary}', { age: ageFrag, summary: deep.pendingSummary })
          : `глубина ждёт окна${ageFrag}: ${deep.pendingSummary}`;
        deepText.title = deep.pendingSummary;
        deepStop.hidden = true;
        if (deepWatch) deepWatch.hidden = true;
        deepCancel.hidden = false;
      }
    }
  } else if (deepRow) {
    deepRow.hidden = true;
  }

  // The cloud handoff is the creature asking the owner a question — it
  // unfolds the chrome exactly like a reminder does, and waits for a click.
  // Nothing hands itself off: only the button does, once.
  if (handoffRow) {
    const offered = Boolean(snapshot.cloudHandoff);
    handoffRow.hidden = !offered;
    if (offered) expandChrome('handoff');
  }

  if (snapshot.cliError) {
    showError(snapshot.cliError);
  } else {
    showError('');
  }
}

if (handoffGo) {
  handoffGo.addEventListener('click', async () => {
    if (!invoke) return;
    handoffGo.disabled = true;
    try {
      await invoke('handoff_to_cloud');
      handoffRow.hidden = true;
    } catch (error) {
      showError(String(error));
    } finally {
      handoffGo.disabled = false;
    }
  });
}
if (handoffDismiss) {
  handoffDismiss.addEventListener('click', async () => {
    if (!invoke) return;
    try {
      await invoke('dismiss_cloud_handoff');
      handoffRow.hidden = true;
    } catch (error) {
      showError(String(error));
    }
  });
}

const deepWatchBtn = document.getElementById('deepWatch');
if (deepWatchBtn) {
  deepWatchBtn.addEventListener('click', async () => {
    try {
      await invoke('open_deep_progress_window');
    } catch (error) {
      showError(error?.toString?.() || t('не удалось открыть прогресс глубины'));
    }
  });
}

const deepStopBtn = document.getElementById('deepStop');
const deepCancelBtn = document.getElementById('deepCancel');
if (deepStopBtn) {
  deepStopBtn.addEventListener('click', async () => {
    if (!invoke) return;
    deepStopBtn.disabled = true;
    try {
      await invoke('interrupt_deep_session');
    } catch (error) {
      showError(String(error));
    } finally {
      deepStopBtn.disabled = false;
    }
  });
}
if (deepCancelBtn) {
  deepCancelBtn.addEventListener('click', async () => {
    if (!invoke) return;
    deepCancelBtn.disabled = true;
    try {
      await invoke('cancel_deep_request');
    } catch (error) {
      showError(String(error));
    } finally {
      deepCancelBtn.disabled = false;
    }
  });
}

async function refreshSnapshot() {
  // A hidden window renders nothing — polling the snapshot for it is pure
  // IPC waste. The visibilitychange listener below catches up instantly
  // when the widget reappears, so nothing stale is ever shown.
  if (!invoke || document.hidden) return;
  try {
    const snapshot = await invoke('get_snapshot');
    updateSnapshot(snapshot);
  } catch (error) {
    showError(String(error));
  }
}

function buildOption(model) {
  const option = document.createElement('option');
  option.value = model.id;
  if (model.cost_summary) option.title = model.cost_summary;
  const cost = model.cost_label ? ` · ${model.cost_label}` : '';
  option.textContent = `${model.label} — ${model.family}${cost}`;
  return option;
}

function renderModelOptions() {
  const current = modelSelect.value;
  const freeOnly = window.localStorage.getItem('devatar.freeOnly') === '1';
  const models = freeOnly ? allModels.filter((model) => model.is_free) : allModels;
  modelSelect.innerHTML = '<option value="">default</option>';
  const grouped = [t('Встроенные'), 'LM Studio'];
  for (const model of models.filter((entry) => !grouped.includes(entry.family))) {
    modelSelect.appendChild(buildOption(model));
  }
  const groupLabels = { 'Встроенные': t('Встроенные — свой сервер'), 'LM Studio': t('LM Studio — локально') };
  for (const family of grouped) {
    const members = models.filter((model) => model.family === family);
    if (members.length === 0) continue;
    const group = document.createElement('optgroup');
    group.label = groupLabels[family];
    for (const model of members) {
      group.appendChild(buildOption(model));
    }
    modelSelect.appendChild(group);
  }
  modelSelect.value = modelTouched ? current : lastSelectedModel;
}

async function loadModels(refresh = false) {
  if (!invoke || modelsLoading) return;
  modelsLoading = true;
  lastModelLoad = Date.now();
  try {
    allModels = await invoke('list_models', { refresh });
    renderModelOptions();
  } catch (error) {
    modelSelect.title = String(error);
  } finally {
    modelsLoading = false;
  }
}

function setPendingAttachment(file) {
  if (!file) {
    pendingAttachment = null;
    attachChip.hidden = true;
    return;
  }
  if (file.size > 8 * 1024 * 1024) {
    showError(t('Файл больше 8 МиБ — такой не пронести.'));
    fileInput.value = '';
    return;
  }
  const reader = new FileReader();
  reader.onload = () => {
    const dataUrl = String(reader.result || '');
    pendingAttachment = {
      name: file.name,
      dataBase64: dataUrl.slice(dataUrl.indexOf(',') + 1),
    };
    attachName.textContent = file.name;
    attachName.title = file.name;
    attachChip.hidden = false;
  };
  reader.readAsDataURL(file);
}

attachButton.addEventListener('click', () => fileInput.click());
// Clipboard access is strictly opt-in: the widget never reads the clipboard
// in the background — only this click does, once. Short text lands in the
// input at the caret; long text becomes a clipboard.txt attachment so the
// 4000-char input cap cannot silently amputate it.
if (pasteButton) {
  pasteButton.addEventListener('click', async () => {
    if (!navigator.clipboard || !navigator.clipboard.readText) {
      showError(t('Буфер обмена недоступен в этом окне.'));
      return;
    }
    let text;
    try {
      text = await navigator.clipboard.readText();
    } catch (error) {
      showError((window.I18N ? window.I18N.tp('Не удалось прочитать буфер обмена: {v0}', {v0: (error)}) : `Не удалось прочитать буфер обмена: ${error}`));
      return;
    }
    if (!text) {
      showError(t('В буфере обмена нет текста.'));
      return;
    }
    const fitsInput = text.length <= 400 && messageInput.value.length + text.length <= 4000;
    if (fitsInput) {
      const start = messageInput.selectionStart ?? messageInput.value.length;
      const end = messageInput.selectionEnd ?? start;
      messageInput.value = messageInput.value.slice(0, start) + text + messageInput.value.slice(end);
      messageInput.focus();
      messageInput.selectionStart = messageInput.selectionEnd = start + text.length;
    } else {
      setPendingAttachment(new File([text], 'clipboard.txt', { type: 'text/plain' }));
    }
  });
}
// The read receipt: any deliberate interaction after a fresh bubble is the
// honest proxy for "the owner saw it" — a transparent widget cannot measure
// eyes, but it can measure hands. One call, idempotent server-side.
function markBubbleSeen() {
  if (invoke) invoke('mark_bubble_seen').catch(() => {});
}

if (copyBubble) {
  copyBubble.addEventListener('click', async () => {
    markBubbleSeen();
    const text = bubbleText.textContent || '';
    if (!text.trim() || !navigator.clipboard) return;
    try {
      await navigator.clipboard.writeText(text);
      copyBubble.classList.add('copied');
      window.setTimeout(() => copyBubble.classList.remove('copied'), 1200);
    } catch (error) {
      showError((window.I18N ? window.I18N.tp('Не удалось скопировать: {v0}', {v0: (error)}) : `Не удалось скопировать: ${error}`));
    }
  });
}
fileInput.addEventListener('change', () => {
  setPendingAttachment(fileInput.files && fileInput.files[0]);
});
attachRemove.addEventListener('click', () => {
  fileInput.value = '';
  setPendingAttachment(null);
});
if (artifactButton) {
  artifactButton.addEventListener('click', async () => {
    if (!invoke) return;
    markBubbleSeen();
    try {
      await invoke('open_artifact_window');
    } catch (error) {
      showError(String(error));
    }
  });
}

messageForm.addEventListener('submit', async (event) => {
  event.preventDefault();
  const message = messageInput.value.trim();
  if (!invoke || (!message && !pendingAttachment)) return;
  try {
    markBubbleSeen();
    await invoke('send_message', { message, attachment: pendingAttachment });
    messageInput.value = '';
    // The request is handed over — the user is done typing, so the blinking
    // cursor must not pin the chrome open while the creature works. Focus
    // leaves with the send; the 10s collapse clock starts now.
    messageInput.blur();
    fileInput.value = '';
    setPendingAttachment(null);
    creature.classList.remove('react');
    void creature.offsetWidth;
    creature.classList.add('react');
    await refreshSnapshot();
  } catch (error) {
    showError(String(error));
  }
});

modelSelect.addEventListener('change', async () => {
  if (!invoke) return;
  modelTouched = true;
  try {
    await invoke('set_model', { model: modelSelect.value || null });
  } catch (error) {
    showError(String(error));
  } finally {
    window.setTimeout(() => { modelTouched = false; }, 800);
  }
});

// Reload whenever the owner reaches for the list, throttled: models added
// through the settings window (a library scan, a picked file) must appear here
// without an app restart — the dropdown used to load once at startup and never
// learn. refresh:false keeps it cheap: the backend cache does the work only
// when something actually changed. The reload lands before the popup opens.
let lastModelLoad = 0;
modelSelect.addEventListener('pointerdown', () => {
  if (Date.now() - lastModelLoad > 5000) {
    lastModelLoad = Date.now();
    loadModels(false);
  }
});

function applyAppearance(appearance) {
  if (!appearance) return;
  if (appearance.source === lastAppearanceSource
      && appearance.source === 'kernel') return;
  lastAppearanceSource = appearance.source;
  let styleEl = document.getElementById('skinCss');
  if (appearance.css) {
    if (!styleEl) {
      styleEl = document.createElement('style');
      styleEl.id = 'skinCss';
      document.head.appendChild(styleEl);
    }
    if (styleEl.textContent !== appearance.css) styleEl.textContent = appearance.css;
  } else if (styleEl) {
    styleEl.remove();
  }
  if (!creatureEl) return;
  // Per-mode bodies win over the base one; modes without a variant fall
  // back to the base svg, and without any svg the kernel skeleton returns.
  const mode = snapshotDisplayMode || 'idle';
  const variant = appearance.modeSvgs && appearance.modeSvgs[mode];
  const body = variant || appearance.svg;
  if (body) {
    if (lastAppliedSvg !== body) {
      creatureEl.innerHTML = body;
      creatureEl.classList.add('svg-body');
      lastAppliedSvg = body;
    }
  } else if (lastAppliedSvg !== null) {
    creatureEl.innerHTML = kernelCreatureHtml;
    creatureEl.classList.remove('svg-body');
    lastAppliedSvg = null;
  }
}

async function refreshPlant() {
  if (!invoke || !plantEl) return;
  try {
    const svg = await invoke('read_plant_svg');
    if (svg && svg !== lastPlantSvg) {
      plantEl.innerHTML = svg;
      lastPlantSvg = svg;
    }
  } catch (_) {
    // The plant file appears on the first garden tick; before that the
    // creature simply stands alone.
  }
}
refreshPlant();
window.setInterval(refreshPlant, 30000);

if (settingsButton) {
  settingsButton.addEventListener('click', async () => {
    if (!invoke) return;
    try {
      await invoke('open_settings_window');
    } catch (error) {
      showError(String(error));
    }
  });
}

hideButton.addEventListener('click', async () => {
  if (!invoke) return;
  try {
    await invoke('hide_window');
  } catch (error) {
    showError(String(error));
  }
});

window.setInterval(() => {
  const duration = 2.8 + Math.random() * 4.4;
  document.body.style.setProperty('--blink-duration', `${duration.toFixed(2)}s`);
}, 2600);

// Collapsing chrome: the chrome folds away after 10s without user activity
// (presses, keys, scrolls inside the window). Any activity re-arms the
// clock; a fresh reply unfolds the chrome and starts the clock again.
// Focus does not hold the chrome open — Windows silently restores input
// focus on window reactivation, which would pin it forever.
const bubbleWrap = document.querySelector('.bubble-wrap');
let lastBubbleBody = '';
let collapseTimer = null;

function uiDebug(line) {
  if (invoke) invoke('ui_debug_log', { line }).catch(() => {});
}

function expandChrome(cause) {
  uiDebug(`expand: ${cause || 'unknown'} active=${document.activeElement?.id || document.activeElement?.tagName}`);
  document.body.classList.remove('chrome-collapsed');
  if (bubbleWrap) bubbleWrap.classList.remove('collapsed');
  if (collapseTimer) {
    window.clearTimeout(collapseTimer);
    collapseTimer = null;
  }
}

function collapseChrome() {
  uiDebug('collapse fires');
  document.body.classList.add('chrome-collapsed');
  if (bubbleWrap) bubbleWrap.classList.add('collapsed');
}

function armCollapseTimer() {
  if (collapseTimer) window.clearTimeout(collapseTimer);
  collapseTimer = window.setTimeout(collapseChrome, 10000);
}

// Every press, keystroke and scroll inside the window is activity: while the
// user keeps touching the widget the chrome stays up; the clock only elapses
// when they have genuinely stepped away.
function noteActivity() {
  if (!document.body.classList.contains('chrome-collapsed')) armCollapseTimer();
}
for (const type of ['mousedown', 'keydown', 'wheel']) {
  document.addEventListener(type, noteActivity, true);
}

function noteBubbleActivity(snapshot, hasBody) {
  // A fresh reply unfolds the chrome so the answer is visible without a
  // click, then the collapse clock runs again — folded back in 10s unless
  // the user keeps interacting.
  const body = snapshot.bubble?.body?.trim() || '';
  if (hasBody && body !== lastBubbleBody) {
    lastBubbleBody = body;
    // A fresh reply reads from its first line — the scroll position of the
    // previous one must not carry over.
    bubbleText.scrollTop = 0;
    expandChrome('fresh-reply');
    armCollapseTimer();
  }
}

messageInput.addEventListener('focus', () => expandChrome('input-focus'));

// Windows refocus trap: when the widget window regains focus, the OS restores
// focus to the LAST focused element — so any click on the creature (even a
// drag) silently refocuses the input and the chrome can never collapse while
// the user keeps touching the widget. Cut the loop: a press anywhere outside
// the input explicitly blurs it; the input is then focused only by a direct
// click on itself or by the orb click — exactly the "cursor is blinking"
// semantics the collapse is meant to follow.
document.addEventListener('mousedown', (event) => {
  if (event.target === messageInput) return;
  if (document.activeElement === messageInput) messageInput.blur();
}, true);

if (bubbleWrap) {
  bubbleWrap.addEventListener('click', (event) => {
    if (!bubbleWrap.classList.contains('collapsed')) return;
    if (event.target.closest('button')) return;
    expandChrome('orb-click');
    messageInput.focus();
    armCollapseTimer();
  });
}
armCollapseTimer();

refreshSnapshot();
loadModels(false);
window.setInterval(refreshSnapshot, 2000);
document.addEventListener('visibilitychange', () => {
  if (!document.hidden) refreshSnapshot();
});

// Eyes follow the cursor EVERYWHERE — even when the widget is unfocused and
// the cursor hovers other windows. mousemove inside the window cannot do
// that, so the cursor position is polled from the OS (Rust cursor_position
// command) and converted into window client coordinates. Kernel pupils are
// .eye span elements; SVG skins opt in via id="eye-left" / id="eye-right".
(function eyeTracking() {
  const PUPIL_RANGE = 3.2;
  const SVG_EYE_RANGE = 4.5;
  const tauriWin = window.__TAURI__?.window?.getCurrentWindow?.();
  if (!invoke || !tauriWin) return;

  function shiftToward(el, cx, cy, cursorX, cursorY, range) {
    const dx = cursorX - cx;
    const dy = cursorY - cy;
    const dist = Math.hypot(dx, dy);
    if (dist < 1) return;
    // Saturation at ~90px: far away the gaze locks onto the direction at
    // full deviation — the creature keeps watching across the whole screen.
    const pull = Math.min(range, range * (dist / 90));
    el.style.transform = `translate(${(dx / dist) * pull}px, ${(dy / dist) * pull}px)`;
  }

  // SVG eye groups are translated through a wrapper <g>, never directly:
  // a skin may animate transform on the eye itself (the devil blinks by
  // scaleY on the group) and CSS animations beat inline styles. The wrapper
  // composes instead of fighting — tracking survives any skin animation.
  function wrapEye(group) {
    const parent = group.parentElement;
    if (parent && parent.classList.contains('eye-track-wrap')) return parent;
    const wrap = document.createElementNS('http://www.w3.org/2000/svg', 'g');
    wrap.setAttribute('class', 'eye-track-wrap');
    group.parentNode.insertBefore(wrap, group);
    wrap.appendChild(group);
    return wrap;
  }

  function track(cursorX, cursorY) {
    document.querySelectorAll('.eye').forEach((eye) => {
      const pupil = eye.querySelector('span');
      if (!pupil) return;
      const rect = eye.getBoundingClientRect();
      shiftToward(pupil, rect.left + rect.width / 2, rect.top + rect.height / 2,
        cursorX, cursorY, PUPIL_RANGE);
    });
    ['eye-left', 'eye-right'].forEach((id) => {
      const group = document.getElementById(id);
      if (!group || group.closest('.eye')) return;
      const rect = group.getBoundingClientRect();
      if (rect.width === 0) return;
      const wrap = wrapEye(group);
      shiftToward(wrap, rect.left + rect.width / 2, rect.top + rect.height / 2,
        cursorX, cursorY, SVG_EYE_RANGE);
    });
  }

  // Window geometry changes only on move/resize — polling outerPosition and
  // scaleFactor every 90 ms was 22 of the 33 IPC calls per second the idle
  // widget burned. They are cached here, re-primed by window events, with a
  // slow 5 s safety re-prime in case an event is ever lost.
  let winPos = null;
  async function primeWinPos() {
    try {
      const [outer, scale] = await Promise.all([
        tauriWin.outerPosition(),
        tauriWin.scaleFactor(),
      ]);
      winPos = { x: outer.x, y: outer.y, scale };
    } catch (_) { /* geometry re-primes on the next beat */ }
  }
  primeWinPos();
  if (tauriWin.onMoved) tauriWin.onMoved(() => { primeWinPos(); }).catch(() => {});
  if (tauriWin.onResized) tauriWin.onResized(() => { primeWinPos(); }).catch(() => {});
  window.setInterval(primeWinPos, 5000);

  let lastX = null;
  let lastY = null;
  let busy = false;
  async function poll() {
    // Hidden windows have no cursor to follow — and layout reads in track()
    // are pure waste when nothing is visible.
    if (busy || document.hidden) return;
    busy = true;
    try {
      const pos = await invoke('cursor_position');
      if (!winPos) {
        await primeWinPos();
        if (!winPos) return;
      }
      const x = (pos[0] - winPos.x) / winPos.scale;
      const y = (pos[1] - winPos.y) / winPos.scale;
      // A still cursor means still pupils — skip the layout reads entirely
      // instead of recomputing the same transforms 11 times a second.
      if (x === lastX && y === lastY) return;
      lastX = x;
      lastY = y;
      track(x, y);
    } catch (_) {
      // A failed poll simply skips one beat — eyes keep their last gaze.
    } finally {
      busy = false;
    }
  }
  window.setInterval(poll, 90);
})();

// The plant carries the creature's results as fruits: click it and the
// artifact viewer opens. It lives inside the drag region, so mousedown
// must be stopped to keep the click a click instead of a drag start. With
// an empty harvest the plant stays inert decoration — no fruits, no door.
(function plantOpener() {
  if (!plantEl || !invoke) return;
  plantEl.addEventListener('mousedown', (event) => {
    if (artifactCount > 0) event.stopPropagation();
  });
  plantEl.addEventListener('click', (event) => {
    if (artifactCount === 0) return;
    event.stopPropagation();
    invoke('open_artifact_window').catch(() => {});
  });
})();

// Manual window drag. Tauri's start_dragging (HTCAPTION trick) provably does
// not move this transparent always-on-top window on Windows — the mousedown
// reaches the page and the invoke fires, yet the window never moves even
// under real OS input. So the drag is done by hand: while the button is held
// on a drag region, poll drag_tick — it reads the OS cursor (which keeps
// tracking outside the window, unlike mousemove) and anchors the window to
// press position + total cursor delta. The drag-region walk mirrors Tauri's
// own semantics so both stay consistent.
(function manualDrag() {
  if (!invoke) return;
  const DRAG_ATTR = 'data-tauri-drag-region';
  const CLICKABLE = new Set(['A', 'BUTTON', 'INPUT', 'SELECT', 'TEXTAREA', 'LABEL', 'SUMMARY']);
  const ROLES = new Set(['button', 'link', 'menuitem', 'tab', 'checkbox', 'radio', 'switch', 'option']);
  const isClickable = (el) => CLICKABLE.has(el.tagName)
    || (el.hasAttribute('contenteditable') && el.getAttribute('contenteditable') !== 'false')
    || (el.hasAttribute('tabindex') && el.getAttribute('tabindex') !== '-1')
    || ROLES.has(el.getAttribute('role'));
  function inDragRegion(path) {
    for (const el of path) {
      if (!(el instanceof HTMLElement)) continue;
      const attr = el.getAttribute(DRAG_ATTR);
      if (isClickable(el) && attr === null) return false;
      if (attr === null) continue;
      if (attr === 'false') return false;
      if (attr === 'deep') return true;
      if (attr === '' || attr === 'true') return el === path[0];
    }
    return false;
  }

  let drag = null;
  document.addEventListener('pointerdown', (event) => {
    // No detail filter: pointerdown.detail is 0 for trusted presses in
    // WebView2 (unlike mousedown's click count) — filtering on it silently
    // killed every real drag while synthetic test events passed.
    if (event.button !== 0 || !event.isPrimary) return;
    if (!inDragRegion(event.composedPath())) return;
    drag = { anchor: null, timer: null };
    const target = event.target instanceof Element ? event.target : null;
    if (target && target.setPointerCapture) {
      try { target.setPointerCapture(event.pointerId); } catch (_) { /* capture is best-effort */ }
    }
    const tauriWin = window.__TAURI__?.window?.getCurrentWindow?.();
    Promise.all([
      invoke('cursor_position'),
      tauriWin ? tauriWin.outerPosition() : Promise.reject(),
    ]).then(([pos, outer]) => {
      if (!drag) return;
      drag.anchor = { cx: pos[0], cy: pos[1], wx: outer.x, wy: outer.y };
    }).catch(() => { drag = null; });
    drag.timer = window.setInterval(() => {
      if (!drag || !drag.anchor) return;
      const a = drag.anchor;
      invoke('drag_tick', {
        anchorCursorX: a.cx, anchorCursorY: a.cy,
        anchorWindowX: a.wx, anchorWindowY: a.wy,
      }).then((held) => {
        // The OS-level button state is the reliable end signal — pointerup
        // outside the window can be lost, and a missed release would glue
        // the window to the cursor.
        if (held === false) endDrag();
      }).catch(() => {});
    }, 16);
  }, true);

  function endDrag() {
    if (!drag) return;
    if (drag.timer) window.clearInterval(drag.timer);
    drag = null;
  }
  document.addEventListener('pointerup', endDrag, true);
  document.addEventListener('pointercancel', endDrag, true);
  window.addEventListener('blur', endDrag);
})();
