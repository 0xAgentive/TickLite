[🇬🇧 English](../TECHNICAL_PASSPORT.md) | **🇷🇺 Русский** | [← README.ru.md](../../README.ru.md)

# TickLite — Полный технический паспорт системы

> **Статус документа:** актуально по состоянию кода на релиз `v0.9.0` (2026-12-28).  
> **Версия workspace / Tauri:** `0.9.0` (`app.ticklite.client`).  
> **См. также:** [QUICKSTART.md](QUICKSTART.md), [AGENT_DEPLOY_PROMPT.md](AGENT_DEPLOY_PROMPT.md), [MIGRATION_TICKTICK.md](MIGRATION_TICKTICK.md).

---

## 1. Обзор и технологический стек

**TickLite** — локально-первый (local-first) менеджер задач, заметок, привычек, Помодоро и аналитики с минимальным потреблением RAM/CPU, двусторонней дельта-синхронизацией через собственный VPS (multi-account v5) и встроенным безопасным AI-агентом (включая удалённый запуск локального PC CLI-агента с телефона).

| Слой | Технологии | Расположение |
|---|---|---|
| Протокол синхронизации | Rust 2021, HLC, `SyncOp`, serde | `crates/ticklite-sync-proto/` |
| Ядро (OS-agnostic) | Rust 2021, SQLite (`rusqlite` bundled, WAL + FTS5), `chrono`, `chrono-tz`, `flate2`, `reqwest` (rustls), `csv`, `sha2` | `crates/ticklite-core/` |
| Sync-сервер VPS | Axum `0.8`, `tower-http` (gzip, limit), SQLite WAL, LRU pool | `crates/ticklite-sync-server/` |
| CLI & MCP stdio | Rust binary (`ticklite-cli`), JSON-RPC 2.0 | `crates/ticklite-cli/` |
| Оболочка (Desktop + Android) | Tauri v2, `tauri-plugin-fs` (`2`), `global-shortcut`, `windows-sys` | `src-tauri/` |
| Интерфейс | Svelte 5 (runes), TypeScript, CodeMirror 6, Vite | `ui/src/` |
| Android native layer | Kotlin (14 прикладных классов + `generated/*`), WorkManager, AlarmManager, AppWidgets | `src-tauri/gen/android/app/src/main/` |
| Прокси / деплой VPS | systemd (`MemoryHigh=48M`, `MemoryMax=96M`), Caddy (`127.0.0.1:3202`), PowerShell provisioner | `deploy/vps/` |

### Профиль сборки (`Cargo.toml`)
- `profile.release`: `lto = "thin"`, `codegen-units = 1`, `opt-level = "s"`, `strip = true`, `panic = "abort"`.
- Desktop WebView2 launch args (`tauri.conf.json`): `--js-flags=--max-old-space-size=128 --disable-features=msWebOOUI,msPdfOOUI,Translate,BackForwardCache --disable-background-networking --disable-component-update`.

---

## 2. Архитектура системы

```mermaid
flowchart LR
    subgraph Desktop["Windows Desktop (Tauri v2 + Svelte 5)"]
        UI_D["UI (main / popout / dock / toast / pomo-mini)"]
        CORE_D["ticklite-core + runtime_engine"]
        DB_D[("SQLite WAL + FTS5\n(30 таблиц)")]
        AI_D["ai_runner (CLI / API)\n+ Remote AI Worker"]
        MCP_D["mcp_http\n127.0.0.1:38451/mcp"]
        WIN["Win32 tray / hotkeys / media / icons"]
        UI_D <--> CORE_D
        CORE_D <--> DB_D
        CORE_D <--> AI_D
        CORE_D <--> MCP_D
        CORE_D <--> WIN
    end

    subgraph Android["Android (Kotlin + Tauri v2)"]
        UI_A["UI (mobile layout, Svelte 5)"]
        CORE_A["ticklite-core (libticklite_lib.so)"]
        DB_A[("SQLite WAL\n+ native_pending_actions")]
        KT["Kotlin layer (14 классов)\nAlarms / Widgets / QuickBall / Shortcuts"]
        WK["BackgroundReminderWorker\n(ограниченный delta pull напоминаний)"]
        UI_A <--> CORE_A
        CORE_A <--> DB_A
        KT <--> DB_A
        WK --> DB_A
    end

    subgraph VPS["VPS Multi-Account v5 (internal :3202)"]
        CADDY["Caddy TLS\n(zstd/gzip reverse proxy)"]
        SRV["ticklite-sync-server\n(LRU SQLite pool, max_tenants 1..10)"]
        TDB[("tenants/*/sync.db\n(7 таблиц на тенанта)")]
        BLOBS[("Blob storage\n(per-tenant & global quota)")]
        CADDY --> SRV
        SRV <--> TDB
        SRV <--> BLOBS
    end

    subgraph External["Внешние сервисы и локальные инструменты"]
        CLI["ticklite-cli (20 команд, mcp-stdio)"]
        OBS["Obsidian Vault (auto-sync)"]
        TG["Telegram Bot notifications"]
        CAL["Google / Outlook / ICS"]
        LLM["agy / claude / custom CLI\nOpenAI / Anthropic / Gemini / Ollama"]
    end

    CORE_D <-->|"HTTPS delta + snapshot\n+ blobs + /v1/ai/*"| CADDY
    CORE_A <-->|"HTTPS delta + snapshot\n+ blobs + /v1/ai/*"| CADDY
    AI_D <--> LLM
    CLI <--> DB_D
    CORE_D <--> OBS
    CORE_D --> TG
    CORE_D <--> CAL
```

