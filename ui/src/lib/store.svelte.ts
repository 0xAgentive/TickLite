import {
  api,
  defaultAppPrefs,
  smartViewKey,
  type AppIconId,
  type AppPrefsDto,
  type AppUpdateInfoDto,
  type CustomFilterDto,
  type DatePresetDto,
  type FocusLogEntryDto,
  type FocusSnapshot,
  type HabitViewDto,
  type ItemDetailDto,
  type ItemSummaryDto,
  type JediDailyReflectionDto,
  type JediMetricsDto,
  type JediTodayAnchorDto,
  type NoteFolderDto,
  type QuickAddOptions,
  type SearchResultItem,
  type SidebarCountsDto,
  type SmartView,
  type TaskTemplateDto,
  type ViewPrefsDto,
  type WindowGroupDto,
  type WindowGroupStatusDto,
} from "./api";
import { localIsoDate } from "./dateFormat";
import { configureHaptics, triggerHaptic } from "./haptics";
import { platform } from "./platform.svelte";
import { playCompletionSound } from "./sound";
import { applyThemeVariables, normalizeThemeId } from "./theme";

export type AppTab = "tasks" | "calendar" | "pomodoro" | "habits" | "statistics";

export interface NavHistoryEntry {
  view: SmartView;
  uid: string | null;
  mobileDetailOpen: boolean;
  label: string;
}

export interface SearchSessionState {
  active: boolean;
  query: string;
  includeCompleted: boolean;
  filterPrio: string;
  filterList: string;
  filterDate: string;
  filterHasAtt: boolean;
  results: SearchResultItem[];
  elapsedMs: number;
  scrollTop: number;
  visitedUids: string[];
  lastPickedUid: string | null;
}

export interface FailedDetachedSave {
  uid: string;
  title: string;
  error: string;
  payload: Parameters<typeof api.upsertItem>[0];
  fields: string[];
  drafts: {
    title: string;
    content: string;
    priority: string;
    startDraft: string;
    dueDraft: string;
    allDayDraft: boolean;
    timezone: string;
    repeatDraft: string | null;
    reminders: string[];
  };
}

function emptySearchSession(): SearchSessionState {
  return {
    active: false,
    query: "",
    includeCompleted: true,
    filterPrio: "",
    filterList: "",
    filterDate: "",
    filterHasAtt: false,
    results: [],
    elapsedMs: 0,
    scrollTop: 0,
    visitedUids: [],
    lastPickedUid: null,
  };
}

export class AppStore {
  activeTab = $state<AppTab>("tasks");
  currentView = $state<SmartView>({ kind: "today" });
  navHistory = $state<NavHistoryEntry[]>([]);
  navIndex = $state(-1);
  private navRestoring = false;
  sidebar = $state.raw<SidebarCountsDto | null>(null);
  items = $state.raw<ItemSummaryDto[]>([]);
  selectedUid = $state<string | null>(null);
  selectedDetail = $state.raw<ItemDetailDto | null>(null);
  detailDismissed = $state(false);
  focus = $state.raw<FocusSnapshot | null>(null);
  focusLog = $state.raw<FocusLogEntryDto[]>([]);
  habits = $state.raw<HabitViewDto[]>([]);
  jediMetrics = $state.raw<JediMetricsDto | null>(null);
  jediTodayReflection = $state.raw<JediDailyReflectionDto | null>(null);
  jediTodayAnchor = $state.raw<JediTodayAnchorDto | null>(null);
  jediCrowbarOpen = $state(false);
  jediInboxDigestOpen = $state(false);
  jediOnboardingOpen = $state(false);
  jediRitualOpen = $state(false);
  jediRitualTab = $state<"morning" | "evening" | "weekly" | null>(null);
  jediPomoTargetTab = $state<"pomo" | "stopwatch" | "reset" | null>(null);
  jediStatsOpenPrune = $state(false);
  noteFolders = $state.raw<NoteFolderDto[]>([]);
  pdfExportTarget = $state.raw<ItemDetailDto | null>(null);
  noteImportModal = $state<{ open: boolean; listUid?: string | null; folderUid?: string | null } | null>(null);
  appPrefs = $state.raw<AppPrefsDto>(defaultAppPrefs());
  viewPrefs = $state.raw<ViewPrefsDto>({
    view_mode: "list",
    group_by: "list",
    sort_by: "default",
    sort_dir: "asc",
    show_completed: false,
    show_details: true,
    show_subtasks: true,
    sort_subtasks: false,
  });
  datePresets = $state.raw<DatePresetDto[]>([]);
  customFilters = $state.raw<CustomFilterDto[]>([]);
  taskTemplates = $state.raw<TaskTemplateDto[]>([]);
  windowGroups = $state.raw<WindowGroupDto[]>([]);
  windowGroupStatuses = $state.raw<Record<string, WindowGroupStatusDto>>({});
  loadingItems = $state(false);
  loadError = $state<string | null>(null);
  todayKey = $state(localIsoDate());
  commandPaletteOpen = $state(false);
  searchSession = $state<SearchSessionState>(emptySearchSession());
  failedDetachedSaves = $state<FailedDetachedSave[]>([]);
  restoreDraftRequest = $state<FailedDetachedSave | null>(null);
  settingsModalOpen = $state(false);
  settingsDirectOpen = $state(false);
  settingsSection = $state<
    | "modules"
    | "smart_list"
    | "notifications"
    | "dates"
    | "appearance"
    | "mcp"
    | "more"
    | "integrations"
    | "hotkeys"
    | "about"
  >("smart_list");
  focusSettingsOpen = $state(false);
  mobileDrawerOpen = $state(false);
  mobileDetailOpen = $state(false);
  mobileQuickAddOpen = $state(false);
  mobileQuickAddPrefill = $state("");
  quickAddParent = $state<{ uid: string; title: string } | null>(null);
  lastCreatedSubtaskParentUid = $state<string | null>(null);
  mobileSelectMode = $state(false);
  mobileSelectAllSeq = $state(0);
  toastMsg = $state<string | null>(null);
  toastAction = $state<{ label: string; onClick: () => void } | null>(null);
  toastActions = $state<Array<{ label: string; onClick: () => void }>>([]);
  onboardingOpen = $state(false);
  demoModeActive = $state(false);
  appUpdateInfo = $state.raw<AppUpdateInfoDto | null>(null);
  appUpdateDismissedVer = $state<string | null>(null);
  appUpdateBusy = $state(false);
  appUpdateProgress = $state<{ stage: string; percent: number } | null>(null);
  highlightedItemUid = $state<string | null>(null);
  // BL-122: 10s non-blocking bottom Undo snackbar queue for task completions
  undoQueue = $state<
    Array<{
      id: string;
      title: string;
      uids: string[];
      createdAt: number;
      expiresAt: number;
    }>
  >([]);
  private undoTickTimer: ReturnType<typeof setInterval> | null = null;
  undoNowMs = $state(Date.now());
  undoPaused = $state(false);
  private undoPauseStartedAt = 0;
  private toastTimer: ReturnType<typeof setTimeout> | undefined;
  private highlightTimer: ReturnType<typeof setTimeout> | undefined;
  hasMoreItems = $state(false);
  dataVersion = $state(0);
  syncTimer: ReturnType<typeof setTimeout> | undefined;
  syncing = $state(false);
  lastSyncAt = $state<string | null>(null);
  lastSyncError = $state<string | null>(null);
  pendingSyncOps = $state(0);
  syncConfigured = $state(false);
  syncHasEndpoint = $state(false);
  syncHasToken = $state(false);
  aiPanelOpen = $state(false);
  aiOpenSeq = $state(0);
  aiSideBySideList = $state(false);
  aiSelectedUids = $state<string[]>([]);
  aiBatchMode = $state<string | null>(null);
  jediRadishRequest = $state<ItemSummaryDto | null>(null);
  aiContextScope = $state<{
    scope: string;
    scopeId: string | null;
    label: string;
    initialPrompt?: string;
    autoRun?: boolean;
  }>({ scope: "all", scopeId: null, label: "Все задачи" });
  appLocked = $state(false);
  hasAppLockPin = $state(false);
  backStack: Array<() => boolean> = [];
  private beforeSyncFlushers = new Set<() => Promise<void> | void>();

  registerBeforeSyncFlush(fn: () => Promise<void> | void): () => void {
    this.beforeSyncFlushers.add(fn);
    return () => {
      this.beforeSyncFlushers.delete(fn);
    };
  }

  playDoneSound() {
    playCompletionSound(
      this.appPrefs.notifications.completion_sound,
      this.appPrefs.notifications.volume,
      this.appPrefs.notifications.completion_sound_enabled !== false,
    );
  }

  pushBackHandler(fn: () => boolean): () => void {
    this.backStack.push(fn);
    return () => this.popBackHandler(fn);
  }

