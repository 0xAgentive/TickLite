<script lang="ts">
  import {
    api,
    type AiModelsDiscoveryDto,
    type AiProviderKind,
    type AppPrefsDto,
    type CloudShareDto,
    type DatePresetDto,
    type IntegrationConnectionDto,
    type McpStatusDto,
    type RemoteAiWorkerStatusDto,
    type RuntimePathsDto,
    type SidebarSectionId,
    type SmartListVisibility,
    type SyncConfigDto,
    type TelegramPrefsDto,
    type VpsBlobQuotaDto,
  } from "../api";
  import { formatDateTimeByPrefs } from "../dateFormat";
  import { isEn, t } from "../i18n.svelte";
  import { platform } from "../platform.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";
  import SettingsAboutTab from "./settings/SettingsAboutTab.svelte";
  import SettingsAiMcpTab from "./settings/SettingsAiMcpTab.svelte";
  import SettingsAppearanceTab from "./settings/SettingsAppearanceTab.svelte";
  import SettingsIntegrationsTab from "./settings/SettingsIntegrationsTab.svelte";
  import SettingsMoreTab from "./settings/SettingsMoreTab.svelte";
  import SettingsNotificationsTab from "./settings/SettingsNotificationsTab.svelte";
  import SettingsOverviewTab from "./settings/SettingsOverviewTab.svelte";

  const navItems: { id: typeof store.settingsSection; labelKey: Parameters<typeof t>[0]; icon: string }[] = [
    { id: "modules", labelKey: "settingsModules", icon: "layers" },
    { id: "smart_list", labelKey: "settingsSmartList", icon: "list" },
    { id: "notifications", labelKey: "settingsNotifications", icon: "bell" },
    { id: "dates", labelKey: "settingsDates", icon: "clock" },
    { id: "appearance", labelKey: "settingsAppearance", icon: "palette" },
    { id: "more", labelKey: "settingsMore", icon: "sliders" },
    { id: "integrations", labelKey: "settingsIntegrations", icon: "cloud" },
    { id: "mcp", labelKey: "settingsMcp", icon: "terminal" },
    { id: "hotkeys", labelKey: "settingsHotkeys", icon: "keyboard" },
    { id: "about", labelKey: "settingsAbout", icon: "info" },
  ];
  let visibleNavItems = $derived(
    navItems.filter((n) => (n.id === "hotkeys" ? platform.caps.global_hotkeys : true)),
  );
  const navGroups: {
    id: string;
    labelRu: string;
    labelEn: string;
    items: (typeof store.settingsSection)[];
  }[] = [
    { id: "general", labelRu: "Основное", labelEn: "General", items: ["modules", "smart_list", "dates", "appearance"] },
    { id: "behavior", labelRu: "Поведение и уведомления", labelEn: "Behavior & Alerts", items: ["notifications", "more", "hotkeys"] },
    { id: "data_ai", labelRu: "Данные, синк и ИИ", labelEn: "Data, Sync & AI", items: ["integrations", "mcp", "about"] },
  ];

  let mobileOverviewActive = $state(false);
  let lastClosedSection: typeof store.settingsSection = store.settingsSection;
  let wasModalOpen = false;
  let scrollEl: HTMLDivElement | undefined = $state();
  let defaultListOpen = $state(false);
  let suppressEscapeClose = false;

  function sectionSubtitle(id: typeof store.settingsSection): string {
    const en = isEn();
    if (mobileOverviewActive && platform.caps.is_mobile) {
      return en ? "Theme, VPS sync status, and quick toggles." : "Тема, статус синхронизации VPS и быстрые тумблеры.";
    }
    switch (id) {
      case "modules":
        return en ? "Enable or hide major workspace tabs to keep TickLite focused." : "Включайте и скрывайте крупные разделы, чтобы убрать лишнее с экрана.";
      case "smart_list":
        return en ? "Control how smart lists, task insertion, and sidebar sections behave." : "Порядок новых и просроченных задач, видимость умных списков и секций.";
      case "notifications":
        return en ? "Reminder delivery, snooze presets, sound, and optional Telegram bot." : "Способ доставки напоминаний, звуки, кнопки откладывания и Telegram-бот.";
      case "dates":
        return en ? "Date/time format, first day of the week, time zones, and quick presets." : "Форматы дат и времени, начало недели, часовые пояса и быстрые пресеты.";
      case "appearance":
        return en ? "Language, color theme, accent, typography, and density options." : "Язык, цветовая тема, акцент, плотность списка и шрифт.";
      case "more":
        return en
          ? (platform.caps.is_mobile ? "Task defaults, mobile swipes, quick add tools, templates, and app lock." : "Task defaults, smart recognition, templates, startup, and app lock.")
          : (platform.caps.is_mobile ? "Умолчания задач, свайпы, быстрое добавление, шаблоны и PIN-блокировка." : "Умолчания задач, распознавание, шаблоны, автозапуск и блокировка.");
      case "integrations":
        return en ? "Multi-account VPS sync, external calendars, migration, and backups." : "Мультиаккаунт VPS-синхронизации, календари, миграция из TickTick и бэкапы.";
      case "mcp":
        return en
          ? (platform.caps.local_mcp_server ? "Local CLI / HTTP AI agent, Mobile Remote Relay, AI Shield, and MCP." : "PC Relay over VPS or standalone HTTP API, AI Shield, and system prompt.")
          : (platform.caps.local_mcp_server ? "Локальный AI-агент (CLI/API), релей для телефона, щит защиты и MCP." : "ПК-релей через VPS или автономный HTTP API, щит защиты и промпт.");
      case "hotkeys":
        return en ? "Global and in-app keyboard shortcuts for fast triage." : "Быстрые сочетания клавиш для работы без мыши.";
      default:
        return en ? "App info, Setup Wizard, and local diagnostic logs." : "Сведения о версии, мастер настройки и диагностический лог ошибок.";
    }
  }

  function navLabel(item: (typeof navItems)[number]): string {
    if (item.id === "mcp" && !platform.caps.local_mcp_server) {
      return isEn() ? "AI Agent" : "AI-агент";
    }
    return t(item.labelKey);
  }

  let effectiveAiProvider = $derived.by((): AiProviderKind => {
    const k = store.appPrefs.ai.provider_kind;
    if (!platform.caps.local_cli_ai) {
      if (k === "desktop_relay") return "desktop_relay";
      if (k === "agy_cli" || k === "claude_code" || k === "custom_cli") {
        return store.syncConfigured ? "desktop_relay" : "openai_compat";
      }
    }
    return k;
  });

  // Live Settings Search index
  let settingsQuery = $state("");
  let settingsSearchEl: HTMLInputElement | undefined = $state();
  let highlightedSettingId = $state<string | null>(null);
  let highlightTimer: ReturnType<typeof setTimeout> | undefined;

  type SettingsSearchItem = {
    id: string;
    section: typeof store.settingsSection;
    title: string;
    keywords: string;
  };
  let SETTINGS_SEARCH_INDEX = $derived.by((): SettingsSearchItem[] => {
    const en = isEn();
    return [
      { id: "insert_position", section: "smart_list", title: en ? "New task position (top / bottom of list)" : "Позиция новых задач (сверху / внизу списка)", keywords: "расположение новых задач сверху внизу порядок добавление insert new task position top bottom" },
      { id: "overdue_position", section: "smart_list", title: en ? "Overdue tasks position" : "Позиция просроченных задач", keywords: "просроченные сверху внизу overdue position top bottom" },
      { id: "smart_vis", section: "smart_list", title: en ? "Smart list visibility" : "Видимость умных списков", keywords: "сегодня завтра все входящие заметки метки выполнено корзина показать скрыть smart list visibility today tomorrow inbox notes tags completed trash show hide" },
      { id: "sidebar_order", section: "smart_list", title: en ? "Sidebar section order" : "Порядок разделов боковой панели", keywords: "сайдбар секции группы окон порядок перестановка sidebar section order window groups" },
      { id: "modules_cal", section: "modules", title: en ? "Modules: Calendar, Pomodoro, Habits, Statistics, AI, Notes" : "Модули: Календарь, Помодоро, Привычки, Статистика, ИИ, Заметки", keywords: "календарь помодоро фокус привычки статистика ии ai заметки мини-док dock модули calendar pomodoro focus habits statistics notes modules" },
      { id: "notif_mode", section: "notifications", title: platform.caps.is_desktop ? (en ? "Notification mode (overlay / Windows Toast)" : "Режим уведомлений (оверлей / Windows Toast)") : (en ? "Android notification and reminder mode" : "Режим уведомлений и напоминаний Android"), keywords: "уведомления уведомление оверлей системные toast звук громкость тихие часы notifications overlay system sound volume quiet hours snooze" },
      { id: "tg_bot", section: "notifications", title: en ? "Telegram notification bot" : "Telegram-бот уведомлений", keywords: "telegram tg бот токен chat id перерыв помодоро шаблон bot token break pomodoro template" },
      { id: "date_format", section: "dates", title: en ? "Date & time format, week start, time zone" : "Формат даты, времени, начало недели, часовой пояс", keywords: "дата время 24ч 12ч понедельник воскресенье неделя timezone tz date time format monday sunday week" },
      { id: "language-top", section: "appearance", title: en ? "Interface language (RU / EN)" : "Язык интерфейса (RU / EN)", keywords: "язык русский английский language russian english locale i18n" },
      { id: "theme_icons", section: "appearance", title: platform.caps.is_desktop ? (en ? "Antigravity Neon theme, accent color, app icon, font" : "Тема Antigravity Neon, акцентный цвет, иконка, шрифт") : (en ? "Antigravity Neon theme, accent color, font" : "Тема Antigravity Neon, акцентный цвет, шрифт"), keywords: "тема antigravity neon неон фиолетовый акцент цвет background foreground hex иконка логотип шрифт плотность компактный theme accent color icon logo font density compact" },
      ...(platform.caps.is_mobile
        ? [
            { id: "mobile_detail_style", section: "appearance" as const, title: en ? "Task details style (page / dialog)" : "Стиль подробностей задачи (страница / диалог)", keywords: "подробности задачи страница диалог лист sheet mobile detail style page dialog" },
            { id: "mobile_bottom_nav", section: "appearance" as const, title: en ? "Mobile bottom navigation tabs" : "Нижняя панель навигации (вкладки)", keywords: "нижняя панель навигация вкладки подписи bottom nav tabs labels" },
            { id: "mobile_gestures", section: "more" as const, title: en ? "Task swipe gestures (left / right)" : "Жесты свайпа задач (влево / вправо)", keywords: "жесты свайп swipe действия влево вправо удалить срок метка gestures left right delete due tag" },
            { id: "mobile_quick_add_cfg", section: "more" as const, title: en ? "Quick Add, Quick Ball, and text selection menu" : "Быстрое добавление, Быстрый мяч и меню текста", keywords: "быстрое добавление быстрый мяч quick ball текст уведомление строка состояния quick add text notification status bar" },
            { id: "mobile_shortcuts_cfg", section: "more" as const, title: en ? "App icon shortcuts (up to 4)" : "Ярлыки иконки приложения (до 4)", keywords: "ярлыки shortcut иконка длительное нажатие лаунчер launcher app icon shortcuts" },
          ]
        : []),
      { id: "defaults_more", section: "more", title: en ? "New task defaults (list, date, priority, checklist)" : "Умолчания новых задач (список, дата, приоритет, чек-лист)", keywords: "умолчания приоритет метка длительность напоминание чек-лист пресеты defaults priority tag duration reminder checklist presets" },
      { id: "jedi_rituals", section: "more", title: en ? "Daily Rhythm notifications (morning, evening, weekly)" : "Уведомления о «Ритме дня» (утро, вечер, обзор недели)", keywords: "ритм дня ритуал утро вечер обзор недели уведомления джедай jedi ritual morning evening weekly ping" },
      { id: "app_lock", section: "more", title: platform.caps.is_desktop ? (en ? "Windows startup, tray, PIN / app lock" : "Автозапуск Windows, трей, PIN / блокировка") : (en ? "PIN code and app lock" : "PIN-код и блокировка приложения"), keywords: "автозапуск windows трей pin пароль блокировка lock startup tray password" },
      { id: "templates", section: "more", title: en ? "Task templates" : "Шаблоны задач", keywords: "шаблон шаблоны template templates" },
      { id: "sync_vps", section: "integrations", title: platform.caps.is_desktop ? (en ? "Server sync and Obsidian Vault" : "Синхронизация с сервером и Obsidian Vault") : (en ? "VPS sync and export" : "Синхронизация с сервером VPS и экспорт"), keywords: "синхронизация сервер vps obsidian vault backup csv импорт экспорт google outlook gmail sync server import export" },
      { id: "mcp_ai", section: "mcp", title: platform.caps.local_mcp_server ? (en ? "AI agent, CLI, MCP server, and tokens" : "ИИ-агент, CLI, MCP-сервер и токены") : (en ? "AI agent and HTTP API keys" : "AI-агент и HTTP API ключи"), keywords: "ии ai mcp agy claude api токен bearer модель openai gemini anthropic token model" },
      { id: "hotkeys_list", section: "hotkeys", title: en ? "Keyboard shortcuts" : "Горячие клавиши", keywords: "горячие клавиши хоткеи shortcut hotkeys ctrl alt f12" },
      { id: "diag_about", section: "about", title: en ? "About and diagnostic error log" : "О приложении и диагностический лог ошибок", keywords: "лог диагностика ошибки версия about debug log diagnostics errors version" },
    ];
  });

  let searchResults = $derived.by(() => {
    const q = settingsQuery.trim().toLowerCase();
    if (!q) return [];
    const tokens = q.split(/\s+/).filter(Boolean);
    return SETTINGS_SEARCH_INDEX.filter((item) => {
      if (item.section === "hotkeys" && !platform.caps.global_hotkeys) return false;
      const hay = `${item.title} ${item.keywords}`.toLowerCase();
      return tokens.every((tk) => hay.includes(tk));
    }).slice(0, 8);
  });

  function selectSection(id: typeof store.settingsSection) {
    mobileOverviewActive = false;
    store.settingsSection = id;
    busyMsg = null;
    busyErr = null;
    if (id === "about") void refreshDiag();
    if (id === "mcp") {
      void refreshMcpInfo();
      void discoverAiModels();
    }
    if (id === "integrations") {
      void refreshSyncConfigOnly();
      void refreshVpsExtras();
    }
  }

  function jumpToSetting(hit: SettingsSearchItem) {
    selectSection(hit.section);
    settingsQuery = "";
    highlightedSettingId = hit.id;
    clearTimeout(highlightTimer);
    highlightTimer = setTimeout(() => {
      highlightedSettingId = null;
    }, 2000);
    setTimeout(() => {
      const el = document.querySelector(`[data-setting-id="${hit.id}"]`);
      el?.scrollIntoView({ behavior: "smooth", block: "center" });
    }, 80);
  }

  function handlePopoverDismissed() {
    suppressEscapeClose = true;
    queueMicrotask(() => {
      suppressEscapeClose = false;
    });
  }

  function closeModal() {
    defaultListOpen = false;
    store.settingsModalOpen = false;
  }

  // Register Back handler (Android hardware back / unified stack)
  $effect(() => {
    if (!store.settingsModalOpen) return;
    return store.pushBackHandler(() => {
      if (defaultListOpen) {
        defaultListOpen = false;
        return true;
      }
      store.settingsModalOpen = false;
      return true;
    });
  });

  // Reset .st-scroll scrollTop on every tab switch and auto-center active mobile tab pill
  $effect(() => {
    const _open = store.settingsModalOpen;
    const _key = `${mobileOverviewActive}:${store.settingsSection}`;
    void _open;
    void _key;
    if (scrollEl) {
      scrollEl.scrollTop = 0;
    }
    if (_open && platform.caps.is_mobile) {
      requestAnimationFrame(() => {
        const activeBtn = document.querySelector(".st-nav-list .st-nav-btn.active") as HTMLElement | null;
        activeBtn?.scrollIntoView({ behavior: "smooth", inline: "center", block: "nearest" });
      });
    }
  });

  // Shared state across tabs
  let syncEndpoint = $state("");
  let syncCfg = $state.raw<SyncConfigDto | null>(null);
  let syncAccountMe = $state<{ username: string; label: string; tenant_id: string } | null>(null);
  let vpsQuota = $state<VpsBlobQuotaDto | null>(null);
  let cloudShares = $state<CloudShareDto[]>([]);
  let integrations = $state.raw<IntegrationConnectionDto[]>([]);
  let presetsDraft = $state<DatePresetDto[]>([]);
  let ticktickDbPath = $state("");
  let busyMsg = $state<string | null>(null);
  let busyErr = $state<string | null>(null);
  let diagLines = $state.raw<string[]>([]);
  let diagPath = $state("");
  let loadedSettingsOnce = false;

  let tgPrefs = $state<TelegramPrefsDto>({
    enabled: false,
    bot_token: "",
    chat_id: "",
    proxy_fallback_url: "",
    quiet_hours_enabled: false,
    quiet_start: "23:00",
    quiet_end: "08:00",
    events: {
      pomo_start: true,
      pomo_end: true,
      break_start: true,
      break_end: true,
      pomo_stop: false,
      stopwatch_end: false,
      task_reminder: false,
    },
    format_preset: "concise",
    per_event_templates: false,
    template: "{emoji} TickLite: {event} ({duration})\n📌 {task}",
    event_templates: {},
  });
  let tgLocalDetected = $state<[string, string] | null>(null);

  let mcpStatus = $state<McpStatusDto | null>(null);
  let runtimePaths = $state<RuntimePathsDto | null>(null);
  let aiDiscovery = $state<AiModelsDiscoveryDto | null>(null);
  let aiDiscoverLoading = $state(false);
  let remoteWorkerStatus = $state.raw<RemoteAiWorkerStatusDto | null>(null);
  let checkingRemoteWorker = $state(false);

  let smartListRows = $derived<{ key: string; label: string; icon: string }[]>([
    { key: "all_open", label: t("allOpen"), icon: "layers" },
    { key: "today", label: t("today"), icon: "sun" },
    { key: "tomorrow", label: t("tomorrow"), icon: "sunrise" },
    { key: "next7_days", label: t("next7Days"), icon: "calendar-week" },
    { key: "inbox", label: t("inbox"), icon: "inbox" },
    { key: "notes", label: t("notes"), icon: "note" },
    { key: "tags", label: t("tags"), icon: "tag" },
    { key: "completed", label: t("completed"), icon: "check-circle" },
    { key: "cancelled", label: t("cancelled"), icon: "ban" },
    { key: "trash", label: t("trash"), icon: "trash" },
  ]);

  let sidebarSectionLabels = $derived<Record<SidebarSectionId, { label: string; icon: string }>>({
    smart: { label: isEn() ? "Smart Views (Today, Tomorrow, Inbox, Notes)" : "Категории (Сегодня, Завтра, Входящие, Заметки)", icon: "sun" },
    lists: { label: t("lists"), icon: "list" },
    filters: { label: t("filters"), icon: "sliders" },
    tags: { label: t("tags"), icon: "tag" },
    window_groups: { label: t("windowGroups"), icon: "layers" },
  });
  const defaultSectionOrder: SidebarSectionId[] = ["smart", "lists", "filters", "tags", "window_groups"];

  function currentSectionOrder(): SidebarSectionId[] {
    const raw = store.appPrefs.sidebar_section_order;
    const base = Array.isArray(raw) && raw.length === defaultSectionOrder.length ? raw : defaultSectionOrder;
    return platform.caps.window_groups ? base : base.filter((k) => k !== "window_groups");
  }

  function moveSidebarSection(idx: number, dir: -1 | 1) {
    const next = [...currentSectionOrder()];
    const swapIdx = idx + dir;
    if (swapIdx < 0 || swapIdx >= next.length) return;
    [next[idx], next[swapIdx]] = [next[swapIdx], next[idx]];
    void store.saveAppPrefs({ sidebar_section_order: next });
  }

  function selectThemePreset(id: AppPrefsDto["theme"]) {
    void store.saveAppPrefs({
      theme: id,
      custom_background: null,
      custom_foreground: null,
      custom_accent: null,
    });
  }

  function updateModules(patch: Partial<AppPrefsDto["enabled_modules"]>) {
    void store.saveAppPrefs({
      enabled_modules: { ...store.appPrefs.enabled_modules, ...patch },
    });
  }

  function updateDateTime(patch: Partial<AppPrefsDto["date_time"]>) {
    void store.saveAppPrefs({
      date_time: { ...store.appPrefs.date_time, ...patch },
    });
  }

  function updateVisibility(key: string, val: SmartListVisibility) {
    void store.saveAppPrefs({
      smart_list_visibility: {
        ...store.appPrefs.smart_list_visibility,
        [key]: val,
      },
    });
  }

  function updateDefaults(patch: Partial<AppPrefsDto["defaults"]>) {
    void store.saveAppPrefs({
      defaults: {
        ...store.appPrefs.defaults,
        ...patch,
      },
    });
  }

  async function saveTg(next: TelegramPrefsDto) {
    tgPrefs = next;
    await api.saveTelegramPrefs(next);
  }

  async function savePresets() {
    busyErr = null;
    await api.saveDatePresets(presetsDraft);
    await store.refreshDatePresets();
    busyMsg = isEn() ? "Date presets saved" : "Пресеты дат сохранены";
  }

  async function refreshSyncConfigOnly() {
    try {
      const cfg = await api.getSyncConfig();
      syncCfg = cfg;
      syncEndpoint = cfg.endpoint_url || "";
    } catch {
      // safe preview
    }
  }

  async function refreshVpsExtras() {
    if (!store.syncConfigured) {
      vpsQuota = null;
      cloudShares = [];
      return;
    }
    try {
      const [qRes, sRes, meRes] = await Promise.allSettled([
        api.getVpsBlobQuota(),
        api.listCloudShares(),
        api.getSyncAccountMe(),
      ]);
      if (qRes.status === "fulfilled") vpsQuota = qRes.value;
      if (sRes.status === "fulfilled") cloudShares = sRes.value;
      if (meRes.status === "fulfilled" && meRes.value) {
        syncAccountMe = {
          username: meRes.value.username,
          label: meRes.value.label,
          tenant_id: meRes.value.tenant_id,
        };
      }
    } catch {
      // safe preview
    }
  }

  async function refreshMcpInfo() {
    try {
      const [st, rp] = await Promise.all([api.getMcpStatus(), api.getRuntimePaths()]);
      mcpStatus = st;
      runtimePaths = rp;
    } catch {
      // safe preview
    }
  }

  async function checkRemoteWorker() {
    checkingRemoteWorker = true;
    try {
      remoteWorkerStatus = await api.aiRemoteWorkerStatus();
    } catch {
      remoteWorkerStatus = null;
    } finally {
      checkingRemoteWorker = false;
    }
  }

  async function discoverAiModels() {
    aiDiscoverLoading = true;
    try {
      const ai = store.appPrefs.ai;
      aiDiscovery = await api.aiListModels(effectiveAiProvider, ai.api_base_url, ai.api_key);
      if (!platform.caps.local_cli_ai) {
        void checkRemoteWorker();
      }
    } catch {
      // safe preview
    } finally {
      aiDiscoverLoading = false;
    }
  }

  async function refreshDiag() {
    const [lines, path] = await Promise.all([api.getDiagLog(150), api.getDiagLogPath()]);
    diagLines = lines;
    diagPath = path;
  }

  async function refreshIntegrations() {
    integrations = await api.listIntegrations();
  }

  async function loadSettingsData() {
    try {
      const [cfg, presets, tgLoaded, localBridge, detectedTtDb] = await Promise.all([
        api.getSyncConfig(),
        api.getDatePresets(),
        api.getTelegramPrefs(),
        api.detectLocalTelegramConfig(),
        api.detectTicktickDesktopDb(),
        refreshIntegrations(),
        refreshDiag(),
      ]);
      syncCfg = cfg;
      syncEndpoint = cfg.endpoint_url || "";
      presetsDraft = presets.map((p) => ({ ...p }));
      tgPrefs = tgLoaded;
      tgLocalDetected = localBridge;
      if (detectedTtDb && !ticktickDbPath) ticktickDbPath = detectedTtDb;
    } catch {
      // safe preview
    }
  }

  $effect(() => {
    const isOpen = store.settingsModalOpen;
    const sec = store.settingsSection;
    if (isOpen && !wasModalOpen) {
      wasModalOpen = true;
      busyMsg = null;
      busyErr = null;
      if (store.settingsDirectOpen) {
        store.settingsDirectOpen = false;
        mobileOverviewActive = false;
      } else if (platform.caps.is_mobile && sec === lastClosedSection) {
        mobileOverviewActive = true;
      } else {
        mobileOverviewActive = false;
      }
      // Always refresh syncCfg on every Settings open (do not gate behind loadedSettingsOnce)
      void refreshSyncConfigOnly();
      void refreshVpsExtras();
      if (!loadedSettingsOnce) {
        loadedSettingsOnce = true;
        void loadSettingsData();
        void refreshMcpInfo();
      }
    } else if (!isOpen && wasModalOpen) {
      wasModalOpen = false;
      lastClosedSection = sec;
      defaultListOpen = false;
    }
    if (isOpen) {
      if (sec === "about") {
        void refreshDiag();
      } else if (sec === "integrations") {
        void refreshSyncConfigOnly();
        void refreshVpsExtras();
      } else if (sec === "mcp") {
        void refreshMcpInfo();
        void discoverAiModels();
      }
    }
  });