---

## 3. Функциональный каталог (Desktop + Mobile)

### 3.1 Задачи, заметки и организация
- **Сущности:** `task` и `note` (`convert_item_kind`), списки (`lists`, виды `task`/`note`), секции (`sections`), иерархические метки (`tags`, закрепление, drag-and-drop порядок `reorder_tags`), подзадачи произвольной вложенности (`list_subtasks_tree`, `link_parent_item`), чек-листы с напоминаниями на пункт (`checklist_items`), шаблоны задач (`task_templates`), пользовательские фильтры (`custom_filters`), вложения (`attachments`, вставка изображений из буфера обмена, `content://` URI на Android через `tauri-plugin-fs`).
- **Умные представления:** `Inbox`, `Today`, `Tomorrow`, `Next7Days`, `AllOpen`, `Completed`, `Cancelled`, `Trash`, `Notes`, `List`, `Tag`, `Filter`.
- **Умный ввод (`smart_date.rs`):** RU/EN парсер дат, времени, тегов `#tag`, приоритета `!high`, повторов (`preview_quick_add` / `quick_add_item`), быстрые пресеты дат (`get_date_presets` / `save_date_presets`).
- **Повторы (`recurrence.rs`):** `RRULE` / `ERULE`, сохранение повторов при завершении задачи из нативных Android-уведомлений и виджетов (`drain_native_pending_actions` -> `toggle_complete`).
- **Отображение и UX:** список + Канбан (`KanbanBoard.svelte`), сортировка/группировка/разворот групп и подзадач (`ViewSortMenu`, `ViewOptionsMenu`), контекстное меню (`TaskContextMenu`), множественные массовые операции (`bulk_update_items`), история изменений (`item_activity`), история поиска (`search_history`), полнотекстовый поиск SQLite FTS5 (`search_fts`, `search_advanced`).
- **Ссылки в тексте (`linkParser.ts`):** кликабельные URL и Windows-пути (включая пути с пробелами и кириллицей, например `C:\Users\Alex\Drive\Projects\Q4 Report\Brief_01`), на Android — копирование пути в буфер обмена.

### 3.2 Календарь и внешние события
- Диапазонный запрос `query_calendar_range`, представление `CalendarView.svelte` (день/неделя/месяц).
- Подключение и синхронизация внешних календарей (`external_calendar_events`): Google Calendar (read-only и two-way), Outlook Calendar, произвольные ICS-ленты.

### 3.3 Помодоро, фокус и медиа
- Режимы `Pomodoro` и `Stopwatch`, счётчик серий и дневная цель, ручное добавление/удаление сессий (`list_focus_log`, `add_manual_focus_record`, `delete_focus_record`), настройка интервалов (`FocusSettingsModal`), импорт истории (`import_focus_history_file`).
- Встроенный генератор розового шума (`pinkNoise.svelte.ts`) — один владелец воспроизведения на окно.
- Системное управление медиаплеером Windows (`media_control.rs`, `MediaControlCard.svelte`: снимок, play/pause/prev/next, автопауза при старте/окончании фокуса).
- Плавающее мини-окно Помодоро (`PomoMiniWindow.svelte`), всплывающий оверлей тостов (`ToastOverlayWindow.svelte`) с кастомными рингтонами (`pick_custom_ringtone`, `read_custom_ringtone_data_url`) и единым флагом `play_sound` (без двойного проигрывания).

