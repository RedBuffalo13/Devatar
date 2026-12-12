const invoke = window.__TAURI__?.core?.invoke;
const tauriEvent = window.__TAURI__?.event;

const statusLine = document.getElementById('statusLine');
const freeWill = document.getElementById('freeWill');
const freewillPrompt = document.getElementById('freewillPrompt');
const freewillPromptApply = document.getElementById('freewillPromptApply');

if (freewillPromptApply) {
  freewillPromptApply.addEventListener('click', async () => {
    if (!invoke) return;
    try {
      const text = freewillPrompt.value.trim();
      await invoke('set_freewill_prompt', { text: text === '' ? null : text });
      note(t('строка воли применена'));
    } catch (error) {
      note(String(error));
    }
  });
}
const execEnabled = document.getElementById('execEnabled');
const showBridgeEnabled = document.getElementById('showBridgeEnabled');
const notificationsEnabled = document.getElementById('notificationsEnabled');
const mcpEmbeddedEnabled = document.getElementById('mcpEmbeddedEnabled');
const freeOnly = document.getElementById('freeOnly');
const brainButton = document.getElementById('brainButton');
const skinRevert = document.getElementById('skinRevert');
const petName = document.getElementById('petName');
const ownerName = document.getElementById('ownerName');
const skinReset = document.getElementById('skinReset');
const brainRestart = document.getElementById('brainRestart');
const artifactsPath = document.getElementById('artifactsPath');
const artifactsPick = document.getElementById('artifactsPick');
const artifactsDefault = document.getElementById('artifactsDefault');
const artifactsMigrate = document.getElementById('artifactsMigrate');
const sandboxPath = document.getElementById('sandboxPath');
const sandboxPick = document.getElementById('sandboxPick');
const sandboxDefault = document.getElementById('sandboxDefault');
const notesPath = document.getElementById('notesPath');
const notesPick = document.getElementById('notesPick');
const notesClear = document.getElementById('notesClear');
const petStatus = document.getElementById('petStatus');

function petNote(message) {
  if (!petStatus) return;
  petStatus.textContent = message || '';
  if (message) {
    window.setTimeout(() => { petStatus.textContent = ''; }, 6000);
  }
}

function note(message) {
  statusLine.textContent = message || '';
  if (message) {
    window.setTimeout(() => { statusLine.textContent = ''; }, 5000);
  }
}

// Product language: fetched once from the snapshot, re-applied live on the
// language selector. t() is a no-op in Russian so wrapping costs nothing.
const i18nReady = window.I18N ? window.I18N.init() : Promise.resolve('ru');
const t = (ru) => (window.I18N ? window.I18N.t(ru) : ru);
const uiLang = document.getElementById('uiLang');
if (uiLang) {
  uiLang.addEventListener('change', async () => {
    const lang = uiLang.value;
    if (window.I18N) window.I18N.setLang(lang);
    if (invoke) {
      try {
        await invoke('set_language', { language: lang });
        note(lang === 'en' ? 'language switched to English' : t('язык переключён на русский'));
      } catch (error) {
        note(String(error));
      }
    }
  });
}
const devinAiLink = document.getElementById('devinAiLink');
if (devinAiLink) {
  devinAiLink.addEventListener('click', (event) => {
    event.preventDefault();
    if (invoke) invoke('open_external_url', { url: 'https://devin.ai' }).catch(() => {});
  });
}

// Tabs
for (const tab of document.querySelectorAll('nav.tabs button')) {
  tab.addEventListener('click', () => {
    document.querySelectorAll('nav.tabs button').forEach((b) => b.classList.remove('active'));
    document.querySelectorAll('.pane').forEach((p) => p.classList.remove('active'));
    tab.classList.add('active');
    document.getElementById(`pane-${tab.dataset.pane}`).classList.add('active');
  });
}

function closeWindow() {
  if (invoke) {
    invoke('close_child_window').catch(() => {});
  } else {
    window.close();
  }
}

document.getElementById('closeBtn').addEventListener('click', closeWindow);

const srcDevin = document.getElementById('srcDevin');
const cloudModel = document.getElementById('cloudModel');
let savedCloudModel = '';
const ctxSize = document.getElementById('ctxSize');
const ctxApply = document.getElementById('ctxApply');
const ctxHint = document.getElementById('ctxHint');
const sdSize = document.getElementById('sdSize');
const srcLmstudio = document.getElementById('srcLmstudio');
const srcEmbedded = document.getElementById('srcEmbedded');
const lmUrl = document.getElementById('lmUrl');
const backendSelect = document.getElementById('backendSelect');
const modelsDirInput = document.getElementById('modelsDir');

// ---------- GPU detection ----------

let gpuCaps = null;

async function refreshGpu() {
  if (!invoke) return;
  try {
    gpuCaps = await invoke('detect_gpu_capabilities');
    const parts = [];
    if (gpuCaps.gpuName) parts.push(gpuCaps.gpuName);
    if (gpuCaps.cudaVersion) {
      parts.push((window.I18N ? window.I18N.tp('CUDA {v0}{v1}', {v0: (gpuCaps.cudaVersion), v1: (gpuCaps.cudaOk ? t(' — cuda-вариант доступен') : t(' — старше требуемой 12.4, обнови драйвер или выбери Vulkan'))}) : `CUDA ${gpuCaps.cudaVersion}${gpuCaps.cudaOk ? t(' — cuda-вариант доступен') : t(' — старше требуемой 12.4, обнови драйвер или выбери Vulkan')}`));
    } else {
      parts.push(t('CUDA не обнаружена (nvidia-smi молчит)'));
    }
    parts.push(gpuCaps.vulkan ? t('Vulkan есть') : t('Vulkan не найден'));
    document.getElementById('gpuInfo').textContent = parts.join(' · ');
  } catch (error) {
    document.getElementById('gpuInfo').textContent = (window.I18N ? window.I18N.tp('не удалось определить: {v0}', {v0: (error)}) : `не удалось определить: ${error}`);
  }
}

function recommendationFor(backend) {
  if (!gpuCaps) return '';
  if (backend === 'cuda') {
    if (gpuCaps.cudaOk) return t('рекомендуется для вашей карты — самый быстрый, но тяжёлый');
    if (gpuCaps.cudaVersion) return t('драйвер старше 12.4 — обнови драйвер или выбери Vulkan');
    return t('нужна NVIDIA с CUDA — на этой машине не обнаружена');
  }
  if (backend === 'vulkan') {
    if (!gpuCaps.cudaOk && gpuCaps.vulkan) return t('рекомендуется — лёгкий, работает на любой современной GPU');
    return t('лёгкий, работает почти везде');
  }
  if (backend === 'cpu' && !gpuCaps.vulkan && !gpuCaps.cudaOk) return t('единственный вариант на этой машине');
  return t('везде, но медленно');
}

// ---------- Runtime backends ----------

const backendOrder = ['cuda', 'vulkan', 'cpu'];

