const invoke = window.__TAURI__?.core?.invoke;
if (window.I18N) window.I18N.init();
const t = (ru) => (window.I18N ? window.I18N.t(ru) : ru);
const contentEl = document.getElementById('content');

async function refreshProgress() {
  if (!invoke) return;
  try {
    const text = await invoke('read_deep_progress');
    contentEl.classList.remove('empty');
    contentEl.textContent = text;
  } catch (error) {
    contentEl.classList.add('empty');
    contentEl.textContent = error?.toString?.() || t('progress.md пока недоступен');
  }
}

document.getElementById('close')?.addEventListener('click', () => {
  if (invoke) {
    invoke('close_child_window').catch(() => {});
  } else {
    window.close();
  }
});

refreshProgress();
window.setInterval(refreshProgress, 2000);