### 3.4 Привычки (Habits)
- Секции привычек (`habit_sections`), количественные и бинарные цели, серии (`current_streak`), календарь за месяц (`get_habit_month_detail`), журнал заметок по дням (`habit_journal`), архивация и экспорт в Markdown (`export_habit_markdown`).

### 3.5 Статистика и отчёты
- Расчёт комплексной аналитики (`stats.rs`: `day | week | month | year | all` + произвольный диапазон), обзор выполнения, задержки (`median_lead_hours`, `longest_overdue`), почасовой профиль фокуса, динамика привычек.
- Экспорт в Markdown (`export_statistics_markdown`), сохранение и облачная синхронизация отчётов (`stats_reports`, `/v1/stats/reports`).

### 3.6 Внешний вид, темы, типографика и i18n
- **2 базовые темы + генератор кастомного акцента (`theme.ts`):** `obsidian-neon` и `plum` (гармонизированы по Choice 1A: глубокие сливовые/тёмные CTA вместо едкого `#8a04ed`, нейтральный цвет непросроченных дат `--due-color`, приглушённые выполненные задачи и подзадачи).
- **Шкала типографики (`app.css`):** единые CSS-переменные `--fs-xs`, `--fs-sm`, `--fs-base`, `--fs-md`, `--fs-modal-title`, `--fs-title`, `--fs-title-mobile` и рабочий переключатель `:root[data-font-scale="large"]`.
- **Локализация RU/EN (`i18n.svelte.ts`):** полноценное переключение языка в Desktop, Mobile, Onboarding и нативных Android-строках (`res/values/strings.xml` и `res/values-en/strings.xml`).
- **Настройки и онбординг:** модульные вкладки настроек в `ui/src/lib/components/settings/*.svelte` (декомпозиция монолитного `SettingsSyncModal.svelte`, Choice 3A); мастер первого запуска `OnboardingWizard.svelte` v3 (отдельные потоки Desktop 5 шагов / Mobile 5 шагов, выбор языка на входе).
- **Безопасность приложения:** блокировка PIN-кодом (`set_app_lock_pin`, `has_app_lock_pin`, `verify_app_lock_pin`, хоткей `Ctrl+Alt+L`).

---

## 4. Локальная база данных SQLite (30 таблиц)

Файл БД по умолчанию: `%LOCALAPPDATA%\app.ticklite.client\ticklite.db` (Windows) / `~/.local/share/app.ticklite.client/ticklite.db` (Linux) / internal app storage (Android). Режим WAL + FTS5.

Определены в `crates/ticklite-core/src/db.rs`:

| № | Таблица | Назначение |
|---|---|---|
| 1 | `lists` | Списки задач и заметок (цвет, `view_mode`, архив, `ai_protected`) |
| 2 | `sections` | Секции внутри списков |
| 3 | `tags` | Иерархические метки (родитель, цвет, порядок, pin, `ai_protected`) |
| 4 | `items` | Основная таблица задач и заметок (`uid`, `parent_uid`, даты, `repeat_rrule`, `status`, `ai_protected`) |
| 5 | `search_history` | История поисковых запросов |
| 6 | `checklist_items` | Пункты чек-листов (статус, порядок, напоминание) |
| 7 | `item_tags` | Связь M:N между `items` и `tags` |
| 8 | `attachments` | Метаданные вложений (`sha256`, размер, путь, MIME) |
| 9 | `habit_sections` | Группировка привычек |
| 10 | `habits` | Определения привычек (цель, шаг, единица, `repeat_rrule`, напоминания) |
| 11 | `habit_journal` | Ежедневные заметки/эмодзи по привычкам |
| 12 | `stats_reports` | Сохранённые и синхронизируемые отчёты статистики |
| 13 | `habit_checkins` | Отметки выполнения привычек по дням |
| 14 | `focus_stats_baseline` | Базовые исторические счётчики Помодоро (при миграции) |
| 15 | `focus_sessions_log` | Журнал сессий фокуса |
| 16 | `reminder_queue` | Предвычисленная очередь напоминаний (обновляется при мутациях) |
| 17 | `task_templates` | Шаблоны создания задач |
| 18 | `custom_filters` | Пользовательские смарт-фильтры |
| 19 | `item_activity` | Журнал активности / истории изменений задач |
| 20 | `integration_connections` | Подключения Google/Outlook/ICS |
| 21 | `external_calendar_events` | Кэшированные события внешних календарей |
| 22 | `window_stickies` | Закреплённые всплывающие окна задач/заметок |
| 23 | `window_groups` | Группы окон Windows и их глобальные хоткеи |
| 24 | `app_settings` | Настройки приложения (JSON-значения по ключу) |
| 25 | `agent_runs` | История запусков AI-агента (`run_id`, провайдер, статус, diff) |
| 26 | `agent_run_snapshots` | Снимки состояния сущностей для отката `ai_rollback_run` |
| 27 | `sync_hlc_state` | Текущее состояние HLC-часов и курсоров синхронизации |
| 28 | `op_log` | Лог исходящих/входящих дельта-операций `SyncOp` |
| 29 | `items_fts` *(FTS5 virtual)* | Полнотекстовый индекс по задачам и заметкам |
| 30 | `native_pending_actions` *(on-demand)* | Очередь действий из нативных Android-уведомлений и виджетов |