async function refreshRuntimes() {
  if (!invoke) return;
  try {
    const statuses = await invoke('runtime_status');
    const list = document.getElementById('backendList');
    list.innerHTML = '';
    const downloads = await invoke('list_downloads');
    const running = new Set(downloads.filter((d) => d.state === 'running').map((d) => d.id));
    for (const name of backendOrder) {
      const status = statuses.find((s) => s.backend === name);
      if (!status) continue;
      const row = document.createElement('div');
      row.className = 'backend-row';
      const stateText = status.installed ? t('установлен') : (window.I18N ? window.I18N.tp('не установлен · ~{v0} МБ', {v0: (status.downloadSizeMb)}) : `не установлен · ~${status.downloadSizeMb} МБ`);
      const rec = recommendationFor(name);
      row.innerHTML = `
        <span class="name">${name}</span>
        <span class="state${status.installed ? ' installed' : ''}">${stateText}
          ${rec ? `<span class="rec">${rec}</span>` : ''}
        </span>`;
      if (!status.installed) {
        const btn = document.createElement('button');
        btn.className = 'action';
        btn.textContent = t('загрузить');
        btn.disabled = running.has(`runtime-${name}`);
        btn.addEventListener('click', async () => {
          btn.disabled = true;
          try {
            await invoke('start_runtime_download', { backend: name });
          } catch (error) {
            note(String(error));
            btn.disabled = false;
          }
        });
        row.appendChild(btn);
      }
      list.appendChild(row);
    }
  } catch (error) {
    note(String(error));
  }
}

backendSelect.addEventListener('change', async () => {
  if (!invoke) return;
  try {
    await invoke('set_gpu_backend', { value: backendSelect.value });
    note((window.I18N ? window.I18N.tp('бэкенд: {v0} — сервер перезапустится на следующем пробуждении', {v0: (backendSelect.value)}) : `бэкенд: ${backendSelect.value} — сервер перезапустится на следующем пробуждении`));
  } catch (error) {
    note(String(error));
  }
});

// ---------- Download progress ----------

const dlSlots = {
  'runtime-cuda': 'runtimeProgress',
  'runtime-vulkan': 'runtimeProgress',
  'runtime-cpu': 'runtimeProgress',
  'sd-runtime-vulkan': 'sdRuntimeProgress',
  'sd-runtime-cpu': 'sdRuntimeProgress',
  'sd-runtime-cuda': 'sdRuntimeProgress',
  'sd-model': 'sdModelProgress',
};

const stageLabels = {
  downloading: t('загрузка'),
  verifying: t('проверка контрольной суммы'),
  extracting: t('распаковка'),
  complete: t('готово'),
};

function downloadSlotFor(id) {
  const slotId = dlSlots[id];
  if (slotId) return document.getElementById(slotId);
  return document.querySelector(`[data-progress-for="${id}"]`);
}

function upsertDownloadRow(snap) {
  const slot = downloadSlotFor(snap.id);
  if (!slot) return;
  let row = slot.querySelector(`[data-dl-id="${snap.id}"]`);
  if (!row) {
    row = document.createElement('div');
    row.className = 'dl-row';
    row.dataset.dlId = snap.id;
    row.innerHTML = `
      <div class="dl-head">
        <span class="dl-label"></span>
        <button type="button" class="dl-cancel">отмена</button>
      </div>
      <div class="dl-bar"><div class="dl-fill"></div></div>
      <div class="dl-meta"></div>`;
    row.querySelector('.dl-cancel').addEventListener('click', async () => {
      try {
        await invoke('cancel_download', { id: snap.id });
      } catch (error) {
        note(String(error));
      }
    });
    slot.appendChild(row);
  }
  row.className = `dl-row ${snap.state}`;
  row.querySelector('.dl-label').textContent = snap.label;
  const cancelBtn = row.querySelector('.dl-cancel');
  cancelBtn.style.display = snap.state === 'running' ? '' : 'none';
  const fill = row.querySelector('.dl-fill');
  const meta = row.querySelector('.dl-meta');
  const percent = snap.percent == null ? null : Math.min(100, snap.percent);
  fill.style.width = percent == null ? '100%' : `${percent}%`;
  fill.style.opacity = percent == null && snap.state === 'running' ? '0.4' : '1';
  if (snap.state === 'done') {
    meta.textContent = t('готово');
  } else if (snap.state === 'failed') {
    meta.textContent = (window.I18N ? window.I18N.tp('ошибка: {v0}', {v0: (snap.error || t('неизвестная'))}) : `ошибка: ${snap.error || t('неизвестная')}`);
  } else if (snap.state === 'cancelled') {
    meta.textContent = t('отменено');
  } else {
    const mb = (snap.bytes / 1048576).toFixed(0);
    const totalMb = snap.total ? (window.I18N ? window.I18N.tp(' / {v0} МБ', {v0: ((snap.total / 1048576).toFixed(0))}) : ` / ${(snap.total / 1048576).toFixed(0)} МБ`) : t(' МБ');
    const speed = snap.speedMbS > 0 ? (window.I18N ? window.I18N.tp(' · {v0} МБ/с', {v0: (snap.speedMbS.toFixed(1))}) : ` · ${snap.speedMbS.toFixed(1)} МБ/с`) : '';
    const pct = percent == null ? '' : ` · ${percent.toFixed(0)}%`;
    meta.textContent = `${stageLabels[snap.stage] || snap.stage} — ${mb}${totalMb}${pct}${speed}`;
  }
  if (snap.state === 'done') {
    refreshRuntimes();
    refreshEmbeddedModels();
    refreshLibrary();
    refreshImageTab();
  }
}

async function resyncDownloads() {
  if (!invoke) return;
  try {
    const downloads = await invoke('list_downloads');
    for (const snap of downloads) {
      upsertDownloadRow(snap);
    }
  } catch (error) {
    note(String(error));
  }
}

if (tauriEvent) {
  tauriEvent.listen('download-progress', (event) => {
    upsertDownloadRow(event.payload);
  }).catch((error) => note((window.I18N ? window.I18N.tp('события прогресса недоступны: {v0}', {v0: (error)}) : `события прогресса недоступны: ${error}`)));
}

// ---------- Embedded model catalog ----------

let embeddedModelsBusy = false;
let embeddedModelsAgain = false;

async function refreshEmbeddedModels() {
  if (!invoke) return;
  if (embeddedModelsBusy) {
    embeddedModelsAgain = true;
    return;
  }
  embeddedModelsBusy = true;
  try {
    do {
      embeddedModelsAgain = false;
      await refreshEmbeddedModelsOnce();
    } while (embeddedModelsAgain);
  } finally {
    embeddedModelsBusy = false;
  }
}

async function refreshEmbeddedModelsOnce() {
  try {
    const downloadsP = invoke('list_downloads').catch(() => []);
    const statuses = await invoke('embedded_model_statuses');
    const downloads = await downloadsP;
    const running = new Set(downloads.filter((d) => d.state === 'running').map((d) => d.id));
    const container = document.getElementById('embeddedModelRows');
    for (const status of statuses) {
      let row = container.querySelector(`[data-model-key="${status.key}"]`);
      if (!row) row = createEmbeddedModelRow(container, status);
      updateEmbeddedModelRow(row, status, running);
    }
  } catch (error) {
    note(String(error));
  }
}

