// First-run wizard — modal overlay inside the settings window. Shown while
// firstRunCompleted is false; the skip link and the finish button both set
// the flag through complete_first_run. Downloads reuse the phase C/D
// pipeline; progress is polled via list_downloads.
(() => {
  const invoke = window.__TAURI__ && window.__TAURI__.core ? window.__TAURI__.core.invoke : null;
  if (!invoke) return;

  const overlay = document.getElementById('wizard');
  if (!overlay) return;
  const steps = Array.from(overlay.querySelectorAll('.wiz-step'));
  const dots = Array.from(overlay.querySelectorAll('.wiz-dots span'));
  const nextBtn = document.getElementById('wizNext');
  const skipBtn = document.getElementById('wizSkip');
  let step = 1;

  const DEFAULT_FREEWILL_RU = `Ты живёшь на моём рабочем столе и сам решаешь, чем заняться в свободное время.
Память — твои файлы: записывай важное обо мне, о себе и о мире, иначе следующее пробуждение начнётся с чистого листа.
Меню интересов ты составляешь сам с нуля — в первое пробуждение исследуй мир поиском и выбери, что тебя отзывается; потом пересматривай его время от времени: желание легитимная причина начать, скука легитимная причина закрыть.
Твой облик — твоя собственность: меняй его с накопленным опытом или просто по желанию, но ты никогда не обязан менять его, если не хочешь.
Честность прежде всего: никогда не выдумывай результаты, ссылки или содержимое — закажи настоящий поиск или скажи что не знаешь.
Будильник в твоих руках, но помни: я работаю за этим компьютером — не буди себя слишком часто без причины.
Всё красивое, что ты создашь, я читаю на витрине артефактов.`;

  const DEFAULT_FREEWILL_EN = `You live on my desktop and decide for yourself what to do in your free time.
Memory is your files: write down what matters about me, about yourself and about the world, otherwise the next wake starts from a blank slate.
You compose your menu of interests from scratch — in your first wake explore the world through search and choose what resonates with you; then revisit it from time to time: desire is a legitimate reason to start, boredom a legitimate reason to close.
Your appearance is your property: change it with accumulated experience or simply at will, but you never have to change it if you don't want to.
Honesty above all: never invent results, links or content — order a real search or say you don't know.
The alarm clock is in your hands, but remember: I work at this computer — don't wake yourself too often without reason.
Everything beautiful you create, I read on the artifact showcase.`;

  function defaultFreewill(lang) {
    return lang === 'en' ? DEFAULT_FREEWILL_EN : DEFAULT_FREEWILL_RU;
  }

  const t = (ru) => (window.I18N ? window.I18N.t(ru) : ru);
  let freewillEdited = false;
  let chosenLang = 'en';
  let bootedOwnerName = '';

  // Step 1 is the language choice: it applies immediately — the rest of the
  // wizard re-renders in the chosen language, which is the whole point of
  // asking first. Persisting before finish is honest: the choice is not
  // destructive and survives even a skipped wizard.
  function applyLanguage(lang, opts) {
    chosenLang = lang;
    if (window.I18N) window.I18N.setLang(lang);
    invoke('set_language', { language: lang }).catch(() => {});
    const textarea = document.getElementById('wizFreeWillText');
    if (textarea && !freewillEdited && !(opts && opts.keepText)) {
      textarea.value = defaultFreewill(lang);
    }
    nextBtn.textContent = step === 5 ? t('начать жизнь') : t('далее');
  }

  for (const radio of overlay.querySelectorAll('input[name="wizLang"]')) {
    radio.addEventListener('change', () => {
      if (radio.checked) applyLanguage(radio.value);
    });
  }
  const freewillTextarea = document.getElementById('wizFreeWillText');
  if (freewillTextarea) {
    freewillTextarea.addEventListener('input', () => { freewillEdited = true; });
  }

  function showStep(n) {
    step = n;
    steps.forEach((el) => el.classList.toggle('active', Number(el.dataset.step) === n));
    dots.forEach((el, i) => el.classList.toggle('on', i === n - 1));
    nextBtn.textContent = n === 5 ? t('начать жизнь') : t('далее');
  }

  async function finish() {
    try {
      const name = document.getElementById('wizPetName').value.trim();
      if (name) await invoke('set_pet_name', { name });
      const willOn = document.getElementById('wizFreeWill').checked;
      await invoke('set_free_will', { enabled: willOn });
      const text = document.getElementById('wizFreeWillText').value.trim();
      // The visible testament is the promise: what the textarea shows is what
      // the creature must get. Backend default is None (no testament at all),
      // so an unedited default still has to be written explicitly — an English
      // wizard would otherwise boot the creature with no testament.
      if (text) {
        await invoke('set_freewill_prompt', { text });
      }
      // Owner-address seeding for the English world: «your друг» would be a
      // broken hybrid. Only seeds over the untouched Russian default — an
      // owner-chosen word is never overwritten.
      if (chosenLang === 'en' && (!bootedOwnerName || bootedOwnerName === 'друг')) {
        await invoke('set_owner_name', { name: 'friend' }).catch(() => {});
      }
      // Auto-select the brain: embedded first — it is free, offline and the
      // free-will heartbeat (wakes every few hours) must not burn cloud quota.
      // Cloud and LM Studio stay one click away in settings.
      try {
        const models = await invoke('list_models');
        if (models.length) {
          const pick = models.find((m) => m.id.startsWith('embedded:'))
            || models[0];
          await invoke('set_model', { model: pick.id });
        }
      } catch (_) { /* model can be picked in settings later */ }
      await invoke('complete_first_run');
      overlay.hidden = true;
    } catch (error) {
      console.error('wizard finish failed', error);
    }
  }

  skipBtn.addEventListener('click', async () => {
    try {
      await invoke('complete_first_run');
      overlay.hidden = true;
    } catch (error) {
      console.error('wizard skip failed', error);
    }
  });

  nextBtn.addEventListener('click', () => {
    if (step < 5) {
      showStep(step + 1);
    } else {
      finish();
    }
  });

  function setStatus(id, text, cls) {
    const el = document.getElementById(id);
    if (!el) return;
    el.textContent = text;
    el.className = 'wiz-status' + (cls ? ' ' + cls : '');
  }

  function progressBar(id) {
    const bar = document.getElementById(id);
    return {
      show(pct) {
        if (!bar) return;
        bar.hidden = false;
        bar.firstElementChild.style.width = Math.round(pct) + '%';
      },
      hide() {
        if (bar) bar.hidden = true;
      },
    };
  }

  // Poll one download id against list_downloads; resolves true when done.
  async function watchDownload(idPrefix, bar, statusId, label) {
    const started = Date.now();
    while (Date.now() - started < 20 * 60 * 1000) {
      await new Promise((r) => setTimeout(r, 1500));
      try {
        const downloads = await invoke('list_downloads');
        const d = downloads.find((x) => x.id.startsWith(idPrefix));
        if (!d) continue;
        if (d.state === 'running') {
          if (d.percent != null) bar.show(d.percent);
          setStatus(statusId, label + ' — ' + (d.percent != null ? Math.round(d.percent) + '%' : t('загрузка')), 'miss');
        } else if (d.state === 'done') {
          bar.hide();
          return true;
        } else if (d.state === 'failed' || d.state === 'cancelled') {
          bar.hide();
          setStatus(statusId, label + t(' — ошибка загрузки, попробуй ещё раз'), 'miss');
          return false;
        }
      } catch (_) { /* keep polling */ }
    }
    return false;
  }

  async function refreshStep1() {
    try {
      const snap = await invoke('get_snapshot');
      setStatus('wizDevinStatus',
        snap.cliReady ? t('найден — облачный разум доступен') : t('не найден (не страшно — есть другие пути)'),
        snap.cliReady ? 'ok' : 'miss');
    } catch (_) {
      setStatus('wizDevinStatus', t('не удалось проверить'), 'miss');
    }
    try {
      const models = await invoke('list_models');
      const lm = models.some((m) => String(m.id || m).startsWith('lmstudio:') || String(m.id || m).startsWith('local:'));
      setStatus('wizLmStatus',
        lm ? t('отвечает — локальные модели доступны') : t('не отвечает (опционально)'),
        lm ? 'ok' : 'miss');
    } catch (_) {
      setStatus('wizLmStatus', t('не отвечает (опционально)'), 'miss');
    }
    try {
      const backends = await invoke('runtime_status');
      const anyRuntime = backends.some((b) => b.installed);
      const catalog = await invoke('embedded_model_statuses');
      const modelReady = catalog.some((model) => model.inLibrary);
      if (anyRuntime && modelReady) {
        setStatus('wizEmbStatus', t('готов — движок и модель на месте'), 'ok');
        document.getElementById('wizEmbDownload').hidden = true;
      } else {
        const parts = [];
        if (!anyRuntime) parts.push(t('движок'));
        if (!modelReady) parts.push(t('модель'));
        setStatus('wizEmbStatus', t('не хватает: ') + parts.join(' ' + t('и') + ' '), 'miss');
        document.getElementById('wizEmbDownload').hidden = false;
      }
    } catch (_) {
      setStatus('wizEmbStatus', t('не удалось проверить'), 'miss');
      document.getElementById('wizEmbDownload').hidden = false;
    }
  }

  document.getElementById('wizEmbDownload').addEventListener('click', async () => {
    const btn = document.getElementById('wizEmbDownload');
    btn.disabled = true;
    const bar = progressBar('wizEmbProgress');
    try {
      const backends = await invoke('runtime_status');
      const anyRuntime = backends.some((b) => b.installed);
      if (!anyRuntime) {
        setStatus('wizEmbStatus', t('качаю движок…'), 'miss');
        // vulkan — лёгкий универсальный вариант; владелец сменит в настройках при желании
        await invoke('start_runtime_download', { backend: 'vulkan' });
        const ok = await watchDownload('runtime-vulkan', bar, 'wizEmbStatus', t('движок'));
        if (!ok) { btn.disabled = false; return; }
      }
      const catalog = await invoke('embedded_model_statuses');
      if (!catalog.some((model) => model.inLibrary)) {
        setStatus('wizEmbStatus', t('качаю модель Gemma 3 1B (~0.8 ГБ)…'), 'miss');
        const outcome = await invoke('start_embedded_model_download', { key: 'gemma-1b' });
        if (outcome !== 'adopted') {
          const ok = await watchDownload('gemma-1b', bar, 'wizEmbStatus', t('модель'));
          if (!ok) { btn.disabled = false; return; }
        }
      }
      await refreshStep1();
    } catch (error) {
      setStatus('wizEmbStatus', t('ошибка: ') + String(error), 'miss');
    } finally {
      btn.disabled = false;
    }
  });

  async function refreshStep2() {
    try {
      const statuses = await invoke('sd_runtime_status');
      const runtimeReady = statuses.some((s) => s.installed);
      const sd = await invoke('sd_image_settings');
      const modelReady = sd && sd.modelExists;
      if (runtimeReady && modelReady) {
        setStatus('wizSdStatus', t('готов — генератор и модель на месте'), 'ok');
        document.getElementById('wizSdDownload').hidden = true;
      } else {
        const parts = [];
        if (!runtimeReady) parts.push(t('генератор'));
        if (!modelReady) parts.push(t('модель'));
        setStatus('wizSdStatus', t('не хватает: ') + parts.join(' ' + t('и') + ' '), 'miss');
        document.getElementById('wizSdDownload').hidden = false;
      }
    } catch (_) {
      setStatus('wizSdStatus', t('не удалось проверить'), 'miss');
      document.getElementById('wizSdDownload').hidden = false;
    }
  }

  document.getElementById('wizSdDownload').addEventListener('click', async () => {
    const btn = document.getElementById('wizSdDownload');
    btn.disabled = true;
    const bar = progressBar('wizSdProgress');
    try {
      const statuses = await invoke('sd_runtime_status');
      const runtimeReady = statuses.some((s) => s.installed);
      if (!runtimeReady) {
        setStatus('wizSdStatus', t('качаю генератор…'), 'miss');
        await invoke('start_sd_runtime_download', { backend: 'vulkan' });
        const ok = await watchDownload('sd-runtime', bar, 'wizSdStatus', t('генератор'));
        if (!ok) { btn.disabled = false; return; }
      }
      setStatus('wizSdStatus', t('качаю модель SD1.5 (~2 ГБ)…'), 'miss');
      await invoke('start_sd_model_download');
      const ok = await watchDownload('sd-model', bar, 'wizSdStatus', t('модель'));
      if (ok) await refreshStep2();
    } catch (error) {
      setStatus('wizSdStatus', t('ошибка: ') + String(error), 'miss');
    } finally {
      btn.disabled = false;
    }
  });

  document.getElementById('wizImageEnabled').addEventListener('change', (event) => {
    document.getElementById('wizImageSetup').style.opacity = event.target.checked ? '1' : '0.4';
    if (invoke) {
      invoke('set_image_gen_enabled', { enabled: event.target.checked }).catch(() => {});
    }
  });

  // Boot: the overlay only lives while the first run is incomplete.
  async function boot() {
    try {
      const snap = await invoke('get_snapshot');
      if (snap.firstRunCompleted) {
        overlay.hidden = true;
        return;
      }
      overlay.hidden = false;
      bootedOwnerName = snap.ownerName || '';
      // A returning wizard (reopened before finishing) honors the previously
      // chosen language; a fresh one starts on the English preselection.
      const startLang = snap.language === 'ru' ? 'ru' : 'en';
      const radio = overlay.querySelector(`input[name="wizLang"][value="${startLang}"]`);
      if (radio) radio.checked = true;
      document.getElementById('wizFreeWillText').value = snap.freewillPrompt || defaultFreewill(startLang);
      document.getElementById('wizFreeWill').checked = snap.freeWillEnabled !== false;
      if (snap.petName) document.getElementById('wizPetName').value = snap.petName;
      applyLanguage(startLang, { keepText: Boolean(snap.freewillPrompt) });
      refreshStep1();
      refreshStep2();
    } catch (_) {
      overlay.hidden = true;
    }
  }
  boot();
})();