  popBackHandler(fn: () => boolean): void {
    const idx = this.backStack.lastIndexOf(fn);
    if (idx !== -1) {
      this.backStack.splice(idx, 1);
    }
  }

  runTopBackHandler(): boolean {
    if (this.backStack.length === 0) return false;
    const top = this.backStack[this.backStack.length - 1];
    const handled = top();
    if (handled) {
      const idx = this.backStack.lastIndexOf(top);
      if (idx !== -1) this.backStack.splice(idx, 1);
    }
    return handled;
  }

  openAiPanel(
    scope: string,
    scopeId: string | null,
    label: string,
    initialPrompt?: string,
    autoRun = false,
    opts?: { selectedUids?: string[]; batchMode?: string | null },
  ) {
    this.aiContextScope = { scope, scopeId, label, initialPrompt, autoRun };
    this.aiSelectedUids = opts?.selectedUids ? [...opts.selectedUids] : [];
    this.aiBatchMode = opts?.batchMode ?? null;
    this.aiOpenSeq += 1;
    this.aiPanelOpen = true;
  }

  private loadSeq = 0;
  private jediPresetSeq = 0;
  jediSwitching = $state(false);
  private prevLoadedKey = "";
  private todayTimer: ReturnType<typeof setInterval> | null = null;
  private todayVisListener: (() => void) | null = null;
  private lastLocalMutationAt = 0;
  private sidebarInflight: Promise<void> | null = null;
  private static readonly MAX_VIEW_CACHE = 24;
  private viewCache = new Map<
    string,
    {
      items: ItemSummaryDto[];
      prefs: ViewPrefsDto;
      hasMore: boolean;
      version: number;
    }
  >();

  private setViewCache(
    key: string,
    entry: {
      items: ItemSummaryDto[];
      prefs: ViewPrefsDto;
      hasMore: boolean;
      version: number;
    },
  ) {
    if (this.viewCache.has(key)) {
      this.viewCache.delete(key);
    }
    this.viewCache.set(key, entry);
    while (this.viewCache.size > AppStore.MAX_VIEW_CACHE) {
      const oldestKey = this.viewCache.keys().next().value;
      if (oldestKey === undefined) break;
      this.viewCache.delete(oldestKey);
    }
  }

  markLocalMutation() {
    this.lastLocalMutationAt = Date.now();
  }

  isRecentLocalMutation(windowMs = 600): boolean {
    return Date.now() - this.lastLocalMutationAt < windowMs;
  }

  get canNavBack(): boolean {
    return this.navIndex > 0;
  }

  get canNavForward(): boolean {
    return this.navIndex >= 0 && this.navIndex < this.navHistory.length - 1;
  }

  get navBackTitle(): string {
    return this.canNavBack ? this.navHistory[this.navIndex - 1]?.label ?? "" : "";
  }

  get navForwardTitle(): string {
    return this.canNavForward ? this.navHistory[this.navIndex + 1]?.label ?? "" : "";
  }

  pushNavSnapshot(override?: Partial<NavHistoryEntry>) {
    if (this.navRestoring) return;
    const view = override?.view ?? this.currentView;
    const uid = override?.uid !== undefined ? override.uid : this.selectedUid;
    const mobileDetailOpen =
      override?.mobileDetailOpen !== undefined ? override.mobileDetailOpen : this.mobileDetailOpen;
    const fallbackLabel = uid
      ? this.items.find((i) => i.uid === uid)?.title ??
        (this.selectedDetail?.uid === uid ? this.selectedDetail.title : "") ??
        this.viewTitle(view)
      : this.viewTitle(view);
    const label = (override?.label || fallbackLabel || this.viewTitle(view)).trim();
    const key = `${smartViewKey(view)}|${uid ?? ""}|${mobileDetailOpen ? 1 : 0}`;
    const cur = this.navIndex >= 0 ? this.navHistory[this.navIndex] : null;
    if (cur && `${smartViewKey(cur.view)}|${cur.uid ?? ""}|${cur.mobileDetailOpen ? 1 : 0}` === key) {
      if (label && cur.label !== label) {
        this.navHistory = this.navHistory.map((e, i) => (i === this.navIndex ? { ...e, label } : e));
      }
      return;
    }
    const next = [...this.navHistory.slice(0, this.navIndex + 1), { view, uid, mobileDetailOpen, label }];
    this.navHistory = next.slice(-40);
    this.navIndex = this.navHistory.length - 1;
  }

  async goNavHistory(delta: -1 | 1): Promise<boolean> {
    const nextIdx = this.navIndex + delta;
    if (nextIdx < 0 || nextIdx >= this.navHistory.length) return false;
    const entry = this.navHistory[nextIdx];
    this.navIndex = nextIdx;
    this.navRestoring = true;
    try {
      this.activeTab = "tasks";
      if (smartViewKey(entry.view) !== smartViewKey(this.currentView)) {
        await this.loadView(entry.view);
      }
      if (entry.uid) {
        const det = await api.getItemDetail(entry.uid).catch(() => null);
        if (det) {
          this.detailDismissed = false;
          this.selectedUid = det.uid;
          this.selectedDetail = det;
          this.mobileDetailOpen = entry.mobileDetailOpen;
        } else {
          this.mobileDetailOpen = false;
        }
      } else {
        this.mobileDetailOpen = false;
      }
      return true;
    } finally {
      this.navRestoring = false;
    }
  }

  invalidateCache() {
    this.dataVersion += 1;
  }

  contextMenu = $state<{
    x: number;
    y: number;
    item: ItemSummaryDto;
    bulkUids?: string[];
    initialSub?: "move" | "tags" | "parent" | "focus" | "subtask" | "due" | "priority";
    refreshUid?: string | null;
  } | null>(null);

  showToast(
    msg: string,
    action?: { label: string; onClick: () => void } | Array<{ label: string; onClick: () => void }>,
    durationMs = 3400,
  ) {
    clearTimeout(this.toastTimer);
    this.toastMsg = msg;
    const list = Array.isArray(action) ? action : action ? [action] : [];
    this.toastAction = list[0] ?? null;
    this.toastActions = list;
    this.toastTimer = setTimeout(() => {
      if (this.toastMsg === msg) {
        this.toastMsg = null;
        this.toastAction = null;
        this.toastActions = [];
      }
    }, list.length > 0 ? Math.max(durationMs, 6500) : durationMs);
  }

  applyTheme(theme: AppPrefsDto["theme"] = this.appPrefs.theme) {
    const norm = normalizeThemeId(theme);
    applyThemeVariables({ ...this.appPrefs, theme: norm });
    if (typeof document !== "undefined") {
      document.documentElement.dataset.lang = this.appPrefs.language === "en" ? "en" : "ru";
    }
  }

  viewTitle(v: SmartView = this.currentView): string {
    const en = this.appPrefs.language === "en";
    switch (v.kind) {
      case "inbox":
        return en ? "Inbox" : "Входящие";
      case "today":
        return en ? "Today" : "Сегодня";
      case "tomorrow":
        return en ? "Tomorrow" : "Завтра";
      case "next7_days":
        return en ? "Next 7 Days" : "Следующие 7 дней";
      case "all_open":
        return en ? "All Open" : "Все открытые";
      case "projects":
        return en ? "Projects" : "Проекты";
      case "later":
        return en ? "Later" : "Позже";
      case "notes":
        return en ? "Notes" : "Заметки";
      case "completed":
        return en ? "Completed" : "Выполнено";
      case "cancelled":
        return en ? "Won't Do" : "Не будет выполнено";
      case "trash":
        return en ? "Trash" : "Корзина";
      case "list":
        return this.sidebar?.lists.find((l) => l.uid === v.uid)?.name ?? (en ? "List" : "Список");
      case "tag":
        return this.sidebar?.tags.find((t) => t.uid === v.uid)?.label ?? v.uid;
      case "filter":
        return this.customFilters.find((f) => f.id === v.id)?.name ?? (en ? "Filter" : "Фильтр");
    }
  }