function createEmbeddedModelRow(container, status) {
  const row = document.createElement('div');
  row.className = 'embedded-model-row';
  row.dataset.modelKey = status.key;
  row.innerHTML = `
    <div class="embedded-model-main">
      <div class="embedded-model-copy">
        <div><span class="embedded-model-name"></span><span class="embedded-model-size"></span></div>
        <div class="hint model-desc"></div>
        <a class="linklike model-link">страница модели</a>
      </div>
      <div class="embedded-model-actions">
        <button type="button" class="action model-download"></button>
        <span class="hint model-state"></span>
        <button type="button" class="action model-activate" hidden>выбрать активной</button>
      </div>
    </div>
    <div class="progress-slot"></div>`;
  row.querySelector('.progress-slot').dataset.progressFor = status.key;
  row.querySelector('.model-link').addEventListener('click', async () => {
    if (!invoke) return;
    try {
      await invoke('open_external_url', { url: status.homepage });
    } catch (error) {
      note(String(error));
    }
  });
  row.querySelector('.model-download').addEventListener('click', async (event) => {
    if (!invoke) return;
    const btn = event.currentTarget;
    btn.disabled = true;
    btn.textContent = t('проверяю файл…');
    try {
      const outcome = await invoke('start_embedded_model_download', { key: status.key });
      if (outcome === 'adopted') {
        note((window.I18N ? window.I18N.tp('{v0}: файл уже был в библиотеке — добавлен без скачивания', {v0: (status.label)}) : `${status.label}: файл уже был в библиотеке — добавлен без скачивания`));
      }
      await refreshEmbeddedModels();
      await refreshLibrary();
    } catch (error) {
      note(String(error));
      await refreshEmbeddedModels();
    } finally {
      btn.disabled = false;
    }
  });
  row.querySelector('.model-activate').addEventListener('click', async (event) => {
    if (!invoke) return;
    const btn = event.currentTarget;
    const modelId = row.dataset.modelId;
    if (!modelId) return;
    btn.disabled = true;
    try {
      await invoke('set_model', { model: modelId });
      note((window.I18N ? window.I18N.tp('{v0} выбрана активной моделью', {v0: (status.label)}) : `${status.label} выбрана активной моделью`));
      await refreshEmbeddedModels();
      await refreshLibrary();
      // Контекстная подсказка привязана к активной модели: без этого
      // обновления она показывала максимум прежней до переоткрытия настроек.
      refreshContextInfo();
    } catch (error) {
      note(String(error));
    } finally {
      btn.disabled = false;
    }
  });
  container.appendChild(row);
  return row;
}

function updateEmbeddedModelRow(row, status, running) {
  row.dataset.modelId = status.modelId || '';
  row.title = status.path || '';
  row.querySelector('.embedded-model-name').textContent = status.label;
  row.querySelector('.embedded-model-size').textContent = (window.I18N ? window.I18N.tp('~{v0} МБ', {v0: (status.sizeMb)}) : `~${status.sizeMb} МБ`);
  row.querySelector('.model-desc').textContent = status.description;
  const btn = row.querySelector('.model-download');
  const state = row.querySelector('.model-state');
  const activate = row.querySelector('.model-activate');
  if (running.has(status.key)) {
    btn.hidden = false;
    btn.disabled = true;
    btn.textContent = t('скачивается…');
    state.textContent = '';
    activate.hidden = true;
    return;
  }
  btn.disabled = false;
  if (status.inLibrary) {
    btn.hidden = true;
    state.textContent = status.active ? t('установлена и активна') : t('установлена');
    activate.hidden = status.active;
  } else if (status.downloaded) {
    btn.hidden = false;
    btn.textContent = t('добавить в библиотеку');
    state.textContent = t('файл найден');
    activate.hidden = true;
  } else {
    btn.hidden = false;
    btn.textContent = t('скачать');
    state.textContent = '';
    activate.hidden = true;
  }
}

// ---------- Model library ----------

document.getElementById('browseDir').addEventListener('click', async () => {
  if (!invoke) return;
  try {
    const picked = await invoke('pick_models_dir');
    if (picked) {
      modelsDirInput.value = picked;
      note(t('папка моделей сохранена'));
    }
  } catch (error) {
    note(String(error));
  }
});

modelsDirInput.addEventListener('change', async () => {
  if (!invoke) return;
  try {
    await invoke('set_models_dir', { path: modelsDirInput.value });
    note(t('папка моделей сохранена'));
  } catch (error) {
    note(String(error));
  }
});

document.getElementById('scanDir').addEventListener('click', async () => {
  if (!invoke) return;
  const results = document.getElementById('scanResults');
  results.innerHTML = t('<div class="hint">сканирую…</div>');
  try {
    const found = await invoke('scan_models_dir');
    results.innerHTML = '';
    if (found.length === 0) {
      results.innerHTML = t('<div class="hint">gguf-файлов не найдено</div>');
      return;
    }
    const list = document.createElement('div');
    list.className = 'scan-list';
    for (const entry of found) {
      const row = document.createElement('div');
      row.className = 'scan-row';
      if (!entry.alreadyAdded) {
        const checkbox = document.createElement('input');
        checkbox.type = 'checkbox';
        checkbox.checked = true;
        checkbox.dataset.path = entry.path;
        row.appendChild(checkbox);
      }
      const fname = document.createElement('span');
      fname.className = 'fname';
      fname.title = entry.path;
      fname.textContent = entry.fileName;
      const fsize = document.createElement('span');
      fsize.className = 'fsize';
      fsize.textContent = (window.I18N ? window.I18N.tp('{v0} МБ', {v0: (entry.sizeMb)}) : `${entry.sizeMb} МБ`);
      row.appendChild(fname);
      row.appendChild(fsize);
      if (entry.alreadyAdded) {
        const dup = document.createElement('span');
        dup.className = 'dup';
        dup.textContent = t('уже в библиотеке');
        row.appendChild(dup);
      }
      list.appendChild(row);
    }
    results.appendChild(list);
    const fresh = found.filter((entry) => !entry.alreadyAdded);
    if (fresh.length > 0) {
      const addBtn = document.createElement('button');
      addBtn.className = 'action';
      addBtn.textContent = t('добавить выбранные в библиотеку');
      addBtn.addEventListener('click', async () => {
        const paths = [...list.querySelectorAll('input[type="checkbox"]:checked')].map((cb) => cb.dataset.path);
        if (paths.length === 0) return;
        try {
          const added = await invoke('add_embedded_models', { paths });
          note(added.length > 0 ? (window.I18N ? window.I18N.tp('добавлено: {v0}', {v0: (added.join(', '))}) : `добавлено: ${added.join(', ')}`) : t('все выбранные уже были в библиотеке'));
          results.innerHTML = '';
          refreshLibrary();
        } catch (error) {
          note(String(error));
        }
      });
      results.appendChild(addBtn);
    }
  } catch (error) {
    results.innerHTML = '';
    note(String(error));
  }
});

async function refreshLibrary() {
  if (!invoke) return;
  try {
    const models = await invoke('list_models', { refresh: true });
    const embedded = models.filter((model) => model.id.startsWith('embedded:'));
    const list = document.getElementById('libraryList');
    if (embedded.length === 0) {
      list.innerHTML = t('<div class="hint">библиотека пуста — скачай Gemma или добавь свои gguf</div>');
      return;
    }
    list.innerHTML = (window.I18N ? window.I18N.t('<div class="hint" style="margin-top:6px">в библиотеке:</div>') : `<div class="hint" style="margin-top:6px">в библиотеке:</div>`) +
      embedded.map((model) => `<div class="lib-entry">• ${model.label}</div>`).join('');
  } catch (error) {
    note(String(error));
  }
}