</script>

<svelte:window
  onkeydown={(e) => {
    if (store.settingsModalOpen && e.key === "Escape" && !suppressEscapeClose && !defaultListOpen) {
      closeModal();
    }
  }}
/>

{#if store.settingsModalOpen}
  <div class="backdrop" role="presentation" onclick={closeModal}>
    <div
      class="settings-shell hairline-panel"
      role="dialog"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        if (e.key === "Escape" && !suppressEscapeClose && !defaultListOpen) closeModal();
        if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
          e.preventDefault();
          e.stopPropagation();
          settingsSearchEl?.focus();
        }
      }}
    >
      <aside class="st-nav">
        <div class="st-nav-title">{t("settings")}</div>
        <div class="st-search-wrap">
          <Icon name="search" size={13} color="var(--ink-muted)" />
          <input
            bind:this={settingsSearchEl}
            type="text"
            class="st-search-inp"
            bind:value={settingsQuery}
            placeholder={t("searchSettings")}
            aria-label={t("searchSettings")}
          />
          {#if settingsQuery}
            <button type="button" class="st-search-clr" onclick={() => (settingsQuery = "")} title={t("clear")}>
              <Icon name="close" size={11} />
            </button>
          {/if}
        </div>
        {#if settingsQuery.trim()}
          <div class="st-search-results">
            {#if searchResults.length === 0}
              <div class="st-search-empty">{t("noResults")}</div>
            {:else}
              {#each searchResults as hit (hit.id)}
                {@const secMeta = navItems.find((n) => n.id === hit.section)}
                <button type="button" class="st-hit-btn" onclick={() => jumpToSetting(hit)}>
                  <span class="st-hit-title">{hit.title}</span>
                  <span class="st-hit-sec">{secMeta ? navLabel(secMeta) : hit.section}</span>
                </button>
              {/each}
            {/if}
          </div>
        {/if}
        <div class="st-nav-list">
          {#if platform.caps.is_mobile}
            <button
              type="button"
              class="st-nav-btn"
              class:active={mobileOverviewActive}
              onclick={() => {
                mobileOverviewActive = true;
                busyMsg = null;
                busyErr = null;
                void refreshSyncConfigOnly();
              }}
            >
              <Icon name="sparkles" size={15} />
              <span>{isEn() ? "Quick" : "Обзор"}</span>
            </button>
            {#each visibleNavItems as item (item.id)}
              <button
                type="button"
                class="st-nav-btn"
                class:active={!mobileOverviewActive && store.settingsSection === item.id}
                onclick={() => selectSection(item.id)}
              >
                <Icon name={item.icon} size={15} />
                <span>{navLabel(item)}</span>
              </button>
            {/each}
          {:else}
            {#each navGroups as grp (grp.id)}
              <div class="st-nav-group-title">{isEn() ? grp.labelEn : grp.labelRu}</div>
              {#each visibleNavItems.filter((x) => grp.items.includes(x.id)) as item (item.id)}
                <button
                  type="button"
                  class="st-nav-btn"
                  class:active={store.settingsSection === item.id}
                  onclick={() => selectSection(item.id)}
                >
                  <Icon name={item.icon} size={15} />
                  <span>{navLabel(item)}</span>
                </button>
              {/each}
            {/each}
          {/if}
        </div>
      </aside>

      <div class="st-content">
        <header class="st-head">
          <button type="button" class="mobile-st-back" onclick={closeModal} aria-label={t("back")}>
            <Icon name="chevron-left" size={20} />
          </button>
          <div class="st-head-title-wrap">
            <h3>
              {#if mobileOverviewActive && platform.caps.is_mobile}
                {isEn() ? "Quick Overview" : "Обзор"}
              {:else}
                {(() => {
                  const cur = navItems.find((x) => x.id === store.settingsSection);
                  return cur ? navLabel(cur) : t("settings");
                })()}
              {/if}
            </h3>
            <div class="st-sec-desc">{sectionSubtitle(store.settingsSection)}</div>
          </div>
          <button type="button" class="close-btn" onclick={closeModal} aria-label={t("close")}>
            <Icon name="close" size={16} />
          </button>
        </header>

        <div class="st-scroll" bind:this={scrollEl}>
          {#if mobileOverviewActive && platform.caps.is_mobile}
            <SettingsOverviewTab
              {syncCfg}
              onSelectTheme={selectThemePreset}
              onUpdateModules={updateModules}
              onSyncConfigChanged={(cfg) => {
                syncCfg = cfg;
                syncEndpoint = cfg.endpoint_url || "";
              }}
              onBusyMsg={(m) => (busyMsg = m)}
            />
          {:else if store.settingsSection === "modules"}
            <div class="st-note">
              {platform.caps.is_mobile
                ? (isEn() ? "Enable or hide feature sections in navigation." : "Включайте и скрывайте функциональные разделы навигации.")
                : (isEn() ? "Enable or hide feature sections in the left navigation bar." : "Включайте и скрывайте функциональные разделы на левой панели навигации.")}
            </div>
            <div class="st-group" data-setting-id="modules_cal" class:setting-pulse={highlightedSettingId === "modules_cal"}>
              <div class="st-row">
                <span class="st-row-lbl"><Icon name="calendar" size={15} /> {t("calendar")}</span>
                <input
                  type="checkbox"
                  class="p5-switch"
                  checked={store.appPrefs.enabled_modules.calendar}
                  onchange={(e) => updateModules({ calendar: (e.currentTarget as HTMLInputElement).checked })}
                />
              </div>
              <div class="st-row module-pomo-row">
                <div class="module-pomo-main">
                  <span class="st-row-lbl"><Icon name="pomodoro" size={15} /> {isEn() ? "Focus & Pomodoro" : "Фокус и Помодоро"}</span>
                  <button
                    type="button"
                    class="btn sm module-pomo-btn"
                    onclick={() => {
                      store.settingsModalOpen = false;
                      store.focusSettingsOpen = true;
                    }}
                  >
                    {isEn() ? "Focus settings..." : "Настройки фокусировки..."}
                  </button>
                </div>
                <input
                  type="checkbox"
                  class="p5-switch"
                  checked={store.appPrefs.enabled_modules.pomodoro}
                  onchange={(e) => updateModules({ pomodoro: (e.currentTarget as HTMLInputElement).checked })}
                />
              </div>
              <div class="st-row">
                <span class="st-row-lbl"><Icon name="habits" size={15} /> {t("habits")}</span>
                <input
                  type="checkbox"
                  class="p5-switch"
                  checked={store.appPrefs.enabled_modules.habits}
                  onchange={(e) => updateModules({ habits: (e.currentTarget as HTMLInputElement).checked })}
                />
              </div>
              <div class="st-row">
                <span class="st-row-lbl"><Icon name="bar-chart" size={15} /> {isEn() ? "Statistics & reports" : "Статистика и отчёты"}</span>
                <input
                  type="checkbox"
                  class="p5-switch"
                  checked={store.appPrefs.enabled_modules.statistics !== false}
                  onchange={(e) => updateModules({ statistics: (e.currentTarget as HTMLInputElement).checked })}
                />
              </div>
              <div class="st-row">
                <span class="st-row-lbl"><Icon name="sparkles" size={15} /> {isEn() ? "AI Assistant (Proposal-First)" : "AI-ассистент (Proposal-First)"}</span>
                <input
                  type="checkbox"
                  class="p5-switch"
                  checked={store.appPrefs.enabled_modules.ai_agent}
                  onchange={(e) => updateModules({ ai_agent: (e.currentTarget as HTMLInputElement).checked })}
                />
              </div>
              <div class="st-row">
                <span class="st-row-lbl"><Icon name="note" size={15} /> {t("notes")}</span>
                <input
                  type="checkbox"
                  class="p5-switch"
                  checked={store.appPrefs.enabled_modules.notes}
                  onchange={(e) => updateModules({ notes: (e.currentTarget as HTMLInputElement).checked })}
                />
              </div>
              {#if platform.caps.window_groups}
                <div class="st-row">
                  <div>
                    <div class="st-row-lbl"><Icon name="layers" size={15} /> {isEn() ? "Floating window-group mini dock" : "Плавающий мини-док групп окон"}</div>
                    <div class="st-note">{isEn() ? "Compact always-on-top bar for 1-click group switching." : "Компактная панель поверх всех окон для быстрого переключения групп в 1 клик."}</div>
                  </div>
                  <input
                    type="checkbox"
                    class="p5-switch"
                    checked={store.appPrefs.show_window_dock}
                    onchange={(e) => store.saveAppPrefs({ show_window_dock: (e.currentTarget as HTMLInputElement).checked })}
                  />
                </div>
              {/if}
            </div>

          {:else if store.settingsSection === "smart_list"}
            <div class="st-group" data-setting-id="smart_vis" class:setting-pulse={highlightedSettingId === "smart_vis"}>
              {#each smartListRows as row (row.key)}
                {@const cur = store.appPrefs.smart_list_visibility[row.key] ?? "show"}
                <div class="st-row">
                  <span class="st-row-lbl"><Icon name={row.icon} size={15} color="var(--ink-secondary)" /> {row.label}</span>
                  <select
                    class="st-select"
                    value={cur}
                    onchange={(e) => updateVisibility(row.key, (e.currentTarget as HTMLSelectElement).value as SmartListVisibility)}
                  >
                    <option value="show">{isEn() ? "Show" : "Показать"}</option>
                    <option value="hide">{isEn() ? "Hide" : "Скрыть"}</option>
                    <option value="show_if_nonempty">{isEn() ? "Show if non-empty" : "Показывать, если не пусто"}</option>
                  </select>
                </div>
              {/each}
            </div>

            <div class="st-card" data-setting-id="insert_position" class:setting-pulse={highlightedSettingId === "insert_position" || highlightedSettingId === "overdue_position"}>
              <div class="card-title">{isEn() ? "Position of new and overdue tasks" : "Расположение новых и просроченных задач"}</div>
              <div class="st-row" style="padding:6px 0">
                <span class="st-row-lbl">{isEn() ? "Insert new tasks at" : "Куда добавлять новые задачи"}</span>
                <select
                  class="st-select"
                  value={store.appPrefs.defaults.insert_position}
                  onchange={(e) => updateDefaults({ insert_position: (e.currentTarget as HTMLSelectElement).value as "top" | "bottom" })}
                >
                  <option value="top">{isEn() ? "Top of list" : "Сверху списка"}</option>
                  <option value="bottom">{isEn() ? "Bottom of list" : "Внизу списка"}</option>
                </select>
              </div>
              <div class="st-row" style="padding:6px 0;border-bottom:none">
                <span class="st-row-lbl">{isEn() ? "Overdue tasks position" : "Позиция просроченных задач"}</span>
                <select
                  class="st-select"
                  value={store.appPrefs.defaults.overdue_position === "bottom" ? "bottom" : "top"}
                  onchange={(e) => updateDefaults({ overdue_position: (e.currentTarget as HTMLSelectElement).value as "top" | "bottom" })}
                >
                  <option value="top">{isEn() ? "Top (overdue first)" : "Сверху (сначала просроченные)"}</option>
                  <option value="bottom">{isEn() ? "Bottom of list" : "Внизу списка"}</option>
                </select>
              </div>
            </div>

            <div class="st-card" data-setting-id="sidebar_order" class:setting-pulse={highlightedSettingId === "sidebar_order"}>
              <div class="card-title">{isEn() ? "Sidebar section order" : "Порядок разделов боковой панели"}</div>
              <div class="st-note">{isEn() ? "Controls the order of scrollable sections (Completed, Won't Do and Trash stay pinned at the bottom)." : "Определяет порядок секций в скролле («Выполнено», «Не будет выполнено» и «Корзина» всегда закреплены внизу)."}</div>
              <div class="sec-order-list">
                {#each currentSectionOrder() as secKey, i (secKey)}
                  {@const meta = sidebarSectionLabels[secKey]}
                  <div class="sec-order-row">
                    <span class="st-row-lbl"><Icon name={meta.icon} size={14} color="var(--accent-text)" /> {meta.label}</span>
                    <div class="btn-row">
                      <button type="button" class="btn sm" disabled={i === 0} onclick={() => moveSidebarSection(i, -1)} title={isEn() ? "Move up" : "Выше"}>↑</button>
                      <button type="button" class="btn sm" disabled={i === currentSectionOrder().length - 1} onclick={() => moveSidebarSection(i, 1)} title={isEn() ? "Move down" : "Ниже"}>↓</button>
                    </div>
                  </div>
                {/each}
              </div>
              <div class="btn-row end">
                <button type="button" class="btn sm" onclick={() => store.saveAppPrefs({ sidebar_section_order: [...defaultSectionOrder] })}>
                  {isEn() ? "Reset order" : "Сбросить порядок"}
                </button>
              </div>
            </div>

          {:else if store.settingsSection === "notifications"}
            <SettingsNotificationsTab
              {highlightedSettingId}
              {tgPrefs}
              {tgLocalDetected}
              onSaveTg={saveTg}
              onBusyMsg={(m) => (busyMsg = m)}
            />

          {:else if store.settingsSection === "dates"}
            <div class="st-group" data-setting-id="date_format" class:setting-pulse={highlightedSettingId === "date_format"}>
              <div class="st-row">
                <div>
                  <div class="st-row-lbl">{isEn() ? "Date display format" : "Формат отображения даты"}</div>
                  <div class="st-note tabular">{isEn() ? "Preview:" : "Пример:"} {formatDateTimeByPrefs(new Date(), false, store.appPrefs.date_time)}</div>
                </div>
                <select
                  class="st-select"
                  value={store.appPrefs.date_time.date_format ?? "dd.mm.yyyy"}
                  onchange={(e) => updateDateTime({ date_format: (e.currentTarget as HTMLSelectElement).value as AppPrefsDto["date_time"]["date_format"] })}
                >
                  <option value="dd.mm.yyyy">{isEn() ? "DD.MM.YYYY (17.12.2026)" : "ДД.ММ.ГГГГ (17.12.2026)"}</option>
                  <option value="dd/mm/yyyy">{isEn() ? "DD/MM/YYYY (17/12/2026)" : "ДД/ММ/ГГГГ (17/12/2026)"}</option>
                  <option value="mm/dd/yyyy">{isEn() ? "MM/DD/YYYY (12/17/2026)" : "ММ/ДД/ГГГГ (12/17/2026)"}</option>
                  <option value="yyyy-mm-dd">{isEn() ? "YYYY-MM-DD (2026-12-17)" : "ГГГГ-ММ-ДД (2026-12-17)"}</option>
                  <option value="system">{isEn() ? "System (locale)" : "Системный (локаль)"}</option>
                </select>
              </div>
              <div class="st-row">
                <span class="st-row-lbl">{isEn() ? "Time format" : "Формат времени"}</span>
                <select
                  class="st-select"
                  value={store.appPrefs.date_time.time_format}
                  onchange={(e) => updateDateTime({ time_format: (e.currentTarget as HTMLSelectElement).value as AppPrefsDto["date_time"]["time_format"] })}
                >
                  <option value="system">{isEn() ? "Follow system" : "Следовать системе"}</option>
                  <option value="24h">{isEn() ? "24-hour" : "24-часовой"}</option>
                  <option value="12h">{isEn() ? "12-hour" : "12-часовой"}</option>
                </select>
              </div>
              <div class="st-row">
                <span class="st-row-lbl">{isEn() ? "Start of week" : "День начала недели"}</span>
                <select
                  class="st-select"
                  value={store.appPrefs.date_time.start_of_week}
                  onchange={(e) => updateDateTime({ start_of_week: (e.currentTarget as HTMLSelectElement).value as AppPrefsDto["date_time"]["start_of_week"] })}
                >
                  <option value="mon">{isEn() ? "Monday" : "Понедельник"}</option>
                  <option value="sun">{isEn() ? "Sunday" : "Воскресенье"}</option>
                </select>
              </div>
            </div>

            <div class="st-group">
              <div class="st-row">
                <span class="st-row-lbl">{isEn() ? "Additional calendar" : "Дополнительный календарь"}</span>
                <select
                  class="st-select"
                  value={store.appPrefs.date_time.extra_calendar}
                  onchange={(e) => updateDateTime({ extra_calendar: (e.currentTarget as HTMLSelectElement).value as AppPrefsDto["date_time"]["extra_calendar"] })}
                >
                  <option value="none">{isEn() ? "None" : "Нет"}</option>
                  <option value="lunar">{isEn() ? "Lunar" : "Лунный"}</option>
                </select>
              </div>
              <div class="st-row">
                <span class="st-row-lbl">{isEn() ? "Show week numbers (W)" : "Показать номера недели(W)"}</span>
                <input
                  type="checkbox"
                  class="p5-switch"
                  checked={store.appPrefs.date_time.show_week_numbers}
                  onchange={(e) => updateDateTime({ show_week_numbers: (e.currentTarget as HTMLInputElement).checked })}
                />
              </div>
            </div>

            <div class="st-group">
              <div class="st-row">
                <div>
                  <div class="st-row-lbl">{isEn() ? "Time zone picker in task card" : "Выбор часового пояса в карточке задачи"}</div>
                  <div class="st-note">{isEn() ? "By default all tasks use the system time zone. Enable this to set a custom time zone per task." : "По умолчанию все задачи работают в одном системном часовом поясе. Включите, чтобы задавать часовой пояс отдельно в каждой задаче."}</div>
                </div>
                <input
                  type="checkbox"
                  class="p5-switch"
                  checked={store.appPrefs.date_time.enable_timezone}
                  onchange={(e) => updateDateTime({ enable_timezone: (e.currentTarget as HTMLInputElement).checked })}
                />
              </div>
            </div>

            <div class="st-card">
              <div class="card-title">{platform.caps.is_mobile ? (isEn() ? "Snooze & date presets" : "Пресеты откладывания и дат") : (isEn() ? "Snooze & date presets (task context menu)" : "Пресеты откладывания и дат (ПКМ по задаче)")}</div>
              <div class="presets-list">
                {#each presetsDraft as pr (pr.id)}
                  <div class="preset-row">
                    <input type="checkbox" class="p5-switch sm" bind:checked={pr.enabled} />
                    <input class="p-label" type="text" bind:value={pr.label} />
                    {#if pr.kind === "day_time"}
                      <span class="p-num-grp">
                        <input class="p-num" type="number" min="0" max="23" bind:value={pr.hour} title={isEn() ? "Hour" : "Час"} />
                        <span>:00</span>
                      </span>
                    {:else if pr.kind === "minute_offset"}
                      <span class="p-num-grp">
                        <input class="p-num" type="number" min="15" max="1440" bind:value={pr.offset_minutes} />
                        <span>{t("minSuffix")}</span>
                      </span>
                    {:else}
                      <span class="p-num-grp">
                        <input class="p-num" type="number" min="0" max="365" bind:value={pr.offset_days} />
                        <span>{t("daysShort")}</span>
                      </span>
                    {/if}
                  </div>
                {/each}
              </div>
              <div class="btn-row">
                <button type="button" class="btn primary" onclick={() => void savePresets()}>{isEn() ? "Save date presets" : "Сохранить пресеты дат"}</button>
              </div>
            </div>

            {@const qaPresetPool = [
              { id: "today", labelRu: "Сегодня", labelEn: "Today" },
              { id: "evening", labelRu: "Вечером (19:00)", labelEn: "Evening (19:00)" },
              { id: "tomorrow", labelRu: "Завтра", labelEn: "Tomorrow" },
              { id: "plus_3d", labelRu: "+3 дня", labelEn: "+3 days" },
              { id: "plus_7d", labelRu: "+7 дней", labelEn: "+7 days" },
              { id: "next_week", labelRu: "След. понедельник", labelEn: "Next Monday" },
              { id: "no_date", labelRu: "Без даты", labelEn: "No date" },
            ]}
            {@const qaOrder = store.appPrefs.quick_add_date_presets?.length ? store.appPrefs.quick_add_date_presets : ["today", "evening", "tomorrow", "plus_7d"]}
            <div class="st-card" data-setting-id="quick_add_presets">
              <div class="st-row" style="padding:0 0 6px;border-bottom:none">
                <div>
                  <div class="card-title">{isEn() ? "Quick-Add date preset strip" : "Лента пресетов дат в быстром вводе"}</div>
                  <div class="st-note">{isEn() ? "Toggle visibility and choose the exact order shown in Desktop & Mobile Quick-Add." : "Скройте целиком или настройте состав и порядок кнопок быстрого ввода на ПК и телефоне."}</div>
                </div>
                <input
                  type="checkbox"
                  class="p5-switch"
                  checked={store.appPrefs.quick_add_presets_enabled !== false}
                  onchange={(e) => void store.saveAppPrefs({ quick_add_presets_enabled: (e.currentTarget as HTMLInputElement).checked })}
                />
              </div>
              {#if store.appPrefs.quick_add_presets_enabled !== false}
                <div class="sec-order-list">
                  {#each [...qaOrder, ...qaPresetPool.map((x) => x.id).filter((id) => !qaOrder.includes(id))] as pid (pid)}
                    {@const meta = qaPresetPool.find((x) => x.id === pid)}
                    {#if meta}
                      {@const active = qaOrder.includes(pid)}
                      {@const idx = qaOrder.indexOf(pid)}
                      <div class="sec-order-row">
                        <label style="display:inline-flex;align-items:center;gap:8px;cursor:pointer;">
                          <input
                            type="checkbox"
                            checked={active}
                            onchange={() => {
                              const next = active ? qaOrder.filter((x) => x !== pid) : [...qaOrder, pid];
                              if (next.length > 0) void store.saveAppPrefs({ quick_add_date_presets: next });
                            }}
                          />
                          <span class="st-row-lbl">{isEn() ? meta.labelEn : meta.labelRu}</span>
                        </label>
                        {#if active}
                          <div class="btn-row">
                            <button
                              type="button"
                              class="btn sm"
                              disabled={idx <= 0}
                              onclick={() => {
                                const next = [...qaOrder];
                                [next[idx - 1], next[idx]] = [next[idx], next[idx - 1]];
                                void store.saveAppPrefs({ quick_add_date_presets: next });
                              }}
                            >↑</button>
                            <button
                              type="button"
                              class="btn sm"
                              disabled={idx >= qaOrder.length - 1}
                              onclick={() => {
                                const next = [...qaOrder];
                                [next[idx], next[idx + 1]] = [next[idx + 1], next[idx]];
                                void store.saveAppPrefs({ quick_add_date_presets: next });
                              }}
                            >↓</button>
                          </div>
                        {/if}
                      </div>
                    {/if}
                  {/each}
                </div>
              {/if}
            </div>

          {:else if store.settingsSection === "appearance"}
            <SettingsAppearanceTab {highlightedSettingId} onSelectTheme={selectThemePreset} />

          {:else if store.settingsSection === "more"}
            <SettingsMoreTab
              {highlightedSettingId}
              bind:defaultListOpen
              onPopoverDismissed={handlePopoverDismissed}
              onBusyMsg={(m) => (busyMsg = m)}
            />

          {:else if store.settingsSection === "integrations"}
            <SettingsIntegrationsTab
              {highlightedSettingId}
              {syncCfg}
              {syncEndpoint}
              {syncAccountMe}
              {vpsQuota}
              {cloudShares}
              {integrations}
              bind:ticktickDbPath
              onSyncEndpointChange={(v) => (syncEndpoint = v)}
              onSyncConfigChanged={(cfg) => (syncCfg = cfg)}
              onSyncAccountMeChange={(me) => (syncAccountMe = me)}
              onRefreshVpsExtras={refreshVpsExtras}
              onRefreshIntegrations={refreshIntegrations}
              onReloadSettingsData={loadSettingsData}
              onBusyMsg={(m) => (busyMsg = m)}
              onBusyErr={(e) => (busyErr = e)}
            />

          {:else if store.settingsSection === "mcp"}
            <SettingsAiMcpTab
              {highlightedSettingId}
              {effectiveAiProvider}
              {aiDiscovery}
              {aiDiscoverLoading}
              {remoteWorkerStatus}
              {checkingRemoteWorker}
              {mcpStatus}
              {runtimePaths}
              onDiscoverModels={discoverAiModels}
              onCheckRemoteWorker={checkRemoteWorker}
              onRefreshMcpInfo={refreshMcpInfo}
            />

          {:else if store.settingsSection === "hotkeys"}
            <div class="st-group" data-setting-id="hotkeys_list" class:setting-pulse={highlightedSettingId === "hotkeys_list"}>
              <div class="st-row"><span class="st-row-lbl">{isEn() ? "Command palette & FTS search" : "Командная палитра и FTS-поиск"}</span><span class="kbd-pill">Ctrl + K</span></div>
              <div class="st-row"><span class="st-row-lbl">{isEn() ? "Search tasks & notes" : "Поиск по задачам и заметкам"}</span><span class="kbd-pill">Ctrl + F</span></div>
              <div class="st-row"><span class="st-row-lbl">{isEn() ? "Focus quick task add" : "Фокус на быстрый ввод задачи"}</span><span class="kbd-pill">Ctrl + N</span></div>
              <div class="st-row"><span class="st-row-lbl">{isEn() ? "Complete selected task" : "Завершить выбранную задачу"}</span><span class="kbd-pill">Ctrl + M</span></div>
              <div class="st-row"><span class="st-row-lbl">{isEn() ? "Pause / start Pomodoro" : "Пауза / старт Помодоро"}</span><span class="kbd-pill">Ctrl + [</span></div>
              <div class="st-row"><span class="st-row-lbl">{isEn() ? "Go to Today" : "Перейти в «Сегодня»"}</span><span class="kbd-pill">Alt + Shift + T</span></div>
              <div class="st-row"><span class="st-row-lbl">{isEn() ? "Go to Inbox" : "Перейти во «Входящие»"}</span><span class="kbd-pill">Alt + Shift + I</span></div>
              <div class="st-row"><span class="st-row-lbl">{isEn() ? "Pin popout window on top" : "Закрепить popout-окно поверх всех"}</span><span class="kbd-pill">F12</span></div>
              <div class="st-row"><span class="st-row-lbl">{isEn() ? "Lock app (App Lock)" : "Заблокировать приложение (App Lock)"}</span><span class="kbd-pill">Ctrl + Alt + L</span></div>
            </div>

          {:else if store.settingsSection === "about"}
            <SettingsAboutTab
              {highlightedSettingId}
              {diagLines}
              {diagPath}
              onRefreshDiag={refreshDiag}
            />
          {/if}

          {#if busyMsg}
            <div class="status-line">{busyMsg}</div>
          {/if}
          {#if busyErr}
            <div class="status-line err">{busyErr}</div>
          {/if}
        </div>
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(4, 4, 8, 0.72);
    display: grid;
    place-items: center;
    z-index: 95;
  }
  .settings-shell {
    width: 880px;
    max-width: 95vw;
    height: 670px;
    max-height: 90vh;
    background: var(--bg-modal-pane, var(--bg-elevated));
    border-radius: 14px;
    display: flex;
    overflow: hidden;
  }
  .st-nav {
    width: 228px;
    flex-shrink: 0;
    background: var(--bg-modal-nav, var(--bg-sidebar));
    border-right: 1px solid var(--border-subtle);
    padding: 16px 10px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    overflow-y: auto;
  }
  .st-nav-title {
    font-size: var(--fs-modal-title);
    font-weight: 700;
    padding: 0 10px;
    color: var(--ink-primary);
  }
  .st-search-wrap {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 8px;
    margin: 0 4px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
  }
  .st-search-wrap:focus-within {
    border-color: var(--accent-border);
  }
  .st-search-inp {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    font-size: var(--fs-sm);
    color: var(--ink-primary);
  }
  .st-search-clr {
    color: var(--ink-muted);
    display: grid;
    place-items: center;
  }
  .st-search-results {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 0 4px;
    max-height: 220px;
    overflow-y: auto;
  }
  .st-search-empty {
    font-size: var(--fs-xs);
    color: var(--ink-muted);
    padding: 6px 8px;
  }
  .st-hit-btn {
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: 6px 8px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    text-align: left;
  }
  .st-hit-btn:hover {
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .st-hit-title {
    font-size: var(--fs-xs);
    color: var(--ink-primary);
    line-height: 1.25;
  }
  .st-hit-sec {
    font-size: 10px;
    color: var(--accent-text);
  }
  .st-nav-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .st-nav-btn {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 8px 10px;
    border-radius: 8px;
    font-size: var(--fs-base);
    color: var(--ink-secondary);
    text-align: left;
  }
  .st-nav-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .st-nav-btn.active {
    background: var(--accent-soft);
    color: var(--ink-primary);
    font-weight: 600;
  }
  .st-nav-group-title {
    font-size: 10.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--ink-muted);
    padding: 8px 10px 3px;
  }
  .st-nav-group-title:first-child {
    padding-top: 2px;
  }
  .st-content {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .st-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 15px 20px 10px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .st-head h3 {
    margin: 0;
    font-size: var(--fs-modal-title);
    font-weight: 700;
  }
  .st-head-title-wrap {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .st-sec-desc {
    font-size: var(--fs-xs);
    color: var(--ink-muted);
    line-height: 1.3;
  }
  .close-btn {
    width: 28px;
    height: 28px;
    border-radius: 7px;
    display: grid;
    place-items: center;
    color: var(--ink-muted);
  }
  .close-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .st-scroll {
    flex: 1;
    overflow-y: auto;
    padding: 16px 20px 38px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .settings-shell :global(.st-scroll > *) {
    flex-shrink: 0;
  }
  .mobile-st-back {
    display: none;
  }

  /* Shared settings primitives scoped strictly inside .settings-shell */
  .settings-shell :global(.setting-pulse) {
    animation: stPulse 1.6s ease;
    border-radius: 8px;
  }
  @keyframes stPulse {
    0% { box-shadow: 0 0 0 2px var(--accent-border); background: var(--accent-soft); }
    100% { box-shadow: 0 0 0 0 transparent; }
  }
  .settings-shell :global(.st-subhead) {
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--ink-muted);
    text-transform: uppercase;
    letter-spacing: 0.3px;
    margin-top: 4px;
  }
  .settings-shell :global(.st-note) {
    font-size: var(--fs-sm);
    color: var(--ink-muted);
  }
  .settings-shell :global(.st-group) {
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    padding: 2px 14px;
    display: flex;
    flex-direction: column;
  }
  .settings-shell :global(.st-row) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 0;
    border-bottom: 1px solid var(--border-subtle);
    font-size: var(--fs-base);
  }
  .settings-shell :global(.st-row:last-child) {
    border-bottom: none;
  }
  .settings-shell :global(.st-row-lbl) {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    color: var(--ink-primary);
  }
  .settings-shell :global(.st-ctrl) {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .settings-shell :global(.st-select),
  .settings-shell :global(.st-num) {
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 7px;
    padding: 5px 9px;
    font-size: var(--fs-sm);
    color: var(--ink-primary);
  }
  .settings-shell :global(.st-num) {
    width: 72px;
    text-align: center;
    font-family: var(--font-mono);
  }
  .settings-shell :global(.unit),
  .settings-shell :global(.vol-num) {
    font-size: var(--fs-sm);
    color: var(--ink-muted);
  }
  .settings-shell :global(.st-card) {
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .settings-shell :global(.card-title) {
    font-weight: 600;
    font-size: var(--fs-base);
  }
  .settings-shell :global(.field) {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: var(--fs-sm);
    color: var(--ink-secondary);
  }
  .settings-shell :global(.field input),
  .settings-shell :global(.field textarea) {
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 7px;
    padding: 7px 10px;
    font-size: var(--fs-sm);
    color: var(--ink-primary);
  }
  .settings-shell :global(.two-col) {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .settings-shell :global(.st-check) {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: var(--fs-sm);
    color: var(--ink-secondary);
  }
  .settings-shell :global(.btn-row) {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .settings-shell :global(.btn-row.end) {
    justify-content: flex-end;
  }
  .settings-shell :global(.btn) {
    padding: 7px 12px;
    border-radius: 7px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-default);
    font-size: var(--fs-sm);
    color: var(--ink-primary);
  }
  .settings-shell :global(.btn.sm) {
    padding: 4px 10px;
    font-size: var(--fs-sm);
  }
  .settings-shell :global(.btn.primary) {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
    color: var(--btn-primary-fg);
    font-weight: 600;
  }
  .settings-shell :global(.btn.primary:hover) {
    background: var(--btn-primary-hover);
  }
  .settings-shell :global(.btn.danger:hover) {
    color: var(--danger);
    border-color: var(--danger);
  }
  .settings-shell :global(.qa-chips-preview) {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .settings-shell :global(.qa-pill) {
    display: inline-flex;
    align-items: center;
    align-self: flex-start;
    gap: 5px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    border-radius: 999px;
    padding: 3px 9px;
    min-height: 26px;
    height: auto;
    font-size: var(--fs-xs);
    line-height: 1.2;
    white-space: nowrap;
  }
  .settings-shell :global(.qa-pill button) {
    display: inline-grid;
    place-items: center;
    padding: 1px;
    color: var(--ink-muted);
  }
  .settings-shell :global(.qa-pill button:hover) {
    color: var(--danger);
  }
  .settings-shell :global(.module-pomo-main) {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px 12px;
    flex: 1 1 auto;
    min-width: 0;
  }
  .settings-shell :global(.st-row.st-row-col) {
    flex-direction: column;
    align-items: stretch;
    gap: 8px;
  }
  .settings-shell :global(.rem-presets-chips) {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    align-content: flex-start;
    gap: 6px;
    flex: 0 0 auto;
  }
  .settings-shell :global(.sec-order-list) {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .settings-shell :global(.sec-order-row) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 10px;
    border-radius: 7px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    font-size: var(--fs-sm);
  }
  .settings-shell :global(.conn-err) {
    font-size: var(--fs-xs);
    color: var(--danger);
  }
  .settings-shell :global(.status-line) {
    font-size: var(--fs-sm);
    color: var(--ok);
    background: rgba(34, 197, 94, 0.12);
    border: 1px solid rgba(34, 197, 94, 0.35);
    padding: 8px 10px;
    border-radius: 8px;
  }
  .settings-shell :global(.status-line.err) {
    color: var(--danger);
    background: rgba(255, 77, 109, 0.12);
    border-color: rgba(255, 77, 109, 0.35);
  }
  .settings-shell :global(.st-advanced) {
    margin-top: 6px;
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    background: var(--bg-void);
    overflow: hidden;
  }
  .settings-shell :global(.st-card-adv) {
    margin-top: 2px;
  }
  .settings-shell :global(.st-advanced > summary) {
    padding: 9px 12px;
    cursor: pointer;
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--ink-secondary);
    list-style: none;
    user-select: none;
  }
  .settings-shell :global(.st-advanced > summary:hover) {
    color: var(--ink-primary);
    background: var(--bg-interactive);
  }
  .settings-shell :global(.st-advanced[open] > summary) {
    border-bottom: 1px solid var(--border-subtle);
    color: var(--ink-primary);
  }
  .settings-shell :global(.st-adv-body) {
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .settings-shell :global(.vps-led-pill) {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--fs-xs);
    padding: 2px 9px;
    border-radius: 999px;
    background: rgba(229, 169, 76, 0.14);
    border: 1px solid rgba(229, 169, 76, 0.4);
    color: var(--warn);
  }
  .settings-shell :global(.vps-led-pill.ok) {
    background: rgba(34, 197, 94, 0.14);
    border-color: rgba(34, 197, 94, 0.4);
    color: var(--ok);
  }
  .settings-shell :global(.vps-led) {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: currentColor;
  }
  .settings-shell :global(.pair-input-box) {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px;
    border-radius: 10px;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
  }
  .settings-shell :global(.pair-input-box input) {
    width: 100%;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-default);
    color: var(--ink-primary);
  }
  .settings-shell :global(.p5-card) {
    background: var(--bg-elevated);
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 16px;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .settings-shell :global(.p5-card-top) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .settings-shell :global(.p5-title) {
    font-size: var(--fs-md);
    font-weight: 700;
    color: var(--ink-primary);
  }
  .settings-shell :global(.p5-link) {
    font-size: var(--fs-sm);
    color: var(--accent-text);
    font-weight: 500;
  }
  .settings-shell :global(.p5-swatches) {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .settings-shell :global(.p5-swatch) {
    width: 34px;
    height: 34px;
    border-radius: 50%;
    border: 1.5px solid rgba(255, 255, 255, 0.18);
  }
  .settings-shell :global(.p5-swatch.active) {
    border-color: var(--accent-border);
    box-shadow: var(--accent-glow-sm);
  }
  .settings-shell :global(.p5-desc),
  .settings-shell :global(.p5-host) {
    font-size: var(--fs-sm);
    color: var(--ink-secondary);
    word-break: break-all;
  }
  .settings-shell :global(.p5-btn-primary) {
    min-height: 44px;
    border-radius: 10px;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    font-weight: 600;
    font-size: var(--fs-base);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
  }
  .settings-shell :global(.p5-btn-primary:hover:not(:disabled)) {
    background: var(--btn-primary-hover);
  }
  .settings-shell :global(.p5-btn-primary:disabled) {
    opacity: 0.45;
  }
  .settings-shell :global(.p5-btn-outline) {
    min-height: 42px;
    border-radius: 10px;
    background: var(--bg-void);
    border: 1px solid rgba(255, 255, 255, 0.14);
    color: var(--ink-primary);
    font-size: var(--fs-base);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
  }
  .settings-shell :global(.p5-toggle-row) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 0;
    border-bottom: 1px solid rgba(255, 255, 255, 0.06);
    font-size: var(--fs-base);
    color: var(--ink-primary);
  }
  .settings-shell :global(input[type="checkbox"].p5-switch) {
    appearance: none;
    -webkit-appearance: none;
    width: 40px;
    height: 22px;
    border-radius: 999px;
    background: var(--bg-interactive);
    border: 1px solid rgba(255, 255, 255, 0.16);
    position: relative;
    cursor: pointer;
    flex-shrink: 0;
    margin: 0;
    transition: background 0.18s ease, border-color 0.18s ease;
  }
  .settings-shell :global(input[type="checkbox"].p5-switch::after) {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #ffffff;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.45);
    transition: transform 0.18s ease;
  }
  .settings-shell :global(input[type="checkbox"].p5-switch:checked) {
    background: var(--accent-soft);
    border-color: var(--accent-border);
  }
  .settings-shell :global(input[type="checkbox"].p5-switch:checked::after) {
    transform: translateX(18px);
    background: var(--accent-text);
  }
  .settings-shell :global(input[type="checkbox"].p5-switch.sm) {
    width: 32px;
    height: 18px;
  }
  .settings-shell :global(input[type="checkbox"].p5-switch.sm::after) {
    width: 12px;
    height: 12px;
    top: 2px;
    left: 2px;
  }
  .settings-shell :global(input[type="checkbox"].p5-switch.sm:checked::after) {
    transform: translateX(14px);
  }
  .settings-shell :global(.st-row:has(> input[type="checkbox"].p5-switch)) {
    flex-wrap: nowrap !important;
    align-items: center;
  }
  .settings-shell :global(.st-row:has(> input[type="checkbox"].p5-switch) > div) {
    flex: 1 1 auto;
    min-width: 0;
  }

  .presets-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .preset-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: var(--fs-sm);
  }
  .preset-row input[type="text"],
  .preset-row input[type="number"] {
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 7px;
    padding: 6px 8px;
    font-size: var(--fs-sm);
    color: var(--ink-primary);
  }
  .p-label {
    flex: 1;
  }
  .p-num {
    width: 68px;
  }
  .p-num-grp {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
    white-space: nowrap;
  }

  :global(html.is-mobile-ui) .backdrop {
    padding: 0;
  }
  :global(html.is-mobile-ui) .settings-shell {
    width: 100% !important;
    max-width: 100% !important;
    height: 100% !important;
    max-height: 100% !important;
    border-radius: 0 !important;
    flex-direction: column;
    background: var(--bg-canvas);
    overflow-x: hidden;
    padding-top: var(--mobile-safe-top, env(safe-area-inset-top, 0px));
    padding-bottom: var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px));
  }
  :global(html.is-mobile-ui) .st-nav {
    width: 100%;
    border-right: none;
    border-bottom: 1px solid var(--border-subtle);
    padding: 8px 10px;
    order: 2;
  }
  :global(html.is-mobile-ui) .st-nav-title,
  :global(html.is-mobile-ui) .st-nav-group-title,
  :global(html.is-mobile-ui) .st-sec-desc {
    display: none;
  }
  :global(html.is-mobile-ui) .st-nav-list {
    flex-direction: row;
    overflow-x: auto;
    gap: 6px;
    padding: 0 10px;
    scrollbar-width: none;
    mask-image: linear-gradient(to right, transparent 0, #000 10px, #000 calc(100% - 14px), transparent 100%);
    -webkit-mask-image: linear-gradient(to right, transparent 0, #000 10px, #000 calc(100% - 14px), transparent 100%);
  }
  :global(html.is-mobile-ui) .st-nav-list::-webkit-scrollbar {
    display: none;
  }
  :global(html.is-mobile-ui) .st-nav-btn {
    flex-shrink: 0;
    min-height: 36px;
    padding: 6px 12px;
    border-radius: 999px;
    background: var(--bg-interactive);
  }
  :global(html.is-mobile-ui) .st-content {
    order: 1;
    display: contents;
  }
  :global(html.is-mobile-ui) .st-head {
    order: 1;
    min-height: 52px;
    padding: 6px 10px;
    justify-content: flex-start;
    gap: 8px;
  }
  :global(html.is-mobile-ui) .st-head .close-btn {
    display: none;
  }
  :global(html.is-mobile-ui) .mobile-st-back {
    display: inline-flex;
    min-width: 40px;
    min-height: 40px;
    align-items: center;
    justify-content: center;
  }
  :global(html.is-mobile-ui) .st-scroll {
    order: 3;
    flex: 1;
    overflow-y: auto;
    overflow-x: hidden;
    max-width: 100%;
    box-sizing: border-box;
    padding: 12px;
  }
  :global(html.is-mobile-ui) .settings-shell :global(.st-card),
  :global(html.is-mobile-ui) .settings-shell :global(.st-group),
  :global(html.is-mobile-ui) .settings-shell :global(.p5-card) {
    max-width: 100%;
    min-width: 0;
    box-sizing: border-box;
    overflow-wrap: anywhere;
  }
  :global(html.is-mobile-ui) .settings-shell :global(.st-row) {
    flex-wrap: wrap;
    gap: 8px;
    max-width: 100%;
    min-width: 0;
  }
  :global(html.is-mobile-ui) .settings-shell :global(.st-row:has(> select.st-select)) {
    flex-direction: column;
    align-items: stretch;
  }
  :global(html.is-mobile-ui) .settings-shell :global(.st-row > select.st-select) {
    width: 100%;
    min-width: 0;
  }
  :global(html.is-mobile-ui) .settings-shell :global(.st-row.module-pomo-row:has(> input[type="checkbox"].p5-switch)) {
    flex-wrap: nowrap !important;
    align-items: flex-start !important;
    gap: 10px;
  }
  :global(html.is-mobile-ui) .settings-shell :global(.module-pomo-main) {
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
  }
  :global(html.is-mobile-ui) .settings-shell :global(.st-row > div) {
    min-width: 0;
    flex: 1 1 auto;
  }
  :global(html.is-mobile-ui) .settings-shell :global(.st-row:has(> select.st-select) > div),
  :global(html.is-mobile-ui) .settings-shell :global(.st-row.st-row-col > div) {
    flex: 0 0 auto;
    width: 100%;
  }
  :global(html.is-mobile-ui) .settings-shell :global(.st-row-lbl) {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  :global(html.is-mobile-ui) .settings-shell :global(.st-ctrl) {
    flex-wrap: wrap;
    max-width: 100%;
    min-width: 0;
  }
  :global(html.is-mobile-ui) .settings-shell :global(.st-ctrl > input),
  :global(html.is-mobile-ui) .settings-shell :global(.st-ctrl > select),
  :global(html.is-mobile-ui) .settings-shell :global(.st-select) {
    min-width: 0;
    max-width: 100%;
  }
  :global(html.is-mobile-ui) .preset-row {
    flex-wrap: wrap;
    max-width: 100%;
  }
  :global(html.is-mobile-ui) .p-label {
    min-width: 0;
    flex: 1 1 120px;
  }
  :global(html.is-mobile-ui) .settings-shell :global(.st-note) {
    overflow-wrap: anywhere;
    word-break: break-word;
  }
  :global(html.is-mobile-ui) .settings-shell :global(.btn-row) {
    flex-wrap: wrap;
  }
  :global(html.is-mobile-ui) .settings-shell :global(input[type="text"]),
  :global(html.is-mobile-ui) .settings-shell :global(input[type="password"]),
  :global(html.is-mobile-ui) .settings-shell :global(input[type="number"]),
  :global(html.is-mobile-ui) .settings-shell :global(textarea),
  :global(html.is-mobile-ui) .settings-shell :global(select) {
    max-width: 100%;
    box-sizing: border-box;
  }
  :global(html.is-mobile-ui) .settings-shell :global(.two-col) {
    grid-template-columns: 1fr;
  }
  @media (max-width: 720px) {
    .settings-shell {
      flex-direction: column;
    }
    .st-nav {
      width: 100%;
      border-right: none;
      border-bottom: 1px solid var(--border-subtle);
      padding: 10px;
    }
    .st-nav-list {
      flex-direction: row;
      overflow-x: auto;
    }
  }
</style>