  async init() {
    await platform.init();
    await Promise.all([
      this.refreshAppPrefs(),
      this.refreshSidebar(),
      this.refreshFilters(),
      this.refreshTemplates(),
      this.loadView(this.currentView),
      this.refreshFocus(),
      this.refreshHabits(),
      this.refreshDatePresets(),
      platform.caps.window_groups ? this.refreshWindowGroups() : Promise.resolve(),
      this.refreshSyncStatus(),
      api.hasAppLockPin().then((hasPin) => {
        this.hasAppLockPin = hasPin;
      }),
      api.getDemoModeStatus().then((st) => {
        this.demoModeActive = st.active;
      }).catch(() => {}),
    ]);
    configureHaptics(this.appPrefs.haptic_enabled !== false, this.appPrefs.haptic_intensity ?? "medium");
    if (this.appPrefs.auto_check_updates !== false) {
      void this.checkForUpdates(true);
    }
    if (this.appPrefs.app_lock_enabled && this.hasAppLockPin) {
      this.appLocked = true;
    } else if (!this.appPrefs.onboarding_completed) {
      this.onboardingOpen = true;
    }
    // Auto-pull/push on startup if configured and not manual_only
    if (!this.todayTimer && typeof window !== "undefined") {
      const refreshToday = () => {
        const next = localIsoDate();
        if (next !== this.todayKey) {
          this.todayKey = next;
          this.invalidateCache();
          const vk = this.currentView.kind;
          const isDateView =
            vk === "today" || vk === "tomorrow" || vk === "next7_days" || vk === "filter";
          void Promise.all([
            this.refreshSidebar(),
            this.refreshHabits(),
            isDateView ? this.loadView(this.currentView, false, true) : Promise.resolve(),
          ]);
        }
      };
      this.todayTimer = setInterval(refreshToday, 60_000);
      this.todayVisListener = () => {
        if (document.visibilityState === "visible") refreshToday();
      };
      document.addEventListener("visibilitychange", this.todayVisListener);
    }
    if (this.appPrefs.auto_sync && this.appPrefs.sync_interval_mode !== "manual_only" && !this.demoModeActive) {
      void this.runSyncNow(false);
    }
  }

  async checkForUpdates(silent = true) {
    try {
      const info = await api.checkAppUpdate();
      this.appUpdateInfo = info;
      if (!silent) {
        if (info.update_available) {
          this.showToast(
            this.appPrefs.language === "en"
              ? `Update available: v${info.latest_version}`
              : `Доступно обновление: v${info.latest_version}`,
          );
        } else {
          this.showToast(
            this.appPrefs.language === "en"
              ? `Up to date (v${info.current_version})`
              : `Установлена актуальная версия (v${info.current_version})`,
          );
        }
      }
    } catch (err) {
      if (!silent) {
        this.showToast(err instanceof Error ? err.message : String(err));
      }
    }
  }

  async installPendingUpdate() {
    if (!this.appUpdateInfo || this.appUpdateBusy) return;
    this.appUpdateBusy = true;
    this.appUpdateProgress = { stage: "downloading", percent: 0 };
    try {
      const outPath = await api.downloadAndInstallUpdate(this.appUpdateInfo);
      if (platform.caps.is_mobile && outPath) {
        const res = (window as unknown as { TickLiteAndroid?: { installUpdateApk?: (p: string) => string } })
          .TickLiteAndroid?.installUpdateApk?.(outPath);
        if (res === "permission_required") {
          this.showToast(
            this.appPrefs.language === "en"
              ? "Allow 'Install unknown apps' in Android settings, then tap Install again"
              : "Разрешите установку из этого источника в настройках Android и нажмите снова",
          );
        }
      }
    } catch (err) {
      this.showToast(err instanceof Error ? err.message : String(err));
    } finally {
      this.appUpdateBusy = false;
    }
  }

  async toggleDemoMode(enable: boolean) {
    const st = await api.toggleDemoMode(enable);
    this.demoModeActive = st.active;
    this.selectedUid = null;
    this.selectedDetail = null;
    this.undoQueue = [];
    await this.reloadWorkspace();
    this.showToast(
      enable
        ? this.appPrefs.language === "en"
          ? "Demo Mode enabled (isolated DB, sync paused)"
          : "Демо-режим включён (изолированная БД, синк приостановлен)"
        : this.appPrefs.language === "en"
          ? "Returned to personal workspace"
          : "Возврат к личному пространству",
    );
  }

  async resetDemoData() {
    await api.resetDemoMode();
    if (this.demoModeActive) {
      await this.reloadWorkspace();
    }
    this.showToast(
      this.appPrefs.language === "en" ? "Demo dataset reset" : "Демо-данные сброшены",
    );
  }

  highlightItemBriefly(uid: string) {
    clearTimeout(this.highlightTimer);
    this.highlightedItemUid = uid;
    this.highlightTimer = setTimeout(() => {
      if (this.highlightedItemUid === uid) this.highlightedItemUid = null;
    }, 2600);
  }

  private static readonly UNDO_TTL_MS = 10_000;

  private resetUndoPause() {
    this.undoPaused = false;
    this.undoPauseStartedAt = 0;
  }

  private ensureUndoTicker() {
    if (this.undoTickTimer || typeof window === "undefined") return;
    this.undoTickTimer = setInterval(() => {
      if (this.undoQueue.length === 0) {
        this.resetUndoPause();
        clearInterval(this.undoTickTimer!);
        this.undoTickTimer = null;
        return;
      }
      if (this.undoPaused) return;
      const now = Date.now();
      this.undoNowMs = now;
      const next = this.undoQueue.filter((e) => e.expiresAt > now);
      if (next.length !== this.undoQueue.length) {
        this.undoQueue = next;
      }
      if (this.undoQueue.length === 0) {
        this.resetUndoPause();
        if (this.undoTickTimer) {
          clearInterval(this.undoTickTimer);
          this.undoTickTimer = null;
        }
      }
    }, 150);
  }

  setUndoHover(paused: boolean) {
    if (paused) {
      if (this.undoQueue.length === 0) {
        this.resetUndoPause();
        return;
      }
      if (!this.undoPaused) {
        this.undoPaused = true;
        this.undoPauseStartedAt = Date.now();
      }
      return;
    }
    if (!this.undoPaused || this.undoPauseStartedAt <= 0 || this.undoQueue.length === 0) {
      this.resetUndoPause();
      return;
    }
    const now = Date.now();
    const rawDelta = Math.max(0, now - this.undoPauseStartedAt);
    const delta = Math.min(rawDelta, AppStore.UNDO_TTL_MS);
    this.resetUndoPause();
    this.undoNowMs = now;
    this.undoQueue = this.undoQueue.map((e) => ({
      ...e,
      expiresAt: Math.min(now + AppStore.UNDO_TTL_MS, e.expiresAt + delta),
    }));
  }

  dismissUndo(id?: string) {
    if (!id) {
      this.undoQueue = [];
      this.resetUndoPause();
    } else {
      this.undoQueue = this.undoQueue.filter((e) => e.id !== id);
      if (this.undoQueue.length === 0) {
        this.resetUndoPause();
      }
    }
  }

  async undoEntry(id: string) {
    const entry = this.undoQueue.find((e) => e.id === id);
    if (!entry) return;
    this.undoQueue = this.undoQueue.filter((e) => e.id !== id);
    if (this.undoQueue.length === 0) {
      this.resetUndoPause();
    }
    await api.reopenItemsBatch(entry.uids);
    triggerHaptic("tap");
    await this.refreshAfterMutation(entry.uids[0]);
  }

  async undoAllPending() {
    const allUids = this.undoQueue.flatMap((e) => e.uids);
    this.undoQueue = [];
    this.resetUndoPause();
    if (allUids.length === 0) return;
    await api.reopenItemsBatch(allUids);
    triggerHaptic("tap");
    await this.refreshAfterMutation(allUids[0]);
  }

  async reloadWorkspace(): Promise<void> {
    this.clearSearchSession();
    this.failedDetachedSaves = [];
    this.restoreDraftRequest = null;
    this.invalidateCache();
    await Promise.all([
      this.refreshSidebar(),
      this.loadView(this.currentView, false, true),
      this.refreshHabits(),
      this.refreshFocus(),
      this.refreshDatePresets(),
      this.refreshAppPrefs(),
      platform.caps.window_groups ? this.refreshWindowGroups() : Promise.resolve(),
    ]);
  }