---

## 5. VPS Sync Server (`ticklite-sync-server`, Multi-Account v5)

- **Архитектура:** изолированный сервис Axum на loopback-порту `127.0.0.1:3202`, мультиаккаунты (до `1..10`, по умолчанию `max_tenants=2`).
- **Управление памятью:** LRU-пул открытых SQLite-соединений (`max_open_dbs`, `1..4`, по умолчанию `2`), вытеснение простаивающих соединений старше 5 минут (`IDLE_DB_EVICT_MS = 300_000`), per-tenant квота блобов (`TICKLITE_BLOB_QUOTA_MB`, default `500`) и глобальная (`TICKLITE_GLOBAL_BLOB_QUOTA_MB`, default `1000`).
- **systemd (`deploy/vps/ticklite-sync.service`):** `MemoryHigh=48M`, `MemoryMax=96M`, `NoNewPrivileges=true`, `ProtectSystem=strict`, `ProtectHome=true`, `PrivateTmp=true`, `ReadWritePaths=/var/lib/ticklite`.
- **Provisioner (`deploy/vps/provision_ticklite_vps.ps1`):** не содержит захардкоженных персональных IP, доменов или ключей — принимает `TICKLITE_VPS_HOST`, `TICKLITE_VPS_SSH_KEY`, `TICKLITE_VPS_URL` или обязательные параметры; проверяет username строгим regex и кодирует в Base64; при бэкапе архивирует корневой `sync.db` и все `tenants/*/sync.db`.

### Переменные окружения сервера
`TICKLITE_BIND`, `TICKLITE_DB_PATH`, `TICKLITE_BLOB_DIR`, `TICKLITE_TOKEN_SHA256`, `TICKLITE_TENANTS_ROOT`, `TICKLITE_TENANTS_FILE`, `TICKLITE_MAX_TENANTS` (1..10), `TICKLITE_MAX_OPEN_DBS` (1..4), `TICKLITE_BLOB_QUOTA_MB`, `TICKLITE_GLOBAL_BLOB_QUOTA_MB`.

### Таблицы серверной БД (7 шт. на тенанта)
1. `server_ops` — журнал дельта-операций HLC.
2. `server_meta` — метаданные/курсоры сервера.
3. `server_stats_reports` — облачные отчёты статистики.
4. `server_shared_items` — публично расшаренные Markdown-заметки/задачи.
5. `server_ai_workers` — зарегистрированные локальные PC AI-воркеры (heartbeat).
6. `server_ai_jobs` — очередь удалённых заданий AI для CLI-воркера.
7. `server_auth_tokens` — токены аутентификации сессий мультиаккаунтов.

### HTTP-маршруты (20 `.route()`, 25 bindings)
| Группа | Маршрут | Методы |
|---|---|---|
| Health | `/health` | `GET` |
| Auth | `/v1/auth/login` | `POST` |
| Auth | `/v1/auth/me` | `GET` |
| Auth | `/v1/auth/logout` | `POST` |
| Sync | `/v1/sync/push` | `POST` |
| Sync | `/v1/sync/pull` | `GET` |
| Sync | `/v1/sync/snapshot` | `PUT`, `GET` |
| Stats | `/v1/stats/reports` | `PUT`, `GET` |
| Blobs | `/v1/blobs/quota` | `GET` |
| Blobs | `/v1/blobs/{sha256}` | `PUT`, `GET`, `DELETE` |
| Share | `/v1/share/items` | `POST`, `GET` |
| Share | `/v1/share/items/{token}` | `DELETE` |
| Public Share | `/s/{token_or_md}` | `GET` |
| Remote AI | `/v1/ai/worker/heartbeat` | `POST` |
| Remote AI | `/v1/ai/worker/status` | `GET` |
| Remote AI | `/v1/ai/jobs` | `POST` |
| Remote AI | `/v1/ai/jobs/claim` | `GET` |
| Remote AI | `/v1/ai/jobs/{id}` | `GET` |
| Remote AI | `/v1/ai/jobs/{id}/progress` | `POST` |
| Remote AI | `/v1/ai/jobs/{id}/complete` | `POST` |
| Remote AI | `/v1/ai/jobs/{id}/cancel` | `POST` |

