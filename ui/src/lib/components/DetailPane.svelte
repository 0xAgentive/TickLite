<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { EditorState, type Range } from "@codemirror/state";
  import { Decoration, EditorView, ViewPlugin, WidgetType, type DecorationSet, type ViewUpdate } from "@codemirror/view";
  import { basicSetup } from "codemirror";
  import { markdown } from "@codemirror/lang-markdown";
  import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
  import { precisionEditorExtensions } from "../editorTheme";
  import { api, isTauriRuntime, type ItemActivityDto, type ItemDetailDto, type JediTimerSnapshotDto, type ParsedQuickAdd, type PendingPomodoroSummaryDto } from "../api";
  import { formatDateTimeByPrefs, formatDueBadgeText, formatDurationHM, isTaskOverdue } from "../dateFormat";
  import { extractUniqueLinks, openParsedTarget, splitTextWithLinks } from "../linkParser";
  import { renderMarkdownReadHtml, toggleCheckboxOnLine } from "../markdownRender";
  import { platform } from "../platform.svelte";
  import { popoverScope, viewportClamp } from "../popover.svelte";
  import { formatRruleHuman } from "../recurrenceFormat";
  import { isEn, localeCode, t } from "../i18n.svelte";
  import { jediHelp, jediHelpAction } from "../jediHelp.svelte";
  import { inspectProjectStructure, isAiConfigured, toggleProjectStructure } from "../jedi";
  import { store } from "../store.svelte";
  import EditorToolbar from "./EditorToolbar.svelte";
  import InlineMetaPicker from "./InlineMetaPicker.svelte";
  import RecurrencePicker from "./RecurrencePicker.svelte";
  import DateTimePicker from "./DateTimePicker.svelte";
  import PdfViewer from "./PdfViewer.svelte";
  import { triggerHaptic } from "../haptics";
  import Icon from "./Icon.svelte";

  interface Props {
    standalone?: boolean;
    compactOverlay?: boolean;
    dialogMode?: boolean;
    isExpanded?: boolean;
    compactBesideAi?: boolean;
    hideWcTop?: boolean;
    onCloseOverlay?: () => void;
    onToggleExpand?: () => void;
    onNavigateItem?: (uid: string) => void;
  }

  let {
    standalone = false,
    compactOverlay = false,
    dialogMode = false,
    isExpanded = false,
    compactBesideAi = false,
    hideWcTop = false,
    onCloseOverlay,
    onToggleExpand,
    onNavigateItem,
  }: Props = $props();

  let sheetDragStartY = 0;
  let sheetDragOffset = $state(0);

  function onDialogHandleTouchStart(e: TouchEvent) {
    if (!dialogMode || e.touches.length !== 1) return;
    sheetDragStartY = e.touches[0].clientY;
    sheetDragOffset = 0;
  }
  function onDialogHandleTouchMove(e: TouchEvent) {
    if (!dialogMode || e.touches.length !== 1) return;
    const dy = e.touches[0].clientY - sheetDragStartY;
    sheetDragOffset = dy > 0 ? Math.min(260, dy) : 0;
  }
  function onDialogHandleTouchEnd() {
    if (!dialogMode) return;
    if (sheetDragOffset > 80) {
      sheetDragOffset = 0;
      onCloseOverlay?.();
      return;
    }
    sheetDragOffset = 0;
  }

  let editorHost: HTMLDivElement | undefined = $state();
  let titleInputEl: HTMLTextAreaElement | undefined = $state();
  let recPickerOpen = $state(false);
  let repeatDraft = $state<string | null>(null);

  function autoResizeTitle() {
    if (!titleInputEl) return;
    titleInputEl.style.height = "auto";
    titleInputEl.style.height = `${Math.max(28, titleInputEl.scrollHeight)}px`;
  }

  // BL-111 Browser-style Back / Forward navigation history per window
  let navHistory = $state<Array<{ uid: string; title: string }>>([]);
  let navIndex = $state(-1);
  let navIgnorePush = false;

  function recordHistoryEntry(uid: string, title: string) {
    if (!uid) return;
    if (navIgnorePush) {
      navIgnorePush = false;
      return;
    }
    if (navIndex >= 0 && navHistory[navIndex]?.uid === uid) {
      if (navHistory[navIndex].title !== title && title) {
        navHistory = navHistory.map((e, i) => (i === navIndex ? { uid, title } : e));
      }
      return;
    }
    const next = [...navHistory.slice(0, navIndex + 1), { uid, title }];
    navHistory = next.slice(-30);
    navIndex = navHistory.length - 1;
  }

  function canGoBack(): boolean {
    if (!standalone) return store.canNavBack;
    return navIndex > 0;
  }
  function canGoForward(): boolean {
    if (!standalone) return store.canNavForward;
    return navIndex >= 0 && navIndex < navHistory.length - 1;
  }
  function goBackTitle(): string {
    if (!standalone) return store.navBackTitle;
    return navHistory[navIndex - 1]?.title ?? "";
  }
  function goForwardTitle(): string {
    if (!standalone) return store.navForwardTitle;
    return navHistory[navIndex + 1]?.title ?? "";
  }
  function goHistory(delta: -1 | 1) {
    if (!standalone) {
      void store.goNavHistory(delta);
      return;
    }
    const nextIdx = navIndex + delta;
    if (nextIdx < 0 || nextIdx >= navHistory.length) return;
    const entry = navHistory[nextIdx];
    navIndex = nextIdx;
    navIgnorePush = true;
    if (onNavigateItem) {
      onNavigateItem(entry.uid);
    } else {
      void store.selectItem(entry.uid);
    }
  }

  function navigateToItem(uid: string) {
    if (onNavigateItem) {
      onNavigateItem(uid);
      return;
    }
    void store.selectItem(uid);
  }

  // BL-102 Persisted collapsible states for Subtasks & Checklist
  let subtasksCollapsed = $state(
    typeof localStorage !== "undefined" ? localStorage.getItem("ticklite_subtasks_collapsed") === "1" : false,
  );
  let checklistCollapsed = $state(
    typeof localStorage !== "undefined" ? localStorage.getItem("ticklite_checklist_collapsed") === "1" : false,
  );
  let jediEnabled = $derived((store.appPrefs.jedi_mode ?? "off") !== "off");
  let jediReviewTimer = $state<JediTimerSnapshotDto | null>(null);
  let jediReviewDoneSummary = $state<PendingPomodoroSummaryDto | null>(null);
  let jediReviewBusy = $state(false);
  let projHintOpen = $state(false);
  let pendingSubtaskForWeek = $state(false);

  let subtasksShowDoneOverride = $state<boolean | null>(null);

  $effect(() => {
    void store.selectedDetail?.uid;
    projHintOpen = false;
    pendingSubtaskForWeek = false;
    subtasksShowDoneOverride = null;
  });
  let unlistenJediTick: UnlistenFn | null = null;
  let unlistenJediDone: UnlistenFn | null = null;
  let jediDisposed = false;

  async function hydrateJediReviewState() {
    if (!isTauriRuntime()) return;
    try {
      const [tSnap, pSum] = await Promise.all([
        api.getJediTimer(),
        api.getPendingPomodoroSummary(),
      ]);
      if (tSnap && (tSnap.kind === "review_5m" || tSnap.kind === "review_15m")) {
        jediReviewTimer = tSnap.running ? tSnap : null;
      }
      if (pSum && (pSum.kind === "review_5m" || pSum.kind === "review_15m")) {
        jediReviewDoneSummary = pSum;
      }
    } catch {
      // ignore
    }
  }

  onMount(() => {
    void hydrateJediReviewState();
    if (isTauriRuntime()) {
      void listen<JediTimerSnapshotDto>("jedi:timer_tick", (ev) => {
        const s = ev.payload;
        if (s && (s.kind === "review_5m" || s.kind === "review_15m")) {
          jediReviewTimer = s.running ? s : null;
        }
      }).then((fn) => {
        if (jediDisposed) fn();
        else unlistenJediTick = fn;
      });
      void listen<PendingPomodoroSummaryDto>("jedi:timer_done", (ev) => {
        const s = ev.payload;
        if (s && (s.kind === "review_5m" || s.kind === "review_15m")) {
          jediReviewTimer = null;
          jediReviewDoneSummary = s;
        }
      }).then((fn) => {
        if (jediDisposed) fn();
        else unlistenJediDone = fn;
      });
    }
  });

  onDestroy(() => {
    jediDisposed = true;
    unlistenJediTick?.();
    unlistenJediDone?.();
  });

  async function startJediReview(mins: 5 | 15, uid: string, title: string) {
    const kind = mins === 5 ? "review_5m" : "review_15m";
    jediReviewDoneSummary = null;
    try {
      jediReviewTimer = await api.startJediTimer(kind, mins * 60, uid, title);
    } catch (err) {
      store.showToast(String(err));
    }
  }

  async function stopJediReview() {
    try {
      await api.stopJediTimer();
    } catch {
      // ignore
    }
    jediReviewTimer = null;
  }

  async function spawnTasksFromUnchecked(det: ItemDetailDto) {
    const unchecked = det.checklist.filter((c) => !c.completed);
    if (unchecked.length === 0 || jediReviewBusy) return;
    jediReviewBusy = true;
    try {
      const targetList =
        (store.sidebar?.lists ?? []).find((l) => l.uid === det.list_uid && l.kind !== "note")?.uid ??
        (store.sidebar?.lists ?? []).find((l) => l.kind !== "note" && !l.uid.startsWith("inbox"))?.uid ??
        "inbox";
      let created = 0;
      for (const c of unchecked) {
        const it = await api.quickAdd(c.title, { listUid: targetList, ignoreViewContext: true });
        await api.setItemJediFlags({ uid: it.uid, jediBox: "can_week" });
        created += 1;
      }
      jediReviewDoneSummary = null;
      await api.dismissPendingPomodoroSummary().catch(() => {});
      await store.notifyMutated({ sync: true, invalidate: true, sidebar: true });
      store.showToast(
        isEn()
          ? `Created ${created} task(s) in This Week`
          : `Создано задач в «На этой неделе»: ${created}`,
      );
    } catch (err) {
      store.showToast(String(err));
    } finally {
      jediReviewBusy = false;
    }
  }
  function toggleSubtasksCollapsed() {
    subtasksCollapsed = !subtasksCollapsed;
    if (typeof localStorage !== "undefined") {
      localStorage.setItem("ticklite_subtasks_collapsed", subtasksCollapsed ? "1" : "0");
    }
  }
  function toggleChecklistCollapsed() {
    checklistCollapsed = !checklistCollapsed;
    if (typeof localStorage !== "undefined") {
      localStorage.setItem("ticklite_checklist_collapsed", checklistCollapsed ? "1" : "0");
    }
  }

  // BL-114 File-type badge classifier
  function attachmentBadge(fileType: string, fileName: string | null): { label: string; color: string } {
    const name = (fileName ?? "").toLowerCase();
    const ext = name.includes(".") ? name.split(".").pop() ?? "" : "";
    const ft = fileType.toLowerCase();
    if (ext === "pdf" || ft.includes("pdf")) return { label: "PDF", color: "#ef4444" };
    if (["doc", "docx", "rtf", "odt"].includes(ext) || ft.includes("word")) return { label: "DOC", color: "#3b82f6" };
    if (["md", "txt", "log"].includes(ext)) return { label: ext.toUpperCase() || "TXT", color: "#14b8a6" };
    if (["zip", "rar", "7z", "tar", "gz"].includes(ext) || ft.includes("zip")) return { label: "ZIP", color: "#f59e0b" };
    if (["xls", "xlsx", "csv"].includes(ext) || ft.includes("sheet")) return { label: "XLS", color: "#22c55e" };
    if (["ppt", "pptx"].includes(ext)) return { label: "PPT", color: "#f97316" };
    if (["json", "js", "ts", "py", "rs", "toml", "yaml", "yml", "xml", "html", "css"].includes(ext)) return { label: "CODE", color: "#a855f7" };
    if (["mp3", "wav", "ogg", "m4a", "flac"].includes(ext) || ft.startsWith("audio/")) return { label: "AUD", color: "#ec4899" };
    if (["mp4", "mkv", "mov", "webm"].includes(ext) || ft.startsWith("video/")) return { label: "VID", color: "#6366f1" };
    return { label: (ext || "FILE").slice(0, 4).toUpperCase(), color: "#64748b" };
  }

  // BL-110 Copy raw link target helper
  async function copyLinkTarget(target: string, e?: MouseEvent) {
    e?.preventDefault();
    e?.stopPropagation();
    try {
      await navigator.clipboard?.writeText(target);
      store.showToast(isEn() ? "Link copied" : "Ссылка скопирована");
    } catch (err) {
      store.showToast(isEn() ? `Copy failed: ${err}` : `Ошибка копирования: ${err}`);
    }
  }

  // BL-105 Mobile checklist long-press drag reorder
  let touchDragChkId = $state<string | null>(null);
  let touchDragTimer: ReturnType<typeof setTimeout> | undefined;
  let touchStartY = 0;
  function onChkTouchStart(e: TouchEvent, chkId: string) {
    if (!platform.caps.is_mobile || editingChkId === chkId || e.touches.length !== 1) return;
    touchStartY = e.touches[0].clientY;
    clearTimeout(touchDragTimer);
    touchDragTimer = setTimeout(() => {
      touchDragChkId = chkId;
      triggerHaptic("drag");
    }, 340);
  }
  function onChkTouchMove(e: TouchEvent) {
    if (!platform.caps.is_mobile || e.touches.length !== 1) return;
    if (!touchDragChkId) {
      if (Math.abs(e.touches[0].clientY - touchStartY) > 8) {
        clearTimeout(touchDragTimer);
      }
      return;
    }
    e.preventDefault();
    const el = document.elementFromPoint(e.touches[0].clientX, e.touches[0].clientY) as HTMLElement | null;
    const row = el?.closest("[data-chk-id]") as HTMLElement | null;
    const overId = row?.getAttribute("data-chk-id");
    if (overId && overId !== touchDragChkId) {
      dragOverChkId = overId;
    }
  }
  function onChkTouchEnd(itemUid: string) {
    clearTimeout(touchDragTimer);
    if (touchDragChkId && dragOverChkId && touchDragChkId !== dragOverChkId) {
      dragChkId = touchDragChkId;
      void dropChecklistItem(itemUid, dragOverChkId);
    }
    touchDragChkId = null;
    dragOverChkId = null;
  }

  // BL-124 Inline DateTimePicker popovers in DetailPane
  let activeDatePop = $state<"start" | "due" | null>(null);
  let view: EditorView | undefined = $state();
  let titleDraft = $state("");
  let contentDraft = $state("");
  let priorityDraft = $state("none");
  let startDraft = $state("");
  let dueDraft = $state("");
  let allDayDraft = $state(false);
  let timezoneDraft = $state("");
  let remindersDraft = $state<string[]>([]);
  let remPickerOpen = $state(false);
  let editingReminder = $state<string | null>(null);
  let customRemNum = $state(15);
  let customRemUnit = $state<"M" | "H" | "D">("M");
  let titleNlpPreview = $state.raw<ParsedQuickAdd | null>(null);
  let titleNlpDismissed = $state(false);
  let titleNlpTimer: ReturnType<typeof setTimeout> | undefined;
  let chkRemEditId = $state<string | null>(null);
  let chkRemDraft = $state("");
  let activityOpen = $state(false);
  let activityList = $state.raw<ItemActivityDto[]>([]);
  let newCheckTitle = $state("");
  let newSubTitle = $state("");
  let toolbarOpen = $derived(store.appPrefs.editor_toolbar_open !== false);
  function toggleToolbarGlobal() {
    void store.saveAppPrefs({ editor_toolbar_open: !toolbarOpen });
  }
  let lightboxAtt = $state<{ attId: string; name: string; src: string | null; loading: boolean; zoomed: boolean } | null>(null);
  let isFullscreen = $state(false);
  let footerMenuOpen = $state(false);
  let prioMenuOpen = $state(false);
  let headerMoreOpen = $state(false);
  let checklistPromptUid = $state<string | null>(null);
  let metaPicker = $state<{ mode: "list" | "tag"; x: number; y: number } | null>(null);
  let subtaskInputEl: HTMLInputElement | undefined = $state();
  let linkParentOpen = $state(false);
  let linkParentQuery = $state("");
  const PREVIEW_CACHE_MAX = 40;
  let previewUrls = $state<Record<string, string>>({});
  const previewLoaded = new Map<string, string>(); // key -> attId (insertion order = LRU)
  let dragOverAtt = $state(false);
  let dragDepth = 0;
  let uploadingAtt = $state(false);
  type DirtyField =
    | "title"
    | "content"
    | "priority"
    | "start_at"
    | "due_at"
    | "all_day"
    | "timezone"
    | "reminders"
    | "repeat_rrule";
  interface DraftSnapshot {
    title: string;
    content: string;
    priority: string;
    startDraft: string;
    dueDraft: string;
    allDayDraft: boolean;
    timezone: string;
    repeatDraft: string | null;
    reminders: string[];
  }
  let dirtyFields = new Set<DirtyField>();
  let dirtyUid: string | null = null;
  let lastBaseDetail: ItemDetailDto | null = null;
  let savingInFlight = false;
  let pendingFlushAgain = false;
  let editGen = 0;
  let saveErrorMsg = $state<string | null>(null);
  let saveStatus = $state<"idle" | "saving" | "error">("idle");

  let isPomoLinkedHere = $derived(
    Boolean(store.selectedDetail && store.focus?.linked_item_uid === store.selectedDetail.uid),
  );
  let isFocusActive = $derived(
    Boolean(store.focus && store.focus.phase !== "idle"),
  );
  let isFocusBreak = $derived(
    store.focus?.phase === "short_break" || store.focus?.phase === "long_break",
  );
  let activeDetailList = $derived(
    (store.sidebar?.lists ?? []).find((l) => l.uid === store.selectedDetail?.list_uid) ?? null,
  );
  let isNoteMode = $derived(
    Boolean(store.selectedDetail && (store.selectedDetail.kind === "note" || activeDetailList?.kind === "note")),
  );
  let pdfAttachments = $derived(
    (store.selectedDetail?.attachments ?? []).filter(
      (a) =>
        (a.file_type || "").toLowerCase().includes("pdf") ||
        (a.file_name || "").toLowerCase().endsWith(".pdf"),
    ),
  );
  let pomoClockStr = $derived.by(() => {
    const f = store.focus;
    if (!f) return "00:00";
    const secs = f.mode === "stopwatch" ? f.elapsed_secs : f.remaining_secs;
    const m = Math.floor(secs / 60);
    const s = secs % 60;
    return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  });

  function navigateToListFromDetail(listUid: string) {
    if (!listUid) return;
    if (standalone && isTauriRuntime()) {
      void import("@tauri-apps/api/event").then(({ emit }) =>
        emit("nav:open_view", { kind: "list", uid: listUid }),
      );
      void api.windowControlAction("main", "focus");
    } else {
      if (store.selectedDetail) {
        store.pushNavSnapshot({
          view: store.currentView,
          uid: store.selectedDetail.uid,
          mobileDetailOpen: store.mobileDetailOpen,
          label: store.selectedDetail.title,
        });
      }
      store.activeTab = "tasks";
      if (platform.caps.is_mobile) store.mobileDetailOpen = false;
      void store.loadView({ kind: "list", uid: listUid });
    }
  }

  function navigateToTagFromDetail(tagLabel: string) {
    const clean = tagLabel.replace(/^#/, "").trim();
    if (!clean) return;
    const found = store.sidebar?.tags.find(
      (x) => x.label.toLowerCase() === clean.toLowerCase() || x.uid.toLowerCase() === clean.toLowerCase(),
    );
    const uid = found?.uid ?? clean.toLowerCase();
    if (standalone && isTauriRuntime()) {
      void import("@tauri-apps/api/event").then(({ emit }) =>
        emit("nav:open_view", { kind: "tag", uid }),
      );
      void api.windowControlAction("main", "focus");
    } else {
      if (store.selectedDetail) {
        store.pushNavSnapshot({
          view: store.currentView,
          uid: store.selectedDetail.uid,
          mobileDetailOpen: store.mobileDetailOpen,
          label: store.selectedDetail.title,
        });
      }
      store.activeTab = "tasks";
      if (platform.caps.is_mobile) store.mobileDetailOpen = false;
      void store.loadView({ kind: "tag", uid });
    }
  }

  async function removeTagFromDetail(tagLabel: string) {
    const det = store.selectedDetail;
    if (!det) return;
    const nextTags = (det.tags ?? []).filter((x) => x.toLowerCase() !== tagLabel.toLowerCase());
    await api.setItemTags(det.uid, nextTags);
    await store.refreshAfterMutation(det.uid);
  }

  function openPomodoroWindowOrTab() {
    if (platform.caps.is_desktop && isTauriRuntime()) {
      void api.openPopoutWindow("pomodoro", "pomodoro", isEn() ? "Pomodoro" : "Помодоро", false);
    } else {
      store.activeTab = "pomodoro";
      store.mobileDetailOpen = false;
    }
  }

  async function handleHeaderPomoClick() {
    const det = store.selectedDetail;
    if (!det) return;
    if (isPomoLinkedHere && isFocusActive) {
      store.focus = await api.focusAction("toggle_pause");
      return;
    }
    if (isFocusActive && !isPomoLinkedHere) {
      const onlySwitchingRunningFocus = store.focus?.phase === "focus" && Boolean(store.focus?.running);
      store.focus = await api.focusAction(onlySwitchingRunningFocus ? "switch_task" : "start_focus", det.uid, det.title);
      store.showToast(isEn() ? `Switched focus to: ${det.title}` : `Фокус переключён: ${det.title}`);
      return;
    }
    store.focus = await api.focusAction("start_focus", det.uid, det.title);
    store.showToast(isEn() ? `Focus started: ${det.title}` : `Фокус запущен: ${det.title}`);
  }

  function currentDurationMins(): number {
    if (!startDraft || !dueDraft) return 0;
    const s = Date.parse(startDraft);
    const e = Date.parse(dueDraft);
    if (Number.isNaN(s) || Number.isNaN(e) || e <= s) return 0;
    return Math.round((e - s) / 60_000);
  }

  function immediateParentUid(): string | null {
    const det = store.selectedDetail;
    if (!det) return null;
    const chain = det.parent_chain ?? [];
    if (chain.length > 0) return chain[chain.length - 1].uid;
    return det.parent_uid ?? null;
  }

  function parseLocalDraftToIso(val: string, allDay: boolean): string | null {
    if (!val) return null;
    if (allDay || /^\d{4}-\d{2}-\d{2}$/.test(val)) {
      const m = val.slice(0, 10).match(/^(\d{4})-(\d{2})-(\d{2})$/);
      if (!m) return null;
      const d = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]), 0, 0, 0, 0);
      return Number.isNaN(d.getTime()) ? null : d.toISOString();
    }
    const d = new Date(val);
    return Number.isNaN(d.getTime()) ? null : d.toISOString();
  }

  function toggleAllDay() {
    allDayDraft = !allDayDraft;
    if (allDayDraft) {
      if (startDraft) startDraft = `${startDraft.slice(0, 10)}T00:00`;
      if (dueDraft) dueDraft = `${dueDraft.slice(0, 10)}T00:00`;
    } else {
      if (dueDraft && dueDraft.endsWith("T00:00")) {
        dueDraft = `${dueDraft.slice(0, 10)}T09:00`;
      }
      if (startDraft && startDraft.endsWith("T00:00")) {
        startDraft = `${startDraft.slice(0, 10)}T09:00`;
      }
    }
    scheduleSave(["all_day", "start_at", "due_at"]);
  }

  function onStartDraftChange() {
    if (!startDraft) {
      scheduleSave(["start_at", "due_at", "all_day"]);
      return;
    }
    if (allDayDraft) {
      if (!dueDraft || dueDraft.slice(0, 10) < startDraft.slice(0, 10)) {
        dueDraft = `${startDraft.slice(0, 10)}T00:00`;
      }
      scheduleSave(["start_at", "due_at", "all_day"]);
      return;
    }
    const prevMins = currentDurationMins();
    const defMins = store.appPrefs.defaults.duration_min ?? 0;
    const applyMins = prevMins > 0 && prevMins <= 12 * 60 ? prevMins : !dueDraft && defMins > 0 ? defMins : 0;
    const sMs = Date.parse(startDraft);
    if (!Number.isNaN(sMs)) {
      if (applyMins > 0) {
        dueDraft = toLocalInput(new Date(sMs + applyMins * 60_000).toISOString());
      } else {
        const dMs = dueDraft ? Date.parse(dueDraft) : NaN;
        if (Number.isNaN(dMs) || dMs < sMs) {
          dueDraft = startDraft;
        }
      }
    }
    scheduleSave(["start_at", "due_at", "all_day"]);
  }

  function openDateInputPicker(e: MouseEvent) {
    const el = e.currentTarget as HTMLInputElement | null;
    if (!el) return;
    try {
      el.showPicker?.();
    } catch {
      // ignore if unsupported or not allowed
    }
  }

  let duePillMenuOpen = $state(false);
  let duePillCustomVal = $state("");

  async function applyDuePillPreset(offsetDays: number | null) {
    const det = store.selectedDetail;
    duePillMenuOpen = false;
    if (!det) return;
    if (offsetDays === null) {
      startDraft = "";
      dueDraft = "";
      scheduleSave(["start_at", "due_at", "all_day"]);
      await flushPendingSave();
      return;
    }
    const d = new Date();
    d.setDate(d.getDate() + offsetDays);
    d.setHours(0, 0, 0, 0);
    const isoDate = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}T00:00`;
    allDayDraft = true;
    startDraft = isoDate;
    dueDraft = isoDate;
    scheduleSave(["start_at", "due_at", "all_day"]);
    await flushPendingSave();
  }

  async function applyDuePillCustom() {
    if (!duePillCustomVal) return;
    duePillMenuOpen = false;
    const isDateOnly = /^\d{4}-\d{2}-\d{2}$/.test(duePillCustomVal);
    allDayDraft = isDateOnly;
    const nextVal = isDateOnly ? `${duePillCustomVal}T00:00` : duePillCustomVal;
    startDraft = nextVal;
    dueDraft = nextVal;
    scheduleSave(["start_at", "due_at", "all_day"]);
    await flushPendingSave();
  }

  function onDueDraftChange() {
    const det = store.selectedDetail;
    if (!dueDraft) {
      startDraft = "";
      scheduleSave(["start_at", "due_at", "all_day"]);
      return;
    }
    if (allDayDraft) {
      if (startDraft && startDraft.slice(0, 10) > dueDraft.slice(0, 10)) {
        startDraft = `${dueDraft.slice(0, 10)}T00:00`;
      }
      scheduleSave(["start_at", "due_at", "all_day"]);
      return;
    }
    const newDueMs = Date.parse(dueDraft);
    if (Number.isNaN(newDueMs)) {
      scheduleSave(["due_at", "all_day"]);
      return;
    }
    if (startDraft) {
      const startMs = Date.parse(startDraft);
      const prevDueMs = det?.due_at ? Date.parse(det.due_at) : Number.NaN;
      const newDateKey = dueDraft.slice(0, 10);
      const startDateKey = startDraft.slice(0, 10);
      const prevDueDateKey = Number.isNaN(prevDueMs) ? "" : toLocalInput(new Date(prevDueMs).toISOString()).slice(0, 10);
      const nowToday = new Date();
      nowToday.setHours(0, 0, 0, 0);
      const startOfTodayMs = nowToday.getTime();

      if (Number.isNaN(startMs) || startMs > newDueMs) {
        startDraft = dueDraft;
      } else if (
        !Number.isNaN(prevDueMs) &&
        startMs <= prevDueMs &&
        prevDueMs - startMs <= 12 * 3_600_000 &&
        startDateKey === prevDueDateKey
      ) {
        // Legitimate same-day timed block: shift start with due preserving duration
        startDraft = toLocalInput(new Date(newDueMs - (prevDueMs - startMs)).toISOString());
      } else if (
        (startDateKey !== newDateKey && prevDueDateKey !== newDateKey) ||
        (newDueMs - startMs > 12 * 3_600_000 && startMs < startOfTodayMs)
      ) {
        // Eliminate stale past start_at (e.g. 17.12 -> 20.12 = 93h!)
        startDraft = dueDraft;
      }
    }
    scheduleSave(["start_at", "due_at", "all_day"]);
  }

  function applyDurationMinutes(mins: number) {
    if (mins === 0) {
      if (dueDraft) startDraft = dueDraft;
      scheduleSave(["start_at", "due_at", "all_day"]);
      return;
    }
    if (!mins || mins < 0) return;
    allDayDraft = false;
    const dueMs = dueDraft ? Date.parse(dueDraft) : Number.NaN;
    let baseMs = startDraft ? Date.parse(startDraft) : Number.NaN;
    // If startDraft is stale (> 12h before dueDraft in the past), anchor relative to dueDraft instead
    if (Number.isNaN(baseMs) || (!Number.isNaN(dueMs) && dueMs - baseMs > 12 * 3_600_000)) {
      baseMs = Number.isNaN(dueMs) ? Date.now() : dueMs - mins * 60_000;
      startDraft = toLocalInput(new Date(baseMs).toISOString());
    }
    dueDraft = toLocalInput(new Date(baseMs + mins * 60_000).toISOString());
    scheduleSave(["start_at", "due_at", "all_day"]);
  }

  function isImageAttachment(fileType: string, fileName: string | null): boolean {
    if (fileType.toLowerCase().startsWith("image/")) return true;
    const low = (fileName ?? "").toLowerCase();
    return [".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp"].some((ext) => low.endsWith(ext));
  }

  function fileToBase64(file: File): Promise<string> {
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => {
        const res = String(reader.result ?? "");
        const idx = res.indexOf(",");
        resolve(idx >= 0 ? res.slice(idx + 1) : res);
      };
      reader.onerror = () => reject(reader.error ?? new Error(isEn() ? "Failed to read file" : "Не удалось прочитать файл"));
      reader.readAsDataURL(file);
    });
  }

  function applyDetailIfActive(expectedUid: string, updated: ItemDetailDto | null | undefined): boolean {
    if (!updated) return false;
    if (store.selectedUid !== expectedUid || updated.uid !== expectedUid) return false;
    store.selectedDetail = updated;
    return true;
  }

  async function uploadImageFile(file: File) {
    const det = store.selectedDetail;
    if (!det || uploadingAtt) return;
    const targetUid = det.uid;
    uploadingAtt = true;
    store.showToast(isEn() ? "Uploading attachment…" : "Загрузка вложения…");
    try {
      const b64 = await fileToBase64(file);
      const updated = await api.attachClipboardImage(targetUid, file.name || `screenshot_${Date.now()}.png`, b64);
      if (updated) {
        applyDetailIfActive(targetUid, updated);
        await store.refreshAfterMutation(targetUid);
        store.showToast(isEn() ? "Image compressed (≤300 KB) and attached" : "Изображение сжато (≤300 КБ) и прикреплено");
      }
    } catch (e) {
      store.showToast(isEn() ? `Attachment error: ${e}` : `Ошибка прикрепления: ${e}`);
    } finally {
      uploadingAtt = false;
    }
  }

  // BL-203: lazy TTL-cached VPS blob quota for Attach tooltip
  let vpsQuotaCache = $state<{ fetchedAt: number; usedMb: string; quotaMb: string; pct: string; offline: boolean } | null>(null);
  let attachTipOpen = $state(false);
  let vpsQuotaLoading = false;
  async function ensureVpsQuotaTooltip() {
    if (vpsQuotaLoading) return;
    if (vpsQuotaCache && Date.now() - vpsQuotaCache.fetchedAt < 60_000) return;
    if (!store.syncConfigured) {
      vpsQuotaCache = { fetchedAt: Date.now(), usedMb: "0", quotaMb: "0", pct: "0", offline: true };
      return;
    }
    vpsQuotaLoading = true;
    try {
      const q = await api.getVpsBlobQuota();
      vpsQuotaCache = {
        fetchedAt: Date.now(),
        usedMb: (q.used_bytes / (1024 * 1024)).toFixed(1),
        quotaMb: (q.quota_bytes / (1024 * 1024)).toFixed(0),
        pct: q.percent_used.toFixed(0),
        offline: false,
      };
    } catch {
      vpsQuotaCache = { fetchedAt: Date.now(), usedMb: "0", quotaMb: "0", pct: "0", offline: true };
    } finally {
      vpsQuotaLoading = false;
    }
  }
  let attachQuotaTooltipText = $derived.by(() => {
    const fmts = isEn()
      ? "Formats: PDF, DOCX, PNG/JPG/WEBP, ZIP, TXT, MD · Max 10 MB/file"
      : "Форматы: PDF, DOCX, PNG/JPG/WEBP, ZIP, TXT, MD · До 10 МБ/файл";
    if (!vpsQuotaCache) return fmts;
    if (vpsQuotaCache.offline) {
      return `${fmts} · ${isEn() ? "Local storage (VPS sync off)" : "Локально (VPS sync выключен)"}`;
    }
    return `${fmts} · VPS: ${vpsQuotaCache.usedMb}/${vpsQuotaCache.quotaMb} MB (${vpsQuotaCache.pct}%)`;
  });

  // BL-204: unified compact schedule pill label
  let schedPopOpen = $state(false);
  function formatCompactScheduleLabel(): string {
    const sIso = startDraft ? parseLocalDraftToIso(startDraft, allDayDraft) : null;
    const dIso = dueDraft ? parseLocalDraftToIso(dueDraft, allDayDraft) : null;
    if (!sIso && !dIso) return isEn() ? "Date" : "Срок";
    const sDate = sIso ? new Date(sIso) : null;
    const dDate = dIso ? new Date(dIso) : null;
    const curYear = new Date().getFullYear();
    const fmtD = (d: Date) => {
      const dd = String(d.getDate()).padStart(2, "0");
      const mm = String(d.getMonth() + 1).padStart(2, "0");
      return d.getFullYear() !== curYear ? `${dd}.${mm}.${d.getFullYear()}` : `${dd}.${mm}`;
    };
    const fmtT = (d: Date) => `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
    const eff = dDate ?? sDate!;
    if (!sDate || !dDate || sDate.getTime() === dDate.getTime()) {
      return allDayDraft ? fmtD(eff) : `${fmtD(eff)} ${fmtT(eff)}`;
    }
    const sameDay =
      sDate.getFullYear() === dDate.getFullYear() &&
      sDate.getMonth() === dDate.getMonth() &&
      sDate.getDate() === dDate.getDate();
    if (sameDay) {
      return allDayDraft ? fmtD(sDate) : `${fmtD(sDate)} · ${fmtT(sDate)}–${fmtT(dDate)}`;
    }
    return `${fmtD(sDate)}–${fmtD(dDate)}`;
  }

  // BL-213: track clicks inside DetailPane outside editable fields for Ctrl+V / Ctrl+М paste
  let detailPaneEl: HTMLElement | undefined = $state();
  let lastClickInDetail = $state(false);
  let pasteHandledAt = 0;
  function isEditableTarget(el: EventTarget | null): boolean {
    if (!(el instanceof HTMLElement)) return false;
    return Boolean(el.closest("input, textarea, [contenteditable='true'], [contenteditable=''], .cm-editor, select"));
  }
  async function attachFromOsClipboard(targetUid: string): Promise<boolean> {
    if (!isTauriRuntime() || !platform.caps.is_desktop) return false;
    uploadingAtt = true;
    try {
      const updated = await api.attachClipboardFromOs(targetUid);
      if (updated) {
        applyDetailIfActive(targetUid, updated);
        await store.refreshAfterMutation(targetUid);
        store.showToast(isEn() ? "Attached from clipboard" : "Вложение вставлено из буфера обмена");
        return true;
      }
      return false;
    } catch (err) {
      store.showToast(isEn() ? `Clipboard error: ${err}` : `Ошибка вставки: ${err}`);
      return true;
    } finally {
      uploadingAtt = false;
    }
  }

  async function handleDetailPaste(e: ClipboardEvent) {
    const det = store.selectedDetail;
    if (!det) return;
    if (isEditableTarget(e.target)) return;
    if (Date.now() - pasteHandledAt < 120 || uploadingAtt) return;
    const items = Array.from(e.clipboardData?.items ?? []);
    const fileItems = items.filter((it) => it.kind === "file");
    const directFiles = Array.from(e.clipboardData?.files ?? []);
    const files: File[] =
      directFiles.length > 0
        ? directFiles
        : fileItems.map((it) => it.getAsFile()).filter((f): f is File => f !== null);
    if (files.length === 0) {
      // Windows Explorer CF_HDROP / Snipping Tool DIB fallback via Rust
      pasteHandledAt = Date.now();
      const ok = await attachFromOsClipboard(det.uid);
      if (ok) e.preventDefault();
      return;
    }
    pasteHandledAt = Date.now();
    e.preventDefault();
    const targetUid = det.uid;
    const MAX_BYTES = 10 * 1024 * 1024;
    let attached = 0;
    for (const f of files.slice(0, 10)) {
      if (f.size > MAX_BYTES) {
        store.showToast(isEn() ? `File "${f.name}" exceeds 10 MB limit` : `Файл «${f.name}» превышает лимит 10 МБ`);
        continue;
      }
      if (isImageAttachment(f.type, f.name)) {
        await uploadImageFile(f);
        attached += 1;
      } else {
        try {
          uploadingAtt = true;
          const b64 = await fileToBase64(f);
          const updated = await api.attachClipboardImage(targetUid, f.name || `file_${Date.now()}.bin`, b64);
          if (updated) {
            applyDetailIfActive(targetUid, updated);
            attached += 1;
          }
        } catch (err) {
          store.showToast(isEn() ? `Attachment error (${f.name}): ${err}` : `Ошибка прикрепления (${f.name}): ${err}`);
        } finally {
          uploadingAtt = false;
        }
      }
    }
    if (attached > 0) {
      await store.refreshAfterMutation(targetUid);
      store.showToast(isEn() ? `Attached files: ${attached}` : `Прикреплено файлов: ${attached}`);
    }
  }

  async function handleDetailDrop(e: DragEvent) {
    dragDepth = 0;
    dragOverAtt = false;
    const det = store.selectedDetail;
    if (!det) return;
    const files = Array.from(e.dataTransfer?.files ?? []);
    if (files.length === 0) return;
    e.preventDefault();
    const targetUid = det.uid;
    const MAX_DROP_BYTES = 10 * 1024 * 1024;
    let attached = 0;
    for (const f of files) {
      if (f.size > MAX_DROP_BYTES) {
        store.showToast(
          isEn()
            ? `File "${f.name}" exceeds the 10 MB limit`
            : `Файл «${f.name}» превышает лимит 10 МБ`,
        );
        continue;
      }
      try {
        uploadingAtt = true;
        const b64 = await fileToBase64(f);
        const fallbackName = isImageAttachment(f.type, f.name)
          ? `screenshot_${Date.now()}.png`
          : `file_${Date.now()}.bin`;
        const updated = await api.attachClipboardImage(targetUid, f.name || fallbackName, b64);
        if (updated) {
          applyDetailIfActive(targetUid, updated);
          attached += 1;
        }
      } catch (err) {
        store.showToast(isEn() ? `Attachment error (${f.name}): ${err}` : `Ошибка прикрепления (${f.name}): ${err}`);
      } finally {
        uploadingAtt = false;
      }
    }
    if (attached > 0) {
      await store.refreshAfterMutation(targetUid);
      store.showToast(isEn() ? `Attached files: ${attached}` : `Прикреплено файлов: ${attached}`);
    }
  }

  async function removeAttachmentItem(attId: string, e: MouseEvent) {
    e.stopPropagation();
    const det = store.selectedDetail;
    if (!det) return;
    const targetUid = det.uid;
    try {
      const updated = await api.deleteAttachment(targetUid, attId);
      if (updated) {
        applyDetailIfActive(targetUid, updated);
        await store.refreshAfterMutation(targetUid);
        store.showToast(isEn() ? "Attachment deleted" : "Вложение удалено");
      }
    } catch (err) {
      store.showToast(isEn() ? `Delete error: ${err}` : `Ошибка удаления: ${err}`);
    }
  }

  async function shareCloudMd() {
    const det = store.selectedDetail;
    if (!det) return;
    headerMoreOpen = false;
    footerMenuOpen = false;
    try {
      const res = await api.shareItemMarkdownCloud(det.uid);
      await navigator.clipboard?.writeText(res.url);
      store.showToast(isEn() ? "Cloud MD link copied to clipboard" : "Облачная MD-ссылка скопирована в буфер");
    } catch (e) {
      store.showToast(isEn() ? `Cloud Share error: ${e}` : `Ошибка Cloud Share: ${e}`);
    }
  }

  async function saveToObsidianVault() {
    const det = store.selectedDetail;
    if (!det) return;
    headerMoreOpen = false;
    footerMenuOpen = false;
    try {
      const rel = await api.exportItemToObsidian(det.uid);
      store.showToast(isEn() ? `Saved to Obsidian: ${rel}` : `Сохранено в Obsidian: ${rel}`);
    } catch (e) {
      store.showToast(`Obsidian: ${e}`);
    }
  }

  function prioMeta(p: string): { label: string; color: string; filled: boolean } {
    if (p === "high") return { label: isEn() ? "High" : "Высокий", color: "var(--danger)", filled: true };
    if (p === "medium") return { label: isEn() ? "Medium" : "Средний", color: "var(--warn)", filled: true };
    if (p === "low") return { label: isEn() ? "Low" : "Низкий", color: "var(--info)", filled: true };
    return { label: isEn() ? "No priority" : "Без приоритета", color: "var(--ink-muted)", filled: false };
  }

  async function handleChecklistToggle(itemUid: string, chkId: string) {
    const prevDone = store.selectedDetail?.uid === itemUid
      ? (store.selectedDetail.checklist.find((c) => c.id === chkId)?.completed ?? false)
      : false;
    store.markLocalMutation();
    const updated = await api.toggleChecklistItem(itemUid, chkId);
    const nowDone = updated?.checklist.find((c) => c.id === chkId)?.completed ?? false;
    if (!prevDone && nowDone) {
      store.playDoneSound();
    }
    applyDetailIfActive(itemUid, updated);
    store.invalidateCache();
    await Promise.all([
      store.refreshSidebar(),
      standalone ? Promise.resolve() : store.loadView(store.currentView, false, true),
    ]);
    store.scheduleAutoSync();
    if (
      updated &&
      updated.status === "open" &&
      updated.checklist.length > 0 &&
      updated.checklist.every((c) => c.completed)
    ) {
      const mode = store.appPrefs.defaults.auto_complete_on_checklist_done ?? "prompt";
      if (mode === "auto") {
        await store.toggleComplete(updated.uid);
        checklistPromptUid = null;
        store.showToast(isEn() ? "Task completed (checklist 100%)" : "Задача завершена (чек-лист 100%)");
      } else if (mode === "prompt") {
        checklistPromptUid = updated.uid;
      }
    } else if (checklistPromptUid === itemUid) {
      checklistPromptUid = null;
    }
  }
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let lastLoadedUid = "";
  let lastLoadedUpdatedAt = "";

  let notesManualHeight = $state<number | null>(
    typeof localStorage !== "undefined" && localStorage.getItem("ticklite_notes_manual_h")
      ? Math.max(64, Math.min(640, Number(localStorage.getItem("ticklite_notes_manual_h")) || 220))
      : null,
  );
  let notesCollapsed = $state(
    typeof localStorage !== "undefined" ? localStorage.getItem("ticklite_notes_collapsed") === "1" : false,
  );
  let resizingNotes = $state(false);
  let resizeStartY = 0;
  let resizeStartH = 220;
  let notesBodyEl: HTMLDivElement | undefined = $state();

  let editingChkId = $state<string | null>(null);
  let editingChkTitle = $state("");
  let dragChkId = $state<string | null>(null);
  let dragOverChkId = $state<string | null>(null);

  async function saveEditedChecklistItem(itemUid: string, chkId: string) {
    const trimmed = editingChkTitle.trim();
    editingChkId = null;
    if (!trimmed) return;
    const cur = store.selectedDetail?.uid === itemUid ? store.selectedDetail.checklist.find((c) => c.id === chkId) : null;
    if (!cur || cur.title === trimmed) return;
    store.markLocalMutation();
    const updated = await api.updateChecklistItemTitle(itemUid, chkId, trimmed);
    applyDetailIfActive(itemUid, updated);
    store.invalidateCache();
    store.scheduleAutoSync();
  }

  async function reorderChecklistByIds(itemUid: string, ids: string[]) {
    store.markLocalMutation();
    const updated = await api.reorderChecklistItems(itemUid, ids);
    applyDetailIfActive(itemUid, updated);
    store.invalidateCache();
    store.scheduleAutoSync();
  }

  async function moveChecklistItemStep(itemUid: string, chkId: string, dir: -1 | 1) {
    const list = store.selectedDetail?.checklist ?? [];
    const idx = list.findIndex((c) => c.id === chkId);
    const swap = idx + dir;
    if (idx < 0 || swap < 0 || swap >= list.length) return;
    const ids = list.map((c) => c.id);
    [ids[idx], ids[swap]] = [ids[swap], ids[idx]];
    await reorderChecklistByIds(itemUid, ids);
  }

  async function dropChecklistItem(itemUid: string, targetId: string) {
    const srcId = dragChkId;
    dragChkId = null;
    dragOverChkId = null;
    if (!srcId || srcId === targetId) return;
    const list = store.selectedDetail?.checklist ?? [];
    const fromIdx = list.findIndex((c) => c.id === srcId);
    const toIdx = list.findIndex((c) => c.id === targetId);
    if (fromIdx < 0 || toIdx < 0) return;
    const ids = list.map((c) => c.id);
    const [moved] = ids.splice(fromIdx, 1);
    ids.splice(toIdx, 0, moved);
    await reorderChecklistByIds(itemUid, ids);
  }

  const commonTimezones = [
    "",
    "UTC",
    "Europe/Moscow",
    "Europe/London",
    "Europe/Berlin",
    "Asia/Dubai",
    "Asia/Almaty",
    "Asia/Novosibirsk",
    "Asia/Tokyo",
    "America/New_York",
    "America/Los_Angeles",
  ];

  let viewMode = $derived<"edit" | "read">(store.appPrefs.detail_view_mode === "read" ? "read" : "edit");
  let sectionOrder = $derived(
    store.appPrefs.detail_section_order?.length
      ? store.appPrefs.detail_section_order
      : ["notes", "checklist", "subtasks"],
  );
  let titleLinks = $derived(extractUniqueLinks(`${titleDraft}\n${contentDraft}`).slice(0, 8));
  let projectFolderPath = $derived(titleLinks.find((l) => l.kind === "path")?.target ?? null);
  let renderedReadHtml = $derived(viewMode === "read" ? renderMarkdownReadHtml(contentDraft) : "");

  async function handleOpenLink(kind: "url" | "path", target: string) {
    try {
      await openParsedTarget(kind, target);
    } catch (e) {
      store.showToast(isEn() ? `Failed to open: ${e}` : `Не удалось открыть: ${e}`);
    }
  }

  class OpenLinkBtnWidget extends WidgetType {
    kind: "url" | "path";
    target: string;
    constructor(kind: "url" | "path", target: string) {
      super();
      this.kind = kind;
      this.target = target;
    }
    eq(other: OpenLinkBtnWidget) {
      return other.kind === this.kind && other.target === this.target;
    }
    toDOM() {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "cm-open-link-btn";
      btn.textContent = "↗";
      btn.title = isEn() ? `Open: ${this.target}` : `Открыть: ${this.target}`;
      btn.addEventListener("mousedown", (e) => {
        e.preventDefault();
        e.stopPropagation();
        void handleOpenLink(this.kind, this.target);
      });
      return btn;
    }
  }

  function buildLinkDecorations(edView: EditorView): DecorationSet {
    const ranges: Range<Decoration>[] = [];
    for (const { from, to } of edView.visibleRanges) {
      let pos = from;
      while (pos <= to) {
        const line = edView.state.doc.lineAt(pos);
        const segs = splitTextWithLinks(line.text);
        let offset = 0;
        for (const seg of segs) {
          const len = seg.text.length;
          if ((seg.kind === "url" || seg.kind === "path") && len > 0) {
            const start = line.from + offset;
            ranges.push(
              Decoration.mark({
                class: seg.kind === "url" ? "cm-ticklite-link" : "cm-ticklite-path",
                attributes: {
                  "data-link-kind": seg.kind,
                  "data-link-target": seg.target,
                  title: isEn() ? `${seg.target} (Ctrl+Click or click ↗)` : `${seg.target} (Ctrl+Click или нажмите ↗)`,
                },
              }).range(start, start + len),
            );
            ranges.push(
              Decoration.widget({
                widget: new OpenLinkBtnWidget(seg.kind, seg.target),
                side: 1,
              }).range(start + len),
            );
          }
          offset += len;
        }
        if (line.to >= to) break;
        pos = line.to + 1;
      }
    }
    return Decoration.set(ranges, true);
  }

  const linkHighlighterPlugin = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      constructor(edView: EditorView) {
        this.decorations = buildLinkDecorations(edView);
      }
      update(update: ViewUpdate) {
        if (update.docChanged || update.viewportChanged) {
          this.decorations = buildLinkDecorations(update.view);
        }
      }
    },
    { decorations: (v) => v.decorations },
  );

  function toLocalInput(iso: string | null): string {
    if (!iso) return "";
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return "";
    const pad = (n: number) => String(n).padStart(2, "0");
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }

  function ruDaysDecl(n: number): string {
    const abs = Math.abs(n) % 100;
    const mod10 = abs % 10;
    if (abs >= 11 && abs <= 14) return `${n} дней`;
    if (mod10 === 1) return `${n} день`;
    if (mod10 >= 2 && mod10 <= 4) return `${n} дня`;
    return `${n} дней`;
  }

  function formatReminderLabel(trig: string): string {
    const clean = trig.trim().replace(/^TRIGGER:/, "");
    const m = clean.match(/^(-)?P(?:(\d+)W)?(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+)S)?)?$/);
    if (!m) return clean;
    const neg = Boolean(m[1]);
    const weeks = Number(m[2] || 0);
    const days = Number(m[3] || 0) + weeks * 7;
    const hours = Number(m[4] || 0);
    const mins = Number(m[5] || 0);
    const secs = Number(m[6] || 0);
    const totalSecs = days * 86_400 + hours * 3_600 + mins * 60 + secs;
    if (totalSecs === 0) return t("onTime");
    const pad = (n: number) => String(n).padStart(2, "0");
    if (!neg && days === 0 && (hours > 0 || mins > 0)) {
      return isEn() ? `At ${pad(hours)}:${pad(mins)}` : `В ${pad(hours)}:${pad(mins)}`;
    }
    if (neg && allDayDraft && totalSecs > 0 && totalSecs % 86_400 !== 0) {
      const dayOffset = Math.ceil(totalSecs / 86_400);
      const clockTotalMin = dayOffset * 1_440 - Math.round(totalSecs / 60);
      const ch = Math.floor((((clockTotalMin % 1_440) + 1_440) % 1_440) / 60);
      const cm = ((clockTotalMin % 60) + 60) % 60;
      const clockStr = `${pad(ch)}:${pad(cm)}`;
      if (isEn()) {
        return dayOffset === 1 ? `1 day before at ${clockStr}` : `${dayOffset} days before at ${clockStr}`;
      }
      return `За ${ruDaysDecl(dayOffset)} в ${clockStr}`;
    }
    if (neg && hours === 0 && mins === 0 && secs === 0 && days > 0) {
      return isEn()
        ? (days === 1 ? "1 day before" : `${days} days before`)
        : `За ${ruDaysDecl(days)}`;
    }
    if (neg && days === 0 && mins === 0 && secs === 0 && hours > 0) {
      return isEn() ? `${hours}h before` : `За ${hours} ч`;
    }
    if (neg && days === 0 && hours === 0 && secs === 0 && mins > 0) {
      return isEn() ? `${mins}m before` : `За ${mins} мин`;
    }
    const parts: string[] = [];
    if (days > 0) parts.push(isEn() ? `${days}d` : `${days} д.`);
    if (hours > 0) parts.push(isEn() ? `${hours}h` : `${hours} ч`);
    if (mins > 0) parts.push(isEn() ? `${mins}m` : `${mins} мин`);
    if (parts.length === 0 && secs > 0) parts.push(isEn() ? `${secs}s` : `${secs} с`);
    if (neg) return isEn() ? `${parts.join(" ")} before` : `За ${parts.join(" ")}`;
    return isEn() ? `In ${parts.join(" ")}` : `Через ${parts.join(" ")}`;
  }

  function computeTriggerFireDate(trig: string): Date | null {
    const dueRaw = dueDraft ? new Date(dueDraft).toISOString() : store.selectedDetail?.due_at;
    if (!dueRaw) return null;
    const dueMs = Date.parse(dueRaw);
    if (Number.isNaN(dueMs)) return null;
    const clean = trig.trim().replace(/^TRIGGER:/, "");
    if (clean === "PT0S") return new Date(dueMs);
    const neg = clean.startsWith("-");
    const body = neg ? clean.slice(1) : clean;
    const m = body.match(/^P(?:(\d+)W)?(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+)S)?)?$/);
    if (!m) return null;
    const secs =
      Number(m[1] || 0) * 604_800 +
      Number(m[2] || 0) * 86_400 +
      Number(m[3] || 0) * 3_600 +
      Number(m[4] || 0) * 60 +
      Number(m[5] || 0);
    return new Date(dueMs + (neg ? -secs : secs) * 1000);
  }

  function isReminderInPast(trig: string): boolean {
    const fire = computeTriggerFireDate(trig);
    return fire !== null && fire.getTime() < Date.now() - 30_000;
  }

  function addCustomReminder() {
    const val = Math.max(1, Math.min(999, Math.round(Number(customRemNum) || 10)));
    const token = customRemUnit === "D" ? `-P${val}D` : `-PT${val}${customRemUnit}`;
    const trig = `TRIGGER:${token}`;
    addReminderTrigger(trig);
    const std = new Set(
      (store.appPrefs.defaults.reminder_presets ?? []).map((p) => p.replace(/^TRIGGER:/, "")),
    );
    if (!std.has(token)) {
      const prev = store.appPrefs.defaults.recent_custom_reminders ?? [];
      const nextRecent = [token, ...prev.filter((x) => x !== token)].slice(0, 3);
      void store.saveAppPrefs({
        defaults: {
          ...store.appPrefs.defaults,
          recent_custom_reminders: nextRecent,
        },
      });
    }
  }

  function removeRecentCustomReminder(token: string) {
    const prev = store.appPrefs.defaults.recent_custom_reminders ?? [];
    const nextRecent = prev.filter((x) => x !== token);
    void store.saveAppPrefs({
      defaults: {
        ...store.appPrefs.defaults,
        recent_custom_reminders: nextRecent,
      },
    });
  }

  function hasUsefulNlp(p: ParsedQuickAdd | null): boolean {
    if (!p) return false;
    return Boolean(
      (store.appPrefs.smart_recognition.parse_date && (p.due_at || p.repeat_rrule)) ||
        (store.appPrefs.smart_recognition.parse_tags && p.tags.length > 0) ||
        p.priority !== "none",
    );
  }

  function handleTitleInput() {
    autoResizeTitle();
    scheduleSave(["title"]);
    titleNlpDismissed = false;
    clearTimeout(titleNlpTimer);
    const recog = store.appPrefs.smart_recognition;
    if (!recog.parse_date && !recog.parse_tags) {
      titleNlpPreview = null;
      return;
    }
    const raw = titleDraft.trim();
    if (!raw) {
      titleNlpPreview = null;
      return;
    }
    titleNlpTimer = setTimeout(async () => {
      try {
        const parsed = await api.previewQuickAdd(raw);
        titleNlpPreview = hasUsefulNlp(parsed) ? parsed : null;
      } catch {
        titleNlpPreview = null;
      }
    }, 240);
  }

  async function applyTitleNlp() {
    const det = store.selectedDetail;
    const p = titleNlpPreview;
    if (!det || !p) return;
    clearTimeout(saveTimer);
    const recog = store.appPrefs.smart_recognition;
    let nextTitle = titleDraft.trim();
    if (recog.parse_date && recog.strip_date_text && p.matched_text) {
      nextTitle = nextTitle.replace(p.matched_text, "").replace(/\s{2,}/g, " ").trim();
    }
    if (recog.parse_tags && recog.strip_tag_text && p.tags.length > 0) {
      for (const tg of p.tags) {
        nextTitle = nextTitle.replace(new RegExp(`#${tg}\\b`, "gi"), "").trim();
      }
    }
    if (!nextTitle) nextTitle = p.clean_title || det.title;
    titleDraft = nextTitle;

    let nextTags = [...det.tags];
    if (recog.parse_tags && p.tags.length > 0) {
      for (const tg of p.tags) {
        if (!nextTags.some((x) => x.toLowerCase() === tg.toLowerCase())) {
          nextTags.push(tg);
        }
      }
    }
    const nextDue = recog.parse_date && p.due_at ? p.due_at : parseLocalDraftToIso(dueDraft, allDayDraft) ?? det.due_at;
    const nextAllDay = recog.parse_date && p.due_at ? p.all_day : allDayDraft;
    const nextPrio = p.priority !== "none" ? p.priority : priorityDraft;
    const nextRepeat = recog.parse_date && p.repeat_rrule ? p.repeat_rrule : repeatDraft;
    if (nextDue) {
      dueDraft = toLocalInput(nextDue);
      if (startDraft && Date.parse(nextDue) - Date.parse(startDraft) > 12 * 3_600_000) {
        startDraft = dueDraft;
      }
    }
    allDayDraft = Boolean(nextAllDay);
    repeatDraft = nextRepeat ?? null;
    priorityDraft = nextPrio;
    titleNlpPreview = null;

    const base = store.selectedDetail ?? det;
    const targetUid = base.uid;
    store.markLocalMutation();
    const updated = await api.upsertItem({
      uid: targetUid,
      kind: base.kind,
      title: nextTitle,
      desc: base.desc,
      content: dirtyFields.has("content") ? contentDraft : (base.content ?? ""),
      list_uid: base.list_uid,
      section_uid: base.section_uid,
      parent_uid: base.parent_uid,
      priority: nextPrio,
      pinned: base.pinned,
      tags: nextTags,
      start_at: parseLocalDraftToIso(startDraft, Boolean(nextAllDay)) ?? nextDue,
      due_at: nextDue,
      all_day: Boolean(nextAllDay),
      timezone: timezoneDraft.trim() || null,
      repeat_rrule: nextRepeat,
      reminders: [...remindersDraft],
    });
    if (updated?.uid) {
      store.removeFailedDetachedSave(updated.uid);
    }
    if (store.selectedUid === targetUid && updated?.uid === targetUid) {
      dirtyFields.clear();
      dirtyUid = null;
      saveErrorMsg = null;
      saveStatus = "idle";
      lastLoadedUpdatedAt = updated.updated_at ?? "";
      lastBaseDetail = updated;
      store.selectedDetail = updated;
    }
    await store.refreshAfterMutation(targetUid);
    store.showToast(isEn() ? "Date/tags from title applied" : "Дата/метки из заголовка применены");
  }

  function createEditorState(initialText: string) {
    return EditorState.create({
      doc: initialText,
      extensions: [
        basicSetup,
        markdown(),
        ...precisionEditorExtensions,
        EditorView.lineWrapping,
        linkHighlighterPlugin,
        EditorView.domEventHandlers({
          mousedown: (event) => {
            if (!(event.ctrlKey || event.metaKey)) return false;
            const el = (event.target as Element | null)?.closest("[data-link-target]");
            if (!el) return false;
            const kind = el.getAttribute("data-link-kind") === "path" ? "path" : "url";
            const target = el.getAttribute("data-link-target") ?? "";
            if (!target) return false;
            event.preventDefault();
            void handleOpenLink(kind, target);
            return true;
          },
        }),
        EditorView.updateListener.of((u) => {
          if (u.docChanged && store.selectedDetail) {
            const text = u.state.doc.toString();
            contentDraft = text;
            scheduleSave(["content"]);
          }
        }),
      ],
    });
  }

  function mountEditor(initialText: string) {
    if (!editorHost) return;
    if (view && view.dom.parentElement === editorHost) {
      if (view.state.doc.toString() !== initialText) {
        view.setState(createEditorState(initialText));
      }
      return;
    }
    if (view) {
      view.destroy();
      view = undefined;
    }
    view = new EditorView({ state: createEditorState(initialText), parent: editorHost });
  }

  let showCompletedInCard = $derived(
    standalone
      ? Boolean(store.appPrefs.show_completed_global)
      : Boolean(store.viewPrefs.show_completed),
  );

  $effect(() => {
    if (!isFullscreen) return;
    return store.pushBackHandler(() => {
      if (!isFullscreen) return false;
      isFullscreen = false;
      return true;
    });
  });

  async function toggleViewMode() {
    const next = viewMode === "edit" ? "read" : "edit";
    if (next === "read") {
      await flushPendingSave();
      if (view) {
        view.destroy();
        view = undefined;
      }
    }
    await store.saveAppPrefs({ detail_view_mode: next });
    if (next === "edit") {
      await tick();
      mountEditor(contentDraft);
      view?.focus();
    }
  }

  function toggleNotesCollapsed() {
    notesCollapsed = !notesCollapsed;
    if (typeof localStorage !== "undefined") {
      localStorage.setItem("ticklite_notes_collapsed", notesCollapsed ? "1" : "0");
    }
  }

  function startNotesResize(e: PointerEvent) {
    e.preventDefault();
    resizingNotes = true;
    resizeStartY = e.clientY;
    resizeStartH = notesManualHeight ?? Math.max(64, Math.min(480, notesBodyEl?.getBoundingClientRect().height || 180));
  }

  function resetNotesAutoHeight() {
    notesManualHeight = null;
    if (typeof localStorage !== "undefined") {
      localStorage.removeItem("ticklite_notes_manual_h");
    }
  }

  function onWindowPointerMove(e: PointerEvent) {
    if (!resizingNotes) return;
    notesManualHeight = Math.max(64, Math.min(640, resizeStartH + (e.clientY - resizeStartY)));
  }

  function onWindowPointerUp() {
    if (!resizingNotes) return;
    resizingNotes = false;
    if (typeof localStorage !== "undefined" && notesManualHeight !== null) {
      localStorage.setItem("ticklite_notes_manual_h", String(Math.round(notesManualHeight)));
    }
  }

  function handleReadViewClick(e: MouseEvent) {
    const target = e.target as HTMLElement | null;
    if (!target) return;
    // BL-176: Fenced code/text card Copy & Collapse/Expand buttons
    const codeToggleBtn = target.closest("button.md-code-toggle") as HTMLButtonElement | null;
    if (codeToggleBtn) {
      e.preventDefault();
      e.stopPropagation();
      const card = codeToggleBtn.closest(".md-code-card");
      if (card) {
        const collapsed = card.classList.toggle("is-collapsed");
        codeToggleBtn.setAttribute("aria-expanded", collapsed ? "false" : "true");
      }
      return;
    }
    const codeCopyBtn = target.closest("button.md-code-copy") as HTMLButtonElement | null;
    if (codeCopyBtn) {
      e.preventDefault();
      e.stopPropagation();
      const card = codeCopyBtn.closest(".md-code-card");
      const rawText = card?.querySelector("pre code")?.textContent ?? "";
      void navigator.clipboard?.writeText(rawText).then(() => {
        const lbl = codeCopyBtn.querySelector(".md-code-copy-lbl");
        if (lbl) {
          const prev = lbl.textContent ?? "Copy";
          lbl.textContent = "✓";
          setTimeout(() => {
            lbl.textContent = prev;
          }, 1200);
        }
        store.showToast(isEn() ? "Copied to clipboard" : "Скопировано в буфер");
      }).catch((err) => {
        store.showToast(isEn() ? `Copy failed: ${err}` : `Ошибка копирования: ${err}`);
      });
      return;
    }
    const copyBtn = target.closest("button.md-copy-link[data-copy-target]") as HTMLButtonElement | null;
    if (copyBtn) {
      e.preventDefault();
      e.stopPropagation();
      const val = copyBtn.getAttribute("data-copy-target") ?? "";
      if (val) void copyLinkTarget(val, e);
      return;
    }
    const chk = target.closest("input.md-task-chk[data-md-line]") as HTMLInputElement | null;
    if (chk) {
      const idx = Number(chk.getAttribute("data-md-line"));
      if (!Number.isNaN(idx)) {
        const nextMd = toggleCheckboxOnLine(contentDraft, idx);
        contentDraft = nextMd;
        if (view) {
          view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: nextMd } });
        }
        scheduleSave(["content"]);
      }
      return;
    }
    const anchor = target.closest("a[data-link-target]") as HTMLAnchorElement | null;
    if (anchor) {
      e.preventDefault();
      const kind = anchor.getAttribute("data-link-kind") === "path" ? "path" : "url";
      const linkTarget = anchor.getAttribute("data-link-target") ?? "";
      if (linkTarget) void handleOpenLink(kind, linkTarget);
    }
  }

  function handleReadViewDblClick(e: MouseEvent) {
    const target = e.target as HTMLElement | null;
    if (target?.closest("input, a, button, .md-copy-link, .md-code-btn, .md-code-hdr, .md-code-body, .md-pre, .md-task-chk, .md-task-lbl")) return;
    e.stopPropagation();
    // BL-168: Native browser double-click selects a word BEFORE dblclick fires,
    // so never block edit toggle on non-empty selection inside paragraphs/empty placeholders.
    window.getSelection()?.removeAllRanges();
    void toggleViewMode();
  }

  function handleEditViewDblClick(e: MouseEvent) {
    if (viewMode !== "edit") return;
    const target = e.target as HTMLElement | null;
    if (target?.closest("input, a, button, .cm-gutter, .cm-line, .md-read-view")) return;
    const selText = window.getSelection()?.toString().trim() ?? "";
    if (selText.length > 0) return;
    void toggleViewMode();
  }

  async function toggleActivity() {
    activityOpen = !activityOpen;
    const det = store.selectedDetail;
    if (activityOpen && det) {
      try {
        activityList = await api.listItemActivity(det.uid, 30);
      } catch {
        activityList = [];
      }
    }
  }

  $effect(() => {
    const det = store.selectedDetail;
    const nextUpd = det?.updated_at ?? "";
    if (det && (det.uid !== lastLoadedUid || nextUpd !== lastLoadedUpdatedAt)) {
      const uidChanged = det.uid !== lastLoadedUid;
      if (uidChanged && dirtyFields.size > 0 && lastBaseDetail && dirtyUid === lastBaseDetail.uid) {
        clearTimeout(saveTimer);
        saveTimer = undefined;
        void flushDetachedSnapshot(lastBaseDetail, new Set(dirtyFields), snapshotDrafts());
        dirtyFields.clear();
        dirtyUid = null;
        saveErrorMsg = null;
        saveStatus = "idle";
      }
      lastLoadedUid = det.uid;
      lastLoadedUpdatedAt = nextUpd;
      lastBaseDetail = det;
      recordHistoryEntry(det.uid, det.title);

      if (uidChanged || (!dirtyFields.has("title") && document.activeElement !== titleInputEl)) {
        titleDraft = det.title;
        void tick().then(autoResizeTitle);
      }
      if (uidChanged || !dirtyFields.has("priority")) priorityDraft = det.priority;
      if (uidChanged || !dirtyFields.has("start_at")) startDraft = toLocalInput(det.start_at);
      if (uidChanged || !dirtyFields.has("due_at")) dueDraft = toLocalInput(det.due_at);
      if (uidChanged || !dirtyFields.has("all_day")) allDayDraft = Boolean(det.all_day);
      if (uidChanged || !dirtyFields.has("timezone")) timezoneDraft = det.timezone ?? "";
      if (uidChanged || !dirtyFields.has("reminders")) remindersDraft = [...(det.reminders ?? [])];
      if (uidChanged || !dirtyFields.has("repeat_rrule")) repeatDraft = det.repeat_rrule ?? null;
      const nextBody = det.content ?? det.desc ?? "";
      if (uidChanged) {
        chkRemEditId = null;
        remPickerOpen = false;
        editingReminder = null;
        recPickerOpen = false;
        titleNlpPreview = null;
        titleNlpDismissed = false;
        saveErrorMsg = null;
        saveStatus = "idle";
        activityList = [];
        contentDraft = nextBody;
        // BL-184: Lazy-mount CodeMirror 6 ONLY in Edit mode (0 hidden EditorView instances in Read mode)
        if (viewMode === "edit") {
          mountEditor(nextBody);
        } else if (view) {
          view.destroy();
          view = undefined;
        }
      } else if (!dirtyFields.has("content")) {
        contentDraft = nextBody;
        if (viewMode === "edit" && view) {
          const curDoc = view.state.doc.toString();
          if (curDoc !== nextBody) {
            if (view.hasFocus) {
              const sel = view.state.selection.main;
              const maxPos = nextBody.length;
              view.dispatch({
                changes: { from: 0, to: curDoc.length, insert: nextBody },
                selection: {
                  anchor: Math.min(sel.anchor, maxPos),
                  head: Math.min(sel.head, maxPos),
                },
              });
            } else {
              mountEditor(nextBody);
            }
          }
        }
      }
      if (activityOpen) {
        api.listItemActivity(det.uid, 30).then((a) => (activityList = a)).catch(() => {});
      }
      // BL-134: Always auto-fetch image attachment previews if not yet loaded (including VPS-synced blobs)
      for (const att of det.attachments ?? []) {
        const key = `${det.uid}:${att.id}`;
        if (!isImageAttachment(att.file_type, att.file_name)) continue;
        if (previewLoaded.has(key) && previewUrls[att.id]) continue;
        if (!previewLoaded.has(key)) {
          previewLoaded.set(key, att.id);
          while (previewLoaded.size > PREVIEW_CACHE_MAX) {
            const oldest = previewLoaded.entries().next().value as [string, string] | undefined;
            if (!oldest) break;
            previewLoaded.delete(oldest[0]);
            if (oldest[1] in previewUrls) {
              const nextUrls = { ...previewUrls };
              delete nextUrls[oldest[1]];
              previewUrls = nextUrls;
            }
          }
          void api.getAttachmentPreview(det.uid, att.id).then((url) => {
            if (url) {
              previewUrls = { ...previewUrls, [att.id]: url };
            } else {
              previewLoaded.delete(key);
            }
          }).catch(() => {
            previewLoaded.delete(key);
          });
        }
      }
    } else if (!det && view) {
      if (dirtyFields.size > 0 && lastBaseDetail && dirtyUid === lastBaseDetail.uid) {
        clearTimeout(saveTimer);
        saveTimer = undefined;
        void flushDetachedSnapshot(lastBaseDetail, new Set(dirtyFields), snapshotDrafts());
        dirtyFields.clear();
        dirtyUid = null;
      }
      lastLoadedUid = "";
      lastLoadedUpdatedAt = "";
      lastBaseDetail = null;
      saveErrorMsg = null;
      saveStatus = "idle";
      activityList = [];
      contentDraft = "";
      view.destroy();
      view = undefined;
    }
  });

  $effect(() => {
    if (!headerMoreOpen) return;
    return store.pushBackHandler(() => {
      if (!headerMoreOpen) return false;
      headerMoreOpen = false;
      return true;
    });
  });

  $effect(() => {
    if (!linkParentOpen) return;
    return store.pushBackHandler(() => {
      if (!linkParentOpen) return false;
      linkParentOpen = false;
      return true;
    });
  });

  $effect(() => {
    if (!prioMenuOpen) return;
    return store.pushBackHandler(() => {
      if (!prioMenuOpen) return false;
      prioMenuOpen = false;
      return true;
    });
  });

  $effect(() => {
    if (!remPickerOpen) {
      editingReminder = null;
      return;
    }
    return store.pushBackHandler(() => {
      if (!remPickerOpen) return false;
      remPickerOpen = false;
      editingReminder = null;
      return true;
    });
  });

  $effect(() => {
    if (!recPickerOpen) return;
    return store.pushBackHandler(() => {
      if (!recPickerOpen) return false;
      recPickerOpen = false;
      return true;
    });
  });

  $effect(() => {
    if (!metaPicker) return;
    return store.pushBackHandler(() => {
      if (!metaPicker) return false;
      metaPicker = null;
      return true;
    });
  });

  $effect(() => {
    const host = editorHost;
    const mode = viewMode;
    void sectionOrder;
    if (mode !== "edit" || !host || !store.selectedDetail) {
      if (view) {
        view.destroy();
        view = undefined;
      }
      return;
    }
    if (!view || view.dom.parentElement !== host) {
      mountEditor(contentDraft);
    }
  });

  function durationLabel(): string | null {
    if (!startDraft || !dueDraft) return null;
    const s = Date.parse(startDraft);
    const e = Date.parse(dueDraft);
    if (Number.isNaN(s) || Number.isNaN(e) || e <= s) return null;
    const mins = Math.round((e - s) / 60_000);
    const ms = isEn() ? "m" : "м";
    const hs = isEn() ? "h" : "ч";
    if (mins < 60) return `${mins}${ms}`;
    const h = Math.floor(mins / 60);
    const m = mins % 60;
    return m > 0 ? `${h}${hs} ${m}${ms}` : `${h}${hs}`;
  }

  function addReminderTrigger(trig: string) {
    if (isReminderInPast(trig)) {
      const fire = computeTriggerFireDate(trig);
      const when = fire ? fire.toLocaleString(localeCode(), { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" }) : "";
      store.showToast(
        isEn()
          ? (when ? `Cannot set reminder in the past (${when})` : "Cannot set reminder in the past")
          : (when ? `Нельзя поставить напоминание в прошлом (${when})` : "Нельзя поставить напоминание в прошлом"),
      );
      return;
    }
    const replaceTarget = editingReminder;
    editingReminder = null;
    remPickerOpen = false;
    if (replaceTarget !== null) {
      if (replaceTarget === trig) return;
      const next = remindersDraft
        .map((r) => (r === replaceTarget ? trig : r))
        .filter((r, idx, arr) => arr.indexOf(r) === idx);
      remindersDraft = next;
      scheduleSave(["reminders"]);
      return;
    }
    if (remindersDraft.includes(trig)) return;
    remindersDraft = [...remindersDraft, trig];
    scheduleSave(["reminders"]);
  }

  function removeReminderTrigger(trig: string) {
    if (editingReminder === trig) {
      editingReminder = null;
      remPickerOpen = false;
    }
    remindersDraft = remindersDraft.filter((r) => r !== trig);
    scheduleSave(["reminders"]);
  }

  async function saveChecklistReminder(chkId: string) {
    const det = store.selectedDetail;
    if (!det) return;
    const targetUid = det.uid;
    const iso = chkRemDraft ? new Date(chkRemDraft).toISOString() : null;
    chkRemEditId = null;
    const updated = await api.setChecklistReminder(targetUid, chkId, iso);
    if (applyDetailIfActive(targetUid, updated)) {
      const act = await api.listItemActivity(targetUid, 30);
      if (store.selectedUid === targetUid) activityList = act;
    }
    store.showToast(isEn() ? (iso ? "Checklist reminder set" : "Reminder removed") : (iso ? "Напоминание чек-листа установлено" : "Напоминание снято"));
  }

  async function openAtt(attId: string) {
    const det = store.selectedDetail;
    if (!det) return;
    try {
      await api.openAttachment(det.uid, attId);
    } catch (e) {
      store.showToast(`${e}`);
    }
  }

  async function openAttClick(att: { id: string; file_name: string | null; file_type: string }) {
    const det = store.selectedDetail;
    if (!det) return;
    if (isImageAttachment(att.file_type, att.file_name)) {
      const thumb = previewUrls[att.id] ?? null;
      lightboxAtt = { attId: att.id, name: att.file_name ?? att.id, src: thumb, loading: true, zoomed: false };
      try {
        const full = await api.readAttachmentDataUrl(det.uid, att.id);
        if (lightboxAtt && lightboxAtt.attId === att.id) {
          lightboxAtt = { ...lightboxAtt, src: full ?? thumb, loading: false };
        }
      } catch (e) {
        if (lightboxAtt && lightboxAtt.attId === att.id) {
          lightboxAtt = { ...lightboxAtt, loading: false };
        }
        store.showToast(`${e}`);
      }
      return;
    }
    await openAtt(att.id);
  }

  async function saveAttCopy(attId: string, e?: MouseEvent) {
    e?.stopPropagation();
    const det = store.selectedDetail;
    if (!det) return;
    try {
      const savedPath = await api.saveAttachmentCopy(det.uid, attId);
      if (savedPath) {
        store.showToast(isEn() ? `Saved: ${savedPath}` : `Сохранено: ${savedPath}`);
      }
    } catch (err) {
      store.showToast(isEn() ? `Save error: ${err}` : `Ошибка сохранения: ${err}`);
    }
  }

  $effect(() => {
    const unreg = store.registerBeforeSyncFlush(() => flushPendingSave());
    const onVis = () => {
      if (document.visibilityState === "hidden") void flushPendingSave();
    };
    const onHide = () => {
      void flushPendingSave();
    };
    document.addEventListener("visibilitychange", onVis);
    window.addEventListener("pagehide", onHide);
    return () => {
      unreg();
      document.removeEventListener("visibilitychange", onVis);
      window.removeEventListener("pagehide", onHide);
    };
  });

  $effect(() => {
    if (!lightboxAtt) return;
    return store.pushBackHandler(() => {
      lightboxAtt = null;
      return true;
    });
  });

  function snapshotDrafts(): DraftSnapshot {
    return {
      title: titleDraft,
      content: view?.state.doc.toString() ?? contentDraft,
      priority: priorityDraft,
      startDraft,
      dueDraft,
      allDayDraft,
      timezone: timezoneDraft,
      repeatDraft,
      reminders: [...remindersDraft],
    };
  }

  function buildPayloadFromDrafts(
    base: ItemDetailDto,
    fields: Set<DirtyField>,
    drafts: DraftSnapshot,
  ): Parameters<typeof api.upsertItem>[0] {
    const effectiveAllDay = fields.has("all_day") ? drafts.allDayDraft : base.all_day;
    return {
      uid: base.uid,
      kind: base.kind,
      title: fields.has("title") ? drafts.title.trim() || base.title : base.title,
      desc: base.desc,
      content: fields.has("content") ? drafts.content : (base.content ?? ""),
      list_uid: base.list_uid,
      section_uid: base.section_uid,
      parent_uid: base.parent_uid,
      priority: fields.has("priority") ? drafts.priority : base.priority,
      pinned: base.pinned,
      tags: base.tags,
      start_at: fields.has("start_at") ? parseLocalDraftToIso(drafts.startDraft, effectiveAllDay) : base.start_at,
      due_at: fields.has("due_at") ? parseLocalDraftToIso(drafts.dueDraft, effectiveAllDay) : base.due_at,
      all_day: effectiveAllDay,
      timezone: fields.has("timezone") ? drafts.timezone.trim() || null : base.timezone,
      repeat_rrule: fields.has("repeat_rrule") ? drafts.repeatDraft : base.repeat_rrule,
      reminders: fields.has("reminders") ? [...drafts.reminders] : [...(base.reminders ?? [])],
    };
  }

  async function flushDetachedSnapshot(
    base: ItemDetailDto,
    fields: Set<DirtyField>,
    drafts: DraftSnapshot,
  ) {
    const payload = buildPayloadFromDrafts(base, fields, drafts);
    try {
      const contentOnly = fields.size === 1 && fields.has("content");
      store.markLocalMutation();
      await api.upsertItem(payload);
      store.removeFailedDetachedSave(base.uid);
      store.invalidateCache();
      if (!contentOnly) {
        await Promise.all([
          store.refreshSidebar(),
          standalone ? Promise.resolve() : store.loadView(store.currentView, false, true),
        ]);
      }
      store.scheduleAutoSync();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      store.recordFailedDetachedSave({
        uid: base.uid,
        title: base.title,
        error: msg,
        payload,
        fields: Array.from(fields),
        drafts,
      });
      store.showToast(isEn() ? `Save failed for "${base.title}": ${msg}` : `Ошибка сохранения «${base.title}»: ${msg}`);
    }
  }

  $effect(() => {
    const req = store.restoreDraftRequest;
    if (!req || store.selectedDetail?.uid !== req.uid) return;
    store.restoreDraftRequest = null;
    titleDraft = req.drafts.title;
    contentDraft = req.drafts.content;
    priorityDraft = req.drafts.priority;
    startDraft = req.drafts.startDraft;
    dueDraft = req.drafts.dueDraft;
    allDayDraft = req.drafts.allDayDraft;
    timezoneDraft = req.drafts.timezone;
    repeatDraft = req.drafts.repeatDraft;
    remindersDraft = [...req.drafts.reminders];
    dirtyUid = req.uid;
    dirtyFields.clear();
    for (const f of req.fields) dirtyFields.add(f as DirtyField);
    lastBaseDetail = store.selectedDetail;
    saveErrorMsg = req.error;
    saveStatus = "error";
    if (viewMode === "edit") {
      mountEditor(req.drafts.content);
    }
  });

  async function flushPendingSave() {
    clearTimeout(saveTimer);
    saveTimer = undefined;
    if (dirtyFields.size === 0 || !dirtyUid) return;
    if (savingInFlight) {
      pendingFlushAgain = true;
      return;
    }
    const base = store.selectedDetail?.uid === dirtyUid ? store.selectedDetail : lastBaseDetail?.uid === dirtyUid ? lastBaseDetail : null;
    if (!base) return;
    const sentFields = new Set(dirtyFields);
    const sentGen = editGen;
    const sentDrafts = snapshotDrafts();
    const payload = buildPayloadFromDrafts(base, sentFields, sentDrafts);
    const contentOnly = sentFields.size === 1 && sentFields.has("content");
    savingInFlight = true;
    saveStatus = "saving";
    try {
      store.markLocalMutation();
      const updated = await api.upsertItem(payload);
      store.removeFailedDetachedSave(updated.uid);
      lastBaseDetail = updated;
      if (sentGen === editGen && dirtyUid === updated.uid) {
        dirtyFields.clear();
        dirtyUid = null;
        saveErrorMsg = null;
        saveStatus = "idle";
      } else if (dirtyUid === updated.uid) {
        pendingFlushAgain = true;
      }
      if (store.selectedUid === updated.uid && store.selectedDetail?.uid === updated.uid) {
        lastLoadedUpdatedAt = updated.updated_at ?? "";
        if (sentGen === editGen) {
          applyDetailIfActive(updated.uid, updated);
        }
        if (activityOpen) {
          const act = await api.listItemActivity(updated.uid, 30);
          if (store.selectedUid === updated.uid) activityList = act;
        }
      }
      store.invalidateCache();
      if (!contentOnly) {
        await Promise.all([
          store.refreshSidebar(),
          standalone ? Promise.resolve() : store.loadView(store.currentView, false, true),
        ]);
      }
      store.scheduleAutoSync();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      if (store.selectedUid === base.uid) {
        saveErrorMsg = msg;
        saveStatus = "error";
      } else {
        store.recordFailedDetachedSave({
          uid: base.uid,
          title: base.title,
          error: msg,
          payload,
          fields: Array.from(sentFields),
          drafts: sentDrafts,
        });
      }
    } finally {
      savingInFlight = false;
      if (pendingFlushAgain && dirtyFields.size > 0 && dirtyUid && !saveErrorMsg) {
        pendingFlushAgain = false;
        void flushPendingSave();
      }
    }
  }

  function scheduleSave(fields: DirtyField[] = ["content"]) {
    const det = store.selectedDetail;
    if (!det) return;
    if (dirtyUid && dirtyUid !== det.uid && dirtyFields.size > 0 && lastBaseDetail?.uid === dirtyUid) {
      void flushDetachedSnapshot(lastBaseDetail, new Set(dirtyFields), snapshotDrafts());
      dirtyFields.clear();
    }
    dirtyUid = det.uid;
    lastBaseDetail = det;
    for (const f of fields) dirtyFields.add(f);
    editGen += 1;
    saveErrorMsg = null;
    if (saveStatus === "error") saveStatus = "idle";
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      void flushPendingSave();
    }, 350);
  }

  async function addCheck(e: Event) {
    e.preventDefault();
    const det = store.selectedDetail;
    const t = newCheckTitle.trim();
    if (!det || !t) return;
    const targetUid = det.uid;
    newCheckTitle = "";
    store.markLocalMutation();
    const updated = await api.addChecklistItem(targetUid, t);
    applyDetailIfActive(targetUid, updated);
    store.invalidateCache();
    await Promise.all([
      store.refreshSidebar(),
      standalone ? Promise.resolve() : store.loadView(store.currentView, false, true),
    ]);
    store.scheduleAutoSync();
  }

  async function addSubtask(e: Event) {
    e.preventDefault();
    const det = store.selectedDetail;
    const t = newSubTitle.trim();
    if (!det || !t) return;
    const assignWeek = pendingSubtaskForWeek;
    pendingSubtaskForWeek = false;
    newSubTitle = "";
    const created = await api.createSubtask(det.uid, t);
    if (assignWeek && created?.uid) {
      await api.moveItemJediBox(created.uid, "can_week");
    }
    await store.refreshAfterMutation(det.uid);
  }

  async function attachFile() {
    const det = store.selectedDetail;
    if (!det || !isTauriRuntime()) {
      store.showToast(isEn() ? "File picker is available in the TickLite app" : "Выбор вложений доступен в приложении TickLite");
      return;
    }
    const picked = await openDialog({ multiple: false });
    if (typeof picked === "string" && picked) {
      uploadingAtt = true;
      store.showToast(isEn() ? "Uploading attachment…" : "Загрузка вложения…");
      try {
        const targetUid = det.uid;
        const updated = await api.attachFileToItem(targetUid, picked);
        applyDetailIfActive(targetUid, updated);
        await store.refreshAfterMutation(targetUid);
        store.showToast(isEn() ? "File attached" : "Файл прикреплён");
      } catch (e) {
        store.showToast(isEn() ? `Attachment error: ${e}` : `Ошибка прикрепления: ${e}`);
      } finally {
        uploadingAtt = false;
      }
    }
  }

  async function exportCurrentMd(copyOnly = false) {
    const det = store.selectedDetail;
    if (!det) return;
    headerMoreOpen = false;
    footerMenuOpen = false;
    try {
      if (copyOnly || !isTauriRuntime()) {
        const md = await api.exportItemMarkdown(det.uid);
        await navigator.clipboard?.writeText(md);
        store.showToast(isEn() ? "Task Markdown copied" : "Markdown задачи скопирован");
      } else {
        const safe = det.title.replace(/[\\/:*?"<>|]+/g, "_").slice(0, 48) || "task";
        const defDir = store.appPrefs.obsidian?.default_md_export_dir?.trim();
        let targetPath: string | null = null;
        if (defDir) {
          targetPath = `${defDir.replace(/[\\/]+$/, "")}\\${safe}.md`;
        } else {
          targetPath = await saveDialog({
            defaultPath: `${safe}.md`,
            filters: [{ name: "Markdown", extensions: ["md"] }],
          });
        }
        if (!targetPath) return;
        await api.exportItemMarkdown(det.uid, targetPath);
        store.showToast(isEn() ? `Saved to ${targetPath}` : `Сохранено в ${targetPath}`);
      }
    } catch (e) {
      store.showToast(isEn() ? `Markdown export error: ${e}` : `Ошибка экспорта MD: ${e}`);
    }
  }

  function overdueBadge(iso: string | null, allDay: boolean, status?: string): { text: string; overdue: boolean } | null {
    if (!iso) return null;
    const res = formatDueBadgeText(iso, allDay, store.appPrefs.date_time, status);
    return res.text ? { ...res, overdue: isTaskOverdue(iso, allDay, status) } : null;
  }

  onDestroy(() => {
    clearTimeout(saveTimer);
    clearTimeout(titleNlpTimer);
    if (dirtyFields.size > 0 && lastBaseDetail && dirtyUid === lastBaseDetail.uid) {
      void flushDetachedSnapshot(lastBaseDetail, new Set(dirtyFields), snapshotDrafts());
      dirtyFields.clear();
      dirtyUid = null;
    }
    view?.destroy();
  });
</script>

<svelte:window
  onpointermove={onWindowPointerMove}
  onpointerup={onWindowPointerUp}
  onpointerdown={(e) => {
    lastClickInDetail = Boolean(detailPaneEl && e.target instanceof Node && detailPaneEl.contains(e.target));
  }}
  onpaste={(e) => {
    if (
      !store.selectedDetail ||
      !(lastClickInDetail || Boolean(detailPaneEl && detailPaneEl.contains(document.activeElement))) ||
      isEditableTarget(e.target)
    ) return;
    void handleDetailPaste(e);
  }}
  onmouseup={(e) => {
    if (e.button === 3 && canGoBack()) { e.preventDefault(); goHistory(-1); }
    else if (e.button === 4 && canGoForward()) { e.preventDefault(); goHistory(1); }
  }}
  onkeydown={(e) => {
    const kLow = e.key.toLowerCase();
    if (
      store.selectedDetail &&
      (e.ctrlKey || e.metaKey) &&
      !e.altKey &&
      (e.code === "KeyV" || kLow === "v" || kLow === "м") &&
      (lastClickInDetail || (detailPaneEl && detailPaneEl.contains(document.activeElement))) &&
      !isEditableTarget(e.target) &&
      !isEditableTarget(document.activeElement)
    ) {
      // Fallback for Windows Explorer CF_HDROP / bitmap when WebView paste yields no files
      const targetUid = store.selectedDetail.uid;
      setTimeout(() => {
        if (Date.now() - pasteHandledAt > 120 && !uploadingAtt) {
          void attachFromOsClipboard(targetUid);
        }
      }, 60);
      return;
    }
    if (e.key === "Escape" && projHintOpen) {
      e.preventDefault();
      projHintOpen = false;
      return;
    }
    if (e.key === "Escape" && lightboxAtt) {
      e.preventDefault();
      lightboxAtt = null;
      return;
    }
    if (e.key === "Escape" && compactOverlay && onCloseOverlay) {
      onCloseOverlay();
      return;
    }
    if (e.key === "Escape" && isFullscreen) {
      e.preventDefault();
      isFullscreen = false;
      return;
    }
    if (e.altKey && e.key === "ArrowLeft") {
      if (canGoBack()) {
        e.preventDefault();
        goHistory(-1);
        return;
      }
      const pUid = immediateParentUid();
      if (pUid) {
        e.preventDefault();
        navigateToItem(pUid);
        return;
      }
    }
    if (e.altKey && e.key === "ArrowRight") {
      if (canGoForward()) {
        e.preventDefault();
        goHistory(1);
        return;
      }
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "e" && store.selectedDetail) {
      e.preventDefault();
      void toggleViewMode();
    }
  }}
/>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<section
  bind:this={detailPaneEl}
  tabindex="-1"
  class="detail-pane"
  class:standalone
  class:fullscreen={isFullscreen}
  class:compact-beside-ai={compactBesideAi}
  class:compact-overlay={compactOverlay}
  class:dialog-mode={compactOverlay && dialogMode}
  class:has-mobile-toolbar={toolbarOpen && viewMode === "edit" && !platform.caps.is_desktop}
  class:drag-att={dragOverAtt}
  style={compactOverlay && dialogMode && sheetDragOffset > 0 ? `transform: translateY(${sheetDragOffset}px); outline: none;` : "outline: none;"}
  ondragenter={(e) => {
    if (e.dataTransfer?.types?.includes("Files")) {
      e.preventDefault();
      dragDepth += 1;
      dragOverAtt = true;
    }
  }}
  ondragover={(e) => {
    if (e.dataTransfer?.types?.includes("Files")) {
      e.preventDefault();
      dragOverAtt = true;
    }
  }}
  ondragleave={() => {
    dragDepth = Math.max(0, dragDepth - 1);
    if (dragDepth === 0) dragOverAtt = false;
  }}
  ondrop={(e) => void handleDetailDrop(e)}
>
  {#if dragOverAtt && store.selectedDetail}
    <div class="detail-drop-overlay" aria-hidden="true">
      <div class="detail-drop-banner">
        <Icon name="paperclip" size={20} color="var(--accent-text)" />
        <span>{isEn() ? "Drop files to attach to this task" : "Отпустите файлы, чтобы прикрепить к задаче"}</span>
      </div>
    </div>
  {/if}
  {#if store.selectedDetail}
    {@const det = store.selectedDetail}
    {@const due = overdueBadge(det.due_at, det.all_day, det.status)}
    {@const pm = prioMeta(priorityDraft)}

    {#snippet itemActionsMenuContent(fromFooter: boolean)}
      <button
        type="button"
        onclick={() => {
          headerMoreOpen = false;
          footerMenuOpen = false;
          setTimeout(() => {
            subtaskInputEl?.scrollIntoView({ block: "nearest", behavior: "smooth" });
            subtaskInputEl?.focus();
          }, 40);
        }}
      >
        <Icon name="subtask" size={14} />
        <span>{isEn() ? "Add subtask" : "Добавить подзадачу"}</span>
      </button>
      <button
        type="button"
        onclick={() => {
          headerMoreOpen = false;
          footerMenuOpen = false;
          linkParentQuery = "";
          linkParentOpen = true;
        }}
      >
        <Icon name="link" size={14} />
        <span>{isEn() ? (det.parent_uid ? "Change / unlink parent" : "Link parent task") : (det.parent_uid ? "Изменить / отвязать родителя" : "Связать родительскую задачу")}</span>
      </button>
      <button
        type="button"
        onclick={async () => {
          headerMoreOpen = false;
          footerMenuOpen = false;
          await api.toggleItemPin(det.uid);
          await store.refreshAfterMutation(det.uid);
        }}
      >
        <Icon name="pin" size={14} color={det.pinned ? "var(--accent)" : "currentColor"} />
        <span>{det.pinned ? t("unpin") : t("pin")}</span>
      </button>
      <button
        type="button"
        onclick={async () => {
          headerMoreOpen = false;
          footerMenuOpen = false;
          await api.setItemStatus(det.uid, det.status === "cancelled" ? "open" : "cancelled");
          await store.refreshAfterMutation(det.uid);
          store.showToast(det.status === "cancelled" ? (isEn() ? "Reopened task" : "Статус возвращён в открытые") : (isEn() ? "Marked: Won't Do" : "Помечено: Не буду делать"));
        }}
      >
        <Icon name="ban" size={14} color={det.status === "cancelled" ? "var(--accent)" : "currentColor"} />
        <span>{isEn() ? (det.status === "cancelled" ? "Reopen" : "Won't do") : (det.status === "cancelled" ? "Вернуть в работу" : "Не буду делать")}</span>
      </button>
      <button
        type="button"
        onclick={(e) => {
          headerMoreOpen = false;
          footerMenuOpen = false;
          metaPicker = { mode: "tag", x: e.clientX, y: Math.max(60, fromFooter ? e.clientY - 220 : e.clientY) };
        }}
      >
        <Icon name="tag" size={14} />
        <span>{t("tags")}</span>
      </button>
      <button
        type="button"
        onclick={() => {
          headerMoreOpen = false;
          footerMenuOpen = false;
          void attachFile();
        }}
      >
        <Icon name="paperclip" size={14} />
        <span>{isEn() ? (platform.caps.is_mobile ? "Attach file" : "Attach file (or Ctrl+V)") : (platform.caps.is_mobile ? "Прикрепить файл" : "Прикрепить файл (или Ctrl+V)")}</span>
      </button>
      <button
        type="button"
        onclick={() => {
          headerMoreOpen = false;
          footerMenuOpen = false;
          void handleHeaderPomoClick();
        }}
      >
        <Icon name="pomodoro" size={14} color="var(--accent-text)" />
        <span>{isEn() ? (isPomoLinkedHere && isFocusActive ? "Pause / resume focus" : "Focus (Pomo)") : (isPomoLinkedHere && isFocusActive ? "Пауза / продолжить фокус" : "Сфокусироваться (Pomo)")}</span>
      </button>
      <button
        type="button"
        onclick={() => {
          headerMoreOpen = false;
          footerMenuOpen = false;
          void toggleActivity();
        }}
      >
        <Icon name="clock" size={14} />
        <span>{isEn() ? (activityOpen ? "Hide activity" : "Task activity") : (activityOpen ? "Скрыть активность" : "Активность в задаче")}</span>
      </button>
      <div class="hdr-sep"></div>
      <button
        type="button"
        onclick={async () => {
          headerMoreOpen = false;
          footerMenuOpen = false;
          await api.createTemplateFromItem(det.uid);
          await store.refreshTemplates();
          store.showToast(isEn() ? "Task template saved" : "Шаблон задачи сохранён");
        }}
      >
        <Icon name="file-text" size={14} />
        <span>{t("saveAsTemplate")}</span>
      </button>
      <button
        type="button"
        onclick={async () => {
          headerMoreOpen = false;
          footerMenuOpen = false;
          const dup = await api.duplicateItem(det.uid);
          await store.refreshAfterMutation(dup?.uid);
          store.showToast(isEn() ? "Task duplicated" : "Создана копия задачи");
        }}
      >
        <Icon name="copy" size={14} />
        <span>{t("duplicate")}</span>
      </button>
      <button type="button" onclick={() => void shareCloudMd()}>
        <Icon name="cloud" size={14} color="var(--accent-text)" />
        <span>{isEn() ? "Copy cloud MD link" : "Копировать облачную MD-ссылку"}</span>
      </button>
      <button type="button" onclick={() => void exportCurrentMd(true)}>
        <Icon name="copy" size={14} />
        <span>{isEn() ? "Copy as Markdown" : "Копировать как Markdown"}</span>
      </button>
      {#if !standalone && platform.caps.multi_window}
        <button
          type="button"
          onclick={() => {
            headerMoreOpen = false;
            footerMenuOpen = false;
            api.openPopoutWindow("item", det.uid, det.title, false);
          }}
        >
          <Icon name="external-link" size={14} />
          <span>{isEn() ? "Open as floating note" : "Открыть как заметку на экране"}</span>
        </button>
      {/if}
      <button
        type="button"
        onclick={async () => {
          headerMoreOpen = false;
          footerMenuOpen = false;
          await api.convertItemKind(det.uid, det.kind === "note" ? "task" : "note");
          await store.refreshAfterMutation(det.uid);
        }}
      >
        <Icon name="note" size={14} />
        <span>{isEn() ? (det.kind === "note" ? "Convert to task" : "Convert to note") : (det.kind === "note" ? "Преобразовать в задачу" : "Преобразовать в заметку")}</span>
      </button>
      {#if platform.caps.local_obsidian_fs}
        <button type="button" onclick={() => void saveToObsidianVault()}>
          <Icon name="book-open" size={14} color="var(--accent-text)" />
          <span>{isEn() ? "Save to Obsidian Vault" : "Сохранить в Obsidian Vault"}</span>
        </button>
      {/if}
      <button type="button" onclick={() => void exportCurrentMd(false)}>
        <Icon name="download" size={14} />
        <span>{isEn() ? "Save as Markdown (.md)..." : "Сохранить в Markdown (.md)..."}</span>
      </button>
      <button
        type="button"
        onclick={() => {
          headerMoreOpen = false;
          footerMenuOpen = false;
          store.openPdfExport(det);
        }}
      >
        <Icon name="file-text" size={14} color="var(--accent-text)" />
        <span>{t("exportPdf")}</span>
      </button>
      {#if det.kind !== "note" && jediEnabled}
        {@const structState = inspectProjectStructure(contentDraft)}
        <button
          type="button"
          onclick={() => {
            headerMoreOpen = false;
            footerMenuOpen = false;
            const res = toggleProjectStructure(contentDraft, isEn());
            if (res.status === "filled") {
              store.showToast(t("jediStructureAdded"));
              return;
            }
            contentDraft = res.next;
            if (view) {
              view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: res.next } });
            }
            scheduleSave(["content"]);
            void flushPendingSave();
          }}
        >
          <Icon name="layers" size={14} />
          <span>{structState === "filled" ? t("jediStructureAdded") : structState === "empty" ? t("jediStructureRemove") : t("jediFlaneurTemplate")}</span>
        </button>
      {/if}
      {#if isNoteMode && det.checklist.length === 0}
        <button
          type="button"
          onclick={async () => {
            headerMoreOpen = false;
            footerMenuOpen = false;
            const updated = await api.addChecklistItem(det.uid, isEn() ? "First step" : "Первый шаг");
            applyDetailIfActive(det.uid, updated);
            checklistCollapsed = false;
            if (jediEnabled) {
              await startJediReview(5, det.uid, det.title);
            }
          }}
        >
          <Icon name="check-square" size={14} color="var(--accent-text)" />
          <span>{t("addChecklistOrReview")}</span>
        </button>
      {/if}
      <button
        type="button"
        onclick={() => {
          headerMoreOpen = false;
          footerMenuOpen = false;
          void toggleViewMode();
        }}
      >
        <Icon name={viewMode === "read" ? "edit" : "book"} size={14} />
        <span>{isEn() ? (viewMode === "read" ? "Edit text" : (platform.caps.is_mobile ? "Read mode" : "Read mode (Ctrl+E)")) : (viewMode === "read" ? "Редактировать текст" : (platform.caps.is_mobile ? "Режим чтения" : "Режим чтения (Ctrl+E)"))}</span>
      </button>
      {#if !platform.caps.is_mobile}
      <button
        type="button"
        onclick={() => {
          headerMoreOpen = false;
          footerMenuOpen = false;
          setTimeout(() => window.print(), 60);
        }}
      >
        <Icon name="file-text" size={14} />
        <span>{isEn() ? "Print" : "Печать"}</span>
      </button>
      {/if}
      <button
        type="button"
        onclick={async () => {
          headerMoreOpen = false;
          footerMenuOpen = false;
          await api.setEntityAiProtected("item", det.uid, !det.ai_protected);
          await store.refreshAfterMutation(det.uid);
          store.showToast(isEn() ? (det.ai_protected ? "AI shield removed" : "Protected by AI shield") : (det.ai_protected ? "Щит AI снят" : "Защищено щитом AI"));
        }}
      >
        <Icon name="shield" size={14} color={det.ai_protected ? "var(--accent)" : "currentColor"} />
        <span>{isEn() ? (det.ai_protected ? "Remove AI shield" : "Protect from AI") : (det.ai_protected ? "Снять щит AI" : "Защитить от ИИ")}</span>
      </button>
      <div class="hdr-sep"></div>
      <button
        type="button"
        class="danger-row"
        onclick={() => {
          headerMoreOpen = false;
          footerMenuOpen = false;
          void store.moveToTrash(det.uid);
        }}
      >
        <Icon name="trash" size={14} color="var(--danger)" />
        <span>{t("deleteToTrash")}</span>
      </button>
    {/snippet}

    {#if compactOverlay && dialogMode}
      <div
        class="detail-dialog-handle"
        role="presentation"
        ontouchstart={onDialogHandleTouchStart}
        ontouchmove={onDialogHandleTouchMove}
        ontouchend={onDialogHandleTouchEnd}
        ontouchcancel={onDialogHandleTouchEnd}
      >
        <span></span>
      </div>
    {/if}

    {#if !standalone && store.searchSession.active}
      <div class="search-return-bar" role="region" aria-label={isEn() ? "Return to search" : "Вернуться к поиску"}>
        <button
          type="button"
          class="sr-back-btn"
          onclick={() => store.returnToSearch()}
        >
          <Icon name="arrow-left" size={14} strokeWidth={2.2} />
          <span class="truncate">
            {#if store.searchSession.query.trim()}
              {isEn()
                ? `Back to search: "${store.searchSession.query}"`
                : `К поиску: «${store.searchSession.query}»`}
            {:else}
              {isEn() ? "Back to search results" : "К результатам поиска"}
            {/if}
          </span>
        </button>
        <button
          type="button"
          class="sr-close-btn"
          onclick={() => store.clearSearchSession()}
          aria-label={isEn() ? "Dismiss search bar" : "Скрыть строку поиска"}
          title={isEn() ? "Dismiss search session" : "Закрыть сессию поиска"}
        >
          <Icon name="close" size={13} />
        </button>
      </div>
    {/if}

    {#if store.failedDetachedSaves.length > 0}
      {@const fds = store.failedDetachedSaves[0]}
      <div class="detached-err-banner" role="alert">
        <span class="truncate">
          {isEn()
            ? `Unsaved draft for "${fds.title}": ${fds.error}`
            : `Не сохранился черновик «${fds.title}»: ${fds.error}`}
        </span>
        <div class="deb-acts">
          <button type="button" onclick={() => void store.retryFailedDetachedSave(fds.uid)}>
            {isEn() ? "Retry" : "Повторить"}
          </button>
          <button type="button" onclick={() => void store.reopenFailedDetachedSave(fds.uid)}>
            {isEn() ? "Open draft" : "Открыть"}
          </button>
          <button type="button" class="ghost" onclick={() => store.removeFailedDetachedSave(fds.uid)}>
            ×
          </button>
        </div>
      </div>
    {/if}

    <div class="detail-top compact-header" class:with-wc={isTauriRuntime() && platform.caps.is_desktop && ((!standalone && !hideWcTop && (!store.aiPanelOpen || compactOverlay)) || (standalone && Boolean(store.appPrefs.popout_hide_top_bar)))} data-tauri-drag-region>
      {#if !standalone || compactOverlay}
        <button
          type="button"
          class="hdr-btn hdr-close"
          onclick={() => (compactOverlay && onCloseOverlay ? onCloseOverlay() : store.closeDetail())}
          aria-label={t("back")}
          title={compactOverlay ? t("back") : t("close")}
        >
          {#if compactOverlay}
            <Icon name="chevron-left" size={20} />
          {:else}
            <Icon name="close" size={14} />
          {/if}
        </button>
      {/if}
      {#if !standalone && !compactOverlay && onToggleExpand}
        <button
          type="button"
          class="hdr-btn"
          class:active={isExpanded}
          onclick={onToggleExpand}
          title={isExpanded ? (isEn() ? "Show task list" : "Вернуть список задач") : (isEn() ? "Expand full width" : "Развернуть на всю ширину")}
        >
          <Icon name={isExpanded ? "minimize" : "maximize"} size={13} />
        </button>
      {/if}

      {#if !isNoteMode}
        <button
          type="button"
          class="hdr-chk"
          class:checked={det.status === "completed"}
          style="border-color: {det.status === 'completed' ? 'var(--chk-done-border)' : pm.color};"
          onclick={() => {
            checklistPromptUid = null;
            void store.toggleComplete(det.uid);
          }}
          title={det.status === "completed" ? (isEn() ? "Reopen task" : "Вернуть в открытые") : (isEn() ? "Complete task (Ctrl+M)" : "Завершить задачу (Ctrl+M)")}
        >
          {#if det.status === "completed"}
            <svg class="tl-chk-svg" viewBox="0 0 16 16" aria-hidden="true">
              <path d="M3.2 8.4L6.4 11.6L12.8 4.8" />
            </svg>
          {:else if det.status === "cancelled"}
            <Icon name="ban" size={11} />
          {/if}
        </button>
      {/if}

      {#if due}
        <div
          class="due-pill-wrap"
          use:popoverScope={{ id: "detail-due-pill-pop", open: duePillMenuOpen, close: () => (duePillMenuOpen = false) }}
        >
          <button
            type="button"
            class="due-pill icon-inline tabular"
            class:overdue={due.overdue}
            onclick={() => {
              duePillCustomVal = dueDraft ? (allDayDraft ? dueDraft.slice(0, 10) : dueDraft) : "";
              duePillMenuOpen = !duePillMenuOpen;
            }}
            oncontextmenu={(e) => {
              e.preventDefault();
              e.stopPropagation();
              duePillCustomVal = dueDraft ? (allDayDraft ? dueDraft.slice(0, 10) : dueDraft) : "";
              duePillMenuOpen = true;
            }}
            title={isEn() ? "Due date (click or right-click to reschedule)" : "Срок выполнения (клик или ПКМ — перенести)"}
          >
            <Icon name="calendar" size={12} />
            <span class="truncate">{due.text}</span>
          </button>
          {#if duePillMenuOpen}
            <div class="mob-pop-scrim" role="presentation" onclick={() => (duePillMenuOpen = false)}></div>
            <div class="due-pill-pop dtp-pop-anchor" use:viewportClamp role="menu" onclick={(e) => e.stopPropagation()}>
              <DateTimePicker
                value={parseLocalDraftToIso(dueDraft, allDayDraft)}
                allDay={allDayDraft}
                lang={store.appPrefs.language}
                showTime={true}
                showPresets={true}
                onApply={async (iso, isAllDay) => {
                  duePillMenuOpen = false;
                  if (!iso) {
                    startDraft = "";
                    dueDraft = "";
                  } else {
                    const local = toLocalInput(iso);
                    allDayDraft = isAllDay;
                    startDraft = local;
                    dueDraft = local;
                  }
                  scheduleSave(["start_at", "due_at", "all_day"]);
                  await flushPendingSave();
                }}
                onCancel={() => (duePillMenuOpen = false)}
              />
            </div>
          {/if}
        </div>
      {/if}

      <div class="hdr-hist-grp" role="group" aria-label={isEn() ? "Task navigation history" : "История переходов"}>
        <button
          type="button"
          class="hdr-btn hdr-hist"
          disabled={!canGoBack()}
          onclick={() => goHistory(-1)}
          aria-label={isEn() ? "Back" : "Назад"}
          title={canGoBack() ? `${isEn() ? "Back" : "Назад"}: ${goBackTitle()}` : (isEn() ? "Back (Alt+←)" : "Назад (Alt+←)")}
        >
          <Icon name="arrow-left" size={14} strokeWidth={2.2} />
        </button>
        <button
          type="button"
          class="hdr-btn hdr-hist"
          disabled={!canGoForward()}
          onclick={() => goHistory(1)}
          aria-label={isEn() ? "Forward" : "Вперёд"}
          title={canGoForward() ? `${isEn() ? "Forward" : "Вперёд"}: ${goForwardTitle()}` : (isEn() ? "Forward (Alt+→)" : "Вперёд (Alt+→)")}
        >
          <Icon name="arrow-right" size={14} strokeWidth={2.2} />
        </button>
      </div>

      <div class="top-right" role="presentation" onclick={(e) => e.stopPropagation()}>
        <div
          class="hdr-pop-wrap"
          use:popoverScope={{ id: "detail-prio-pop", open: prioMenuOpen, close: () => (prioMenuOpen = false) }}
        >
          <button
            type="button"
            class="hdr-btn hdr-lg"
            class:active={prioMenuOpen || priorityDraft !== "none"}
            onclick={() => {
              headerMoreOpen = false;
              prioMenuOpen = !prioMenuOpen;
            }}
            title={isEn() ? `Priority: ${pm.label}` : `Приоритет: ${pm.label}`}
          >
            <Icon name="flag" size={17} color={pm.color} filled={pm.filled} />
          </button>
          {#if prioMenuOpen}
            <div class="hdr-pop hairline-panel" use:viewportClamp>
              {#each ["high", "medium", "low", "none"] as pKey}
                {@const m = prioMeta(pKey)}
                <button
                  type="button"
                  class:selected={priorityDraft === pKey}
                  onclick={() => {
                    priorityDraft = pKey;
                    prioMenuOpen = false;
                    scheduleSave(["priority"]);
                  }}
                >
                  <Icon name="flag" size={13} color={m.color} filled={m.filled} />
                  <span>{m.label}</span>
                  {#if priorityDraft === pKey}<Icon name="check" size={12} color="var(--accent-text)" />{/if}
                </button>
              {/each}
            </div>
          {/if}
        </div>

        {#if store.appPrefs.enabled_modules.ai_agent}
          <button
            type="button"
            class="hdr-btn hdr-ai hdr-lg"
            class:active={store.aiPanelOpen}
            aria-pressed={store.aiPanelOpen}
            onclick={() => {
              if (store.aiPanelOpen) {
                store.aiPanelOpen = false;
                return;
              }
              store.openAiPanel("task", det.uid, det.title);
            }}
            title={isEn() ? "AI assistant for this task" : "AI-ассистент по этой задаче"}
          >
            <Icon name="sparkles" size={17} color="var(--accent-text)" />
          </button>
          {#if projectFolderPath && platform.caps.local_cli_ai}
            <button
              type="button"
              class="hdr-btn"
              onclick={async () => {
                try {
                  const msg = await api.aiLaunchTui(
                    det.uid,
                    isEn() ? `Help with the project for task: ${det.title}` : `Помоги с проектом задачи: ${det.title}`,
                    projectFolderPath,
                  );
                  store.showToast(msg);
                } catch (e) {
                  store.showToast(isEn() ? `TUI error: ${e}` : `Ошибка TUI: ${e}`);
                }
              }}
              title={isEn() ? `Open terminal in project folder: ${projectFolderPath}` : `Открыть терминал в папке проекта: ${projectFolderPath}`}
            >
              <Icon name="terminal" size={14} />
            </button>
          {/if}
        {/if}

        {#if isPomoLinkedHere && isFocusActive}
          <div
            class="hdr-pomo-group tabular"
            class:is-running={store.focus?.running}
            class:is-break={isFocusBreak}
          >
            <button
              type="button"
              class="hdr-pomo-sub"
              onclick={() => void handleHeaderPomoClick()}
              title={store.focus?.running
                ? (isEn() ? "Pause Pomodoro" : "Поставить Помодоро на паузу")
                : (isEn() ? "Resume Pomodoro" : "Продолжить Помодоро")}
            >
              {#if store.focus?.running}
                <span class="pomo-pulse-dot"></span>
                <Icon name="pause" size={12} color="var(--accent-text)" />
              {:else}
                <Icon name="play" size={12} color="var(--accent-text)" />
              {/if}
              <span class="pomo-clock-fixed tabular">{isFocusBreak ? `☕ ${pomoClockStr}` : pomoClockStr}</span>
            </button>
            <button
              type="button"
              class="hdr-pomo-open"
              onclick={openPomodoroWindowOrTab}
              title={isEn() ? "Open Pomodoro window" : "Открыть окно Помодоро"}
              aria-label={isEn() ? "Open Pomodoro window" : "Открыть окно Помодоро"}
            >
              <Icon name="external-link" size={11} color="var(--accent-text)" />
            </button>
          </div>
        {:else}
          <button
            type="button"
            class="hdr-btn hdr-pomo tabular"
            class:active={det.focus_sessions > 0}
            onclick={() => void handleHeaderPomoClick()}
            title={det.focus_sessions > 0
              ? (isEn() ? `Start Pomodoro · History: ${det.focus_sessions} sessions (${formatDurationHM(det.focus_sessions * 25, true)})` : `Запустить Помодоро · Всего: ${det.focus_sessions} сессий (${formatDurationHM(det.focus_sessions * 25, false)})`)
              : (isEn() ? "Start Pomodoro on this task" : "Запустить Помодоро на этой задаче")}
          >
            <Icon name="play" size={11} color="var(--accent-text)" />
            <span>{det.focus_sessions > 0 ? `${det.focus_sessions} · ${formatDurationHM(det.focus_sessions * 25, isEn())}` : "Pomo"}</span>
          </button>
        {/if}

        {#if isFocusActive && isFocusBreak}
          <button
            type="button"
            class="hdr-btn hdr-skip-break"
            onclick={async () => {
              store.focus = await api.focusAction("skip_break");
            }}
            title={isEn() ? "Skip break and resume focus" : "Пропустить перерыв и перейти к фокусу"}
          >
            <Icon name="skip-forward" size={12} color="var(--accent-text)" />
            <span>{isEn() ? "Skip" : "Пропустить"}</span>
          </button>
        {/if}

        <div
          class="hdr-pop-wrap"
          use:popoverScope={{ id: "detail-hdr-more", open: headerMoreOpen, close: () => (headerMoreOpen = false) }}
        >
          <button
            type="button"
            class="hdr-btn"
            class:active={headerMoreOpen}
            onclick={() => {
              prioMenuOpen = false;
              headerMoreOpen = !headerMoreOpen;
            }}
            title={isEn() ? "Task actions" : "Действия с задачей"}
          >
            <Icon name="more-horizontal" size={15} />
          </button>
          {#if headerMoreOpen}
            {#if compactOverlay}
              <div class="action-sheet-scrim" role="presentation" onclick={() => (headerMoreOpen = false)}></div>
              <div class="action-sheet hairline-panel" role="dialog" aria-label={isEn() ? "Task actions" : "Действия с задачей"}>
                <div class="as-handle" aria-hidden="true"></div>
                <div class="as-tile-grid">
                  <button
                    type="button"
                    class="as-tile"
                    onclick={() => {
                      headerMoreOpen = false;
                      void tick().then(() => subtaskInputEl?.focus());
                    }}
                  >
                    <Icon name="subtask" size={20} color="var(--accent-text)" />
                    <span>{isEn() ? "Subtask" : "Подзадача"}</span>
                  </button>
                  <button
                    type="button"
                    class="as-tile"
                    onclick={() => {
                      headerMoreOpen = false;
                      linkParentQuery = "";
                      linkParentOpen = true;
                    }}
                  >
                    <Icon name="link" size={20} />
                    <span>{isEn() ? "Parent" : "Родитель"}</span>
                  </button>
                  <button
                    type="button"
                    class="as-tile"
                    onclick={async () => {
                      headerMoreOpen = false;
                      await api.toggleItemPin(det.uid);
                      await store.refreshAfterMutation(det.uid);
                    }}
                  >
                    <Icon name="pin" size={20} color={det.pinned ? "var(--accent)" : "currentColor"} />
                    <span>{det.pinned ? t("unpin") : t("pin")}</span>
                  </button>
                  <button
                    type="button"
                    class="as-tile danger"
                    onclick={() => {
                      headerMoreOpen = false;
                      void store.moveToTrash(det.uid);
                    }}
                  >
                    <Icon name="trash" size={20} color="var(--danger)" />
                    <span>{t("delete")}</span>
                  </button>
                </div>
                <div class="as-list">
                  {@render itemActionsMenuContent(false)}
                </div>
              </div>
            {:else}
              <div class="hdr-pop right actions-scroll hairline-panel">
                {@render itemActionsMenuContent(false)}
              </div>
            {/if}
          {/if}
        </div>
      </div>
    </div>

    <div class="detail-body">
    {#if saveStatus === "error" && saveErrorMsg}
      <div class="save-err-banner" role="alert">
        <span>{isEn() ? `Save failed: ${saveErrorMsg}` : `Не удалось сохранить: ${saveErrorMsg}`}</span>
        <button type="button" onclick={() => void flushPendingSave()}>{isEn() ? "Retry" : "Повторить"}</button>
      </div>
    {/if}

    {#if (det.parent_chain ?? []).length > 0}
      {@const immediateParent = det.parent_chain![det.parent_chain!.length - 1]}
      <nav class="parent-breadcrumb" aria-label={isEn() ? "Parent task breadcrumb" : "Путь к родительской задаче"}>
        <button
          type="button"
          class="pb-arrow-btn"
          onclick={() => navigateToItem(immediateParent.uid)}
          title={isEn() ? `Go to parent task: ${immediateParent.title}` : `Перейти к родительской задаче: ${immediateParent.title}`}
          aria-label={isEn() ? `Go to parent task: ${immediateParent.title}` : `Перейти к родительской задаче: ${immediateParent.title}`}
        >
          <span class="pb-ico" aria-hidden="true">
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <polyline points="9 14 4 9 9 4" />
              <path d="M20 20v-7a4 4 0 0 0-4-4H4" />
            </svg>
          </span>
          {#if (det.parent_chain ?? []).length === 1}
            <span class="truncate" class:is-done={immediateParent.status === "completed"}>{immediateParent.title}</span>
          {/if}
        </button>
        {#if (det.parent_chain ?? []).length > 1}
          {#each det.parent_chain ?? [] as crumb, idx (crumb.uid)}
            {#if idx > 0}
              <span class="pb-sep" aria-hidden="true">›</span>
            {/if}
            <button
              type="button"
              class="pb-crumb"
              class:is-done={crumb.status === "completed"}
              onclick={() => navigateToItem(crumb.uid)}
              title={isEn() ? `Go to parent task: ${crumb.title}` : `Перейти к родительской задаче: ${crumb.title}`}
            >
              <span class="truncate">{crumb.title}</span>
            </button>
          {/each}
        {/if}
      </nav>
    {/if}

    <textarea
      class="detail-title"
      rows="1"
      placeholder={t("titlePlaceholder")}
      bind:this={titleInputEl}
      bind:value={titleDraft}
      oninput={handleTitleInput}
      onkeydown={(e) => {
        if (e.key === "Enter" && !e.shiftKey) {
          e.preventDefault();
          if (titleNlpPreview && !titleNlpDismissed) {
            void applyTitleNlp();
          } else {
            titleInputEl?.blur();
          }
        }
      }}
    ></textarea>

    {#if titleNlpPreview && !titleNlpDismissed}
      <div class="title-nlp-bar">
        <span class="nlp-lbl">{isEn() ? "✨ Detected in title:" : "✨ Найдено в заголовке:"}</span>
        {#if titleNlpPreview.due_at}
          <span class="nlp-chip">{formatDueBadgeText(titleNlpPreview.due_at, titleNlpPreview.all_day, store.appPrefs.date_time).text}</span>
        {/if}
        {#if titleNlpPreview.priority !== "none"}
          <span class="nlp-chip">!{titleNlpPreview.priority}</span>
        {/if}
        {#each titleNlpPreview.tags as tg}
          <span class="nlp-chip">#{tg}</span>
        {/each}
        <button type="button" class="nlp-apply-btn" onclick={() => void applyTitleNlp()}>{isEn() ? "Apply (Enter)" : "Применить (Enter)"}</button>
        <button type="button" class="nlp-x" onclick={() => (titleNlpDismissed = true)}><Icon name="close" size={11} /></button>
      </div>
    {/if}

    {#if store.appPrefs.show_title_links && titleLinks.length > 0}
      <div class="title-link-chips">
        {#each titleLinks as lk (`${lk.kind}:${lk.target}`)}
          <div class="title-link-chip-wrap">
            <button
              type="button"
              class="title-link-chip"
              onclick={() => void handleOpenLink(lk.kind, lk.target)}
              title={lk.target}
            >
              <Icon name={lk.kind === "url" ? "external-link" : "folder"} size={11} />
              <span class="truncate">{lk.label}</span>
            </button>
            <button
              type="button"
              class="link-copy-mini"
              onclick={(e) => void copyLinkTarget(lk.target, e)}
              title={isEn() ? `Copy: ${lk.target}` : `Копировать: ${lk.target}`}
              aria-label={isEn() ? "Copy link" : "Копировать ссылку"}
            >
              <Icon name="copy" size={10} />
            </button>
          </div>
        {/each}
      </div>
    {/if}

    <div class="meta-schedule-unified">
      <div class="meta-strip">
        <div class="meta-list-split">
          <button
            type="button"
            class="meta-list-btn icon-inline"
            onclick={() => navigateToListFromDetail(det.list_uid)}
            title={isEn() ? `Open list "${det.list_name ?? det.list_uid}"` : `Открыть список «${det.list_name ?? det.list_uid}»`}
          >
            <Icon name="folder" size={13} /> {det.list_name ?? det.list_uid}
          </button>
          <button
            type="button"
            class="meta-list-chev"
            onclick={(e) => (metaPicker = { mode: "list", x: e.clientX, y: e.clientY })}
            title={isEn() ? "Move to another list" : "Переместить в другой список"}
            aria-label={isEn() ? "Move to another list" : "Переместить в другой список"}
          >
            <Icon name="chevron-down" size={11} />
          </button>
        </div>
        {#each det.tags as tg}
          <span class="tag-pill-split">
            <button
              type="button"
              class="tag-pill clickable"
              onclick={() => navigateToTagFromDetail(tg)}
              title={isEn() ? `Open tag #${tg}` : `Открыть метку #${tg}`}
            >
              #{tg}
            </button>
            <button
              type="button"
              class="tag-pill-x"
              onclick={(e) => {
                e.stopPropagation();
                void removeTagFromDetail(tg);
              }}
              title={isEn() ? `Remove #${tg}` : `Убрать метку #${tg}`}
              aria-label={isEn() ? `Remove #${tg}` : `Убрать метку #${tg}`}
            >
              ×
            </button>
          </span>
        {/each}
        <button
          type="button"
          class="tag-pill add-tag-pill"
          onclick={(e) => (metaPicker = { mode: "tag", x: e.clientX, y: e.clientY })}
          title={t("addTag")}
        >
          {t("addTag")}
        </button>

        <span class="meta-sched-sep" aria-hidden="true">|</span>

        <div class="sched-inline-group">
          <div class="dtp-trigger-wrap" use:popoverScope={{ id: "detail-unified-dtp", open: schedPopOpen, close: () => { schedPopOpen = false; activeDatePop = null; } }}>
            <button
              type="button"
              class="dtp-pill tabular"
              onclick={() => (schedPopOpen = !schedPopOpen)}
              title={isEn() ? "Date, time range & All-day" : "Дата, интервал и «Весь день»"}
            >
              <Icon name="calendar" size={12} color={startDraft || dueDraft ? "var(--accent-text)" : "currentColor"} />
              <span>{formatCompactScheduleLabel()}</span>
            </button>
            {#if schedPopOpen}
              <div class="mob-pop-scrim" role="presentation" onclick={() => { schedPopOpen = false; activeDatePop = null; }}></div>
              <div class="dtp-pop-anchor" use:viewportClamp style="min-width:268px;padding:8px;display:flex;flex-direction:column;gap:8px;background:var(--bg-overlay);border:1px solid var(--border-default);border-radius:10px;box-shadow:0 12px 32px rgba(0,0,0,0.45);">
                <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;">
                  <span style="font-size:12px;color:var(--ink-secondary);">{isEn() ? "All day" : "Весь день"}</span>
                  <button
                    type="button"
                    class="all-day-toggle"
                    class:active={allDayDraft}
                    aria-pressed={allDayDraft}
                    onclick={toggleAllDay}
                  >
                    {allDayDraft ? (isEn() ? "On" : "Вкл") : (isEn() ? "Off" : "Выкл")}
                  </button>
                </div>
                <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;">
                  <button
                    type="button"
                    class="dtp-pill tabular"
                    style="flex:1;justify-content:center;"
                    onclick={() => (activeDatePop = activeDatePop === "start" ? null : "start")}
                  >
                    {isEn() ? "Start" : "Начало"}: {startDraft ? formatDateTimeByPrefs(parseLocalDraftToIso(startDraft, allDayDraft), allDayDraft, store.appPrefs.date_time, true) : "—"}
                  </button>
                  <button
                    type="button"
                    class="dtp-pill tabular"
                    style="flex:1;justify-content:center;"
                    onclick={() => (activeDatePop = activeDatePop === "due" ? null : "due")}
                  >
                    {isEn() ? "Due" : "Срок"}: {dueDraft ? formatDateTimeByPrefs(parseLocalDraftToIso(dueDraft, allDayDraft), allDayDraft, store.appPrefs.date_time, true) : "—"}
                  </button>
                </div>
                {#if activeDatePop === "start"}
                  <DateTimePicker
                    value={parseLocalDraftToIso(startDraft, allDayDraft)}
                    allDay={allDayDraft}
                    lang={store.appPrefs.language}
                    showTime={true}
                    showPresets={true}
                    onApply={(iso, isAllDay) => {
                      allDayDraft = isAllDay;
                      startDraft = iso ? toLocalInput(iso) : "";
                      activeDatePop = null;
                      onStartDraftChange();
                    }}
                    onCancel={() => (activeDatePop = null)}
                  />
                {:else}
                  <DateTimePicker
                    value={parseLocalDraftToIso(dueDraft, allDayDraft)}
                    allDay={allDayDraft}
                    lang={store.appPrefs.language}
                    showTime={true}
                    showPresets={true}
                    onApply={(iso, isAllDay) => {
                      allDayDraft = isAllDay;
                      dueDraft = iso ? toLocalInput(iso) : "";
                      activeDatePop = null;
                      schedPopOpen = false;
                      onDueDraftChange();
                    }}
                    onCancel={() => (schedPopOpen = false)}
                  />
                {/if}
              </div>
            {/if}
          </div>
          {#if !allDayDraft && startDraft && dueDraft}
            <select
              class="dur-select tabular"
              aria-label={isEn() ? "Task duration" : "Длительность задачи"}
              title={isEn() ? "Select duration (updates end time)" : "Выбрать длительность (обновит время окончания)"}
              value={currentDurationMins() > 0 ? String(currentDurationMins()) : ""}
              onchange={(e) => {
                const v = Number((e.currentTarget as HTMLSelectElement).value);
                if (!Number.isNaN(v)) applyDurationMinutes(v);
              }}
            >
              <option value="">{durationLabel() ? durationLabel() : (isEn() ? "Dur." : "Длит.")}</option>
              <option value="0">{isEn() ? "0m" : "0м"}</option>
              {#each [15, 30, 45, 60, 90, 120, 180] as mins}
                <option value={String(mins)}>{mins < 60 ? `${mins}${isEn() ? "m" : "м"}` : `${mins / 60}${isEn() ? "h" : "ч"}`}</option>
              {/each}
              {#if currentDurationMins() > 0 && ![15, 30, 45, 60, 90, 120, 180].includes(currentDurationMins())}
                <option value={String(currentDurationMins())}>{durationLabel()}</option>
              {/if}
            </select>
          {/if}
          <div
            class="rec-wrap"
            use:popoverScope={{ id: "detail-rec-pop", open: recPickerOpen, close: () => (recPickerOpen = false) }}
          >
            <button
              type="button"
              class="repeat-pill icon-inline"
              class:is-set={Boolean(repeatDraft)}
              onclick={() => (recPickerOpen = !recPickerOpen)}
              title={repeatDraft ? `${isEn() ? "Repeat" : "Повторение"}: ${formatRruleHuman(repeatDraft)}\n(${repeatDraft})` : (isEn() ? "Configure task repeat" : "Настроить повторение задачи")}
            >
              <Icon name="repeat" size={12} color={repeatDraft ? "var(--accent)" : "currentColor"} />
              <span>{repeatDraft ? formatRruleHuman(repeatDraft) : t("addRepeat")}</span>
            </button>
            {#if recPickerOpen}
              <div class="mob-pop-scrim" role="presentation" onclick={() => (recPickerOpen = false)}></div>
              <div class="rec-pop-anchor" use:viewportClamp>
                <RecurrencePicker
                  value={repeatDraft}
                  baseDate={dueDraft || det.due_at || null}
                  repeatMode={det.repeat_mode}
                  onApply={async (nextRrule, nextMode) => {
                    repeatDraft = nextRrule;
                    scheduleSave(["repeat_rrule"]);
                    await flushPendingSave();
                    if (nextRrule && nextMode) {
                      await api.setItemJediFlags({ uid: det.uid, repeatMode: nextMode });
                      await store.refreshAfterMutation(det.uid);
                    }
                    if (!saveErrorMsg) {
                      store.showToast(isEn() ? (nextRrule ? `Repeat: ${formatRruleHuman(nextRrule)}` : "Repeat disabled") : (nextRrule ? `Повтор: ${formatRruleHuman(nextRrule)}` : "Повторение отключено"));
                    }
                  }}
                  onClose={() => (recPickerOpen = false)}
                />
              </div>
            {/if}
          </div>
        </div>
        <div
          class="rem-wrap"
          use:popoverScope={{
            id: "detail-rem-pop",
            open: remPickerOpen,
            close: () => {
              remPickerOpen = false;
              editingReminder = null;
            },
          }}
        >
        <button
          class="rem-add-btn"
          type="button"
          onclick={() => {
            if (remPickerOpen && editingReminder === null) {
              remPickerOpen = false;
            } else {
              editingReminder = null;
              remPickerOpen = true;
            }
          }}
          title={t("reminders")}
        >
          <Icon name="bell" size={12} /> +
        </button>
        {#if remPickerOpen}
          <div class="mob-pop-scrim" role="presentation" onclick={() => { remPickerOpen = false; editingReminder = null; }}></div>
          <div class="rem-pop hairline-panel" use:viewportClamp onclick={(e) => e.stopPropagation()}>
            {#if editingReminder}
              <div class="rem-edit-head">
                <span class="truncate">{isEn() ? `Replace: ${formatReminderLabel(editingReminder)}` : `Заменить: ${formatReminderLabel(editingReminder)}`}</span>
                <button type="button" class="rem-edit-cancel" onclick={() => { editingReminder = null; remPickerOpen = false; }}>×</button>
              </div>
            {/if}
            {#each store.appPrefs.defaults.reminder_presets ?? ["PT0S", "-PT10M", "-PT30M", "-PT1H", "-P1D", "-P2D", "-P7D"] as preset}
              {@const trig = preset.startsWith("TRIGGER:") ? preset : `TRIGGER:${preset}`}
              {@const past = isReminderInPast(trig)}
              <button
                type="button"
                class:past-rem={past}
                class:active-rem={editingReminder === trig}
                disabled={past}
                title={past ? (isEn() ? "Reminder time is already in the past" : "Время напоминания уже в прошлом") : undefined}
                onclick={() => addReminderTrigger(trig)}
              >
                <span>{formatReminderLabel(trig)}</span>
                {#if past}<span class="past-tag">{isEn() ? "past" : "прошло"}</span>{/if}
              </button>
            {/each}
            {#if (store.appPrefs.defaults.recent_custom_reminders?.length ?? 0) > 0}
              <div class="rem-recent-sep">{isEn() ? "Recent custom" : "Недавние"}</div>
              {#each store.appPrefs.defaults.recent_custom_reminders ?? [] as tok (tok)}
                {@const trig = tok.startsWith("TRIGGER:") ? tok : `TRIGGER:${tok}`}
                {@const past = isReminderInPast(trig)}
                <div class="rem-recent-row">
                  <button
                    type="button"
                    class="rem-recent-btn"
                    class:past-rem={past}
                    class:active-rem={editingReminder === trig}
                    disabled={past}
                    onclick={() => addReminderTrigger(trig)}
                  >
                    <span>{formatReminderLabel(trig)}</span>
                    {#if past}<span class="past-tag">{isEn() ? "past" : "прошло"}</span>{/if}
                  </button>
                  <button
                    type="button"
                    class="rem-recent-x"
                    onclick={() => removeRecentCustomReminder(tok)}
                    aria-label={isEn() ? "Remove saved offset" : "Удалить сохранённый интервал"}
                    title={isEn() ? "Forget" : "Убрать"}
                  >×</button>
                </div>
              {/each}
            {/if}
            <div class="rem-custom-row">
              <span>{isEn() ? "−" : "За"}</span>
              <input type="number" min="1" max="999" bind:value={customRemNum} />
              <select bind:value={customRemUnit}>
                <option value="M">{isEn() ? "min" : "мин"}</option>
                <option value="H">{isEn() ? "h" : "ч"}</option>
                <option value="D">{isEn() ? "d" : "д"}</option>
              </select>
              <button type="button" class="rem-custom-ok" onclick={addCustomReminder}>{editingReminder ? "✓" : "+"}</button>
            </div>
          </div>
        {/if}
        </div>
        {#each remindersDraft as rem (rem)}
          <span class="rem-pill tabular" class:editing={editingReminder === rem}>
            <button
              type="button"
              class="rem-pill-lbl"
              onclick={() => {
                editingReminder = rem;
                remPickerOpen = true;
              }}
              aria-label={isEn() ? `Change reminder ${formatReminderLabel(rem)}` : `Изменить напоминание ${formatReminderLabel(rem)}`}
            >{formatReminderLabel(rem)}</button>
            <button
              type="button"
              class="rem-pill-x"
              onclick={() => removeReminderTrigger(rem)}
              aria-label={isEn() ? "Remove reminder" : "Удалить напоминание"}
            ><Icon name="close" size={10} /></button>
          </span>
        {/each}
      </div>
    </div>

    {#if det.kind !== "note"}
      {@const isProjCard = Boolean(det.is_project) || det.subtasks.length > 0}
      {@const structState = inspectProjectStructure(contentDraft)}
      <div class="jedi-detail-bar">
        {#if (store.appPrefs.jedi_mode ?? "off") !== "off"}
          <div class="jedi-detail-boxes">
            <button
              type="button"
              class="jedi-pill-btn"
              class:active={det.jedi_box === "must_today"}
              use:jediHelpAction={"must_today"}
              onclick={async () => {
                try {
                  const wasInbox = det.list_uid === "inbox" || det.list_uid.startsWith("inbox");
                  const updated = await api.moveItemJediBox(det.uid, "must_today");
                  applyDetailIfActive(det.uid, updated);
                  await store.refreshAfterMutation(det.uid);
                  if (wasInbox && updated) {
                    store.showToast(isEn() ? "Moved from Inbox to Focus Today" : "Перенесено из Входящих в «Главные на сегодня»");
                  }
                } catch (err) {
                  console.warn("[jedi] moveItemJediBox failed:", err);
                  store.showToast(String(err));
                }
              }}
            >{t("jediToMust")}</button>
            <button
              type="button"
              class="jedi-pill-btn"
              class:active={det.jedi_box === "can_week"}
              use:jediHelpAction={"can_week"}
              onclick={async () => {
                try {
                  const wasInbox = det.list_uid === "inbox" || det.list_uid.startsWith("inbox");
                  const updated = await api.moveItemJediBox(det.uid, "can_week");
                  applyDetailIfActive(det.uid, updated);
                  await store.refreshAfterMutation(det.uid);
                  if (wasInbox && updated) {
                    store.showToast(isEn() ? "Moved from Inbox to This Week" : "Перенесено из Входящих в «На этой неделе»");
                  }
                } catch (err) {
                  console.warn("[jedi] moveItemJediBox failed:", err);
                  store.showToast(String(err));
                }
              }}
            >{t("jediToWeek")}</button>
            <button
              type="button"
              class="jedi-pill-btn"
              class:active={det.jedi_box === "later" && !(det.defer_until && det.defer_until > Date.now())}
              use:jediHelpAction={"later"}
              onclick={async () => {
                try {
                  const wasInbox = det.list_uid === "inbox" || det.list_uid.startsWith("inbox");
                  const updated = await api.moveItemJediBox(det.uid, "later");
                  applyDetailIfActive(det.uid, updated);
                  await store.refreshAfterMutation(det.uid);
                  if (wasInbox && updated) {
                    store.showToast(isEn() ? "Moved from Inbox to Later" : "Перенесено из Входящих в «Позже»");
                  }
                } catch (err) {
                  console.warn("[jedi] moveItemJediBox failed:", err);
                  store.showToast(String(err));
                }
              }}
            >{t("jediToLater")}</button>
            <button
              type="button"
              class="jedi-pill-btn defer-btn"
              class:active={Boolean(det.defer_until && det.defer_until > Date.now())}
              use:jediHelpAction={"hide_7d"}
              onclick={async () => {
                try {
                  const updated = await api.moveItemJediBox(det.uid, "later", Date.now() + 7 * 86_400_000);
                  applyDetailIfActive(det.uid, updated);
                  await store.refreshAfterMutation(det.uid);
                  store.showToast(
                    isEn()
                      ? "Hidden for 7 days — will return to This Week automatically"
                      : "Скрыто на 7 дней — вернётся в «На этой неделе» автоматически",
                  );
                } catch (err) {
                  console.warn("[jedi] moveItemJediBox defer failed:", err);
                  store.showToast(String(err));
                }
              }}
            >⏳ {isEn() ? "Hide 7d" : "Скрыть 7д"}</button>
          </div>
        {/if}
        <button
          type="button"
          class="jedi-pill-btn green-toggle"
          class:active={Boolean(det.is_green)}
          use:jediHelpAction={"green_goal"}
          onclick={async () => {
            try {
              const updated = await api.setItemJediFlags({ uid: det.uid, isGreen: !det.is_green });
              applyDetailIfActive(det.uid, updated);
              await store.refreshAfterMutation(det.uid);
            } catch (err) {
              console.warn("[jedi] setItemJediFlags isGreen failed:", err);
              store.showToast(String(err));
            }
          }}
        >{det.is_green ? "🟢" : "○"} {isEn() ? "Toward goal" : "К цели"}</button>
        {#if (store.appPrefs.jedi_mode ?? "off") !== "off"}
          <button
            type="button"
            class="jedi-pill-btn"
            class:active={Boolean(det.is_project)}
            use:jediHelpAction={"project"}
            onclick={async () => {
              try {
                const updated = await api.setItemJediFlags({ uid: det.uid, isProject: !det.is_project });
                applyDetailIfActive(det.uid, updated);
                await store.refreshAfterMutation(det.uid);
              } catch (err) {
                console.warn("[jedi] setItemJediFlags isProject failed:", err);
                store.showToast(String(err));
              }
            }}
          >📁 {isEn() ? "Project" : "Проект"}</button>
          <button
            type="button"
            class="jedi-help-q"
            use:jediHelpAction={det.defer_until && det.defer_until > Date.now() ? "hide_7d" : det.jedi_box === "later" ? "later" : "hide_7d"}
            aria-label={isEn() ? "Help: Later vs Hide 7d" : "Справка: В позже vs Скрыть 7д"}
            onclick={(e) => {
              e.stopPropagation();
              const k = det.defer_until && det.defer_until > Date.now() ? "hide_7d" : det.jedi_box === "later" ? "later" : "hide_7d";
              jediHelp.togglePinned(k, e.currentTarget);
            }}
          >?</button>
          {#if isProjCard}
            <button
              type="button"
              class="jedi-pill-btn"
              class:active={structState === "filled"}
              disabled={structState === "filled"}
              title={structState === "empty" ? t("jediStructureRemove") : t("jediFlaneurTemplate")}
              onclick={() => {
                const res = toggleProjectStructure(contentDraft, isEn());
                if (res.status === "filled") return;
                contentDraft = res.next;
                if (view) {
                  view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: res.next } });
                }
                scheduleSave(["content"]);
                void flushPendingSave();
                store.showToast(res.status === "removed" ? (isEn() ? "Empty structure removed" : "Пустая структура убрана") : (isEn() ? "Structure added" : "Структура добавлена"));
              }}
            >{structState === "filled" ? t("jediStructureAdded") : structState === "empty" ? t("jediStructureRemove") : t("jediFlaneurTemplate")}</button>
          {/if}
        {/if}
      </div>
    {/if}

    {#each sectionOrder as secId (secId)}
      {#if secId === "notes"}
        {@const isNoteEmptyRead = viewMode === "read" && !contentDraft.trim() && !isFullscreen}
        <div class="notes-section" class:collapsed={notesCollapsed} class:is-fullscreen={isFullscreen} class:note-mode={isNoteMode && !isFullscreen}>
          <div class="notes-head" class:with-wc={isFullscreen && isTauriRuntime() && platform.caps.is_desktop} data-tauri-drag-region={isFullscreen ? "" : undefined}>
            {#if isFullscreen}
              <div class="fs-note-title truncate" data-tauri-drag-region>{titleDraft || det.title}</div>
            {:else}
              <button type="button" class="notes-collapse-btn" onclick={toggleNotesCollapsed}>
                <Icon name={notesCollapsed ? "chevron-right" : "chevron-down"} size={12} />
                <span>{t("notesAndDesc")}</span>
              </button>
            {/if}
            <div class="notes-head-acts">
              <button
                type="button"
                class="notes-mode-btn"
                onclick={() => void toggleViewMode()}
                title="Ctrl+E"
              >
                <Icon name={viewMode === "read" ? "edit" : "book"} size={12} />
                <span>{viewMode === "read" ? t("editMode") : t("readMode")}</span>
              </button>
              <button
                type="button"
                class="notes-mode-btn"
                class:active={isFullscreen}
                onclick={() => (isFullscreen = !isFullscreen)}
                title={isFullscreen ? (isEn() ? "Exit expanded note (Esc)" : "Свернуть заметку (Esc)") : (isEn() ? "Expand note inside window" : "Развернуть заметку на всё окно")}
                aria-label={isFullscreen ? (isEn() ? "Exit expanded note" : "Свернуть заметку") : (isEn() ? "Expand note" : "Развернуть заметку")}
              >
                <Icon name={isFullscreen ? "minimize" : "maximize"} size={12} />
              </button>
            </div>
          </div>
          {#if !notesCollapsed || isFullscreen}
            <div
              class="notes-body"
              class:is-auto={notesManualHeight === null && !isFullscreen && !isNoteEmptyRead}
              class:note-mode-flex={isNoteMode && !isFullscreen && !isNoteEmptyRead}
              class:is-empty-note={isNoteEmptyRead}
              class:is-expanded-note={isFullscreen}
              bind:this={notesBodyEl}
              ondblclick={handleEditViewDblClick}
              style={isFullscreen || isNoteEmptyRead
                ? undefined
                : notesManualHeight !== null
                  ? (viewMode === "read" ? `min-height: ${notesManualHeight}px;` : `height: ${notesManualHeight}px;`)
                  : undefined}
            >
              {#if viewMode === "edit"}
                <div
                  class="editor-box"
                  class:no-line-numbers={!store.appPrefs.editor_show_line_numbers}
                  class:is-auto={notesManualHeight === null && !isFullscreen}
                  style={isFullscreen
                    ? "height: 100%;"
                    : notesManualHeight !== null
                      ? `height: ${notesManualHeight}px;`
                      : undefined}
                  bind:this={editorHost}
                ></div>
              {:else}
                <div
                  class="md-read-view"
                  role="region"
                  aria-label={isEn() ? "Note read mode" : "Режим чтения заметки"}
                  onclick={handleReadViewClick}
                  ondblclick={handleReadViewDblClick}
                >
                  {@html renderedReadHtml}
                </div>
              {/if}
            </div>
            {#if !isFullscreen && !isNoteEmptyRead}
            <div
              class="notes-resize-handle"
              class:active={resizingNotes}
              role="separator"
              aria-orientation="horizontal"
              onpointerdown={startNotesResize}
              ondblclick={resetNotesAutoHeight}
              title={isEn() ? "Drag to resize · Double-click to reset auto-height" : "Потяните для изменения высоты · Двойной клик — сброс к авто-высоте"}
            >
              <span></span>
            </div>
            {/if}
          {/if}
        </div>

      {:else if secId === "subtasks" && (!isNoteMode || det.subtasks.length > 0)}
        {@const doneSubCount = det.subtasks.filter((s) => s.status === "completed" || s.status === "cancelled").length}
        {@const effectiveShowDoneSubs = subtasksShowDoneOverride !== null ? subtasksShowDoneOverride : showCompletedInCard}
        {@const visibleSubtasks = effectiveShowDoneSubs ? det.subtasks : det.subtasks.filter((s) => s.status !== "completed" && s.status !== "cancelled")}
        {@const isProjectLike = Boolean(det.is_project) || det.subtasks.length > 0}
        {@const projPausedUntil = det.defer_until && det.defer_until > Date.now() ? det.defer_until : null}
        {@const weekCutoff = Date.now() + 7 * 86_400_000}
        {@const hasStepThisWeek = det.subtasks.some((s) => {
          if (s.status !== "open") return false;
          if (s.jedi_box === "must_today" || s.jedi_box === "can_week") return true;
          if (s.due_at) {
            const ms = Date.parse(s.due_at);
            return !Number.isNaN(ms) && ms <= weekCutoff;
          }
          return false;
        })}
        {@const incubatorList = (store.sidebar?.lists ?? []).find((l) => l.list_role === "incubator")}
        {@const aiReady = isAiConfigured(store.appPrefs, platform.caps.is_desktop, store.syncConfigured)}
        <div class="subtasks-box">
          <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;">
            <button type="button" class="notes-collapse-btn sub-header tabular" onclick={toggleSubtasksCollapsed}>
              <Icon name={subtasksCollapsed ? "chevron-right" : "chevron-down"} size={12} />
              <span>{t("subtasks")}{det.subtasks.length > 0 || store.appPrefs.show_empty_section_counters ? ` (${det.subtasks.filter((s) => s.status === "completed").length}/${det.subtasks.length})` : ""}</span>
            </button>
            {#if doneSubCount > 0}
              <button
                type="button"
                class="jedi-pill-btn sub-done-toggle"
                class:active={effectiveShowDoneSubs}
                onclick={() => (subtasksShowDoneOverride = !effectiveShowDoneSubs)}
                title={isEn() ? "Show or hide completed subtasks" : "Показать или скрыть выполненные подзадачи"}
              >
                {effectiveShowDoneSubs
                  ? (isEn() ? `Hide done (${doneSubCount})` : `Скрыть выполненные (${doneSubCount})`)
                  : (isEn() ? `Completed (${doneSubCount})` : `Выполненные (${doneSubCount})`)}
              </button>
            {/if}
          </div>
          {#if jediEnabled && isProjectLike && det.kind !== "note" && projPausedUntil}
            <div class="jedi-proj-action-box paused">
              <span>⏸ {isEn() ? `Project paused until ${new Date(projPausedUntil).toLocaleDateString()}` : `Проект на паузе до ${new Date(projPausedUntil).toLocaleDateString("ru-RU")}`}</span>
              <button
                type="button"
                class="jedi-pill-btn"
                onclick={async () => {
                  const updated = await api.setItemJediFlags({ uid: det.uid, clearDeferUntil: true });
                  applyDetailIfActive(det.uid, updated);
                  await store.refreshAfterMutation(det.uid);
                }}
              >{t("jediResumeProject")}</button>
            </div>
          {:else if jediEnabled && isProjectLike && det.kind !== "note" && !hasStepThisWeek}
            <div class="jedi-proj-action-box" use:popoverScope={{ id: "jedi-proj-hint", open: projHintOpen, close: () => { projHintOpen = false; } }}>
              <div class="jedi-proj-act-head">
                <div class="jedi-proj-act-txt">
                  {isEn()
                    ? "No concrete step planned this week — add 1 simple step or pause the project."
                    : "По проекту нет шага на эту неделю — добавьте 1 простой шаг или поставьте проект на паузу."}
                </div>
                <button
                  type="button"
                  class="jedi-info-btn"
                  onclick={() => (projHintOpen = !projHintOpen)}
                  aria-label={isEn() ? "Why this helps" : "Зачем это нужно"}
                  title={isEn() ? "Why every active project needs 1 weekly step" : "Зачем активному проекту нужен 1 шаг на неделю"}
                ><Icon name="info" size={13} /></button>
              </div>
              {#if projHintOpen}
                <div class="jedi-proj-info-pop">
                  {isEn()
                    ? "An active project without a clear next step sits in the back of your mind and creates quiet stress. Keep 3–5 active projects, each with 1 small step this week — pause everything else."
                    : "Активный проект без понятного ближайшего шага создаёт фоновое напряжение. Держите 3–5 активных проектов, в каждом — 1 простой шаг на эту неделю; остальные спокойно ставьте на паузу."}
                </div>
              {/if}
              <div class="jedi-proj-act-btns">
                <button
                  type="button"
                  class="jedi-pill-btn active"
                  onclick={async () => {
                    pendingSubtaskForWeek = true;
                    subtasksCollapsed = false;
                    await tick();
                    subtaskInputEl?.focus();
                    subtaskInputEl?.scrollIntoView({ block: "nearest" });
                  }}
                >+ {isEn() ? "Add step for this week" : "Добавить шаг на неделю"}</button>
                <button
                  type="button"
                  class="jedi-pill-btn"
                  onclick={async () => {
                    const updated = await api.setItemJediFlags({ uid: det.uid, deferUntilMs: Date.now() + 14 * 86_400_000 });
                    applyDetailIfActive(det.uid, updated);
                    await store.refreshAfterMutation(det.uid);
                    store.showToast(isEn() ? "Paused for 2 weeks" : "Проект на паузе (2 нед)");
                  }}
                >{isEn() ? "Pause 2w" : "На паузу (2 нед)"}</button>
                <button
                  type="button"
                  class="jedi-pill-btn"
                  onclick={async () => {
                    const updated = await api.setItemJediFlags({ uid: det.uid, deferUntilMs: Date.now() + 30 * 86_400_000 });
                    applyDetailIfActive(det.uid, updated);
                    await store.refreshAfterMutation(det.uid);
                    store.showToast(isEn() ? "Paused for 1 month" : "Проект на паузе (1 мес)");
                  }}
                >{isEn() ? "Pause 1m" : "На паузу (1 мес)"}</button>
                {#if incubatorList}
                  <button
                    type="button"
                    class="jedi-pill-btn"
                    onclick={async () => {
                      await api.moveItemToList(det.uid, incubatorList.uid);
                      await store.refreshAfterMutation(det.uid);
                      store.showToast(isEn() ? "Moved to Incubator" : "Перенесено в Инкубатор");
                    }}
                  >{t("jediToIncubator")}</button>
                {/if}
                {#if aiReady}
                  <button
                    type="button"
                    class="jedi-pill-btn ai-subtle"
                    onclick={() =>
                      store.openAiPanel(
                        "task",
                        det.uid,
                        det.title,
                        isEn()
                          ? "Extract 1–2 concrete next physical steps (10–20 min) for this week from this project."
                          : "Вытащи из этого проекта 1–2 простых ближайших шага (на 10–20 мин) на эту неделю.",
                      )}
                  ><Icon name="sparkles" size={11} /> <span>{isEn() ? "Suggest step" : "Подсказать шаг"}</span></button>
                {/if}
              </div>
            </div>
          {/if}
          {#if !subtasksCollapsed}
            <form class="chk-add" onsubmit={addSubtask}>
              <input type="text" bind:this={subtaskInputEl} bind:value={newSubTitle} placeholder={t("addSubtask")} />
            </form>
            {#each visibleSubtasks as sub (sub.uid)}
              {@const subDue = overdueBadge(sub.due_at, Boolean(sub.all_day), sub.status)}
              {@const subPrio = prioMeta(sub.priority)}
              <div
                class="chk-row sub-ctx-row sub-compact-row"
                oncontextmenu={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  store.contextMenu = { x: e.clientX, y: e.clientY, item: sub, refreshUid: det.uid };
                }}
              >
                <button
                  class="chk-mini"
                  class:checked={sub.status === "completed"}
                  style="border-color: {sub.status === 'completed' ? 'var(--chk-done-border)' : subPrio.color};"
                  onclick={async () => {
                    await store.toggleComplete(sub.uid);
                  }}
                >
                  {#if sub.status === "completed"}
                    <svg class="tl-chk-svg" viewBox="0 0 16 16" aria-hidden="true">
                      <path d="M3.2 8.4L6.4 11.6L12.8 4.8" />
                    </svg>
                  {/if}
                </button>
                {#if sub.pinned}
                  <Icon name="pin" size={11} color="var(--accent-text)" />
                {/if}
                <button class="sub-link truncate" class:done={sub.status === "completed"} onclick={() => navigateToItem(sub.uid)}>
                  {#each splitTextWithLinks(sub.title) as part}
                    {#if part.kind === "text"}
                      {part.text}
                    {:else}
                      <span class="inline-link-with-copy">
                        <span class="sub-inline-link" title={part.target}>{part.label}</span>
                        <button
                          type="button"
                          class="link-copy-mini"
                          onclick={(e) => void copyLinkTarget(part.target, e)}
                          title={isEn() ? `Copy: ${part.target}` : `Копировать: ${part.target}`}
                          aria-label={isEn() ? "Copy link" : "Копировать ссылку"}
                        >
                          <Icon name="copy" size={10} />
                        </button>
                      </span>
                    {/if}
                  {/each}
                </button>
                {#if subDue}
                  <span class="sub-meta-due tabular" class:overdue={subDue.overdue}>{subDue.text}</span>
                {/if}
                {#if sub.list_uid && sub.list_uid !== det.list_uid && sub.list_name}
                  <span class="sub-meta-tag">{sub.list_name}</span>
                {/if}
                {#if sub.subtask_total > 0}
                  <span class="sub-meta-cnt tabular">↳{sub.subtask_done}/{sub.subtask_total}</span>
                {/if}
                {#if jediEnabled && sub.status === "open" && sub.kind !== "note"}
                  <button
                    type="button"
                    class="sub-jedi-btn"
                    class:active={sub.jedi_box === "can_week"}
                    onclick={async (e) => {
                      e.stopPropagation();
                      await api.moveItemJediBox(sub.uid, "can_week");
                      await store.refreshAfterMutation(det.uid);
                    }}
                    title={isEn() ? "Add to This Week" : "Добавить на эту неделю"}
                  >{isEn() ? "+ Week" : "+ На неделю"}</button>
                  <button
                    type="button"
                    class="sub-jedi-btn"
                    class:active={sub.jedi_box === "must_today"}
                    onclick={async (e) => {
                      e.stopPropagation();
                      await api.moveItemJediBox(sub.uid, "must_today");
                      await store.refreshAfterMutation(det.uid);
                    }}
                    title={isEn() ? "Add to Focus Today" : "Добавить в главные на сегодня"}
                  >{isEn() ? "+ Today" : "+ На сегодня"}</button>
                {/if}
                <button
                  type="button"
                  class="del-mini sub-more-btn"
                  onclick={(e) => {
                    e.stopPropagation();
                    store.contextMenu = { x: e.clientX, y: e.clientY, item: sub, refreshUid: det.uid };
                  }}
                  title={isEn() ? "Subtask actions" : "Действия с подзадачей"}
                  aria-label={isEn() ? "Subtask actions" : "Действия с подзадачей"}
                >
                  <Icon name="more-horizontal" size={13} />
                </button>
                {#if platform.caps.multi_window}
                  <button
                    class="del-mini"
                    onclick={() => api.openPopoutWindow("item", sub.uid, sub.title, false)}
                    title={isEn() ? "Open subtask in separate window" : "Открыть подзадачу в отдельном окне"}
                  >
                    <Icon name="external-link" size={12} />
                  </button>
                {/if}
              </div>
            {/each}
          {/if}
        </div>

      {:else if secId === "checklist" && (!isNoteMode || det.checklist.length > 0)}
        <div class="checklist-box">
          <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;">
            <button type="button" class="notes-collapse-btn sub-header tabular" onclick={toggleChecklistCollapsed}>
              <Icon name={checklistCollapsed ? "chevron-right" : "chevron-down"} size={12} />
              <span>{t("checklist")}{det.checklist.length > 0 || store.appPrefs.show_empty_section_counters ? ` (${det.checklist.filter((c) => c.completed).length}/${det.checklist.length})` : ""}</span>
            </button>
            {#if jediEnabled && det.checklist.length > 0}
              <div style="display:flex;align-items:center;gap:4px;font-size:11px;">
                {#if jediReviewTimer && jediReviewTimer.item_uid === det.uid}
                  <button
                    type="button"
                    class="chk-review-pill active tabular"
                    onclick={() => void stopJediReview()}
                    title={isEn() ? "Stop review timer" : "Остановить таймер обзора"}
                  >
                    ⏱️ {String(Math.floor(jediReviewTimer.remaining_secs / 60)).padStart(2, "0")}:{String(jediReviewTimer.remaining_secs % 60).padStart(2, "0")} ■
                  </button>
                {:else}
                  <button type="button" class="chk-review-pill" onclick={() => void startJediReview(5, det.uid, det.title)}>⏱️ {t("jediReview5m")}</button>
                  <button type="button" class="chk-review-pill" onclick={() => void startJediReview(15, det.uid, det.title)}>15м</button>
                {/if}
              </div>
            {/if}
          </div>
          {#if jediEnabled && jediReviewDoneSummary && jediReviewDoneSummary.item_uid === det.uid && det.checklist.some((c) => !c.completed)}
            <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;margin:6px 0;padding:6px 10px;border-radius:8px;border:1px solid var(--accent-border);background:var(--accent-soft);font-size:12px;">
              <span>{isEn() ? "Review timer finished!" : "Таймер обзора завершён!"}</span>
              <div style="display:flex;gap:6px;">
                <button
                  type="button"
                  class="chk-review-pill active"
                  disabled={jediReviewBusy}
                  onclick={() => void spawnTasksFromUnchecked(det)}
                >
                  {t("jediReviewSpawnTasks").replace("{n}", String(det.checklist.filter((c) => !c.completed).length))}
                </button>
                <button
                  type="button"
                  class="chk-review-pill"
                  onclick={() => {
                    jediReviewDoneSummary = null;
                    void api.dismissPendingPomodoroSummary().catch(() => {});
                  }}
                >×</button>
              </div>
            </div>
          {/if}
          {#if !checklistCollapsed}
          <form class="chk-add" onsubmit={addCheck}>
            <input type="text" bind:value={newCheckTitle} placeholder={t("addChecklistItem")} />
          </form>
          {#each det.checklist as chk, cIdx (chk.id)}
            <div
              class="chk-row"
              class:drag-over={dragOverChkId === chk.id}
              class:touch-dragging={touchDragChkId === chk.id}
              data-chk-id={chk.id}
              draggable={!platform.caps.is_mobile && editingChkId !== chk.id}
              ondragstart={(e) => {
                dragChkId = chk.id;
                e.dataTransfer?.setData("text/plain", chk.id);
              }}
              ondragover={(e) => {
                if (dragChkId && dragChkId !== chk.id) {
                  e.preventDefault();
                  dragOverChkId = chk.id;
                }
              }}
              ondragleave={() => {
                if (dragOverChkId === chk.id) dragOverChkId = null;
              }}
              ondrop={(e) => {
                e.preventDefault();
                void dropChecklistItem(det.uid, chk.id);
              }}
              ondragend={() => {
                dragChkId = null;
                dragOverChkId = null;
              }}
              ontouchstart={(e) => onChkTouchStart(e, chk.id)}
              ontouchmove={onChkTouchMove}
              ontouchend={() => onChkTouchEnd(det.uid)}
              ontouchcancel={() => onChkTouchEnd(det.uid)}
            >
              {#if !platform.caps.is_mobile && det.checklist.length > 1}
                <span class="chk-grip" title={isEn() ? "Drag to reorder" : "Перетащите для сортировки"} aria-hidden="true">⋮⋮</span>
              {/if}
              <button
                class="chk-mini"
                class:checked={chk.completed}
                onclick={() => void handleChecklistToggle(det.uid, chk.id)}
              >
                {#if chk.completed}
                  <svg class="tl-chk-svg" viewBox="0 0 16 16" aria-hidden="true">
                    <path d="M3.2 8.4L6.4 11.6L12.8 4.8" />
                  </svg>
                {/if}
              </button>
              {#if editingChkId === chk.id}
                <input
                  type="text"
                  class="chk-edit-inp"
                  bind:value={editingChkTitle}
                  autofocus
                  onkeydown={(e) => {
                    if (e.key === "Enter") {
                      e.preventDefault();
                      void saveEditedChecklistItem(det.uid, chk.id);
                    } else if (e.key === "Escape") {
                      e.preventDefault();
                      editingChkId = null;
                    }
                  }}
                  onblur={() => void saveEditedChecklistItem(det.uid, chk.id)}
                />
              {:else}
                <span
                  class="chk-title"
                  class:done={chk.completed}
                  role="button"
                  tabindex="0"
                  onclick={() => {
                    editingChkId = chk.id;
                    editingChkTitle = chk.title;
                  }}
                  onkeydown={(e) => {
                    if (e.key === "Enter") {
                      editingChkId = chk.id;
                      editingChkTitle = chk.title;
                    }
                  }}
                  title={isEn() ? "Click to edit" : "Нажмите для редактирования"}
                >
                  {#each splitTextWithLinks(chk.title) as part}
                    {#if part.kind === "text"}
                      {part.text}
                    {:else}
                      <span class="inline-link-with-copy">
                        <a
                          class="chk-inline-link"
                          href={part.kind === "url" ? part.target : undefined}
                          title={part.target}
                          onclick={(e) => {
                            e.preventDefault();
                            e.stopPropagation();
                            void handleOpenLink(part.kind === "path" ? "path" : "url", part.target);
                          }}
                        >
                          {part.label}
                        </a>
                        <button
                          type="button"
                          class="link-copy-mini"
                          onclick={(e) => void copyLinkTarget(part.target, e)}
                          title={isEn() ? `Copy: ${part.target}` : `Копировать: ${part.target}`}
                          aria-label={isEn() ? "Copy link" : "Копировать ссылку"}
                        >
                          <Icon name="copy" size={10} />
                        </button>
                      </span>
                    {/if}
                  {/each}
                </span>
              {/if}
              {#if chk.reminder_at}
                <span class="chk-rem-badge tabular" title={chk.reminder_at}>
                  <Icon name="bell" size={10} color="var(--accent-text)" />
                  {formatDateTimeByPrefs(chk.reminder_at, false, store.appPrefs.date_time, true)}
                </span>
              {/if}
              {#if !platform.caps.is_mobile}
                <button
                  class="del-mini"
                  onclick={() => {
                    editingChkId = chk.id;
                    editingChkTitle = chk.title;
                  }}
                  title={isEn() ? "Edit checklist item" : "Редактировать пункт"}
                >
                  <Icon name="edit" size={11} />
                </button>
              {/if}
              <button
                class="del-mini"
                class:mob-chk-act={platform.caps.is_mobile}
                onclick={() => {
                  chkRemEditId = chkRemEditId === chk.id ? null : chk.id;
                  chkRemDraft = toLocalInput(chk.reminder_at);
                }}
                title={isEn() ? "Reminder for checklist item" : "Напоминание для шага чек-листа"}
              >
                <Icon name="bell" size={12} color={chk.reminder_at ? "var(--accent-text)" : "currentColor"} />
              </button>
              <button
                class="del-mini"
                class:mob-chk-act={platform.caps.is_mobile}
                onclick={async () => {
                  const targetUid = det.uid;
                  store.markLocalMutation();
                  const updated = await api.deleteChecklistItem(targetUid, chk.id);
                  applyDetailIfActive(targetUid, updated);
                  store.invalidateCache();
                  await Promise.all([
                    store.refreshSidebar(),
                    standalone ? Promise.resolve() : store.loadView(store.currentView, false, true),
                  ]);
                  store.scheduleAutoSync();
                }}
              >
                <Icon name="close" size={12} />
              </button>
            </div>
            {#if chkRemEditId === chk.id}
              <div class="chk-rem-edit dtp-pop-inline">
                <DateTimePicker
                  value={chkRemDraft ? new Date(chkRemDraft).toISOString() : null}
                  allDay={false}
                  lang={store.appPrefs.language}
                  showTime={true}
                  showPresets={true}
                  onApply={(iso) => {
                    chkRemDraft = iso ? toLocalInput(iso) : "";
                    void saveChecklistReminder(chk.id);
                  }}
                  onCancel={() => (chkRemEditId = null)}
                />
              </div>
            {/if}
          {/each}
          {#if checklistPromptUid === det.uid && det.status === "open" && det.checklist.length > 0 && det.checklist.every((c) => c.completed)}
            <div class="chk-complete-banner">
              <span>{isEn() ? `All items completed (${det.checklist.length}/${det.checklist.length}). Complete this task?` : `Все пункты выполнены (${det.checklist.length}/${det.checklist.length}). Завершить задачу?`}</span>
              <div class="chk-cb-btns">
                <button
                  type="button"
                  class="cb-yes"
                  onclick={async () => {
                    checklistPromptUid = null;
                    await store.toggleComplete(det.uid);
                  }}
                >
                  {isEn() ? "Complete" : "Завершить"}
                </button>
                <button type="button" class="cb-no" onclick={() => (checklistPromptUid = null)}>
                  {isEn() ? "Keep open" : "Оставить"}
                </button>
              </div>
            </div>
          {/if}
          {/if}
        </div>
      {/if}
    {/each}

    {#if !isNoteMode || det.attachments.length > 0}
    <div class="att-box">
      {#if det.attachments.length === 0 && !store.appPrefs.show_empty_section_counters}
        <div class="att-head-row" style="justify-content:flex-start;gap:8px;">
          <div style="position:relative;display:inline-flex;">
            <button
              type="button"
              class="att-add-mini"
              onclick={() => void attachFile()}
              onmouseenter={() => { attachTipOpen = true; void ensureVpsQuotaTooltip(); }}
              onmouseleave={() => { attachTipOpen = false; }}
              onfocus={() => { attachTipOpen = true; void ensureVpsQuotaTooltip(); }}
              onblur={() => { attachTipOpen = false; }}
              title={attachQuotaTooltipText}
            >
              <Icon name="paperclip" size={12} /> <span>{isEn() ? "Attach file" : "Прикрепить вложение"}</span>
            </button>
            {#if attachTipOpen}
              <div
                class="att-quota-tip"
                role="tooltip"
                style="position:absolute;left:0;bottom:calc(100% + 6px);z-index:40;min-width:230px;max-width:300px;padding:7px 9px;border-radius:8px;background:var(--bg-overlay);border:1px solid var(--border-default);box-shadow:0 8px 24px rgba(0,0,0,0.45);font-size:11px;line-height:1.35;color:var(--ink-secondary);pointer-events:none;"
              >
                {attachQuotaTooltipText}
              </div>
            {/if}
          </div>
          {#if uploadingAtt}
            <span class="att-hint">{isEn() ? "Compressing…" : "Сжатие…"}</span>
          {/if}
        </div>
      {:else}
        <div class="att-head-row">
          <div
            class="sub-header"
            title={attachQuotaTooltipText}
          >{t("attachments")}{det.attachments.length > 0 || store.appPrefs.show_empty_section_counters ? ` (${det.attachments.length})` : ""}</div>
          <div class="att-head-actions">
            {#if uploadingAtt}
              <span class="att-hint">{isEn() ? "Compressing…" : "Сжатие…"}</span>
            {/if}
            <div style="position:relative;display:inline-flex;">
              <button
                type="button"
                class="att-add-mini"
                onclick={() => void attachFile()}
                onmouseenter={() => { attachTipOpen = true; void ensureVpsQuotaTooltip(); }}
                onmouseleave={() => { attachTipOpen = false; }}
                onfocus={() => { attachTipOpen = true; void ensureVpsQuotaTooltip(); }}
                onblur={() => { attachTipOpen = false; }}
                title={attachQuotaTooltipText}
              >
                <Icon name="paperclip" size={12} /> <span>{t("attachFile")}</span>
              </button>
              {#if attachTipOpen}
                <div
                  class="att-quota-tip"
                  role="tooltip"
                  style="position:absolute;right:0;bottom:calc(100% + 6px);z-index:40;min-width:230px;max-width:300px;padding:7px 9px;border-radius:8px;background:var(--bg-overlay);border:1px solid var(--border-default);box-shadow:0 8px 24px rgba(0,0,0,0.45);font-size:11px;line-height:1.35;color:var(--ink-secondary);pointer-events:none;"
                >
                  {attachQuotaTooltipText}
                </div>
              {/if}
            </div>
          </div>
        </div>
      {/if}
      {#if uploadingAtt}
        <div class="att-uploading-row" role="status" aria-live="polite">
          <span class="att-spinner" aria-hidden="true"></span>
          <span>{isEn() ? "Uploading and compressing attachment…" : "Загрузка и сжатие вложения…"}</span>
        </div>
      {/if}
      {#if det.attachments.length > 0}
        <div class="att-grid">
          {#each det.attachments as att (att.id)}
            {@const badge = attachmentBadge(att.file_type, att.file_name)}
            <div class="att-card">
              <button
                type="button"
                class="att-card-main"
                onclick={() => void openAttClick(att)}
                title={att.file_name ?? att.id}
              >
                {#if previewUrls[att.id]}
                  <img class="att-card-img" src={previewUrls[att.id]} alt={att.file_name ?? att.id} />
                {:else if isImageAttachment(att.file_type, att.file_name)}
                  <div class="att-card-badge" style="background: color-mix(in srgb, #38bdf8 22%, var(--bg-void)); color: #38bdf8;">
                    IMG
                  </div>
                {:else}
                  <div class="att-card-badge" style="background: color-mix(in srgb, {badge.color} 22%, var(--bg-void)); color: {badge.color};">
                    {badge.label}
                  </div>
                {/if}
                <div class="att-card-meta">
                  <span class="att-name truncate">{att.file_name ?? att.id}</span>
                  <span class="att-meta tabular">
                    {#if att.size_bytes}{(att.size_bytes / 1024).toFixed(1)} KB{:else}{badge.label}{/if}
                    {#if !att.available && att.sha256} · VPS{/if}
                  </span>
                </div>
              </button>
              <div class="att-card-acts">
                <button
                  type="button"
                  class="att-save-btn"
                  onclick={(e) => void saveAttCopy(att.id, e)}
                  title={isEn() ? "Save attachment" : "Сохранить вложение"}
                  aria-label={isEn() ? "Save attachment" : "Сохранить вложение"}
                >
                  <Icon name="download" size={12} />
                </button>
                <button
                  type="button"
                  class="att-del-btn"
                  onclick={(e) => void removeAttachmentItem(att.id, e)}
                  title={isEn() ? "Delete attachment" : "Удалить вложение"}
                >
                  <Icon name="close" size={12} />
                </button>
              </div>
            </div>
          {/each}
        </div>
        {#if pdfAttachments.length > 0}
          {#each pdfAttachments as pdfAtt (pdfAtt.id)}
            <PdfViewer itemUid={det.uid} attId={pdfAtt.id} fileName={pdfAtt.file_name ?? "document.pdf"} />
          {/each}
        {/if}
      {/if}
    </div>
    {/if}

    {#if store.appPrefs.show_activity_log !== false}
      <div class="activity-box">
        <button class="sub-toggle" onclick={toggleActivity}>
          <Icon name={activityOpen ? "chevron-down" : "chevron-right"} size={12} />
          <span>{t("activityLog")}{#if activityOpen} ({activityList.length}){/if}</span>
        </button>
        {#if activityOpen}
          <div class="act-list">
            {#each activityList as act (act.id)}
              <div class="act-row tabular">
                <span class="act-kind">{act.action}</span>
                {#if act.detail}<span class="act-det truncate">{act.detail}</span>{/if}
                <span class="act-tm">{formatDateTimeByPrefs(act.created_at, false, store.appPrefs.date_time, true)}</span>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    {/if}

    </div>

    <div class="detail-footer">
      {#if toolbarOpen && (platform.caps.is_desktop || viewMode === "edit")}
        <div class="toolbar-float">
          <EditorToolbar
            editorView={view}
            {isFullscreen}
            onToggleFullscreen={() => (isFullscreen = !isFullscreen)}
            onAttachFile={attachFile}
            onCollapse={toggleToolbarGlobal}
          />
        </div>
      {/if}

      {#if det.created_at || det.updated_at}
        <div class="meta-dates tabular">
          {#if det.created_at}
            <span>{t("created")}: {formatDateTimeByPrefs(det.created_at, false, store.appPrefs.date_time, true)}</span>
          {/if}
          {#if det.updated_at}
            <span>· {t("updated")}: {formatDateTimeByPrefs(det.updated_at, false, store.appPrefs.date_time, true)}</span>
          {/if}
        </div>
      {/if}

      <div class="footer-bar">
        <button
          type="button"
          class="footer-list meta-list-btn icon-inline"
          onclick={(e) => (metaPicker = { mode: "list", x: e.clientX, y: e.clientY })}
          title={isEn() ? "Move to another list" : "Переместить в другой список"}
        >
          <Icon name="folder" size={13} /> {det.list_name ?? det.list_uid}
        </button>
        <div class="footer-btns">
          {#if platform.caps.multi_window}
            <button
              type="button"
              class="ft-btn"
              class:active={Boolean(store.appPrefs.popout_hide_top_bar)}
              onclick={() => void store.saveAppPrefs({ popout_hide_top_bar: !store.appPrefs.popout_hide_top_bar })}
              title={store.appPrefs.popout_hide_top_bar
                ? (isEn() ? "Show popout top dock bar (all windows)" : "Показать верхний док во всех окнах")
                : (isEn() ? "Hide popout top dock bar (all windows)" : "Скрыть верхний док во всех окнах")}
              aria-label={isEn() ? "Toggle popout top dock bar (all windows)" : "Скрыть/показать верхний док во всех окнах"}
            >
              <Icon name="panel-top" size={13} />
            </button>
          {/if}
          <button
            type="button"
            class="ft-btn"
            class:active={store.appPrefs.show_activity_log !== false}
            onclick={() => void store.saveAppPrefs({ show_activity_log: !(store.appPrefs.show_activity_log !== false) })}
            title={isEn() ? "Show/hide Activity Log in task card" : "Показать/скрыть историю изменений в карточке"}
            aria-label={isEn() ? "Toggle Activity Log" : "Переключить историю изменений"}
          >
            <Icon name="clock" size={13} />
          </button>
          <button
            class="ft-btn"
            class:active={toolbarOpen}
            onclick={toggleToolbarGlobal}
            title={isEn() ? "Text formatting toolbar (all tabs)" : "Панель форматирования текста (во всех вкладках)"}
          >
            <u>A</u>
          </button>
          <button class="ft-btn" onclick={() => exportCurrentMd(true)} title={isEn() ? "Copy task as Markdown (.md)" : "Копировать задачу в Markdown (.md)"}>
            <Icon name="copy" size={14} />
          </button>
        </div>
      </div>
    </div>
  {:else}
    <div class="empty-detail">{t("selectDetail")}</div>
  {/if}

  {#if linkParentOpen && store.selectedDetail}
    {@const cur = store.selectedDetail}
    {@const candidates = store.items
      .filter((it) => it.uid !== cur.uid && !cur.subtasks.some((s) => s.uid === it.uid))
      .filter((it) => !linkParentQuery.trim() || it.title.toLowerCase().includes(linkParentQuery.trim().toLowerCase()))
      .slice(0, 24)}
    <div class="lp-backdrop" role="presentation" onclick={() => (linkParentOpen = false)}>
      <div class="lp-modal hairline-panel" role="dialog" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (linkParentOpen = false)}>
        <div class="lp-head">
          <span>{isEn() ? "Link parent task" : "Связать родительскую задачу"}</span>
          <button type="button" class="hdr-btn" onclick={() => (linkParentOpen = false)}><Icon name="close" size={14} /></button>
        </div>
        <input class="lp-search" type="text" bind:value={linkParentQuery} placeholder={isEn() ? "Search task..." : "Поиск задачи..."} />
        {#if cur.parent_uid}
          <button
            type="button"
            class="lp-unlink"
            onclick={async () => {
              await api.linkParentItem(cur.uid, null);
              await store.refreshAfterMutation(cur.uid);
              linkParentOpen = false;
              store.showToast(isEn() ? "Parent task unlinked" : "Связь с родителем снята");
            }}
          >
            {isEn() ? "Unlink current parent task" : "Отвязать текущую родительскую задачу"}
          </button>
        {/if}
        <div class="lp-list">
          {#each candidates as c (c.uid)}
            <button
              type="button"
              class="lp-row"
              class:selected={c.uid === cur.parent_uid}
              onclick={async () => {
                await api.linkParentItem(cur.uid, c.uid);
                await store.refreshAfterMutation(cur.uid);
                linkParentOpen = false;
                store.showToast(isEn() ? `Linked to "${c.title}"` : `Связано с «${c.title}»`);
              }}
            >
              <span class="truncate">{c.title}</span>
              {#if c.uid === cur.parent_uid}<Icon name="check" size={13} color="var(--accent-text)" />{/if}
            </button>
          {/each}
        </div>
      </div>
    </div>
  {/if}

  {#if metaPicker && store.selectedDetail}
    <InlineMetaPicker
      open={true}
      mode={metaPicker.mode}
      anchorX={metaPicker.x}
      anchorY={metaPicker.y}
      itemUid={store.selectedDetail.uid}
      currentListUid={store.selectedDetail.list_uid}
      currentTags={store.selectedDetail.tags}
      onClose={() => (metaPicker = null)}
    />
  {/if}

  {#if lightboxAtt}
    <div
      class="lb-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={lightboxAtt.name}
      tabindex="-1"
      onclick={() => (lightboxAtt = null)}
      onkeydown={(e) => e.key === "Escape" && (lightboxAtt = null)}
    >
      <div class="lb-toolbar" role="presentation" onclick={(e) => e.stopPropagation()}>
        <span class="lb-title truncate">{lightboxAtt.name}</span>
        <div class="lb-actions">
          <button
            type="button"
            class="lb-btn"
            onclick={() => {
              if (lightboxAtt) lightboxAtt = { ...lightboxAtt, zoomed: !lightboxAtt.zoomed };
            }}
            title={lightboxAtt.zoomed ? (isEn() ? "Fit to screen" : "По размеру окна") : (isEn() ? "Zoom in" : "Увеличить")}
          >
            <Icon name={lightboxAtt.zoomed ? "minimize" : "maximize"} size={14} />
          </button>
          {#if platform.caps.is_desktop}
            <button
              type="button"
              class="lb-btn"
              onclick={() => lightboxAtt && void openAtt(lightboxAtt.attId)}
              title={isEn() ? "Open in external app" : "Открыть во внешней программе"}
            >
              <Icon name="external-link" size={14} />
            </button>
          {/if}
          <button
            type="button"
            class="lb-btn"
            onclick={() => lightboxAtt && void saveAttCopy(lightboxAtt.attId)}
            title={isEn() ? "Save / Download" : "Сохранить / Скачать"}
          >
            <Icon name="download" size={14} />
          </button>
          <button
            type="button"
            class="lb-btn"
            onclick={() => (lightboxAtt = null)}
            title={isEn() ? "Close (Esc)" : "Закрыть (Esc)"}
          >
            <Icon name="close" size={15} />
          </button>
        </div>
      </div>
      <div class="lb-stage" role="presentation" onclick={(e) => e.stopPropagation()}>
        {#if lightboxAtt.src}
          <button
            type="button"
            class="lb-img-btn"
            onclick={() => {
              if (lightboxAtt) lightboxAtt = { ...lightboxAtt, zoomed: !lightboxAtt.zoomed };
            }}
          >
            <img class="lb-img" class:zoomed={lightboxAtt.zoomed} src={lightboxAtt.src} alt={lightboxAtt.name} />
          </button>
        {:else if lightboxAtt.loading}
          <div class="lb-loading"><span class="att-spinner"></span> {isEn() ? "Loading image…" : "Загрузка изображения…"}</div>
        {:else}
          <div class="lb-loading">{isEn() ? "Preview unavailable" : "Предпросмотр недоступен"}</div>
        {/if}
      </div>
    </div>
  {/if}
</section>

<style>
  .detail-pane {
    flex: 1;
    min-width: 460px;
    max-width: none;
    background: var(--bg-canvas);
    display: flex;
    flex-direction: column;
    height: 100%;
    padding: 12px 16px 8px;
    overflow-y: auto;
    gap: 10px;
    position: relative;
  }
  .detail-pane.compact-beside-ai {
    min-width: 380px;
  }
  .detail-pane.compact-beside-ai .detail-top {
    flex-wrap: wrap;
    row-gap: 4px;
  }
  .icon-inline {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .icon-only {
    display: inline-grid;
    place-items: center;
    padding: 5px 8px;
  }
  .detail-pane.standalone {
    width: 100%;
    max-width: none;
  }
  .detail-pane.fullscreen {
    position: fixed;
    inset: 0;
    width: 100%;
    max-width: none;
    z-index: 60;
    background: var(--bg-canvas);
    padding: 18px 28px;
  }
  .detail-pane.compact-overlay {
    position: fixed;
    right: 0;
    top: 0;
    bottom: 0;
    width: min(520px, calc(100vw - 56px));
    min-width: min(460px, calc(100vw - 56px));
    z-index: 52;
    background: var(--bg-canvas);
    border-left: 1px solid var(--border-subtle);
    box-shadow: -14px 0 42px rgba(0, 0, 0, 0.65);
  }
  .detail-top {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-wrap: nowrap;
    min-height: 44px;
    padding-bottom: 6px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .detail-top.with-wc {
    padding-right: 118px;
  }
  .hdr-chk {
    width: 18px;
    height: 18px;
    border-radius: 5px;
    border: 2px solid var(--ink-muted);
    display: grid;
    place-items: center;
    flex-shrink: 0;
    transition: background 0.12s, border-color 0.12s;
  }
  .hdr-chk.checked {
    background: var(--chk-done-bg);
    border-color: var(--chk-done-border);
    color: var(--accent-text);
  }
  .hdr-btn {
    height: 28px;
    min-width: 28px;
    padding: 0 7px;
    border-radius: 7px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    color: var(--ink-secondary);
    background: transparent;
    border: 1px solid transparent;
    font-size: 12px;
    flex-shrink: 0;
  }
  .hdr-btn:hover,
  .hdr-btn.active {
    background: var(--bg-interactive);
    border-color: var(--border-subtle);
    color: var(--ink-primary);
  }
  .hdr-btn.hdr-lg {
    width: 32px;
    height: 32px;
    min-width: 32px;
  }
  .hdr-btn.hdr-close:hover {
    color: #fff;
  }
  .hdr-parent-btn {
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    color: var(--ink-secondary);
    padding: 0 7px 0 4px;
    font-size: var(--fs-xs);
    font-weight: 600;
  }
  .hdr-parent-btn:hover {
    border-color: var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .save-err-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 10px;
    border-radius: 8px;
    background: rgba(255, 77, 109, 0.14);
    border: 1px solid rgba(255, 77, 109, 0.42);
    color: var(--ink-primary);
    font-size: var(--fs-sm);
  }
  .save-err-banner button {
    padding: 3px 9px;
    border-radius: 6px;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg, #fff);
    font-size: var(--fs-xs);
    font-weight: 600;
    flex-shrink: 0;
  }
  .all-day-toggle {
    padding: 2px 8px;
    border-radius: 6px;
    font-size: 11px;
    font-weight: 600;
    background: var(--bg-interactive);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
    white-space: nowrap;
  }
  .all-day-toggle.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }
  .hdr-pomo-group {
    display: inline-flex;
    align-items: center;
    height: 28px;
    border-radius: 7px;
    border: 1px solid var(--accent-border);
    background: var(--accent-soft);
    overflow: hidden;
    flex-shrink: 0;
  }
  .hdr-pomo-group.is-running {
    border-color: var(--accent);
  }
  .hdr-pomo-group.is-break {
    background: var(--pomo-break-bg, var(--accent-soft));
    border-color: var(--pomo-break-border, var(--accent-border));
  }
  .hdr-pomo-sub {
    height: 100%;
    padding: 0 7px 0 8px;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    font-weight: 600;
    color: var(--ink-primary);
    background: transparent;
    border: none;
    cursor: pointer;
    white-space: nowrap;
  }
  .hdr-pomo-sub:hover {
    background: rgba(var(--accent-rgb), 0.16);
  }
  .pomo-clock-fixed {
    display: inline-block;
    min-width: 44px;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }
  .search-return-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 12px;
    background: var(--accent-soft);
    border-bottom: 1px solid var(--accent-border);
    flex-shrink: 0;
  }
  .sr-back-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1;
    padding: 4px 8px;
    border-radius: 6px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--accent-text);
    background: transparent;
    border: 1px solid transparent;
    text-align: left;
  }
  .sr-back-btn:hover {
    background: var(--bg-interactive);
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .sr-close-btn {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    display: grid;
    place-items: center;
    flex-shrink: 0;
    color: var(--ink-secondary);
    background: transparent;
    border: 1px solid transparent;
  }
  .sr-close-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .detached-err-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 7px 12px;
    background: rgba(255, 77, 109, 0.14);
    border-bottom: 1px solid rgba(255, 77, 109, 0.42);
    color: var(--ink-primary);
    font-size: 12px;
    flex-shrink: 0;
  }
  .deb-acts {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }
  .deb-acts button {
    padding: 3px 9px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    color: var(--ink-primary);
    font-size: 11.5px;
    font-weight: 600;
    white-space: nowrap;
  }
  .deb-acts button:hover {
    border-color: var(--accent-border);
    background: var(--bg-interactive);
  }
  .deb-acts button.ghost {
    padding: 3px 7px;
    background: transparent;
    border-color: transparent;
    color: var(--ink-secondary);
  }
  .deb-acts button.ghost:hover {
    color: var(--ink-primary);
    background: var(--bg-interactive);
  }
  .hdr-pomo-open {
    height: 100%;
    width: 24px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: transparent;
    border: none;
    border-left: 1px solid rgba(var(--accent-rgb), 0.25);
    cursor: pointer;
  }
  .hdr-pomo-open:hover {
    background: rgba(var(--accent-rgb), 0.22);
  }
  .sched-clear-btn {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--ink-muted);
    background: transparent;
    border: 1px solid transparent;
    cursor: pointer;
    flex-shrink: 0;
  }
  .sched-clear-btn:hover {
    color: var(--ink-primary);
    background: var(--bg-interactive);
    border-color: var(--border-subtle);
  }
  .hdr-pomo {
    font-size: 11.5px;
    background: var(--pomo-focus-bg);
    border-color: var(--pomo-focus-border);
    color: var(--ink-primary);
    padding: 0 9px;
  }
  .hdr-pomo.is-running {
    border-color: var(--accent);
    box-shadow: none;
  }
  .hdr-pomo.is-break {
    border-color: var(--pomo-break-border);
    background: var(--pomo-break-bg);
    color: var(--ink-primary);
  }
  .hdr-skip-break {
    font-size: 11px;
    padding: 0 8px;
    background: var(--bg-interactive);
    border-color: var(--border-default);
    color: var(--ink-secondary);
  }
  .hdr-skip-break:hover {
    border-color: var(--accent-border);
    background: var(--accent-soft);
    color: var(--ink-primary);
  }
  .pomo-pulse-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: none;
  }
  .actions-scroll {
    max-height: 70vh;
    overflow-y: auto;
    min-width: 245px;
  }
  .hdr-pop-wrap {
    position: relative;
  }
  .hdr-pop {
    position: absolute;
    top: 34px;
    left: 0;
    min-width: 195px;
    padding: 5px;
    border-radius: 10px;
    background: var(--bg-overlay);
    z-index: 65;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .hdr-pop.right {
    left: auto;
    right: 0;
    min-width: 220px;
  }
  .hdr-pop button {
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
    padding: 7px 9px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--ink-secondary);
  }
  .hdr-pop button span {
    flex: 1;
  }
  .hdr-pop button:hover,
  .hdr-pop button.selected {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .hdr-pop button.danger-row:hover {
    color: var(--danger);
    background: rgba(255, 77, 109, 0.12);
  }
  .hdr-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px 2px;
  }
  .chk-complete-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    font-size: 12px;
    color: var(--ink-primary);
  }
  .chk-cb-btns {
    display: flex;
    gap: 6px;
  }
  .cb-yes {
    padding: 4px 10px;
    border-radius: 6px;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--ink-primary);
    font-size: 11.5px;
    font-weight: 600;
  }
  .cb-yes:hover {
    background: var(--btn-primary-hover);
    border-color: var(--accent);
  }
  .cb-no {
    padding: 4px 9px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    font-size: 11.5px;
    color: var(--ink-secondary);
  }
  .schedule-box {
    padding: 7px 10px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
  }
  .schedule-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px 6px;
  }
  .sched-arrow {
    font-size: 11px;
    color: var(--ink-muted);
  }
  .dur-select {
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--ink-primary);
    border-radius: 99px;
    padding: 2px 7px;
    font-size: 11px;
    cursor: pointer;
    outline: none;
  }
  .dt-field {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11px;
    color: var(--ink-muted);
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 6px;
    padding: 2px 5px;
  }
  .dt-field input {
    background: transparent;
    border: none;
    outline: none;
    font-size: 11.5px;
    color: var(--ink-primary);
  }
  .dur-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11px;
    padding: 2px 7px;
    border-radius: 99px;
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .rem-wrap {
    position: relative;
    display: flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
  }
  .rem-add-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 7px;
    border-radius: 6px;
    font-size: 11px;
    background: var(--bg-interactive);
    color: var(--ink-secondary);
    border: 1px solid var(--border-subtle);
  }
  .rem-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 7px;
    border-radius: 99px;
    font-size: 11px;
    background: var(--bg-elevated);
    border: 1px solid var(--accent-border);
    color: var(--ink-primary);
  }
  .rem-pop {
    position: absolute;
    top: 26px;
    left: 0;
    z-index: 45;
    padding: 6px;
    border-radius: 10px;
    display: flex;
    flex-direction: column;
    min-width: 204px;
    box-sizing: border-box;
  }
  .rem-pop button {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    text-align: left;
    padding: 5px 8px;
    border-radius: 5px;
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .rem-pop button:hover:not(:disabled) {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .rem-pop button.past-rem,
  .rem-pop button:disabled {
    opacity: 0.42;
    cursor: not-allowed;
  }
  .past-tag {
    font-size: 10px;
    color: var(--ink-muted);
  }
  .chk-title {
    flex: 1;
    min-width: 0;
  }
  .chk-rem-badge {
    font-size: 10.5px;
    color: var(--accent-text);
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .chk-rem-edit {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-left: 24px;
  }
  .chk-rem-edit input {
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 6px;
    padding: 3px 7px;
    font-size: 11.5px;
  }
  .mini-save {
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg, #fff);
    padding: 3px 8px;
    border-radius: 5px;
    font-size: 11px;
    font-weight: 600;
  }
  .mini-save:hover {
    background: var(--btn-primary-hover);
  }
  .mini-clr {
    background: var(--bg-interactive);
    color: var(--ink-secondary);
    padding: 3px 8px;
    border-radius: 5px;
    font-size: 11px;
  }
  .activity-box {
    border-top: 1px solid var(--border-subtle);
    padding-top: 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .sub-toggle {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--ink-muted);
    text-transform: uppercase;
  }
  .act-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 140px;
    overflow-y: auto;
  }
  .act-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
    color: var(--ink-secondary);
    padding: 3px 6px;
    border-radius: 5px;
    background: var(--bg-elevated);
  }
  .act-kind {
    color: var(--accent-text);
    font-weight: 600;
  }
  .act-det {
    flex: 1;
    min-width: 0;
  }
  .act-tm {
    color: var(--ink-muted);
    font-size: 10.5px;
  }
  .top-right {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }
  .pill-btn {
    padding: 5px 10px;
    border-radius: 7px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-default);
    font-size: 12px;
  }
  .pill-btn:hover {
    border-color: var(--border-strong);
  }
  .pill-btn.accent {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .pill-btn.danger:hover {
    color: var(--danger);
    border-color: var(--danger);
  }
  .due-pill {
    font-size: 11.5px;
    padding: 3px 8px;
    border-radius: 6px;
    background: var(--pill-date-bg);
    border: 1px solid var(--pill-date-border);
    color: var(--pill-date-fg);
    white-space: nowrap;
    flex-shrink: 0;
    max-width: 175px;
    overflow: hidden;
  }
  .due-pill .truncate {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .due-pill.overdue {
    color: var(--danger);
    background: rgba(255, 77, 109, 0.12);
    border: 1px solid rgba(255, 77, 109, 0.35);
  }
  .prio-select {
    background: var(--bg-interactive);
    border: 1px solid var(--border-default);
    border-radius: 7px;
    padding: 5px 8px;
    font-size: 12px;
  }
  .focus-badge {
    font-size: 11.5px;
    color: var(--ink-secondary);
  }
  .pb-arrow-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 100%;
    padding: 2px 8px 2px 6px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
    font-size: 11.5px;
    cursor: pointer;
    min-width: 0;
  }
  .pb-arrow-btn:hover {
    color: var(--ink-primary);
    border-color: var(--accent-border);
    background: var(--bg-interactive);
  }
  .pb-arrow-btn .is-done {
    text-decoration: line-through;
    opacity: 0.7;
  }
  .sub-done-toggle {
    font-size: 11px;
    padding: 2px 8px;
  }
  .parent-breadcrumb {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px;
    font-size: 11.5px;
    color: var(--ink-muted);
    margin-bottom: -4px;
    min-width: 0;
  }
  .pb-ico {
    display: inline-flex;
    align-items: center;
    color: var(--accent-text);
    flex-shrink: 0;
  }
  .pb-sep {
    color: var(--ink-muted);
    opacity: 0.6;
  }
  .pb-crumb {
    display: inline-flex;
    align-items: center;
    max-width: 100%;
    min-width: 0;
    padding: 2px 7px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
    font-size: 11.5px;
    text-align: left;
    transition: border-color 0.14s, color 0.14s, background 0.14s;
  }
  .pb-crumb .truncate {
    white-space: normal;
    overflow-wrap: anywhere;
    text-overflow: clip;
  }
  .pb-crumb:hover {
    border-color: var(--accent-border);
    background: var(--accent-soft);
    color: var(--ink-primary);
  }
  .pb-crumb.is-done {
    text-decoration: line-through;
    opacity: 0.7;
  }
  .rec-wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
  }
  .repeat-pill {
    padding: 2px 8px;
    border-radius: 99px;
    font-size: 11.5px;
    background: var(--bg-elevated);
    border: 1px dashed var(--border-default);
    color: var(--ink-muted);
    cursor: pointer;
  }
  .repeat-pill.is-set {
    border-style: solid;
    border-color: var(--accent-border);
    background: var(--accent-soft);
    color: var(--ink-primary);
  }
  .repeat-pill:hover {
    border-color: var(--accent);
    color: var(--ink-primary);
  }
  .rec-pop-anchor {
    position: absolute;
    top: 28px;
    left: 0;
    z-index: 220;
  }
  .detail-title {
    width: 100%;
    font-family: inherit;
    font-size: var(--fs-title);
    font-weight: 700;
    line-height: 1.32;
    color: var(--ink-primary);
    background: transparent;
    border: none;
    border-bottom: 1px solid transparent;
    padding: 4px 0;
    outline: none;
    resize: none;
    overflow: hidden;
    overflow-wrap: anywhere;
    box-sizing: border-box;
    min-height: 28px;
  }
  .detail-title:focus {
    border-bottom-color: var(--accent);
  }
  .meta-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 11.5px;
    color: var(--ink-secondary);
  }
  .tag-pill {
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    padding: 1px 7px;
    border-radius: 99px;
    color: var(--ink-primary);
  }
  .tag-pill.clickable,
  .meta-list-btn {
    cursor: pointer;
    border-radius: 6px;
    padding: 2px 6px;
    color: var(--ink-secondary);
  }
  .meta-list-btn:hover,
  .tag-pill.clickable:hover,
  .add-tag-pill:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
    border-color: var(--accent-border);
  }
  .add-tag-pill {
    background: var(--bg-elevated);
    border: 1px dashed var(--border-default);
    color: var(--ink-muted);
    cursor: pointer;
  }
  .title-link-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .title-link-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 8px;
    border-radius: 6px;
    background: var(--bg-interactive);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
    font-size: 11.5px;
    max-width: 100%;
  }
  .title-link-chip:hover {
    background: var(--accent-soft);
  }
  .tz-select {
    background: transparent;
    border: none;
    color: var(--ink-primary);
    font-size: 11px;
    outline: none;
  }
  .notes-section {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .notes-section.note-mode {
    flex: 1;
    min-height: 0;
  }
  .notes-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .notes-collapse-btn,
  .notes-mode-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11px;
    font-weight: 600;
    color: var(--ink-muted);
    text-transform: uppercase;
    padding: 2px 6px;
    border-radius: 5px;
  }
  .notes-collapse-btn:hover,
  .notes-mode-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .notes-body {
    border: 1px solid var(--border-default);
    border-radius: 10px;
    background: var(--bg-void);
    overflow: hidden;
  }
  .notes-body.is-auto {
    min-height: 44px;
    max-height: min(42vh, 380px);
    overflow-y: auto;
  }
  .notes-body.is-auto.note-mode-flex {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 200px;
    max-height: none;
  }
  .notes-body.note-mode-flex .editor-box.is-auto {
    flex: 1;
    height: 100%;
    max-height: none;
  }
  .notes-body.note-mode-flex .md-read-view {
    flex: 1;
    height: 100%;
    max-height: none;
  }
  .notes-body.is-empty-note {
    min-height: 0;
    height: auto;
    overflow: hidden;
  }
  .notes-body.is-empty-note .md-read-view {
    padding: 9px 12px;
    max-height: none;
  }
  .notes-body.is-empty-note :global(.md-empty) {
    margin: 0;
    line-height: 1.35;
    font-size: 12.5px;
    color: var(--ink-muted);
  }
  /* BL-177: True full-window distraction-free Note Reader/Editor */
  .notes-section.is-fullscreen {
    position: fixed;
    inset: 0;
    z-index: 65;
    background: var(--bg-canvas);
    display: flex;
    flex-direction: column;
    margin: 0;
    padding: 0;
  }
  .notes-section.is-fullscreen .notes-head {
    height: 44px;
    flex-shrink: 0;
    padding: 0 14px;
    background: var(--bg-void);
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .notes-section.is-fullscreen .notes-head.with-wc {
    padding-right: 124px;
  }
  .fs-note-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--ink-primary);
    min-width: 0;
    flex: 1;
  }
  .notes-body.is-expanded-note {
    flex: 1;
    min-height: 0;
    height: auto;
    max-height: none;
    border: none;
    border-radius: 0;
    background: var(--bg-canvas);
    overflow-y: auto;
    padding: 0;
  }
  .notes-body.is-expanded-note .md-read-view {
    max-width: 82ch;
    max-height: none;
    margin: 0 auto;
    padding: 24px 24px 64px;
    font-size: 15px;
    line-height: 1.65;
  }
  .notes-body.is-expanded-note :global(.cm-scroller) {
    max-width: 82ch;
    margin: 0 auto;
    padding: 18px 20px 64px;
    font-size: 15px;
    line-height: 1.65;
  }
  /* BL-176: Collapsible & wrappable fenced code/text cards */
  .md-read-view :global(.md-code-card) {
    margin: 8px 0;
    border-radius: 9px;
    border: 1px solid var(--border-default);
    background: color-mix(in srgb, var(--bg-elevated) 82%, var(--bg-void));
    overflow: hidden;
  }
  .md-read-view :global(.md-code-hdr) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    height: 30px;
    padding: 0 8px 0 10px;
    background: color-mix(in srgb, var(--bg-interactive) 70%, var(--bg-void));
    border-bottom: 1px solid var(--border-subtle);
    font-size: 11px;
    color: var(--ink-secondary);
    user-select: none;
  }
  .md-read-view :global(.md-code-card.is-collapsed .md-code-hdr) {
    border-bottom-color: transparent;
  }
  .md-read-view :global(.md-code-lang-pill) {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-family: var(--font-mono);
    font-weight: 600;
    font-size: 11px;
    color: var(--ink-secondary);
  }
  .md-read-view :global(.md-code-actions) {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .md-read-view :global(.md-code-btn) {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 7px;
    border-radius: 5px;
    font-size: 11px;
    color: var(--ink-secondary);
    background: transparent;
    border: 1px solid transparent;
    cursor: pointer;
  }
  .md-read-view :global(.md-code-btn:hover) {
    color: var(--ink-primary);
    background: var(--bg-interactive);
    border-color: var(--border-subtle);
  }
  .md-read-view :global(.md-code-card.is-collapsed .md-code-chev) {
    transform: rotate(-90deg);
  }
  .md-read-view :global(.md-code-card.is-collapsed .md-code-body) {
    display: none;
  }
  .md-read-view :global(pre.md-code-body) {
    margin: 0;
    padding: 10px 12px;
    border: none;
    border-radius: 0;
    background: transparent;
    font-family: var(--font-mono);
    font-size: 12px;
    line-height: 1.5;
    overflow-x: auto;
  }
  .md-read-view :global(.md-code-card.is-wrap pre.md-code-body),
  .md-read-view :global(.md-code-card.is-wrap pre.md-code-body code) {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    word-break: break-word;
    overflow-x: hidden;
  }
  .notes-head-acts {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .notes-mode-btn.active {
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
  }
  .due-pill-wrap {
    position: relative;
    display: inline-flex;
  }
  .due-pill-pop {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    min-width: 210px;
    background: var(--bg-overlay);
    border-radius: 10px;
    padding: 6px;
    z-index: 70;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .due-pill-pop > button {
    text-align: left;
    padding: 6px 8px;
    border-radius: 6px;
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .due-pill-pop > button:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .due-pill-pop > button.dp-clear:hover {
    color: var(--danger);
    background: rgba(255, 77, 109, 0.12);
  }
  .dp-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 3px 0;
  }
  .dp-custom-row {
    display: flex;
    gap: 4px;
    padding: 2px 0;
  }
  .dp-custom-row input {
    flex: 1;
    min-width: 0;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 6px;
    padding: 4px 6px;
    font-size: 11.5px;
  }
  .dp-ok {
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    border-radius: 6px;
    padding: 0 9px;
    font-size: 11.5px;
    font-weight: 600;
  }
  .chk-grip {
    cursor: grab;
    color: var(--ink-muted);
    font-size: 11px;
    user-select: none;
    line-height: 1;
    padding: 0 2px;
    opacity: 0.55;
  }
  .chk-grip:hover {
    opacity: 1;
    color: var(--accent-text);
  }
  .chk-row.drag-over {
    border-top: 2px solid var(--accent-text);
  }
  .chk-edit-inp {
    flex: 1;
    min-width: 0;
    background: var(--bg-void);
    border: 1px solid var(--accent-border);
    border-radius: 5px;
    padding: 2px 6px;
    font-size: 12.5px;
    color: var(--ink-primary);
  }
  .chk-inline-link {
    color: var(--accent-text);
    text-decoration: underline;
    text-underline-offset: 2px;
    cursor: pointer;
    word-break: break-word;
  }
  .sub-more-btn {
    opacity: 0.55;
  }
  .sub-ctx-row:hover .sub-more-btn,
  :global(html.is-mobile-ui) .sub-more-btn {
    opacity: 1;
  }
  .notes-resize-handle {
    height: 10px;
    cursor: ns-resize;
    display: grid;
    place-items: center;
  }
  .notes-resize-handle span {
    width: 36px;
    height: 3px;
    border-radius: 99px;
    background: var(--border-default);
    transition: background 0.12s;
  }
  .notes-resize-handle:hover span,
  .notes-resize-handle.active span {
    background: var(--accent);
  }
  .editor-box {
    overflow: auto;
    background: var(--bg-void);
  }
  .editor-box.is-auto {
    min-height: 64px;
    max-height: min(42vh, 380px);
  }
  .editor-box.no-line-numbers :global(.cm-gutters) {
    display: none !important;
  }
  :global(.cm-editor) {
    font-size: 13px;
    min-height: 100%;
  }
  :global(.cm-ticklite-link),
  :global(.cm-ticklite-path) {
    color: var(--accent-text);
    text-decoration: underline;
    text-underline-offset: 2px;
    cursor: pointer;
  }
  .md-read-view {
    padding: 12px 14px;
    font-size: 13px;
    line-height: 1.55;
    color: var(--ink-primary);
    overflow-y: auto;
    max-height: 440px;
  }
  .md-read-view :global(h1),
  .md-read-view :global(h2),
  .md-read-view :global(h3) {
    margin: 8px 0 4px;
    font-weight: 700;
  }
  .md-read-view :global(p) {
    margin: 4px 0;
  }
  .md-read-view :global(ul),
  .md-read-view :global(ol) {
    margin: 4px 0;
    padding-left: 18px;
  }
  .md-read-view :global(.md-task-li) {
    list-style: none;
    margin-left: -14px;
    display: flex;
    align-items: flex-start;
    gap: 7px;
  }
  .md-read-view :global(.md-task-chk) {
    margin-top: 4px;
    accent-color: var(--accent);
    cursor: pointer;
  }
  .md-read-view :global(blockquote) {
    margin: 6px 0;
    padding: 4px 10px;
    border-left: 3px solid var(--accent);
    color: var(--ink-secondary);
    background: var(--bg-elevated);
  }
  .md-read-view :global(pre) {
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 6px;
    padding: 8px 10px;
    overflow-x: auto;
    font-family: var(--font-mono);
    font-size: 12px;
  }
  .md-read-view :global(code) {
    font-family: var(--font-mono);
    background: var(--bg-interactive);
    padding: 1px 4px;
    border-radius: 4px;
    font-size: 12px;
  }
  .md-read-view :global(pre code) {
    background: transparent;
    padding: 0;
  }
  .md-read-view :global(a[data-link-target]) {
    color: var(--accent-text);
    text-decoration: underline;
    cursor: pointer;
  }
  .md-read-view :global(mark) {
    background: var(--accent-soft);
    color: var(--ink-primary);
    padding: 0 3px;
    border-radius: 3px;
  }
  .md-read-view :global(.md-empty) {
    color: var(--ink-muted);
    font-style: italic;
  }
  .sub-ctx-row:hover {
    background: var(--bg-interactive);
    border-radius: 6px;
  }
  .subtasks-box,
  .checklist-box,
  .att-box {
    border-top: 1px solid var(--border-subtle);
    padding-top: 10px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .sub-header {
    font-size: 11.5px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.4px;
    color: var(--ink-muted);
  }
  .chk-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
  }
  .sub-link {
    text-align: left;
    flex: 1;
    color: var(--ink-primary);
  }
  .sub-link:hover {
    color: var(--accent-text);
  }
  .chk-row .done {
    text-decoration: line-through;
    color: var(--ink-muted);
  }
  .chk-mini {
    width: 16px;
    height: 16px;
    border-radius: 4px;
    border: 1.5px solid var(--ink-muted);
    display: grid;
    place-items: center;
    font-size: 11px;
    flex-shrink: 0;
  }
  .chk-mini.checked {
    background: var(--chk-done-bg);
    border-color: var(--chk-done-border);
    color: var(--accent-text);
  }
  .del-mini {
    margin-left: auto;
    color: var(--ink-muted);
  }
  .chk-add input {
    width: 100%;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 7px;
    padding: 6px 10px;
    font-size: 12.5px;
    outline: none;
  }
  .att-head-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .att-head-actions {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  .att-hint {
    font-size: 10.5px;
    color: var(--ink-muted);
  }
  .att-add-mini {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11px;
    padding: 2px 8px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
  }
  .att-add-mini:hover {
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .detail-pane.drag-att {
    outline: 2px dashed var(--accent);
    outline-offset: -4px;
    position: relative;
  }
  .detail-drop-overlay {
    position: absolute;
    inset: 8px;
    z-index: 60;
    border-radius: 12px;
    background: color-mix(in srgb, var(--bg-canvas) 82%, transparent);
    backdrop-filter: blur(4px);
    display: grid;
    place-items: center;
    pointer-events: none;
  }
  .detail-drop-banner {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    padding: 14px 20px;
    border-radius: 12px;
    background: var(--bg-elevated);
    border: 1px solid var(--accent-border);
    color: var(--ink-primary);
    font-size: 13.5px;
    font-weight: 600;
  }
  .att-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 12px;
    background: var(--bg-interactive);
    padding: 6px 8px;
    border-radius: 8px;
  }
  .att-main-btn {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1;
    text-align: left;
    color: var(--ink-primary);
  }
  .att-thumb {
    width: 38px;
    height: 38px;
    border-radius: 6px;
    object-fit: cover;
    border: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }
  .att-name {
    min-width: 0;
  }
  .att-right {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }
  .att-meta {
    color: var(--ink-muted);
    font-size: 11px;
  }
  .att-del-btn {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    display: grid;
    place-items: center;
    color: var(--ink-muted);
  }
  .att-del-btn:hover {
    color: var(--danger);
    background: rgba(255, 77, 109, 0.12);
  }
  .detail-footer {
    margin-top: auto;
    padding-top: 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .toolbar-float {
    display: flex;
    justify-content: center;
  }
  .footer-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    border-top: 1px solid var(--border-subtle);
    padding-top: 6px;
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .footer-btns {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .ft-btn {
    width: 28px;
    height: 26px;
    border-radius: 6px;
    color: var(--ink-secondary);
    display: grid;
    place-items: center;
  }
  .ft-btn:hover,
  .ft-btn.active {
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .ft-menu-wrap {
    position: relative;
  }
  .ft-pop {
    position: absolute;
    bottom: 32px;
    right: 0;
    min-width: 220px;
    border-radius: 8px;
    padding: 4px;
    z-index: 40;
    background: var(--bg-overlay);
    display: flex;
    flex-direction: column;
  }
  .ft-pop button {
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
    padding: 7px 9px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--ink-secondary);
  }
  .ft-pop button span {
    flex: 1;
  }
  .ft-pop button:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .ft-pop button.danger-row:hover {
    color: var(--danger);
    background: rgba(255, 77, 109, 0.12);
  }
  .lp-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(4, 4, 5, 0.72);
    display: grid;
    place-items: center;
    z-index: 90;
  }
  .lp-modal {
    width: 360px;
    max-width: 92vw;
    max-height: 70vh;
    background: var(--bg-elevated);
    border-radius: 12px;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .lp-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 13px;
    font-weight: 600;
  }
  .lp-search {
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 6px 10px;
    font-size: 12.5px;
    color: var(--ink-primary);
  }
  .lp-unlink {
    text-align: left;
    padding: 6px 8px;
    border-radius: 6px;
    font-size: 12px;
    color: var(--danger);
    background: rgba(255, 77, 109, 0.1);
  }
  .lp-list {
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 3px;
    max-height: 280px;
  }
  .lp-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--ink-secondary);
    text-align: left;
  }
  .lp-row:hover,
  .lp-row.selected {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  @media print {
    :global(.sidebar),
    :global(.task-list),
    :global(.resize-handle),
    :global(.ai-panel),
    :global(.window-controls),
    :global(.mobile-bottom-nav),
    .detail-top,
    .detail-footer,
    .att-head-actions {
      display: none !important;
    }
    .detail-pane {
      width: 100% !important;
      height: auto !important;
      overflow: visible !important;
      background: #fff !important;
      color: #000 !important;
    }
  }
  .title-nlp-bar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    padding: 5px 9px;
    border-radius: 8px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    font-size: 11.5px;
  }
  .nlp-lbl {
    color: var(--ink-secondary);
  }
  .nlp-chip {
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 5px;
    padding: 1px 6px;
    color: var(--ink-primary);
  }
  .nlp-apply-btn {
    margin-left: auto;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg, #fff);
    border-radius: 5px;
    padding: 2px 9px;
    font-size: 11px;
    font-weight: 600;
  }
  .nlp-apply-btn:hover {
    background: var(--btn-primary-hover);
  }
  .nlp-x {
    color: var(--ink-muted);
    padding: 2px;
  }
  .rem-custom-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    margin-top: 4px;
    padding: 6px 4px 2px;
    border-top: 1px solid var(--border-subtle);
    font-size: 11.5px;
    color: var(--ink-secondary);
  }
  .rem-custom-row input {
    width: 46px;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 5px;
    padding: 2px 5px;
    font-size: 11.5px;
    color: var(--ink-primary);
  }
  .rem-custom-row select {
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 5px;
    padding: 2px 4px;
    font-size: 11.5px;
    color: var(--ink-primary);
  }
  .rem-custom-ok {
    background: var(--btn-primary-bg) !important;
    border: 1px solid var(--btn-primary-border) !important;
    color: var(--btn-primary-fg, #fff) !important;
    font-weight: 700;
    padding: 2px 8px !important;
    border-radius: 5px;
  }
  .rem-custom-ok:hover {
    background: var(--btn-primary-hover) !important;
  }
  .meta-dates {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 11px;
    color: var(--ink-muted);
  }
  :global(.cm-open-link-btn) {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    margin-left: 4px;
    padding: 0 5px;
    height: 17px;
    font-size: 10.5px;
    font-weight: 700;
    line-height: 1;
    border-radius: 4px;
    border: 1px solid var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-text);
    cursor: pointer;
    vertical-align: middle;
  }
  :global(.cm-open-link-btn:hover) {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
    color: var(--btn-primary-fg, #fff);
  }
  .empty-detail {
    margin: auto;
    color: var(--ink-muted);
    text-align: center;
  }
  :global(html.is-mobile-ui) .detail-pane {
    display: none;
  }
  :global(html.is-mobile-ui) .detail-pane.standalone,
  :global(html.is-mobile-ui) .detail-pane.compact-overlay {
    display: flex;
    position: fixed;
    inset: 0;
    width: 100% !important;
    min-width: 0 !important;
    max-width: 100% !important;
    height: 100% !important;
    z-index: 75;
    border-left: none;
    background: var(--bg-canvas);
    padding: 0 !important;
    gap: 0;
    overflow: hidden;
    padding-top: var(--mobile-safe-top, env(safe-area-inset-top, 0px)) !important;
    padding-bottom: var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)) !important;
  }
  :global(html.is-mobile-ui) .detail-pane.compact-overlay.dialog-mode {
    top: auto !important;
    bottom: 0 !important;
    left: 0 !important;
    right: 0 !important;
    height: 84dvh !important;
    max-height: 84dvh !important;
    border-radius: 20px 20px 0 0 !important;
    border-top: 1px solid var(--border-strong);
    box-shadow: 0 -18px 48px rgba(0, 0, 0, 0.85);
    padding-top: 0 !important;
    transition: transform 0.14s ease;
  }
  .detail-body {
    display: contents;
  }
  :global(html.is-mobile-ui) .detail-pane.standalone .detail-body,
  :global(html.is-mobile-ui) .detail-pane.compact-overlay .detail-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 10px 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .detail-dialog-handle {
    display: none;
  }
  :global(html.is-mobile-ui) .detail-pane.compact-overlay.dialog-mode .detail-dialog-handle {
    display: flex;
    align-items: center;
    justify-content: center;
    height: 22px;
    flex-shrink: 0;
    background: var(--bg-sidebar);
    border-radius: 20px 20px 0 0;
    touch-action: none;
  }
  .detail-dialog-handle span {
    width: 38px;
    height: 4px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.25);
  }
  :global(html.is-mobile-ui) .detail-top.compact-header {
    min-height: 50px;
    padding: 4px 8px;
    gap: 4px;
    row-gap: 4px;
    flex-wrap: wrap;
    background: var(--bg-sidebar);
    border-bottom: 1px solid rgba(255, 255, 255, 0.08);
    flex-shrink: 0;
  }
  .action-sheet-scrim {
    position: fixed;
    inset: 0;
    background: rgba(4, 4, 6, 0.68);
    z-index: 88;
  }
  .action-sheet {
    position: fixed;
    left: 0;
    right: 0;
    bottom: 0;
    max-height: 78dvh;
    z-index: 89;
    background: var(--bg-elevated);
    border-top: 1px solid var(--border-strong);
    border-radius: 20px 20px 0 0;
    padding: 8px 14px calc(16px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
    display: flex;
    flex-direction: column;
    gap: 10px;
    overflow: hidden;
    box-shadow: 0 -16px 46px rgba(0, 0, 0, 0.85);
  }
  .as-handle {
    width: 38px;
    height: 4px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.24);
    align-self: center;
    flex-shrink: 0;
  }
  .as-tile-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 8px;
    flex-shrink: 0;
  }
  .as-tile {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-height: 68px;
    border-radius: 12px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    font-size: 11.5px;
    color: var(--ink-primary);
    padding: 6px 4px;
  }
  .as-tile.danger {
    color: var(--danger);
    border-color: rgba(255, 77, 109, 0.28);
  }
  .as-list {
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-height: 0;
  }
  .as-list :global(button) {
    display: flex;
    align-items: center;
    gap: 10px;
    text-align: left;
    min-height: 44px;
    padding: 8px 12px;
    border-radius: 10px;
    font-size: 14px;
    color: var(--ink-secondary);
    width: 100%;
  }
  .as-list :global(button:active) {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .as-list :global(button.danger-row) {
    color: var(--danger);
  }
  :global(html.is-mobile-ui) .detail-top.compact-header .hdr-left,
  :global(html.is-mobile-ui) .detail-top.compact-header .hdr-right {
    gap: 3px;
    min-width: 0;
  }
  :global(html.is-mobile-ui) .detail-top.compact-header .due-pill {
    padding: 4px 7px;
    font-size: 11.5px;
    max-width: 112px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  :global(html.is-mobile-ui) .detail-top.compact-header .hdr-btn {
    min-width: 34px;
    min-height: 36px;
    padding: 0 5px;
  }
  :global(html.is-mobile-ui) .detail-top.compact-header .hdr-chk {
    width: 19px;
    height: 19px;
    min-width: 19px;
    min-height: 19px;
    flex: 0 0 19px;
    padding: 0;
    margin: 0 4px;
    border-radius: 5px;
  }
  :global(html.is-mobile-ui) .dt-field input {
    font-size: 12.5px;
    max-width: 175px;
    padding: 2px 4px;
  }
  :global(html.is-mobile-ui) .dur-select {
    font-size: 12px;
    padding: 3px 6px;
  }
  :global(html.is-mobile-ui) .detail-pane.has-mobile-toolbar {
    padding-bottom: 0 !important;
  }
  :global(html.is-mobile-ui) .detail-pane.compact-overlay .detail-footer {
    padding: 8px 12px calc(10px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
    background: var(--bg-sidebar);
    border-top: 1px solid rgba(255, 255, 255, 0.08);
    flex-shrink: 0;
    gap: 8px;
  }
  :global(html.is-mobile-ui) .detail-pane.has-mobile-toolbar .detail-footer {
    padding-bottom: calc(64px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
  }
  :global(html.is-mobile-ui) .toolbar-float {
    position: fixed;
    left: 8px;
    right: 8px;
    bottom: calc(8px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
    z-index: 82;
    width: auto;
    max-width: none;
    overflow: visible;
  }
  :global(html.is-mobile-ui) .att-hint {
    display: none;
  }
  :global(html.is-mobile-ui) .notes-body {
    background: var(--bg-elevated);
    border-color: rgba(255, 255, 255, 0.10);
    border-radius: 12px;
  }
  :global(html.is-mobile-ui) .notes-mode-btn {
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: var(--bg-interactive);
    color: var(--ink-primary);
    padding: 4px 10px;
    border-radius: 8px;
  }
  :global(html.is-mobile-ui) .title-link-chip {
    background: rgba(var(--accent-rgb), 0.14);
    border-color: rgba(var(--accent-rgb), 0.45);
    color: var(--accent-text);
    border-radius: 8px;
  }
  :global(html.is-mobile-ui) .chk-row {
    min-height: 44px;
  }
  :global(html.is-mobile-ui) .detail-title {
    font-size: var(--fs-title-mobile);
  }
  :global(html.is-mobile-ui) .hdr-parent-lbl {
    display: none;
  }
  @media (max-width: 768px) and (pointer: coarse) {
    .detail-pane {
      display: none;
    }
    .detail-pane.standalone,
    .detail-pane.compact-overlay {
      display: flex;
      position: fixed;
      inset: 0;
      width: 100% !important;
      max-width: 100% !important;
      height: 100% !important;
      z-index: 75;
      border-left: none;
      background: var(--bg-canvas);
      padding-top: var(--mobile-safe-top, env(safe-area-inset-top, 0px));
      padding-bottom: var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px));
    }
  }
  .att-uploading-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 8px;
    border: 1px solid var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-text);
    font-size: 12px;
    margin-bottom: 6px;
  }
  .att-spinner {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 2px solid rgba(255, 255, 255, 0.22);
    border-top-color: var(--accent-text);
    animation: att-spin 0.7s linear infinite;
    flex-shrink: 0;
  }
  @keyframes att-spin {
    to { transform: rotate(360deg); }
  }
  .att-save-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    display: grid;
    place-items: center;
    color: var(--ink-secondary);
    border: 1px solid transparent;
  }
  .att-save-btn:hover {
    color: var(--ink-primary);
    background: var(--bg-interactive);
    border-color: var(--border-default);
  }
  .lb-backdrop {
    position: fixed;
    inset: 0;
    z-index: 120;
    background: rgba(4, 4, 8, 0.92);
    backdrop-filter: blur(8px);
    display: flex;
    flex-direction: column;
    padding: calc(12px + var(--mobile-safe-top, env(safe-area-inset-top, 0px))) 14px calc(14px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
  }
  .lb-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 12px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    margin-bottom: 10px;
    min-width: 0;
  }
  .lb-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--ink-primary);
    min-width: 0;
  }
  .lb-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }
  .lb-btn {
    width: 32px;
    height: 32px;
    border-radius: 7px;
    display: grid;
    place-items: center;
    color: var(--ink-secondary);
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
  }
  .lb-btn:hover {
    color: var(--ink-primary);
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .lb-stage {
    flex: 1;
    min-height: 0;
    overflow: auto;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .lb-img-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: zoom-in;
  }
  .lb-img {
    max-width: 100%;
    max-height: calc(100vh - 110px);
    object-fit: contain;
    border-radius: 8px;
    box-shadow: 0 12px 40px rgba(0, 0, 0, 0.7);
  }
  .lb-img.zoomed {
    max-width: none;
    max-height: none;
    width: auto;
    height: auto;
    cursor: zoom-out;
  }
  .lb-loading {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--ink-secondary);
    font-size: 13px;
  }
  .att-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(180px, 1fr));
    gap: 8px;
  }
  .att-card {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    padding: 6px;
    min-width: 0;
    overflow: hidden;
  }
  .att-card-main {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1;
    overflow: hidden;
    text-align: left;
    color: var(--ink-primary);
  }
  .att-card-img {
    width: 80px;
    height: 56px;
    border-radius: 7px;
    object-fit: cover;
    border: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }
  .att-card-badge {
    width: 44px;
    height: 44px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    font-size: 11px;
    font-weight: 800;
    letter-spacing: 0.3px;
    flex-shrink: 0;
  }
  .att-card-meta {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    overflow: hidden;
    gap: 2px;
  }
  .att-name {
    display: block;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .att-card-acts {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex-shrink: 0;
  }
  .rem-recent-sep {
    font-size: 10px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--ink-muted);
    padding: 5px 8px 2px;
    margin-top: 2px;
    border-top: 1px solid var(--border-subtle);
  }
  .rem-recent-row {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .rem-recent-btn {
    flex: 1;
    min-width: 0;
  }
  .rem-recent-x {
    width: 22px;
    height: 22px;
    padding: 0 !important;
    justify-content: center !important;
    color: var(--ink-muted);
    border-radius: 5px;
    flex-shrink: 0;
  }
  .rem-recent-x:hover {
    color: var(--danger);
    background: rgba(255, 77, 109, 0.12);
  }
  .mob-pop-scrim {
    display: none;
  }
  :global(html.is-mobile-ui) .mob-pop-scrim {
    display: block;
    position: fixed;
    inset: 0;
    background: rgba(4, 4, 8, 0.56);
    z-index: 155;
  }
  @media (max-width: 640px) {
    .mob-pop-scrim {
      display: block;
      position: fixed;
      inset: 0;
      background: rgba(4, 4, 8, 0.56);
      z-index: 155;
    }
  }
  .hdr-hist-grp {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border-radius: 8px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-default);
    flex-shrink: 0;
  }
  .hdr-hist {
    width: 26px;
    height: 24px;
    min-width: 26px;
    border-radius: 6px;
    display: inline-grid;
    place-items: center;
    padding: 0;
    color: var(--ink-primary);
    background: transparent;
  }
  .hdr-hist:hover:not(:disabled) {
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .hdr-hist:disabled {
    opacity: 0.35;
    cursor: default;
  }
  :global(html.is-mobile-ui) .hdr-hist {
    width: 34px;
    height: 34px;
    min-width: 34px;
  }
  .meta-schedule-unified {
    padding: 2px 0 4px;
  }
  .meta-sched-sep {
    color: var(--border-default);
    margin: 0 2px;
    font-size: 12px;
  }
  .sched-inline-group {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
  }
  .dtp-trigger-wrap {
    position: relative;
    display: inline-flex;
  }
  .dtp-pill {
    padding: 3px 8px;
    border-radius: 6px;
    font-size: 11.5px;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    color: var(--ink-primary);
  }
  .dtp-pill:hover {
    border-color: var(--accent-border);
  }
  .meta-list-split {
    display: inline-flex;
    align-items: center;
    background: var(--bg-interactive);
    border: 1px solid var(--border-default);
    border-radius: 6px;
    overflow: hidden;
  }
  .meta-list-split .meta-list-btn {
    border: none;
    background: transparent;
    border-radius: 0;
    padding-right: 4px;
  }
  .meta-list-chev {
    display: inline-grid;
    place-items: center;
    padding: 0 5px;
    height: 100%;
    min-height: 22px;
    color: var(--ink-muted);
    border-left: 1px solid var(--border-subtle);
  }
  .meta-list-chev:hover {
    background: var(--accent-soft);
    color: var(--ink-primary);
  }
  .tag-pill-split {
    display: inline-flex;
    align-items: center;
    background: var(--bg-interactive);
    border: 1px solid var(--border-subtle);
    border-radius: 99px;
    overflow: hidden;
  }
  .tag-pill-split .tag-pill {
    border: none;
    background: transparent;
    border-radius: 0;
    padding-right: 3px;
  }
  .tag-pill-x {
    padding: 0 6px 0 2px;
    font-size: 11.5px;
    line-height: 1;
    color: var(--ink-muted);
    opacity: 0.65;
  }
  .tag-pill-x:hover {
    color: var(--danger);
    opacity: 1;
  }
  .md-read-view :global(.md-link-with-copy) {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    max-width: 100%;
  }
  .md-read-view :global(.md-copy-link) {
    display: inline-grid;
    place-items: center;
    width: 18px;
    height: 18px;
    padding: 0;
    border-radius: 4px;
    color: var(--ink-muted);
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid var(--border-subtle);
    vertical-align: middle;
    flex-shrink: 0;
  }
  .md-read-view :global(.md-copy-link:hover) {
    color: var(--accent-text);
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .dtp-pop-anchor {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    z-index: 95;
  }
  .dtp-pop-inline {
    display: flex;
    justify-content: center;
    padding: 6px 0;
  }
  .sub-compact-row {
    min-height: 28px;
    padding: 2px 6px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.04);
  }
  .sub-meta-due {
    font-size: 10.5px;
    color: var(--due-color, var(--ink-muted));
    white-space: nowrap;
  }
  .sub-meta-due.overdue {
    color: var(--danger);
  }
  .sub-meta-tag {
    font-size: 10px;
    padding: 0 5px;
    border-radius: 4px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--ink-muted);
    white-space: nowrap;
  }
  .sub-meta-cnt {
    font-size: 10px;
    color: var(--ink-muted);
    white-space: nowrap;
  }
  .title-link-chip-wrap,
  .inline-link-with-copy {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    max-width: 100%;
  }
  .link-copy-mini {
    width: 18px;
    height: 18px;
    border-radius: 4px;
    display: inline-grid;
    place-items: center;
    color: var(--ink-muted);
    opacity: 0.65;
    flex-shrink: 0;
  }
  .link-copy-mini:hover {
    opacity: 1;
    color: var(--accent-text);
    background: var(--accent-soft);
  }
  .chk-row.touch-dragging {
    background: color-mix(in srgb, var(--accent-solid, var(--accent)) 22%, var(--bg-elevated));
    border-radius: 8px;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.45);
  }
  .del-mini.mob-chk-act {
    min-width: 36px;
    min-height: 36px;
    display: inline-grid;
    place-items: center;
    border-radius: 8px;
  }
  :global(html.is-mobile-ui) .sub-compact-row {
    min-height: 42px;
  }
  .jedi-detail-bar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 5px;
    padding: 4px 0 6px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .jedi-detail-boxes {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-wrap: wrap;
  }
  .jedi-pill-btn {
    padding: 3px 8px;
    border-radius: 99px;
    font-size: 11px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
    white-space: nowrap;
    flex-shrink: 0;
  }
  .jedi-pill-btn.defer-btn {
    border-style: dashed;
    border-color: color-mix(in srgb, var(--warn) 45%, var(--border-default));
    color: var(--warn);
  }
  .jedi-pill-btn.defer-btn.active {
    background: color-mix(in srgb, var(--warn) 16%, transparent);
    border-style: solid;
    border-color: color-mix(in srgb, var(--warn) 65%, transparent);
    color: var(--warn);
  }
  .jedi-help-q {
    width: 20px;
    height: 20px;
    min-width: 20px;
    border-radius: 999px;
    display: inline-grid;
    place-items: center;
    font-size: 11px;
    font-weight: 700;
    color: var(--ink-muted);
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    flex-shrink: 0;
    cursor: pointer;
  }
  .jedi-help-q:hover {
    color: var(--accent-text);
    border-color: var(--accent-border);
  }
  .rem-edit-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 4px 8px 5px;
    margin-bottom: 2px;
    border-bottom: 1px solid var(--border-subtle);
    font-size: 11px;
    font-weight: 600;
    color: var(--accent-text);
  }
  .rem-edit-cancel {
    color: var(--ink-muted);
    padding: 0 4px;
    font-size: 14px;
    line-height: 1;
  }
  .rem-pop button.active-rem {
    background: var(--accent-soft);
    color: var(--accent-text);
    font-weight: 600;
  }
  .rem-pill.editing {
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .rem-pill-lbl {
    padding: 0 2px 0 0;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .rem-pill-lbl:hover {
    color: var(--accent-text);
  }
  .rem-pill-x {
    display: inline-grid;
    place-items: center;
    padding: 1px;
    color: var(--ink-muted);
  }
  .rem-pill-x:hover {
    color: var(--danger);
  }
  :global(html.is-mobile-ui) .jedi-detail-bar {
    flex-wrap: nowrap;
    overflow-x: auto;
    overflow-y: hidden;
    -webkit-overflow-scrolling: touch;
    scrollbar-width: none;
    gap: 5px;
    padding: 5px 0 7px;
  }
  :global(html.is-mobile-ui) .jedi-detail-bar::-webkit-scrollbar {
    display: none;
  }
  :global(html.is-mobile-ui) .jedi-detail-boxes {
    flex-wrap: nowrap;
    flex-shrink: 0;
    gap: 4px;
  }
  @media (max-width: 720px) {
    .jedi-detail-bar {
      flex-wrap: nowrap;
      overflow-x: auto;
      overflow-y: hidden;
      -webkit-overflow-scrolling: touch;
      scrollbar-width: none;
      gap: 5px;
      padding: 5px 0 7px;
    }
    .jedi-detail-bar::-webkit-scrollbar {
      display: none;
    }
    .jedi-detail-boxes {
      flex-wrap: nowrap;
      flex-shrink: 0;
      gap: 4px;
    }
  }
  .jedi-pill-btn:hover {
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .jedi-pill-btn.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
    font-weight: 600;
  }
  .jedi-pill-btn.green-toggle.active {
    background: rgba(34, 197, 94, 0.14);
    border-color: rgba(34, 197, 94, 0.55);
    color: #22c55e;
  }
  .jedi-proj-action-box {
    margin: 6px 0 8px;
    padding: 9px 11px;
    border-radius: 10px;
    border: 1px solid var(--border-default);
    background: var(--bg-elevated);
    display: flex;
    flex-direction: column;
    gap: 7px;
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .jedi-proj-action-box.paused {
    flex-direction: row;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    border-style: dashed;
  }
  .jedi-proj-act-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
  }
  .jedi-info-btn {
    width: 22px;
    height: 22px;
    border-radius: 999px;
    display: inline-grid;
    place-items: center;
    color: var(--ink-muted);
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    flex-shrink: 0;
    cursor: pointer;
  }
  .jedi-info-btn:hover {
    color: var(--ink-primary);
    border-color: var(--border-default);
  }
  .jedi-proj-info-pop {
    padding: 7px 9px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    font-size: 11.5px;
    line-height: 1.4;
    color: var(--ink-secondary);
  }
  .jedi-pill-btn.ai-subtle {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    background: transparent;
    border: 1px solid var(--border-default);
    color: var(--ink-secondary);
  }
  .jedi-pill-btn.ai-subtle:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .jedi-proj-act-txt {
    line-height: 1.4;
  }
  .jedi-proj-act-btns {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .sub-jedi-btn {
    font-size: 10px;
    padding: 1px 6px;
    border-radius: 99px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-void);
    color: var(--ink-muted);
    white-space: nowrap;
    cursor: pointer;
    flex-shrink: 0;
  }
  .sub-jedi-btn:hover {
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .sub-jedi-btn.active {
    border-color: rgba(34, 197, 94, 0.45);
    background: rgba(34, 197, 94, 0.12);
    color: #22c55e;
    font-weight: 600;
  }
  .chk-review-pill {
    padding: 2px 8px;
    border-radius: 999px;
    border: 1px solid var(--border-default);
    background: var(--bg-interactive);
    color: var(--ink-secondary);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    min-width: 58px;
    text-align: center;
    cursor: pointer;
  }
  .chk-review-pill.active {
    border-color: var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-text);
  }
</style>