brainButton.addEventListener('click', async () => {
  if (!invoke) return;
  brainButton.disabled = true;
  try {
    const added = await invoke('pick_embedded_model');
    if (added) {
      note((window.I18N ? window.I18N.tp('модель добавлена и выбрана: {v0}', {v0: (added)}) : `модель добавлена и выбрана: ${added}`));
      refreshLibrary();
    }
  } catch (error) {
    note(String(error));
  } finally {
    brainButton.disabled = false;
  }
});

// ---------- Initial state ----------

async function loadState() {
  if (!invoke) return;
  try {
    await i18nReady;
    const snapshot = await invoke('get_snapshot');
    if (uiLang && snapshot.language) uiLang.value = snapshot.language;
    const incHint = document.getElementById('incarnationLangHint');
    if (incHint) {
      const inc = snapshot.incarnationLanguage || '';
      if (!inc) {
        incHint.textContent = t('существо ещё не родилось — язык воплощения выберется при первом пробуждении');
      } else {
        const incName = inc === 'en' ? 'English' : 'русском';
        incHint.textContent = (window.I18N ? window.I18N.tp('сейчас существо говорит: {x} — до конца этой жизни', {x: incName}) : 'сейчас существо говорит: ' + incName);
      }
    }
    freeWill.checked = Boolean(snapshot.freeWillEnabled);
    if (freewillPrompt && document.activeElement !== freewillPrompt) {
      freewillPrompt.value = snapshot.freewillPrompt || '';
    }
    execEnabled.checked = Boolean(snapshot.execEnabled);
    showBridgeEnabled.checked = Boolean(snapshot.showBridgeEnabled);
    notificationsEnabled.checked = Boolean(snapshot.notificationsEnabled);
    mcpEmbeddedEnabled.checked = Boolean(snapshot.mcpEmbeddedEnabled);
    skinRevert.hidden = !(snapshot.appearance && snapshot.appearance.versionCount > 0);
    const sources = snapshot.brainSources || {};
    srcDevin.checked = sources.devin_cli !== false;
    srcLmstudio.checked = sources.lmstudio !== false;
    srcEmbedded.checked = sources.embedded !== false;
    if (snapshot.lmstudioUrl) lmUrl.value = snapshot.lmstudioUrl;
    backendSelect.value = snapshot.gpuBackend || 'auto';
    if (snapshot.modelsDir) modelsDirInput.value = snapshot.modelsDir;
    if (petName) petName.value = snapshot.petName || '';
    if (ownerName) ownerName.value = snapshot.ownerName || '';
    if (artifactsPath && snapshot.artifactsDir) artifactsPath.textContent = snapshot.artifactsDir;
    if (sandboxPath && snapshot.sandboxDir) sandboxPath.textContent = snapshot.sandboxDir;
    if (notesPath) notesPath.textContent = snapshot.notesDir || t('не задана — поиск по заметкам выключен');
    if (cloudModel) {
      savedCloudModel = snapshot.cloudModel || '';
      cloudModel.disabled = !snapshot.cliReady;
      cloudModel.title = snapshot.cliReady ? '' : t('Devin CLI не подключён — сохранённая облачная модель показана как недоступная, но не сброшена');
      await refreshCloudModels();
    }
    if (ctxSize && snapshot.embeddedCtxSize) ctxSize.value = snapshot.embeddedCtxSize;
    if (sdSize && snapshot.sdImageSize) sdSize.value = snapshot.sdImageSize;
    mcpServersCache = snapshot.mcpServers || [];
    renderMcpServers();
    projectRootsCache = snapshot.projectRoots || [];
    renderProjectRoots();
    applyDeepSnapshot(snapshot.deep);
  } catch (error) {
    note(String(error));
  }
}

function bindSource(element, source, label) {
  element.addEventListener('change', async () => {
    if (!invoke) return;
    try {
      await invoke('set_brain_source', { source, enabled: element.checked });
      note((window.I18N ? window.I18N.tp('{v0}: {v1}', {v0: (label), v1: (element.checked ? t('включён') : t('выключен'))}) : `${label}: ${element.checked ? t('включён') : t('выключен')}`));
    } catch (error) {
      note(String(error));
      element.checked = !element.checked;
    }
  });
}

bindSource(srcDevin, 'devin_cli', 'Devin CLI');
bindSource(srcLmstudio, 'lmstudio', 'LM Studio');
bindSource(srcEmbedded, 'embedded', t('встроенный разум'));

lmUrl.addEventListener('change', async () => {
  if (!invoke) return;
  try {
    await invoke('set_lmstudio_url', { url: lmUrl.value });
    note(t('адрес LM Studio сохранён'));
  } catch (error) {
    note(String(error));
  }
});

freeOnly.checked = window.localStorage.getItem('devatar.freeOnly') === '1';
freeOnly.addEventListener('change', () => {
  window.localStorage.setItem('devatar.freeOnly', freeOnly.checked ? '1' : '0');
  refreshCloudModels();
  note(t('фильтр применится к быстрому выбору и облачной модели передачи'));
});

freeWill.addEventListener('change', async () => {
  if (!invoke) return;
  try {
    await invoke('set_free_will', { enabled: freeWill.checked });
    note(freeWill.checked ? t('воля разрешена') : t('воля выключена'));
  } catch (error) {
    note(String(error));
  }
});

execEnabled.addEventListener('change', async () => {
  if (!invoke) return;
  try {
    await invoke('set_exec_enabled', { enabled: execEnabled.checked });
    note(execEnabled.checked ? t('руки разрешены сильным разумам') : t('руки скрыты'));
  } catch (error) {
    note(String(error));
  }
});

mcpEmbeddedEnabled.addEventListener('change', async () => {
  if (!invoke) return;
  try {
    await invoke('set_mcp_embedded_enabled', { enabled: mcpEmbeddedEnabled.checked });
    note(mcpEmbeddedEnabled.checked ? t('MCP разрешён встроенному разуму') : t('MCP скрыт от встроенного разума'));
  } catch (error) {
    note(String(error));
    mcpEmbeddedEnabled.checked = !mcpEmbeddedEnabled.checked;
  }
});

// ---------- MCP servers ----------

const mcpServerRows = document.getElementById('mcpServerRows');
const mcpServersHint = document.getElementById('mcpServersHint');
const mcpServerForm = document.getElementById('mcpServerForm');
const mcpAddRow = document.getElementById('mcpAddRow');
const mcpServerAdd = document.getElementById('mcpServerAdd');
const mcpFormName = document.getElementById('mcpFormName');
const mcpFormCommand = document.getElementById('mcpFormCommand');
const mcpFormArgs = document.getElementById('mcpFormArgs');
const mcpFormAllowlist = document.getElementById('mcpFormAllowlist');
const mcpFormEnabled = document.getElementById('mcpFormEnabled');
const mcpFormHint = document.getElementById('mcpFormHint');
const mcpFormSave = document.getElementById('mcpFormSave');
const mcpFormCancel = document.getElementById('mcpFormCancel');

let mcpServersCache = [];
let mcpEditingOriginal = null;