*(Примечание: ровно 20 `.route(...)` вызовов в `crates/ticklite-sync-server/src/lib.rs`, включая многометодные `snapshot`, `reports`, `blobs/{sha256}`, `share/items` — всего 25 HTTP-обработчиков.)*

---

## 6. Реестр Tauri IPC команд (172 команды)

Все команды зарегистрированы в `generate_handler![]` в `src-tauri/src/lib.rs`:

- **Задачи, списки, метки и смарт-представления (25):** `get_sidebar_counts`, `query_smart_view`, `get_item_detail`, `preview_quick_add`, `quick_add_item`, `upsert_item`, `toggle_complete`, `move_to_trash`, `set_item_status`, `set_item_due`, `toggle_item_pin`, `move_item_to_list`, `set_item_tags`, `convert_item_kind`, `list_subtasks_tree`, `create_subtask`, `link_parent_item`, `duplicate_item`, `bulk_update_items`, `create_list`, `save_list_full`, `delete_list`, `create_tag`, `reorder_tags`, `toggle_tag_pin`.
- **Чек-листы, активность, шаблоны, фильтры (14):** `toggle_checklist_item`, `add_checklist_item`, `delete_checklist_item`, `set_checklist_reminder`, `list_item_activity`, `list_task_templates`, `save_task_template`, `create_template_from_item`, `delete_task_template`, `instantiate_template`, `list_custom_filters`, `save_custom_filter`, `delete_custom_filter`, `snooze_reminder`.
- **Вложения и поиск (10):** `attach_file_to_item`, `attach_clipboard_image`, `delete_attachment`, `get_attachment_preview`, `open_attachment`, `get_search_history`, `add_search_history`, `clear_search_history`, `search_fts`, `search_advanced`.
- **Представления, даты и системные ссылки (6):** `get_view_prefs`, `set_view_prefs`, `get_date_presets`, `save_date_presets`, `open_external_url`, `open_local_path`.
- **Экспорт, Obsidian и публичный шаринг (8):** `export_item_markdown`, `export_view_markdown`, `export_item_to_obsidian`, `sync_obsidian_vault_now`, `get_vps_blob_quota`, `share_item_markdown_cloud`, `list_cloud_shares`, `revoke_cloud_share`.
- **Уведомления, звук и системное медиа (9):** `test_notification`, `take_pending_toasts`, `hide_toast_overlay`, `pick_custom_ringtone`, `read_custom_ringtone_data_url`, `get_system_media_snapshot`, `control_system_media`, `pause_external_media`, `resume_external_media`.
- **Фокус / Помодоро и календарь (8):** `list_focus_log`, `add_manual_focus_record`, `delete_focus_record`, `update_focus_config`, `get_focus_snapshot`, `focus_action`, `query_calendar_range`, `import_focus_history_file`.
- **Привычки (10):** `list_habits`, `toggle_habit_today`, `toggle_habit_date`, `set_habit_checkin_value`, `save_habit_full`, `archive_habit`, `delete_habit`, `get_habit_month_detail`, `upsert_habit_journal`, `export_habit_markdown`.
- **Статистика (4):** `get_statistics_bundle`, `export_statistics_markdown`, `save_and_sync_statistics_report`, `list_statistics_reports`.
- **Настройки, диагностика, иконка и App Lock (15):** `get_app_prefs`, `save_app_prefs`, `set_app_icon`, `log_client_event`, `get_diag_log`, `get_diag_errors`, `get_diag_log_path`, `clear_diag_log`, `export_settings_bundle`, `preview_settings_bundle`, `import_settings_bundle`, `get_runtime_paths`, `set_app_lock_pin`, `has_app_lock_pin`, `verify_app_lock_pin`.
- **Интеграции и миграция (12):** `list_integrations`, `save_integration_connection`, `delete_integration_connection`, `list_external_calendar_events`, `start_integration_oauth`, `sync_integration_now`, `import_portable_vault`, `export_portable_ndjson`, `export_markdown_vault`, `detect_ticktick_desktop_db`, `import_ticktick_desktop_db`, `import_ticktick_csv`.
- **Синхронизация и аккаунты (10):** `push_full_snapshot`, `pull_full_snapshot`, `get_sync_config`, `get_sync_pairing_uri`, `save_sync_config`, `login_sync_account`, `get_sync_account_me`, `logout_sync_account`, `drain_native_pending_actions`, `trigger_sync_now`.
- **Telegram (4):** `get_telegram_prefs`, `save_telegram_prefs`, `test_telegram_notification`, `detect_local_telegram_config`.
- **Окна, Window Groups и Mini-Dock (25):** `open_popout_window`, `update_popout_target`, `window_control_action`, `is_window_maximized`, `get_platform_capabilities`, `toggle_window_pin`, `toggle_window_pin_smart`, `pin_window_group`, `show_and_recenter_window_dock`, `list_desktop_windows`, `list_window_groups`, `get_window_groups_status`, `save_window_group`, `reorder_window_groups`, `delete_window_group`, `capture_window_group`, `toggle_window_group`, `update_window_group_layout`, `pick_window_for_group`, `open_window_group_editor`, `resize_window_dock`, `save_window_dock_pos`, `set_window_dock_visible`, `toggle_window_in_group`, `quick_create_group_for_window`.
- **MCP и AI-агент (12):** `get_mcp_status`, `set_entity_ai_protected`, `ai_remote_worker_status`, `ai_list_models`, `ai_register_mcp`, `ai_register_claude_mcp`, `ai_propose_changes` *(поддерживает `run_id`)*, `ai_apply_proposal`, `ai_rollback_run`, `ai_list_runs`, `ai_cancel_run`, `ai_launch_tui`.

