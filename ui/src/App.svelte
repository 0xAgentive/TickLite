<script lang="ts">
  import { onMount, type Component } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { api, isTauriRuntime, type FocusSnapshot } from "./lib/api";
  import { initDiagHandlers, reportUiMounted } from "./lib/diag";
  import { isEn, t } from "./lib/i18n.svelte";
  import { playPomoSound } from "./lib/sound";
  import { store } from "./lib/store.svelte";
  import Sidebar from "./lib/components/Sidebar.svelte";
  import TaskList from "./lib/components/TaskList.svelte";
  import DetailPane from "./lib/components/DetailPane.svelte";
  import TaskContextMenu from "./lib/components/TaskContextMenu.svelte";
  import ResizeHandle from "./lib/components/ResizeHandle.svelte";
  import ReminderPopup from "./lib/components/ReminderPopup.svelte";
  import WindowControls from "./lib/components/WindowControls.svelte";
  import JediHelpPopover from "./lib/components/JediHelpPopover.svelte";
  import Icon from "./lib/components/Icon.svelte";
  import { platform } from "./lib/platform.svelte";
  import { pinkNoise } from "./lib/pinkNoise.svelte";

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  type AnyComp = Component<any>;
  let lazyComps = $state.raw<Record<string, AnyComp>>({});
  const lazyLoading = new Set<string>();
  function loadLazy(key: string, loader: () => Promise<{ default: AnyComp }>) {
    if (lazyComps[key] || lazyLoading.has(key)) return;
    lazyLoading.add(key);
    loader()
      .then((m) => {
        lazyComps = { ...lazyComps, [key]: m.default };
      })
      .finally(() => {
        lazyLoading.delete(key);
      });
  }

  let hashRoute = $state(typeof window !== "undefined" ? window.location.hash : "");
  let isPopout = $derived(
    hashRoute.startsWith("#popout/item/") ||
      hashRoute.startsWith("#popout/view/") ||
      hashRoute.startsWith("#popout/window-group-editor/") ||
      hashRoute === "#popout/calendar" ||
      hashRoute === "#popout/pomodoro" ||
      hashRoute === "#popout/habits",
  );
  let isPomoMini = $derived(hashRoute === "#popout/pomo-mini");
  let isWindowDock = $derived(hashRoute === "#popout/window-dock");
  let isToastOverlay = $derived(hashRoute === "#popout/toast-overlay");
  let isSecondaryRoute = $derived(isPopout || isPomoMini || isWindowDock || isToastOverlay);
  let visitedTabs = $state<Record<"calendar" | "pomodoro" | "habits" | "statistics", boolean>>({
    calendar: false,
    pomodoro: false,
    habits: false,
    statistics: false,
  });

  $effect(() => {
    if (isWindowDock) loadLazy("WindowDock", () => import("./lib/components/WindowDock.svelte"));
    else if (isToastOverlay) loadLazy("ToastOverlayWindow", () => import("./lib/components/ToastOverlayWindow.svelte"));
    else if (isPomoMini) loadLazy("PomoMiniWindow", () => import("./lib/components/PomoMiniWindow.svelte"));
    else if (isPopout) loadLazy("PopoutWindow", () => import("./lib/components/PopoutWindow.svelte"));
  });

  $effect(() => {
    if (store.activeTab === "calendar") visitedTabs.calendar = true;
    else if (store.activeTab === "pomodoro") visitedTabs.pomodoro = true;
    else if (store.activeTab === "habits") visitedTabs.habits = true;
    else if (store.activeTab === "statistics") visitedTabs.statistics = true;
  });

  $effect(() => {
    if (visitedTabs.calendar) loadLazy("CalendarView", () => import("./lib/components/CalendarView.svelte"));
    if (visitedTabs.pomodoro) loadLazy("PomodoroView", () => import("./lib/components/PomodoroView.svelte"));
    if (visitedTabs.habits) loadLazy("HabitsView", () => import("./lib/components/HabitsView.svelte"));
    if (visitedTabs.statistics) loadLazy("StatisticsView", () => import("./lib/components/StatisticsView.svelte"));
    if (store.aiPanelOpen) loadLazy("AiAgentPanel", () => import("./lib/components/AiAgentPanel.svelte"));
    if (store.commandPaletteOpen) loadLazy("CommandPalette", () => import("./lib/components/CommandPalette.svelte"));
    if (store.settingsModalOpen) loadLazy("SettingsSyncModal", () => import("./lib/components/SettingsSyncModal.svelte"));
    if (store.focusSettingsOpen) loadLazy("FocusSettingsModal", () => import("./lib/components/FocusSettingsModal.svelte"));
    if (store.onboardingOpen) loadLazy("OnboardingWizard", () => import("./lib/components/OnboardingWizard.svelte"));
    if (store.jediCrowbarOpen) loadLazy("JediCrowbarModal", () => import("./lib/components/JediCrowbarModal.svelte"));
    if (store.jediInboxDigestOpen) loadLazy("InboxDigestModal", () => import("./lib/components/InboxDigestModal.svelte"));
    if (store.jediOnboardingOpen) loadLazy("JediOnboardingWizard", () => import("./lib/components/JediOnboardingWizard.svelte"));
    if (store.jediRitualOpen) loadLazy("JediRitualModal", () => import("./lib/components/JediRitualModal.svelte"));
    if (store.pdfExportTarget) loadLazy("PdfExportModal", () => import("./lib/components/PdfExportModal.svelte"));
    if (store.noteImportModal?.open) loadLazy("NoteImportModal", () => import("./lib/components/NoteImportModal.svelte"));
  });

  $effect(() => {
    if (!isSecondaryRoute) {
      pinkNoise.syncWithFocus(store.focus);
    }
  });

  function loadStoredWidth(key: string, fallback: number, min: number, max: number): number {
    if (typeof localStorage === "undefined") return fallback;
    const raw = Number(localStorage.getItem(key));
    return Number.isFinite(raw) && raw >= min && raw <= max ? raw : fallback;
  }

  const RAIL_W = 48;
  const LIST_MIN = 340;
  const DETAIL_MIN = 460;
  const AUTO_RAIL_MIN = 860;

  let sidebarWidth = $state(loadStoredWidth("ticklite_sidebar_w", 274, 210, 420));
  let listWidth = $state(loadStoredWidth("ticklite_list_w", 440, LIST_MIN, 760));
  let windowWidth = $state(typeof window !== "undefined" ? window.innerWidth : 1440);
  let coarsePointer = $state(
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(pointer: coarse)").matches
      : false,
  );
  let isMobileUi = $derived(platform.caps.is_mobile || (windowWidth <= 768 && coarsePointer));
  let navIconsOnly = $derived(store.appPrefs.mobile_bottom_nav_labels === false);
  let isAiOverlay = $derived(windowWidth < 1024 || isMobileUi);
  let pomoRunning = $derived(Boolean(store.focus?.running));
  let pomoRemainMin = $derived(store.focus ? Math.max(1, Math.ceil((store.focus.remaining_secs ?? 0) / 60)) : 0);
  let pomoFrac = $derived(
    store.focus && store.focus.target_secs > 0
      ? Math.min(1, Math.max(0, (store.focus.target_secs - store.focus.remaining_secs) / store.focus.target_secs))
      : 0,
  );
  let navCollapsedManual = $state<boolean | null>(null);
  let detailExpanded = $state(false);

  $effect(() => {
    if (typeof document !== "undefined") {
      document.documentElement.classList.toggle("is-mobile-ui", isMobileUi);
      const isAndroid = platform.caps.platform === "android";
      document.documentElement.style.setProperty("--mobile-safe-top", isAndroid ? "0px" : "env(safe-area-inset-top, 0px)");
      document.documentElement.style.setProperty("--mobile-safe-bottom", isAndroid ? "0px" : "env(safe-area-inset-bottom, 0px)");
    }
  });

  let effectiveSidebarWidth = $derived(windowWidth < 1200 ? Math.min(sidebarWidth, 230) : sidebarWidth);
  let layoutTier = $derived.by<"wide" | "auto-rail" | "drawer">(() => {
    if (isMobileUi || windowWidth < AUTO_RAIL_MIN) return "drawer";
    if (windowWidth < effectiveSidebarWidth + LIST_MIN + DETAIL_MIN + 12) return "auto-rail";
    return "wide";
  });
  let isCompactLayout = $derived(layoutTier === "drawer");
  let navCollapsed = $derived(
    navCollapsedManual !== null ? navCollapsedManual : layoutTier !== "wide",
  );
  let sidebarOccupiedW = $derived(navCollapsed ? RAIL_W : effectiveSidebarWidth);
  let aiAnchoredToList = $derived(
    store.activeTab === "tasks" && !["task", "note"].includes(store.aiContextScope.scope),
  );
  let aiCollapseDetailForList = $derived(
    store.aiPanelOpen &&
      !isCompactLayout &&
      !isMobileUi &&
      store.activeTab === "tasks" &&
      store.aiSideBySideList &&
      aiAnchoredToList,
  );
  let aiBesideDetail = $derived(
    store.aiPanelOpen &&
      !aiCollapseDetailForList &&
      !isCompactLayout &&
      !isMobileUi &&
      store.activeTab === "tasks" &&
      !store.detailDismissed &&
      Boolean(store.selectedDetail) &&
      windowWidth >= Math.max(1420, sidebarOccupiedW + LIST_MIN + 360 + 380 + 16),
  );
  let aiReplaceDetail = $derived(
    store.aiPanelOpen && !isAiOverlay && !aiBesideDetail && !isCompactLayout && store.activeTab === "tasks",
  );
  let hasInlineDetail = $derived(
    !isCompactLayout && !aiReplaceDetail && !store.detailDismissed && Boolean(store.selectedDetail),
  );
  let hasRightPane = $derived(hasInlineDetail || aiReplaceDetail);
  let effectiveListWidth = $derived.by(() => {
    if (!hasRightPane) return listWidth;
    const reservedRight = aiBesideDetail ? 360 + 440 : aiReplaceDetail ? 400 : DETAIL_MIN;
    const maxAllowed = Math.min(720, Math.max(LIST_MIN, windowWidth - sidebarOccupiedW - reservedRight - 12));
    return Math.max(LIST_MIN, Math.min(listWidth, maxAllowed));
  });

  function toggleNavCollapsed() {
    navCollapsedManual = !navCollapsed;
  }

  let prevTier: "wide" | "auto-rail" | "drawer" =
    typeof window !== "undefined"
      ? window.innerWidth < AUTO_RAIL_MIN
        ? "drawer"
        : window.innerWidth < 274 + LIST_MIN + DETAIL_MIN + 12
          ? "auto-rail"
          : "wide"
      : "wide";
  $effect(() => {
    const curTier = layoutTier;
    if (curTier !== prevTier) {
      prevTier = curTier;
      navCollapsedManual = null;
      if (curTier === "drawer") {
        store.mobileDetailOpen = false;
        detailExpanded = false;
        store.aiPanelOpen = false;
      }
    }
  });

  let lockPinInput = $state("");
  let lockErr = $state("");

  function updateSidebarWidth(dx: number) {
    sidebarWidth = Math.max(210, Math.min(420, Math.round(sidebarWidth + dx)));
    if (typeof localStorage !== "undefined") localStorage.setItem("ticklite_sidebar_w", String(sidebarWidth));
  }

  function resetSidebarWidth() {
    sidebarWidth = 274;
    if (typeof localStorage !== "undefined") localStorage.setItem("ticklite_sidebar_w", "274");
  }

  function updateListWidth(dx: number) {
    const reservedRight = aiBesideDetail ? 360 + 440 : aiReplaceDetail ? 400 : DETAIL_MIN;
    const maxByWindow = hasRightPane
      ? Math.max(LIST_MIN, windowWidth - sidebarOccupiedW - reservedRight - 12)
      : 720;
    listWidth = Math.max(LIST_MIN, Math.min(Math.min(720, maxByWindow), Math.round(effectiveListWidth + dx)));
    if (typeof localStorage !== "undefined") localStorage.setItem("ticklite_list_w", String(listWidth));
  }

  function resetListWidth() {
    listWidth = 440;
    if (typeof localStorage !== "undefined") localStorage.setItem("ticklite_list_w", "440");
  }

  onMount(() => {
    initDiagHandlers();
    store.applyTheme();
    // BL-145: Block browser reload shortcuts (Ctrl+R, Ctrl+Shift+R, F5, Ctrl+F5, Meta+R, RU Ctrl+К) across ALL windows
    const onBlockReload = (e: KeyboardEvent) => {
      const k = e.key.toLowerCase();
      const isF5 = e.key === "F5" || e.code === "F5";
      const isModR = (e.ctrlKey || e.metaKey) && !e.altKey && (e.code === "KeyR" || k === "r" || k === "к");
      if (isF5 || isModR) {
        e.preventDefault();
        e.stopPropagation();
      }
    };
    window.addEventListener("keydown", onBlockReload, { capture: true });
    // BL-148: Mouse XButton1 / XButton2 Back/Forward navigation on main window
    const onMouseNav = (e: MouseEvent) => {
      if (isSecondaryRoute) return;
      if (e.button === 3 && store.canNavBack) {
        e.preventDefault();
        void store.goNavHistory(-1);
      } else if (e.button === 4 && store.canNavForward) {
        e.preventDefault();
        void store.goNavHistory(1);
      }
    };
    window.addEventListener("mouseup", onMouseNav);
    const onHash = () => (hashRoute = window.location.hash);
    const onWinError = (e: ErrorEvent) => {
      if (e.message) store.showToast(`${t("uiErr")}: ${e.message}`);
    };
    const onRejection = (e: PromiseRejectionEvent) => {
      const msg = e.reason instanceof Error ? e.reason.message : String(e.reason ?? t("uiErr"));
      if (msg) store.showToast(`${t("uiErr")}: ${msg}`);
    };
    const mq = typeof window.matchMedia === "function" ? window.matchMedia("(pointer: coarse)") : null;
    const onMqChange = (ev: MediaQueryListEvent) => (coarsePointer = ev.matches);
    mq?.addEventListener?.("change", onMqChange);
    window.addEventListener("hashchange", onHash);
    window.addEventListener("error", onWinError);
    window.addEventListener("unhandledrejection", onRejection);

    // Hide mobile bottom nav while soft keyboard (IME) is open
    let vvBaseW = window.innerWidth;
    let vvBaseH = window.visualViewport?.height ?? window.innerHeight;
    let imeFocusTimer: ReturnType<typeof setTimeout> | undefined;
    const syncImeState = () => {
      if (typeof document === "undefined") return;
      const vv = window.visualViewport;
      const curW = window.innerWidth;
      const curH = vv?.height ?? window.innerHeight;
      if (Math.abs(curW - vvBaseW) > 80 || curH > vvBaseH) {
        vvBaseW = curW;
        vvBaseH = curH;
      }
      const el = document.activeElement as HTMLElement | null;
      const isEditable = Boolean(
        el &&
          (el.tagName === "INPUT" ||
            el.tagName === "TEXTAREA" ||
            el.isContentEditable ||
            el.closest(".cm-editor")),
      );
      const imeOpen =
        document.documentElement.classList.contains("is-mobile-ui") &&
        vvBaseH - curH > 140 &&
        isEditable;
      document.documentElement.classList.toggle("ime-open", imeOpen);
    };
    const onVvFocus = () => {
      clearTimeout(imeFocusTimer);
      imeFocusTimer = setTimeout(syncImeState, 120);
    };
    window.visualViewport?.addEventListener("resize", syncImeState);
    document.addEventListener("focusin", onVvFocus);
    document.addEventListener("focusout", onVvFocus);

    // Android hardware back, Share-to-Task, Home Widget, Shortcuts, QS Tile, and deep-link pairing bridges
    const w = window as unknown as {
      __tickliteHandleAndroidBack?: () => boolean;
      __tickliteReceiveShare?: (payload: { title?: string; text?: string }) => void;
      __tickliteReceivePair?: (uri: string) => void;
      __tickliteOpenTab?: (tab: "tasks" | "calendar" | "pomodoro" | "habits" | "statistics") => void;
      __tickliteOpenView?: (viewKind: string) => void;
      __tickliteOpenQuickAdd?: () => void;
      __tickliteOpenItem?: (uid: string) => void;
      __tickliteStartFocusItem?: (uid: string) => void;
      __tickliteOpenSearch?: () => void;
      __tickliteToggleFocus?: () => void;
      __tickliteOnResume?: () => void;
      __tickliteOnPause?: () => void;
      __tickliteOnQuickBallDismissed?: () => void;
      __ticklitePendingShare?: { title?: string; text?: string };
      __ticklitePendingPair?: string;
      __ticklitePendingTab?: "tasks" | "calendar" | "pomodoro" | "habits" | "statistics";
      __ticklitePendingView?: string;
      __ticklitePendingQuickAdd?: boolean;
      __ticklitePendingItemUid?: string;
      __ticklitePendingFocusItemUid?: string;
      __ticklitePendingSearch?: boolean;
      __ticklitePendingToggleFocus?: boolean;
    };
    w.__tickliteHandleAndroidBack = () => {
      if (store.appLocked) {
        return true;
      }
      if (store.runTopBackHandler?.()) {
        return true;
      }
      if (store.onboardingOpen) {
        store.onboardingOpen = false;
        return true;
      }
      if (store.contextMenu) {
        store.contextMenu = null;
        return true;
      }
      if (store.commandPaletteOpen) {
        store.commandPaletteOpen = false;
        return true;
      }
      if (store.focusSettingsOpen) {
        store.focusSettingsOpen = false;
        return true;
      }
      if (store.jediCrowbarOpen) {
        store.jediCrowbarOpen = false;
        return true;
      }
      if (store.jediInboxDigestOpen) {
        store.jediInboxDigestOpen = false;
        return true;
      }
      if (store.jediRitualOpen) {
        store.jediRitualOpen = false;
        return true;
      }
      if (store.jediOnboardingOpen) {
        store.jediOnboardingOpen = false;
        return true;
      }
      if (store.settingsModalOpen) {
        store.settingsModalOpen = false;
        return true;
      }
      if (store.aiPanelOpen) {
        store.aiPanelOpen = false;
        return true;
      }
      if (store.mobileQuickAddOpen) {
        store.closeMobileQuickAdd();
        return true;
      }
      if (store.mobileDetailOpen) {
        const prev = store.navIndex > 0 ? store.navHistory[store.navIndex - 1] : null;
        if (prev && (prev.uid !== store.selectedUid || JSON.stringify(prev.view) !== JSON.stringify(store.currentView))) {
          void store.goNavHistory(-1);
        } else {
          store.closeDetailOverlay();
        }
        return true;
      }
      if (store.mobileDrawerOpen) {
        store.mobileDrawerOpen = false;
        return true;
      }
      if (store.activeTab !== "tasks") {
        store.activeTab = "tasks";
        return true;
      }
      if (store.canNavBack) {
        void store.goNavHistory(-1);
        return true;
      }
      return false;
    };
    w.__tickliteReceiveShare = (payload) => {
      const parts = [payload?.title?.trim(), payload?.text?.trim()].filter(Boolean);
      const combined = parts.join(" — ").trim();
      if (!combined) return;
      store.activeTab = "tasks";
      store.mobileDetailOpen = false;
      store.mobileDrawerOpen = false;
      store.openMobileQuickAdd(combined);
    };
    w.__tickliteReceivePair = (uri) => {
      if (!uri || !uri.trim()) return;
      void store.applyPairingUri(uri);
    };
    w.__tickliteOpenTab = (tab) => {
      if (!tab) return;
      store.activeTab = tab;
      store.mobileDetailOpen = false;
      store.mobileDrawerOpen = false;
      if (tab === "pomodoro") void store.refreshFocus();
      if (tab === "habits") void store.refreshHabits();
    };
    w.__tickliteOpenView = (viewKind: string) => {
      const allowed = new Set(["today", "tomorrow", "next7_days", "inbox", "all_open", "notes", "completed", "cancelled", "trash"]);
      const k = allowed.has(viewKind) ? viewKind : "today";
      store.activeTab = "tasks";
      store.mobileDetailOpen = false;
      store.mobileDrawerOpen = false;
      void store.loadView({ kind: k as "today" | "tomorrow" | "next7_days" | "inbox" | "all_open" | "notes" | "completed" | "cancelled" | "trash" });
    };
    w.__tickliteStartFocusItem = (uid: string) => {
      const clean = uid?.trim();
      if (!clean) return;
      store.activeTab = "pomodoro";
      store.mobileDetailOpen = false;
      store.mobileDrawerOpen = false;
      void api.getItemDetail(clean).then(async (det) => {
        store.focus = await api.focusAction("start_focus", clean, det?.title ?? undefined);
        await store.refreshFocus();
      });
    };
    w.__tickliteOpenQuickAdd = () => {
      store.activeTab = "tasks";
      store.mobileDetailOpen = false;
      store.mobileDrawerOpen = false;
      store.openMobileQuickAdd("");
    };
    w.__tickliteOpenItem = (uid: string) => {
      if (!uid || !uid.trim()) return;
      store.activeTab = "tasks";
      store.mobileDrawerOpen = false;
      void store.selectItem(uid.trim());
      if (isCompactLayout) {
        store.mobileDetailOpen = true;
      }
    };
    w.__tickliteOpenSearch = () => {
      store.mobileDrawerOpen = false;
      store.mobileDetailOpen = false;
      store.commandPaletteOpen = true;
    };
    w.__tickliteToggleFocus = () => {
      void api.focusAction("toggle_pause").then((f) => {
        store.focus = f;
        try {
          (window as unknown as { TickLiteAndroid?: { refreshNativeState?: () => void } }).TickLiteAndroid?.refreshNativeState?.();
        } catch {
          // ignore
        }
      });
    };
    w.__tickliteOnPause = () => {
      document.documentElement.classList.add("is-paused");
    };
    w.__tickliteOnResume = () => {
      document.documentElement.classList.remove("is-paused");
      void (async () => {
        try {
          const drained = await api.drainNativePendingActions();
          if (drained > 0) {
            store.invalidateCache();
            const sel = store.selectedUid;
            await Promise.all([
              store.refreshSidebar(),
              store.loadView(store.currentView, false, true),
              sel
                ? api.getItemDetail(sel).then((det) => {
                    if (store.selectedUid === sel) store.selectedDetail = det;
                  })
                : Promise.resolve(),
            ]);
          }
        } catch (err) {
          console.warn("[resume] drainNativePendingActions failed:", err);
        }
        if (store.appPrefs.auto_sync && store.appPrefs.sync_interval_mode !== "manual_only") {
          await store.runSyncNow(false);
        }
        await store.refreshSyncStatus();
      })();
    };
    w.__tickliteOnQuickBallDismissed = () => {
      if (store.appPrefs.mobile_quick_ball) {
        void store.saveAppPrefs({ mobile_quick_ball: false });
      }
      store.showToast(isEn() ? "Quick Ball hidden" : "Быстрый мяч скрыт");
    };
    const dispatchPendingIntentObj = (act: {
      action?: string;
      type?: string;
      title?: string;
      text?: string;
      uri?: string;
      uid?: string;
      tab?: "tasks" | "calendar" | "pomodoro" | "habits" | "statistics";
      view?: string;
    }) => {
      const kind = act.action || act.type;
      if (kind === "share") w.__tickliteReceiveShare?.({ title: act.title, text: act.text });
      else if (kind === "pair" && act.uri) w.__tickliteReceivePair?.(act.uri);
      else if (kind === "open_item" && act.uid) w.__tickliteOpenItem?.(act.uid);
      else if (kind === "open_tab" && act.tab) w.__tickliteOpenTab?.(act.tab);
      else if (kind === "open_view" && act.view) w.__tickliteOpenView?.(act.view);
      else if ((kind === "start_focus" || kind === "start_focus_item") && act.uid) w.__tickliteStartFocusItem?.(act.uid);
      else if (kind === "quick_add") w.__tickliteOpenQuickAdd?.();
      else if (kind === "toggle_focus") w.__tickliteToggleFocus?.();
      else if (kind === "search") w.__tickliteOpenSearch?.();
    };
    (w as unknown as { __tickliteHandlePendingIntent?: (p: Record<string, unknown>) => string }).__tickliteHandlePendingIntent = (p) => {
      try {
        dispatchPendingIntentObj(p as Parameters<typeof dispatchPendingIntentObj>[0]);
        return "ok";
      } catch {
        return "";
      }
    };
    const consumePendingIntentNow = () => {
      try {
        const br = (
          window as unknown as {
            TickLiteAndroid?: { consumePendingIntent?: () => string | null };
          }
        ).TickLiteAndroid;
        const raw = br?.consumePendingIntent?.();
        if (!raw || typeof raw !== "string") return;
        dispatchPendingIntentObj(JSON.parse(raw));
      } catch {
        // ignore malformed pending intent
      }
    };
    if (w.__ticklitePendingShare) {
      const pending = w.__ticklitePendingShare;
      delete w.__ticklitePendingShare;
      setTimeout(() => w.__tickliteReceiveShare?.(pending), 350);
    }
    if (w.__ticklitePendingPair) {
      const pendingUri = w.__ticklitePendingPair;
      delete w.__ticklitePendingPair;
      setTimeout(() => w.__tickliteReceivePair?.(pendingUri), 450);
    }
    if (w.__ticklitePendingTab) {
      const pendingTab = w.__ticklitePendingTab;
      delete w.__ticklitePendingTab;
      setTimeout(() => w.__tickliteOpenTab?.(pendingTab), 250);
    }
    if (w.__ticklitePendingView) {
      const pendingView = w.__ticklitePendingView;
      delete w.__ticklitePendingView;
      setTimeout(() => w.__tickliteOpenView?.(pendingView), 280);
    }
    if (w.__ticklitePendingFocusItemUid) {
      const pendingFocusUid = w.__ticklitePendingFocusItemUid;
      delete w.__ticklitePendingFocusItemUid;
      setTimeout(() => w.__tickliteStartFocusItem?.(pendingFocusUid), 350);
    }
    if (w.__ticklitePendingQuickAdd) {
      delete w.__ticklitePendingQuickAdd;
      setTimeout(() => w.__tickliteOpenQuickAdd?.(), 300);
    }
    if (w.__ticklitePendingItemUid) {
      const pendingUid = w.__ticklitePendingItemUid;
      delete w.__ticklitePendingItemUid;
      setTimeout(() => w.__tickliteOpenItem?.(pendingUid), 350);
    }
    if (w.__ticklitePendingSearch) {
      delete w.__ticklitePendingSearch;
      setTimeout(() => w.__tickliteOpenSearch?.(), 280);
    }
    if (w.__ticklitePendingToggleFocus) {
      delete w.__ticklitePendingToggleFocus;
      setTimeout(() => w.__tickliteToggleFocus?.(), 350);
    }

    let unlistenPomo: (() => void) | null = null;
    let unlistenPomoDone: (() => void) | null = null;
    let unlistenItems: (() => void) | null = null;
    let unlistenWg: (() => void) | null = null;
    let unlistenLock: (() => void) | null = null;
    let unlistenOpenPanel: (() => void) | null = null;
    let unlistenAiReady: (() => void) | null = null;
    let unlistenFocusSync: (() => void) | null = null;
    let itemsDebounce: ReturnType<typeof setTimeout> | undefined;
    let pendingPrefs = false;
    let pendingItems = false;
    let pendingRefreshAll = false;

    let unlistenUpdateProg: (() => void) | null = null;
    let unlistenSegSaved: (() => void) | null = null;
    if (!isSecondaryRoute && isTauriRuntime()) {
      listen<{ stage: string; percent: number }>("update:progress", (e) => {
        store.appUpdateProgress = e.payload;
      }).then((fn) => (unlistenUpdateProg = fn));
      listen<{ title?: string | null; duration_secs: number }>("pomo:segment_saved", (e) => {
        const mins = Math.max(1, Math.round((e.payload?.duration_secs ?? 60) / 60));
        const label = e.payload?.title?.trim() || (isEn() ? "task" : "задачу");
        store.showToast(isEn() ? `Saved ${mins}m on "${label}"` : `Сохранено ${mins}м на «${label}»`);
      }).then((fn) => (unlistenSegSaved = fn));
    }

    const onVisibilityChange = () => {
      if (document.visibilityState === "visible") {
        if (store.appPrefs.auto_sync && store.appPrefs.sync_interval_mode !== "manual_only") {
          void store.runSyncNow(false);
        }
      } else if (document.visibilityState === "hidden") {
        if (store.pendingSyncOps > 0 && store.syncConfigured) {
          void store.runSyncNow(false);
        }
      }
    };
    const onPageHide = () => {
      if (store.pendingSyncOps > 0 && store.syncConfigured) {
        void store.runSyncNow(false);
      }
    };

    if (!isSecondaryRoute) {
      store.init().then(() => {
        reportUiMounted({ route: hashRoute || "main", lang: store.appPrefs.language });
        if (platform.caps.is_mobile || platform.caps.platform === "android") {
          consumePendingIntentNow();
        }
      });
      if (isTauriRuntime()) {
        listen<FocusSnapshot>("pomo:tick", (e) => {
          store.focus = e.payload;
        }).then((fn) => {
          unlistenPomo = fn;
        });
        listen<{
          phase_finished: string;
          sounds_on: boolean;
          pomo_sound: string;
          play_sound?: boolean;
          toast_plays?: boolean;
        }>("pomo:completed", (e) => {
          const p = e.payload;
          if (p?.sounds_on && p.play_sound !== false && !p.toast_plays) {
            const mode = store.appPrefs.notifications.mode;
            const toastPlays =
              p.toast_plays === undefined &&
              platform.caps.is_desktop &&
              (mode === "both" || (!document.hasFocus() && mode !== "system" && mode !== "off"));
            if (!toastPlays) {
              playPomoSound(
                p.pomo_sound || "chime",
                store.appPrefs.notifications.volume,
                `pomo_done:${p.phase_finished}`,
              );
            }
          }
          if (p?.phase_finished === "focus" && store.focus?.config?.resume_external_media_on_break) {
            void api.resumeExternalMedia();
          }
        }).then((fn) => {
          unlistenPomoDone = fn;
        });
        listen<string>("items:changed", (e) => {
          const payload = e.payload;
          if (payload === "prefs") {
            pendingPrefs = true;
          } else if (payload === "sync_pull" || payload === "ai_apply" || payload === "mcp") {
            pendingItems = true;
            pendingRefreshAll = true;
          } else {
            pendingItems = true;
          }
          clearTimeout(itemsDebounce);
          itemsDebounce = setTimeout(async () => {
            const doPrefs = pendingPrefs;
            const doItems = pendingItems;
            const doAll = pendingRefreshAll;
            pendingPrefs = false;
            pendingItems = false;
            pendingRefreshAll = false;
            if (payload !== "ai_apply" && payload !== "ai_rollback" && store.isRecentLocalMutation()) return;
            if (doPrefs) {
              await store.refreshAppPrefs();
            }
            if (doAll) {
              await Promise.all([
                store.refreshAfterMutation(undefined, false, true),
                store.refreshHabits(),
                store.refreshFocus(),
              ]);
            } else if (doItems) {
              await store.refreshAfterMutation(undefined, false, true);
            }
          }, 150);
        }).then((fn) => {
          unlistenItems = fn;
        });
        listen("window_groups:changed", () => {
          void store.refreshWindowGroups();
        }).then((fn) => {
          unlistenWg = fn;
        });
        listen("app:lock", () => {
          if (store.hasAppLockPin) {
            store.appLocked = true;
          }
        }).then((fn) => {
          unlistenLock = fn;
        });
        listen<
          | string
          | { panel?: string; section?: string; scope?: string; scopeId?: string | null; label?: string }
        >("main:open_panel", (e) => {
          const p = typeof e.payload === "string" ? { panel: e.payload } : e.payload;
          if (!p?.panel) return;
          if (p.panel === "ai") {
            store.openAiPanel(p.scope ?? "all", p.scopeId ?? null, p.label ?? "");
          } else if (p.panel === "settings") {
            if (p.section) {
              store.settingsSection = p.section as typeof store.settingsSection;
              store.settingsDirectOpen = true;
            }
            store.settingsModalOpen = true;
          } else if (p.panel === "statistics") {
            store.activeTab = "statistics";
          }
        }).then((fn) => {
          unlistenOpenPanel = fn;
        });
        listen<{ kind: string; uid: string }>("nav:open_view", (e) => {
          const p = e.payload;
          if (!p?.kind || !p?.uid) return;
          store.activeTab = "tasks";
          if (p.kind === "list") void store.loadView({ kind: "list", uid: p.uid });
          else if (p.kind === "tag") void store.loadView({ kind: "tag", uid: p.uid });
        }).catch(() => {});
        listen<{ run_id?: string; summary?: string }>("ai:proposal_ready", () => {
          if (!store.aiPanelOpen) {
            store.showToast(
              isEn()
                ? "AI response ready — saved to History"
                : "Ответ AI готов и сохранён в Истории",
            );
          }
        }).then((fn) => {
          unlistenAiReady = fn;
        });
        listen("focus:sync_needed", () => {
          store.scheduleAutoSync();
        }).then((fn) => {
          unlistenFocusSync = fn;
        }).catch(() => {});
      }
      // Quick-Doze-safe sync when mobile/desktop app returns to foreground or goes background
      document.addEventListener("visibilitychange", onVisibilityChange);
      window.addEventListener("pagehide", onPageHide);
    }

    return () => {
      clearTimeout(itemsDebounce);
      clearTimeout(imeFocusTimer);
      unlistenPomo?.();
      unlistenPomoDone?.();
      unlistenItems?.();
      unlistenWg?.();
      unlistenLock?.();
      unlistenOpenPanel?.();
      unlistenAiReady?.();
      unlistenFocusSync?.();
      window.visualViewport?.removeEventListener("resize", syncImeState);
      document.removeEventListener("focusin", onVvFocus);
      document.removeEventListener("focusout", onVvFocus);
      document.documentElement.classList.remove("ime-open");
      document.removeEventListener("visibilitychange", onVisibilityChange);
      window.removeEventListener("pagehide", onPageHide);
      mq?.removeEventListener?.("change", onMqChange);
      delete w.__tickliteHandleAndroidBack;
      delete w.__tickliteReceiveShare;
      delete w.__tickliteReceivePair;
      delete w.__tickliteOpenTab;
      delete w.__tickliteOpenView;
      delete w.__tickliteOpenQuickAdd;
      delete w.__tickliteOpenItem;
      delete w.__tickliteStartFocusItem;
      delete w.__tickliteOpenSearch;
      delete w.__tickliteToggleFocus;
      if (isTauriRuntime()) {
        delete w.__tickliteOnPause;
      }
      unlistenUpdateProg?.();
      unlistenSegSaved?.();
      delete w.__tickliteOnResume;
      delete w.__tickliteOnQuickBallDismissed;
      window.removeEventListener("keydown", onBlockReload, { capture: true });
      window.removeEventListener("mouseup", onMouseNav);
      window.removeEventListener("hashchange", onHash);
      window.removeEventListener("error", onWinError);
      window.removeEventListener("unhandledrejection", onRejection);
    };
  });

  // BL-014: Periodic background sync timer honoring sync_interval_mode (`on_change` 45s pull / `1m` / `5m` / `15m` / `30m`)
  $effect(() => {
    if (isPopout || isPomoMini || isWindowDock || isToastOverlay) return;
    if (!store.appPrefs.auto_sync) return;
    const mode = store.appPrefs.sync_interval_mode;
    if (mode === "on_change") {
      const iv = setInterval(() => {
        if (typeof document !== "undefined" && document.visibilityState === "visible") {
          void store.runSyncNow(false);
        }
      }, 45_000);
      return () => clearInterval(iv);
    }
    const minsMap: Record<string, number> = { "1m": 1, "5m": 5, "15m": 15, "30m": 30 };
    const mins = minsMap[mode];
    if (!mins) return;
    const iv = setInterval(() => {
      if (!platform.caps.is_mobile || (typeof document !== "undefined" && document.visibilityState === "visible")) {
        void store.runSyncNow(false);
      }
    }, mins * 60_000);
    return () => clearInterval(iv);
  });

  function handleKeydown(e: KeyboardEvent) {
    if (e.ctrlKey && e.altKey && e.key.toLowerCase() === "l" && store.hasAppLockPin) {
      e.preventDefault();
      store.appLocked = true;
      return;
    }
    if (isPopout || isPomoMini || isWindowDock || isToastOverlay) return;
    if (e.ctrlKey && e.key.toLowerCase() === "k") {
      e.preventDefault();
      store.commandPaletteOpen = !store.commandPaletteOpen;
    } else if (e.ctrlKey && e.key.toLowerCase() === "f") {
      e.preventDefault();
      store.commandPaletteOpen = true;
    } else if (e.ctrlKey && e.key.toLowerCase() === "n") {
      e.preventDefault();
      document.getElementById("quick-add-input")?.focus();
    } else if (e.ctrlKey && e.key.toLowerCase() === "m" && store.selectedUid) {
      e.preventDefault();
      store.toggleComplete(store.selectedUid);
    } else if (e.ctrlKey && e.key === "[") {
      e.preventDefault();
      api.focusAction("toggle_pause").then((f) => (store.focus = f));
    } else if (e.altKey && !e.ctrlKey && !e.shiftKey && e.key === "ArrowLeft" && store.canNavBack) {
      e.preventDefault();
      void store.goNavHistory(-1);
    } else if (e.altKey && !e.ctrlKey && !e.shiftKey && e.key === "ArrowRight" && store.canNavForward) {
      e.preventDefault();
      void store.goNavHistory(1);
    } else if (e.altKey && e.shiftKey && e.key.toLowerCase() === "t") {
      e.preventDefault();
      store.activeTab = "tasks";
      store.loadView({ kind: "today" });
    } else if (e.altKey && e.shiftKey && e.key.toLowerCase() === "i") {
      e.preventDefault();
      store.activeTab = "tasks";
      store.loadView({ kind: "inbox" });
    }
  }