function renderMcpServers() {
  if (!mcpServerRows) return;
  mcpServerRows.innerHTML = '';
  if (mcpServersHint) {
    mcpServersHint.textContent = mcpServersCache.length === 0
      ? t('серверов нет — дверь инертна до первой записи')
      : (window.I18N ? window.I18N.tp('записей: {v0} · имена инструментов: mcp_<сервер>_<инструмент>', {v0: (mcpServersCache.length)}) : `записей: ${mcpServersCache.length} · имена инструментов: mcp_<сервер>_<инструмент>`);
  }
  for (const entry of mcpServersCache) {
    const row = document.createElement('div');
    row.className = 'mcp-server-row';

    const toggle = document.createElement('input');
    toggle.type = 'checkbox';
    toggle.checked = Boolean(entry.enabled);
    toggle.title = t('включён — запускается на время пробуждений');
    toggle.addEventListener('change', async () => {
      if (!invoke) return;
      try {
        await invoke('upsert_mcp_server', {
          originalName: entry.name,
          name: entry.name,
          command: entry.command,
          args: entry.args || [],
          enabled: toggle.checked,
          toolAllowlist: entry.tool_allowlist || [],
        });
        note(toggle.checked ? (window.I18N ? window.I18N.tp('сервер «{v0}» включён', {v0: (entry.name)}) : `сервер «${entry.name}» включён`) : (window.I18N ? window.I18N.tp('сервер «{v0}» выключен', {v0: (entry.name)}) : `сервер «${entry.name}» выключен`));
        await reloadMcpServers();
      } catch (error) {
        note(String(error));
        toggle.checked = !toggle.checked;
      }
    });
    row.appendChild(toggle);

    const copy = document.createElement('div');
    copy.className = 'mcp-copy';
    const nameEl = document.createElement('div');
    nameEl.className = 'mcp-name';
    nameEl.textContent = entry.name;
    if (!entry.enabled) nameEl.classList.add('mcp-off');
    copy.appendChild(nameEl);
    const meta = document.createElement('div');
    meta.className = 'mcp-meta';
    const parts = [entry.command, ...(entry.args || [])].join(' ');
    const allow = (entry.tool_allowlist && entry.tool_allowlist.length > 0)
      ? (window.I18N ? window.I18N.tp('разрешены: {v0}', {v0: (entry.tool_allowlist.join(', '))}) : `разрешены: ${entry.tool_allowlist.join(', ')}`)
      : t('все инструменты сервера');
    meta.textContent = `${parts} · ${allow}`;
    meta.title = meta.textContent;
    copy.appendChild(meta);
    row.appendChild(copy);

    const editBtn = document.createElement('button');
    editBtn.type = 'button';
    editBtn.className = 'action';
    editBtn.textContent = t('изменить');
    editBtn.addEventListener('click', () => openMcpForm(entry));
    row.appendChild(editBtn);

    const delBtn = document.createElement('button');
    delBtn.type = 'button';
    delBtn.className = 'action';
    delBtn.textContent = t('удалить');
    delBtn.addEventListener('click', async () => {
      if (!invoke) return;
      delBtn.disabled = true;
      try {
        await invoke('remove_mcp_server', { name: entry.name });
        note((window.I18N ? window.I18N.tp('сервер «{v0}» удалён', {v0: (entry.name)}) : `сервер «${entry.name}» удалён`));
        if (mcpEditingOriginal === entry.name) closeMcpForm();
        await reloadMcpServers();
      } catch (error) {
        note(String(error));
      } finally {
        delBtn.disabled = false;
      }
    });
    row.appendChild(delBtn);

    mcpServerRows.appendChild(row);
  }
}

async function reloadMcpServers() {
  if (!invoke) return;
  const snapshot = await invoke('get_snapshot');
  mcpServersCache = snapshot.mcpServers || [];
  renderMcpServers();
}

function openMcpForm(entry) {
  mcpEditingOriginal = entry ? entry.name : null;
  mcpFormName.value = entry ? entry.name : '';
  mcpFormCommand.value = entry ? entry.command : '';
  mcpFormArgs.value = entry ? (entry.args || []).join('\n') : '';
  mcpFormAllowlist.value = entry ? (entry.tool_allowlist || []).join(', ') : '';
  mcpFormEnabled.checked = entry ? Boolean(entry.enabled) : true;
  mcpFormHint.textContent = entry ? (window.I18N ? window.I18N.tp('редактирование «{v0}»', {v0: (entry.name)}) : `редактирование «${entry.name}»`) : t('новый сервер');
  mcpServerForm.hidden = false;
  mcpAddRow.hidden = true;
  mcpFormName.focus();
}

function closeMcpForm() {
  mcpEditingOriginal = null;
  mcpServerForm.hidden = true;
  mcpAddRow.hidden = false;
  mcpFormHint.textContent = '';
}

if (mcpServerAdd) {
  mcpServerAdd.addEventListener('click', () => openMcpForm(null));
}
if (mcpFormCancel) {
  mcpFormCancel.addEventListener('click', closeMcpForm);
}
if (mcpFormSave) {
  mcpFormSave.addEventListener('click', async () => {
    if (!invoke) return;
    const args = mcpFormArgs.value.split('\n').map((line) => line.trim()).filter((line) => line.length > 0);
    const allowlist = mcpFormAllowlist.value.split(',').map((item) => item.trim()).filter((item) => item.length > 0);
    mcpFormSave.disabled = true;
    try {
      await invoke('upsert_mcp_server', {
        originalName: mcpEditingOriginal,
        name: mcpFormName.value,
        command: mcpFormCommand.value,
        args,
        enabled: mcpFormEnabled.checked,
        toolAllowlist: allowlist,
      });
      note(mcpEditingOriginal ? (window.I18N ? window.I18N.tp('сервер «{v0}» обновлён', {v0: (mcpFormName.value.trim())}) : `сервер «${mcpFormName.value.trim()}» обновлён`) : (window.I18N ? window.I18N.tp('сервер «{v0}» добавлен', {v0: (mcpFormName.value.trim())}) : `сервер «${mcpFormName.value.trim()}» добавлен`));
      closeMcpForm();
      await reloadMcpServers();
    } catch (error) {
      // Validation errors are the editor's own feedback — they belong in
      // the form the owner is looking at, not only in the bottom status line.
      mcpFormHint.textContent = String(error);
      note(String(error));
    } finally {
      mcpFormSave.disabled = false;
    }
  });
}

const projectRootRows = document.getElementById('projectRootRows');
const projectRootsHint = document.getElementById('projectRootsHint');
const projectRootInput = document.getElementById('projectRootInput');
const projectRootBrowse = document.getElementById('projectRootBrowse');
const projectRootAdd = document.getElementById('projectRootAdd');

let projectRootsCache = [];

function renderProjectRoots() {
  if (!projectRootRows) return;
  projectRootRows.innerHTML = '';
  if (projectRootsHint) {
    projectRootsHint.textContent = projectRootsCache.length === 0
      ? t('список пуст — глубина не видит ни одного проекта, дверь честно закрыта')
      : (window.I18N ? window.I18N.tp('корней: {v0} · глубина читает их и не может изменить', {v0: (projectRootsCache.length)}) : `корней: ${projectRootsCache.length} · глубина читает их и не может изменить`);
  }
  for (const root of projectRootsCache) {
    const row = document.createElement('div');
    row.className = 'project-root-row';

    const pathEl = document.createElement('div');
    pathEl.className = 'root-path';
    pathEl.textContent = root;
    pathEl.title = root;
    row.appendChild(pathEl);

    const delBtn = document.createElement('button');
    delBtn.type = 'button';
    delBtn.className = 'action';
    delBtn.textContent = t('удалить');
    delBtn.addEventListener('click', async () => {
      if (!invoke) return;
      delBtn.disabled = true;
      try {
        await invoke('remove_project_root', { path: root });
        note((window.I18N ? window.I18N.tp('корень «{v0}» удалён', {v0: (root)}) : `корень «${root}» удалён`));
        await reloadProjectRoots();
      } catch (error) {
        note(String(error));
      } finally {
        delBtn.disabled = false;
      }
    });
    row.appendChild(delBtn);

    projectRootRows.appendChild(row);
  }
}