  async refreshAppPrefs() {
    const loaded = await api.getAppPrefs();
    const def = defaultAppPrefs();
    this.appPrefs = {
      ...def,
      ...loaded,
      theme: normalizeThemeId(loaded.theme),
      notifications: {
        ...def.notifications,
        ...(loaded.notifications ?? {}),
        snooze_presets:
          Array.isArray(loaded.notifications?.snooze_presets) && loaded.notifications.snooze_presets.length > 0
            ? loaded.notifications.snooze_presets
            : def.notifications.snooze_presets,
        show_description:
          typeof loaded.notifications?.show_description === "boolean"
            ? loaded.notifications.show_description
            : true,
        show_checklist:
          typeof loaded.notifications?.show_checklist === "boolean"
            ? loaded.notifications.show_checklist
            : true,
        show_subtasks:
          typeof loaded.notifications?.show_subtasks === "boolean"
            ? loaded.notifications.show_subtasks
            : true,
        quick_actions:
          Array.isArray(loaded.notifications?.quick_actions) && loaded.notifications.quick_actions.length > 0
            ? loaded.notifications.quick_actions
            : def.notifications.quick_actions,
        completion_sound_enabled:
          typeof loaded.notifications?.completion_sound_enabled === "boolean"
            ? loaded.notifications.completion_sound_enabled
            : true,
        toast_auto_hide_secs:
          typeof loaded.notifications?.toast_auto_hide_secs === "number" &&
          Number.isFinite(loaded.notifications.toast_auto_hide_secs)
            ? Math.max(0, Math.min(3600, Math.round(loaded.notifications.toast_auto_hide_secs)))
            : 0,
      },
      defaults: {
        ...def.defaults,
        ...(loaded.defaults ?? {}),
        reminder_presets:
          Array.isArray(loaded.defaults?.reminder_presets) && loaded.defaults.reminder_presets.length > 0
            ? loaded.defaults.reminder_presets
            : def.defaults.reminder_presets,
        recent_custom_reminders: Array.isArray(loaded.defaults?.recent_custom_reminders)
          ? loaded.defaults.recent_custom_reminders.filter((x): x is string => typeof x === "string" && x.trim().length > 0).slice(0, 3)
          : [],
      },
      enabled_modules: { ...def.enabled_modules, ...(loaded.enabled_modules ?? {}) },
      date_time: { ...def.date_time, ...(loaded.date_time ?? {}) },
      smart_recognition: { ...def.smart_recognition, ...(loaded.smart_recognition ?? {}) },
      sidebar_section_order:
        Array.isArray(loaded.sidebar_section_order) && loaded.sidebar_section_order.length > 0
          ? loaded.sidebar_section_order
          : def.sidebar_section_order,
      detail_section_order:
        Array.isArray(loaded.detail_section_order) && loaded.detail_section_order.length > 0
          ? loaded.detail_section_order
          : def.detail_section_order,
      detail_view_mode: loaded.detail_view_mode === "read" ? "read" : "edit",
      editor_show_line_numbers:
        typeof loaded.editor_show_line_numbers === "boolean"
          ? loaded.editor_show_line_numbers
          : def.editor_show_line_numbers,
      window_dock_orientation:
        loaded.window_dock_orientation === "horizontal" ? "horizontal" : "vertical",
      show_activity_log:
        typeof loaded.show_activity_log === "boolean" ? loaded.show_activity_log : true,
      editor_toolbar_open:
        typeof loaded.editor_toolbar_open === "boolean" ? loaded.editor_toolbar_open : true,
      sync_interval_mode: loaded.sync_interval_mode || def.sync_interval_mode,
      launch_at_startup: typeof loaded.launch_at_startup === "boolean" ? loaded.launch_at_startup : def.launch_at_startup,
      start_minimized_to_tray:
        typeof loaded.start_minimized_to_tray === "boolean" ? loaded.start_minimized_to_tray : def.start_minimized_to_tray,
      app_lock_enabled: typeof loaded.app_lock_enabled === "boolean" ? loaded.app_lock_enabled : def.app_lock_enabled,
      mcp: { ...def.mcp, ...(loaded.mcp ?? {}) },
      ai: {
        ...def.ai,
        ...(loaded.ai ?? {}),
        custom_skills: Array.isArray(loaded.ai?.custom_skills) ? loaded.ai.custom_skills : [],
      },
      obsidian: { ...def.obsidian, ...(loaded.obsidian ?? {}) },
      custom_accent: loaded.custom_accent ?? null,
      custom_background: loaded.custom_background ?? null,
      custom_foreground: loaded.custom_foreground ?? null,
      custom_theme_profiles: Array.isArray(loaded.custom_theme_profiles)
        ? loaded.custom_theme_profiles
        : [],
      active_custom_profile_id:
        typeof loaded.active_custom_profile_id === "string" ? loaded.active_custom_profile_id : null,
      mobile_quick_ball_opacity:
        typeof loaded.mobile_quick_ball_opacity === "number"
          ? Math.max(20, Math.min(100, Math.round(loaded.mobile_quick_ball_opacity)))
          : 85,
      calendar_hour_height:
        typeof loaded.calendar_hour_height === "number"
          ? Math.max(28, Math.min(120, Math.round(loaded.calendar_hour_height)))
          : 56,
      mobile_detail_style: loaded.mobile_detail_style === "dialog" ? "dialog" : "page",
      mobile_swipes: {
        left:
          Array.isArray(loaded.mobile_swipes?.left) && loaded.mobile_swipes.left.length === 3
            ? loaded.mobile_swipes.left
            : def.mobile_swipes!.left,
        right:
          Array.isArray(loaded.mobile_swipes?.right) && loaded.mobile_swipes.right.length === 2
            ? loaded.mobile_swipes.right
            : def.mobile_swipes!.right,
      },
      mobile_shortcuts:
        Array.isArray(loaded.mobile_shortcuts) && loaded.mobile_shortcuts.length > 0
          ? loaded.mobile_shortcuts.slice(0, 4)
          : def.mobile_shortcuts,
      mobile_bottom_tabs:
        Array.isArray(loaded.mobile_bottom_tabs) && loaded.mobile_bottom_tabs.length > 0
          ? loaded.mobile_bottom_tabs.slice(0, 5)
          : def.mobile_bottom_tabs,
      mobile_quick_add_bar:
        typeof loaded.mobile_quick_add_bar === "boolean" ? loaded.mobile_quick_add_bar : true,
      mobile_quick_ball:
        typeof loaded.mobile_quick_ball === "boolean" ? loaded.mobile_quick_ball : false,
      mobile_process_text:
        typeof loaded.mobile_process_text === "boolean" ? loaded.mobile_process_text : true,
      mobile_ongoing_notif:
        typeof loaded.mobile_ongoing_notif === "boolean" ? loaded.mobile_ongoing_notif : false,
      mobile_bottom_nav_labels:
        typeof loaded.mobile_bottom_nav_labels === "boolean" ? loaded.mobile_bottom_nav_labels : true,
      onboarding_completed:
        typeof loaded.onboarding_completed === "boolean" ? loaded.onboarding_completed : false,
      jedi_mode: loaded.jedi_mode || "off",
      jedi_must_today_limit:
        typeof loaded.jedi_must_today_limit === "number"
          ? Math.max(1, Math.min(10, Math.round(loaded.jedi_must_today_limit)))
          : 3,
      jedi_hide_parents_in_monkey_view:
        typeof loaded.jedi_hide_parents_in_monkey_view === "boolean"
          ? loaded.jedi_hide_parents_in_monkey_view
          : true,
      jedi_hide_sidebar_counts:
        typeof loaded.jedi_hide_sidebar_counts === "boolean"
          ? loaded.jedi_hide_sidebar_counts
          : true,
      jedi_vacation_mode: Boolean(loaded.jedi_vacation_mode),
      jedi_quiet_alarms:
        typeof loaded.jedi_quiet_alarms === "boolean" ? loaded.jedi_quiet_alarms : true,
      jedi_hide_achievement_score:
        typeof loaded.jedi_hide_achievement_score === "boolean"
          ? loaded.jedi_hide_achievement_score
          : true,
      jedi_migration_prompt_dismissed: Boolean(loaded.jedi_migration_prompt_dismissed),
      jedi_calendar_meetings_only: Boolean(loaded.jedi_calendar_meetings_only),
      jedi_ritual_morning_ping_enabled: Boolean(loaded.jedi_ritual_morning_ping_enabled),
      jedi_ritual_morning_time:
        typeof loaded.jedi_ritual_morning_time === "string" && loaded.jedi_ritual_morning_time.trim()
          ? loaded.jedi_ritual_morning_time.trim()
          : "09:00",
      jedi_ritual_evening_ping_enabled: Boolean(loaded.jedi_ritual_evening_ping_enabled),
      jedi_ritual_evening_time:
        typeof loaded.jedi_ritual_evening_time === "string" && loaded.jedi_ritual_evening_time.trim()
          ? loaded.jedi_ritual_evening_time.trim()
          : "20:30",
      jedi_ritual_weekly_ping_enabled: Boolean(loaded.jedi_ritual_weekly_ping_enabled),
      jedi_ritual_weekly_day:
        typeof loaded.jedi_ritual_weekly_day === "number"
          ? Math.max(0, Math.min(6, Math.round(loaded.jedi_ritual_weekly_day)))
          : 0,
      jedi_ritual_weekly_time:
        typeof loaded.jedi_ritual_weekly_time === "string" && loaded.jedi_ritual_weekly_time.trim()
          ? loaded.jedi_ritual_weekly_time.trim()
          : "19:00",
      show_empty_section_counters: Boolean(loaded.show_empty_section_counters),
      quick_add_presets_enabled:
        typeof loaded.quick_add_presets_enabled === "boolean"
          ? loaded.quick_add_presets_enabled
          : true,
      quick_add_date_presets:
        Array.isArray(loaded.quick_add_date_presets) && loaded.quick_add_date_presets.length > 0
          ? loaded.quick_add_date_presets.filter((x): x is string => typeof x === "string" && x.trim().length > 0)
          : def.quick_add_date_presets,
    };
    this.applyTheme(this.appPrefs.theme);
    if (this.appPrefs.jedi_mode !== "off") {
      void this.refreshJediState();
    }
  }