</script>

<svelte:window bind:innerWidth={windowWidth} onkeydown={handleKeydown} onblur={() => store.setUndoHover(false)} />

{#if isWindowDock}
  {@const WindowDockComp = lazyComps.WindowDock}
  {#if WindowDockComp}<WindowDockComp />{/if}
{:else if isToastOverlay}
  {@const ToastOverlayComp = lazyComps.ToastOverlayWindow}
  {#if ToastOverlayComp}<ToastOverlayComp />{/if}
{:else if isPomoMini}
  {@const PomoMiniComp = lazyComps.PomoMiniWindow}
  {#if PomoMiniComp}<PomoMiniComp />{/if}
{:else if isPopout}
  {@const PopoutComp = lazyComps.PopoutWindow}
  {#if PopoutComp}<PopoutComp route={hashRoute} />{/if}
  <TaskContextMenu />
{:else}
  <main class="shell" class:nav-icons-only={navIconsOnly}>
    <Sidebar
      width={effectiveSidebarWidth}
      {navCollapsed}
      compactOverlay={layoutTier !== "wide" && !navCollapsed}
      onToggleNav={toggleNavCollapsed}
    />
    {#if !navCollapsed && layoutTier === "wide"}
      <ResizeHandle onDelta={updateSidebarWidth} onReset={resetSidebarWidth} label={store.appPrefs.language === "en" ? "Sidebar width" : "Ширина боковой панели"} />
    {/if}

    <div class="tasks-stage" class:hidden={store.activeTab !== "tasks"}>
      {#if !(detailExpanded && hasInlineDetail)}
        <TaskList
          width={isCompactLayout || !hasRightPane ? undefined : effectiveListWidth}
          fluid={isCompactLayout || !hasRightPane}
          compactDrawerMode={isCompactLayout}
          {navCollapsed}
          onExpandNav={toggleNavCollapsed}
          onOpenCompactDetail={() => (store.mobileDetailOpen = true)}
          needsWcTop={isTauriRuntime() && platform.caps.is_desktop && isCompactLayout && !store.mobileDetailOpen && !store.aiPanelOpen}
        />
      {/if}
      {#if !isCompactLayout && !aiReplaceDetail}
        {#if aiBesideDetail && aiAnchoredToList && lazyComps.AiAgentPanel}
          {@const AiCenterComp = lazyComps.AiAgentPanel}
          <ResizeHandle onDelta={updateListWidth} onReset={resetListWidth} label={store.appPrefs.language === "en" ? "Task list width" : "Ширина списка задач"} />
          <AiCenterComp
            overlayMode={false}
            replaceDetailMode={false}
            centeredMode={true}
            onSwitchToDetail={() => (store.aiPanelOpen = false)}
          />
          {#if !store.detailDismissed && store.selectedDetail}
            <DetailPane
              isExpanded={detailExpanded}
              compactBesideAi={true}
              onToggleExpand={() => (detailExpanded = !detailExpanded)}
            />
          {/if}
        {:else if !store.detailDismissed && store.selectedDetail}
          {#if !detailExpanded}
            <ResizeHandle onDelta={updateListWidth} onReset={resetListWidth} label={store.appPrefs.language === "en" ? "Task list width" : "Ширина списка задач"} />
          {/if}
          <DetailPane
            isExpanded={detailExpanded}
            compactBesideAi={aiBesideDetail}
            onToggleExpand={() => (detailExpanded = !detailExpanded)}
          />
        {/if}
      {:else if aiReplaceDetail && lazyComps.AiAgentPanel}
        {@const AiInlineComp = lazyComps.AiAgentPanel}
        <ResizeHandle onDelta={updateListWidth} onReset={resetListWidth} label={store.appPrefs.language === "en" ? "Task list width" : "Ширина списка задач"} />
        <AiInlineComp
          overlayMode={false}
          replaceDetailMode={true}
          onSwitchToDetail={() => (store.aiPanelOpen = false)}
        />
      {/if}
    </div>
    {#if visitedTabs.calendar}
      {@const CalendarComp = lazyComps.CalendarView}
      <div class="tab-pane" class:hidden={store.activeTab !== "calendar"}>
        {#if CalendarComp}<CalendarComp active={store.activeTab === "calendar"} />{/if}
      </div>
    {/if}
    {#if visitedTabs.pomodoro}
      {@const PomodoroComp = lazyComps.PomodoroView}
      <div class="tab-pane" class:hidden={store.activeTab !== "pomodoro"}>
        {#if PomodoroComp}<PomodoroComp active={store.activeTab === "pomodoro"} />{/if}
      </div>
    {/if}
    {#if visitedTabs.habits}
      {@const HabitsComp = lazyComps.HabitsView}
      <div class="tab-pane" class:hidden={store.activeTab !== "habits"}>
        {#if HabitsComp}<HabitsComp active={store.activeTab === "habits"} />{/if}
      </div>
    {/if}
    {#if visitedTabs.statistics}
      {@const StatsComp = lazyComps.StatisticsView}
      <div class="tab-pane" class:hidden={store.activeTab !== "statistics"}>
        {#if StatsComp}<StatsComp active={store.activeTab === "statistics"} />{/if}
      </div>
    {/if}
    {#if store.aiPanelOpen && !aiReplaceDetail && !(aiBesideDetail && aiAnchoredToList) && lazyComps.AiAgentPanel}
      {@const AiComp = lazyComps.AiAgentPanel}
      <AiComp
        overlayMode={isAiOverlay}
        replaceDetailMode={false}
        onSwitchToDetail={() => (store.aiPanelOpen = false)}
      />
    {/if}
  </main>

  {#if isCompactLayout && store.mobileDetailOpen}
    <div
      class="detail-drawer-backdrop"
      role="presentation"
      onclick={() => store.closeDetailOverlay()}
    ></div>
    <DetailPane
      compactOverlay={true}
      dialogMode={isMobileUi && store.appPrefs.mobile_detail_style === "dialog"}
      onCloseOverlay={() => store.closeDetailOverlay()}
    />
  {/if}

  {@const bottomTabs = (store.appPrefs.mobile_bottom_tabs?.length
    ? store.appPrefs.mobile_bottom_tabs
    : ["tasks", "calendar", "pomodoro", "habits", "search"]
  ).filter((tb) => {
    if (tb === "calendar") return store.appPrefs.enabled_modules.calendar;
    if (tb === "pomodoro") return store.appPrefs.enabled_modules.pomodoro;
    if (tb === "habits") return store.appPrefs.enabled_modules.habits;
    if (tb === "statistics") return store.appPrefs.enabled_modules.statistics !== false;
    return true;
  }).slice(0, 5)}
  <nav class="mobile-bottom-nav" class:show={isMobileUi} class:icons-only={navIconsOnly} aria-label={t("mobileNav")}>
    {#each bottomTabs as tb (tb)}
      {#if tb === "tasks"}
        <button type="button" aria-label={t("tasks")} class:active={store.activeTab === "tasks" && !store.commandPaletteOpen} onclick={() => { store.commandPaletteOpen = false; store.activeTab = "tasks"; }}>
          <span class="mbn-ico"><Icon name="check-square" size={navIconsOnly ? 23 : 18} /></span>
          {#if !navIconsOnly}<span>{t("tasks")}</span>{/if}
        </button>
      {:else if tb === "calendar"}
        <button type="button" aria-label={t("calendar")} class:active={store.activeTab === "calendar" && !store.commandPaletteOpen} onclick={() => { store.commandPaletteOpen = false; store.activeTab = "calendar"; }}>
          <span class="mbn-ico"><Icon name="calendar" size={navIconsOnly ? 23 : 18} /></span>
          {#if !navIconsOnly}<span>{t("calendar")}</span>{/if}
        </button>
      {:else if tb === "pomodoro"}
        <button type="button" aria-label={t("pomodoro")} class:active={store.activeTab === "pomodoro" && !store.commandPaletteOpen} onclick={() => { store.commandPaletteOpen = false; store.activeTab = "pomodoro"; store.refreshFocus(); }}>
          <span class="mbn-ico mbn-pomo">
            {#if pomoRunning || (store.focus && store.focus.phase !== "idle" && store.focus.elapsed_secs > 0)}
              <svg class="mbn-ring" viewBox="0 0 28 28" width={navIconsOnly ? 30 : 24} height={navIconsOnly ? 30 : 24} aria-hidden="true">
                <circle cx="14" cy="14" r="11" fill="none" stroke="var(--rail-ring-track)" stroke-width="2.2" />
                <circle
                  cx="14"
                  cy="14"
                  r="11"
                  fill="none"
                  stroke="var(--rail-ring-fill)"
                  stroke-width="2.2"
                  stroke-linecap="round"
                  stroke-dasharray={2 * Math.PI * 11}
                  stroke-dashoffset={2 * Math.PI * 11 * (1 - pomoFrac)}
                  transform="rotate(-90 14 14)"
                />
              </svg>
              <span class="mbn-badge tabular" class:paused={!pomoRunning}>{pomoRemainMin}</span>
            {/if}
            <Icon name="pomodoro" size={navIconsOnly ? 22 : 17} />
          </span>
          {#if !navIconsOnly}<span>{t("pomodoro")}</span>{/if}
        </button>
      {:else if tb === "habits"}
        <button type="button" aria-label={t("habits")} class:active={store.activeTab === "habits" && !store.commandPaletteOpen} onclick={() => { store.commandPaletteOpen = false; store.activeTab = "habits"; store.refreshHabits(); }}>
          <span class="mbn-ico"><Icon name="habits" size={navIconsOnly ? 23 : 18} /></span>
          {#if !navIconsOnly}<span>{t("habits")}</span>{/if}
        </button>
      {:else if tb === "search"}
        <button type="button" aria-label={t("search")} class:active={store.commandPaletteOpen} onclick={() => (store.commandPaletteOpen = !store.commandPaletteOpen)}>
          <span class="mbn-ico"><Icon name="search" size={navIconsOnly ? 23 : 18} /></span>
          {#if !navIconsOnly}<span>{t("search")}</span>{/if}
        </button>
      {:else if tb === "statistics"}
        <button type="button" aria-label={t("statsShort")} class:active={store.activeTab === "statistics" && !store.commandPaletteOpen} onclick={() => { store.commandPaletteOpen = false; store.activeTab = "statistics"; }}>
          <span class="mbn-ico"><Icon name="bar-chart" size={navIconsOnly ? 23 : 18} /></span>
          {#if !navIconsOnly}<span>{t("statsShort")}</span>{/if}
        </button>
      {/if}
    {/each}
  </nav>

  <TaskContextMenu />
  {#if store.commandPaletteOpen && lazyComps.CommandPalette}
    {@const CmdComp = lazyComps.CommandPalette}
    <CmdComp />
  {/if}
  {#if store.settingsModalOpen && lazyComps.SettingsSyncModal}
    {@const SettingsComp = lazyComps.SettingsSyncModal}
    <SettingsComp />
  {/if}
  {#if store.focusSettingsOpen && lazyComps.FocusSettingsModal}
    {@const FocusSetComp = lazyComps.FocusSettingsModal}
    <FocusSetComp />
  {/if}
  {#if store.onboardingOpen && lazyComps.OnboardingWizard}
    {@const OnboardComp = lazyComps.OnboardingWizard}
    <OnboardComp />
  {/if}
  {#if store.jediCrowbarOpen && lazyComps.JediCrowbarModal}
    {@const CrowbarComp = lazyComps.JediCrowbarModal}
    <CrowbarComp />
  {/if}
  {#if store.jediInboxDigestOpen && lazyComps.InboxDigestModal}
    {@const DigestComp = lazyComps.InboxDigestModal}
    <DigestComp />
  {/if}
  {#if store.jediOnboardingOpen && lazyComps.JediOnboardingWizard}
    {@const OnbJediComp = lazyComps.JediOnboardingWizard}
    <OnbJediComp />
  {/if}
  {#if store.jediRitualOpen && lazyComps.JediRitualModal}
    {@const RitualComp = lazyComps.JediRitualModal}
    <RitualComp />
  {/if}
  {#if store.pdfExportTarget && lazyComps.PdfExportModal}
    {@const PdfExpComp = lazyComps.PdfExportModal}
    <PdfExpComp item={store.pdfExportTarget} onClose={() => (store.pdfExportTarget = null)} />
  {/if}
  {#if store.noteImportModal?.open && lazyComps.NoteImportModal}
    {@const NoteImpComp = lazyComps.NoteImportModal}
    <NoteImpComp
      listUid={store.noteImportModal.listUid ?? null}
      folderUid={store.noteImportModal.folderUid ?? null}
      onClose={() => (store.noteImportModal = null)}
    />
  {/if}
  <ReminderPopup />
  <WindowControls />
  <JediHelpPopover />
  {#if store.appLocked}
    <div
      class="app-lock-backdrop"
      style="position:fixed;inset:0;z-index:9999;background:var(--bg-void);backdrop-filter:blur(18px);display:flex;align-items:center;justify-content:center;padding:24px;"
    >
      <div
        style="width:min(360px,100%);background:var(--bg-modal);border:1px solid var(--accent-border);border-radius:16px;padding:24px;box-shadow:0 24px 64px rgba(0,0,0,0.75);display:flex;flex-direction:column;gap:14px;"
      >
        <div style="display:flex;align-items:center;gap:10px;color:var(--ink-primary);font-weight:600;font-size:16px;">
          <span style="display:inline-flex;align-items:center;justify-content:center;width:34px;height:34px;border-radius:10px;background:var(--accent-soft);color:var(--accent-text);">
            <Icon name="lock" size={18} />
          </span>
          <div>
            <div>{t("appLockedTitle")}</div>
            <div style="font-size:12px;font-weight:400;color:var(--ink-secondary);">{t("appLockedSub")}</div>
          </div>
        </div>
        <form
          style="display:flex;flex-direction:column;gap:10px;"
          onsubmit={async (e) => {
            e.preventDefault();
            lockErr = "";
            const ok = await api.verifyAppLockPin(lockPinInput);
            if (ok) {
              store.appLocked = false;
              lockPinInput = "";
            } else {
              lockErr = t("wrongPin");
            }
          }}
        >
          <input
            type="password"
            bind:value={lockPinInput}
            placeholder={t("pinPlaceholder")}
            autocomplete="current-password"
            style="width:100%;box-sizing:border-box;padding:10px 12px;border-radius:10px;background:var(--bg-void);border:1px solid var(--border-strong);color:var(--ink-primary);font-size:14px;outline:none;"
          />
          {#if lockErr}
            <div style="font-size:12px;color:var(--danger);">{lockErr}</div>
          {/if}
          <button
            type="submit"
            style="padding:10px 14px;border-radius:10px;border:1px solid var(--btn-primary-border);background:var(--btn-primary-bg);color:var(--btn-primary-fg);font-weight:600;font-size:13px;cursor:pointer;"
          >
            {t("unlock")}
          </button>
        </form>
      </div>
    </div>
  {/if}
{/if}

{#if store.demoModeActive && !isSecondaryRoute}
  <button
    type="button"
    class="demo-mode-pill"
    onclick={() => void store.toggleDemoMode(false)}
    title={isEn() ? "Exit Demo Mode and return to personal DB" : "Выйти из демо-режима и вернуться к личной БД"}
  >
    <span>{isEn() ? "DEMO MODE · Exit" : "ДЕМО-РЕЖИМ · Выйти"}</span>
  </button>
{/if}

{#if store.failedDetachedSaves.length > 0 && !isSecondaryRoute && (store.detailDismissed || !store.selectedDetail || (isCompactLayout && !store.mobileDetailOpen))}
  {@const fds = store.failedDetachedSaves[0]}
  <div class="update-banner hairline-panel" style="border-color: rgba(255, 77, 109, 0.5);" role="alert">
    <div class="ub-text">
      <strong>{isEn() ? `Unsaved draft: ${fds.title}` : `Не сохранён черновик: ${fds.title}`}</strong>
      <span class="ub-sub">{fds.error}</span>
    </div>
    <div class="ub-actions">
      <button type="button" class="ub-btn primary" onclick={() => void store.retryFailedDetachedSave(fds.uid)}>
        {isEn() ? "Retry" : "Повторить"}
      </button>
      <button type="button" class="ub-btn ghost" onclick={() => void store.reopenFailedDetachedSave(fds.uid)}>
        {isEn() ? "Open" : "Открыть"}
      </button>
      <button type="button" class="ub-btn ghost" onclick={() => store.removeFailedDetachedSave(fds.uid)} aria-label="Dismiss">×</button>
    </div>
  </div>
{/if}

{#if store.appUpdateInfo?.update_available && store.appUpdateDismissedVer !== store.appUpdateInfo.latest_version && !isSecondaryRoute}
  {@const upd = store.appUpdateInfo}
  <div class="update-banner hairline-panel" role="status">
    <div class="ub-text">
      <strong>{isEn() ? `Update v${upd.latest_version} available` : `Доступно обновление v${upd.latest_version}`}</strong>
      {#if store.appUpdateBusy && store.appUpdateProgress}
        <span class="ub-sub tabular">
          {store.appUpdateProgress.stage === "verifying"
            ? (isEn() ? "Verifying SHA-256…" : "Проверка SHA-256…")
            : store.appUpdateProgress.stage === "backup"
              ? (isEn() ? "Backing up DB…" : "Резервная копия БД…")
              : `${store.appUpdateProgress.percent}%`}
        </span>
      {/if}
    </div>
    <div class="ub-actions">
      <button
        type="button"
        class="ub-btn primary"
        disabled={store.appUpdateBusy}
        onclick={() => void store.installPendingUpdate()}
      >
        {store.appUpdateBusy ? "…" : isEn() ? "Install" : "Обновить"}
      </button>
      <button
        type="button"
        class="ub-btn ghost"
        onclick={() => (store.appUpdateDismissedVer = upd.latest_version)}
        aria-label={isEn() ? "Dismiss" : "Скрыть"}
      >
        ×
      </button>
    </div>
  </div>
{/if}

{#if store.undoQueue.length > 0 && !isSecondaryRoute}
  <div
    class="undo-stack-wrap"
    role="region"
    aria-label={isEn() ? "Undo completed tasks" : "Отмена выполненных задач"}
    onmouseenter={() => store.setUndoHover(true)}
    onmouseleave={() => store.setUndoHover(false)}
  >
    {#each store.undoQueue.slice(0, 3) as entry (entry.id)}
      {@const remainMs = Math.max(0, entry.expiresAt - store.undoNowMs)}
      {@const pct = Math.max(0, Math.min(100, (remainMs / 10000) * 100))}
      <div class="undo-pill hairline-panel">
        <div class="undo-progress" style="width: {pct}%;"></div>
        <span class="undo-txt">
          {isEn() ? "Completed" : "Выполнено"}: <strong>{entry.title}</strong>
          {#if entry.uids.length > 1}
            <span class="undo-extra">+{entry.uids.length - 1}</span>
          {/if}
        </span>
        <span class="undo-sec tabular">{Math.ceil(remainMs / 1000)}s</span>
        <button type="button" class="toast-undo-btn" onclick={() => void store.undoEntry(entry.id)}>
          {isEn() ? "Undo" : "Отменить"}
        </button>
        <button type="button" class="undo-x" onclick={() => store.dismissUndo(entry.id)} aria-label="Close">×</button>
      </div>
    {/each}
    {#if store.undoQueue.length > 1}
      <button type="button" class="undo-all-pill" onclick={() => void store.undoAllPending()}>
        {isEn() ? `Undo all (${store.undoQueue.length})` : `Отменить все (${store.undoQueue.length})`}
      </button>
    {/if}
  </div>
{/if}

{#if store.toastMsg}
  <div class="toast hairline-panel" role="status" aria-live="polite">
    <span class="toast-txt">{store.toastMsg}</span>
    {#if store.toastActions.length > 0}
      <div class="toast-btns">
        {#each store.toastActions as act (act.label)}
          <button
            type="button"
            class="toast-undo-btn"
            onclick={() => {
              store.toastMsg = null;
              store.toastAction = null;
              store.toastActions = [];
              act.onClick();
            }}
          >
            {act.label}
          </button>
        {/each}
      </div>
    {/if}
  </div>
{/if}

<style>
  .shell {
    display: flex;
    width: 100%;
    height: 100%;
    overflow: hidden;
  }
  .tasks-stage,
  .tab-pane {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    overflow: hidden;
  }
  .tasks-stage.hidden,
  .tab-pane.hidden {
    display: none;
  }
  .detail-drawer-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(4, 4, 6, 0.52);
    z-index: 51;
  }
  .mobile-bottom-nav {
    display: none;
  }
  .toast {
    position: fixed;
    bottom: 18px;
    right: 18px;
    background: var(--bg-overlay);
    border-color: var(--accent-border);
    padding: 8px 14px;
    border-radius: 10px;
    font-size: 13px;
    z-index: 120;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .toast-txt {
    min-width: 0;
  }
  .toast-btns {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    flex-wrap: wrap;
  }
  .toast-undo-btn {
    flex-shrink: 0;
    padding: 4px 10px;
    border-radius: 7px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
    font-size: 12.5px;
    font-weight: 700;
    min-height: 30px;
  }
  .demo-mode-pill {
    position: fixed;
    top: 8px;
    left: 50%;
    transform: translateX(-50%);
    z-index: 150;
    padding: 4px 12px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.04em;
    background: #7c3aed;
    color: #fff;
    border: 1px solid rgba(255, 255, 255, 0.28);
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.45);
  }
  .update-banner {
    position: fixed;
    top: 12px;
    right: 16px;
    z-index: 145;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 12px;
    border-radius: 10px;
    border-color: var(--accent-border);
    font-size: 12.5px;
  }
  .ub-text {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .ub-sub {
    font-size: 11px;
    color: var(--accent-text);
  }
  .ub-actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .ub-btn {
    padding: 4px 10px;
    border-radius: 7px;
    font-size: 12px;
    font-weight: 600;
  }
  .ub-btn.primary {
    background: var(--accent);
    color: #fff;
  }
  .ub-btn.ghost {
    color: var(--ink-muted);
    padding: 2px 6px;
  }
  .undo-stack-wrap {
    position: fixed;
    left: 50%;
    transform: translateX(-50%);
    bottom: 22px;
    z-index: 130;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    pointer-events: none;
    max-width: min(460px, calc(100vw - 24px));
    width: max-content;
  }
  .undo-pill {
    pointer-events: auto;
    position: relative;
    overflow: hidden;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border-radius: 11px;
    border-color: var(--accent-border);
    font-size: 12.5px;
    max-width: 100%;
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.55);
  }
  .undo-progress {
    position: absolute;
    left: 0;
    bottom: 0;
    height: 3px;
    background: var(--accent);
    transition: width 0.15s linear;
  }
  .undo-txt {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 240px;
  }
  .undo-extra {
    margin-left: 4px;
    font-size: 11px;
    color: var(--accent-text);
  }
  .undo-sec {
    font-size: 11px;
    color: var(--ink-muted);
    min-width: 22px;
    text-align: right;
  }
  .undo-x {
    color: var(--ink-muted);
    font-size: 15px;
    padding: 0 4px;
  }
  .undo-all-pill {
    pointer-events: auto;
    padding: 4px 12px;
    border-radius: 999px;
    background: var(--bg-overlay);
    border: 1px solid var(--border-strong);
    color: var(--accent-text);
    font-size: 11.5px;
    font-weight: 600;
  }
  :global(html.is-mobile-ui) .undo-stack-wrap {
    bottom: calc(74px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
    width: calc(100vw - 24px);
  }
  :global(html.is-mobile-ui) .undo-pill {
    width: 100%;
    justify-content: space-between;
  }
  :global(html.is-mobile-ui) .update-banner {
    left: 12px;
    right: 12px;
    top: calc(10px + var(--mobile-safe-top, env(safe-area-inset-top, 0px)));
  }
  .mbn-badge.paused {
    opacity: 0.65;
  }
  :global(html.is-mobile-ui) .shell {
    height: calc(100% - 60px - var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
    padding-top: var(--mobile-safe-top, env(safe-area-inset-top, 0px));
  }
  :global(html.is-mobile-ui) .shell.nav-icons-only {
    height: calc(100% - 56px - var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
  }
  :global(html.is-mobile-ui.ime-open) .shell,
  :global(html.is-mobile-ui.ime-open) .shell.nav-icons-only {
    height: calc(100% - var(--mobile-safe-top, env(safe-area-inset-top, 0px)));
  }
  :global(html.ime-open) .mobile-bottom-nav {
    display: none !important;
  }
  :global(html.is-mobile-ui) .toast {
    left: 14px;
    right: 14px;
    bottom: calc(74px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
    text-align: left;
  }
  .mobile-bottom-nav.show {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(0, 1fr));
    height: calc(60px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
    padding: 4px 6px var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px));
    background: var(--bg-void);
    border-top: 1px solid rgba(255, 255, 255, 0.08);
    position: fixed;
    bottom: 0;
    left: 0;
    right: 0;
    z-index: 60;
  }
  .mobile-bottom-nav.icons-only {
    height: calc(56px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
  }
  .mobile-bottom-nav.icons-only .mbn-ico {
    width: 50px;
    height: 34px;
  }
  .mobile-bottom-nav button {
    position: relative;
    font-size: 10.5px;
    font-weight: 500;
    color: var(--ink-muted);
    min-height: 44px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    border-radius: 10px;
  }
  .mobile-bottom-nav button.active {
    color: var(--accent-text);
    font-weight: 600;
  }
  .mobile-bottom-nav button.active::before {
    content: "";
    position: absolute;
    top: -4px;
    left: 24%;
    right: 24%;
    height: 2px;
    border-radius: 99px;
    background: var(--accent-border);
    box-shadow: none;
  }
  .mbn-ico {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 46px;
    height: 28px;
    border-radius: 999px;
    border: 1px solid transparent;
    transition: background 0.14s ease, border-color 0.14s ease;
  }
  .mobile-bottom-nav button.active .mbn-ico {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    box-shadow: none;
    color: var(--accent-text);
  }
  .mbn-pomo .mbn-ring {
    position: absolute;
    pointer-events: none;
  }
  .mbn-badge {
    position: absolute;
    top: -3px;
    right: 2px;
    min-width: 16px;
    height: 15px;
    padding: 0 3px;
    border-radius: 999px;
    background: var(--rail-badge-bg);
    border: 1px solid var(--rail-badge-border);
    box-shadow: none;
    color: var(--rail-badge-fg);
    font-size: 10px;
    font-weight: 700;
    line-height: 13px;
    text-align: center;
  }
</style>