async function reloadProjectRoots() {
  if (!invoke) return;
  const snapshot = await invoke('get_snapshot');
  projectRootsCache = snapshot.projectRoots || [];
  renderProjectRoots();
}

async function addProjectRootFromInput() {
  if (!invoke || !projectRootInput) return;
  const path = projectRootInput.value.trim();
  if (path.length === 0) {
    note(t('введите путь или выберите папку обзором'));
    return;
  }
  projectRootAdd.disabled = true;
  try {
    await invoke('add_project_root', { path });
    note((window.I18N ? window.I18N.tp('корень «{v0}» добавлен', {v0: (path)}) : `корень «${path}» добавлен`));
    projectRootInput.value = '';
    await reloadProjectRoots();
  } catch (error) {
    note(String(error));
  } finally {
    projectRootAdd.disabled = false;
  }
}

if (projectRootAdd) {
  projectRootAdd.addEventListener('click', addProjectRootFromInput);
}
if (projectRootInput) {
  projectRootInput.addEventListener('keydown', (event) => {
    if (event.key === 'Enter') addProjectRootFromInput();
  });
}
if (projectRootBrowse) {
  projectRootBrowse.addEventListener('click', async () => {
    if (!invoke) return;
    try {
      const picked = await invoke('pick_project_root');
      if (picked) {
        projectRootInput.value = picked;
        await addProjectRootFromInput();
      }
    } catch (error) {
      note(String(error));
    }
  });
}

showBridgeEnabled.addEventListener('change', async () => {
  if (!invoke) return;
  try {
    await invoke('set_show_bridge_enabled', { enabled: showBridgeEnabled.checked });
    note(showBridgeEnabled.checked ? t('облако может показывать артефакты в окнах') : t('показ артефактов выключен'));
  } catch (error) {
    note(String(error));
    showBridgeEnabled.checked = !showBridgeEnabled.checked;
  }
});

notificationsEnabled.addEventListener('change', async () => {
  if (!invoke) return;
  try {
    await invoke('set_notifications_enabled', { enabled: notificationsEnabled.checked });
    note(notificationsEnabled.checked ? t('уведомления Windows включены') : t('уведомления выключены'));
  } catch (error) {
    note(String(error));
    notificationsEnabled.checked = !notificationsEnabled.checked;
  }
});

const deepEnabled = document.getElementById('deepEnabled');
const deepCap = document.getElementById('deepCap');
const deepPerWeek = document.getElementById('deepPerWeek');
const deepGapMin = document.getElementById('deepGapMin');
const deepGapMax = document.getElementById('deepGapMax');
const deepContinuationGap = document.getElementById('deepContinuationGap');
const deepStats = document.getElementById('deepStats');
const deepBudgetApply = document.getElementById('deepBudgetApply');

if (deepEnabled) {
  deepEnabled.addEventListener('change', async () => {
    if (!invoke) return;
    try {
      await invoke('set_deep_enabled', { value: deepEnabled.checked });
      note(deepEnabled.checked ? t('глубина разрешена — дверь открыта') : t('глубина выключена'));
    } catch (error) {
      note(String(error));
      deepEnabled.checked = !deepEnabled.checked;
    }
  });
}

if (deepBudgetApply) {
  deepBudgetApply.addEventListener('click', async () => {
    if (!invoke) return;
    try {
      await invoke('set_deep_budget', {
        capMinutes: Number(deepCap.value),
        sessionsPerWeek: Number(deepPerWeek.value),
        gapMinHours: Number(deepGapMin.value),
        gapMaxHours: Number(deepGapMax.value),
        continuationGapHours: Number(deepContinuationGap.value),
      });
      note(t('рамки глубины применены'));
    } catch (error) {
      note(String(error));
    }
  });
}

function applyDeepSnapshot(deep) {
  if (!deep || !deepEnabled) return;
  deepEnabled.checked = Boolean(deep.enabled);
  deepCap.value = deep.capMinutes;
  deepPerWeek.value = deep.sessionsPerWeek;
  deepGapMin.value = deep.gapMinHours;
  deepGapMax.value = deep.gapMaxHours;
  deepContinuationGap.value = deep.continuationGapHours;
  if (deepStats) {
    deepStats.textContent = (window.I18N ? window.I18N.tp('{v0} сессий, {v1} минут', {v0: (deep.sessionsLastWeek), v1: (deep.minutesLastWeek)}) : `${deep.sessionsLastWeek} сессий, ${deep.minutesLastWeek} минут`);
  }
}

skinRevert.addEventListener('click', async () => {
  if (!invoke) return;
  try {
    await invoke('revert_appearance');
    skinRevert.hidden = true;
    note(t('прошлый облик возвращён'));
  } catch (error) {
    note(String(error));
  }
});

// Cloud handoff brain: the dropdown lists only real cloud models — embedded
// and LM Studio entries carry prefixes and can never serve a handoff. The
// owner's saved choice is preserved even when the CLI is offline or the free
// filter hides it: absence is shown on the option, never rewritten to default.
async function refreshCloudModels() {
  if (!invoke || !cloudModel) return;
  try {
    const models = await invoke('list_models');
    const allCloud = models.filter((m) => m.id && !m.id.startsWith('embedded:') && !m.id.startsWith('local:'));
    const visibleCloud = freeOnly.checked ? allCloud.filter((m) => m.is_free) : allCloud;
    const current = savedCloudModel || cloudModel.value;
    cloudModel.innerHTML = t('<option value="">по умолчанию (CLI)</option>');
    for (const m of visibleCloud) {
      const option = document.createElement('option');
      option.value = m.id;
      option.textContent = m.label && m.label !== m.id ? `${m.label} (${m.id})` : m.id;
      cloudModel.appendChild(option);
    }
    if (current && !visibleCloud.some((m) => m.id === current)) {
      const known = allCloud.find((m) => m.id === current);
      const option = document.createElement('option');
      option.value = current;
      const base = known && known.label && known.label !== known.id ? `${known.label} (${known.id})` : current;
      const reason = known && freeOnly.checked && !known.is_free ? t('скрыта фильтром платных') : t('сейчас недоступна');
      option.textContent = `${base} — ${reason}`;
      cloudModel.appendChild(option);
      cloudModel.title = (window.I18N ? window.I18N.tp('{v0} {v1}; выбор сохранён', {v0: (current), v1: (reason)}) : `${current} ${reason}; выбор сохранён`);
    } else {
      cloudModel.title = '';
    }
    cloudModel.value = current;
  } catch (error) {
    if (savedCloudModel) {
      cloudModel.innerHTML = t('<option value="">по умолчанию (CLI)</option>');
      const option = document.createElement('option');
      option.value = savedCloudModel;
      option.textContent = (window.I18N ? window.I18N.tp('{v0} — сейчас недоступна', {v0: (savedCloudModel)}) : `${savedCloudModel} — сейчас недоступна`);
      cloudModel.appendChild(option);
      cloudModel.value = savedCloudModel;
      cloudModel.title = (window.I18N ? window.I18N.tp('{v0} сейчас недоступна; выбор сохранён', {v0: (savedCloudModel)}) : `${savedCloudModel} сейчас недоступна; выбор сохранён`);
    }
  }
}