---

## 7. CLI (`ticklite-cli`, 20 команд)

Исходник: `crates/ticklite-cli/src/main.rs`. При отсутствии `--db` автоматически используется боевая локальная БД `ticklite.db`.

1. `mcp-stdio` (`--read-write | --allow-write`)
2. `overview` (`--format json|md`)
3. `view <kind>` (`--uid`, `--limit`, `--format json|md`)
4. `lists` (`--format json|md`)
5. `tags` (`--format json|md`)
6. `item <uid>` (`--format json|md`)
7. `calendar` (`--from`, `--to`)
8. `habits`
9. `focus`
10. `import <entities.ndjson>`
11. `import-desktop-db <TickTick.db>`
12. `export <out.ndjson>`
13. `export-vault <out_dir>`
14. `search <query>` (`--all`)
15. `eval-recurrence` (stdin JSON)
16. `eval-smart-date` (stdin text)
17. `export-snapshot-gz <out.json.gz>` *(реализована, но не упомянута в `print_help()`)*
18. `import-snapshot-gz <in.json.gz>` *(реализована, но не упомянута в `print_help()`)*
19. `import-focus-json <focus_history.json>` *(реализована, но не упомянута в `print_help()`)*
20. `stats` (`--period`, `--from`, `--to`, `--format json|md`)

---

## 8. MCP сервер (`mcp-stdio` + `mcp_http`)

- **Локальный HTTP endpoint (`src-tauri/src/mcp_http.rs`):** `http://127.0.0.1:<port>/mcp` (по умолчанию порт `38451`), `GET /health`, опциональная Bearer-авторизация, потокобезопасный `spawn_blocking` поверх общего `Arc<Mutex<Database>>`, при мутации эмитит `items:changed`.
- **17 инструментов (`crates/ticklite-core/src/mcp.rs`):**
  - *Чтение (11):* `get_overview`, `query_view`, `list_lists_and_sections`, `list_tags`, `list_filters`, `get_item_detail`, `query_calendar`, `list_habits`, `get_focus_stats`, `search_items`, `list_window_groups`.
  - *Запись (6, только при `allow_write = true`):* `create_item`, `update_item`, `complete_item`, `manage_checklist`, `create_subtask`, `set_item_tags`.
- **7 ресурсов:** `ticklite://overview`, `ticklite://view/today`, `ticklite://view/inbox`, `ticklite://lists`, `ticklite://tags`, `ticklite://habits`, `ticklite://focus`.

---

## 9. Встроенный AI-агент и модель безопасности