  async refreshJediState() {
    try {
      const lim = Math.max(1, this.appPrefs.jedi_must_today_limit ?? 3);
      const [m, r, a] = await Promise.all([
        api.getJediMetrics(),
        api.getJediReflection(this.todayKey),
        api.getJediTodayAnchor(lim),
      ]);
      this.jediMetrics = m;
      this.jediTodayReflection = r;
      this.jediTodayAnchor = a;
    } catch (err) {
      console.warn("[jedi] refreshJediState failed:", err);
    }
  }

  async refreshNoteFolders(listUid?: string | null) {
    try {
      this.noteFolders = await api.listNoteFolders(listUid ?? null);
    } catch (err) {
      console.warn("[note_folders] refresh failed:", err);
    }
  }

  openPdfExport(item: ItemDetailDto) {
    this.pdfExportTarget = item;
  }

  openNoteImport(listUid?: string | null, folderUid?: string | null) {
    this.noteImportModal = { open: true, listUid: listUid ?? null, folderUid: folderUid ?? null };
  }

  openJediRitual(tab?: "morning" | "evening" | "weekly" | null) {
    this.jediRitualTab = tab ?? null;
    this.jediRitualOpen = true;
  }

  private jediCommittedPrefs: AppPrefsDto | null = null;
  private jediCommittedView: SmartView | null = null;

  async applyJediPreset(mode: "off" | "calm_start" | "full" | "custom"): Promise<boolean> {
    const seq = ++this.jediPresetSeq;
    if (!this.jediSwitching) {
      this.jediCommittedPrefs = this.appPrefs;
      this.jediCommittedView = this.currentView;
    }
    this.jediSwitching = true;
    const rollbackPrefs = this.jediCommittedPrefs ?? this.appPrefs;
    const rollbackView = this.jediCommittedView ?? this.currentView;
    const wasOff = (this.appPrefs.jedi_mode ?? "off") === "off";
    const patch: Partial<AppPrefsDto> =
      mode === "off"
        ? { jedi_mode: "off" }
        : mode === "calm_start"
          ? {
              jedi_mode: "calm_start",
              jedi_hide_parents_in_monkey_view: true,
              jedi_hide_sidebar_counts: true,
              jedi_hide_achievement_score: true,
              jedi_quiet_alarms: true,
            }
          : mode === "full"
            ? {
                jedi_mode: "full",
                jedi_hide_parents_in_monkey_view: true,
                jedi_hide_sidebar_counts: true,
                jedi_hide_achievement_score: true,
                jedi_quiet_alarms: true,
                jedi_calendar_meetings_only: true,
              }
            : { jedi_mode: "custom" };
    const next: AppPrefsDto = {
      ...this.appPrefs,
      ...patch,
      theme: normalizeThemeId(patch.theme ?? this.appPrefs.theme),
    };
    const targetView: SmartView =
      mode === "off" && (this.currentView.kind === "projects" || this.currentView.kind === "later")
        ? { kind: "today" }
        : this.currentView;

    // Optimistic UI commit: toggle icon, sidebar, and active mode instantaneously.
    this.appPrefs = next;
    this.applyTheme(next.theme);
    this.currentView = targetView;
    this.markLocalMutation();

    try {
      await api.saveAppPrefs(next);
      if (seq === this.jediPresetSeq) {
        this.jediCommittedPrefs = next;
        this.jediCommittedView = targetView;
      }
    } catch (err) {
      if (seq === this.jediPresetSeq) {
        this.appPrefs = rollbackPrefs;
        this.applyTheme(rollbackPrefs.theme);
        this.currentView = rollbackView;
        this.jediCommittedPrefs = null;
        this.jediCommittedView = null;
        this.jediSwitching = false;
        throw err;
      }
      return false;
    }

    try {
      if (seq !== this.jediPresetSeq) return false;
      this.viewCache.clear();
      this.invalidateCache();
      const key = smartViewKey(targetView);
      const mapSortBy = (s: ViewPrefsDto["sort_by"]): string => {
        if (s === "date") return "due";
        if (s === "created_at") return "created";
        if (s === "default") return "manual";
        return s;
      };
      const [sidebarRes, viewRes, jediRes] = await Promise.allSettled([
        api.getSidebarCounts(),
        (async () => {
          const rawPrefs = await api.getViewPrefs(key);
          const prefs = this.normalizeTagGroupPrefs(targetView, rawPrefs);
          const includeCompleted =
            prefs.show_completed && targetView.kind !== "completed" && targetView.kind !== "trash";
          const batch = await api.querySmartView(targetView, 200, 0, {
            includeCompleted,
            sortBy: mapSortBy(prefs.sort_by),
            sortDir: prefs.sort_dir,
          });
          return { prefs, batch };
        })(),
        mode !== "off" ? this.refreshJediState() : Promise.resolve(),
      ]);
      if (seq !== this.jediPresetSeq) return false;
      if (sidebarRes.status === "rejected") {
        console.warn("[jedi] applyJediPreset sidebar refresh failed:", sidebarRes.reason);
      }
      if (viewRes.status === "rejected") {
        console.warn("[jedi] applyJediPreset view refresh failed:", viewRes.reason);
      }
      if (jediRes.status === "rejected") {
        console.warn("[jedi] applyJediPreset state refresh failed:", jediRes.reason);
      }

      if (sidebarRes.status === "fulfilled") {
        this.sidebar = sidebarRes.value;
      }
      if (viewRes.status === "fulfilled") {
        this.loadSeq += 1;
        const { prefs, batch } = viewRes.value;
        this.prevLoadedKey = key;
        this.viewPrefs = prefs;
        this.items = batch;
        this.hasMoreItems = batch.length === 200;
        this.loadingItems = false;
        this.loadError = null;
        this.setViewCache(key, {
          items: batch,
          prefs,
          hasMore: this.hasMoreItems,
          version: this.dataVersion,
        });
        if (batch.length === 0) {
          this.selectedUid = null;
          this.selectedDetail = null;
        } else if (this.selectedUid && !batch.some((x) => x.uid === this.selectedUid) && !this.detailDismissed) {
          void this.selectItem(batch[0].uid);
        }
      }
      this.notifyAndroidNativeState();
      this.scheduleAutoSync();
      if (wasOff && mode !== "off" && typeof localStorage !== "undefined" && !localStorage.getItem("ticklite_jedi_onboarded_v1")) {
        this.jediOnboardingOpen = true;
      }
      return true;
    } finally {
      if (seq === this.jediPresetSeq) {
        this.jediSwitching = false;
        this.jediCommittedPrefs = null;
        this.jediCommittedView = null;
      }
    }
  }

  async saveAppPrefs(patch: Partial<AppPrefsDto>) {
    this.markLocalMutation();
    const next: AppPrefsDto = {
      ...this.appPrefs,
      ...patch,
      theme: normalizeThemeId(patch.theme ?? this.appPrefs.theme),
    };
    this.appPrefs = next;
    this.applyTheme(next.theme);
    await api.saveAppPrefs(next);
    try {
      const br = (window as unknown as {
        TickLiteAndroid?: {
          updateShortcuts?: (json: string) => void;
          setProcessTextEnabled?: (enabled: boolean) => boolean;
          setOngoingQuickAddNotification?: (enabled: boolean) => boolean;
          setQuickBallOpacity?: (percent: number) => number;
        };
      }).TickLiteAndroid;
      if ("mobile_shortcuts" in patch && next.mobile_shortcuts) {
        br?.updateShortcuts?.(JSON.stringify(next.mobile_shortcuts));
      }
      if ("mobile_process_text" in patch) {
        br?.setProcessTextEnabled?.(Boolean(next.mobile_process_text));
      }
      if ("mobile_ongoing_notif" in patch) {
        br?.setOngoingQuickAddNotification?.(Boolean(next.mobile_ongoing_notif));
      }
      if ("mobile_quick_ball_opacity" in patch && typeof next.mobile_quick_ball_opacity === "number") {
        br?.setQuickBallOpacity?.(Math.max(20, Math.min(100, Math.round(next.mobile_quick_ball_opacity))));
      }
    } catch {
      // ignore outside Android WebView
    }
    this.scheduleAutoSync();
  }

  async setAppIcon(iconId: AppIconId) {
    this.markLocalMutation();
    this.appPrefs = { ...this.appPrefs, app_icon: iconId };
    await api.setAppIcon(iconId);
  }

  async refreshFilters() {
    this.customFilters = await api.listCustomFilters();
  }

  async refreshTemplates() {
    this.taskTemplates = await api.listTaskTemplates();
  }

  async refreshWindowGroups() {
    const [groups, statuses] = await Promise.all([
      api.listWindowGroups(),
      api.getWindowGroupsStatus(),
    ]);
    this.windowGroups = groups;
    const map: Record<string, WindowGroupStatusDto> = {};
    for (const s of statuses) map[s.id] = s;
    this.windowGroupStatuses = map;
  }