cloudModel.addEventListener('change', async () => {
  if (!invoke) return;
  const chosen = cloudModel.value;
  try {
    await invoke('set_cloud_model', { model: chosen || null });
    savedCloudModel = chosen;
    note(chosen ? (window.I18N ? window.I18N.tp('облачная модель: {v0}', {v0: (chosen)}) : `облачная модель: ${chosen}`) : t('облачная модель — умолчание CLI'));
  } catch (error) {
    note(String(error));
    cloudModel.value = savedCloudModel;
  }
});

// Embedded context: show the detected trained maximum of the active model,
// apply writes the override — the server clamps and respawns on its own.
async function refreshContextInfo() {
  if (!invoke || !ctxHint) return;
  try {
    const info = await invoke('embedded_context_info');
    if (info.detectedMax) {
      ctxHint.textContent = (window.I18N ? window.I18N.tp('модель обучена на {v0}, сервер получит {v1}; пусто — умолчание 6144', {v0: (info.detectedMax), v1: (info.effective)}) : `модель обучена на ${info.detectedMax}, сервер получит ${info.effective}; пусто — умолчание 6144`);
    } else if (info.modelName) {
      ctxHint.textContent = (window.I18N ? window.I18N.tp('максимум модели не определён, сервер получит {v0}; пусто — умолчание 6144', {v0: (info.effective)}) : `максимум модели не определён, сервер получит ${info.effective}; пусто — умолчание 6144`);
    }
  } catch (error) {
    // detection is a convenience, never a blocker
  }
}

ctxApply.addEventListener('click', async () => {
  if (!invoke) return;
  try {
    const raw = ctxSize.value.trim();
    await invoke('set_embedded_ctx_size', { value: raw ? parseInt(raw, 10) : null });
    note(raw ? (window.I18N ? window.I18N.tp('контекст: {v0} (сервер перезапустится при следующем пробуждении)', {v0: (raw)}) : `контекст: ${raw} (сервер перезапустится при следующем пробуждении)`) : t('контекст — умолчание 6144'));
    refreshContextInfo();
  } catch (error) {
    note(String(error));
  }
});

sdSize.addEventListener('change', async () => {
  if (!invoke) return;
  try {
    await invoke('set_sd_image_size', { size: sdSize.value === '512x512' ? null : sdSize.value });
    note((window.I18N ? window.I18N.tp('размер картинки: {v0}', {v0: (sdSize.value)}) : `размер картинки: ${sdSize.value}`));
  } catch (error) {
    note(String(error));
  }
});

loadState();
refreshContextInfo();
refreshGpu();
refreshRuntimes();
refreshEmbeddedModels().then(resyncDownloads);
refreshLibrary();

// ---------- Image tab (phase D) ----------

// Serialized refresh: the gather phase awaits three invokes, and concurrent
// runs used to interleave clear→await→append into DUPLICATED backend rows
// (each pair frozen with the data snapshot of its own moment). A re-entrant
// guard collapses overlapping requests into at most one trailing re-run.
let imageTabBusy = false;
let imageTabAgain = false;

async function refreshImageTab() {
  if (!invoke) return;
  if (imageTabBusy) {
    imageTabAgain = true;
    return;
  }
  imageTabBusy = true;
  try {
    do {
      imageTabAgain = false;
      await refreshImageTabOnce();
    } while (imageTabAgain);
  } finally {
    imageTabBusy = false;
  }
}

async function refreshImageTabOnce() {
  // Each section loads and renders independently: a failure in one invoke
  // must not blank the whole tab — the checkboxes especially, since their
  // HTML default is unchecked and a skipped write reads as "flags reset".
  const downloadsP = invoke('list_downloads').catch(() => []);

  try {
    const settings = await invoke('sd_image_settings');
    for (const [el, value] of [
      [document.getElementById('imageEnabled'), settings.enabled],
      [document.getElementById('sdUseGpu'), settings.useGpu],
    ]) {
      el.indeterminate = false;
      el.disabled = false;
      el.checked = value;
    }
    const info = document.getElementById('sdModelInfo');
    if (settings.modelPath) {
      const fileName = settings.modelPath.split(/[\\/]/).pop();
      info.textContent = settings.modelExists
        ? (window.I18N ? window.I18N.tp('активна: {v0}', {v0: (fileName)}) : `активна: ${fileName}`)
        : (window.I18N ? window.I18N.tp('АКТИВНЫЙ ФАЙЛ НЕ НАЙДЕН: {v0}', {v0: (settings.modelPath)}) : `АКТИВНЫЙ ФАЙЛ НЕ НАЙДЕН: ${settings.modelPath}`);
      info.title = settings.modelPath;
    } else {
      info.textContent = t('модель не выбрана');
      info.title = '';
    }
    document.getElementById('sdModelPath').value = settings.modelPath || '';
  } catch (error) {
    note(`sd_image_settings: ${error}`);
  }

  const downloads = await downloadsP;
  const running = new Set(downloads.filter((d) => d.state === 'running').map((d) => d.id));

  for (const slotId of ['sdRuntimeProgress', 'sdModelProgress']) {
    const slot = document.getElementById(slotId);
    if (!slot) continue;
    for (const row of [...slot.querySelectorAll('.dl-row.done')]) {
      row.remove();
    }
  }

  try {
    const statuses = await invoke('sd_runtime_status');
    const list = document.getElementById('sdBackendList');
    list.innerHTML = '';
    for (const name of ['vulkan', 'cpu', 'cuda']) {
      const status = statuses.find((st) => st.backend === name);
      if (!status) continue;
      if (running.has(`sd-runtime-${name}`)) continue;
      const row = document.createElement('div');
      row.className = 'backend-row';
      const stateText = status.installed ? t('установлен') : (window.I18N ? window.I18N.tp('не установлен · ~{v0} МБ', {v0: (status.downloadSizeMb)}) : `не установлен · ~${status.downloadSizeMb} МБ`);
      row.innerHTML = `
        <span class="name">${name}</span>
        <span class="state${status.installed ? ' installed' : ''}">${stateText}
          ${status.recommended ? t('<span class="rec">рекомендуется</span>') : ''}
        </span>`;
      if (!status.installed) {
        const btn = document.createElement('button');
        btn.className = 'action';
        btn.textContent = t('загрузить');
        btn.addEventListener('click', async () => {
          btn.disabled = true;
          try {
            await invoke('start_sd_runtime_download', { backend: name });
          } catch (error) {
            note(String(error));
            btn.disabled = false;
          }
        });
        row.appendChild(btn);
      }
      list.appendChild(row);
    }
  } catch (error) {
    note(`sd_runtime_status: ${error}`);
  }

  try {
    const choices = await invoke('scan_sd_models');
    const modelList = document.getElementById('sdModelList');
    modelList.innerHTML = '';
    let defaultPresent = false;
    for (const choice of choices) {
      if (choice.fileName === 'stable-diffusion-v1-5-pruned-emaonly-Q4_0.gguf') {
        defaultPresent = true;
      }
      const row = document.createElement('div');
      row.className = 'backend-row';
      // Identical filenames across the library are real distinct copies —
      // show the directory so two same-named rows read as two different files.
      const dir = choice.path.split(/[\\/]/).slice(0, -1).join('/');
      // Filenames and paths are user-controlled strings — DOM building, never
      // innerHTML interpolation, or a crafted gguf name becomes markup.
      const nameSpan = document.createElement('span');
      nameSpan.className = 'name';
      nameSpan.title = choice.path;
      nameSpan.appendChild(document.createTextNode(choice.fileName));
      nameSpan.appendChild(document.createElement('br'));
      const dirHint = document.createElement('span');
      dirHint.className = 'hint';
      dirHint.style.fontWeight = '400';
      dirHint.textContent = dir;
      nameSpan.appendChild(dirHint);
      const stateSpan = document.createElement('span');
      stateSpan.className = choice.active ? 'state installed' : 'state';
      stateSpan.textContent = choice.active ? t('активна') : (window.I18N ? window.I18N.tp('{v0} МБ', {v0: (choice.sizeMb)}) : `${choice.sizeMb} МБ`);
      row.appendChild(nameSpan);
      row.appendChild(stateSpan);
      if (!choice.active) {
        const btn = document.createElement('button');
        btn.className = 'action';
        btn.textContent = t('выбрать');
        btn.addEventListener('click', async () => {
          btn.disabled = true;
          try {
            await invoke('set_sd_model_path', { path: choice.path });
            note((window.I18N ? window.I18N.tp('активная модель: {v0}', {v0: (choice.fileName)}) : `активная модель: ${choice.fileName}`));
            refreshImageTab();
          } catch (error) {
            note(String(error));
            btn.disabled = false;
          }
        });
        row.appendChild(btn);
      }
      modelList.appendChild(row);
    }
    const downloadRow = document.getElementById('sdDefaultDownloadRow');
    if (downloadRow) {
      downloadRow.hidden = defaultPresent || running.has('sd-model');
    }
  } catch (error) {
    note(`scan_sd_models: ${error}`);
  }
}

