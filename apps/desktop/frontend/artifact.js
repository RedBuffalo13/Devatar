const invoke = window.__TAURI__?.core?.invoke;
if (window.I18N) window.I18N.init();
const t = (ru) => (window.I18N ? window.I18N.t(ru) : ru);

const listEl = document.getElementById('list');
const contentEl = document.getElementById('content');
const countEl = document.getElementById('count');

let artifacts = [];
let selectedName = null;

function formatTime(unix) {
  try {
    const date = new Date(unix * 1000);
    return date.toLocaleString('ru-RU', {
      day: '2-digit',
      month: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
    });
  } catch (_) {
    return '';
  }
}

function slugOf(name) {
  const stem = name.replace(/\.(md|png|svg)$/, '');
  const dash = stem.indexOf('-');
  return dash >= 0 ? stem.slice(dash + 1) : stem;
}

function appendInline(container, text) {
  const pattern = /(\*\*[^*]+\*\*)|(\*[^*\n]+\*)|(`[^`]+`)|(\[[^\]\n]+\]\([^)\s]+\))/g;
  let match;
  let lastIndex = 0;
  while ((match = pattern.exec(text)) !== null) {
    if (match.index > lastIndex) {
      container.appendChild(document.createTextNode(text.slice(lastIndex, match.index)));
    }
    const token = match[0];
    if (token.startsWith('**')) {
      const strong = document.createElement('strong');
      strong.textContent = token.slice(2, -2);
      container.appendChild(strong);
    } else if (token.startsWith('`')) {
      const code = document.createElement('code');
      code.textContent = token.slice(1, -1);
      container.appendChild(code);
    } else if (token.startsWith('[')) {
      const closeBracket = token.indexOf('](');
      const label = token.slice(1, closeBracket);
      const url = token.slice(closeBracket + 2, -1);
      const link = document.createElement('a');
      link.textContent = label;
      link.href = '#';
      link.addEventListener('click', (event) => {
        event.preventDefault();
        if (invoke) {
          invoke('open_external_url', { url }).catch(() => {});
        }
      });
      container.appendChild(link);
    } else {
      const em = document.createElement('em');
      em.textContent = token.slice(1, -1);
      container.appendChild(em);
    }
    lastIndex = pattern.lastIndex;
  }
  if (lastIndex < text.length) {
    container.appendChild(document.createTextNode(text.slice(lastIndex)));
  }
}

function renderMarkdown(container, markdown) {
  container.textContent = '';
  const lines = markdown.split('\n');
  let openList = null;
  const closeList = () => {
    if (openList) {
      container.appendChild(openList);
      openList = null;
    }
  };
  for (const line of lines) {
    const trimmed = line.trim();
    if (!trimmed) {
      closeList();
      continue;
    }
    const heading = /^(#{1,4})\s+(.*)$/.exec(trimmed);
    if (heading) {
      closeList();
      const level = Math.min(heading[1].length + 1, 4);
      const el = document.createElement(`h${level}`);
      appendInline(el, heading[2]);
      container.appendChild(el);
      continue;
    }
    const unordered = /^[-*]\s+(.*)$/.exec(trimmed);
    if (unordered) {
      if (!openList || openList.tagName !== 'UL') {
        closeList();
        openList = document.createElement('ul');
      }
      const item = document.createElement('li');
      appendInline(item, unordered[1]);
      openList.appendChild(item);
      continue;
    }
    const ordered = /^(\d+)[.)]\s+(.*)$/.exec(trimmed);
    if (ordered) {
      if (!openList || openList.tagName !== 'OL') {
        closeList();
        openList = document.createElement('ol');
      }
      const item = document.createElement('li');
      appendInline(item, ordered[2]);
      openList.appendChild(item);
      continue;
    }
    closeList();
    const paragraph = document.createElement('p');
    appendInline(paragraph, trimmed);
    container.appendChild(paragraph);
  }
  closeList();
}

function renderList() {
  listEl.textContent = '';
  countEl.textContent = artifacts.length ? `${artifacts.length}` : '';
  if (!artifacts.length) {
    contentEl.textContent = '';
    const empty = document.createElement('div');
    empty.className = 'empty';
    empty.textContent = t('Артефактов пока нет.');
    contentEl.appendChild(empty);
    return;
  }
  for (const artifact of artifacts) {
    const button = document.createElement('div');
    button.className = 'entry' + (artifact.name === selectedName ? ' active' : '');
    const slug = document.createElement('span');
    slug.className = 'slug';
    slug.textContent = slugOf(artifact.name);
    const time = document.createElement('span');
    time.className = 'time';
    time.textContent = formatTime(artifact.createdUnix ?? artifact.created_unix ?? 0);
    const del = document.createElement('span');
    del.className = 'del';
    del.textContent = '×';
    del.title = t('Удалить результат');
    del.addEventListener('click', async (event) => {
      event.stopPropagation();
      if (!invoke) return;
      if (!del.dataset.armed) {
        del.dataset.armed = '1';
        del.textContent = '?';
        window.setTimeout(() => { delete del.dataset.armed; del.textContent = '×'; }, 2500);
        return;
      }
      try {
        await invoke('delete_artifact', { name: artifact.name });
        if (selectedName === artifact.name) selectedName = null;
        refresh();
      } catch (error) {
        del.textContent = '!';
      }
    });
    button.appendChild(slug);
    button.appendChild(time);
    button.appendChild(del);
    button.addEventListener('click', () => {
      selectedName = artifact.name;
      renderList();
      loadContent();
    });
    listEl.appendChild(button);
  }
}