  async refreshWindowGroupStatuses() {
    const statuses = await api.getWindowGroupsStatus();
    const map: Record<string, WindowGroupStatusDto> = {};
    for (const s of statuses) map[s.id] = s;
    this.windowGroupStatuses = map;
  }

  private syncInflight: Promise<boolean> | null = null;

  async refreshSyncStatus() {
    try {
      const cfg = await api.getSyncConfig();
      this.pendingSyncOps = cfg.pending_ops;
      this.syncHasEndpoint = Boolean(cfg.endpoint_url?.trim());
      this.syncHasToken = Boolean(cfg.has_token);
      this.syncConfigured = this.syncHasEndpoint && this.syncHasToken;
    } catch {
      // ignore
    }
  }

  async applyPairingUri(raw: string): Promise<{ ok: boolean; error?: string }> {
    const en = this.appPrefs.language === "en";
    const trimmed = raw.trim();
    if (!trimmed) {
      return { ok: false, error: en ? "Pairing code is empty" : "Код паринга пуст" };
    }
    let endpoint = "";
    let token = "";
    try {
      if (trimmed.toLowerCase().startsWith("ticklite://")) {
        const u = new URL(trimmed);
        if (u.hostname !== "pair" && u.pathname !== "//pair" && !u.pathname.includes("pair")) {
          throw new Error("bad host");
        }
        endpoint = (u.searchParams.get("e") ?? u.searchParams.get("endpoint") ?? "").trim();
        token = (u.searchParams.get("t") ?? u.searchParams.get("token") ?? "").trim();
      } else {
        const normalized = trimmed.replace(/-/g, "+").replace(/_/g, "/");
        const padded = normalized + "=".repeat((4 - (normalized.length % 4)) % 4);
        const decoded = JSON.parse(atob(padded)) as { e?: string; t?: string; endpoint?: string; token?: string };
        endpoint = String(decoded.e ?? decoded.endpoint ?? "").trim();
        token = String(decoded.t ?? decoded.token ?? "").trim();
      }
      if (!endpoint || !token || !(endpoint.startsWith("https://") || endpoint.startsWith("http://"))) {
        throw new Error("missing fields");
      }
    } catch {
      const msg = en
        ? "Invalid pairing code (expected ticklite://pair?e=...&t=...)"
        : "Неверный формат кода паринга (ожидается ticklite://pair?e=...&t=...)";
      this.showToast(msg);
      return { ok: false, error: msg };
    }
    try {
      this.syncing = true;
      this.lastSyncError = null;
      const cfg = await api.saveSyncConfig(endpoint, token);
      this.syncConfigured = Boolean(cfg.endpoint_url && cfg.has_token);
      this.syncHasEndpoint = Boolean(cfg.endpoint_url);
      this.syncHasToken = Boolean(cfg.has_token);
      if (cfg.last_pulled_seq === 0) {
        await api.pullFullSnapshot().catch(() => null);
      }
      const rep = await api.triggerSyncNow();
      this.lastSyncAt = new Date().toISOString();
      this.pendingSyncOps = 0;
      await Promise.all([
        this.refreshAppPrefs(),
        this.refreshSidebar(),
        this.refreshFilters(),
        this.refreshTemplates(),
        this.refreshHabits(),
        this.refreshFocus(),
        this.loadView(this.currentView, false, true),
        this.refreshSyncStatus(),
      ]);
      this.notifyAndroidNativeState();
      this.showToast(
        en
          ? `Paired & synced · ↑${rep.pushed_ops} ↓${rep.applied_ops}`
          : `Устройство привязано · ↑${rep.pushed_ops} ↓${rep.applied_ops}`,
      );
      return { ok: true };
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.lastSyncError = msg;
      this.showToast(en ? `Pairing sync failed: ${msg}` : `Ошибка синхронизации при привязке: ${msg}`);
      return { ok: false, error: msg };
    } finally {
      this.syncing = false;
    }
  }

  notifyAndroidNativeState(): void {
    try {
      (window as unknown as { TickLiteAndroid?: { refreshNativeState?: () => void } }).TickLiteAndroid?.refreshNativeState?.();
    } catch {
      // ignore
    }
  }

  async runSyncNow(showFeedback = false): Promise<boolean> {
    if (this.syncInflight) return this.syncInflight;
    const en = this.appPrefs.language === "en";
    this.syncInflight = (async () => {
      try {
        const cfg = await api.getSyncConfig();
        this.pendingSyncOps = cfg.pending_ops;
        this.syncHasEndpoint = Boolean(cfg.endpoint_url?.trim());
        this.syncHasToken = Boolean(cfg.has_token);
        this.syncConfigured = this.syncHasEndpoint && this.syncHasToken;
        if (!this.syncConfigured) {
          if (showFeedback) {
            this.showToast(
              !this.syncHasEndpoint
                ? en
                  ? "VPS Sync URL missing — open Settings → Integrations"
                  : "Не указан VPS Sync URL — откройте Настройки → Интеграции"
                : en
                  ? "Device Bearer token missing — enter token or pair via QR"
                  : "Не сохранён Bearer-токен устройства — введите токен или привяжите по QR",
            );
            this.settingsSection = "integrations";
            this.settingsDirectOpen = true;
            this.settingsModalOpen = true;
          }
          return false;
        }
        this.syncing = true;
        this.lastSyncError = null;
        if (this.beforeSyncFlushers.size > 0) {
          await Promise.allSettled(Array.from(this.beforeSyncFlushers, (fn) => Promise.resolve(fn())));
        }
        // Fresh device bootstrap: pull gzipped snapshot before delta sync even if local pref ops are pending
        if (cfg.last_pulled_seq === 0 && (this.sidebar?.all_open ?? 0) === 0) {
          await api.pullFullSnapshot().catch(() => null);
        }
        const rep = await api.triggerSyncNow();
        this.lastSyncAt = new Date().toISOString();
        this.pendingSyncOps = 0;
        const changed = rep.pushed_ops > 0 || rep.applied_ops > 0;
        if (rep.applied_ops > 0 || cfg.last_pulled_seq === 0) {
          await Promise.all([
            this.refreshAppPrefs(),
            this.refreshFilters(),
            this.refreshTemplates(),
            this.refreshAfterMutation(undefined, false, true),
            this.refreshHabits(),
            this.refreshFocus(),
          ]);
        }
        if (changed || cfg.last_pulled_seq === 0) {
          this.notifyAndroidNativeState();
        }
        if (showFeedback) {
          this.showToast(
            en
              ? `Sync OK · ↑${rep.pushed_ops} ↓${rep.applied_ops}`
              : `Синхронизация ОК · ↑${rep.pushed_ops} ↓${rep.applied_ops}`,
          );
        }
        return changed;
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        this.lastSyncError = msg;
        if (showFeedback) {
          this.showToast(en ? `Sync error: ${msg}` : `Ошибка синхронизации: ${msg}`);
        }
        return false;
      } finally {
        this.syncing = false;
        this.syncInflight = null;
        void this.refreshSyncStatus();
      }
    })();
    return this.syncInflight;
  }

  scheduleAutoSync() {
    void this.refreshSyncStatus();
    if (!this.appPrefs.auto_sync || this.appPrefs.sync_interval_mode === "manual_only") return;
    clearTimeout(this.syncTimer);
    this.syncTimer = setTimeout(() => {
      void this.runSyncNow(false);
    }, 1500);
  }

  async refreshSidebar(force = false, skipJediRefresh = false) {
    if (!force && this.sidebarInflight) return this.sidebarInflight;
    const p = api
      .getSidebarCounts()
      .then((res) => {
        if (this.sidebarInflight === p) {
          this.sidebar = res;
          if (!skipJediRefresh && this.appPrefs.jedi_mode !== "off") {
            void this.refreshJediState();
          }
        }
      })
      .finally(() => {
        if (this.sidebarInflight === p) {
          this.sidebarInflight = null;
        }
      });
    this.sidebarInflight = p;
    return p;
  }

  async refreshDatePresets() {
    this.datePresets = await api.getDatePresets();
  }

  private normalizeTagGroupPrefs(view: SmartView, prefs: ViewPrefsDto): ViewPrefsDto {
    if (view.kind === "tag" && prefs.group_by === "none") {
      const hasKids = (this.sidebar?.tags ?? []).some((t) => t.parent_uid === view.uid);
      if (hasKids) {
        return { ...prefs, group_by: "tag" };
      }
    }
    return prefs;
  }

