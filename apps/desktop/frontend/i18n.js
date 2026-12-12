// i18n.js — product language for the Devatar UI (ses47).
// gettext-style: the Russian source text IS the key, missing entries fall
// back to Russian honestly. Lookup normalizes whitespace, so HTML written
// across several indented lines still matches one dictionary entry.
window.I18N = (() => {
  let lang = 'ru';

  function norm(s) {
    return (s || '').replace(/\s+/g, ' ').trim();
  }

  const EN = {
    // ===== settings.html — chrome and panes =====
    'Devatar — настройки': 'Devatar — settings',
    'Настройки Devatar': 'Devatar settings',
    'Питомец': 'Pet',
    'Общее': 'General',
    'облачный разум — модели swe/claude из подписки': 'cloud brain — swe/claude models from your subscription',
    'Облачная модель для передачи задач': 'Cloud model for handoffs',
    'старший разум для кнопки «передать в облако» — не меняет основную модель питомца; пусто — умолчание CLI': 'the senior brain behind the "hand off to cloud" button — does not change the pet\'s main model; empty = CLI default',
    'по умолчанию (CLI)': 'default (CLI)',
    'Только бесплатные модели': 'Free models only',
    'фильтр выпадающих списков Devin CLI на виджете и для облачной передачи': 'filters the Devin CLI dropdowns on the widget and for cloud handoff',
    'локальный сервер моделей — адрес ниже': 'local model server — address below',
    'Адрес LM Studio': 'LM Studio address',
    'обычно http://localhost:1234 — применяется сразу': 'usually http://localhost:1234 — applies immediately',
    'Встроенный разум (llama.cpp)': 'Embedded brain (llama.cpp)',
    'свой сервер с GGUF-моделями из библиотеки': 'own server with GGUF models from the library',
    'Видеокарта': 'Graphics card',
    'определение…': 'detecting…',
    'Движок встроенного разума (llama.cpp)': 'Embedded brain engine (llama.cpp)',
    'Бэкенд': 'Backend',
    'авто — лучший из установленных: cuda → vulkan → cpu; cpu = без GPU': 'auto — best of the installed: cuda → vulkan → cpu; cpu = no GPU',
    'авто': 'auto',
    'Модели встроенного разума': 'Embedded brain models',
    'Скачиваются в папку библиотеки и сами попадают в список моделей. Если файл уже лежит внутри библиотеки, он будет проверен и добавлен без скачивания.': 'Downloaded into the library folder and added to the model list automatically. If the file already sits inside the library, it is verified and added without downloading.',
    'Размер контекста': 'Context size',
    'пусто — умолчание 6144; больше контекст = больше видеопамяти': 'empty = default 6144; more context = more video memory',
    'применить': 'apply',
    'Библиотека GGUF-моделей': 'GGUF model library',
    'Папка моделей': 'Models folder',
    'сюда качаются новые модели, отсюда сканируются имеющиеся': 'new models download here, existing ones are scanned from here',
    'выбрать…': 'choose…',
    'сканировать папку': 'scan folder',
    'добавить файл модели…': 'add model file…',
    'генерация изображений': 'image generation',
    'выключено — существо честно откажется рисовать, без вранья': 'off — the creature honestly refuses to draw, no lying',
    'использовать GPU': 'use GPU',
    'выключено — cpu-бэкенд, медленно но без видеокарты': 'off — cpu backend, slow but no graphics card needed',
    'Размер картинки': 'Image size',
    'больше холст — кратно больше памяти и времени; модели 512 портятся на 1024': 'bigger canvas — multiply more memory and time; 512 models degrade at 1024',
    'Движок генерации (stable-diffusion.cpp)': 'Generation engine (stable-diffusion.cpp)',
    'vulkan — лёгкий, работает на NVIDIA и не только; cuda — тяжёлый (~950 МБ), самый быстрый на NVIDIA': 'vulkan — light, works on NVIDIA and others; cuda — heavy (~950 MB), fastest on NVIDIA',
    'Модель диффузии': 'Diffusion model',
    'проверенная лёгкая модель, скачивается в библиотеку': 'proven light model, downloads into the library',
    'скачать': 'download',
    'Свободная воля': 'Free will',
    'Своя строка воли': 'Your own line of will',
    'необязательный текст, который дом добавит к свободной воле существа в каждом пробуждении — ваше слово о том, как ему жить своё свободное время; до 4000 символов, пустое — без добавления': 'optional text the house adds to the creature\'s free will in every awakening — your word on how it should live its free time; up to 4000 characters, empty means no addition',
    'например: больше музыки и натурных заметок': 'for example: more music and nature notes',
    'строка воли применена': 'line of will applied',
    'разрешить самопробуждения по будильнику, который ставит само существо': 'allow self-wake-ups on the alarm the creature sets itself',
    'Руки питомца (exec)': 'Pet\'s hands (exec)',
    'разрешить выполнение команд в мастерской сильным разумам из LM Studio; встроенные малые модели не получают exec никогда — команда наследует права пользователя': 'allow command execution in the workshop for strong LM Studio minds; small embedded models never get exec — commands inherit user rights',
    'MCP для встроенного разума': 'MCP for the embedded brain',
    'эксперимент: разрешить встроенной модели вызывать MCP-серверы из списка ниже; список — только ваши руки, существо изменить его не может': 'experiment: let the embedded model call MCP servers from the list below; the list is your hands only — the creature cannot change it',
    'MCP-серверы': 'MCP servers',
    'внешние инструменты существа: включённые серверы запускаются на время пробуждения, их инструменты появляются в грамматике как mcp_<сервер>_<инструмент>. Разум LM Studio получает их после проверки способности, встроенный — только с галочкой выше. Облачный разум настраивается отдельно — через Devin CLI (devin mcp add), этот список его не касается.': 'the creature\'s external tools: enabled servers launch for the duration of a wake, their tools appear in the grammar as mcp_<server>_<tool>. The LM Studio mind gets them after a capability probe, the embedded one — only with the checkbox above. The cloud mind is configured separately — through Devin CLI (devin mcp add); this list does not concern it.',
    'Имя': 'Name',
    'латиница/цифры — становится префиксом инструментов; кириллица в grammar не выражается': 'latin/digits — becomes the tool prefix; Cyrillic cannot be expressed in the grammar',
    'Команда': 'Command',
    'исполняемый файл сервера — например npx или путь к exe': 'server executable — e.g. npx or a path to an exe',
    'Аргументы': 'Arguments',
    'по одному на строку — пробелы внутри аргумента честны': 'one per line — spaces inside an argument are honest',
    'Разрешённые инструменты': 'Allowed tools',
    'оригинальные имена через запятую; пусто — всё, что сервер предлагает': 'original names comma-separated; empty = everything the server offers',
    'Включён': 'Enabled',
    'выключенный сервер хранится в списке, но не запускается': 'a disabled server stays in the list but does not launch',
    'отмена': 'cancel',
    'сохранить сервер': 'save server',
    'серверов нет — дверь инертна до первой записи': 'no servers — the door is inert until the first entry',
    'добавить сервер': 'add server',
    'Проектные корни': 'Project roots',
    'папки, которые глубина существа может читать — только чтение: редактировать проект существо не может никогда, это абсолютная стена': 'folders the creature\'s depth may read — read-only: the creature can never edit the project, that is an absolute wall',
    'обзор…': 'browse…',
    'добавить корень': 'add root',
    'Показ артефактов (облако)': 'Artifact showcase (cloud)',
    'разрешить облачному разуму самостоятельно открывать свои артефакты в системных окнах на вашем экране — видимый, но обратимый эффект': 'let the cloud mind open its artifacts in system windows on your screen by itself — a visible but reversible effect',
    'Уведомления Windows': 'Windows notifications',
    'системные toast-уведомления о событиях дома: напоминания существа, завершение глубины, готовые картинки и мелодии': 'system toast notifications about house events: creature reminders, depth completion, finished pictures and melodies',
    'Имя питомца': 'Pet name',
    'в трее и в самоощущении существа; пусто — Devatar': 'in the tray and in the creature\'s self-sense; empty = Devatar',
    'Обращение': 'Owner address',
    'как существо называет вас в своём мире; пусто — друг': 'how the creature calls you in its world; empty = friend',
    'Облик': 'Appearance',
    'откат последней перерисовки или полный сброс к базовому существу': 'roll back the last redraw or reset fully to the base creature',
    'вернуть прошлый облик': 'restore previous appearance',
    'сбросить к базовому': 'reset to base',
    'Глубина — длинная форма жизни': 'Depth — the long form of life',
    'существо может само подать заявку на долгую автономную сессию (часы). В рамках бюджета дом принимает решение сам, без клика; вы можете остановить глубину в любой момент.': 'the creature may file a request for a long autonomous session (hours) by itself. Within budget the house decides on its own, no click; you can stop the depth at any moment.',
    'Разрешить глубину': 'Allow depth',
    'дверь открыта — заявки существа принимаются в рамках бюджета': 'door open — creature requests are accepted within budget',
    'Потолок одной сессии, минут': 'Single session cap, minutes',
    '5–240, дом сам остановит сессию по стеновым часам': '5–240, the house stops the session by wall clock',
    'Сессий в неделю, не более': 'Sessions per week, at most',
    '1–14 — защита и кошелька, и короткой формы': '1–14 — protects both the wallet and the short form',
    'Разрыв между сессиями, часов': 'Gap between sessions, hours',
    'минимум–максимум, 1–336; дом бросает честный жребий в рамках': 'minimum–maximum, 1–336; the house casts an honest lot within the bounds',
    'Разрыв продолжения, часов': 'Continuation gap, hours',
    '1–24; если сессия оборвалась по стеновым часам или без итога, но чекпоинты живы — следующая заявка может пройти раньше обычного разрыва': '1–24; if a session broke against the wall clock or ended without a final but checkpoints live on, the next request may pass earlier than the ordinary gap',
    'Расход за последние 7 дней': 'Spend over the last 7 days',
    'применить рамки': 'apply bounds',
    'Мозг': 'Brain',
    'остановить серверы и АРХИВИРОВАТЬ разум — память, дневник, интересы. Питомец проснётся с нулевой памятью; архив сохранится в mailbox/brain_archive.': 'stop the servers and ARCHIVE the brain — memory, journal, interests. The pet wakes with zero memory; the archive is kept in mailbox/brain_archive.',
    'перезапустить мозг (сброс памяти)': 'restart brain (memory reset)',
    'Папка витрины': 'Showcase folder',
    'выбрать': 'choose',
    'по умолчанию': 'default',
    'перенести артефакты': 'move artifacts',
    'Мастерская питомца': 'Pet\'s workshop',
    'песочница — единственное место, где существо перезаписывает и удаляет файлы': 'sandbox — the only place where the creature overwrites and deletes files',
    'Папка заметок': 'Notes folder',
    'не задана — поиск по заметкам выключен; если выбрать, питомец сможет искать по .md/.txt файлам (только чтение, изменить он их не может)': 'unset — notes search is off; if chosen, the pet can search .md/.txt files (read-only, it cannot change them)',
    'выключить': 'disable',
    'Язык интерфейса': 'Interface language',
    'применяется к окнам сразу; мир существа переключается следом — с новых пробуждений': 'applies to windows immediately; the creature\'s world follows — from new wakes',
    'Зарегистрировать аккаунт (включая бесплатный) и скачать ПО можно по адресу': 'Register an account (including the free tier) and download the app at',
    'Закрыть': 'Close',
    // ===== index.html — the widget =====
    'сплю': 'asleep',
    'воля': 'will',
    'Я здесь. Напиши — я проснусь и отвечу.': 'I am here. Write — I will wake and answer.',
    'результат': 'result',
    'передать в облако': 'hand off to cloud',
    'смотреть': 'watch',
    'вернуть': 'return',
    'скрыть': 'hide',
    'сказать…': 'say…',
    'Скопировать ответ в буфер обмена': 'Copy reply to clipboard',
    'Открыть окно с полным результатом': 'Open the full-result window',
    'Передать задачу облачному разуму — один раз, выбранная модель не меняется': 'Hand the task to the cloud brain — one-shot, the chosen model does not change',
    'Скрыть предложение': 'Dismiss the offer',
    'Смотреть живой progress.md глубины': 'Watch the depth\'s live progress.md',
    'Стоп-кран: остановить глубину немедленно': 'Stop valve: halt the depth immediately',
    'Отменить заявку на глубину': 'Cancel the depth request',
    'Прикрепить файл': 'Attach a file',
    'Вставить текст из буфера обмена': 'Paste text from clipboard',
    'Модель Аватара': 'Avatar model',
    'Настройки': 'Settings',
    'Скрыть в tray': 'Hide to tray',
    // ===== deep-progress.html / artifact.html =====
    'Devatar — глубина': 'Devatar — depth',
    'глубина — живой прогресс': 'depth — live progress',
    'progress.md · хвост файла': 'progress.md · file tail',
    'загружаю…': 'loading…',
    'Devatar — результат': 'Devatar — result',
    'Результаты существа': 'The creature\'s results',
    'Артефактов пока нет.': 'No artifacts yet.',
    'Когда существо найдёт что-то объёмное — оно появится здесь.': 'When the creature finds something sizeable, it will appear here.',
    // ===== wizard =====
    'Разум питомца': 'The pet\'s brain',
    'питомцу нужен хотя бы один работающий разум — проверяю что есть': 'the pet needs at least one working brain — checking what is available',
    'проверка…': 'checking…',
    'Встроенный разум': 'Embedded brain',
    'Встроенный разум — самый простой путь: скачается движок (~30 МБ) и стартовая модель Gemma 3 1B (~0.8 ГБ), работает без интернета и настройки. Более сильную Gemma 3n E4B (~4 ГБ) можно выбрать потом в настройках. Devin CLI и LM Studio подхватываются сами, если установлены — ставятся отдельно (devin.ai / lmstudio.ai), после установки перезапусти виджет.': 'The embedded brain is the simplest path: the engine (~30 MB) and the starter model Gemma 3 1B (~0.8 GB) will download, works offline with zero setup. The stronger Gemma 3n E4B (~4 GB) can be picked later in settings. Devin CLI and LM Studio are picked up automatically if installed — they are installed separately (devin.ai / lmstudio.ai); restart the widget after installing.',
    'Картинки': 'Pictures',
    'питомец умеет рисовать настоящие изображения, если поставить генератор': 'the pet can draw real images if you install the generator',
    'включить генерацию изображений': 'enable image generation',
    'Генератор и модель': 'Generator and model',
    'Можно пропустить — картинки включатся потом в настройках в любой момент.': 'You can skip — pictures can be enabled later in settings at any time.',
    'существо будет знать своё имя — оно попадёт в трей и в его самоощущение': 'the creature will know its name — it goes into the tray and into its self-sense',
    'Можно оставить пустым — тогда он Devatar. Переименовать можно всегда.': 'You can leave it empty — then it is Devatar. Renaming is always possible.',
    'питомец может сам просыпаться и жить своей жизнью между вашими разговорами': 'the pet can wake up by itself and live its own life between your conversations',
    'разрешить свободную волю': 'allow free will',
    'Завещание питомцу — редактируемый текст, который он получит при каждом пробуждении:': 'The testament to the pet — an editable text it receives at every wake:',
    'пропустить всё — разберусь сам': 'skip everything — I will figure it out myself',
    'далее': 'next',
    'начать жизнь': 'begin life',
    'назад': 'back',
    'Язык / Language': 'Language / Язык',
    'выбери язык продукта — интерфейс и мир существа': 'choose the product language — interface and the creature\'s world',
    // ===== dynamic JS strings =====
    'готово': 'done',
    'отменено': 'cancelled',
    'загрузка': 'downloading',
    'проверка контрольной суммы': 'verifying checksum',
    'распаковка': 'unpacking',
    'установлен': 'installed',
    'установлена': 'installed',
    'установлена и активна': 'installed and active',
    'сканирую…': 'scanning…',
    'включён': 'enabled',
    'выключен': 'disabled',
    'встроенный разум': 'embedded brain',
    'воля разрешена': 'free will allowed',
    'воля выключена': 'free will off',
    'файл найден': 'file found',
    'уже в библиотеке': 'already in the library',
    'МБ': 'MB',
    'Vulkan есть': 'Vulkan present',
    'Vulkan не найден': 'Vulkan not found',
    'рекомендуется': 'recommended',
    'выбрать активной': 'make active',
    'добавить в библиотеку': 'add to library',
    'страница модели': 'model page',
    'проверяю файл…': 'checking the file…',
    'сканируется…': 'scanning…',
    'скачивается…': 'downloading…',
    'адрес LM Studio сохранён': 'LM Studio address saved',
    'папка моделей сохранена': 'models folder saved',
    'жив и подключён': 'alive and connected',
    'не найден (не страшно — есть встроенный разум)': 'not found (no problem — the embedded brain exists)',
    'запущен и отвечает': 'running and responding',
    'не обнаружен (устанавливается отдельно)': 'not detected (installed separately)',
    ' — cuda-вариант доступен': ' — cuda build available',
    ' — старше требуемой 12.4, обнови драйвер или выбери Vulkan': ' — older than required 12.4, update the driver or choose Vulkan',
    '<div class="hint">gguf-файлов не найдено</div>': '<div class="hint">no gguf files found</div>',
    '<div class="hint">библиотека пуста — скачай Gemma или добавь свои gguf</div>': '<div class="hint">library empty — download Gemma or add your own gguf</div>',
    '<div class="hint">сканирую…</div>': '<div class="hint">scanning…</div>',
    '<option value="">по умолчанию (CLI)</option>': '<option value="">default (CLI)</option>',
    '<span class="rec">рекомендуется</span>': '<span class="rec">recommended</span>',
    'CUDA не обнаружена (nvidia-smi молчит)': 'CUDA not detected (nvidia-smi is silent)',
    'Devin CLI найден, но вход ещё не подтверждён.': 'Devin CLI found, but sign-in is not confirmed yet.',
    'Devin CLI не подключён — сохранённая облачная модель показана как недоступная, но не сброшена': 'Devin CLI not connected — the saved cloud model is shown as unavailable but not reset',
    'Devin CLI пока не найден. Установи его и войди — я подожду здесь.': 'Devin CLI not found yet. Install it and sign in — I will wait here.',
    'GPU для диффузии включён': 'GPU for diffusion enabled',
    'LM Studio — локально': 'LM Studio — local',
    'MCP разрешён встроенному разуму': 'MCP allowed for the embedded brain',
    'MCP скрыт от встроенного разума': 'MCP hidden from the embedded brain',
    'progress.md пока недоступен': 'progress.md not available yet',
    'Буфер обмена недоступен в этом окне.': 'Clipboard unavailable in this window.',
    'В буфере обмена нет текста.': 'No text in the clipboard.',
    'Встроенные': 'Embedded',
    'Встроенные — свой сервер': 'Embedded — own server',
    'Выбери папку витрины артефактов': 'Choose the artifact showcase folder',
    'Открыть в проводнике': 'Open in explorer',
    'Плоды — результаты существа. Нажми, чтобы открыть.': 'Fruits — the creature results. Click to open.',
    'Разум будет архивирован, а питомец проснётся с НУЛЕВОЙ памятью — без дневника, заметок и интересов. Личность начнётся заново. Продолжить?': 'The brain will be archived and the pet will wake with ZERO memory — no journal, no notes, no interests. The personality starts over. Continue?',
    'Сбросить облик к базовому существу? Архив версий сохранится — откат всё ещё возможен.': 'Reset the appearance to the base creature? The version archive is kept — rollback is still possible.',
    'Скопировать содержимое в буфер обмена': 'Copy contents to clipboard',
    'Удалить результат': 'Delete result',
    'Файл больше 8 МиБ — такой не пронести.': 'File is over 8 MiB — cannot carry that one.',
    'активна': 'active',
    'бужусь': 'waking',
    'введите путь или выберите папку обзором': 'enter a path or choose a folder via browse',
    'везде, но медленно': 'everywhere, but slow',
    'витрина возвращена к расположению по умолчанию — перезагрузи настройки для пути': 'showcase returned to the default location — reload settings for the path',
    'включён — запускается на время пробуждений': 'enabled — launches for the duration of wakes',
    'все выбранные уже были в библиотеке': 'all selected were already in the library',
    'все инструменты сервера': 'all server tools',
    'генерация включена': 'generation enabled',
    'генерация выключена — существо будет честно отказывать': 'generation off — the creature will honestly refuse',
    'глубина выключена': 'depth off',
    'глубина разрешена — дверь открыта': 'depth allowed — door open',
    'диффузия на CPU — медленно': 'diffusion on CPU — slow',
    'добавить выбранные в библиотеку': 'add selected to the library',
    'драйвер старше 12.4 — обнови драйвер или выбери Vulkan': 'driver older than 12.4 — update the driver or choose Vulkan',
    'единственный вариант на этой машине': 'the only option on this machine',
    'загрузить': 'download',
    'изменить': 'change',
    'имя сохранено — трей и самоощущение обновятся': 'name saved — tray and self-sense will update',
    'контекст — умолчание 6144': 'context — default 6144',
    'копировать': 'copy',
    'лёгкий, работает почти везде': 'light, works almost everywhere',
    'модель не выбрана': 'no model chosen',
    'мозг перезапущен: ': 'brain restarted: ',
    'не вышло': 'failed',
    'не удалось открыть прогресс глубины': 'could not open the depth progress',
    'неизвестная': 'unknown',
    'новый сервер': 'new server',
    'нужна NVIDIA с CUDA — на этой машине не обнаружена': 'needs NVIDIA with CUDA — not detected on this machine',
    'облако может показывать артефакты в окнах': 'cloud may show artifacts in windows',
    'облачная модель — умолчание CLI': 'cloud model — CLI default',
    'облик сброшен к базовому': 'appearance reset to base',
    'обращение сохранено': 'owner address saved',
    'ок': 'ok',
    'папка сохранена': 'folder saved',
    'показ артефактов выключен': 'artifact showcase off',
    'прошлый облик возвращён': 'previous appearance restored',
    'путь к модели сохранён': 'model path saved',
    'рамки глубины применены': 'depth bounds applied',
    'рекомендуется для вашей карты — самый быстрый, но тяжёлый': 'recommended for your card — fastest, but heavy',
    'рекомендуется — лёгкий, работает на любой современной GPU': 'recommended — light, works on any modern GPU',
    'руки разрешены сильным разумам': 'hands allowed for strong minds',
    'руки скрыты': 'hands hidden',
    'сейчас недоступна': 'currently unavailable',
    'скопировано': 'copied',
    'скрыта фильтром платных': 'hidden by the paid filter',
    'список пуст — глубина не видит ни одного проекта, дверь честно закрыта': 'list empty — depth sees no project, door honestly closed',
    'тихо': 'quiet',
    'уведомления Windows включены': 'Windows notifications on',
    'уведомления выключены': 'notifications off',
    'окна переключаются сразу; существо заговорит на новом языке после перерождения — память и личность рождаются на старте разума и держат один язык всю жизнь': 'windows switch immediately; the creature will speak the new language after a rebirth — memory and personality are born when the brain starts and keep one language for the whole life',
    'существо ещё не родилось — язык воплощения выберется при первом пробуждении': 'the creature is not born yet — the incarnation language is chosen at the first wake',
    'сейчас существо говорит: {x} — до конца этой жизни': 'the creature currently speaks: {x} — for the rest of this life',
    'движок': 'engine',
    'модель': 'model',
    'генератор': 'generator',
    // ===== template keys (tp) =====
    'ч': 'h',
    'CUDA {v0}{v1}': 'CUDA {v0}{v1}',
    'не удалось определить: {v0}': 'detection failed: {v0}',
    'не установлен · ~{v0} МБ': 'not installed · ~{v0} MB',
    'бэкенд: {v0} — сервер перезапустится на следующем пробуждении': 'backend: {v0} — the server will restart on the next wake',
    'ошибка: {v0}': 'error: {v0}',
    ' / {v0} МБ': ' / {v0} MB',
    ' · {v0} МБ/с': ' · {v0} MB/s',
    'события прогресса недоступны: {v0}': 'progress events unavailable: {v0}',
    '{v0}: файл уже был в библиотеке — добавлен без скачивания': '{v0}: file was already in the library — added without downloading',
    '{v0} выбрана активной моделью': '{v0} chosen as the active model',
    '~{v0} МБ': '~{v0} MB',
    '{v0} МБ': '{v0} MB',
    'добавлено: {v0}': 'added: {v0}',
    '<div class="hint" style="margin-top:6px">в библиотеке:</div>': '<div class="hint" style="margin-top:6px">in the library:</div>',
    'модель добавлена и выбрана: {v0}': 'model added and chosen: {v0}',
    '{v0}: {v1}': '{v0}: {v1}',
    'записей: {v0} · имена инструментов: mcp_<сервер>_<инструмент>': 'entries: {v0} · tool names: mcp_<server>_<tool>',
    'сервер «{v0}» включён': 'server "{v0}" enabled',
    'сервер «{v0}» выключен': 'server "{v0}" disabled',
    'разрешены: {v0}': 'allowed: {v0}',
    'сервер «{v0}» удалён': 'server "{v0}" removed',
    'редактирование «{v0}»': 'editing "{v0}"',
    'сервер «{v0}» обновлён': 'server "{v0}" updated',
    'сервер «{v0}» добавлен': 'server "{v0}" added',
    'корней: {v0} · глубина читает их и не может изменить': 'roots: {v0} · depth reads them and cannot change them',
    'корень «{v0}» удалён': 'root "{v0}" removed',
    'корень «{v0}» добавлен': 'root "{v0}" added',
    '{v0} сессий, {v1} минут': '{v0} sessions, {v1} minutes',
    '{v0} {v1}; выбор сохранён': '{v0} {v1}; choice saved',
    '{v0} — сейчас недоступна': '{v0} — currently unavailable',
    '{v0} сейчас недоступна; выбор сохранён': '{v0} currently unavailable; choice saved',
    'облачная модель: {v0}': 'cloud model: {v0}',
    'модель обучена на {v0}, сервер получит {v1}; пусто — умолчание 6144': 'model trained on {v0}, server gets {v1}; empty = default 6144',
    'максимум модели не определён, сервер получит {v0}; пусто — умолчание 6144': 'model maximum unknown, server gets {v0}; empty = default 6144',
    'контекст: {v0} (сервер перезапустится при следующем пробуждении)': 'context: {v0} (server restarts on the next wake)',
    'размер картинки: {v0}': 'image size: {v0}',
    'активна: {v0}': 'active: {v0}',
    'АКТИВНЫЙ ФАЙЛ НЕ НАЙДЕН: {v0}': 'ACTIVE FILE NOT FOUND: {v0}',
    'активная модель: {v0}': 'active model: {v0}',
    'бужусь · {v0}': 'waking · {v0}',
    'результат · {v0}': 'result · {v0}',
    'в глубине {v0}/{v1} мин: {v2}': 'in depth {v0}/{v1} min: {v2}',
    'глубина ждёт окна{age}: {summary}': 'depth waits for a window{age}: {summary}',
    'Не удалось прочитать буфер обмена: {v0}': 'Failed to read the clipboard: {v0}',
    'Не удалось скопировать: {v0}': 'Failed to copy: {v0}',
    'Не удалось прочитать артефакт: {v0}': 'Failed to read the artifact: {v0}',
    'SD1.5 Q4_0 (~1.5 ГБ)': 'SD1.5 Q4_0 (~1.5 GB)',
    'Скачиваются в папку библиотеки и сами попадают в список моделей. Если файл уже лежит внутри библиотеки, он будет проверен и принят без повторной загрузки.': 'Downloaded into the library folder and added to the model list automatically. If the file already sits inside the library, it is verified and accepted without re-downloading.',
    'остановить серверы и АРХИВИРОВАТЬ разум — память, дневник, интересы. Питомец проснётся с нулевой памятью; архив сохранится в mailbox/rebirths': 'stop the servers and ARCHIVE the brain — memory, journal, interests. The pet will wake with zero memory; the archive is kept in mailbox/rebirths',
    'папки, которые глубина существа может читать — только чтение: редактировать проект существо не может никогда, это абсолютная стена жанра. Пустой список — честно закрытая дверь: инструменты проектов тогда не появляются в грамматике вовсе.': 'folders the creature depth may read — read-only: the creature can never edit the project, that is an absolute wall of the genre. An empty list is an honestly closed door: project tools then do not appear in the grammar at all.',
    'разрешить выполнение команд в мастерской сильным разумам из LM Studio; встроенные малые модели не получают exec никогда — команда наследует права пользователя, включайте только если доверяете выбранной модели': 'allow command execution in the workshop for strong LM Studio minds; small embedded models never get exec — commands inherit user rights, enable only if you trust the chosen model',
    'разрешить облачному разуму самостоятельно открывать свои артефакты в системных окнах на вашем экране — видимый, но обратимый эффект без вашего клика': 'allow the cloud brain to open its artifacts in system windows on your screen by itself — visible, but reversible effect without your click',
    'существо может само подать заявку на долгую автономную сессию (часы). В рамках бюджета дом принимает решение сам, без клика; вы держите рамки и стоп-кран. Глубина — архитектура доверия, а не стен: сессия читает проект, но не правит его; облачная глубина расходует ACU.': 'the creature may itself file a request for a long autonomous session (hours). Within budget the house decides on its own, no click; you hold the bounds and the stop valve. Depth is an architecture of trust, not walls: the session reads the project but never edits it; cloud depth spends ACU.',
    'удалить': 'delete',
    'фильтр применится к быстрому выбору и облачной модели передачи': 'the filter applies to quick pick and the cloud transfer model',
    'язык переключён на русский': 'language switched to Russian',
    'язык переключён на English': 'language switched to English',
    'рекомендуется': 'recommended',
    'не установлен · ~': 'not installed · ~',
    'уже в библиотеке': 'already in the library',
    'жив и подключён': 'alive and connected',
    'найден — облачный разум доступен': 'found — the cloud brain is available',
    'не найден (не страшно — есть другие пути)': 'not found (no problem — other paths exist)',
    'не удалось проверить': 'check failed',
    'отвечает — локальные модели доступны': 'responding — local models available',
    'не отвечает (опционально)': 'not responding (optional)',
    'готов — движок и модель на месте': 'ready — engine and model in place',
    'готов — генератор и модель на месте': 'ready — generator and model in place',
    'не хватает: ': 'missing: ',
    'и': 'and',
    'качаю движок…': 'downloading engine…',
    'качаю модель Gemma 3 1B (~0.8 ГБ)…': 'downloading model Gemma 3 1B (~0.8 GB)…',
    'качаю генератор…': 'downloading generator…',
    'качаю модель SD1.5 (~2 ГБ)…': 'downloading model SD1.5 (~2 GB)…',
    'ошибка: ': 'error: ',
    ' — ошибка загрузки, попробуй ещё раз': ' — download error, try again',
    'движок': 'engine',
    'модель': 'model',
    'генератор': 'generator',
    'по умолчанию — внутри devatar': 'default — inside devatar',
    'путь к gguf-модели': 'path to a gguf model',
    'друг': 'friend',
    'скопировано артефактов: ': 'artifacts copied: ',
    'все артефакты уже на месте': 'all artifacts already in place',
    'мастерская возвращена к расположению по умолчанию': 'workshop returned to the default location',
    'поиск по заметкам выключен': 'notes search disabled',
    'не задана — поиск по заметкам выключен': 'unset — notes search is off',
    'Выбери мастерскую-песочницу': 'Choose the workshop sandbox',
    'Выбери папку заметок (питомец сможет только читать)': 'Choose the notes folder (the pet can only read)',
  };

  function t(ru) {
    if (lang !== 'en') return ru;
    const hit = EN[norm(ru)];
    return hit === undefined ? ru : hit;
  }

  // Translate one raw text chunk: keys match whitespace-normalized, and the
  // replacement collapses multi-line HTML source into one flowing line —
  // correct for translated prose, which wraps naturally in the layout.
  function mapText(original) {
    if (lang !== 'en') return original;
    const key = norm(original);
    if (!key) return original;
    const hit = EN[key];
    if (hit === undefined) return original;
    const lead = (original.match(/^\s*/) || [''])[0];
    const trail = (original.match(/\s*$/) || [''])[0];
    return lead + hit + trail;
  }

  // Walk text nodes and translatable attributes under root, replacing
  // dictionary hits in place. Originals are captured before the first
  // mutation, so switching back to Russian restores the exact source.
  function applyI18n(root) {
    const scope = root || document;
    const walker = document.createTreeWalker(scope, NodeFilter.SHOW_TEXT, {
      acceptNode(node) {
        const parent = node.parentElement;
        if (!parent || parent.closest('script,style')) return NodeFilter.FILTER_REJECT;
        return norm(node.nodeValue) ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT;
      },
    });
    const nodes = [];
    while (walker.nextNode()) nodes.push(walker.currentNode);
    for (const node of nodes) {
      if (node.__i18nRu === undefined) node.__i18nRu = node.nodeValue;
      node.nodeValue = mapText(node.__i18nRu);
    }
    scope.querySelectorAll('[placeholder],[title]').forEach((el) => {
      for (const attr of ['placeholder', 'title']) {
        const current = el.getAttribute(attr);
        if (!current || !norm(current)) continue;
        const storeKey = '__i18nRu_' + attr;
        if (el[storeKey] === undefined) el[storeKey] = current;
        el.setAttribute(attr, mapText(el[storeKey]));
      }
    });
  }

  async function init() {
    try {
      const invoke = window.__TAURI__ && window.__TAURI__.core ? window.__TAURI__.core.invoke : null;
      if (invoke) {
        const snapshot = await invoke('get_snapshot');
        if (snapshot && snapshot.language) lang = snapshot.language;
      }
    } catch (_) { /* default ru */ }
    applyI18n(document);
    return lang;
  }

  function setLang(next) {
    lang = next === 'en' ? 'en' : 'ru';
    applyI18n(document);
  }

  // Template variant for interpolated strings: the dictionary entry holds
  // `{name}` placeholders, the caller passes values. Word order belongs to
  // the translation, not to the code.
  function tp(ru, vars) {
    let out = t(ru);
    if (vars) {
      for (const k of Object.keys(vars)) {
        out = out.split('{' + k + '}').join(String(vars[k]));
      }
    }
    return out;
  }

  return { t, tp, init, setLang, getLang: () => lang, applyI18n, norm };
})();
