<div align="center">

<img src="src-tauri/icons/128x128.png" alt="TickLite Logo" width="96" height="96" />

# TickLite

### *Локально-первый (Local-First) менеджер задач, заметок, привычек, Помодоро и аналитики с безопасным AI-агентом, удалённым запуском CLI с телефона, мультиаккаунтной VPS-синхронизацией и нативным Android-приложением.*

[![Release](https://img.shields.io/badge/release-v0.1.0-7c3aed.svg?style=flat-square)](https://github.com/0xAgentive/TickLite/releases/latest)
[![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20Android%20%7C%20Linux%20VPS-0ea5e9.svg?style=flat-square)](#%EF%B8%8F-скачать-готовые-приложения-v010)
[![Stack](https://img.shields.io/badge/stack-Rust%20%7C%20Tauri%20v2%20%7C%20Svelte%205%20%7C%20Kotlin-f97316.svg?style=flat-square)](#-структура-репозитория)
[![AI Safety](https://img.shields.io/badge/AI%20safety-Proposal--First%20%7C%20Core%20Delete%20Ban-10b981.svg?style=flat-square)](#1-встроенный-безопасный-ai-агент-proposal-first-diff--откат-в-1-клик)
[![CI](https://img.shields.io/github/actions/workflow/status/0xAgentive/TickLite/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/0xAgentive/TickLite/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-green.svg?style=flat-square)](LICENSE)

<p align="center">
  <b><a href="README.md">🇬🇧 English</a></b> •
  <b><a href="README.ru.md">🇷🇺 Русский</a></b> •
  <b><a href="https://github.com/0xAgentive/TickLite/releases/latest">⬇️ Релиз v0.1.0</a></b> •
  <b><a href="docs/ru/AGENT_DEPLOY_PROMPT.md">🤖 Деплой за 1 промпт</a></b> •
  <b><a href="docs/ru/QUICKSTART.md">🛠️ Быстрый старт</a></b> •
  <b><a href="docs/ru/MIGRATION_TICKTICK.md">📦 Переезд с TickTick</a></b> •
  <b><a href="docs/ru/TECHNICAL_PASSPORT.md">📐 Техпаспорт</a></b>
</p>

---

</div>

## ⬇️ Скачать готовые приложения (`v0.1.0`)

Готовые бинарники опубликованы в разделе [**GitHub Releases**](https://github.com/0xAgentive/TickLite/releases/latest) (проверка целостности через `SHA256SUMS.txt`):

| Платформа | Файл | Состав и примечания |
|---|---|---|
| **Windows x64 (Установщик)** | `TickLite-0.1.0-windows-x64-setup.exe` | NSIS-установщик Desktop (WebView2, трей, глобальные хоткеи, Window Groups) |
| **Windows x64 (Portable)** | `TickLite-0.1.0-windows-x64-portable.zip` | `ticklite.exe` + `ticklite-cli.exe` (MCP `stdio` и утилита миграции) + `LICENSE` |
| **Android (ARM64)** | `TickLite-0.1.0-android-arm64.apk` | Подписанный v2+v3 APK (`app.ticklite.client`, Android 9+, виджеты и будильники) |
| **Linux x86_64 (VPS Sync)** | `TickLite-0.1.0-linux-x86_64-vps-sync.tar.gz` | Статический `musl` `ticklite-sync-server` + `systemd` unit + `Caddyfile.snippet` + provisioner |
| **Контрольные суммы** | `SHA256SUMS.txt` | SHA-256 хеши для всех файлов релиза |

> **100% Local-First:** Desktop и Android полностью работают офлайн из коробки. VPS Sync Server опционален и нужен только для синхронизации между устройствами, изолированных мультиаккаунтов (`1..10`) и запуска PC CLI-агента с телефона.

---

## 🗺️ Архитектура системы

```mermaid
flowchart TD
    subgraph Desktop["Windows Desktop (Tauri v2 + Svelte 5)"]
        UI_D["UI (main / popout / dock / toast / pomo-mini)"]
        CORE_D["ticklite-core + runtime_engine"]
        DB_D[("SQLite WAL + FTS5\n(30 таблиц)")]
        AI_D["ai_runner (CLI / API)\n+ Remote AI Worker"]
        MCP_D["MCP HTTP-сервер\n127.0.0.1:38451/mcp"]
        UI_D <--> CORE_D
        CORE_D <--> DB_D
        CORE_D <--> AI_D
        CORE_D <--> MCP_D
    end

    subgraph VPS["VPS Sync Server (Multi-Account v5)"]
        CADDY["Caddy / Nginx TLS"]
        SRV["ticklite-sync-server\nAxum • 48M / 96M RAM"]
        TDB[("Изолированные БД тенантов\nLRU пул • 1..10 пар")]
        CADDY --> SRV
        SRV <--> TDB
    end

    subgraph Android["Android (Kotlin Native + Tauri v2)"]
        UI_A["Mobile UI (Svelte 5)"]
        CORE_A["ticklite-core (.so)"]
        KT["14 Kotlin-классов\nБудильники • Виджеты • QuickBall"]
        UI_A <--> CORE_A
        KT <--> CORE_A
    end

    subgraph Tools["Внешние инструменты и провайдеры"]
        CLI["ticklite-cli (20 команд • mcp-stdio)"]
        LLM["Claude Code / agy / Custom CLI\nOpenAI / Anthropic / Gemini / Ollama"]
        EXT["Obsidian • Google/Outlook/ICS • Telegram"]
    end

    CORE_D <-->|"HTTPS дельта + слепок\n+ блобы + /v1/ai/*"| CADDY
    CORE_A <-->|"HTTPS дельта + слепок\n+ блобы + /v1/ai/*"| CADDY
    AI_D <--> LLM
    CLI <--> DB_D
    CORE_D <--> EXT
```

---

## 🖼️ Интерфейс (обезличенные демонстрационные данные)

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

## ✨ Продвинутые возможности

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

## 🚀 Быстрый старт

### Вариант А — Через вашего локального ИИ-агента (рекомендуется)
Откройте [docs/ru/AGENT_DEPLOY_PROMPT.md](docs/ru/AGENT_DEPLOY_PROMPT.md), заполните 5–7 параметров вверху и вставьте промпт в Claude Code / Codex / Antigravity / Cursor. Агент сам выполнит **Read-Only Preflight VPS**, проверит свободные порты/RAM/соседние сервисы, соберёт Desktop/Android/VPS-сервер и проведёт проверку иммунитета.

### Вариант Б — Вручную из исходников
```powershell
git clone https://github.com/0xAgentive/TickLite.git
cd TickLite

# UI + Desktop + CLI
npm --prefix ui ci && npm --prefix ui run build
cargo build --release -p ticklite -p ticklite-cli
```
Полная пошаговая инструкция (включая Android APK, подпись и VPS Sync Server) — в [docs/ru/QUICKSTART.md](docs/ru/QUICKSTART.md).

---

## 📁 Структура репозитория

```text
TickLite/
├── .github/
│   ├── workflows/ci.yml        # CI: тесты Rust-ядра + проверка и сборка Svelte UI
│   ├── ISSUE_TEMPLATE/         # Шаблоны баг-репортов и запросов функций
│   └── PULL_REQUEST_TEMPLATE.md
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
├── docs/
│   ├── QUICKSTART.md           # Английская документация (по умолчанию)
│   ├── AGENT_DEPLOY_PROMPT.md  # Универсальное промпт-ТЗ для ИИ-агента (EN)
│   ├── MIGRATION_TICKTICK.md   # Переезд данных с TickTick (EN)
│   ├── TECHNICAL_PASSPORT.md   # Полный техпаспорт (EN)
│   ├── ru/                     # Полное русское зеркало документации
│   └── screenshots/            # Обезличенные скриншоты Desktop и Android
├── README.md                   # Главная на английском (по умолчанию)
├── README.ru.md                # Главная на русском
├── CHANGELOG.md                # История версий
├── CONTRIBUTING.md             # Руководство для контрибьюторов
├── SECURITY.md                 # Модель безопасности и отчёт об уязвимостях
├── CODE_OF_CONDUCT.md          # Кодекс поведения
└── LICENSE                     # Лицензия MIT
```

---

## 🤝 Участие в проекте, безопасность и лицензия

- **Вклад в проект:** см. [CONTRIBUTING.md](CONTRIBUTING.md) и [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
- **Безопасность:** см. [SECURITY.md](SECURITY.md) (локальная модель угроз и приватное сообщение об уязвимостях).
- **История изменений:** [CHANGELOG.md](CHANGELOG.md).
- **Лицензия:** распространяется под лицензией [MIT](LICENSE).
