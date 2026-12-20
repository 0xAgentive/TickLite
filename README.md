# TickLite

**Локально-первый (Local-First) менеджер задач, заметок, привычек, Помодоро и аналитики с минимальным потреблением ресурсов, встроенным безопасным AI-агентом, удалённым запуском CLI с телефона, мультиаккаунтной VPS-синхронизацией и нативным Android-приложением.**

Стек: **Rust** · **SQLite (WAL + FTS5)** · **Tauri v2** · **Svelte 5** · **Axum** · **Kotlin** · **MIT License**

> **Быстрый выбор старта:**  
> - 🤖 **Развернуть за 1 промпт через своего ИИ-агента** (Claude Code, Codex, Antigravity, Cursor и др. с обязательным Read-Only VPS Preflight) → [docs/AGENT_DEPLOY_PROMPT.md](docs/AGENT_DEPLOY_PROMPT.md)  
> - 🛠️ **Простая пошаговая инструкция и требования** → [docs/QUICKSTART.md](docs/QUICKSTART.md)  
> - 📦 **Полный переезд с TickTick (включая привычки, Помодоро, чек-листы и историю)** → [docs/MIGRATION_TICKTICK.md](docs/MIGRATION_TICKTICK.md)  
> - 📐 **Технический паспорт (30 таблиц, 171 IPC, 20 VPS-маршрутов, 20 CLI, 17 MCP tools)** → [docs/TECHNICAL_PASSPORT.md](docs/TECHNICAL_PASSPORT.md)

---

## Интерфейс (обезличенные демонстрационные данные)

### Desktop (Windows · `Obsidian Neon` & `Plum`)

| Задачи, чек-листы, подзадачи и Markdown | Встроенный AI-агент (Proposal-First Diff + AI Shield) |
| :---: | :---: |
| ![Desktop Tasks and Detail Pane](docs/screenshots/desktop-tasks-detail.png) | ![Desktop AI Agent Proposal Diff](docs/screenshots/desktop-ai-agent.png) |

| Фокус / Помодоро + Pink Noise + SMTC медиа | Статистика, динамика и тепловая карта |
| :---: | :---: |
| ![Desktop Pomodoro and Media Control](docs/screenshots/desktop-pomodoro.png) | ![Desktop Statistics Dashboard](docs/screenshots/desktop-statistics.png) |

| Мастер настройки v3 (Desktop, 5 шагов + QR-парение) |
| :---: |
| ![Desktop Onboarding Wizard](docs/screenshots/desktop-onboarding.png) |

### Android (Kotlin native + Tauri v2)

| «Сегодня» (OLED) | Quick-Add (дата + повтор) | AI PC Relay | Помодоро | Настройки «Обзор» |
| :---: | :---: | :---: | :---: | :---: |
| ![Mobile Today](docs/screenshots/mobile-today.png) | ![Mobile Quick Add](docs/screenshots/mobile-quick-add.png) | ![Mobile AI Relay](docs/screenshots/mobile-ai-relay.png) | ![Mobile Pomodoro](docs/screenshots/mobile-pomodoro.png) | ![Mobile Settings Overview](docs/screenshots/mobile-settings.png) |

---

## Продвинутые возможности

### 1. Встроенный безопасный AI-агент (Proposal-First Diff + откат в 1 клик)
- **7 провайдеров:** `agy CLI`, `Claude Code CLI`, `Custom CLI`, `OpenAI / OpenAI-compatible HTTP API` (вкл. DeepSeek), `Anthropic Messages API`, `Google Gemini API`, локальная/удалённая `Ollama`.
- **25 разрешённых операций (`AiChangeSet`):** создание/обновление задач и подзадач, перенос, приоритеты, расписание, пакетный перенос сроков, чек-листы, теги, списки, секции, привычки и чекины, настройки фокуса, фильтры, шаблоны.
- **Fail-Safe защита данных:**
  - **Core Delete Ban:** ядро жёстко блокирует 11 деструктивных операций (`delete`, `trash`, `purge`, `wipe`, `bulk_delete`, `delete_list/tag/section/habit` и др.).
  - **Щит `ai_protected`:** защищённые списки, метки и задачи исключаются из контекста и защищены от изменений.
  - **Атомарный откат (`Undo Agent Run`):** перед применением каждой операции пишется снимок в `agent_run_snapshots`; любой запуск можно полностью откатить в 1 клик без перезаписи более свежих ручных правок.
- **Контекст открытого экрана:** агент автоматически понимает, где вы находитесь (`task`, `overdue`, `list`, `tag`, `calendar`, `pomodoro`, `habits`, `statistics`).
- **Контроль выполнения:** клиентский `runId`, стриминг прогресса и остановка процесса (`ai_cancel_run`).

### 2. Remote PC CLI Relay с телефона через собственный VPS
- Запускайте мощные локальные CLI-подписки вашего ПК (`Claude Code`, `agy`, `Custom CLI`) **прямо со смартфона**.
- Телефон ставит задание в очередь `/v1/ai/jobs` вашего VPS-сервера; работающий Desktop-клиент забирает его (`/v1/ai/jobs/claim`), выполняет локально с вашим контекстом и возвращает структурированный `Proposal-First Diff` с живым прогрессом.
- Если ПК выключен — мгновенное переключение на резервный HTTP API (24/7).