### Провайдеры (`src-tauri/src/ai_runner.rs` — 7 шт.)
1. `agy_cli` — Antigravity CLI.
2. `claude_code` — Claude Code CLI (`detect_claude_binary`).
3. `custom_cli` — произвольный CLI (регистрирует PID в `ACTIVE_AI_PIDS` для отмены через `ai_cancel_run`).
4. `openai_compat` — OpenAI и совместимые эндпоинты (вкл. DeepSeek).
5. `anthropic` — Anthropic Messages API.
6. `gemini` — Google Gemini API.
7. `ollama` — локальная Ollama.

### Безопасный протокол `AiChangeSet` (`crates/ticklite-core/src/ai.rs`)
- **25 разрешённых операций:** `create_task`, `create_subtask`, `update_task`, `move_task`, `set_priority`, `pin_task`, `set_schedule`, `batch_reschedule`, `add_tag`, `remove_tag`, `split_checklist`, `set_checklist`, `complete_task`, `reopen_task`, `cancel_task`, `create_list`, `create_section`, `create_tag`, `pin_tag`, `create_habit`, `update_habit`, `checkin_habit`, `update_focus_config`, `create_filter`, `create_template`.
- **Core Delete Ban (11 заблокированных операций):** `delete`, `delete_task`, `trash`, `purge`, `remove_task`, `bulk_delete`, `wipe`, `delete_list`, `delete_tag`, `delete_section`, `delete_habit`.
- **Щит `ai_protected`:** действует на уровне задачи, родителя, списка (исходного и целевого) и меток.
- **Откат и контроль выполнения:** предварительный diff (`preview_changeset`), сохранение снимков в `agent_run_snapshots`, полный откат `ai_rollback_run`, клиентский `run_id` для прогресса и отмены (`ai_cancel_run`).
- **Контекст по экрану:** специализированный payload для `task`, `overdue`, `list`, `tag`, `calendar`, `pomodoro`, `habits`, `statistics`.
- **Remote CLI Worker (Android -> PC):** мобильное приложение отправляет задачу на VPS (`/v1/ai/jobs`); запущенный Desktop-клиент забирает её (`/v1/ai/jobs/claim`), исполняет на локальном CLI и стримит прогресс обратно.

---

## 10. Особенности Desktop (Windows) и Android (Kotlin)

### Windows Desktop (`src-tauri/src/desktop.rs`, `runtime_engine.rs`)
- **Трей и жизненный цикл:** закрытие окна уничтожает WebView2, оставляя лёгкий фоновый процесс (напоминания, Помодоро, Obsidian auto-sync, Remote AI worker).
- **Глобальные хоткеи:** `Ctrl+Alt+O` (открыть), `Ctrl+Alt+A` (быстрое добавление/открыть), `Ctrl+Alt+P` (Помодоро старт/пауза), `Ctrl+Alt+L` (App Lock PIN), плюс динамические хоткеи для Window Groups и `F12` внутри popout-окон.
- **Иконка приложения:** `icon.ico` с 8 кадрами (`16, 20, 24, 32, 48, 64, 128, 256 px`), раздельные чёткие `128px` / `32px` Win32 `HICON` с очисткой предыдущих дескрипторов; синхронна мобильному круглому значку `ic_launcher_round.png`.
- **Per-monitor DPI и фокус:** `clamp_bounds_to_monitors` учитывает `scale_hint` и физические `min_w`/`min_h`; `window_control_action("focus")` поднимает окно на передний план Windows; `resize_window_dock` допускает высоту до `360.0` (под раскрывающееся меню `.dock-menu`).
- **Единый источник звука:** `dispatch_platform_notification` возвращает `bool` (`native_played`), событие `pomo:completed` / `reminder:due` передаёт явный флаг `play_sound`, исключая двойное проигрывание.
- **Автозапуск Windows:** запись в `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` с флагом `--autostart`.

