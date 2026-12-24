<div align="center">

<img src="src-tauri/icons/128x128.png" alt="TickLite Logo" width="96" height="96" />

# TickLite

### *Open-source local-first альтернатива TickTick для Windows и Android: SQLite, Помодоро, привычки, безопасный Proposal-First AI/MCP и мультиаккаунтная VPS-синхронизация.*

[![Release](https://img.shields.io/github/v/release/0xAgentive/TickLite?style=flat-square&color=7c3aed)](https://github.com/0xAgentive/TickLite/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/0xAgentive/TickLite/total?style=flat-square&color=0ea5e9)](https://github.com/0xAgentive/TickLite/releases)
[![Stars](https://img.shields.io/github/stars/0xAgentive/TickLite?style=flat-square&color=eab308)](https://github.com/0xAgentive/TickLite/stargazers)
[![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20Android%20%7C%20Linux%20VPS-0ea5e9.svg?style=flat-square)](#-скачать-готовые-приложения)
[![AI Safety](https://img.shields.io/badge/AI%20safety-Proposal--First%20%7C%20Delete%20Ban-10b981.svg?style=flat-square)](#1-встроенный-безопасный-ai-агент-proposal-first-diff--откат-в-1-клик)
[![CI](https://img.shields.io/github/actions/workflow/status/0xAgentive/TickLite/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/0xAgentive/TickLite/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-green.svg?style=flat-square)](LICENSE)

<p align="center">
  <b><a href="README.md">🇬🇧 English</a></b> •
  <b><a href="README.ru.md">🇷🇺 Русский</a></b> •
  <b><a href="https://github.com/0xAgentive/TickLite/releases/latest">⬇️ Последний релиз</a></b> •
  <b><a href="docs/ru/AGENT_DEPLOY_PROMPT.md">🤖 Деплой за 1 промпт</a></b> •
  <b><a href="docs/ru/QUICKSTART.md">🛠️ Быстрый старт</a></b> •
  <b><a href="docs/ru/MIGRATION_TICKTICK.md">📦 Переезд с TickTick</a></b> •
  <b><a href="docs/ru/TECHNICAL_PASSPORT.md">📐 Техпаспорт</a></b>
</p>

<p align="center">
  <img src="docs/screenshots/desktop-tasks-detail.png" alt="Интерфейс TickLite Desktop в теме Obsidian Neon: список задач Сегодня, подзадачи дорожной карты Q3, прогресс чек-листа и панель Markdown-деталей" width="900" />
</p>
<sub><i>Обезличенные синтетические демо-данные («Prepare Q3 product roadmap») — Windows Desktop, тема Obsidian Neon.</i></sub>

---

</div>

**TickLite** — это open-source (**MIT**), local-first менеджер задач, заметок, привычек, Помодоро и аналитики, созданный как приватная **альтернатива TickTick** для **Windows** (Tauri v2 + Rust + Svelte 5) и **Android** (Kotlin + Tauri v2). Оба клиента хранят данные локально в **SQLite WAL + FTS5** и работают на 100% офлайн при потреблении **~40 МБ RAM в фоне в трее (WebView2 закрыт)**. Встроенный **Proposal-First AI-агент** защищён жёстким **Core Delete Ban** (11 заблокированных деструктивных операций), работает с нативным **MCP-сервером** (`stdio` + Streamable HTTP для Claude Desktop, Cursor и Antigravity) и поддерживает опциональный self-hosted **мультиаккаунтный VPS-сервер** (до **10 изолированных пар ПК + телефон** в лимите `MemoryMax=96M`).

---

## ⬇️ Скачать готовые приложения

Готовые бинарники опубликованы в разделе [**GitHub Releases**](https://github.com/0xAgentive/TickLite/releases/latest) (проверка целостности через `SHA256SUMS.txt`). Оба приложения поддерживают **бесшовное обновление внутри интерфейса** (`Настройки → О приложении` проверяет GitHub Releases, сверяет SHA-256 и обновляет приложение поверх текущей версии с полным сохранением базы данных и настроек).

| Платформа | Файл | Состав и примечания |
|---|---|---|
| **Windows x64 (Установщик)** | `TickLite-0.4.0-windows-x64-setup.exe` | NSIS-установщик Desktop (WebView2, трей, глобальные хоткеи, Window Groups) |
| **Windows x64 (Portable)** | `TickLite-0.4.0-windows-x64-portable.zip` | `ticklite.exe` + `ticklite-cli.exe` (MCP `stdio` и утилита миграции) + `LICENSE` |
| **Android (ARM64)** | `TickLite-0.4.0-android-arm64.apk` | Подписанный v2+v3 APK (`app.ticklite.client`, Android 9+, виджеты, QR-парение и будильники) |
| **Linux x86_64 (VPS Sync)** | `TickLite-0.4.0-linux-x86_64-vps-sync.tar.gz` | Статический `musl` `ticklite-sync-server` + `systemd` unit + `Caddyfile.snippet` + provisioner |
| **Контрольные суммы** | `SHA256SUMS.txt` | SHA-256 хеши для всех файлов релиза |

> **100% Local-First:** Desktop и Android полностью работают офлайн из коробки. VPS Sync Server опционален и нужен только для синхронизации между устройствами, изолированных мультиаккаунтов (`1..10`) и запуска PC CLI-агента с телефона.

---

## ⚖️ Сравнение TickLite с аналогами

Фактическое сравнение архитектурных компромиссов (`Unknown` — метрики не измерялись независимо в этом проекте; `N/A` — неприменимо):

| Параметр | **TickLite** | **TickTick** | **Todoist** | **Obsidian Tasks** |
|---|---|---|---|---|
| **Лицензия и цена** | MIT (бесплатно, open-source) | Проприетарная (freemium + подписка) | Проприетарная (freemium + подписка) | Бесплатный плагин (действует лицензия Obsidian) |
| **Хранение и офлайн** | Локальный SQLite WAL + FTS5; 100% офлайн | Cloud-first с локальным кэшем | Cloud-first с локальным кэшем | Локальные Markdown-файлы; 100% офлайн |
| **Self-hosted мультиаккаунт-синк** | Опциональный VPS (`1..10` изолированных пар, `MemoryMax=96M`) | Нет (только облако вендора) | Нет (только облако вендора) | Сторонний / Obsidian Sync (N/A из коробки) |
| **Потребление RAM в фоне** | ~40 МБ RAM в трее (WebView2 закрыт) | Unknown | Unknown | Unknown (зависит от vault и плагинов) |
| **Безопасный AI + MCP-сервер** | 7 провайдеров, Proposal-First Diff, 11 блок. удалений, откат в 1 клик, 17 MCP tools | Unknown / нет нативного локального MCP | Unknown | Только плагины сообщества (N/A из коробки) |
| **Нативные Android-виджеты и будильники** | Да (14 Kotlin-классов, `AlarmManager`, `QuickBall`, QR-парение) | Да | Да | Зависит от мобильного приложения (нет нативных виджетов задач) |
| **Миграция из TickTick** | Прямой импорт `TickTick.db` (17 таблиц), CSV и Focus JSON | Исходное приложение | N/A | N/A (нет встроенного импорта `TickTick.db`) |

---

## ✨ Продвинутые возможности

### 1. Встроенный безопасный AI-агент (Proposal-First Diff + откат в 1 клик)
- **7 провайдеров:** `agy CLI`, `Claude Code CLI`, `Custom CLI`, `OpenAI / OpenAI-compatible HTTP API` (вкл. DeepSeek), `Anthropic Messages API`, `Google Gemini API`, локальная/удалённая `Ollama`.
- **25 разрешённых операций (`AiChangeSet`):** создание/обновление задач и подзадач, перенос, приоритеты, расписание, пакетный перенос сроков, чек-листы, теги, списки, секции, привычки и чекины, настройки фокуса, фильтры, шаблоны.
- **Fail-Safe защита данных:**
  - **Core Delete Ban:** ядро жёстко блокирует 11 деструктивных операций (`delete`, `delete_task`, `trash`, `purge`, `remove_task`, `bulk_delete`, `wipe`, `delete_list`, `delete_tag`, `delete_section`, `delete_habit`).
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
- **Ограниченный след в памяти:** LRU-пул открытых соединений (`max_open_dbs=2`, вытеснение через 5 мин простоя) внутри жёстких лимитов `systemd` **`MemoryHigh=48M` / `MemoryMax=96M`**.
- **HLC дельта-синхронизация + Full Snapshot gzip + квоты блобов** (per-tenant и глобальная).

### 4. Нативный MCP-сервер (`stdio` + `Streamable HTTP`)
- Подключайте внешние AI-инструменты (**Antigravity**, **Claude Desktop**, **Cursor**) напрямую к локальной SQLite WAL-базе одновременно с запущенным приложением.
- **17 инструментов** (11 read-only + 6 write при явном `--allow-write`) и **7 ресурсов** (`ticklite://overview`, `today`, `inbox`, `lists`, `tags`, `habits`, `focus`).
- Локальный HTTP-транспорт `http://127.0.0.1:38451/mcp` с опциональной Bearer-авторизацией.

### 5. Desktop Power Features и бесшовные обновления (Windows)
- **Экономия RAM:** ~40 МБ RAM в фоне в трее (WebView2 закрыт); напоминания, Помодоро, Obsidian auto-sync и Remote AI Worker продолжают работать.
- **Time-blocking и аналитика:** 24-часовой календарь с тайм-блокированием, `DateTimePicker`, обновлённый дашборд аналитики и **изолированный демо-режим в 1 клик** для безопасного знакомства без влияния на реальные задачи.
- **Бесшовные автообновления внутри приложения:** проверка GitHub Releases, сверка `SHA256SUMS.txt` и установка поверх текущей версии на Windows и Android с сохранением БД и настроек.
- **Window Groups + плавающий Mini-Dock:** группировка окон TickLite и любых сторонних приложений с глобальными хоткеями (`Ctrl+Alt+O`, `Ctrl+Alt+A`, `Ctrl+Alt+P`, `Ctrl+Alt+L`, `F12`).
- **Системное медиа (SMTC) и Pink Noise:** встроенный розовый шум + управление плеером Windows с автопаузой на время фокуса.
- **Интеграции:** двусторонняя автосинхронизация с **Obsidian Vault**, **Google Calendar** (read-only и two-way), **Outlook Calendar**, **ICS**, уведомления через **Telegram-бота**, кликабельные Windows-пути с пробелами и кириллицей.

### 6. Нативный Android-слой (14 прикладных Kotlin-классов)
- **Без тормозов на главном потоке:** `NativeDbExecutor.kt` выносит весь SQLite-доступ на выделенный фоновый executor (`mmap_size=0`, `query_only=ON`, транзакции для записи).
- **Надёжные напоминания при Doze:** `AlarmManager` + `ReminderScheduler.kt` + `BackgroundReminderWorker.kt` (лёгкий ограниченный delta pull напоминаний, `limit=50`, без сдвига `sync_last_seq`, чтобы задачи с ПК приходили в фоне) + действия прямо из шторки с сохранением `RRULE`/`ERULE`.
- **Экостема Android:** виджеты рабочего стола (`TodayWidgetProvider` с фильтром скрытых списков и `FocusWidgetProvider` с нативным `<Chronometer>`), плавающий шар `QuickBallService`, плитка быстрых настроек `QuickAddTileService`, `ProcessTextActivity` (выделенный текст → задача), `Share-to-Task`, встроенный QR-сканер парения, тактильный отклик, обновление APK внутри приложения, динамические ярлыки и полная локализация RU/EN (`values` + `values-en`).

---

## 🖼️ Интерфейс (обезличенные синтетические демо-данные)

Все скриншоты используют единый синтетический демо-сценарий (`"Prepare Q3 product roadmap"`, `demo_user`, `https://sync.example.org`) — без реальных персональных данных.

### Desktop (Windows · `Obsidian Neon` & `Plum`)

| Proposal-First AI Diff и щит Delete Ban | Фокус / Помодоро + Pink Noise + SMTC медиа |
| :---: | :---: |
| ![Панель AI-агента Desktop с предпросмотром diff для задачи Q3 roadmap: разрешённое создание подзадачи и заблокированное удаление через Core Delete Ban и AI Shield](docs/screenshots/desktop-ai-agent.png) | ![Таймер Помодоро Desktop для задачи Q3 roadmap с регулятором розового шума и панелью системного медиа Spotify](docs/screenshots/desktop-pomodoro.png) |
| *Боковая панель показывает разрешённые операции и заблокированный `delete_task`.* | *Таймер, журнал сессий, генератор Pink Noise и управление плеером в одном окне.* |

| Обзор аналитики и тренд продуктивности | Мастер настройки v3 (QR-парение) |
| :---: | :---: |
| ![Обзор статистики Desktop: выполненные задачи за месяц, процент выполнения 86.4%, часы фокуса, рейтинг достижений и график тренда продуктивности](docs/screenshots/desktop-statistics.png) | ![5-шаговый мастер настройки Desktop на вкладке Phone QR со сканируемым QR-кодом привязки](docs/screenshots/desktop-onboarding.png) |
| *Выполненные задачи, часы фокуса, очки достижений и график тренда «Задачи vs Фокус».* | *Пошаговый мастер генерирует QR-код для мгновенного подключения Android.* |

### Android (Kotlin native + Tauri v2)

| «Сегодня» (OLED) | Quick-Add (дата + повтор) | AI PC Relay | Помодоро | Настройки «Обзор» |
| :---: | :---: | :---: | :---: | :---: |
| ![Экран Сегодня на Android в тёмной теме OLED со списком демо-задач Q3 roadmap](docs/screenshots/mobile-today.png) | ![Шторка быстрого добавления задачи на Android с раскрытым выбором повторения RRULE](docs/screenshots/mobile-quick-add.png) | ![Панель AI-ассистента на Android со статусом PC Online и полем ввода запроса](docs/screenshots/mobile-ai-relay.png) | ![Экран таймера Помодоро на Android с круговым индикатором и нижней навигацией](docs/screenshots/mobile-pomodoro.png) | ![Экран обзора настроек на Android без горизонтальной прокрутки](docs/screenshots/mobile-settings.png) |
| *Тёмный список задач OLED.* | *Встроенный выбор `RRULE`.* | *Статус релея ПК.* | *Удобный сенсорный таймер.* | *Адаптивный хаб настроек.* |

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

## ❓ Частые вопросы (FAQ)

<details>
<summary><b>Работает ли TickLite на 100% офлайн без VPS и регистрации?</b></summary>
<br />
Да. Оба приложения (Windows Desktop и Android) хранят данные локально в SQLite WAL + FTS5 и не требуют аккаунта, телеметрии или интернета. Self-hosted VPS Sync Server полностью опционален — он нужен только для синхронизации между устройствами, изолированных мультиаккаунтов (`1..10`) и запуска PC CLI-агента с телефона.
</details>

<details>
<summary><b>Как перенести задачи, привычки, историю Помодоро и чек-листы из TickTick?</b></summary>
<br />
Рекомендуется прямой read-only импорт локальной базы TickTick Desktop (`TickTick.db`) — переносятся все 17 исходных таблиц: списки, колонки Канбана, подзадачи, чек-листы, правила повторения, вложения, привычки, дневники, история Помодоро, шаблоны, фильтры и история поиска. Также поддерживаются Web CSV и Focus JSON. Подробнее: <a href="docs/ru/MIGRATION_TICKTICK.md">docs/ru/MIGRATION_TICKTICK.md</a>.
</details>

<details>
<summary><b>Может ли встроенный AI-агент или MCP-сервер удалить мои задачи?</b></summary>
<br />
Встроенный AI-агент никогда не меняет базу втихую: он всегда строит <b>Proposal-First Diff</b> из белого списка 25 операций. Одиннадцать деструктивных операций (`delete`, `trash`, `purge`, `wipe`, `bulk_delete`, `delete_list/tag/section/habit` и др.) жёстко заблокированы Core Delete Ban. Сущности с флагом `ai_protected` исключаются из контекста и мутаций, а перед применением сохраняется снимок для атомарного отката в 1 клик (`Undo Agent Run`). MCP-сервер по умолчанию read-only (11 инструментов) и требует явный флаг `--allow-write` для 6 пишущих инструментов.
</details>

<details>
<summary><b>Сколько RAM и диска требует опциональный мультиаккаунтный VPS-сервер?</b></summary>
<br />
Статический `musl`-сервер на Axum работает под жёсткими лимитами `systemd` <b>`MemoryHigh=48M` / `MemoryMax=96M`</b> с LRU-пулом SQLite (`max_open_dbs=2`, вытеснение через 5 минут простоя), обслуживая <b>от 1 до 10 изолированных пар ПК + телефон</b> (по умолчанию `2`). Хранилище блобов ограничено квотами на тенанта (`TICKLITE_BLOB_QUOTA_MB`, по умолчанию `500` МБ) и глобальной (`TICKLITE_GLOBAL_BLOB_QUOTA_MB`, по умолчанию `1000` МБ).
</details>

<details>
<summary><b>Как работают обновления на Windows и Android без потери данных?</b></summary>
<br />
В разделе `Настройки → О приложении` оба клиента проверяют GitHub Releases, показывают описание изменений, сверяют файл по `SHA256SUMS.txt` и ставят обновление поверх текущей версии (NSIS-установщик на Windows, `FileProvider` APK-установщик на Android) с полным сохранением SQLite-базы и настроек.
</details>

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
│   ├── screenshots/            # Обезличенные скриншоты Desktop и Android
│   └── social-preview.png      # Кастомная карточка превью 1280x640 для соцсетей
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
- **Обсуждения:** вопросы, сценарии использования и идеи — в [GitHub Discussions](https://github.com/0xAgentive/TickLite/discussions).
- **Лицензия:** распространяется под лицензией [MIT](LICENSE).

<p align="center">
  Если TickLite экономит вам время и помогает хранить задачи локально, ⭐ поможет другим найти проект!
</p>