  async loadView(view: SmartView, append = false, forceRefresh = false) {
    const key = smartViewKey(view);
    const viewChanged = key !== this.prevLoadedKey;
    const seq = ++this.loadSeq;
    this.currentView = view;
    this.loadError = null;

    const mapSortBy = (s: ViewPrefsDto["sort_by"]): string => {
      if (s === "date") return "due";
      if (s === "created_at") return "created";
      if (s === "default") return "manual";
      return s;
    };

    if (!append) {
      const cached = this.viewCache.get(key);
      if (cached) {
        this.viewPrefs = cached.prefs;
        this.items = cached.items;
        this.hasMoreItems = cached.hasMore;
        if (!forceRefresh && cached.version === this.dataVersion) {
          this.setViewCache(key, cached);
          this.prevLoadedKey = key;
          this.loadingItems = false;
          if (
            viewChanged &&
            !this.detailDismissed &&
            !(typeof window !== "undefined" && window.location.hash.startsWith("#popout/item/")) &&
            cached.items.length > 0 &&
            (!this.selectedUid || !cached.items.some((x) => x.uid === this.selectedUid))
          ) {
            void this.selectItem(cached.items[0].uid);
          } else if (cached.items.length === 0) {
            this.selectedUid = null;
            this.selectedDetail = null;
          }
          return;
        }
      }
    }

    this.loadingItems = append || !this.viewCache.has(key);
    try {
      const limit = 200;
      const offset = append ? this.items.length : 0;

      if (append) {
        const includeCompleted =
          this.viewPrefs.show_completed && view.kind !== "completed" && view.kind !== "trash";
        const batch = await api.querySmartView(view, limit, offset, {
          includeCompleted,
          sortBy: mapSortBy(this.viewPrefs.sort_by),
          sortDir: this.viewPrefs.sort_dir,
        });
        if (seq !== this.loadSeq) return;
        this.hasMoreItems = batch.length === limit;
        const merged = [...this.items, ...batch];
        this.items = merged;
        this.setViewCache(key, {
          items: merged,
          prefs: this.viewPrefs,
          hasMore: this.hasMoreItems,
          version: this.dataVersion,
        });
        return;
      }

      const rawPrefs = await api.getViewPrefs(key);
      if (seq !== this.loadSeq) return;
      const prefs = this.normalizeTagGroupPrefs(view, rawPrefs);
      const includeCompleted =
        prefs.show_completed && view.kind !== "completed" && view.kind !== "trash";
      const batch = await api.querySmartView(view, limit, 0, {
        includeCompleted,
        sortBy: mapSortBy(prefs.sort_by),
        sortDir: prefs.sort_dir,
      });
      if (seq !== this.loadSeq) return;

      const hasMore = batch.length === limit;
      this.prevLoadedKey = key;
      this.viewPrefs = prefs;
      this.items = batch;
      this.hasMoreItems = hasMore;
      this.setViewCache(key, {
        items: batch,
        prefs,
        hasMore,
        version: this.dataVersion,
      });

      if (
        viewChanged &&
        !this.detailDismissed &&
        !(typeof window !== "undefined" && window.location.hash.startsWith("#popout/item/")) &&
        batch.length > 0 &&
        (!this.selectedUid || !batch.some((x) => x.uid === this.selectedUid))
      ) {
        void this.selectItem(batch[0].uid);
      } else if (batch.length === 0) {
        this.selectedUid = null;
        this.selectedDetail = null;
      }
      if (viewChanged && !this.navRestoring && !(typeof window !== "undefined" && window.location.hash.startsWith("#popout/"))) {
        this.pushNavSnapshot({ view, uid: this.selectedUid, mobileDetailOpen: false, label: this.viewTitle(view) });
      }
    } catch (err) {
      if (seq === this.loadSeq) {
        this.loadError = err instanceof Error ? err.message : String(err);
      }
    } finally {
      if (seq === this.loadSeq) {
        this.loadingItems = false;
      }
    }
  }

  async saveViewPrefs(patch: Partial<ViewPrefsDto>) {
    const next = { ...this.viewPrefs, ...patch };
    this.viewPrefs = next;
    const key = smartViewKey(this.currentView);
    const cached = this.viewCache.get(key);
    if (cached) {
      this.setViewCache(key, { ...cached, prefs: next });
    }
    await api.setViewPrefs(key, next);
    if ("show_completed" in patch && this.appPrefs.show_completed_global !== Boolean(next.show_completed)) {
      await this.saveAppPrefs({ show_completed_global: Boolean(next.show_completed) });
    }
    if ("show_completed" in patch || "sort_by" in patch || "sort_dir" in patch) {
      await this.loadView(this.currentView, false, true);
    }
  }

  saveSearchSession(patch: Partial<SearchSessionState>) {
    this.searchSession = { ...this.searchSession, ...patch };
  }

  returnToSearch() {
    this.mobileDetailOpen = false;
    this.commandPaletteOpen = true;
  }

  clearSearchSession() {
    this.searchSession = emptySearchSession();
  }

  recordFailedDetachedSave(entry: FailedDetachedSave) {
    this.failedDetachedSaves = [
      entry,
      ...this.failedDetachedSaves.filter((e) => e.uid !== entry.uid),
    ].slice(0, 8);
  }

  removeFailedDetachedSave(uid: string) {
    this.failedDetachedSaves = this.failedDetachedSaves.filter((e) => e.uid !== uid);
  }

  async retryFailedDetachedSave(uid: string): Promise<boolean> {
    const entry = this.failedDetachedSaves.find((e) => e.uid === uid);
    if (!entry) return false;
    const en = this.appPrefs.language === "en";
    try {
      this.markLocalMutation();
      const updated = await api.upsertItem(entry.payload);
      this.removeFailedDetachedSave(uid);
      this.invalidateCache();
      if (this.selectedUid === uid && updated?.uid === uid) {
        this.selectedDetail = updated;
      }
      await Promise.all([
        this.refreshSidebar(),
        this.loadView(this.currentView, false, true),
      ]);
      this.scheduleAutoSync();
      this.showToast(en ? `Saved "${entry.title}"` : `Сохранено «${entry.title}»`);
      return true;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.recordFailedDetachedSave({ ...entry, error: msg });
      this.showToast(en ? `Retry failed: ${msg}` : `Повтор не удался: ${msg}`);
      return false;
    }
  }

  async reopenFailedDetachedSave(uid: string) {
    const entry = this.failedDetachedSaves.find((e) => e.uid === uid);
    if (!entry) return;
    this.restoreDraftRequest = entry;
    if (document.documentElement.classList.contains("is-mobile-ui")) {
      await this.openDetailOverlay(uid);
    } else {
      await this.selectItem(uid);
    }
  }

  closeDetail() {
    this.detailDismissed = true;
    this.mobileDetailOpen = false;
    this.selectedUid = null;
    this.selectedDetail = null;
  }

  async openDetailOverlay(uid: string) {
    this.detailDismissed = false;
    this.selectedUid = uid;
    this.mobileDetailOpen = true;
    const detail = await api.getItemDetail(uid);
    if (this.selectedUid === uid && !this.detailDismissed) {
      this.selectedDetail = detail;
      if (detail && !this.navRestoring) {
        this.pushNavSnapshot({ view: this.currentView, uid, mobileDetailOpen: true, label: detail.title });
      }
    }
  }

  closeDetailOverlay() {
    this.mobileDetailOpen = false;
  }

  openMobileQuickAdd(prefill = "") {
    this.mobileQuickAddPrefill = prefill;
    this.mobileQuickAddOpen = true;
  }

  closeMobileQuickAdd() {
    this.mobileQuickAddOpen = false;
    this.mobileQuickAddPrefill = "";
  }

  async selectItem(uid: string) {
    this.detailDismissed = false;
    this.aiSideBySideList = false;
    this.selectedUid = uid;
    const detail = await api.getItemDetail(uid);
    if (this.selectedUid === uid && !this.detailDismissed) {
      this.selectedDetail = detail;
      if (detail && !this.navRestoring && !(typeof window !== "undefined" && window.location.hash.startsWith("#popout/"))) {
        this.pushNavSnapshot({ view: this.currentView, uid, mobileDetailOpen: this.mobileDetailOpen, label: detail.title });
      }
    }
  }

  async notifyMutated(
    opts: {
      sync?: boolean;
      invalidate?: boolean;
      sidebar?: boolean;
      view?: boolean;
      habits?: boolean;
      focus?: boolean;
      native?: boolean;
    } = {},
  ): Promise<void> {
    const {
      sync = true,
      invalidate = true,
      sidebar = false,
      view = false,
      habits = false,
      focus = false,
      native = false,
    } = opts;
    this.markLocalMutation();
    if (invalidate) {
      this.invalidateCache();
    }
    const jobs: Promise<unknown>[] = [];
    if (sidebar) jobs.push(this.refreshSidebar());
    if (view) jobs.push(this.loadView(this.currentView, false, true));
    if (habits) jobs.push(this.refreshHabits());
    if (focus) jobs.push(this.refreshFocus());
    if (jobs.length > 0) {
      await Promise.all(jobs);
    }
    if (native) {
      try {
        (window as unknown as { TickLiteAndroid?: { refreshNativeState?: () => void } }).TickLiteAndroid?.refreshNativeState?.();
      } catch {
        // ignore outside Android WebView
      }
    }
    if (sync) {
      this.scheduleAutoSync();
    }
  }