### 3. Мультиаккаунтный VPS Sync Server (`Multi-Account v5`)
- **До 10 изолированных аккаунтов (пар «ПК + телефон»)** на одном дешёвом VPS (`TICKLITE_MAX_TENANTS=1..10`, по умолчанию `2`).
- Полная изоляция SQLite БД, `blobs/`, снимков, отчётов статистики, публичных share-ссылок и очередей AI Relay между пользователями (`401`/`404` при чужом токене).
- **Микро-след в памяти:** LRU-пул открытых соединений (`max_open_dbs=2`, вытеснение через 5 мин простоя) внутри жёстких лимитов systemd **`MemoryHigh=48M` / `MemoryMax=96M`**.
- **HLC дельта-синхронизация + Full Snapshot gzip + квоты блобов** (per-tenant и глобальная).

### 4. Нативный MCP-сервер (`stdio` + `Streamable HTTP`)
- Подключайте внешние AI-инструменты (**Antigravity**, **Claude Desktop**, **Cursor**) напрямую к локальной SQLite WAL-базе одновременно с запущенным приложением.
- **17 инструментов** (11 read-only + 6 write при явном `--allow-write`) и **7 ресурсов** (`ticklite://overview`, `today`, `inbox`, `lists`, `tags`, `habits`, `focus`).
- Локальный HTTP-транспорт `http://127.0.0.1:38451/mcp` с опциональной Bearer-авторизацией.

### 5. Desktop Power Features (Windows)
- **Экономия RAM:** ~40 МБ в фоне; при закрытии окна WebView2 уничтожается, а напоминания, Помодоро, Obsidian auto-sync и Remote AI Worker продолжают работать в трее.
- **Window Groups + плавающий Mini-Dock:** группировка окон TickLite и любых сторонних приложений с глобальными хоткеями и раскрывающимся ПКМ-меню.
- **Глобальные хоткеи:** `Ctrl+Alt+O` (открыть), `Ctrl+Alt+A` (быстрое добавление), `Ctrl+Alt+P` (Помодоро старт/пауза), `Ctrl+Alt+L` (блокировка App Lock PIN), `F12` (Popout).
- **Системное медиа (SMTC) и Pink Noise:** встроенный розовый шум + управление плеером Windows с автопаузой на время фокуса.
- **Интеграции:** двусторонняя автосинхронизация с **Obsidian Vault**, **Google Calendar** (read-only и two-way), **Outlook Calendar**, **ICS**, уведомления через **Telegram-бота**, кликабельные Windows-пути с пробелами и кириллицей.

### 6. Нативный Android-слой (14 прикладных Kotlin-классов)
- **Без тормозов на главном потоке:** `NativeDbExecutor.kt` выносит весь SQLite-доступ на выделенный фоновый executor (`mmap_size=0`, `query_only=ON`, транзакции для записи).
- **Надёжные напоминания при Doze:** `AlarmManager` + `ReminderScheduler.kt` + `BackgroundReminderWorker.kt` (строго локальный воркер без HTTP-дублирования) + действия прямо из шторки с сохранением `RRULE`/`ERULE`.
- **Экосистема Android:** виджеты рабочего стола (`TodayWidgetProvider` с фильтром скрытых списков и `FocusWidgetProvider` с нативным `<Chronometer>`), плавающий шар `QuickBallService`, плитка быстрых настроек `QuickAddTileService`, `ProcessTextActivity` (выделенный текст → задача), `Share-to-Task`, динамические ярлыки и полная локализация RU/EN (`values` + `values-en`).

---

## Быстрый старт

### Вариант А — Через вашего локального ИИ-агента (рекомендуется)
Откройте [docs/AGENT_DEPLOY_PROMPT.md](docs/AGENT_DEPLOY_PROMPT.md), заполните 5–7 параметров вверху и вставьте промпт в Claude Code / Codex / Antigravity / Cursor. Агент сам выполнит **Read-Only Preflight VPS**, проверит свободные порты/RAM/соседние сервисы, соберёт Desktop/Android/VPS-сервер и проведёт проверку иммунитета.

### Вариант Б — Вручную
```powershell
git clone https://github.com/0xAgentive/TickLite.git
cd TickLite

# UI + Desktop + CLI
npm --prefix ui ci && npm --prefix ui run build
cargo build --release -p ticklite -p ticklite-cli
```
Полная пошаговая инструкция (включая Android APK, подпись и VPS Sync Server) — в [docs/QUICKSTART.md](docs/QUICKSTART.md).

---

## Структура репозитория

```text
TickLite/
├── crates/
│   ├── ticklite-sync-proto/    # HLC, SyncOp, контракты HTTP-синхронизации и AI Relay
│   ├── ticklite-core/          # SQLite WAL+FTS5, AI-агент, MCP, Recurrence, SmartDate, Vault, Stats, Obsidian, Telegram
│   ├── ticklite-sync-server/   # Axum + SQLite мультиаккаунтный сервер для VPS
│   └── ticklite-cli/           # CLI (20 команд) + MCP stdio сервер
├── src-tauri/                  # Tauri v2 оболочка (Windows desktop + Rust mobile bridge)
│   └── gen/android/            # Нативный Android-слой (14 Kotlin-классов, виджеты, Manifest, ProGuard, RU/EN)
├── ui/                         # Svelte 5 (runes) + TypeScript + CodeMirror 6 + Vite
├── deploy/vps/                 # systemd unit, Caddyfile.snippet, provision_ticklite_vps.ps1
├── tests/differential/         # Дифференциальные эталоны проверки RRULE/ERULE
└── docs/
    ├── QUICKSTART.md           # Простая инструкция и системные требования
    ├── AGENT_DEPLOY_PROMPT.md  # Универсальный промпт-ТЗ для любого локального ИИ-агента
    ├── MIGRATION_TICKTICK.md   # Полный переезд данных с TickTick
    ├── TECHNICAL_PASSPORT.md   # Полный технический паспорт системы
    └── screenshots/            # Обезличенные скриншоты Desktop и Android
```

---

## Лицензия

Распространяется под лицензией [MIT](LICENSE).