document.getElementById('imageEnabled').addEventListener('change', async (event) => {
  if (!invoke) return;
  try {
    await invoke('set_image_gen_enabled', { enabled: event.target.checked });
    note(event.target.checked ? t('генерация включена') : t('генерация выключена — существо будет честно отказывать'));
  } catch (error) {
    note(String(error));
  }
});

document.getElementById('sdUseGpu').addEventListener('change', async (event) => {
  if (!invoke) return;
  try {
    await invoke('set_sd_use_gpu', { useGpu: event.target.checked });
    note(event.target.checked ? t('GPU для диффузии включён') : t('диффузия на CPU — медленно'));
  } catch (error) {
    note(String(error));
  }
});

document.getElementById('sdModelSet').addEventListener('click', async () => {
  if (!invoke) return;
  try {
    await invoke('set_sd_model_path', { path: document.getElementById('sdModelPath').value });
    note(t('путь к модели сохранён'));
    refreshImageTab();
  } catch (error) {
    note(String(error));
  }
});

document.getElementById('sdModelDownload').addEventListener('click', async (event) => {
  if (!invoke) return;
  event.target.disabled = true;
  try {
    await invoke('start_sd_model_download');
  } catch (error) {
    note(String(error));
    event.target.disabled = false;
  }
});

document.querySelector('[data-pane="image"]')?.addEventListener('click', refreshImageTab);
refreshImageTab();

// --- pet tab wiring (phase E) ---
if (petName) {
  petName.addEventListener('change', async () => {
    if (!invoke) return;
    try {
      await invoke('set_pet_name', { name: petName.value });
      petNote(t('имя сохранено — трей и самоощущение обновятся'));
    } catch (error) {
      petNote(String(error));
    }
  });
}
if (ownerName) {
  ownerName.addEventListener('change', async () => {
    if (!invoke) return;
    try {
      await invoke('set_owner_name', { name: ownerName.value });
      petNote(t('обращение сохранено'));
    } catch (error) {
      petNote(String(error));
    }
  });
}
if (skinReset) {
  skinReset.addEventListener('click', async () => {
    if (!invoke) return;
    if (!window.confirm(t('Сбросить облик к базовому существу? Архив версий сохранится — откат всё ещё возможен.'))) return;
    try {
      await invoke('reset_appearance_default');
      petNote(t('облик сброшен к базовому'));
    } catch (error) {
      petNote(String(error));
    }
  });
}
if (brainRestart) {
  brainRestart.addEventListener('click', async () => {
    if (!invoke) return;
    if (!window.confirm(t('Разум будет архивирован, а питомец проснётся с НУЛЕВОЙ памятью — без дневника, заметок и интересов. Личность начнётся заново. Продолжить?'))) return;
    brainRestart.disabled = true;
    try {
      const result = await invoke('restart_brain');
      petNote(t('мозг перезапущен: ') + result);
    } catch (error) {
      petNote(String(error));
    } finally {
      brainRestart.disabled = false;
    }
  });
}
async function pickDir(title, setter, labelEl) {
  if (!invoke) return;
  try {
    const picked = await invoke('pick_folder', { title });
    if (!picked) return;
    await invoke(setter, { path: picked });
    if (labelEl) labelEl.textContent = picked;
    petNote(t('папка сохранена'));
  } catch (error) {
    petNote(String(error));
  }
}
if (artifactsPick) artifactsPick.addEventListener('click', () => pickDir(t('Выбери папку витрины артефактов'), 'set_artifacts_dir', artifactsPath));
if (artifactsDefault) {
  artifactsDefault.addEventListener('click', async () => {
    if (!invoke) return;
    try {
      await invoke('set_artifacts_dir', { path: null });
      petNote(t('витрина возвращена к расположению по умолчанию — перезагрузи настройки для пути'));
    } catch (error) {
      petNote(String(error));
    }
  });
}
if (artifactsMigrate) {
  artifactsMigrate.addEventListener('click', async () => {
    if (!invoke) return;
    artifactsMigrate.disabled = true;
    try {
      const copied = await invoke('migrate_artifacts');
      petNote(copied > 0 ? t('скопировано артефактов: ') + copied : t('все артефакты уже на месте'));
    } catch (error) {
      petNote(String(error));
    } finally {
      artifactsMigrate.disabled = false;
    }
  });
}
if (sandboxPick) sandboxPick.addEventListener('click', () => pickDir(t('Выбери мастерскую-песочницу'), 'set_sandbox_dir', sandboxPath));
if (sandboxDefault) {
  sandboxDefault.addEventListener('click', async () => {
    if (!invoke) return;
    try {
      await invoke('set_sandbox_dir', { path: null });
      petNote(t('мастерская возвращена к расположению по умолчанию'));
    } catch (error) {
      petNote(String(error));
    }
  });
}
if (notesPick) notesPick.addEventListener('click', () => pickDir(t('Выбери папку заметок (питомец сможет только читать)'), 'set_notes_dir', notesPath));
if (notesClear) {
  notesClear.addEventListener('click', async () => {
    if (!invoke) return;
    try {
      await invoke('set_notes_dir', { path: null });
      if (notesPath) notesPath.textContent = t('не задана — поиск по заметкам выключен');
      petNote(t('поиск по заметкам выключен'));
    } catch (error) {
      petNote(String(error));
    }
  });
}