### Android (`src-tauri/gen/android/app/src/main/java/app/ticklite/client/`)
- **14 прикладных Kotlin-классов:**
  1. `MainActivity.kt` — `TickLiteAndroid` JS-мост, off-main-thread чтение/инициализация SQLite, обработка intent/shortcut, права и каналы уведомлений, Share text export.
  2. `NativeDbExecutor.kt` — выделенный однопоточный/безопасный исполнитель SQLite для нативного слоя.
  3. `ReminderScheduler.kt` — планирование `AlarmManager`, локальные каналы уведомлений, RU/EN-строки.
  4. `ReminderAlarmReceiver.kt` — приём точных будильников напоминаний.
  5. `ReminderActionReceiver.kt` — действия из шторки уведомлений (`goAsync()` + транзакционная запись в `native_pending_actions`).
  6. `BackgroundReminderWorker.kt` — лёгкий ограниченный delta pull (`limit=50`) без сдвига `sync_last_seq`, проверка локальных напоминаний и обновление виджетов при Doze; полная HLC-синхронизация выполняется основным движком Rust при открытии приложения.
  7. `BootReceiver.kt` — восстановление напоминаний после перезагрузки устройства.
  8. `TodayWidgetProvider.kt` — виджет задач «Сегодня» с фильтрацией скрытых списков.
  9. `FocusWidgetProvider.kt` — виджет Помодоро (нативный `<Chronometer>`).
  10. `QuickBallService.kt` — плавающий шар быстрого захвата (FGS, обработка поворота экрана).
  11. `QuickAddTileService.kt` — плитка в шторке быстрых настроек Android.
  12. `ProcessTextActivity.kt` — создание задачи из выделенного текста в любом приложении.
  13. `ShortcutDispatchActivity.kt` — диспетчер ярлыков рабочего стола и нажатий с виджетов.
  14. `ShortcutManagerHelper.kt` — динамические ярлыки при долгом нажатии на иконку лаунчера.
- **Ресурсы локализации:** `res/values/strings.xml` (RU) и `res/values-en/strings.xml` (EN).
- **Доступ к `content://` URI:** `tauri-plugin-fs` (`2`) в `src-tauri/src/lib.rs` (хелперы `read_path_or_uri_bytes` / `write_path_or_uri_bytes`) с определением расширения по magic bytes для кастомных рингтонов.

---

## 11. Интеграции, импорт и экспорт

- **Миграция из TickTick:** прямой импорт десктопной SQLite-базы (`detect_ticktick_desktop_db`, `import_ticktick_desktop_db` — проекты, колонки, задачи, чек-листы, напоминания, вложения, привычки, Помодоро, фильтры, шаблоны, история поиска) + импорт CSV (`import_ticktick_csv`).
- **Устойчивость синхронизации и бэкапов (`v0.7.0`):** пополевая LWW-конвергенция `sync_item_field_hlc` для частичных `Patch`-операций, защита границы снапшота заголовком `x-base-seq`, полный архив `.tlbackup` (`TLBK0001`) с вложениями и SQLite Online Backup API перед автообновлением.
- **Portable Vault v2:** NDJSON (`import_portable_vault`, `export_portable_ndjson`), Markdown-дерево (`export_markdown_vault`), gzip-снимок (`export-snapshot-gz` / `import-snapshot-gz`).
- **Obsidian:** ручной экспорт (`export_item_to_obsidian`) и фоновая двусторонняя автосинхронизация (`poll_obsidian_sync_tick`).
- **Telegram:** уведомления через бот (`telegram.rs`, автообнаружение локального конфига `detect_local_telegram_config`).
- **Календари:** Google Calendar (read-only / two-way), Outlook Calendar, ICS (`integrations.rs`).

---

## 12. Диагностика и известные ограничения

- **Диагностика и обновления (`src-tauri/src/diag.rs`, `src-tauri/src/updater.rs`):** `ticklite-diag.jsonl` и `ticklite-errors.jsonl` (в директории логов приложения + зеркало, доступны через IPC `get_diag_log`, `get_diag_errors`, `get_diag_log_path`, `clear_diag_log`), плюс встроенное обновление через GitHub Releases (`check_app_update`, `download_and_install_update` с проверкой `SHA256SUMS.txt`) и изолированный демо-режим (`get_demo_mode_status`, `toggle_demo_mode`, `reset_demo_mode`).
- **Известные ограничения (честный статус):**
  - Фоновый Android `BackgroundReminderWorker.kt` выполняет только лёгкий ограниченный pull напоминаний (`limit=50`) без сдвига `sync_last_seq` в спящем режиме; полная HLC-синхронизация с облаком происходит при активном приложении (Rust runtime).
  - Системное управление медиа (`media_control.rs`) и плавающий док окон (`WindowDock`) доступны только на Windows Desktop.
  - Завершение повторяющихся задач из нативного Android-уведомления ставится в `native_pending_actions` и пересчитывает `repeat_rrule` при следующем вызове `drain_native_pending_actions` в Rust.
  - Подкоманды CLI `export-snapshot-gz`, `import-snapshot-gz`, `import-focus-json` работают в `main.rs`, но не перечислены в `print_help()`.
  - Удалённый запуск CLI-агента с мобильного телефона требует работающего ПК-клиента TickLite с доступом к VPS и установленному CLI/API-ключу.