  async refreshAfterMutation(keepSelectedUid?: string | null, triggerSync = true, skipMarkLocal = false) {
    if (!skipMarkLocal) {
      this.markLocalMutation();
    }
    this.invalidateCache();
    const target = keepSelectedUid ?? this.selectedUid;
    const currentSel = this.selectedUid;
    const isItemPopout = typeof window !== "undefined" && window.location.hash.startsWith("#popout/item/");
    const jobs: Promise<unknown>[] = [
      this.refreshSidebar(),
      isItemPopout ? Promise.resolve() : this.loadView(this.currentView, false, true),
      target
        ? api.getItemDetail(target).then((det) => {
            if (this.selectedUid === target) this.selectedDetail = det;
          })
        : Promise.resolve(),
      currentSel && target !== currentSel
        ? api.getItemDetail(currentSel).then((det) => {
            if (this.selectedUid === currentSel) this.selectedDetail = det;
          })
        : Promise.resolve(),
    ];
    if (keepSelectedUid === "ai_apply" || keepSelectedUid === "ai_rollback") {
      jobs.push(this.refreshHabits(), this.refreshFocus(), this.refreshFilters());
    }
    await Promise.all(jobs);
    if (triggerSync && !this.demoModeActive) {
      this.scheduleAutoSync();
    }
  }

  deriveQuickAddContext(v: SmartView = this.currentView): {
    label: string | null;
    listUid?: string;
    kind?: "task" | "note";
    fallbackDueAt?: string;
    fallbackAllDay?: boolean;
    priority?: string;
    tags: string[];
  } {
    const startOfOffsetDayIso = (offsetDays: number) => {
      const d = new Date();
      d.setDate(d.getDate() + offsetDays);
      d.setHours(0, 0, 0, 0);
      return d.toISOString();
    };
    const en = this.appPrefs.language === "en";
    const tags: string[] = [];
    if (v.kind === "today") {
      return { label: en ? "Today" : "Сегодня", fallbackDueAt: startOfOffsetDayIso(0), fallbackAllDay: true, tags };
    }
    if (v.kind === "tomorrow") {
      return { label: en ? "Tomorrow" : "Завтра", fallbackDueAt: startOfOffsetDayIso(1), fallbackAllDay: true, tags };
    }
    if (v.kind === "next7_days") {
      return { label: en ? "Today (7d)" : "Сегодня (7д)", fallbackDueAt: startOfOffsetDayIso(0), fallbackAllDay: true, tags };
    }
    if (v.kind === "notes") {
      return { label: en ? "Note" : "Заметка", kind: "note", tags };
    }
    if (v.kind === "list") {
      const lst = this.sidebar?.lists.find((l) => l.uid === v.uid);
      return {
        label: lst?.name ?? (en ? "List" : "Список"),
        listUid: v.uid,
        kind: lst?.kind === "note" ? "note" : undefined,
        tags,
      };
    }
    if (v.kind === "tag") {
      const tg = this.sidebar?.tags.find((t) => t.uid === v.uid);
      const lbl = tg?.label ?? v.uid;
      return { label: `#${lbl}`, tags: [lbl] };
    }
    if (v.kind === "filter") {
      const flt = this.customFilters.find((f) => f.id === v.id);
      if (flt) {
        const res: {
          label: string | null;
          listUid?: string;
          kind?: "task" | "note";
          fallbackDueAt?: string;
          fallbackAllDay?: boolean;
          priority?: string;
          tags: string[];
        } = { label: flt.name, tags: [] };
        if (flt.list_uids.length === 1) res.listUid = flt.list_uids[0];
        if (flt.tags.length === 1) res.tags = [flt.tags[0]];
        if (flt.priorities.length === 1) res.priority = flt.priorities[0];
        if (flt.kind === "note") res.kind = "note";
        if (flt.date_scope === "today") {
          res.fallbackDueAt = startOfOffsetDayIso(0);
          res.fallbackAllDay = true;
        }
        return res;
      }
    }
    return { label: null, tags };
  }

  startSubtaskQuickAdd(uid: string, title: string) {
    this.quickAddParent = { uid, title };
    if (platform.caps.is_mobile) {
      this.openMobileQuickAdd();
    } else if (typeof document !== "undefined") {
      this.activeTab = "tasks";
      setTimeout(() => {
        const inp = document.getElementById("quick-add-input") as HTMLInputElement | null;
        inp?.focus();
        inp?.scrollIntoView?.({ block: "nearest" });
      }, 20);
    }
  }

  clearSubtaskQuickAdd() {
    this.quickAddParent = null;
  }

  async quickAdd(text: string, opts: QuickAddOptions = {}) {
    const trimmed = text.trim();
    if (!trimmed) return;
    this.markLocalMutation();
    const ctx = opts.ignoreViewContext ? { label: null, tags: [] as string[] } : this.deriveQuickAddContext();
    const listUid = opts.listUid ?? ctx.listUid;
    const kind = opts.kind ?? ctx.kind;
    const priority = opts.priority ?? ctx.priority;
    const fallbackDueAt = opts.dueAt === undefined ? ctx.fallbackDueAt : undefined;
    const fallbackAllDay = opts.dueAt === undefined ? ctx.fallbackAllDay : undefined;
    const tags = opts.tags ? [...opts.tags] : [];
    for (const ctg of ctx.tags) {
      if (!tags.some((x) => x.toLowerCase() === ctg.toLowerCase())) {
        tags.push(ctg);
      }
    }
    const created = opts.existingCreatedUid
      ? ({ uid: opts.existingCreatedUid } as ItemDetailDto)
      : await api.quickAdd(trimmed, {
          ...opts,
          listUid,
          sectionUid: opts.sectionUid,
          kind,
          priority,
          fallbackDueAt: opts.fallbackDueAt !== undefined ? opts.fallbackDueAt : fallbackDueAt,
          fallbackAllDay: opts.fallbackAllDay !== undefined ? opts.fallbackAllDay : fallbackAllDay,
          tags: tags.length > 0 ? tags : undefined,
        });
    try {
      if (opts.parentUid) {
        await api.linkParentItem(created.uid, opts.parentUid);
        this.lastCreatedSubtaskParentUid = opts.parentUid;
        await this.refreshAfterMutation(opts.parentUid);
      } else {
        await this.refreshAfterMutation(created.uid);
      }
      if (this.loadError) {
        throw new Error(this.loadError);
      }
    } catch (refreshErr) {
      const wrapped = new Error(refreshErr instanceof Error ? refreshErr.message : String(refreshErr)) as Error & { createdUid?: string };
      wrapped.createdUid = created.uid;
      throw wrapped;
    }
    return created;
  }

  async toggleComplete(uid: string) {
    this.markLocalMutation();
    const [updated, cascaded] = await api.toggleCompleteWithCascade(uid);
    if (updated?.status === "completed") {
      this.playDoneSound();
      triggerHaptic("complete");
      const now = Date.now();
      if (this.undoQueue.length === 0) {
        this.resetUndoPause();
      }
      this.undoNowMs = now;
      const undoUids = [uid, ...cascaded];
      const title =
        this.items.find((i) => i.uid === uid)?.title ??
        updated.title ??
        (this.appPrefs.language === "en" ? "Task" : "Задача");
      this.undoQueue = [
        {
          id: `undo_${uid}_${now}`,
          title,
          uids: undoUids,
          createdAt: now,
          expiresAt: now + AppStore.UNDO_TTL_MS,
        },
        ...this.undoQueue.filter((e) => !e.uids.includes(uid)),
      ].slice(0, 6);
      this.ensureUndoTicker();
    } else {
      triggerHaptic("tap");
    }
    await this.refreshAfterMutation(uid);
  }

  async moveToTrash(uid: string) {
    this.markLocalMutation();
    this.dataVersion += 1;
    await api.moveToTrash(uid);
    if (this.selectedUid === uid) {
      this.selectedUid = null;
      this.selectedDetail = null;
    }
    const remainSel = this.selectedUid;
    await Promise.all([
      this.refreshSidebar(),
      this.loadView(this.currentView, false, true),
      remainSel
        ? api.getItemDetail(remainSel).then((det) => {
            if (this.selectedUid === remainSel) this.selectedDetail = det;
          })
        : Promise.resolve(),
    ]);
    this.scheduleAutoSync();
  }

  async refreshFocus() {
    const [snap, log] = await Promise.all([api.getFocusSnapshot(), api.listFocusLog(120)]);
    this.focus = snap;
    this.focusLog = log;
  }

  async refreshHabits() {
    this.habits = await api.listHabits();
  }
}

export const store = new AppStore();

export function reloadWorkspace(): Promise<void> {
  return store.reloadWorkspace();
}