async function renderPathHeader() {
  try {
    const fullPath = await invoke('artifact_full_path', { name: selectedName });
    const link = document.createElement('a');
    link.className = 'filepath';
    link.textContent = fullPath;
    link.title = t('Открыть в проводнике');
    link.href = '#';
    link.addEventListener('click', (event) => {
      event.preventDefault();
      invoke('open_artifact_in_explorer', { name: selectedName }).catch(() => {});
    });
    contentEl.appendChild(link);
  } catch (_) {
    /* path link is optional; content below still renders */
  }
}

// Copy is strictly click-driven — the viewer never touches the clipboard
// on its own. The honest feedback is the button caption itself.
function copyButtonFor(text) {
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'copy-btn';
  btn.textContent = t('копировать');
  btn.title = t('Скопировать содержимое в буфер обмена');
  btn.addEventListener('click', async () => {
    if (!navigator.clipboard) return;
    try {
      await navigator.clipboard.writeText(text);
      btn.textContent = t('скопировано');
    } catch (_) {
      btn.textContent = t('не вышло');
    }
    window.setTimeout(() => { btn.textContent = t('копировать'); }, 1500);
  });
  return btn;
}

async function loadContent() {
  if (!invoke || !selectedName) return;
  try {
    if (selectedName.endsWith('.png') || selectedName.endsWith('.svg')) {
      const mime = selectedName.endsWith('.png') ? 'image/png' : 'image/svg+xml';
      const b64 = await invoke('read_artifact_binary', { name: selectedName });
      contentEl.textContent = '';
      await renderPathHeader();
      const img = document.createElement('img');
      img.src = `data:${mime};base64,${b64}`;
      img.style.maxWidth = '100%';
      img.style.borderRadius = '8px';
      contentEl.appendChild(img);
      return;
    }
    if (selectedName.endsWith('.wav')) {
      // Мелодия существа — единственный артефакт, который слушают, а не
      // читают. Плеер нативный: WAV льётся напрямую, без кодеков.
      const b64 = await invoke('read_artifact_binary', { name: selectedName });
      contentEl.textContent = '';
      await renderPathHeader();
      const audio = document.createElement('audio');
      audio.controls = true;
      audio.autoplay = true;
      audio.src = `data:audio/wav;base64,${b64}`;
      audio.style.width = '100%';
      contentEl.appendChild(audio);
      return;
    }
    const body = await invoke('read_artifact', { name: selectedName });
    contentEl.textContent = '';
    await renderPathHeader();
    if (selectedName.endsWith('.md')) {
      contentEl.appendChild(copyButtonFor(body));
    }
    const bodyEl = document.createElement('div');
    contentEl.appendChild(bodyEl);
    renderMarkdown(bodyEl, body);
  } catch (error) {
    contentEl.textContent = '';
    const empty = document.createElement('div');
    empty.className = 'empty';
    empty.textContent = (window.I18N ? window.I18N.tp('Не удалось прочитать артефакт: {v0}', {v0: (error)}) : `Не удалось прочитать артефакт: ${error}`);
    contentEl.appendChild(empty);
  }
}

async function refresh() {
  if (!invoke) return;
  try {
    const fresh = await invoke('list_artifact_files');
    const changed = JSON.stringify(fresh) !== JSON.stringify(artifacts);
    artifacts = fresh || [];
    if (!artifacts.length) {
      selectedName = null;
      renderList();
      return;
    }
    if (!selectedName || !artifacts.some((entry) => entry.name === selectedName)) {
      selectedName = artifacts[0].name;
      renderList();
      loadContent();
      return;
    }
    if (changed) {
      renderList();
    }
  } catch (_) {
    /* viewer tolerates transient backend errors silently */
  }
}

const closeBtn = document.getElementById('closeBtn');
if (closeBtn) {
  closeBtn.addEventListener('click', () => {
    if (invoke) {
      invoke('close_child_window').catch(() => {});
    } else {
      window.close();
    }
  });
}

async function refreshVisible() {
  // The viewer window is hidden rather than closed — polling the artifact
  // list for an invisible window wastes IPC on scans nobody sees.
  if (document.hidden) return;
  await refresh();
}

refresh();
setInterval(refreshVisible, 2000);
document.addEventListener('visibilitychange', () => {
  if (!document.hidden) refresh();
});
window.addEventListener('focus', () => refresh());

// Viewing the viewer marks artifacts as seen — the creature leaves the
// result-ready mode once the user has actually looked. The window is
// hidden/shown rather than recreated, so this must fire on every focus,
// not just on load.
function markSeen() {
  if (invoke) invoke('mark_artifacts_seen').catch(() => {});
}
window.addEventListener('focus', markSeen);
markSeen();
