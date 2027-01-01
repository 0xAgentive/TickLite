<script lang="ts">
  import {
    api,
    type HabitViewDto,
    type ItemSummaryDto,
    type MobileSwipeActionId,
    type ParsedQuickAdd,
  } from "../api";
  import { formatDateTimeByPrefs, formatDueBadgeText, isTaskOverdue, localIsoDate, parseSafeDate } from "../dateFormat";
  import { popoverScope, viewportClamp } from "../popover.svelte";
  import { formatRruleHuman } from "../recurrenceFormat";
  import { isEn, localeCode, t } from "../i18n.svelte";
  import { platform } from "../platform.svelte";
  import { store } from "../store.svelte";
  import { jediHelp, jediHelpAction } from "../jediHelp.svelte";
  import { triggerHaptic } from "../haptics";
  import { QUICK_ACTION_MAP, runQuickAction } from "../quickActions";
  import ViewSortMenu from "./ViewSortMenu.svelte";
  import ViewOptionsMenu from "./ViewOptionsMenu.svelte";
  import KanbanBoard from "./KanbanBoard.svelte";
  import InlineMetaPicker from "./InlineMetaPicker.svelte";
  import RecurrencePicker from "./RecurrencePicker.svelte";
  import DateTimePicker from "./DateTimePicker.svelte";
  import HabitQuickModals from "./HabitQuickModals.svelte";
  import NoteFolderTree from "./NoteFolderTree.svelte";
  import Icon from "./Icon.svelte";
  import { checkRadishOverlap, detectTrapVerb, isAiConfigured, isBannerBlindMs, openOrCreateJoyMapNote, parseBracketStep, pluralTasksRu } from "../jedi";

  interface Props {
    width?: number;
    fluid?: boolean;
    navCollapsed?: boolean;
    onExpandNav?: () => void;
    onOpenCompactDetail?: () => void;
    compactDrawerMode?: boolean;
    needsWcTop?: boolean;
  }

  let {
    width,
    fluid = false,
    navCollapsed = false,
    onExpandNav,
    onOpenCompactDetail,
    compactDrawerMode = false,
    needsWcTop = false,
  }: Props = $props();

  let paneWidth = $state(440);
  let useFlowLayout = $derived(
    platform.caps.is_mobile ||
      paneWidth < 420 ||
      store.currentView.kind === "notes" ||
      Boolean((store.sidebar?.lists ?? []).find((l) => store.currentView.kind === "list" && l.uid === store.currentView.uid)?.kind === "note"),
  );
  let mobileQaInputEl: HTMLInputElement | undefined = $state();

  // Touch interactions: pull-to-refresh, long-press action sheet, horizontal swipe (non-passive axis lock)
  let pullDistance = $state(0);
  let pullStartY = 0;
  let pulling = false;
  let longPressTimer: ReturnType<typeof setTimeout> | undefined;
  let swipeUid = $state<string | null>(null);
  let swipeDx = $state(0);
  let swipeDeepArmed = $state(false);
  let revealedSwipeUid = $state<string | null>(null);
  let revealedSwipeSide = $state<"left" | "right" | null>(null);
  let swipeStageIdx = $state(-1);
  let suppressNextRowClickUid: string | null = null;
  let suppressClickTimer: ReturnType<typeof setTimeout> | undefined;

  let hasBottomSearch = $derived(
    (store.appPrefs.mobile_bottom_tabs ?? ["tasks", "calendar", "pomodoro", "habits", "search"]).includes("search"),
  );

  const SWIPE_META: Record<Exclude<MobileSwipeActionId, "none">, { icon: string; bg: string; labelRu: string; labelEn: string }> = {
    due: { icon: "calendar", bg: "#f59e0b", labelRu: "Срок", labelEn: "Due" },
    tags: { icon: "tag", bg: "#0ea5e9", labelRu: "Метка", labelEn: "Tag" },
    move: { icon: "folder", bg: "var(--accent)", labelRu: "Список", labelEn: "Move" },
    priority: { icon: "flag", bg: "#fb923c", labelRu: "Приор.", labelEn: "Priority" },
    complete: { icon: "check", bg: "#22c55e", labelRu: "Готово", labelEn: "Done" },
    pin: { icon: "pin", bg: "var(--accent)", labelRu: "Закреп.", labelEn: "Pin" },
    focus: { icon: "pomodoro", bg: "var(--accent)", labelRu: "Фокус", labelEn: "Focus" },
    subtask: { icon: "subtask", bg: "#38bdf8", labelRu: "Подз.", labelEn: "Subtask" },
    cancel: { icon: "ban", bg: "#64748b", labelRu: "Не буду", labelEn: "Won't Do" },
    duplicate: { icon: "copy", bg: "#14b8a6", labelRu: "Копия", labelEn: "Copy" },
    delete: { icon: "trash", bg: "#ff4d6d", labelRu: "Удалить", labelEn: "Delete" },
  };

  let swipeLeftActions = $derived(
    (store.appPrefs.mobile_swipes?.left ?? ["tags", "none", "move"]).filter(
      (a): a is Exclude<MobileSwipeActionId, "none"> => a !== "none" && a in SWIPE_META,
    ).slice(0, 3),
  );
  let swipeRightActions = $derived(
    (store.appPrefs.mobile_swipes?.right ?? ["due", "delete"]).filter(
      (a): a is Exclude<MobileSwipeActionId, "none"> => a !== "none" && a in SWIPE_META,
    ).slice(0, 2),
  );

  function closeRevealedSwipe() {
    revealedSwipeUid = null;
    revealedSwipeSide = null;
  }

  async function executeSwipeAction(action: Exclude<MobileSwipeActionId, "none">, item: ItemSummaryDto, e?: MouseEvent) {
    e?.stopPropagation();
    closeRevealedSwipe();
    markSuppressRowClick(item.uid);
    const x = e?.clientX ?? 24;
    const y = e?.clientY ?? Math.round(window.innerHeight * 0.55);
    switch (action) {
      case "complete":
        if (item.kind !== "note") await store.toggleComplete(item.uid);
        break;
      case "pin":
        await api.toggleItemPin(item.uid);
        await store.refreshAfterMutation(item.uid);
        break;
      case "cancel":
        await api.setItemStatus(item.uid, item.status === "cancelled" ? "open" : "cancelled");
        await store.refreshAfterMutation(item.uid);
        break;
      case "duplicate": {
        const dup = await api.duplicateItem(item.uid);
        await store.refreshAfterMutation(dup?.uid);
        store.showToast(isEn() ? "Task duplicated" : "Создана копия задачи");
        break;
      }
      case "delete": {
        const prevStatus = item.status || "open";
        await store.moveToTrash(item.uid);
        store.showToast(
          isEn() ? "Moved to Trash" : "Перемещено в корзину",
          {
            label: isEn() ? "Undo" : "Отменить",
            onClick: async () => {
              await api.setItemStatus(item.uid, prevStatus);
              await store.refreshAfterMutation(item.uid);
            },
          },
          5000,
        );
        break;
      }
      case "tags":
        store.contextMenu = { x, y, item, initialSub: "tags" };
        break;
      case "move":
        store.contextMenu = { x, y, item, initialSub: "move" };
        break;
      case "focus":
        store.contextMenu = { x, y, item, initialSub: "focus" };
        break;
      case "subtask":
        store.contextMenu = { x, y, item, initialSub: "subtask" };
        break;
      case "due":
        store.contextMenu = { x, y, item, initialSub: "due" };
        break;
      case "priority":
        store.contextMenu = { x, y, item, initialSub: "priority" };
        break;
    }
  }

  function markSuppressRowClick(uid: string) {
    suppressNextRowClickUid = uid;
    clearTimeout(suppressClickTimer);
    suppressClickTimer = setTimeout(() => {
      if (suppressNextRowClickUid === uid) suppressNextRowClickUid = null;
    }, 320);
  }

  $effect(() => {
    if (store.mobileQuickAddOpen) {
      if (store.mobileQuickAddPrefill) {
        quickInput = store.mobileQuickAddPrefill;
        handleQuickInput();
      }
      setTimeout(() => mobileQaInputEl?.focus(), 60);
    }
  });

  function onListTouchStart(e: TouchEvent) {
    if (!scrollEl || scrollEl.scrollTop > 2 || e.touches.length !== 1) return;
    pullStartY = e.touches[0].clientY;
    pulling = true;
  }

  function onListTouchMove(e: TouchEvent) {
    if (!pulling || e.touches.length !== 1) return;
    const dy = e.touches[0].clientY - pullStartY;
    if (dy > 0 && (!scrollEl || scrollEl.scrollTop <= 2)) {
      pullDistance = Math.min(92, dy * 0.6);
    } else {
      pullDistance = 0;
    }
  }

  function onListTouchEnd() {
    if (pulling && pullDistance >= 64) {
      void store.runSyncNow(true);
    }
    pulling = false;
    pullDistance = 0;
  }

  function swipeRow(node: HTMLElement, initialItem: ItemSummaryDto) {
    let curItem = initialItem;
    let startX = 0;
    let startY = 0;
    let baseOffset = 0;
    let rawOffset = 0;
    let moved = false;
    let touchDragArmed = false;
    let touchDragging = false;
    let lastClientX = 0;
    let lastClientY = 0;
    let axisLock: "none" | "x" | "y" = "none";

    const getRevealW = (side: "left" | "right") => {
      const len = side === "right" ? swipeRightActions.length : swipeLeftActions.length;
      return len > 0 ? len * 52 + 16 : 0;
    };

    const onStart = (e: TouchEvent) => {
      if (e.touches.length !== 1) return;
      const target = e.target as HTMLElement | null;
      if (target?.closest(".ui-chk, .sub-chev-btn, .swipe-circle-btn, input, textarea, select, a")) return;
      if (revealedSwipeUid && revealedSwipeUid !== curItem.uid) {
        closeRevealedSwipe();
      }
      const t0 = e.touches[0];
      startX = t0.clientX;
      startY = t0.clientY;
      lastClientX = t0.clientX;
      lastClientY = t0.clientY;
      baseOffset =
        revealedSwipeUid === curItem.uid
          ? revealedSwipeSide === "right"
            ? getRevealW("right")
            : -getRevealW("left")
          : 0;
      rawOffset = baseOffset;
      moved = false;
      touchDragArmed = false;
      touchDragging = false;
      axisLock = "none";
      swipeDeepArmed = false;
      swipeStageIdx = -1;
      clearTimeout(longPressTimer);
      longPressTimer = setTimeout(() => {
        if (!moved && axisLock === "none") {
          touchDragArmed = true;
          swipeDx = 0;
          swipeUid = null;
          swipeDeepArmed = false;
          try {
            triggerHaptic("drag");
          } catch (err) {
            console.debug("[TaskList] haptic drag ignored:", err);
          }
        }
      }, 380);
    };

    const onMove = (e: TouchEvent) => {
      if (e.touches.length !== 1) return;
      const t0 = e.touches[0];
      lastClientX = t0.clientX;
      lastClientY = t0.clientY;
      const dx = t0.clientX - startX;
      const dy = t0.clientY - startY;
      const dist = Math.hypot(dx, dy);

      if (touchDragArmed) {
        if (!touchDragging && dist >= 12) {
          touchDragging = true;
          dragItemUid = curItem.uid;
          swipeUid = null;
          swipeDx = 0;
        }
        if (touchDragging) {
          e.preventDefault();
          const el = document.elementFromPoint(t0.clientX, t0.clientY) as HTMLElement | null;
          const rowEl = el?.closest("[data-item-uid]") as HTMLElement | null;
          const grpEl = el?.closest("[data-group-key]") as HTMLElement | null;
          if (rowEl && rowEl.dataset.itemUid && rowEl.dataset.itemUid !== curItem.uid) {
            const r = rowEl.getBoundingClientRect();
            const relY = (t0.clientY - r.top) / Math.max(1, r.height);
            dragOverItemUid = rowEl.dataset.itemUid;
            dragDropMode = relY < 0.28 ? "before" : relY > 0.72 ? "after" : "inside";
            dragOverGroupKey = null;
          } else if (grpEl && grpEl.dataset.groupKey) {
            dragOverGroupKey = grpEl.dataset.groupKey;
            dragOverItemUid = null;
            dragDropMode = null;
          } else {
            dragOverItemUid = null;
            dragDropMode = null;
            dragOverGroupKey = null;
          }
          return;
        }
        return;
      }

      if (dist >= 8) {
        moved = true;
        clearTimeout(longPressTimer);
      }
      if (axisLock === "none" && dist >= 8) {
        if (Math.abs(dx) > Math.abs(dy) * 1.15) {
          axisLock = "x";
          swipeUid = curItem.uid;
        } else {
          axisLock = "y";
          return;
        }
      }
      if (axisLock !== "x" || swipeUid !== curItem.uid) return;
      e.preventDefault();

      const hasRight = swipeRightActions.length > 0;
      const hasLeft = swipeLeftActions.length > 0;
      let raw = baseOffset + dx;
      if (raw > 0 && !hasRight) raw = 0;
      if (raw < 0 && !hasLeft) raw = 0;
      rawOffset = raw;

      const rightRev = getRevealW("right");
      const leftRev = getRevealW("left");
      let visual = raw;
      if (raw > rightRev) {
        visual = rightRev + (raw - rightRev) * 0.35;
      } else if (raw < -leftRev) {
        visual = -leftRev + (raw + leftRev) * 0.35;
      }
      swipeDx = visual;

      const deepThreshold = Math.max(210, Math.round((paneWidth || 390) * 0.58));
      const absRaw = Math.abs(raw);
      const slots = raw > 0 ? swipeRightActions : swipeLeftActions;
      const nextDeep = slots.length > 0 && absRaw >= deepThreshold;
      if (nextDeep && !swipeDeepArmed) {
        try {
          triggerHaptic("swipe");
        } catch (err) {
          console.debug("[TaskList] haptic swipe ignored:", err);
        }
      }
      swipeDeepArmed = nextDeep;

      const absVis = Math.abs(visual);
      const nextStage = nextDeep
        ? slots.length - 1
        : absVis < 42
          ? -1
          : Math.min(slots.length - 1, Math.floor((absVis - 42) / 48));
      if (nextStage !== swipeStageIdx && nextStage >= 0 && !nextDeep) {
        try {
          triggerHaptic("swipe");
        } catch (err) {
          console.debug("[TaskList] haptic tick ignored:", err);
        }
      }
      swipeStageIdx = nextStage;
    };

    const onEnd = () => {
      clearTimeout(longPressTimer);
      if (touchDragging) {
        const dropUid = dragItemUid || curItem.uid;
        const dropRowUid = dragOverItemUid;
        const dropMode = dragDropMode;
        const dropGrpKey = dragOverGroupKey;
        touchDragArmed = false;
        touchDragging = false;
        dragItemUid = null;
        dragOverItemUid = null;
        dragDropMode = null;
        dragOverGroupKey = null;
        markSuppressRowClick(curItem.uid);
        if (dropRowUid && dropMode && dropRowUid !== dropUid) {
          const targetItem =
            mergedItems.find((x) => x.uid === dropRowUid) ??
            Object.values(subtaskTreeMap).flat().find((x) => x.uid === dropRowUid);
          if (targetItem) {
            void applyDropOnRow(dropUid, targetItem, dropMode);
          }
        } else if (dropGrpKey) {
          const grpRow = flatRows.rows.find((r) => r.kind === "group" && r.key === dropGrpKey);
          if (grpRow && grpRow.kind === "group" && grpRow.groupMeta) {
            void applyDropOnGroupMeta(dropUid, grpRow.groupMeta);
          }
        }
        return;
      }
      if (touchDragArmed && !moved) {
        touchDragArmed = false;
        markSuppressRowClick(curItem.uid);
        store.contextMenu = { x: lastClientX, y: lastClientY, item: curItem };
        return;
      }
      touchDragArmed = false;
      if (axisLock === "x" && swipeUid === curItem.uid) {
        const absRaw = Math.abs(rawOffset);
        if (absRaw > 10 || Math.abs(swipeDx) > 10) {
          markSuppressRowClick(curItem.uid);
        }
        const isRight = rawOffset > 0;
        const slots = isRight ? swipeRightActions : swipeLeftActions;
        const deepThreshold = Math.max(210, Math.round((paneWidth || 390) * 0.58));
        if (slots.length > 0 && (swipeDeepArmed || absRaw >= deepThreshold)) {
          const picked = slots[slots.length - 1];
          swipeUid = null;
          swipeDx = 0;
          swipeStageIdx = -1;
          swipeDeepArmed = false;
          axisLock = "none";
          void executeSwipeAction(picked, curItem);
          return;
        }
        if (slots.length > 0 && Math.abs(swipeDx) >= 42) {
          revealedSwipeUid = curItem.uid;
          revealedSwipeSide = isRight ? "right" : "left";
        } else {
          closeRevealedSwipe();
        }
      }
      swipeUid = null;
      swipeDx = 0;
      swipeStageIdx = -1;
      swipeDeepArmed = false;
      axisLock = "none";
    };

    node.addEventListener("touchstart", onStart, { passive: true });
    node.addEventListener("touchmove", onMove, { passive: false });
    node.addEventListener("touchend", onEnd, { passive: true });
    node.addEventListener("touchcancel", onEnd, { passive: true });

    return {
      update(nextItem: ItemSummaryDto) {
        curItem = nextItem;
      },
      destroy() {
        clearTimeout(longPressTimer);
        node.removeEventListener("touchstart", onStart);
        node.removeEventListener("touchmove", onMove);
        node.removeEventListener("touchend", onEnd);
        node.removeEventListener("touchcancel", onEnd);
      },
    };
  }

  const ROW_HEIGHT = 42;
  const GROUP_HEIGHT = 32;
  const OVERSCAN = 10;

  let quickInput = $state("");
  let nlpPreview = $state.raw<ParsedQuickAdd | null>(null);
  let qaFocused = $state(false);
  let qaDueAt = $state<string | null>(null);
  let qaAllDay = $state(true);
  let qaPriority = $state<string>("none");
  let qaTags = $state<string[]>([]);
  let qaListUid = $state<string | null>(null);
  let qaFolderUid = $state<string | null>(null);
  let qaSectionUid = $state<string | null>(null);
  let qaGroupChipLabel = $state<string | null>(null);
  let qaRepeatRrule = $state<string | null>(null);
  let qaPicker = $state<"date" | "prio" | "tags" | "list" | "repeat" | "tpl" | "rem" | null>(null);
  let qaReminders = $state<string[]>([]);
  let bulkAiMenuOpen = $state(false);
  let selectionScopeLabel = $state<string | null>(null);
  const QA_REM_PRESETS = [
    { val: "TRIGGER:PT0S", ru: "Вовремя", en: "At time" },
    { val: "TRIGGER:-PT15M", ru: "За 15 мин", en: "15m before" },
    { val: "TRIGGER:-PT1H", ru: "За 1 ч", en: "1h before" },
    { val: "TRIGGER:-P1D", ru: "За 1 день", en: "1d before" },
  ];
  function toggleQaReminder(val: string) {
    qaReminders = qaReminders.includes(val) ? qaReminders.filter((x) => x !== val) : [...qaReminders, val];
  }
  function formatQaRemLabel(val: string): string {
    const en = isEn();
    const hit = QA_REM_PRESETS.find((p) => p.val === val);
    if (hit) return en ? hit.en : hit.ru;
    return val.replace(/^TRIGGER:/i, "");
  }
  function applyQaPresetById(id: string) {
    if (id === "today") applyQaDayOffset(0);
    else if (id === "evening") applyQaDayOffset(0, 19);
    else if (id === "tomorrow") applyQaDayOffset(1);
    else if (id === "plus_3d") applyQaDayOffset(3);
    else if (id === "plus_7d") applyQaDayOffset(7);
    else if (id === "next_week") {
      const d = new Date();
      const delta = ((8 - d.getDay()) % 7) || 7;
      applyQaDayOffset(delta);
    } else if (id === "no_date") {
      qaDueAt = null;
      qaAllDay = true;
      qaPicker = null;
    }
  }
  function qaPresetLabel(id: string): string {
    const en = isEn();
    switch (id) {
      case "today": return t("today");
      case "evening": return t("eveningPreset");
      case "tomorrow": return t("tomorrow");
      case "plus_3d": return en ? "+3d" : "+3д";
      case "plus_7d": return t("plus7d");
      case "next_week": return en ? "Next Mon" : "Пн";
      case "no_date": return en ? "No date" : "Без даты";
      default: return id;
    }
  }
  let qaTagQuery = $state("");
  let qaListQuery = $state("");
  let qaCustomDate = $state("");

  $effect(() => {
    if (qaPicker !== "tags") qaTagQuery = "";
    if (qaPicker !== "list") qaListQuery = "";
  });

  let activeListObj = $derived.by(() => {
    const view = store.currentView;
    if (view.kind !== "list") return null;
    return (store.sidebar?.lists ?? []).find((l) => l.uid === view.uid) ?? null;
  });
  let isNoteListView = $derived(Boolean(activeListObj?.kind === "note"));
  let isNoteOnlyView = $derived(store.currentView.kind === "notes" || isNoteListView);

  let normalizedQaTagQuery = $derived(qaTagQuery.trim().replace(/^#+/, "").trim());
  let filteredQaTags = $derived.by(() => {
    const q = normalizedQaTagQuery.toLowerCase();
    const all = store.sidebar?.tags ?? [];
    if (!q) return all;
    return all.filter((tg) => tg.label.toLowerCase().includes(q));
  });
  let qaTagExactMatch = $derived(
    normalizedQaTagQuery.length > 0 &&
      (store.sidebar?.tags ?? []).some((tg) => tg.label.toLowerCase() === normalizedQaTagQuery.toLowerCase()),
  );

  let normalizedQaListQuery = $derived(qaListQuery.trim());
  let filteredQaLists = $derived.by(() => {
    const q = normalizedQaListQuery.toLowerCase();
    const all = store.sidebar?.lists ?? [];
    if (!q) return all;
    return all.filter((lst) => lst.name.toLowerCase().includes(q));
  });
  let qaListExactMatch = $derived(
    normalizedQaListQuery.length > 0 &&
      (store.sidebar?.lists ?? []).some((lst) => lst.name.toLowerCase() === normalizedQaListQuery.toLowerCase()),
  );
  let filteredQaNoteFolders = $derived.by(() => {
    if (!isNoteListView || !activeListObj) return [];
    const q = normalizedQaListQuery.toLowerCase();
    const all = (store.noteFolders ?? []).filter((f) => f.list_uid === activeListObj.uid && !f.deleted_at);
    if (!q) return all;
    return all.filter((f) => f.name.toLowerCase().includes(q));
  });
  let qaFolderExactMatch = $derived(
    isNoteListView &&
      Boolean(activeListObj) &&
      normalizedQaListQuery.length > 0 &&
      (store.noteFolders ?? []).some(
        (f) =>
          f.list_uid === activeListObj!.uid &&
          !f.deleted_at &&
          f.name.toLowerCase() === normalizedQaListQuery.toLowerCase(),
      ),
  );
  let effectiveRowHeight = $derived(store.appPrefs.display_density === "comfortable" ? 50 : ROW_HEIGHT);

  let scrollEl: HTMLDivElement | undefined = $state();
  let scrollTop = $state(0);
  let viewportHeight = $state(600);
  let previewTimer: ReturnType<typeof setTimeout> | undefined;
  let previewSeq = 0;

  let sortMenuOpen = $state(false);
  let optsMenuOpen = $state(false);
  let subtaskTreeMap = $state.raw<Record<string, ItemSummaryDto[]>>({});
  let subtaskFallbackAncestors = $state.raw<Record<string, string>>({});
  let collapsedParents = $state<Record<string, boolean>>({});
  let subtaskFetchSeq = 0;

  function toggleParentCollapse(uid: string, e: MouseEvent) {
    e.stopPropagation();
    collapsedParents = { ...collapsedParents, [uid]: !collapsedParents[uid] };
  }

  let dragItemUid = $state<string | null>(null);
  let dragOverItemUid = $state<string | null>(null);
  let dragDropMode = $state<"before" | "after" | "inside" | null>(null);
  let dragOverGroupKey = $state<string | null>(null);

  async function applyDropOnGroupMeta(uid: string, groupMeta: GroupAddMeta | undefined) {
    if (!uid || !groupMeta) return;
    const item = mergedItems.find((x) => x.uid === uid) ?? Object.values(subtaskTreeMap).flat().find((x) => x.uid === uid);
    if (!item) return;
    try {
      const gb = store.viewPrefs.group_by;
      if (gb === "list" && groupMeta.listUid && groupMeta.listUid !== item.list_uid) {
        await api.moveItemToList(uid, groupMeta.listUid);
        await store.refreshAfterMutation(uid);
        store.showToast(isEn() ? `Moved to "${groupMeta.label}"` : `Перенесено в «${groupMeta.label}»`);
      } else if (gb === "priority" && groupMeta.priority && groupMeta.priority !== item.priority) {
        const det = await api.getItemDetail(uid);
        if (det) {
          await api.upsertItem({ ...det, priority: groupMeta.priority });
          await store.refreshAfterMutation(uid);
        }
      } else if (gb === "date") {
        await api.setItemDue(uid, groupMeta.dueAt ?? null, groupMeta.allDay ?? false);
        await store.refreshAfterMutation(uid);
      } else if (gb === "tag" && groupMeta.tag) {
        const nextTags = item.tags.includes(groupMeta.tag) ? item.tags : [...item.tags, groupMeta.tag];
        await api.setItemTags(uid, nextTags);
        await store.refreshAfterMutation(uid);
      } else if (gb === "section" && groupMeta.listUid) {
        const det = await api.getItemDetail(uid);
        if (det) {
          await api.upsertItem({ ...det, list_uid: groupMeta.listUid, section_uid: groupMeta.sectionUid ?? null });
          await store.refreshAfterMutation(uid);
        }
      }
      triggerHaptic("complete");
    } catch (err) {
      store.showToast(isEn() ? `Move failed: ${err}` : `Ошибка переноса: ${err}`);
    }
  }

  async function applyDropOnRow(uid: string, target: ItemSummaryDto, mode: "before" | "after" | "inside" | null) {
    if (!uid || uid === target.uid) return;
    if (mode === "inside") {
      try {
        await api.linkParentItem(uid, target.uid);
        await store.refreshAfterMutation(target.uid);
        triggerHaptic("complete");
        store.showToast(isEn() ? `Moved under "${target.title}"` : `Сделано подзадачей «${target.title}»`);
      } catch (err) {
        store.showToast(isEn() ? `Reparent failed: ${err}` : `Ошибка вложения: ${err}`);
      }
      return;
    }
    const src = mergedItems.find((x) => x.uid === uid) ?? Object.values(subtaskTreeMap).flat().find((x) => x.uid === uid);
    if (!src) return;

    const siblings = (target.parent_uid
      ? subtaskTreeMap[target.parent_uid] ?? Object.values(subtaskTreeMap).flat().filter((x) => x.parent_uid === target.parent_uid)
      : sortedItems.filter((x) => !x.parent_uid && x.list_uid === target.list_uid)
    ).filter((x) => x.uid !== uid);
    const tIdx = siblings.findIndex((x) => x.uid === target.uid);
    const targetSort = Number(target.sort_order ?? 0);
    const parseSo = (it: ItemSummaryDto | undefined): number | null => {
      if (!it || it.sort_order === null || it.sort_order === undefined || it.sort_order === "") return null;
      const n = Number(it.sort_order);
      return Number.isFinite(n) ? n : null;
    };
    let newOrder: number;
    if (mode === "before") {
      const prevSo = tIdx > 0 ? parseSo(siblings[tIdx - 1]) : null;
      if (prevSo !== null && Number.isFinite(targetSort) && prevSo !== targetSort) {
        newOrder = Math.trunc((prevSo + targetSort) / 2);
      } else {
        newOrder = (Number.isFinite(targetSort) ? targetSort : Date.now()) - 1024;
      }
    } else {
      const nextSo = tIdx >= 0 && tIdx + 1 < siblings.length ? parseSo(siblings[tIdx + 1]) : null;
      if (nextSo !== null && Number.isFinite(targetSort) && nextSo !== targetSort) {
        newOrder = Math.trunc((targetSort + nextSo) / 2);
      } else {
        newOrder = (Number.isFinite(targetSort) ? targetSort : Date.now()) + 1024;
      }
    }
    try {
      await api.reorderItem(uid, newOrder, target.list_uid, target.parent_uid ?? null, true);
      if (src.section_uid !== target.section_uid && target.section_uid) {
        const det = await api.getItemDetail(uid);
        if (det) await api.upsertItem({ ...det, section_uid: target.section_uid });
      }
      await store.refreshAfterMutation(uid);
      triggerHaptic("complete");
    } catch (err) {
      store.showToast(isEn() ? `Reorder failed: ${err}` : `Ошибка сортировки: ${err}`);
    }
  }

  async function handleTaskDropOnGroup(groupMeta: GroupAddMeta | undefined, e: DragEvent) {
    e.preventDefault();
    const uid = dragItemUid || e.dataTransfer?.getData("text/x-ticklite-uid") || "";
    dragItemUid = null;
    dragOverItemUid = null;
    dragDropMode = null;
    dragOverGroupKey = null;
    await applyDropOnGroupMeta(uid, groupMeta);
  }

  async function handleTaskDropOnRow(target: ItemSummaryDto, e: DragEvent) {
    e.preventDefault();
    const uid = dragItemUid || e.dataTransfer?.getData("text/x-ticklite-uid") || "";
    const mode = dragDropMode;
    dragItemUid = null;
    dragOverItemUid = null;
    dragDropMode = null;
    dragOverGroupKey = null;
    await applyDropOnRow(uid, target, mode);
  }

  function localDateKey(d: Date): string {
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  }

  function isSubtaskVisibleInDateView(sub: ItemSummaryDto): boolean {
    const vk = store.currentView.kind;
    if (vk !== "today" && vk !== "tomorrow" && vk !== "next7_days") return true;
    const effectiveDue = sub.due_at ?? sub.start_at;
    if (!effectiveDue) return false;
    const dueDt = new Date(effectiveDue);
    if (Number.isNaN(dueDt.getTime())) return false;
    const subKey = localDateKey(dueDt);
    const now = new Date();
    const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
    if (vk === "today") {
      return subKey <= localDateKey(today);
    }
    if (vk === "tomorrow") {
      const tom = new Date(today);
      tom.setDate(tom.getDate() + 1);
      return subKey === localDateKey(tom);
    }
    const plus7 = new Date(today);
    plus7.setDate(plus7.getDate() + 7);
    return subKey <= localDateKey(plus7);
  }

  $effect(() => {
    const showSubs = store.viewPrefs.show_subtasks;
    const _ver = store.dataVersion;
    const _vk = store.currentView.kind;
    void _vk;
    const parentIds = mergedItems.filter((x) => x.subtask_total > 0).map((x) => x.uid);
    if (!showSubs || parentIds.length === 0) {
      subtaskTreeMap = {};
      subtaskFallbackAncestors = {};
      return;
    }
    const seq = ++subtaskFetchSeq;
    void api.listSubtasksTree(parentIds).then((subs) => {
      if (seq !== subtaskFetchSeq) return;
      const rootSet = new Set(mergedItems.filter((x) => !x.parent_uid).map((x) => x.uid));
      const byUid = new Map<string, ItemSummaryDto>();
      for (const it of mergedItems) byUid.set(it.uid, it);
      for (const s of subs) byUid.set(s.uid, s);

      const isHidden = (it: ItemSummaryDto): boolean => {
        if (!store.viewPrefs.show_completed && (it.status === "completed" || it.status === "cancelled")) return true;
        return !isSubtaskVisibleInDateView(it);
      };

      const findVisibleAncestor = (s: ItemSummaryDto): string | null => {
        let cur = s.parent_uid;
        const seen = new Set<string>([s.uid]);
        while (cur && !seen.has(cur)) {
          seen.add(cur);
          const anc = byUid.get(cur);
          if (!anc) {
            return rootSet.has(cur) ? cur : null;
          }
          if (!isHidden(anc) || (!anc.parent_uid && rootSet.has(anc.uid))) {
            return anc.uid;
          }
          cur = anc.parent_uid;
        }
        return null;
      };

      const map: Record<string, ItemSummaryDto[]> = {};
      const viaMap: Record<string, string> = {};
      const seenChild = new Set<string>();
      for (const s of subs) {
        if (!s.parent_uid || seenChild.has(s.uid)) continue;
        if (isHidden(s)) continue;
        const anchorUid = findVisibleAncestor(s);
        if (!anchorUid || anchorUid === s.uid) continue;
        seenChild.add(s.uid);
        if (anchorUid !== s.parent_uid) {
          const midParent = byUid.get(s.parent_uid);
          if (midParent?.title) {
            viaMap[s.uid] = midParent.title;
          }
        }
        if (!map[anchorUid]) map[anchorUid] = [];
        map[anchorUid].push(s);
      }
      subtaskTreeMap = map;
      subtaskFallbackAncestors = viaMap;
    });
  });
  let collapsedGroups = $state<Record<string, boolean>>({});
  let habitsCollapsed = $state(false);
  let habitEditorOpen = $state(false);
  let editingHabit = $state<HabitViewDto | null>(null);
  let habitJournalOpen = $state(false);
  let journalHabit = $state<HabitViewDto | null>(null);
  let habitCtx = $state<{ x: number; y: number; habit: HabitViewDto } | null>(null);

  function todayStampNum(): number {
    const n = new Date();
    return Number(`${n.getFullYear()}${String(n.getMonth() + 1).padStart(2, "0")}${String(n.getDate()).padStart(2, "0")}`);
  }

  async function stepHabitValue(h: HabitViewDto, delta: number, e?: MouseEvent) {
    e?.stopPropagation();
    const nextVal = Math.max(0, Math.round((Number(h.today_value || 0) + delta) * 100) / 100);
    if (delta > 0 && h.today_value < h.goal && nextVal >= h.goal) {
      store.playDoneSound();
    }
    store.habits = await api.setHabitCheckinValue(h.uid, todayStampNum(), nextVal);
    await store.notifyMutated({ habits: true, sidebar: false, sync: true });
  }

  async function resetHabitToday(h: HabitViewDto) {
    habitCtx = null;
    store.habits = await api.setHabitCheckinValue(h.uid, todayStampNum(), 0);
    await store.notifyMutated({ habits: true, sidebar: false, sync: true });
  }

  function openHabitEdit(h: HabitViewDto, e?: MouseEvent) {
    e?.stopPropagation();
    habitCtx = null;
    editingHabit = h;
    habitEditorOpen = true;
  }

  function openHabitCreate(e?: MouseEvent) {
    e?.stopPropagation();
    habitCtx = null;
    editingHabit = null;
    habitEditorOpen = true;
  }

  function openHabitJournal(h: HabitViewDto, e?: MouseEvent) {
    e?.stopPropagation();
    habitCtx = null;
    journalHabit = h;
    habitJournalOpen = true;
  }

  function openHabitCtxMenu(e: MouseEvent, h: HabitViewDto) {
    e.preventDefault();
    e.stopPropagation();
    habitCtx = {
      x: Math.min(e.clientX, window.innerWidth - 220),
      y: Math.min(e.clientY, window.innerHeight - 280),
      habit: h,
    };
  }

  let selectedUids = $state<Record<string, boolean>>({});
  let lastClickedUid = $state<string | null>(null);
  let metaPicker = $state<{ mode: "list" | "tag"; item: ItemSummaryDto; x: number; y: number } | null>(null);
  let bulkSubMode = $state<"none" | "move" | "tag">("none");

  $effect(() => {
    if (!habitCtx) return;
    return store.pushBackHandler(() => {
      if (!habitCtx) return false;
      habitCtx = null;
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

  let lastViewSig = "";
  $effect(() => {
    const v = store.currentView;
    const sig = v.kind === "list" ? `l:${v.uid}` : v.kind === "tag" ? `t:${v.uid}` : v.kind === "filter" ? `f:${v.id}` : v.kind;
    if (sig !== lastViewSig) {
      lastViewSig = sig;
      selectedUids = {};
      lastClickedUid = null;
      bulkSubMode = "none";
    }
  });

  $effect(() => {
    const present = new Set<string>();
    for (const it of mergedItems) {
      present.add(it.uid);
    }
    for (const list of Object.values(subtaskTreeMap)) {
      for (const s of list) {
        present.add(s.uid);
      }
    }
    const cur = selectedUids;
    const keys = Object.keys(cur);
    if (keys.some((k) => !present.has(k))) {
      const next: Record<string, boolean> = {};
      for (const k of keys) {
        if (cur[k] && present.has(k)) next[k] = true;
      }
      selectedUids = next;
    }
  });

  function allVisibleUids(): string[] {
    const out = new Set<string>();
    if (jediTodayActive) {
      if (jediMustExpanded) {
        for (const it of jediBuckets.mustToday) out.add(it.uid);
      }
      if (jediCanWeekExpanded) {
        for (const it of jediBuckets.canWeek) out.add(it.uid);
      }
      if (jediTailsExpanded) {
        for (const it of jediBuckets.tails) out.add(it.uid);
      }
      return Array.from(out);
    }
    if (jediProjectsActive) {
      for (const grp of jediProjectGroups) {
        const isCol = store.viewPrefs.group_by !== "none" && Boolean(collapsedGroups[`jproj:${grp.key}`]);
        if (!isCol) {
          for (const it of grp.items) out.add(it.uid);
        }
      }
      if (jediPausedProjectsExpanded) {
        for (const it of jediProjectsSplit.paused) out.add(it.uid);
      }
      return Array.from(out);
    }
    if (jediLaterActive) {
      for (const grp of jediLaterGroups) {
        const isCol = store.viewPrefs.group_by !== "none" && Boolean(collapsedGroups[`jlater:${grp.key}`]);
        if (!isCol) {
          for (const it of grp.items) out.add(it.uid);
        }
      }
      return Array.from(out);
    }
    for (const r of flatRows.rows) {
      if (r.kind === "item") out.add(r.item.uid);
    }
    return Array.from(out);
  }

  function findActiveSectionScope(): { label: string; uids: string[] } | null {
    const anchor = store.selectedUid ?? lastClickedUid;
    if (!anchor) return null;
    if (jediTodayActive) {
      if (jediBuckets.mustToday.some((x) => x.uid === anchor)) {
        return { label: t("jediMustToday"), uids: jediBuckets.mustToday.map((x) => x.uid) };
      }
      if (jediBuckets.canWeek.some((x) => x.uid === anchor)) {
        return { label: t("jediCanWeek"), uids: jediBuckets.canWeek.map((x) => x.uid) };
      }
      if (jediBuckets.tails.some((x) => x.uid === anchor)) {
        return { label: t("jediTailsTitle"), uids: jediBuckets.tails.map((x) => x.uid) };
      }
    }
    // Classic grouped sections via flatRows
    let curLabel: string | null = null;
    let curUids: string[] = [];
    let foundLabel: string | null = null;
    let foundUids: string[] = [];
    for (const row of flatRows.rows) {
      if (row.kind === "group") {
        if (foundLabel) break;
        curLabel = row.title;
        curUids = [];
      } else if (row.kind === "item") {
        curUids.push(row.item.uid);
        if (row.item.uid === anchor && curLabel) {
          foundLabel = curLabel;
          foundUids = curUids;
        }
      }
    }
    if (foundLabel && foundUids.length > 0 && foundUids.length < mergedItems.length) {
      return { label: foundLabel, uids: foundUids };
    }
    return null;
  }

  function selectAllInCurrentView() {
    const next: Record<string, boolean> = {};
    for (const uid of allVisibleUids()) {
      next[uid] = true;
    }
    selectedUids = next;
    selectionScopeLabel = null;
    window.getSelection()?.removeAllRanges();
  }

  function handleSmartSelectAll() {
    const sec = findActiveSectionScope();
    const allUids = allVisibleUids();
    if (sec && sec.uids.length > 0 && sec.uids.length < allUids.length) {
      const secAllSelected = sec.uids.every((uid) => Boolean(selectedUids[uid]));
      const totalSelected = Object.keys(selectedUids).filter((k) => selectedUids[k]).length;
      if (!secAllSelected || totalSelected !== sec.uids.length) {
        const next: Record<string, boolean> = {};
        for (const uid of sec.uids) next[uid] = true;
        selectedUids = next;
        selectionScopeLabel = sec.label;
        window.getSelection()?.removeAllRanges();
        return;
      }
    }
    selectAllInCurrentView();
  }

  function openBulkAiAction(mode: "simplify3" | "triage" | "split" | "custom") {
    bulkAiMenuOpen = false;
    const uids = [...selectedList];
    if (uids.length === 0) return;
    const capped = uids.slice(0, 15);
    const en = isEn();
    const label = en ? `Selected (${capped.length})` : `Выбранные (${capped.length})`;
    const scopeId = capped.join(",");
    if (mode === "custom") {
      store.openAiPanel("selected", scopeId, label, "", false, { selectedUids: capped, batchMode: null });
      return;
    }
    if (mode === "simplify3") {
      const prompt = en
        ? `For each selected task (${capped.length}), emit EXACTLY 3 update_task ops with the same uid proposing 3 distinct concrete 10–15 minute physical first-step titles. Keep all details safe and never delete tasks.`
        : `Для каждой выбранной задачи (${capped.length}) верни РОВНО 3 операции update_task с тем же uid — 3 разных понятных физических первых шага на 10–15 мин. Ничего не удаляй.`;
      store.openAiPanel("selected", scopeId, label, prompt, true, { selectedUids: capped, batchMode: "simplify3" });
      return;
    }
    if (mode === "triage") {
      const prompt = en
        ? `Triage the ${capped.length} selected tasks calmly into Focus Today (must_today), This Week (can_week), or Later (later) using update_task. Never delete tasks.`
        : `Бережно разложи ${capped.length} выбранных задач по коробкам: «Главные на сегодня» (must_today), «На этой неделе» (can_week) или «Позже» (later) через update_task. Ничего не удаляй.`;
      store.openAiPanel("selected", scopeId, label, prompt, true, { selectedUids: capped, batchMode: "triage" });
      return;
    }
    const prompt = en
      ? `Break each of the ${capped.length} selected tasks into 2–4 concrete checklist steps or subtasks using split_checklist / create_subtask. Never delete tasks.`
      : `Разбей каждую из ${capped.length} выбранных задач на 2–4 конкретных шага чек-листа или подзадачи (split_checklist / create_subtask). Ничего не удаляй.`;
    store.openAiPanel("selected", scopeId, label, prompt, true, { selectedUids: capped, batchMode: "split" });
  }

  let lastSelectAllSeq = 0;
  $effect(() => {
    const seq = store.mobileSelectAllSeq;
    if (seq > lastSelectAllSeq) {
      lastSelectAllSeq = seq;
      selectAllInCurrentView();
    }
  });

  $effect(() => {
    const pUid = store.lastCreatedSubtaskParentUid;
    if (pUid) {
      if (collapsedParents[pUid]) {
        collapsedParents = { ...collapsedParents, [pUid]: false };
      }
      store.lastCreatedSubtaskParentUid = null;
    }
  });

  let selectedList = $derived(Object.keys(selectedUids).filter((k) => selectedUids[k]));
  let selectedCount = $derived(selectedList.length);

  let pinnedActions = $derived(
    (store.appPrefs.pinned_quick_actions ?? [])
      .map((id) => QUICK_ACTION_MAP.get(id))
      .filter((x): x is NonNullable<typeof x> => Boolean(x))
      .slice(0, 5),
  );

  let contextTagLabel = $derived.by(() => {
    if (store.currentView.kind !== "tag") return null;
    const uid = store.currentView.uid;
    return store.sidebar?.tags.find((t) => t.uid === uid)?.label ?? uid;
  });

  let viewCtx = $derived(store.deriveQuickAddContext());
  let qaListObj = $derived(qaListUid ? store.sidebar?.lists.find((l) => l.uid === qaListUid) ?? null : null);
  let qaDupListChip = $derived(
    Boolean(qaGroupChipLabel && qaListObj && qaGroupChipLabel.trim().toLowerCase() === qaListObj.name.trim().toLowerCase()),
  );
  let qaDupViewChip = $derived(
    Boolean(qaGroupChipLabel && viewCtx.label && qaGroupChipLabel.trim().toLowerCase() === viewCtx.label.trim().toLowerCase()),
  );
  let ignoreViewContext = $state(false);

  $effect(() => {
    void store.currentView;
    void store.viewPrefs.group_by;
    ignoreViewContext = false;
    qaSectionUid = null;
    qaGroupChipLabel = null;
    scrollTop = 0;
    if (scrollEl) scrollEl.scrollTop = 0;
  });

  let mergedItems = $derived(store.items);

  function dateBucket(dueAt: string | null, allDay?: boolean, status?: string): string {
    if (!dueAt) return t("noDate");
    const d = new Date(dueAt);
    if (Number.isNaN(d.getTime())) return t("noDate");
    const now = new Date();
    const startToday = new Date(now.getFullYear(), now.getMonth(), now.getDate());
    const startTom = new Date(startToday);
    startTom.setDate(startTom.getDate() + 1);
    const startDayAfter = new Date(startTom);
    startDayAfter.setDate(startDayAfter.getDate() + 1);
    if (isTaskOverdue(dueAt, allDay, status, now)) return isEn() ? "Overdue" : "Просрочено";
    if (d < startToday) return isEn() ? "Earlier" : "Ранее";
    if (d < startTom) return t("today");
    if (d < startDayAfter) return t("tomorrow");
    return d.toLocaleDateString(localeCode(), { day: "2-digit", month: "short", weekday: "short" });
  }

  function prioRank(p: string): number {
    if (p === "high") return 3;
    if (p === "medium") return 2;
    if (p === "low") return 1;
    return 0;
  }

  function prioGroupLabel(p: string): string {
    if (p === "high") return isEn() ? "High priority" : "Высокий приоритет";
    if (p === "medium") return isEn() ? "Medium priority" : "Средний приоритет";
    if (p === "low") return isEn() ? "Low priority" : "Низкий приоритет";
    return isEn() ? "No priority" : "Без приоритета";
  }

  function isItemOverdue(item: ItemSummaryDto): boolean {
    return isTaskOverdue(item.due_at, item.all_day, item.status);
  }

  function compareTaskItems(a: ItemSummaryDto, b: ItemSummaryDto, sort_by: string, sort_dir: string): number {
    const mul = sort_dir === "desc" ? -1 : 1;
    const loc = localeCode();
    if (sort_by === "date") {
      const da = a.due_at ? Date.parse(a.due_at) : Number.MAX_SAFE_INTEGER;
      const db = b.due_at ? Date.parse(b.due_at) : Number.MAX_SAFE_INTEGER;
      return (da - db) * mul;
    }
    if (sort_by === "priority") {
      return (prioRank(a.priority) - prioRank(b.priority)) * mul;
    }
    if (sort_by === "title") {
      return a.title.localeCompare(b.title, loc) * mul;
    }
    if (sort_by === "tag") {
      const fallback = loc === "en-US" ? "zzz" : "яяя";
      return (a.tags[0] ?? fallback).localeCompare(b.tags[0] ?? fallback, loc) * mul;
    }
    if (sort_by === "created_at") {
      const ca = a.created_at ? Date.parse(a.created_at) : 0;
      const cb = b.created_at ? Date.parse(b.created_at) : 0;
      return (ca - cb) * mul;
    }
    return 0;
  }

  let jediLaterItems = $derived.by(() => {
    const base = [...mergedItems];
    const { sort_by, sort_dir } = store.viewPrefs;
    if (sort_by === "default") return base;
    return base.sort((a, b) => compareTaskItems(a, b, sort_by, sort_dir));
  });

  let sortedItems = $derived.by(() => {
    const visibleIds = new Set(mergedItems.map((x) => x.uid));
    const attachedChildIds = new Set<string>();
    for (const arr of Object.values(subtaskTreeMap)) {
      for (const child of arr) attachedChildIds.add(child.uid);
    }
    let base = [...mergedItems];
    if (!store.viewPrefs.show_subtasks) {
      base = base.filter((x) => !x.parent_uid);
    } else {
      // Deduplicate subtasks attached to ANY visible ancestor (including grandchildren whose mid-parent is completed/filtered)
      base = base.filter((x) => !attachedChildIds.has(x.uid) && (!x.parent_uid || !visibleIds.has(x.parent_uid)));
    }
    const { sort_by, sort_dir } = store.viewPrefs;
    if (sort_by === "default") {
      if (store.appPrefs.defaults.overdue_position === "bottom") {
        const normal: ItemSummaryDto[] = [];
        const overdue: ItemSummaryDto[] = [];
        for (const item of base) {
          if (isItemOverdue(item)) overdue.push(item);
          else normal.push(item);
        }
        return [...normal, ...overdue];
      }
      return base;
    }
    return base.sort((a, b) => compareTaskItems(a, b, sort_by, sort_dir));
  });

  interface GroupAddMeta {
    rawKey: string;
    label: string;
    listUid?: string;
    sectionUid?: string;
    dueAt?: string;
    allDay?: boolean;
    priority?: string;
    tag?: string;
  }

  type FlatRow =
    | { kind: "group"; key: string; title: string; count: number; color?: string | null; itemUids: string[]; groupMeta?: GroupAddMeta; offsetTop: number; height: number }
    | { kind: "item"; key: string; item: ItemSummaryDto; depth: number; hasTreeChildren: boolean; offsetTop: number; height: number };

  let flatRows = $derived.by((): { rows: FlatRow[]; totalHeight: number } => {
    const groupBy = store.viewPrefs.group_by;
    const rows: FlatRow[] = [];
    let y = 0;

    const rowH = effectiveRowHeight;
    const pushItemWithTree = (item: ItemSummaryDto, depth: number, visited: Set<string>) => {
      if (visited.has(item.uid) || depth > 8) return;
      visited.add(item.uid);
      const rawKids = store.viewPrefs.show_subtasks ? (subtaskTreeMap[item.uid] ?? []) : [];
      const kids =
        store.viewPrefs.sort_subtasks && store.viewPrefs.sort_by !== "default" && rawKids.length > 1
          ? [...rawKids].sort((a, b) => compareTaskItems(a, b, store.viewPrefs.sort_by, store.viewPrefs.sort_dir))
          : rawKids;
      rows.push({
        kind: "item",
        key: depth > 0 ? `sub:${item.uid}` : item.uid,
        item,
        depth,
        hasTreeChildren: kids.length > 0,
        offsetTop: y,
        height: rowH,
      });
      y += rowH;
      if (store.viewPrefs.show_subtasks && kids.length > 0 && !collapsedParents[item.uid]) {
        for (const child of kids) {
          pushItemWithTree(child, depth + 1, visited);
        }
      }
    };

    if (groupBy === "none") {
      const visited = new Set<string>();
      for (const item of sortedItems) {
        pushItemWithTree(item, 0, visited);
      }
      return { rows, totalHeight: y };
    }

    const groups = new Map<string, { title: string; color?: string | null; items: ItemSummaryDto[] }>();
    for (const item of sortedItems) {
      let gKey = "other";
      let gTitle = t("otherGroup");
      let gColor: string | null = null;
      if (groupBy === "list") {
        gKey = item.list_uid;
        gTitle = item.list_name ?? t("list");
        gColor = store.sidebar?.lists.find((l) => l.uid === item.list_uid)?.color ?? null;
      } else if (groupBy === "date") {
        gTitle = dateBucket(item.due_at, item.all_day, item.status);
        gKey = gTitle;
      } else if (groupBy === "priority") {
        gKey = item.priority;
        gTitle = prioGroupLabel(item.priority);
        gColor = item.priority === "high" ? "var(--danger)" : item.priority === "medium" ? "var(--warn)" : item.priority === "low" ? "var(--info)" : null;
      } else if (groupBy === "tag") {
        gTitle = item.tags[0] ? `#${item.tags[0]}` : t("noTag");
        gKey = gTitle;
      } else if (groupBy === "section") {
        gTitle = item.section_name ?? t("noSection");
        gKey = item.section_uid ?? "none";
      }
      const grp = groups.get(gKey) ?? { title: gTitle, color: gColor, items: [] };
      grp.items.push(item);
      groups.set(gKey, grp);
    }

    let orderedGroups = Array.from(groups.entries());
    const loc = localeCode();
    if (groupBy === "date") {
      const ovKey = t("overdueBucket");
      const noDateLbl = t("noDate");
      const todayLbl = t("today");
      const tomLbl = t("tomorrow");
      const isOverdueKey = (k: string) => k === ovKey || k === "Просрочено" || k === "Overdue";
      const overdueEntry = orderedGroups.filter(([k]) => isOverdueKey(k));
      const others = orderedGroups.filter(([k]) => !isOverdueKey(k));
      others.sort((a, b) => {
        const ka = a[0];
        const kb = b[0];
        if (ka === noDateLbl && kb !== noDateLbl) return 1;
        if (kb === noDateLbl && ka !== noDateLbl) return -1;
        if (ka === todayLbl && kb !== todayLbl) return -1;
        if (kb === todayLbl && ka !== todayLbl) return 1;
        if (ka === tomLbl && kb !== tomLbl) return -1;
        if (kb === tomLbl && ka !== tomLbl) return 1;
        const da = a[1].items[0]?.due_at ? Date.parse(a[1].items[0].due_at) : Number.MAX_SAFE_INTEGER;
        const db = b[1].items[0]?.due_at ? Date.parse(b[1].items[0].due_at) : Number.MAX_SAFE_INTEGER;
        return da - db;
      });
      orderedGroups =
        store.appPrefs.defaults.overdue_position === "bottom"
          ? [...others, ...overdueEntry]
          : [...overdueEntry, ...others];
    } else if (groupBy === "list") {
      const listOrder = new Map<string, number>();
      (store.sidebar?.lists ?? []).forEach((l, idx) => listOrder.set(l.uid, idx));
      orderedGroups.sort((a, b) => {
        const ia = listOrder.get(a[0]) ?? Number.MAX_SAFE_INTEGER;
        const ib = listOrder.get(b[0]) ?? Number.MAX_SAFE_INTEGER;
        if (ia !== ib) return ia - ib;
        return a[1].title.localeCompare(b[1].title, loc);
      });
    } else if (groupBy === "priority") {
      orderedGroups.sort((a, b) => prioRank(b[0]) - prioRank(a[0]));
    } else if (groupBy === "section") {
      orderedGroups.sort((a, b) => {
        if (a[0] === "none" && b[0] !== "none") return 1;
        if (b[0] === "none" && a[0] !== "none") return -1;
        return a[1].title.localeCompare(b[1].title, loc);
      });
    } else if (groupBy === "tag") {
      const noTagLbl = t("noTag");
      const tagOrder = new Map<string, { idx: number; pinned: boolean }>();
      (store.sidebar?.tags ?? []).forEach((tg, idx) => {
        tagOrder.set(`#${tg.label}`, { idx, pinned: Boolean(tg.pinned) });
      });
      orderedGroups.sort((a, b) => {
        if (a[0] === noTagLbl && b[0] !== noTagLbl) return 1;
        if (b[0] === noTagLbl && a[0] !== noTagLbl) return -1;
        const ma = tagOrder.get(a[0]);
        const mb = tagOrder.get(b[0]);
        if (ma && mb) {
          if (ma.pinned !== mb.pinned) return ma.pinned ? -1 : 1;
          return ma.idx - mb.idx;
        }
        return a[1].title.localeCompare(b[1].title, loc);
      });
    }

    for (const [gKey, grp] of orderedGroups) {
      let groupMeta: GroupAddMeta | undefined;
      if (groupBy === "list") {
        groupMeta = { rawKey: gKey, label: grp.title, listUid: gKey };
      } else if (groupBy === "priority") {
        groupMeta = { rawKey: gKey, label: grp.title, priority: gKey };
      } else if (groupBy === "tag") {
        const cleanTag = grp.title.startsWith("#") ? grp.title.slice(1) : undefined;
        groupMeta = { rawKey: gKey, label: grp.title, tag: cleanTag };
      } else if (groupBy === "section") {
        const firstListUid = grp.items[0]?.list_uid;
        groupMeta = {
          rawKey: gKey,
          label: grp.title,
          sectionUid: gKey === "none" ? undefined : gKey,
          listUid: firstListUid,
        };
      } else if (groupBy === "date") {
        const now = new Date();
        const startToday = new Date(now.getFullYear(), now.getMonth(), now.getDate());
        const startTom = new Date(startToday);
        startTom.setDate(startTom.getDate() + 1);
        const noDateLbl = t("noDate");
        if (grp.title === noDateLbl) {
          groupMeta = { rawKey: gKey, label: grp.title };
        } else if (grp.title === t("today")) {
          groupMeta = { rawKey: gKey, label: grp.title, dueAt: startToday.toISOString(), allDay: true };
        } else if (grp.title === t("tomorrow")) {
          groupMeta = { rawKey: gKey, label: grp.title, dueAt: startTom.toISOString(), allDay: true };
        } else if (grp.items[0]?.due_at) {
          groupMeta = {
            rawKey: gKey,
            label: grp.title,
            dueAt: grp.items[0].due_at,
            allDay: grp.items[0].all_day,
          };
        } else {
          groupMeta = { rawKey: gKey, label: grp.title };
        }
      }
      rows.push({
        kind: "group",
        key: `grp:${gKey}`,
        title: grp.title,
        count: grp.items.length,
        color: grp.color,
        itemUids: grp.items.map((x) => x.uid),
        groupMeta,
        offsetTop: y,
        height: GROUP_HEIGHT,
      });
      y += GROUP_HEIGHT;
      if (!collapsedGroups[gKey]) {
        const visited = new Set<string>();
        for (const item of grp.items) {
          pushItemWithTree(item, 0, visited);
        }
      }
    }
    return { rows, totalHeight: y };
  });

  // Binary search over variable-height flat rows so virtualization works with collapsible groups
  let visibleRows = $derived.by(() => {
    const all = flatRows.rows;
    if (all.length === 0) return [];
    const minY = Math.max(0, scrollTop - OVERSCAN * ROW_HEIGHT);
    const maxY = scrollTop + viewportHeight + OVERSCAN * ROW_HEIGHT;

    let lo = 0;
    let hi = all.length - 1;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (all[mid].offsetTop + all[mid].height < minY) lo = mid + 1;
      else hi = mid;
    }
    const out: FlatRow[] = [];
    for (let i = lo; i < all.length; i++) {
      const r = all[i];
      if (r.offsetTop > maxY) break;
      out.push(r);
    }
    return out;
  });

  function toggleGroup(groupKey: string) {
    const clean = groupKey.replace(/^grp:/, "");
    collapsedGroups = { ...collapsedGroups, [clean]: !collapsedGroups[clean] };
  }

  let hasHabitsSection = $derived(
    store.currentView.kind === "today" && store.habits.some((h) => h.status === "active"),
  );
  let allGroupKeys = $derived.by(() => {
    if (jediEnabled && store.currentView.kind === "projects") {
      return store.viewPrefs.group_by !== "none"
        ? jediProjectGroups.map((g) => `jproj:${g.key}`)
        : [];
    }
    if (jediEnabled && store.currentView.kind === "later") {
      return store.viewPrefs.group_by !== "none"
        ? jediLaterGroups.map((g) => `jlater:${g.key}`)
        : [];
    }
    return flatRows.rows
      .filter((r): r is Extract<FlatRow, { kind: "group" }> => r.kind === "group")
      .map((r) => r.key.replace(/^grp:/, ""));
  });
  let jediEnabled = $derived((store.appPrefs.jedi_mode ?? "off") !== "off");
  let jediTodayActive = $derived(jediEnabled && store.currentView.kind === "today");
  let jediMustExpanded = $state(true);
  let jediCanWeekExpanded = $state(true);
  let jediTailsExpanded = $state(false);
  let jediDoneExpanded = $state(false);

  let allGroupsCollapsed = $derived(
    jediTodayActive
      ? !jediMustExpanded && !jediCanWeekExpanded && !jediTailsExpanded && !jediDoneExpanded
      : (allGroupKeys.length > 0 || hasHabitsSection) &&
          allGroupKeys.every((k) => Boolean(collapsedGroups[k])) &&
          (!hasHabitsSection || habitsCollapsed),
  );
  let hasExpandedGroups = $derived(
    jediTodayActive
      ? jediMustExpanded || jediCanWeekExpanded || jediTailsExpanded || jediDoneExpanded
      : (allGroupKeys.length > 0 && !allGroupKeys.every((k) => Boolean(collapsedGroups[k]))) ||
          (hasHabitsSection && !habitsCollapsed),
  );

  function toggleAllGroups() {
    if (jediTodayActive) {
      const expand = allGroupsCollapsed;
      jediMustExpanded = expand;
      jediCanWeekExpanded = expand;
      jediTailsExpanded = expand;
      jediDoneExpanded = expand;
      return;
    }
    const target = !allGroupsCollapsed;
    const next: Record<string, boolean> = {};
    for (const k of allGroupKeys) {
      next[k] = target;
    }
    collapsedGroups = next;
    if (hasHabitsSection) {
      habitsCollapsed = target;
    }
  }

  function startAddInGroup(meta: GroupAddMeta, e: MouseEvent) {
    e.stopPropagation();
    if (collapsedGroups[meta.rawKey]) {
      collapsedGroups = { ...collapsedGroups, [meta.rawKey]: false };
    }
    qaListUid = meta.listUid ?? null;
    qaSectionUid = meta.sectionUid ?? null;
    qaDueAt = meta.dueAt ?? null;
    qaAllDay = meta.allDay ?? true;
    qaPriority = meta.priority ?? "none";
    qaTags = meta.tag ? [meta.tag] : [];
    qaGroupChipLabel = meta.label;
    if (store.viewPrefs.group_by === "date" && !meta.dueAt) {
      ignoreViewContext = true;
    } else {
      ignoreViewContext = false;
    }
    if (platform.caps.is_mobile) {
      store.openMobileQuickAdd();
    } else {
      qaFocused = true;
      const inp = document.getElementById("quick-add-input") as HTMLInputElement | null;
      inp?.focus();
      inp?.scrollIntoView?.({ block: "nearest" });
    }
  }

  let allSubtaskParentKeys = $derived(Object.keys(subtaskTreeMap).filter((k) => (subtaskTreeMap[k]?.length ?? 0) > 0));
  let allSubtasksCollapsed = $derived(
    allSubtaskParentKeys.length > 0 && allSubtaskParentKeys.every((k) => Boolean(collapsedParents[k])),
  );
  let hasExpandedSubtasks = $derived(allSubtaskParentKeys.length > 0 && !allSubtasksCollapsed);

  function toggleAllSubtasks() {
    const target = !allSubtasksCollapsed;
    const next: Record<string, boolean> = {};
    for (const k of allSubtaskParentKeys) {
      next[k] = target;
    }
    collapsedParents = next;
  }

  function formatCreatedShort(iso: string | null): string {
    if (!iso) return "";
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return "";
    return d.toLocaleDateString(localeCode(), { day: "2-digit", month: "2-digit", year: "2-digit" });
  }

  function openAiForCurrentView() {
    if (store.aiPanelOpen) {
      store.aiPanelOpen = false;
      return;
    }
    const v = store.currentView;
    const title = store.viewTitle();
    const en = isEn();
    if (v.kind === "inbox") {
      store.openAiPanel(
        "inbox",
        null,
        en ? `Inbox (${title})` : `Входящие (${title})`,
        en
          ? "Triage Inbox: suggest lists, priorities, tags, and realistic dates."
          : "Разбери Входящие: предложи списки, приоритеты, теги и реалистичные сроки.",
      );
    } else if (v.kind === "today") {
      store.openAiPanel("today", null, title);
    } else if (v.kind === "tomorrow") {
      store.openAiPanel("tomorrow", null, title);
    } else if (v.kind === "next7_days") {
      store.openAiPanel("next7_days", null, title);
    } else if (
      v.kind === "filter" &&
      store.customFilters.find((f) => f.id === v.id)?.date_scope === "overdue"
    ) {
      store.openAiPanel("overdue", null, title);
    } else if (v.kind === "projects") {
      store.openAiPanel("projects", null, title);
    } else if (v.kind === "later") {
      store.openAiPanel("later", null, title);
    } else if (v.kind === "notes") {
      store.openAiPanel("notes", null, title);
    } else if (v.kind === "list") {
      store.openAiPanel("list", v.uid, title);
    } else if (v.kind === "tag") {
      store.openAiPanel("tag", v.uid, `#${title}`);
    } else {
      store.openAiPanel("all", null, title);
    }
  }

  function handleQuickInput() {
    clearTimeout(previewTimer);
    const seq = ++previewSeq;
    const raw = quickInput;
    if (!raw.trim()) {
      nlpPreview = null;
      return;
    }
    previewTimer = setTimeout(async () => {
      try {
        const parsed = await api.previewQuickAdd(raw);
        if (seq === previewSeq) {
          nlpPreview = parsed;
        }
      } catch {
        if (seq === previewSeq) {
          nlpPreview = null;
        }
      }
    }, 80);
  }

  function applyQaDayOffset(days: number, hour?: number) {
    const d = new Date();
    d.setDate(d.getDate() + days);
    if (hour !== undefined) {
      d.setHours(hour, 0, 0, 0);
      qaAllDay = false;
    } else {
      d.setHours(0, 0, 0, 0);
      qaAllDay = true;
    }
    qaDueAt = d.toISOString();
    qaPicker = null;
  }

  function toggleQaTag(label: string) {
    const exists = qaTags.some((t) => t.toLowerCase() === label.toLowerCase());
    qaTags = exists ? qaTags.filter((t) => t.toLowerCase() !== label.toLowerCase()) : [...qaTags, label];
  }

  async function createOrSelectQaTag(explicitLabel?: string) {
    const raw = (explicitLabel ?? normalizedQaTagQuery).replace(/^#+/, "").trim();
    if (!raw) return;
    const match = (store.sidebar?.tags ?? []).find((tg) => tg.label.toLowerCase() === raw.toLowerCase());
    if (match) {
      if (!qaTags.some((t) => t.toLowerCase() === match.label.toLowerCase())) {
        qaTags = [...qaTags, match.label];
      }
      qaTagQuery = "";
      return;
    }
    try {
      const created = await api.createTag(raw);
      await store.refreshSidebar();
      if (!qaTags.some((t) => t.toLowerCase() === created.label.toLowerCase())) {
        qaTags = [...qaTags, created.label];
      }
      qaTagQuery = "";
    } catch (err) {
      store.showToast(isEn() ? `Failed to create tag: ${err}` : `Не удалось создать метку: ${err}`);
    }
  }

  async function createOrSelectQaFolder(explicitName?: string) {
    if (!activeListObj) return;
    const name = (explicitName ?? normalizedQaListQuery).trim();
    if (!name) return;
    const existing = (store.noteFolders ?? []).find(
      (f) => f.list_uid === activeListObj.uid && !f.deleted_at && f.name.toLowerCase() === name.toLowerCase(),
    );
    if (existing) {
      qaListUid = activeListObj.uid;
      qaFolderUid = existing.uid;
      qaListQuery = "";
      qaPicker = null;
      return;
    }
    try {
      const created = await api.createNoteFolder(activeListObj.uid, null, name);
      await store.refreshNoteFolders(activeListObj.uid);
      qaListUid = activeListObj.uid;
      qaFolderUid = created.uid;
      qaListQuery = "";
      qaPicker = null;
      store.showToast(isEn() ? `Folder "${created.name}" created` : `Папка «${created.name}» создана`);
    } catch (err) {
      store.showToast(isEn() ? `Failed to create folder: ${err}` : `Не удалось создать папку: ${err}`);
    }
  }

  async function createOrSelectQaList(explicitName?: string) {
    const name = (explicitName ?? normalizedQaListQuery).trim();
    if (!name) return;
    if (isNoteListView && activeListObj) {
      const folderMatch = (store.noteFolders ?? []).find(
        (f) => f.list_uid === activeListObj.uid && !f.deleted_at && f.name.toLowerCase() === name.toLowerCase(),
      );
      if (folderMatch) {
        qaListUid = activeListObj.uid;
        qaFolderUid = folderMatch.uid;
        qaListQuery = "";
        qaPicker = null;
        return;
      }
      const listMatch = (store.sidebar?.lists ?? []).find((lst) => lst.name.toLowerCase() === name.toLowerCase());
      if (listMatch) {
        qaListUid = listMatch.uid;
        qaFolderUid = null;
        qaListQuery = "";
        qaPicker = null;
        return;
      }
      await createOrSelectQaFolder(name);
      return;
    }
    const match = (store.sidebar?.lists ?? []).find((lst) => lst.name.toLowerCase() === name.toLowerCase());
    if (match) {
      qaListUid = match.uid;
      qaFolderUid = null;
      qaListQuery = "";
      qaPicker = null;
      return;
    }
    try {
      const created = await api.createList(name, null, "task");
      await store.refreshSidebar();
      qaListUid = created.uid;
      qaFolderUid = null;
      qaListQuery = "";
      qaPicker = null;
    } catch (err) {
      store.showToast(isEn() ? `Failed to create list: ${err}` : `Не удалось создать список: ${err}`);
    }
  }

  function repeatLabel(rrule: string | null): string {
    return formatRruleHuman(rrule) || t("repeat");
  }

  // BL-156: Track created UID so retrying after post-create refresh failure never duplicates tasks
  let quickAddError = $state<string | null>(null);
  let pendingQaCreated = $state<{ sig: string; uid: string } | null>(null);

  // BL-153: Measure header-left width so mobile title never crushes to a 1-letter stub like "C"
  let headerLeftEl: HTMLDivElement | undefined = $state();
  let titleMeasureEl: HTMLElement | undefined = $state();
  let hideMobileTitle = $state(false);
  let bulkBarHeight = $state(164);

  $effect(() => {
    const _title = store.viewTitle();
    const _back = store.canNavBack;
    const _fwd = store.canNavForward;
    const _sync = store.syncConfigured;
    const _groups = allGroupKeys.length;
    const _subs = allSubtaskParentKeys.length;
    void _title;
    void _back;
    void _fwd;
    void _sync;
    void _groups;
    void _subs;
    const hl = headerLeftEl;
    if (!hl || typeof window === "undefined") {
      hideMobileTitle = false;
      return;
    }
    const recompute = () => {
      const isMob = document.documentElement.classList.contains("is-mobile-ui");
      if (!isMob && (paneWidth === 0 || paneWidth >= 340)) {
        hideMobileTitle = false;
        return;
      }
      const avail = hl.clientWidth;
      let reserved = 0;
      for (const ch of Array.from(hl.children) as HTMLElement[]) {
        if (ch === titleMeasureEl) continue;
        reserved += ch.getBoundingClientRect().width + 4;
      }
      const remaining = avail - reserved;
      hideMobileTitle = isMob ? remaining < 58 : remaining < 36;
    };
    const ro = typeof ResizeObserver !== "undefined" ? new ResizeObserver(recompute) : null;
    ro?.observe(hl);
    if (hl.parentElement) ro?.observe(hl.parentElement);
    const raf = requestAnimationFrame(recompute);
    return () => {
      cancelAnimationFrame(raf);
      ro?.disconnect();
    };
  });

  async function submitQuickAdd(e: Event) {
    e.preventDefault();
    clearTimeout(previewTimer);
    previewSeq += 1;
    const txt = quickInput.trim();
    if (!txt) return;
    quickAddError = null;
    const parentUid = store.quickAddParent?.uid ?? null;
    const sig = JSON.stringify({
      txt,
      qaListUid,
      qaSectionUid,
      qaDueAt,
      qaAllDay,
      qaPriority,
      qaTags,
      qaRepeatRrule,
      qaReminders,
      ignoreViewContext,
      parentUid,
    });
    const opts = {
      listUid: qaListUid ?? undefined,
      sectionUid: qaSectionUid ?? undefined,
      dueAt: qaDueAt ?? undefined,
      allDay: qaDueAt ? qaAllDay : undefined,
      priority: qaPriority !== "none" ? qaPriority : undefined,
      tags: qaTags.length > 0 ? [...qaTags] : undefined,
      repeatRrule: qaRepeatRrule ?? undefined,
      reminders: qaReminders.length > 0 ? [...qaReminders] : undefined,
      ignoreViewContext: ignoreViewContext || undefined,
      parentUid: parentUid ?? undefined,
      existingCreatedUid: pendingQaCreated?.sig === sig ? pendingQaCreated.uid : undefined,
    };
    try {
      const targetFolderUid = qaFolderUid;
      const created = await store.quickAdd(txt, opts);
      if (targetFolderUid && created?.uid) {
        await api.setItemFolder(created.uid, targetFolderUid);
        await store.refreshAfterMutation(created.uid);
      }
      pendingQaCreated = null;
      quickAddError = null;
      quickInput = "";
      nlpPreview = null;
      qaDueAt = null;
      qaAllDay = true;
      qaPriority = "none";
      qaTags = [];
      qaListUid = null;
      qaFolderUid = null;
      qaSectionUid = null;
      qaGroupChipLabel = null;
      qaRepeatRrule = null;
      qaReminders = [];
      qaPicker = null;
      ignoreViewContext = false;
      store.clearSubtaskQuickAdd();
      store.closeMobileQuickAdd();
    } catch (err) {
      const eObj = err as Error & { createdUid?: string };
      if (eObj?.createdUid) {
        pendingQaCreated = { sig, uid: eObj.createdUid };
      }
      const msg = err instanceof Error ? err.message : String(err);
      quickAddError = msg;
      store.showToast(isEn() ? `Failed to save task: ${msg}` : `Не удалось сохранить задачу: ${msg}`);
    }
  }

  function groupCheckState(uids: string[]): "all" | "partial" | "none" {
    if (uids.length === 0) return "none";
    let cnt = 0;
    for (const uid of uids) {
      if (selectedUids[uid]) cnt++;
    }
    if (cnt === 0) return "none";
    if (cnt === uids.length) return "all";
    return "partial";
  }

  function toggleGroupSelection(uids: string[], e: MouseEvent) {
    e.stopPropagation();
    const state = groupCheckState(uids);
    const next = { ...selectedUids };
    if (state === "all") {
      for (const uid of uids) delete next[uid];
    } else {
      for (const uid of uids) next[uid] = true;
    }
    selectedUids = next;
  }

  function handleRowClick(e: MouseEvent, item: ItemSummaryDto) {
    if (suppressNextRowClickUid === item.uid) {
      suppressNextRowClickUid = null;
      return;
    }
    if (e.shiftKey) {
      e.preventDefault();
      window.getSelection()?.removeAllRanges();
      const orderedUids = allVisibleUids();
      const anchorUid = lastClickedUid ?? store.selectedUid;
      const idxA = anchorUid ? orderedUids.indexOf(anchorUid) : -1;
      const idxB = orderedUids.indexOf(item.uid);
      if (idxA !== -1 && idxB !== -1) {
        const lo = Math.min(idxA, idxB);
        const hi = Math.max(idxA, idxB);
        const next = { ...selectedUids };
        for (let i = lo; i <= hi; i++) {
          next[orderedUids[i]] = true;
        }
        selectedUids = next;
      } else {
        selectedUids = { ...selectedUids, [item.uid]: true };
      }
      lastClickedUid = item.uid;
      return;
    }
    if (e.ctrlKey || e.metaKey) {
      e.preventDefault();
      const next = { ...selectedUids };
      if (Object.keys(next).length === 0 && store.selectedUid && store.selectedUid !== item.uid) {
        next[store.selectedUid] = true;
      }
      if (next[item.uid]) delete next[item.uid];
      else next[item.uid] = true;
      selectedUids = next;
      lastClickedUid = item.uid;
      return;
    }
    selectedUids = {};
    bulkSubMode = "none";
    lastClickedUid = item.uid;
    if (store.aiSideBySideList) store.aiSideBySideList = false;
    store.selectItem(item.uid);
    if (compactDrawerMode && onOpenCompactDetail) {
      onOpenCompactDetail();
    }
  }

  function openJediRow(uid: string) {
    if (store.aiSideBySideList) store.aiSideBySideList = false;
    store.selectItem(uid);
    if (compactDrawerMode && onOpenCompactDetail) {
      onOpenCompactDetail();
    }
  }

  async function runBulk(
    action: "set_due" | "move_list" | "set_priority" | "add_tag" | "remove_tag" | "complete" | "reopen" | "cancel" | "trash",
    extra?: { due_at?: string | null; all_day?: boolean | null; list_uid?: string | null; priority?: string | null; tag?: string | null },
  ) {
    const uids = [...selectedList];
    if (uids.length === 0) return;
    await api.bulkUpdateItems({ uids, action, ...extra });
    bulkSubMode = "none";
    if (action === "complete" || action === "cancel" || action === "trash") {
      selectedUids = {};
    }
    await store.refreshAfterMutation();
  }

  let suppressViewDateChip = $derived(
    (store.currentView.kind === "today" ||
      store.currentView.kind === "tomorrow" ||
      store.currentView.kind === "next7_days") &&
      Boolean(qaDueAt || nlpPreview?.due_at),
  );

  function formatQaDateChip(iso: string | null, allDay: boolean): string {
    return formatDateTimeByPrefs(iso, allDay, store.appPrefs.date_time, false);
  }

  function formatDueBadge(iso: string | null, allDay: boolean, status?: string): { text: string; overdue: boolean } {
    return formatDueBadgeText(iso, allDay, store.appPrefs.date_time, status);
  }

  function prioColor(prio: string): string {
    if (prio === "high") return "var(--danger)";
    if (prio === "medium") return "var(--warn)";
    if (prio === "low") return "var(--info)";
    return "var(--ink-muted)";
  }

  let activeHabits = $derived(store.habits.filter((h) => h.status === "active"));

  // Jedi Edition Iteration 1 — calm Monkey View & Projects helpers
  let jediProjectsActive = $derived(jediEnabled && store.currentView.kind === "projects");
  let jediLaterActive = $derived(jediEnabled && store.currentView.kind === "later");
  let jediMustLimit = $derived(Math.max(1, store.appPrefs.jedi_must_today_limit ?? 3));
  let jediMedian = $derived(store.jediMetrics?.median_30d ?? jediMustLimit);
  let jediVacationMode = $derived(Boolean(store.appPrefs.jedi_vacation_mode));
  let jediNoListDay = $derived(Boolean(store.jediTodayReflection?.no_list_day));

  let jediPausedProjectsExpanded = $state(false);
  let jediPick3Open = $state(false);
  let jediPick3Selected = $state<Record<string, boolean>>({});
  let jediNoListDraft = $state("");
  let jediGuideDismissedDay = $state<string | null>(
    typeof localStorage !== "undefined" ? localStorage.getItem("ticklite_jedi_guide_dismissed_day") : null,
  );
  let jediRadishItem = $state<ItemSummaryDto | null>(null);
  $effect(() => {
    const req = store.jediRadishRequest;
    if (req) {
      store.jediRadishRequest = null;
      openJediRadish(req);
    }
  });
  let jediRadishDraft = $state("");
  let jediRadishGoal = $state("");
  let jediRadishBracketMode = $state(false);
  let jediTriageOpen = $state(false);
  let jediTriageIdx = $state(0);
  let jediDragUid = $state<string | null>(null);
  let jediDragSourceBucket = $state<"must_today" | "can_week" | "tails" | null>(null);
  let jediDropTargetBucket = $state<"must_today" | "can_week" | null>(null);

  function startJediDrag(e: DragEvent, uid: string, source: "must_today" | "can_week" | "tails") {
    if (platform.caps.is_mobile) return;
    jediDragUid = uid;
    jediDragSourceBucket = source;
    try {
      e.dataTransfer?.setData("text/plain", uid);
      if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
    } catch (err) {
      console.debug("[jedi-dnd] dataTransfer set failed:", err);
    }
  }

  function endJediDrag() {
    jediDragUid = null;
    jediDragSourceBucket = null;
    jediDropTargetBucket = null;
  }

  function allowJediDrop(e: DragEvent, target: "must_today" | "can_week") {
    if (!jediDragUid || jediDragSourceBucket === target) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
    jediDropTargetBucket = target;
  }

  async function handleJediDrop(e: DragEvent, target: "must_today" | "can_week") {
    e.preventDefault();
    const uid = jediDragUid || e.dataTransfer?.getData("text/plain") || "";
    const source = jediDragSourceBucket;
    endJediDrag();
    if (!uid || source === target) return;
    if (target === "must_today") jediMustExpanded = true;
    else jediCanWeekExpanded = true;
    const ok = await jediMoveBox(uid, target);
    if (ok) {
      store.showToast(
        target === "must_today"
          ? (isEn() ? "Moved to Focus Today" : "Перенесено в «Главные на сегодня»")
          : (isEn() ? "Moved to This Week" : "Перенесено в «На этой неделе»"),
      );
    }
  }

  let jediAiReady = $derived(
    isAiConfigured(store.appPrefs, platform.caps.is_desktop, store.syncConfigured),
  );

  function dismissJediGuideToday() {
    jediGuideDismissedDay = store.todayKey;
    try {
      localStorage.setItem("ticklite_jedi_guide_dismissed_day", store.todayKey);
    } catch {
      // ignore storage quota errors
    }
  }

  function openPick3Overlay() {
    const next: Record<string, boolean> = {};
    for (const it of jediPick3Pool.slice(0, jediMustLimit)) {
      next[it.uid] = true;
    }
    jediPick3Selected = next;
    jediPick3Open = true;
  }

  async function applyPick3Selection() {
    const toMove = jediPick3Pool.filter((it) => !jediPick3Selected[it.uid]);
    jediPick3Open = false;
    for (const it of toMove) {
      await api.moveItemJediBox(it.uid, "can_week");
    }
    await store.refreshAfterMutation(store.selectedUid, false, true);
    store.showToast(
      isEn()
        ? `Moved ${toMove.length} task(s) to This Week`
        : `Перенесено на эту неделю: ${toMove.length}`,
    );
  }

  async function submitNoListThought(e: Event) {
    e.preventDefault();
    const txt = jediNoListDraft.trim();
    if (!txt) return;
    jediNoListDraft = "";
    try {
      await api.quickAdd(txt, { ignoreViewContext: true });
      await store.refreshJediState();
      store.showToast(isEn() ? "Saved to Inbox" : "Записано во Входящие");
    } catch (err) {
      store.showToast(String(err));
    }
  }

  async function openJoyMapFromRest() {
    try {
      const uid = await openOrCreateJoyMapNote(isEn());
      if (uid) {
        await store.refreshAfterMutation(uid);
        store.activeTab = "tasks";
        await store.selectItem(uid);
        if (compactDrawerMode && onOpenCompactDetail) {
          onOpenCompactDetail();
        }
      }
    } catch (err) {
      store.showToast(String(err));
    }
  }

  function groupJediItems(items: ItemSummaryDto[]): Array<{ key: string; title: string; color: string | null; items: ItemSummaryDto[] }> {
    const groupBy = store.viewPrefs.group_by;
    if (groupBy === "none") {
      return [{ key: "__all__", title: "", color: null, items }];
    }
    const groups = new Map<string, { title: string; color: string | null; items: ItemSummaryDto[] }>();
    for (const item of items) {
      let gKey = "other";
      let gTitle = t("otherGroup");
      let gColor: string | null = null;
      if (groupBy === "list") {
        gKey = item.list_uid;
        gTitle = item.list_name ?? t("list");
        gColor = store.sidebar?.lists.find((l) => l.uid === item.list_uid)?.color ?? null;
      } else if (groupBy === "date") {
        gTitle = dateBucket(item.due_at, item.all_day, item.status);
        gKey = gTitle;
      } else if (groupBy === "priority") {
        gKey = item.priority;
        gTitle = prioGroupLabel(item.priority);
        gColor = item.priority === "high" ? "var(--danger)" : item.priority === "medium" ? "var(--warn)" : item.priority === "low" ? "var(--info)" : null;
      } else if (groupBy === "tag") {
        gTitle = item.tags[0] ? `#${item.tags[0]}` : t("noTag");
        gKey = gTitle;
      } else if (groupBy === "section") {
        gTitle = item.section_name ?? t("noSection");
        gKey = item.section_uid ?? "none";
      }
      const grp = groups.get(gKey) ?? { title: gTitle, color: gColor, items: [] };
      grp.items.push(item);
      groups.set(gKey, grp);
    }
    const ordered = Array.from(groups.entries());
    const loc = localeCode();
    if (groupBy === "date") {
      const ovKey = t("overdueBucket");
      const noDateLbl = t("noDate");
      const todayLbl = t("today");
      const tomLbl = t("tomorrow");
      const isOverdueKey = (k: string) => k === ovKey || k === "Просрочено" || k === "Overdue";
      ordered.sort((a, b) => {
        const ka = a[0];
        const kb = b[0];
        const oa = isOverdueKey(ka);
        const ob = isOverdueKey(kb);
        if (oa !== ob) return oa ? -1 : 1;
        if (ka === noDateLbl && kb !== noDateLbl) return 1;
        if (kb === noDateLbl && ka !== noDateLbl) return -1;
        if (ka === todayLbl && kb !== todayLbl) return -1;
        if (kb === todayLbl && ka !== todayLbl) return 1;
        if (ka === tomLbl && kb !== tomLbl) return -1;
        if (kb === tomLbl && ka !== tomLbl) return 1;
        const da = a[1].items[0]?.due_at ? Date.parse(a[1].items[0].due_at) : Number.MAX_SAFE_INTEGER;
        const db = b[1].items[0]?.due_at ? Date.parse(b[1].items[0].due_at) : Number.MAX_SAFE_INTEGER;
        return da - db;
      });
    } else if (groupBy === "priority") {
      ordered.sort((a, b) => prioRank(b[0]) - prioRank(a[0]));
    } else if (groupBy === "list") {
      const listOrder = new Map<string, number>();
      (store.sidebar?.lists ?? []).forEach((l, idx) => listOrder.set(l.uid, idx));
      ordered.sort((a, b) => {
        const ia = listOrder.get(a[0]) ?? Number.MAX_SAFE_INTEGER;
        const ib = listOrder.get(b[0]) ?? Number.MAX_SAFE_INTEGER;
        if (ia !== ib) return ia - ib;
        return a[1].title.localeCompare(b[1].title, loc);
      });
    } else if (groupBy === "tag") {
      const noTagLbl = t("noTag");
      ordered.sort((a, b) => {
        if (a[0] === noTagLbl && b[0] !== noTagLbl) return 1;
        if (b[0] === noTagLbl && a[0] !== noTagLbl) return -1;
        return a[1].title.localeCompare(b[1].title, loc);
      });
    } else {
      ordered.sort((a, b) => a[1].title.localeCompare(b[1].title, loc));
    }
    return ordered.map(([key, g]) => ({ key, title: g.title, color: g.color, items: g.items }));
  }

  let jediProjectsSplit = $derived.by(() => {
    const nowMs = Date.now();
    const active: ItemSummaryDto[] = [];
    const paused: ItemSummaryDto[] = [];
    for (const it of sortedItems) {
      if (it.defer_until && it.defer_until > nowMs) paused.push(it);
      else active.push(it);
    }
    return { active, paused };
  });
  let jediProjectGroups = $derived(groupJediItems(jediProjectsSplit.active));
  let jediLaterGroups = $derived(groupJediItems(jediLaterItems));

  let jediProactiveGuide = $derived.by<{
    id: string;
    text: string;
    ctaLabel: string;
    onCta: () => void;
    aiPrompt?: string;
  } | null>(() => {
    if (!jediTodayActive || jediNoListDay) return null;
    if (jediGuideDismissedDay === store.todayKey) return null;
    const en = isEn();
    const hr = new Date().getHours();
    const ref = store.jediTodayReflection;
    if (hr < 14 && (ref?.morning_freshness === null || ref?.morning_freshness === undefined)) {
      return {
        id: "morning",
        text: en
          ? "Start your day calmly in 2 minutes: check energy and pick 1–3 priorities."
          : "Спокойный старт дня за 2 минуты: отметьте силы и выберите 1–3 главных дела.",
        ctaLabel: en ? "Morning start" : "Утренний старт",
        onCta: () => store.openJediRitual("morning"),
      };
    }
    if (jediBuckets.mustToday.length > jediMustLimit) {
      return {
        id: "overload",
        text: en
          ? `Focus Today has ${jediBuckets.mustToday.length} tasks (recommended up to ${jediMustLimit}).`
          : `В «Главных на сегодня» ${jediBuckets.mustToday.length} ${pluralTasksRu(jediBuckets.mustToday.length)} (комфортно до ${jediMustLimit}).`,
        ctaLabel: t("jediPickTop3"),
        onCta: () => openPick3Overlay(),
        aiPrompt: en
          ? `Trim Focus Today from ${jediBuckets.mustToday.length} to ${jediMustLimit} main priorities and move the rest to This Week.`
          : `Разгрузи «Главные на сегодня» (${jediBuckets.mustToday.length} → ${jediMustLimit}): оставь самые важные, остальные перенеси в «На этой неделе».`,
      };
    }
    const hasGreenToday =
      jediBuckets.mustToday.some((it) => it.is_green) ||
      (store.jediMetrics?.green_completed_today_count ?? 0) > 0;
    if (!hasGreenToday && jediBuckets.mustToday.length > 0) {
      return {
        id: "green",
        text: en
          ? "No goal-moving task (🟢) chosen for this morning yet."
          : "На утро пока не выбрана задача «🟢 К цели».",
        ctaLabel: en ? "Choose in Rhythm" : "Выбрать в Ритме",
        onCta: () => store.openJediRitual("morning"),
        aiPrompt: en
          ? "Read my goals/wishlist note if available and recommend 1 🟢 goal-moving task for today."
          : "Посмотри список задач и заметку с целями (если есть) и предложи 1 задачу «🟢 К цели» на утро.",
      };
    }
    let lastWeeklyMs = 0;
    try {
      lastWeeklyMs = Number(localStorage.getItem("ticklite_jedi_last_weekly_ms") ?? 0) || 0;
    } catch {
      lastWeeklyMs = 0;
    }
    const weeklyDayPref = store.appPrefs.jedi_ritual_weekly_day ?? 0;
    const isWeeklyDay = new Date().getDay() === weeklyDayPref;
    const weeklyOverdue = lastWeeklyMs > 0 && Date.now() - lastWeeklyMs >= 7 * 86_400_000;
    const weeklyDoneToday = lastWeeklyMs > 0 && localIsoDate(new Date(lastWeeklyMs)) === store.todayKey;
    if (!weeklyDoneToday && (isWeeklyDay || weeklyOverdue)) {
      const inboxCnt = store.jediMetrics?.inbox_days.count ?? 0;
      const projCnt = store.jediMetrics?.active_projects_count ?? 0;
      return {
        id: "weekly",
        text: en
          ? `Time for a 15-min weekly review (Inbox: ${inboxCnt}, Active projects: ${projCnt}).`
          : `Пора на обзор недели (15 мин · Входящие: ${inboxCnt}, Проекты: ${projCnt}).`,
        ctaLabel: en ? "Open weekly review" : "Обзор недели",
        onCta: () => store.openJediRitual("weekly"),
      };
    }
    if (hr >= 19 && !(ref?.gratitude_yesterday ?? "").trim()) {
      return {
        id: "evening",
        text: en
          ? "Wrap up the day calmly: unload your mind and review what you finished."
          : "Закройте день спокойно: выгрузите мысли из головы и отметьте сделанное.",
        ctaLabel: en ? "Evening close" : "Вечернее закрытие",
        onCta: () => store.openJediRitual("evening"),
      };
    }
    return null;
  });

  let jediListsByUid = $derived.by(() => {
    const m = new Map<string, { role: string; isWork: boolean; hidden: boolean }>();
    for (const l of store.sidebar?.lists ?? []) {
      m.set(l.uid, {
        role: l.list_role ?? "standard",
        isWork: Boolean(l.is_work_scope),
        hidden: l.smart_list_visibility === "hide",
      });
    }
    return m;
  });

  let jediTitleByUid = $derived.by(() => {
    const m = new Map<string, string>();
    for (const it of mergedItems) m.set(it.uid, it.title);
    for (const arr of Object.values(subtaskTreeMap)) {
      for (const s of arr) m.set(s.uid, s.title);
    }
    return m;
  });

  let jediBuckets = $derived.by(() => {
    const mustToday: ItemSummaryDto[] = [];
    const canWeek: ItemSummaryDto[] = [];
    const tails: ItemSummaryDto[] = [];
    const now = new Date();
    const startOfTodayMs = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
    const todayEndMs = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 23, 59, 59, 999).getTime();
    const isDueBeforeToday = (it: ItemSummaryDto): boolean => {
      const d = parseSafeDate(it.due_at);
      if (!d) return false;
      return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime() < startOfTodayMs;
    };
    const isDueToday = (it: ItemSummaryDto): boolean => {
      const d = parseSafeDate(it.due_at);
      if (!d) return false;
      return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime() === startOfTodayMs;
    };
    const hideParents = store.appPrefs.jedi_hide_parents_in_monkey_view !== false;
    const pool: ItemSummaryDto[] = [...mergedItems];
    const seen = new Set(pool.map((x) => x.uid));
    for (const arr of Object.values(subtaskTreeMap)) {
      for (const s of arr) {
        if (!seen.has(s.uid)) {
          seen.add(s.uid);
          pool.push(s);
        }
      }
    }
    for (const it of pool) {
      if (it.kind === "note" || it.status !== "open") continue;
      const isInbox = it.list_uid === "inbox" || it.list_uid.startsWith("inbox");
      if (isInbox && !it.jedi_box && !it.due_at) continue;
      const lm = jediListsByUid.get(it.list_uid);
      if (lm?.hidden) continue;
      if (jediVacationMode && lm?.isWork) continue;
      if (it.defer_until && it.defer_until > todayEndMs) continue;
      if (hideParents && (it.is_project || (it.subtask_active ?? Math.max(0, it.subtask_total - it.subtask_done)) > 0)) continue;
      if (it.jedi_box === "later" && !(it.defer_until && it.defer_until <= todayEndMs)) continue;
      if (it.jedi_box === "must_today") {
        mustToday.push(it);
      } else if (it.jedi_box === "can_week") {
        canWeek.push(it);
      } else if (it.defer_until && it.defer_until <= todayEndMs) {
        canWeek.push(it);
      } else if (isDueBeforeToday(it)) {
        tails.push(it);
      } else if (isDueToday(it)) {
        mustToday.push(it);
      } else {
        canWeek.push(it);
      }
    }
    const cmpSortOrder = (a?: string | null, b?: string | null): number => {
      try {
        const ba = BigInt(a && a.trim() !== "" ? a : "0");
        const bb = BigInt(b && b.trim() !== "" ? b : "0");
        return ba < bb ? -1 : ba > bb ? 1 : 0;
      } catch {
        const na = Number(a ?? 0);
        const nb = Number(b ?? 0);
        return (Number.isFinite(na) ? na : 0) - (Number.isFinite(nb) ? nb : 0);
      }
    };
    const bucketSort = (a: ItemSummaryDto, b: ItemSummaryDto) => {
      const gDiff = Number(Boolean(b.is_green)) - Number(Boolean(a.is_green));
      if (gDiff !== 0) return gDiff;
      const pDiff = Number(Boolean(b.pinned)) - Number(Boolean(a.pinned));
      if (pDiff !== 0) return pDiff;
      const soDiff = cmpSortOrder(a.sort_order, b.sort_order);
      if (soDiff !== 0) return soDiff;
      return prioRank(b.priority) - prioRank(a.priority) || (a.uid < b.uid ? -1 : a.uid > b.uid ? 1 : 0);
    };
    mustToday.sort(bucketSort);
    canWeek.sort(bucketSort);
    tails.sort(bucketSort);
    const top3 = mustToday.slice(0, jediMustLimit);
    return { mustToday, canWeek, tails, top3 };
  });

  let jediPick3Pool = $derived(
    jediBuckets.mustToday.filter(
      (it) => !it.is_project && (it.subtask_active ?? Math.max(0, it.subtask_total - it.subtask_done)) === 0,
    ),
  );

  let jediRadishOverlaps = $derived(
    jediRadishItem && jediRadishDraft.trim().length >= 3
      ? checkRadishOverlap(jediRadishItem.title, jediRadishDraft)
      : [],
  );

  function jediNeedsRadish(item: ItemSummaryDto): boolean {
    return isBannerBlindMs(item.last_rephrased_at) || Boolean(detectTrapVerb(item.title));
  }

  function openJediRadish(item: ItemSummaryDto, e?: MouseEvent) {
    e?.stopPropagation();
    const parsed = parseBracketStep(item.title);
    jediRadishItem = item;
    jediRadishBracketMode = Boolean(parsed);
    jediRadishDraft = "";
    jediRadishGoal = parsed ? parsed.goal : item.title;
  }

  function openJediBracketAdvance(item: ItemSummaryDto, e?: MouseEvent) {
    e?.stopPropagation();
    const parsed = parseBracketStep(item.title);
    if (!parsed) return;
    jediRadishItem = item;
    jediRadishBracketMode = true;
    jediRadishDraft = "";
    jediRadishGoal = parsed.goal;
  }

  async function saveJediRadish() {
    const item = jediRadishItem;
    if (!item) return;
    const rawStep = jediRadishDraft.trim();
    if (!rawStep) return;
    const nextTitle =
      jediRadishBracketMode && jediRadishGoal.trim()
        ? `${rawStep} (${jediRadishGoal.trim()})`
        : rawStep;
    try {
      const det = await api.getItemDetail(item.uid);
      if (det) {
        await api.upsertItem({ ...det, title: nextTitle });
        await api.setItemJediFlags({ uid: item.uid, markRephrased: true });
        await store.refreshAfterMutation(item.uid);
      }
      jediRadishItem = null;
    } catch (err) {
      console.warn("[jedi] saveJediRadish failed:", err);
      store.showToast(String(err));
    }
  }

  async function askAiRadish(item: ItemSummaryDto) {
    const title = item.title;
    jediRadishItem = null;
    await store.selectItem(item.uid);
    const prompt = isEn()
      ? `Suggest 3 simple, concrete 10–15 minute physical first steps to start the task "${title}". Keep wording plain and actionable — no jargon.`
      : `Предложи 3 простых, конкретных физических первых шага на 10–15 минут, чтобы легко начать задачу «${title}». Без книжного жаргона.`;
    store.openAiPanel("task", item.uid, title, prompt, true);
  }

  async function toggleJediNoListDay() {
    try {
      const base = store.jediTodayReflection ?? {
        day_key: store.todayKey,
        gratitude_yesterday: "",
        morning_freshness: null,
        subjective_minute_sec: null,
        inbox_zero_reached: false,
        no_list_day: false,
        created_at: Date.now(),
        updated_at: Date.now(),
      };
      const saved = await api.saveJediReflection({
        ...base,
        no_list_day: !base.no_list_day,
        updated_at: Date.now(),
      });
      store.jediTodayReflection = saved;
      await store.refreshJediState();
      store.showToast(saved.no_list_day ? t("jediNoListDay") : t("today"));
    } catch (err) {
      console.warn("[jedi] toggleJediNoListDay failed:", err);
      store.showToast(String(err));
    }
  }

  async function toggleJediVacationMode() {
    try {
      const next = !jediVacationMode;
      await store.saveAppPrefs({ jedi_vacation_mode: next });
      await store.refreshJediState();
      await store.refreshAfterMutation(store.selectedUid, false, true);
      store.showToast(
        next
          ? (isEn() ? "🏖️ Vacation mode enabled" : "🏖️ Режим отпуска включён")
          : (isEn() ? "Vacation mode disabled" : "Режим отпуска выключен"),
      );
    } catch (err) {
      console.warn("[jedi] toggleJediVacationMode failed:", err);
      store.showToast(String(err));
    }
  }

  function projectHasWeeklyStep(item: ItemSummaryDto): boolean {
    const kids = subtaskTreeMap[item.uid] ?? [];
    for (const k of kids) {
      if (k.status !== "open") continue;
      if (k.jedi_box === "must_today" || k.jedi_box === "can_week") return true;
      if (k.due_at && !isItemOverdue(k)) return true;
    }
    return false;
  }

  async function jediMoveBox(uid: string, box: "must_today" | "can_week" | "later", e?: MouseEvent): Promise<boolean> {
    e?.stopPropagation();
    const prevItems = store.items;
    const prevSubMap = subtaskTreeMap;
    // Optimistic bucket update for instant visual response (especially during drag-and-drop)
    store.items = store.items.map((it) =>
      it.uid === uid ? { ...it, jedi_box: box } : it,
    );
    let touchedSub = false;
    const nextMap: Record<string, ItemSummaryDto[]> = {};
    for (const [k, arr] of Object.entries(subtaskTreeMap)) {
      let changed = false;
      const updatedArr = arr.map((s) => {
        if (s.uid === uid) {
          changed = true;
          touchedSub = true;
          return { ...s, jedi_box: box };
        }
        return s;
      });
      nextMap[k] = changed ? updatedArr : arr;
    }
    if (touchedSub) subtaskTreeMap = nextMap;
    try {
      await api.moveItemJediBox(uid, box);
      await store.refreshAfterMutation(uid);
      return true;
    } catch (err) {
      store.items = prevItems;
      if (touchedSub) subtaskTreeMap = prevSubMap;
      console.warn("[jedi] moveItemJediBox failed:", err);
      store.showToast(String(err));
      return false;
    }
  }

  async function jediToggleGreen(item: ItemSummaryDto, e?: MouseEvent) {
    e?.stopPropagation();
    const nextGreen = !item.is_green;
    // Optimistically update subtaskTreeMap so subtask items float immediately in Monkey View
    let touchedSub = false;
    const nextMap: Record<string, ItemSummaryDto[]> = {};
    for (const [k, arr] of Object.entries(subtaskTreeMap)) {
      let changed = false;
      const updatedArr = arr.map((s) => {
        if (s.uid === item.uid) {
          changed = true;
          touchedSub = true;
          return { ...s, is_green: nextGreen };
        }
        return s;
      });
      nextMap[k] = changed ? updatedArr : arr;
    }
    if (touchedSub) subtaskTreeMap = nextMap;
    try {
      await api.setItemJediFlags({ uid: item.uid, isGreen: nextGreen });
      await store.refreshAfterMutation(item.uid, false, true);
    } catch (err) {
      console.warn("[jedi] toggleGreen failed:", err);
      store.showToast(String(err));
    }
  }

  async function jediMoveToIncubator(uid: string) {
    const inc = (store.sidebar?.lists ?? []).find((l) => l.list_role === "incubator");
    try {
      if (inc) {
        await api.moveItemToList(uid, inc.uid);
      } else {
        await api.moveItemJediBox(uid, "later");
      }
      await store.refreshAfterMutation(uid);
    } catch (err) {
      console.warn("[jedi] moveToIncubator failed:", err);
      store.showToast(String(err));
    }
  }

  async function jediForgiveTask(uid: string) {
    try {
      await api.setItemStatus(uid, "cancelled");
      await store.refreshAfterMutation(uid);
    } catch (err) {
      console.warn("[jedi] forgiveTask failed:", err);
      store.showToast(String(err));
    }
  }
</script>

<svelte:window
  onkeydown={(e) => {
    const kLow = e.key.toLowerCase();
    if ((e.ctrlKey || e.metaKey) && !e.altKey && (e.code === "KeyA" || kLow === "a" || kLow === "ф")) {
      const target = e.target instanceof Element ? e.target : null;
      const inEditable = Boolean(
        target?.closest('input, textarea, select, [contenteditable="true"], [contenteditable=""], .cm-editor, .modal-backdrop, .cp-backdrop, .ai-drawer'),
      );
      if (
        !inEditable &&
        store.activeTab === "tasks" &&
        !store.settingsModalOpen &&
        !store.commandPaletteOpen &&
        !store.aiPanelOpen &&
        !store.focusSettingsOpen &&
        !store.onboardingOpen &&
        !store.contextMenu &&
        !platform.caps.is_mobile
      ) {
        e.preventDefault();
        handleSmartSelectAll();
        return;
      }
    }
    if (e.key === "Escape") {
      if (store.quickAddParent) {
        store.clearSubtaskQuickAdd();
      } else if (selectedCount > 0) {
        selectedUids = {};
        selectionScopeLabel = null;
        bulkSubMode = "none";
        bulkAiMenuOpen = false;
        store.mobileSelectMode = false;
      }
    }
  }}
/>

<section
  class="task-pane"
  class:fluid
  class:compact-hdr={paneWidth > 0 && paneWidth < 520}
  class:wrap-rows={useFlowLayout}
  bind:clientWidth={paneWidth}
  style={!fluid && width ? `width: ${width}px; flex: 0 0 ${width}px;` : ""}
>
  <header class="pane-header" class:with-wc={needsWcTop && platform.caps.is_desktop} data-tauri-drag-region aria-label={store.viewTitle()}>
    <div class="header-left" bind:this={headerLeftEl} data-tauri-drag-region>
      <button
        class="mobile-menu-btn"
        onclick={() => (store.mobileDrawerOpen = !store.mobileDrawerOpen)}
        aria-label={t("openMenu")}
        title={t("openMenu")}
      >
        <Icon name="menu" size={20} />
      </button>
      {#if navCollapsed && onExpandNav}
        <button
          type="button"
          class="hdr-icon-btn expand-sidebar-btn"
          onclick={onExpandNav}
          title={isEn() ? "Expand lists and categories" : "Развернуть списки и категории"}
        >
          <Icon name="chevrons-right" size={16} />
        </button>
      {/if}
      <h2 bind:this={titleMeasureEl} data-tauri-drag-region class:mob-title-hidden={hideMobileTitle} title={store.viewTitle()}>{store.viewTitle()}</h2>
      <span class="badge tabular" data-tauri-drag-region title={store.viewTitle()}>{mergedItems.length}{store.hasMoreItems ? "+" : ""}</span>
      {#if (store.canNavBack || store.canNavForward) && (compactDrawerMode || !store.selectedDetail || store.detailDismissed || paneWidth >= 460 || paneWidth === 0)}
        <div class="tl-hist-grp" role="group" aria-label={isEn() ? "Navigation history" : "История переходов"}>
          <button
            type="button"
            class="tl-hist-btn"
            disabled={!store.canNavBack}
            onclick={() => void store.goNavHistory(-1)}
            aria-label={isEn() ? "Back" : "Назад"}
            title={store.canNavBack ? `${isEn() ? "Back" : "Назад"}: ${store.navBackTitle}` : (isEn() ? "Back" : "Назад")}
          >
            <Icon name="arrow-left" size={13} strokeWidth={2.2} />
          </button>
          <button
            type="button"
            class="tl-hist-btn"
            disabled={!store.canNavForward}
            onclick={() => void store.goNavHistory(1)}
            aria-label={isEn() ? "Forward" : "Вперёд"}
            title={store.canNavForward ? `${isEn() ? "Forward" : "Вперёд"}: ${store.navForwardTitle}` : (isEn() ? "Forward" : "Вперёд")}
          >
            <Icon name="arrow-right" size={13} strokeWidth={2.2} />
          </button>
        </div>
      {/if}
    </div>

    <div class="header-actions" role="presentation" onclick={(e) => e.stopPropagation()}>
      {#if store.syncConfigured}
        <button
          type="button"
          class="hdr-icon-btn sync-hdr-btn"
          class:spinning={store.syncing}
          onclick={() => void store.runSyncNow(true)}
          aria-label={store.syncing ? t("syncing") : t("syncNow")}
          title={store.syncing ? t("syncing") : t("syncNow")}
        >
          <Icon name="refresh" size={15} color={store.syncing ? "var(--accent-text)" : "currentColor"} />
          {#if !store.syncing && store.pendingSyncOps > 0}
            <span class="sync-pending-dot"></span>
          {/if}
        </button>
      {/if}
      {#if !hasBottomSearch}
        <button
          type="button"
          class="hdr-icon-btn mobile-search-btn"
          onclick={() => (store.commandPaletteOpen = true)}
          aria-label={t("search")}
          title={t("search")}
        >
          <Icon name="search" size={17} />
        </button>
      {/if}
      {#if !jediTodayActive && (store.viewPrefs.group_by !== "none" && allGroupKeys.length > 0)}
        <button
          type="button"
          class="hdr-icon-btn mobile-fold-btn"
          class:active={hasExpandedGroups}
          aria-pressed={hasExpandedGroups}
          onclick={(e) => {
            (e.currentTarget as HTMLButtonElement).blur();
            toggleAllGroups();
          }}
          aria-label={hasExpandedGroups ? (isEn() ? "Collapse all groups" : "Свернуть все группы") : (isEn() ? "Expand all groups" : "Развернуть все группы")}
          title={hasExpandedGroups ? (isEn() ? "Collapse all groups" : "Свернуть все группы") : (isEn() ? "Expand all groups" : "Развернуть все группы")}
        >
          <Icon name={hasExpandedGroups ? "collapse-all" : "expand-all"} size={16} />
        </button>
      {/if}
      {#if allSubtaskParentKeys.length > 0}
        <button
          type="button"
          class="hdr-icon-btn mobile-fold-btn"
          class:active={hasExpandedSubtasks}
          aria-pressed={hasExpandedSubtasks}
          onclick={(e) => {
            (e.currentTarget as HTMLButtonElement).blur();
            toggleAllSubtasks();
          }}
          aria-label={hasExpandedSubtasks ? t("collapseAll") : t("expandAll")}
          title={hasExpandedSubtasks ? t("collapseAll") : t("expandAll")}
        >
          <Icon name="subtask" size={16} />
        </button>
      {/if}
      {#if jediTodayActive}
        <button
          type="button"
          class="hdr-icon-btn jedi-rhythm-pill"
          onclick={() => store.openJediRitual(null)}
          aria-label={t("jediRhythmBtn")}
          use:jediHelpAction={"rhythm"}
        ><span class="rhythm-ico">🧭</span><span class="rhythm-lbl">{t("jediRhythmBtn").replace(/^🧭\s*/, "")}</span></button>
      {/if}
      {#if jediEnabled && store.currentView.kind === "inbox"}
        <button
          type="button"
          class="hdr-icon-btn jedi-hdr-pill"
          onclick={() => (store.jediCrowbarOpen = true)}
          title={t("jediCrowbarHint")}
        >🧠</button>
        <button
          type="button"
          class="hdr-icon-btn jedi-hdr-pill"
          onclick={() => (store.jediInboxDigestOpen = true)}
          title={t("jediDigestBtn")}
        >📥</button>
      {/if}
      {#if store.appPrefs.enabled_modules.ai_agent}
        <button
          class="hdr-icon-btn ai-hdr-btn"
          class:active={store.aiPanelOpen}
          aria-pressed={store.aiPanelOpen}
          onclick={openAiForCurrentView}
          title={isEn() ? "✨ AI review of current list (click again to close)" : "✨ ИИ-разбор текущего списка (повторный клик — закрыть)"}
        >
          <Icon name="sparkles" size={15} />
        </button>
      {/if}
      {#if jediTodayActive || (store.viewPrefs.group_by !== "none" && allGroupKeys.length > 0) || allSubtaskParentKeys.length > 0}
        <div class="bulk-fold-bar" role="group" aria-label={isEn() ? "Collapse groups and subtasks" : "Сворачивание групп и подзадач"}>
          {#if jediTodayActive || (store.viewPrefs.group_by !== "none" && allGroupKeys.length > 0)}
            <button
              type="button"
              class="fold-pill-btn"
              class:active={hasExpandedGroups}
              aria-pressed={hasExpandedGroups}
              onclick={(e) => {
                (e.currentTarget as HTMLButtonElement).blur();
                toggleAllGroups();
              }}
              title={hasExpandedGroups ? (isEn() ? "Collapse all groups" : "Свернуть все группы") : (isEn() ? "Expand all groups" : "Развернуть все группы")}
            >
              <Icon name={hasExpandedGroups ? "collapse-all" : "expand-all"} size={13} />
              <span class="fold-lbl">{t("groups")}</span>
            </button>
          {/if}
          {#if allSubtaskParentKeys.length > 0}
            <button
              type="button"
              class="fold-pill-btn"
              class:active={hasExpandedSubtasks}
              aria-pressed={hasExpandedSubtasks}
              onclick={(e) => {
                (e.currentTarget as HTMLButtonElement).blur();
                toggleAllSubtasks();
              }}
              title={hasExpandedSubtasks ? t("collapseAll") : t("expandAll")}
            >
              <Icon name="subtask" size={13} />
              <span class="fold-lbl">{t("subtasksShort")}</span>
            </button>
          {/if}
        </div>
      {/if}
      <button
        class="hdr-icon-btn"
        class:active={sortMenuOpen}
        data-popover-id="view-sort-menu"
        onclick={() => {
          optsMenuOpen = false;
          sortMenuOpen = !sortMenuOpen;
        }}
        title={isEn() ? "Group and sort" : "Группировать и сортировать"}
      >
        <Icon name="sort" size={16} />
      </button>
      <button
        class="hdr-icon-btn"
        class:active={optsMenuOpen}
        data-popover-id="view-options-menu"
        onclick={() => {
          sortMenuOpen = false;
          optsMenuOpen = !optsMenuOpen;
        }}
        title={isEn() ? "View options & export to Markdown" : "Параметры просмотра и экспорт в Markdown"}
      >
        <Icon name="more-horizontal" size={16} />
      </button>
      <ViewSortMenu
        open={sortMenuOpen}
        onClose={() => (sortMenuOpen = false)}
        hasGroups={jediTodayActive || allGroupKeys.length > 0}
        {allGroupsCollapsed}
        onToggleAllGroups={toggleAllGroups}
        hasSubtasks={allSubtaskParentKeys.length > 0}
        {allSubtasksCollapsed}
        onToggleAllSubtasks={toggleAllSubtasks}
      />
      <ViewOptionsMenu
        open={optsMenuOpen}
        onClose={() => (optsMenuOpen = false)}
        {jediTodayActive}
        {jediNoListDay}
        {jediVacationMode}
        onToggleNoListDay={() => void toggleJediNoListDay()}
        onToggleVacationMode={() => void toggleJediVacationMode()}
      />
    </div>
  </header>

  {#if store.searchSession.active && (!store.selectedDetail || store.detailDismissed || (compactDrawerMode && !store.mobileDetailOpen))}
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

  <div
    class="quick-wrap"
    role="presentation"
    use:popoverScope={{ id: "qa-picker-pop", open: Boolean(qaPicker), close: () => (qaPicker = null) }}
    onclick={(e) => e.stopPropagation()}
  >
    <form class="quick-card" class:focused={qaFocused} onsubmit={submitQuickAdd}>
      {#if store.quickAddParent || ((viewCtx.label || contextTagLabel) && !ignoreViewContext && !qaDupViewChip) || qaGroupChipLabel || (qaListUid && !qaDupListChip) || qaSectionUid || qaDueAt || qaPriority !== "none" || qaRepeatRrule || qaTags.length > 0 || (nlpPreview && (nlpPreview.due_at || nlpPreview.tags.length > 0 || nlpPreview.priority !== "none" || nlpPreview.repeat_rrule))}
        <div class="qa-chips">
          {#if store.quickAddParent}
            <span class="qa-chip accent qa-parent-chip" title={isEn() ? "Creating subtask for this parent task" : "Создание подзадачи для родительской задачи"}>
              <Icon name="subtask" size={11} />
              <span class="truncate">↳ {store.quickAddParent.title}</span>
              <button type="button" class="chip-x" onclick={() => store.clearSubtaskQuickAdd()} aria-label={isEn() ? "Cancel subtask mode" : "Отменить режим подзадачи"}>
                <Icon name="close" size={10} />
              </button>
            </span>
          {/if}
          {#if qaGroupChipLabel}
            <span class="qa-chip accent">
              <Icon name="plus" size={10} />
              <span>{qaGroupChipLabel}</span>
              <button
                type="button"
                class="chip-x"
                onclick={() => {
                  qaGroupChipLabel = null;
                  qaSectionUid = null;
                  qaListUid = null;
                  qaDueAt = null;
                  qaPriority = "none";
                  qaTags = [];
                }}
              >
                <Icon name="close" size={10} />
              </button>
            </span>
          {/if}
          {#if (viewCtx.label || contextTagLabel) && !ignoreViewContext && !qaDupViewChip && !suppressViewDateChip}
            <span class="qa-chip ctx-chip" title={isEn() ? "Current view context (click × to add without binding)" : "Контекст текущего раздела (нажмите ×, чтобы добавить без привязки)"}>
              <Icon name={contextTagLabel ? "tag" : viewCtx.kind === "note" ? "note" : "sparkles"} size={11} />
              <span>{contextTagLabel ? `#${contextTagLabel}` : viewCtx.label}</span>
              <button
                type="button"
                class="chip-x"
                onclick={() => (ignoreViewContext = true)}
                title={isEn() ? "Clear current view binding" : "Отключить привязку к текущему разделу"}
              >
                <Icon name="close" size={10} />
              </button>
            </span>
          {/if}
          {#if qaListUid && !qaDupListChip}
            <span class="qa-chip">
              <Icon name="folder" size={11} />
              <span>{qaListObj?.name ?? (isEn() ? "List" : "Список")}</span>
              <button type="button" class="chip-x" onclick={() => (qaListUid = null)}><Icon name="close" size={10} /></button>
            </span>
          {/if}
          {#if qaDueAt}
            <span
              class="qa-chip accent"
              role="presentation"
              oncontextmenu={(e) => { e.preventDefault(); qaPicker = "date"; }}
              title={isEn() ? "Right-click to open calendar" : "ПКМ — открыть календарь"}
            >
              <Icon name="clock" size={11} />
              <span>{formatQaDateChip(qaDueAt, qaAllDay)}</span>
              <button type="button" class="chip-x" onclick={() => (qaDueAt = null)}><Icon name="close" size={10} /></button>
            </span>
          {:else if nlpPreview?.due_at}
            <span
              class="qa-chip accent"
              role="presentation"
              oncontextmenu={(e) => { e.preventDefault(); qaPicker = "date"; }}
              title={isEn() ? "Right-click to open calendar" : "ПКМ — открыть календарь"}
            >
              <Icon name="clock" size={11} />
              <span>{nlpPreview.matched_text ? `«${nlpPreview.matched_text}» → ` : ""}{formatQaDateChip(nlpPreview.due_at, nlpPreview.all_day)}</span>
              <button
                type="button"
                class="chip-x"
                onclick={() => (qaPicker = qaPicker === "rem" ? null : "rem")}
                title={isEn() ? "Set reminder" : "Напомнить"}
              >
                <Icon name="bell" size={10} color={qaReminders.length > 0 ? "var(--accent-text)" : "currentColor"} />
              </button>
            </span>
          {/if}
          {#each qaReminders as remVal (remVal)}
            <span class="qa-chip">
              <Icon name="bell" size={10} color="var(--accent-text)" />
              <span>{formatQaRemLabel(remVal)}</span>
              <button type="button" class="chip-x" onclick={() => toggleQaReminder(remVal)}><Icon name="close" size={10} /></button>
            </span>
          {/each}
          {#if qaPriority !== "none"}
            <span class="qa-chip">
              <Icon name="flag" size={11} color={prioColor(qaPriority)} filled={true} />
              <span>{qaPriority}</span>
              <button type="button" class="chip-x" onclick={() => (qaPriority = "none")}><Icon name="close" size={10} /></button>
            </span>
          {:else if nlpPreview && nlpPreview.priority !== "none"}
            <span class="qa-chip"><Icon name="flag" size={11} color={prioColor(nlpPreview.priority)} filled={true} /> {nlpPreview.priority}</span>
          {/if}
          {#if qaRepeatRrule || nlpPreview?.repeat_rrule}
            <span class="qa-chip">
              <Icon name="repeat" size={11} />
              <span>{repeatLabel(qaRepeatRrule ?? nlpPreview?.repeat_rrule ?? null)}</span>
              {#if qaRepeatRrule}
                <button type="button" class="chip-x" onclick={() => (qaRepeatRrule = null)}><Icon name="close" size={10} /></button>
              {/if}
            </span>
          {/if}
          {#each qaTags as tg}
            <span class="qa-chip">
              <span>#{tg}</span>
              <button type="button" class="chip-x" onclick={() => toggleQaTag(tg)}><Icon name="close" size={10} /></button>
            </span>
          {/each}
          {#each nlpPreview?.tags ?? [] as ntg}
            {#if !qaTags.some((t) => t.toLowerCase() === ntg.toLowerCase())}
              <span class="qa-chip">#{ntg}</span>
            {/if}
          {/each}
        </div>
      {/if}

      <div class="qa-input-row">
        <input
          id="quick-add-input"
          type="text"
          bind:value={quickInput}
          oninput={handleQuickInput}
          onfocus={() => (qaFocused = true)}
          onblur={() => (qaFocused = false)}
          placeholder={jediTodayActive ? t("jediQuickAddPlaceholder") : t("addTaskPlaceholder")}
          autocomplete="off"
        />
      </div>

      <div class="qa-toolbar">
        <div class="qa-tools">
          <button
            type="button"
            class="qa-tool-btn"
            class:active={qaPicker === "date" || !!qaDueAt || !!nlpPreview?.due_at}
            onclick={() => (qaPicker = qaPicker === "date" ? null : "date")}
            oncontextmenu={(e) => { e.preventDefault(); qaPicker = "date"; }}
            title={isEn() ? "Date & time (right-click opens calendar)" : "Дата и время (ПКМ — календарь)"}
          >
            <Icon name="calendar-plus" size={15} />
          </button>
          <button
            type="button"
            class="qa-tool-btn"
            class:active={qaPicker === "rem" || qaReminders.length > 0}
            onclick={() => (qaPicker = qaPicker === "rem" ? null : "rem")}
            title={isEn() ? "Reminders" : "Напоминание"}
          >
            <Icon name="bell" size={15} color={qaReminders.length > 0 ? "var(--accent-text)" : "currentColor"} />
          </button>
          <button
            type="button"
            class="qa-tool-btn"
            class:active={qaPicker === "prio" || qaPriority !== "none"}
            onclick={() => (qaPicker = qaPicker === "prio" ? null : "prio")}
            title={isEn() ? "Priority" : "Приоритет"}
          >
            <Icon name="flag" size={15} color={qaPriority !== "none" ? prioColor(qaPriority) : "currentColor"} />
          </button>
          <button
            type="button"
            class="qa-tool-btn"
            class:active={qaPicker === "tags" || qaTags.length > 0 || !!contextTagLabel}
            onclick={() => (qaPicker = qaPicker === "tags" ? null : "tags")}
            title={isEn() ? "Tags" : "Метки"}
          >
            <Icon name="tag" size={15} />
          </button>
          <button
            type="button"
            class="qa-tool-btn"
            class:active={qaPicker === "list" || !!qaListUid}
            onclick={() => (qaPicker = qaPicker === "list" ? null : "list")}
            title={isEn() ? "List" : "Список"}
          >
            <Icon name="folder" size={15} />
          </button>
          <button
            type="button"
            class="qa-tool-btn"
            class:active={qaPicker === "repeat" || !!qaRepeatRrule}
            onclick={() => (qaPicker = qaPicker === "repeat" ? null : "repeat")}
            title={isEn() ? "Repeat" : "Повтор"}
          >
            <Icon name="repeat" size={15} />
          </button>
          <button
            type="button"
            class="qa-tool-btn"
            class:active={qaPicker === "tpl"}
            onclick={() => (qaPicker = qaPicker === "tpl" ? null : "tpl")}
            title={t("fromTemplate")}
          >
            <Icon name="file-text" size={15} />
          </button>
        </div>
        <button type="submit" class="add-btn">{t("add")}</button>
      </div>
      {#if store.appPrefs.quick_add_presets_enabled !== false && (qaFocused || quickInput.length > 0)}
        {@const activeDeskQaPresets = store.appPrefs.quick_add_date_presets?.length ? store.appPrefs.quick_add_date_presets : ["today", "evening", "tomorrow", "plus_7d"]}
        <div class="qa-presets-strip" style="display:flex;flex-wrap:wrap;gap:4px;padding:4px 0 0;">
          {#each activeDeskQaPresets as pid (pid)}
            <button
              type="button"
              class="qa-chip"
              onmousedown={(e) => e.preventDefault()}
              onclick={() => applyQaPresetById(pid)}
              style="cursor:pointer;"
            >
              {qaPresetLabel(pid)}
            </button>
          {/each}
        </div>
      {/if}
    </form>

    {#if qaPicker}
      <div class="qa-popover hairline-panel" use:viewportClamp>
        {#if qaPicker === "date"}
          <div class="qa-pop-dtp">
            <DateTimePicker
              value={qaDueAt}
              allDay={qaAllDay}
              lang={store.appPrefs.language}
              showTime={true}
              showPresets={true}
              onApply={(iso, isAllDay) => {
                qaDueAt = iso;
                qaAllDay = isAllDay;
                qaPicker = null;
              }}
              onCancel={() => (qaPicker = null)}
            />
          </div>
        {:else if qaPicker === "rem"}
          <div class="qa-pop-list rem-list">
            {#each QA_REM_PRESETS as rp (rp.val)}
              {@const on = qaReminders.includes(rp.val)}
              <button type="button" class:active={on} onclick={() => toggleQaReminder(rp.val)}>
                <Icon name={on ? "check" : "bell"} size={13} color={on ? "var(--accent-text)" : "currentColor"} />
                <span>{isEn() ? rp.en : rp.ru}</span>
              </button>
            {/each}
            {#each (store.appPrefs.defaults.recent_custom_reminders ?? []) as rc (rc)}
              {@const on = qaReminders.includes(rc)}
              <button type="button" class:active={on} onclick={() => toggleQaReminder(rc)}>
                <Icon name={on ? "check" : "clock"} size={13} color={on ? "var(--accent-text)" : "currentColor"} />
                <span>{formatQaRemLabel(rc)}</span>
              </button>
            {/each}
            {#if qaReminders.length > 0}
              <button type="button" onclick={() => { qaReminders = []; qaPicker = null; }}>
                <Icon name="ban" size={13} /> <span>{isEn() ? "Clear" : "Очистить"}</span>
              </button>
            {/if}
          </div>
        {:else if qaPicker === "prio"}
          <div class="qa-pop-list">
            <button type="button" onclick={() => { qaPriority = "high"; qaPicker = null; }}><Icon name="flag" size={13} color="var(--danger)" filled={true} /> {isEn() ? "High" : "Высокий"}</button>
            <button type="button" onclick={() => { qaPriority = "medium"; qaPicker = null; }}><Icon name="flag" size={13} color="var(--warn)" filled={true} /> {isEn() ? "Medium" : "Средний"}</button>
            <button type="button" onclick={() => { qaPriority = "low"; qaPicker = null; }}><Icon name="flag" size={13} color="var(--info)" filled={true} /> {isEn() ? "Low" : "Низкий"}</button>
            <button type="button" onclick={() => { qaPriority = "none"; qaPicker = null; }}><Icon name="flag" size={13} /> {isEn() ? "None" : "Нет"}</button>
          </div>
        {:else if qaPicker === "tags"}
          <div class="qa-combo-row">
            <span class="qa-combo-prefix">#</span>
            <input
              type="text"
              class="qa-combo-input"
              bind:value={qaTagQuery}
              placeholder={isEn() ? "Search or create tag…" : "Поиск или новая метка…"}
              autofocus
              onkeydown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  e.stopPropagation();
                  void createOrSelectQaTag();
                } else if (e.key === "Escape") {
                  e.stopPropagation();
                  qaPicker = null;
                }
              }}
            />
          </div>
          <div class="qa-pop-list scroll">
            {#if normalizedQaTagQuery && !qaTagExactMatch}
              <button type="button" class="qa-combo-create" onclick={() => void createOrSelectQaTag()}>
                <span>+ {isEn() ? `Create "#${normalizedQaTagQuery}"` : `Создать «#${normalizedQaTagQuery}»`}</span>
              </button>
            {/if}
            {#each filteredQaTags as tg (tg.uid)}
              {@const checked = qaTags.some((t) => t.toLowerCase() === tg.label.toLowerCase())}
              <button type="button" onclick={() => toggleQaTag(tg.label)}>
                <span>#{tg.label}</span>
                {#if checked}<Icon name="check" size={13} color="var(--accent-text)" />{/if}
              </button>
            {/each}
          </div>
        {:else if qaPicker === "list"}
          <div class="qa-combo-row">
            <span class="qa-combo-prefix"><Icon name="folder" size={12} color="var(--ink-muted)" /></span>
            <input
              type="text"
              class="qa-combo-input"
              bind:value={qaListQuery}
              placeholder={isNoteListView
                ? (isEn() ? "Search or create folder / list…" : "Поиск или новая папка / список…")
                : (isEn() ? "Search or create list…" : "Поиск или новый список…")}
              autofocus
              onkeydown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  e.stopPropagation();
                  void createOrSelectQaList();
                } else if (e.key === "Escape") {
                  e.stopPropagation();
                  qaPicker = null;
                }
              }}
            />
          </div>
          <div class="qa-pop-list scroll">
            {#if normalizedQaListQuery && isNoteListView && !qaFolderExactMatch}
              <button type="button" class="qa-combo-create" onclick={() => void createOrSelectQaFolder()}>
                <span>+ {isEn() ? `Create folder "${normalizedQaListQuery}"` : `Создать папку «${normalizedQaListQuery}»`}</span>
              </button>
            {/if}
            {#if normalizedQaListQuery && !qaListExactMatch && !isNoteListView}
              <button type="button" class="qa-combo-create" onclick={() => void createOrSelectQaList()}>
                <span>+ {isEn() ? `Create "${normalizedQaListQuery}"` : `Создать «${normalizedQaListQuery}»`}</span>
              </button>
            {/if}
            {#if isNoteListView && filteredQaNoteFolders.length > 0}
              {#each filteredQaNoteFolders as nf (nf.uid)}
                <button type="button" onclick={() => { qaListUid = activeListObj?.uid ?? null; qaFolderUid = nf.uid; qaPicker = null; }}>
                  <span>📁 {nf.name}</span>
                  {#if qaFolderUid === nf.uid}<Icon name="check" size={13} color="var(--accent-text)" />{/if}
                </button>
              {/each}
              <div class="qa-pop-sep"></div>
            {/if}
            {#each filteredQaLists as lst (lst.uid)}
              <button type="button" onclick={() => { qaListUid = lst.uid; qaFolderUid = null; qaPicker = null; }}>
                <span>{lst.name}</span>
                {#if qaListUid === lst.uid && !qaFolderUid}<Icon name="check" size={13} color="var(--accent-text)" />{/if}
              </button>
            {/each}
          </div>
        {:else if qaPicker === "repeat"}
          <RecurrencePicker
            value={qaRepeatRrule}
            baseDate={qaDueAt}
            onApply={(r) => {
              qaRepeatRrule = r;
            }}
            onClose={() => (qaPicker = null)}
          />
        {:else if qaPicker === "tpl"}
          <div class="qa-pop-list scroll">
            {#if store.taskTemplates.length === 0}
              <button
                type="button"
                onclick={() => {
                  qaPicker = null;
                  store.settingsSection = "more";
                  store.settingsModalOpen = true;
                }}
              >
                <span>{isEn() ? "No templates yet — create one in Settings" : "Шаблонов пока нет — создать в Настройках"}</span>
              </button>
            {:else}
              {#each store.taskTemplates as tpl (tpl.id)}
                <button
                  type="button"
                  onclick={async () => {
                    qaPicker = null;
                    const listId = store.currentView.kind === "list" ? store.currentView.uid : qaListUid;
                    const created = await api.instantiateTemplate(tpl.id, listId);
                    await store.refreshAfterMutation(created?.uid);
                    store.showToast(isEn() ? `Created from template "${tpl.title}"` : `Создано из шаблона «${tpl.title}»`);
                  }}
                >
                  <span class="truncate">{tpl.title}</span>
                  <span class="grp-cnt tabular">{tpl.checklist.length} {isEn() ? "chk" : "чк"}</span>
                </button>
              {/each}
            {/if}
            <div class="qa-pop-sep"></div>
            <button
              type="button"
              onclick={() => {
                qaPicker = null;
                store.openNoteImport(activeListObj?.uid ?? qaListUid ?? "notes", null);
              }}
            >
              <span><Icon name="download" size={12} /> {isEn() ? "Import (MD / Text / PDF / Folder)…" : "Импорт (MD / Текст / PDF / Папка)…"}</span>
            </button>
          </div>
        {/if}
      </div>
    {/if}
  </div>

  {#if store.loadError}
    <div class="load-err-banner" role="alert">
      <span>{isEn() ? `Failed to load tasks: ${store.loadError}` : `Не удалось загрузить задачи: ${store.loadError}`}</span>
      <button type="button" onclick={() => void store.loadView(store.currentView, false, true)}>
        {isEn() ? "Retry" : "Повторить"}
      </button>
    </div>
  {/if}

  {#if quickAddError && !store.mobileQuickAddOpen}
    <div class="load-err-banner qa-err-banner" role="alert">
      <span>{isEn() ? `Quick add failed (draft preserved): ${quickAddError}` : `Ошибка добавления (черновик сохранён): ${quickAddError}`}</span>
      <button type="button" onclick={(e) => void submitQuickAdd(e)}>
        {isEn() ? "Retry" : "Повторить"}
      </button>
    </div>
  {/if}

  {#if jediProjectsActive}
    <div class="jedi-top-banner jedi-proj-explain">
      <div><strong>{t("jediActiveProjectsHeader").replace("{n}", String(jediProjectsSplit.active.length))}</strong></div>
      <div class="jedi-quiet-hint">{t("jediProjectsHint")}</div>
    </div>
  {/if}

  {#if jediLaterActive}
    <div class="jedi-top-banner jedi-proj-explain">
      <div><strong>{t("jediLaterView")} ({sortedItems.length})</strong></div>
      <div class="jedi-quiet-hint">{t("jediLaterViewHint")}</div>
    </div>
  {/if}

  {#if jediEnabled && store.currentView.kind === "inbox" && !store.loadingItems && mergedItems.filter((i) => i.status === "open" && i.kind !== "note").length === 0}
    <div class="jedi-top-banner" style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;color: var(--ok, #22c55e); border-color: rgba(34, 197, 94, 0.35);">
      <span>{t("jediInboxZeroBanner")}</span>
      <div style="display:flex;gap:6px;flex-wrap:wrap;">
        <button type="button" class="jedi-triage-btn" onclick={() => (store.jediCrowbarOpen = true)} title={t("jediCrowbarHint")}>
          🧠 {t("jediCrowbarBtn")}
        </button>
      </div>
    </div>
  {:else if jediEnabled && store.currentView.kind === "inbox" && !store.loadingItems && mergedItems.filter((i) => i.status === "open" && i.kind !== "note").length > 0}
    <div class="jedi-top-banner" style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;">
      <span class="jedi-quiet-hint">{isEn() ? "Process oldest items first into clear tasks, projects, or Incubator." : "Разбирайте старейшие записи в понятные шаги, проекты или Инкубатор."}</span>
      <div style="display:flex;gap:6px;flex-wrap:wrap;">
        <button type="button" class="jedi-triage-btn" onclick={() => (store.jediInboxDigestOpen = true)}>
          📥 {t("jediDigestBtn")}
        </button>
        {#if jediAiReady}
          <button
            type="button"
            class="jedi-triage-btn"
            onclick={() =>
              store.openAiPanel(
                "inbox",
                null,
                t("inbox"),
                isEn()
                  ? "Process oldest Inbox items: turn actionable ones into concrete steps, projects into is_project + 1 step, and reading ideas into Incubator."
                  : "Разбери старейшие Входящие: действия оформи понятными шагами, многошаговое — проектами (+1 шаг), книги и статьи — в Инкубатор.",
              )}
          >{t("jediWithAiBtn")}</button>
        {/if}
      </div>
    </div>
  {/if}

  {#if jediEnabled && store.currentView.kind === "inbox" && (store.jediTodayAnchor?.tasks?.length ?? 0) > 0}
    <div class="jedi-already-top3">
      <span class="jedi-quiet-hint">{t("jediAlreadyTop3Label")}</span>
      {#each store.jediTodayAnchor?.tasks ?? [] as t3 (t3.id)}
        <button type="button" class="jedi-top3-chip" onclick={() => openJediRow(t3.id)}>
          <span>{t3.is_green ? "🟢" : "○"}</span>
          <span class="truncate">{t3.title}</span>
        </button>
      {/each}
    </div>
  {/if}

  {#snippet jediPinnedActs(item: ItemSummaryDto)}
    {#if pinnedActions.length > 0}
      <div class="jedi-pinned-acts" role="presentation" onclick={(e) => e.stopPropagation()}>
        {#each pinnedActions as qa (qa.id)}
          <button
            type="button"
            class="jedi-pin-btn"
            onclick={(e) => { e.stopPropagation(); runQuickAction(qa.id, item, e); }}
            title={qa.label}
            aria-label={qa.label}
          >
            <Icon name={qa.icon} size={14} strokeWidth={1.7} color={qa.color ?? "currentColor"} />
          </button>
        {/each}
      </div>
    {/if}
  {/snippet}

  {#if jediTodayActive}
    <div class="jedi-monkey-scroll">
      {#if jediNoListDay}
        <div class="jedi-rest-screen">
          <div class="jedi-rest-emoji">🌿</div>
          <h3 class="jedi-rest-title">{t("jediNoListDay")}</h3>
          <p class="jedi-rest-sub">
            {isEn()
              ? "Today is a calm day without task lists. Rest guilt-free — if a thought pops up, drop it below straight into Inbox."
              : "Сегодня спокойный день без списка задач. Отдыхайте без чувства вины — если всплывёт мысль, просто сбросьте её во Входящие ниже."}
          </p>
          <form class="jedi-rest-form" onsubmit={(e) => void submitNoListThought(e)}>
            <input
              type="text"
              class="jedi-radish-inp"
              bind:value={jediNoListDraft}
              placeholder={isEn() ? "Drop a stray thought into Inbox…" : "Сбросить мысль во Входящие (Enter)…"}
            />
            <button type="submit" class="jedi-triage-btn pri">{t("add")}</button>
          </form>
          <div class="jedi-rest-acts">
            <button type="button" class="jedi-triage-btn" onclick={() => void openJoyMapFromRest()}>
              {t("jediJoyMapBtn")}
            </button>
            <button type="button" class="jedi-triage-btn" onclick={() => void toggleJediNoListDay()}>
              {isEn() ? "Back to list" : "Вернуться к списку"}
            </button>
          </div>
        </div>
      {:else}
        {#if jediProactiveGuide}
          <div class="jedi-guide-bar" role="status">
            <span class="jedi-guide-txt">{jediProactiveGuide.text}</span>
            <div class="jedi-guide-acts">
              <button type="button" class="jedi-triage-btn pri" onclick={jediProactiveGuide.onCta}>
                {jediProactiveGuide.ctaLabel}
              </button>
              {#if jediProactiveGuide.aiPrompt && jediAiReady}
                <button
                  type="button"
                  class="jedi-triage-btn"
                  onclick={() => store.openAiPanel("today", null, t("today"), jediProactiveGuide?.aiPrompt)}
                >{t("jediWithAiBtn")}</button>
              {/if}
              <button
                type="button"
                class="jedi-guide-x"
                onclick={dismissJediGuideToday}
                aria-label={t("close")}
                title={isEn() ? "Hide for today" : "Скрыть на сегодня"}
              >×</button>
            </div>
          </div>
        {/if}

        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <section
          class="jedi-bucket"
          class:jedi-drop-active={jediDropTargetBucket === "must_today"}
          data-jedi-bucket="must_today"
          ondragover={(e) => allowJediDrop(e, "must_today")}
          ondragleave={(e) => {
            if (!(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node | null) && jediDropTargetBucket === "must_today") {
              jediDropTargetBucket = null;
            }
          }}
          ondrop={(e) => void handleJediDrop(e, "must_today")}
        >
          <div class="jedi-bucket-head">
            <div class="jedi-bucket-head-left">
              <button
                type="button"
                class="jedi-tails-toggle"
                use:jediHelpAction={"must_today"}
                onclick={() => (jediMustExpanded = !jediMustExpanded)}
              >
                <Icon name={jediMustExpanded ? "chevron-down" : "chevron-right"} size={13} />
                <strong>{t("jediMustToday")}</strong>
                <span
                  class="jedi-bucket-cnt tabular"
                  class:over={jediBuckets.mustToday.length > jediMustLimit}
                >
                  {jediBuckets.mustToday.length} {isEn() ? (jediBuckets.mustToday.length === 1 ? "task" : "tasks") : pluralTasksRu(jediBuckets.mustToday.length)} · {isEn() ? `rec. up to ${jediMustLimit}` : `рек. до ${jediMustLimit}`} ({t("jediMedianShort")} ~{jediMedian}{t("jediPerDay")})
                </span>
              </button>
              <button
                type="button"
                class="jedi-head-q"
                use:jediHelpAction={"must_today"}
                aria-label={isEn() ? "Help: Focus Today" : "Справка: Главные на сегодня"}
                onclick={(e) => { e.stopPropagation(); jediHelp.togglePinned("must_today", e.currentTarget); }}
              >?</button>
            </div>
            {#if jediBuckets.mustToday.length > jediMustLimit}
              <div style="display:inline-flex;align-items:center;gap:5px;flex-wrap:wrap;">
                <button type="button" class="jedi-triage-btn pri" onclick={openPick3Overlay}>
                  {t("jediPickTop3")}
                </button>
                {#if jediAiReady}
                  <button
                    type="button"
                    class="jedi-triage-btn"
                    onclick={() =>
                      store.openAiPanel(
                        "today",
                        null,
                        t("today"),
                        isEn()
                          ? `Trim Focus Today from ${jediBuckets.mustToday.length} to ${jediMustLimit} main tasks and move the rest to This Week.`
                          : `Разгрузи «Главные на сегодня» (${jediBuckets.mustToday.length} → ${jediMustLimit}): оставь главные дела, остальные перенеси на эту неделю.`,
                      )}
                  >{t("jediWithAiBtn")}</button>
                {/if}
              </div>
            {/if}
          </div>
          {#if jediMustExpanded}
            {#if (store.jediMetrics?.green_completed_today_count ?? 0) === 0 && !jediBuckets.mustToday.some((x) => x.is_green)}
              <div class="jedi-quiet-hint">🌱 {t("jediMorningGreenHint")}</div>
            {/if}
            {#each jediBuckets.mustToday as item (item.uid)}
              {@const parentTitle = item.parent_uid ? jediTitleByUid.get(item.parent_uid) : null}
              {@const parsedStep = parseBracketStep(item.title)}
              <div
                class="jedi-task-row"
                class:selected={store.selectedUid === item.uid}
                class:multi-selected={Boolean(selectedUids[item.uid])}
                class:jedi-dragging={jediDragUid === item.uid}
                draggable={!platform.caps.is_mobile}
                ondragstart={(e) => startJediDrag(e, item.uid, "must_today")}
                ondragend={endJediDrag}
                role="button"
                tabindex="0"
                onclick={(e) => { if (e.ctrlKey || e.metaKey || e.shiftKey) { handleRowClick(e, item); } else { openJediRow(item.uid); } }}
                ondblclick={(e) => {
                  if (!platform.caps.multi_window) return;
                  if ((e.target as HTMLElement | null)?.closest("button, input, textarea, select, a")) return;
                  window.getSelection()?.removeAllRanges();
                  void api.openPopoutWindow("item", item.uid, item.title, false);
                }}
                onkeydown={(e) => e.key === "Enter" && e.target === e.currentTarget && openJediRow(item.uid)}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  store.contextMenu = { x: e.clientX, y: e.clientY, item };
                }}
              >
                <button
                  type="button"
                  class="ui-chk chk"
                  style="border-color: {prioColor(item.priority)};"
                  onclick={(e) => { e.stopPropagation(); void store.toggleComplete(item.uid); }}
                  aria-label={t("complete")}
                ></button>
                <div class="jedi-row-body">
                  <div class="jedi-row-title-line">
                    <span class="truncate">{item.title}</span>
                    {#if parentTitle}<span class="jedi-parent-crumb truncate">← {parentTitle}</span>{/if}
                  </div>
                </div>
                <div class="jedi-row-acts">
                  {@render jediPinnedActs(item)}
                  {#if parsedStep}
                    <button
                      type="button"
                      class="jedi-mini-act hover-show"
                      title={t("jediBracketAdvance")}
                      onclick={(e) => openJediBracketAdvance(item, e)}
                    >→</button>
                  {/if}
                  {#if jediNeedsRadish(item)}
                    <button
                      type="button"
                      class="jedi-mini-act muted hover-show"
                      title={t("jediRadishBtn")}
                      onclick={(e) => openJediRadish(item, e)}
                    >✎</button>
                  {/if}
                  <button
                    type="button"
                    class="jedi-green-btn"
                    class:is-green={Boolean(item.is_green)}
                    use:jediHelpAction={"green_goal"}
                    aria-label={t("jediGreenToggle")}
                    onclick={(e) => void jediToggleGreen(item, e)}
                  ><span class="jedi-green-dot" class:on={Boolean(item.is_green)}></span></button>
                </div>
              </div>
            {:else}
              <div class="jedi-quiet-hint">{t("emptyTasks")}</div>
            {/each}
          {/if}
        </section>

        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <section
          class="jedi-bucket"
          class:jedi-drop-active={jediDropTargetBucket === "can_week"}
          data-jedi-bucket="can_week"
          ondragover={(e) => allowJediDrop(e, "can_week")}
          ondragleave={(e) => {
            if (!(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node | null) && jediDropTargetBucket === "can_week") {
              jediDropTargetBucket = null;
            }
          }}
          ondrop={(e) => void handleJediDrop(e, "can_week")}
        >
          <div class="jedi-bucket-head">
            <div class="jedi-bucket-head-left">
              <button type="button" class="jedi-tails-toggle" use:jediHelpAction={"can_week"} onclick={() => (jediCanWeekExpanded = !jediCanWeekExpanded)}>
                <Icon name={jediCanWeekExpanded ? "chevron-down" : "chevron-right"} size={13} />
                <strong>{t("jediCanWeek")}</strong>
                <span class="jedi-bucket-cnt tabular">{jediBuckets.canWeek.length}</span>
              </button>
              <button
                type="button"
                class="jedi-head-q"
                use:jediHelpAction={"can_week"}
                aria-label={isEn() ? "Help: This Week" : "Справка: На этой неделе"}
                onclick={(e) => { e.stopPropagation(); jediHelp.togglePinned("can_week", e.currentTarget); }}
              >?</button>
            </div>
          </div>
          {#if jediCanWeekExpanded}
            {#each jediBuckets.canWeek as item (item.uid)}
              {@const parentTitle = item.parent_uid ? jediTitleByUid.get(item.parent_uid) : null}
              <div
                class="jedi-task-row"
                class:selected={store.selectedUid === item.uid}
                class:multi-selected={Boolean(selectedUids[item.uid])}
                class:jedi-dragging={jediDragUid === item.uid}
                draggable={!platform.caps.is_mobile}
                ondragstart={(e) => startJediDrag(e, item.uid, "can_week")}
                ondragend={endJediDrag}
                role="button"
                tabindex="0"
                onclick={(e) => { if (e.ctrlKey || e.metaKey || e.shiftKey) { handleRowClick(e, item); } else { openJediRow(item.uid); } }}
                ondblclick={(e) => {
                  if (!platform.caps.multi_window) return;
                  if ((e.target as HTMLElement | null)?.closest("button, input, textarea, select, a")) return;
                  window.getSelection()?.removeAllRanges();
                  void api.openPopoutWindow("item", item.uid, item.title, false);
                }}
                onkeydown={(e) => e.key === "Enter" && e.target === e.currentTarget && openJediRow(item.uid)}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  store.contextMenu = { x: e.clientX, y: e.clientY, item };
                }}
              >
                <button
                  type="button"
                  class="ui-chk chk"
                  style="border-color: {prioColor(item.priority)};"
                  onclick={(e) => { e.stopPropagation(); void store.toggleComplete(item.uid); }}
                  aria-label={t("complete")}
                ></button>
                <div class="jedi-row-body">
                  <div class="jedi-row-title-line">
                    <span class="truncate">{item.title}</span>
                    {#if parentTitle}<span class="jedi-parent-crumb truncate">← {parentTitle}</span>{/if}
                  </div>
                </div>
                <div class="jedi-row-acts">
                  {@render jediPinnedActs(item)}
                  <button
                    type="button"
                    class="jedi-mini-act hover-show promote"
                    onclick={(e) => void jediMoveBox(item.uid, "must_today", e)}
                  >{t("jediPromoteToMust")}</button>
                  {#if jediNeedsRadish(item)}
                    <button
                      type="button"
                      class="jedi-mini-act muted hover-show"
                      title={t("jediRadishBtn")}
                      onclick={(e) => openJediRadish(item, e)}
                    >✎</button>
                  {/if}
                  <button
                    type="button"
                    class="jedi-green-btn"
                    class:is-green={Boolean(item.is_green)}
                    use:jediHelpAction={"green_goal"}
                    aria-label={t("jediGreenToggle")}
                    onclick={(e) => void jediToggleGreen(item, e)}
                  ><span class="jedi-green-dot" class:on={Boolean(item.is_green)}></span></button>
                </div>
              </div>
            {/each}
          {/if}
        </section>

        {#if jediBuckets.tails.length > 0}
        <section class="jedi-bucket tails" data-jedi-bucket="tails">
          <div class="jedi-bucket-head">
            <div class="jedi-bucket-head-left">
              <button type="button" class="jedi-tails-toggle" use:jediHelpAction={"tails"} onclick={() => (jediTailsExpanded = !jediTailsExpanded)}>
                <Icon name={jediTailsExpanded ? "chevron-down" : "chevron-right"} size={13} />
                <strong>{t("jediTailsTitle")}</strong>
                <span class="jedi-bucket-cnt tabular">{jediBuckets.tails.length}</span>
              </button>
              <button
                type="button"
                class="jedi-head-q"
                use:jediHelpAction={"tails"}
                aria-label={isEn() ? "Help: Stalled tails" : "Справка: Зависшие хвосты"}
                onclick={(e) => { e.stopPropagation(); jediHelp.togglePinned("tails", e.currentTarget); }}
              >?</button>
            </div>
            <button
              type="button"
              class="jedi-triage-btn"
              onclick={() => { jediTriageIdx = 0; jediTriageOpen = true; }}
            >{t("jediReviewOneByOne")}</button>
          </div>
          {#if jediTailsExpanded}
            {#each jediBuckets.tails as item (item.uid)}
              <div
                class="jedi-task-row tail-row"
                class:selected={store.selectedUid === item.uid}
                class:multi-selected={Boolean(selectedUids[item.uid])}
                class:jedi-dragging={jediDragUid === item.uid}
                draggable={!platform.caps.is_mobile}
                ondragstart={(e) => startJediDrag(e, item.uid, "tails")}
                ondragend={endJediDrag}
                role="button"
                tabindex="0"
                onclick={(e) => { if (e.ctrlKey || e.metaKey || e.shiftKey) { handleRowClick(e, item); } else { openJediRow(item.uid); } }}
                ondblclick={(e) => {
                  if (!platform.caps.multi_window) return;
                  if ((e.target as HTMLElement | null)?.closest("button, input, textarea, select, a")) return;
                  window.getSelection()?.removeAllRanges();
                  void api.openPopoutWindow("item", item.uid, item.title, false);
                }}
                onkeydown={(e) => e.key === "Enter" && e.target === e.currentTarget && openJediRow(item.uid)}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  store.contextMenu = { x: e.clientX, y: e.clientY, item };
                }}
              >
                <button
                  type="button"
                  class="ui-chk chk"
                  style="border-color: var(--ink-muted);"
                  onclick={(e) => { e.stopPropagation(); void store.toggleComplete(item.uid); }}
                  aria-label={t("complete")}
                ></button>
                <span class="truncate jedi-row-body">{item.title}</span>
                <div class="jedi-row-acts">
                  {@render jediPinnedActs(item)}
                  <button type="button" class="jedi-mini-act muted" title={t("jediRadishBtn")} onclick={(e) => openJediRadish(item, e)}>✎</button>
                  <button type="button" class="jedi-mini-act hover-show" onclick={(e) => void jediMoveBox(item.uid, "must_today", e)}>{t("jediToMust")}</button>
                </div>
              </div>
            {/each}
          {/if}
        </section>
        {/if}

        <section class="jedi-bucket done-today">
          <button type="button" class="jedi-bucket-head btn-head" onclick={() => (jediDoneExpanded = !jediDoneExpanded)}>
            <Icon name={jediDoneExpanded ? "chevron-down" : "chevron-right"} size={13} />
            <span>✓ {t("jediDoneTodayPraise").replace("{n}", String(store.jediMetrics?.completed_today_count ?? 0))}</span>
          </button>
          {#if jediDoneExpanded}
            {@const doneTodayItems = store.jediMetrics !== null
              ? (store.jediMetrics.completed_today_items ?? []).slice(0, 20)
              : mergedItems
                  .filter((it) => {
                    if (it.status !== "completed" || it.kind === "note") return false;
                    const lm = jediListsByUid.get(it.list_uid);
                    if (lm?.hidden) return false;
                    if (jediVacationMode && lm?.isWork) return false;
                    const cd = parseSafeDate(it.completed_at);
                    return cd ? localIsoDate(cd) === store.todayKey : false;
                  })
                  .slice(0, 20)
                  .map((it) => ({ uid: it.uid, title: it.title, completed_at: it.completed_at ?? null, is_green: Boolean(it.is_green) }))}
            {#if doneTodayItems.length > 0}
              <div class="jedi-done-list">
                {#each doneTodayItems as dt (dt.uid)}
                  <div
                    class="jedi-task-row done-row"
                    class:selected={store.selectedUid === dt.uid}
                    class:multi-selected={Boolean(selectedUids[dt.uid])}
                    role="button"
                    tabindex="0"
                    onclick={() => openJediRow(dt.uid)}
                    ondblclick={(e) => {
                      if (!platform.caps.multi_window) return;
                      if ((e.target as HTMLElement | null)?.closest("button, input, textarea, select, a")) return;
                      window.getSelection()?.removeAllRanges();
                      void api.openPopoutWindow("item", dt.uid, dt.title, false);
                    }}
                    onkeydown={(e) => e.key === "Enter" && e.target === e.currentTarget && openJediRow(dt.uid)}
                    oncontextmenu={async (e) => {
                      e.preventDefault();
                      const match = mergedItems.find((x) => x.uid === dt.uid);
                      if (match) {
                        store.contextMenu = { x: e.clientX, y: e.clientY, item: match };
                        return;
                      }
                      try {
                        const det = await api.getItemDetail(dt.uid);
                        if (!det) return;
                        store.contextMenu = {
                          x: e.clientX,
                          y: e.clientY,
                          item: {
                            uid: det.uid,
                            kind: det.kind,
                            status: det.status,
                            title: det.title,
                            list_uid: det.list_uid,
                            list_name: det.list_name,
                            section_uid: det.section_uid,
                            section_name: null,
                            parent_uid: det.parent_uid,
                            priority: det.priority,
                            pinned: det.pinned,
                            tags: det.tags ?? [],
                            start_at: det.start_at,
                            due_at: det.due_at,
                            all_day: det.all_day,
                            timezone: det.timezone,
                            repeat_rrule: det.repeat_rrule,
                            checklist_total: det.checklist?.length ?? 0,
                            checklist_done: (det.checklist ?? []).filter((c) => c.completed).length,
                            subtask_total: det.subtasks?.length ?? 0,
                            subtask_done: (det.subtasks ?? []).filter((s) => s.status === "completed").length,
                            attachment_count: det.attachments?.length ?? 0,
                            focus_sessions: det.focus_sessions ?? 0,
                            sort_order: det.sort_order,
                            created_at: det.created_at,
                            completed_at: det.completed_at,
                            jedi_box: det.jedi_box,
                            is_green: det.is_green,
                            is_project: det.is_project,
                            defer_until: det.defer_until,
                            last_rephrased_at: det.last_rephrased_at,
                          },
                        };
                      } catch (err) {
                        console.warn("[jedi] doneToday ctx load failed:", err);
                      }
                    }}
                  >
                    <button
                      type="button"
                      class="ui-chk chk checked"
                      onclick={(e) => { e.stopPropagation(); void store.toggleComplete(dt.uid); }}
                      aria-label={t("restore")}
                    >✓</button>
                    <span class="truncate jedi-row-body jedi-done-title">{#if dt.is_green}<span class="jedi-green-dot on" style="display:inline-block;vertical-align:middle;margin-right:5px;"></span>{/if}{dt.title}</span>
                  </div>
                {/each}
              </div>
            {:else}
              <div class="jedi-quiet-hint">
                {isEn()
                  ? "No completed tasks recorded today yet."
                  : "Сегодня пока нет завершённых задач."}
              </div>
            {/if}
            <div class="jedi-done-foot">
              <button type="button" class="jedi-triage-btn" onclick={() => void store.loadView({ kind: "completed" })}>
                {t("completed")}
              </button>
            </div>
          {/if}
        </section>
      {/if}
    </div>
  {:else if jediProjectsActive}
    <div class="jedi-monkey-scroll">
      {#each jediProjectGroups as grp (grp.key)}
        {@const isGrouped = store.viewPrefs.group_by !== "none"}
        {@const isCol = isGrouped && Boolean(collapsedGroups[`jproj:${grp.key}`])}
        <section class="jedi-bucket">
          {#if isGrouped}
            <button
              type="button"
              class="jedi-bucket-head btn-head"
              onclick={() => (collapsedGroups = { ...collapsedGroups, [`jproj:${grp.key}`]: !isCol })}
            >
              <Icon name={isCol ? "chevron-right" : "chevron-down"} size={13} />
              {#if grp.color}<span class="grp-dot" style="background:{grp.color}"></span>{/if}
              <strong>{grp.title}</strong>
              <span class="jedi-bucket-cnt tabular">{grp.items.length}</span>
            </button>
          {/if}
          {#if !isCol}
            {#each grp.items as item (item.uid)}
              {@const hasStep = projectHasWeeklyStep(item)}
              <div
                class="jedi-task-row"
                class:selected={store.selectedUid === item.uid}
                class:multi-selected={Boolean(selectedUids[item.uid])}
                role="button"
                tabindex="0"
                onclick={(e) => { if (e.ctrlKey || e.metaKey || e.shiftKey) { handleRowClick(e, item); } else { openJediRow(item.uid); } }}
                ondblclick={(e) => {
                  if (!platform.caps.multi_window) return;
                  if ((e.target as HTMLElement | null)?.closest("button, input, textarea, select, a")) return;
                  window.getSelection()?.removeAllRanges();
                  void api.openPopoutWindow("item", item.uid, item.title, false);
                }}
                onkeydown={(e) => e.key === "Enter" && e.target === e.currentTarget && openJediRow(item.uid)}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  store.contextMenu = { x: e.clientX, y: e.clientY, item };
                }}
              >
                <button
                  type="button"
                  class="ui-chk chk"
                  style="border-color: {prioColor(item.priority)};"
                  onclick={(e) => { e.stopPropagation(); void store.toggleComplete(item.uid); }}
                  aria-label={t("complete")}
                ></button>
                <div class="jedi-row-body">
                  <div class="jedi-row-title-line">
                    <span class="truncate">{#if item.is_green}<span class="jedi-green-dot on" style="display:inline-block;vertical-align:middle;margin-right:5px;"></span>{/if}{item.title}</span>
                    <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;">
                      {#if item.subtask_total > 0}
                        <span class="jedi-parent-crumb tabular">{item.subtask_done}/{item.subtask_total}</span>
                      {/if}
                      {#if !hasStep}
                        <span class="jedi-warn-badge">⚠️ {t("jediNoStepThisWeek")}</span>
                      {/if}
                    </div>
                  </div>
                </div>
                <div class="jedi-row-acts">
                  {@render jediPinnedActs(item)}
                  <button
                    type="button"
                    class="jedi-mini-act hover-show"
                    title={isEn() ? "Pause for 2 weeks" : "Поставить на паузу (2 нед)"}
                    onclick={async (e) => {
                      e.stopPropagation();
                      await api.setItemJediFlags({ uid: item.uid, deferUntilMs: Date.now() + 14 * 86_400_000 });
                      await store.refreshAfterMutation(item.uid);
                      store.showToast(isEn() ? "Paused for 2 weeks" : "Проект на паузе (2 нед)");
                    }}
                  >⏸</button>
                </div>
              </div>
            {:else}
              <div class="jedi-quiet-hint">{t("emptyTasks")}</div>
            {/each}
          {/if}
        </section>
      {:else}
        <section class="jedi-bucket"><div class="jedi-quiet-hint">{t("emptyTasks")}</div></section>
      {/each}

      {#if jediProjectsSplit.paused.length > 0}
        <section class="jedi-bucket">
          <button type="button" class="jedi-bucket-head btn-head" onclick={() => (jediPausedProjectsExpanded = !jediPausedProjectsExpanded)}>
            <Icon name={jediPausedProjectsExpanded ? "chevron-down" : "chevron-right"} size={13} />
            <strong>{t("jediPausedProjects")}</strong>
            <span class="jedi-bucket-cnt tabular">({jediProjectsSplit.paused.length})</span>
          </button>
          {#if jediPausedProjectsExpanded}
            {#each jediProjectsSplit.paused as item (item.uid)}
              <div
                class="jedi-task-row"
                class:selected={store.selectedUid === item.uid}
                class:multi-selected={Boolean(selectedUids[item.uid])}
                role="button"
                tabindex="0"
                onclick={(e) => { if (e.ctrlKey || e.metaKey || e.shiftKey) { handleRowClick(e, item); } else { openJediRow(item.uid); } }}
                ondblclick={(e) => {
                  if (!platform.caps.multi_window) return;
                  if ((e.target as HTMLElement | null)?.closest("button, input, textarea, select, a")) return;
                  window.getSelection()?.removeAllRanges();
                  void api.openPopoutWindow("item", item.uid, item.title, false);
                }}
                onkeydown={(e) => e.key === "Enter" && e.target === e.currentTarget && openJediRow(item.uid)}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  store.contextMenu = { x: e.clientX, y: e.clientY, item };
                }}
              >
                <span class="truncate jedi-row-body" style="color: var(--ink-muted);">⏸ {item.title}</span>
                <div class="jedi-row-acts">
                  {@render jediPinnedActs(item)}
                  <span class="jedi-bucket-cnt tabular">
                    {item.defer_until ? new Date(item.defer_until).toLocaleDateString(localeCode(), { day: "2-digit", month: "2-digit" }) : ""}
                  </span>
                  <button
                    type="button"
                    class="jedi-triage-btn"
                    onclick={async (e) => {
                      e.stopPropagation();
                      await api.setItemJediFlags({ uid: item.uid, clearDeferUntil: true });
                      await store.refreshAfterMutation(item.uid);
                    }}
                  >{t("jediResumeProject")}</button>
                </div>
              </div>
            {/each}
          {/if}
        </section>
      {/if}
    </div>
  {:else if jediLaterActive}
    <div class="jedi-monkey-scroll">
      {#each jediLaterGroups as grp (grp.key)}
        {@const isGrouped = store.viewPrefs.group_by !== "none"}
        {@const isCol = isGrouped && Boolean(collapsedGroups[`jlater:${grp.key}`])}
        <section class="jedi-bucket">
          {#if isGrouped}
            <button
              type="button"
              class="jedi-bucket-head btn-head"
              onclick={() => (collapsedGroups = { ...collapsedGroups, [`jlater:${grp.key}`]: !isCol })}
            >
              <Icon name={isCol ? "chevron-right" : "chevron-down"} size={13} />
              {#if grp.color}<span class="grp-dot" style="background:{grp.color}"></span>{/if}
              <strong>{grp.title}</strong>
              <span class="jedi-bucket-cnt tabular">{grp.items.length}</span>
            </button>
          {/if}
          {#if !isCol}
            {#each grp.items as item (item.uid)}
              {@const parentTitle = item.parent_uid ? jediTitleByUid.get(item.parent_uid) : null}
              <div
                class="jedi-task-row"
                class:selected={store.selectedUid === item.uid}
                class:multi-selected={Boolean(selectedUids[item.uid])}
                role="button"
                tabindex="0"
                onclick={(e) => { if (e.ctrlKey || e.metaKey || e.shiftKey) { handleRowClick(e, item); } else { openJediRow(item.uid); } }}
                ondblclick={(e) => {
                  if (!platform.caps.multi_window) return;
                  if ((e.target as HTMLElement | null)?.closest("button, input, textarea, select, a")) return;
                  window.getSelection()?.removeAllRanges();
                  void api.openPopoutWindow("item", item.uid, item.title, false);
                }}
                onkeydown={(e) => e.key === "Enter" && e.target === e.currentTarget && openJediRow(item.uid)}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  store.contextMenu = { x: e.clientX, y: e.clientY, item };
                }}
              >
                <button
                  type="button"
                  class="ui-chk chk"
                  style="border-color: {prioColor(item.priority)};"
                  onclick={(e) => { e.stopPropagation(); void store.toggleComplete(item.uid); }}
                  aria-label={t("complete")}
                ></button>
                <div class="jedi-row-body">
                  <div class="jedi-row-title-line">
                    <span class="truncate">{#if item.is_green}<span class="jedi-green-dot on" style="display:inline-block;vertical-align:middle;margin-right:5px;"></span>{/if}{item.title}</span>
                    <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;">
                      {#if parentTitle}
                        <span class="jedi-parent-crumb truncate">← {parentTitle}</span>
                      {/if}
                      {#if item.defer_until}
                        <span class="jedi-parent-crumb tabular">
                          {isEn() ? "Until" : "До"} {new Date(item.defer_until).toLocaleDateString(localeCode(), { day: "2-digit", month: "2-digit" })}
                        </span>
                      {/if}
                    </div>
                  </div>
                </div>
                <div class="jedi-row-acts">
                  {@render jediPinnedActs(item)}
                  <button
                    type="button"
                    class="jedi-mini-act"
                    onclick={(e) => void jediMoveBox(item.uid, "can_week", e)}
                  >{t("jediToWeek")}</button>
                  <button
                    type="button"
                    class="jedi-mini-act hover-show promote"
                    onclick={(e) => void jediMoveBox(item.uid, "must_today", e)}
                  >{t("jediPromoteToMust")}</button>
                </div>
              </div>
            {:else}
              <div class="jedi-quiet-hint">{isEn() ? "No deferred tasks right now." : "Отложенных задач сейчас нет."}</div>
            {/each}
          {/if}
        </section>
      {:else}
        <section class="jedi-bucket"><div class="jedi-quiet-hint">{isEn() ? "No deferred tasks right now." : "Отложенных задач сейчас нет."}</div></section>
      {/each}
    </div>
  {:else if isNoteListView && activeListObj && store.viewPrefs.group_by === "none"}
    <NoteFolderTree listUid={activeListObj.uid} items={sortedItems} />
  {:else if store.viewPrefs.view_mode === "kanban"}
    <div class="kanban-shell">
      <KanbanBoard items={sortedItems} {compactDrawerMode} {onOpenCompactDetail} />
      {#if store.hasMoreItems}
        <div class="load-more-wrap">
          <button class="load-more-btn" onclick={() => store.loadView(store.currentView, true)}>
            {t("loadMore")}
          </button>
        </div>
      {/if}
    </div>
  {:else}
    {#if isNoteListView && activeListObj}
      <div class="notes-grouped-bar">
        <button
          type="button"
          class="jedi-triage-btn"
          onclick={async () => {
            const created = await api.upsertItem({
              kind: "note",
              title: isEn() ? "Untitled note" : "Новая заметка",
              content: "",
              list_uid: activeListObj.uid,
              tags: [],
            });
            await store.refreshAfterMutation(created.uid);
          }}
        >+ {t("newNote")}</button>
        <button
          type="button"
          class="jedi-triage-btn"
          onclick={async () => {
            await store.saveViewPrefs({ group_by: "none" });
          }}
        >📁 {isEn() ? "Folders" : "Папки"}</button>
        <button
          type="button"
          class="jedi-triage-btn"
          onclick={() => store.openNoteImport(activeListObj.uid, null)}
        >↓ {t("importNotes")}</button>
      </div>
    {/if}
    <div
      class="virtual-scroll"
      class:has-bulk-bar={selectedCount > 0}
      style={selectedCount > 0 ? `--bulk-bar-h: ${bulkBarHeight}px;` : undefined}
      bind:this={scrollEl}
      bind:clientHeight={viewportHeight}
      onscroll={() => {
        scrollTop = scrollEl?.scrollTop ?? 0;
        if (revealedSwipeUid) closeRevealedSwipe();
      }}
      ontouchstart={onListTouchStart}
      ontouchmove={onListTouchMove}
      ontouchend={onListTouchEnd}
    >
      {#if pullDistance > 8}
        <div class="pull-sync-bar" style={`height:${Math.max(28, pullDistance)}px;`}>
          <Icon name="refresh" size={14} color="var(--accent-text)" />
          <span>{pullDistance >= 64 ? t("releaseToSync") : t("pullToRefresh")}</span>
        </div>
      {/if}
      {#if sortedItems.length === 0 && !store.loadingItems && !store.loadError}
        <div class="empty-state">{t("emptyTasks")}</div>
      {:else}
        <div class={useFlowLayout ? "flow-list" : "virtual-spacer"} style={useFlowLayout ? undefined : `height: ${flatRows.totalHeight}px;`}>
          {#if !useFlowLayout && store.viewPrefs.group_by !== "none" && flatRows.totalHeight > viewportHeight && scrollTop > 4}
            {@const stickyGrp = (() => {
              let last: (typeof flatRows.rows)[number] | null = null;
              for (const r of flatRows.rows) {
                if (r.kind === "group" && r.offsetTop <= scrollTop) last = r;
                if (r.offsetTop > scrollTop) break;
              }
              if (!last || last.kind !== "group") return null;
              if (scrollTop <= last.offsetTop + 6) return null;
              if (collapsedGroups[last.key.replace(/^grp:/, "")]) return null;
              return last;
            })()}
            {#if stickyGrp}
              <div
                class="group-row virtual-sticky-group"
                role="button"
                tabindex="0"
                onclick={() => toggleGroup(stickyGrp.key)}
                onkeydown={(e) => e.key === "Enter" && toggleGroup(stickyGrp.key)}
              >
                <span class="grp-left">
                  <span class="grp-arrow">
                    <Icon name={collapsedGroups[stickyGrp.key.replace(/^grp:/, "")] ? "chevron-right" : "chevron-down"} size={14} strokeWidth={2.2} />
                  </span>
                  {#if stickyGrp.color}<span class="grp-dot" style="background:{stickyGrp.color}"></span>{/if}
                  <span>{stickyGrp.title}</span>
                  <span class="grp-cnt tabular">{stickyGrp.count}</span>
                </span>
              </div>
            {/if}
          {/if}
          {#each useFlowLayout ? flatRows.rows : visibleRows as row (row.key)}
            {#if row.kind === "group"}
              {@const gState = groupCheckState(row.itemUids)}
              <div
                class="group-row"
                class:drag-over-group={dragOverGroupKey === row.key}
                data-group-key={row.key}
                role="button"
                tabindex="0"
                style={useFlowLayout ? undefined : `top: ${row.offsetTop}px; height: ${row.height}px;`}
                ondragover={(e) => {
                  if (dragItemUid && row.groupMeta) {
                    e.preventDefault();
                    dragOverGroupKey = row.key;
                  }
                }}
                ondragleave={() => {
                  if (dragOverGroupKey === row.key) dragOverGroupKey = null;
                }}
                ondrop={(e) => void handleTaskDropOnGroup(row.groupMeta, e)}
                onmousedown={(e) => {
                  if (e.shiftKey) e.preventDefault();
                }}
                onclick={() => toggleGroup(row.key)}
                onkeydown={(e) => e.key === "Enter" && toggleGroup(row.key)}
              >
                <span class="grp-left">
                  <button
                    type="button"
                    role="checkbox"
                    aria-checked={gState === "all" ? "true" : gState === "partial" ? "mixed" : "false"}
                    class="ui-chk grp-chk"
                    class:checked={gState === "all"}
                    class:partial={gState === "partial"}
                    onclick={(e) => toggleGroupSelection(row.itemUids, e)}
                    title={isEn() ? "Select all tasks in group" : "Выбрать все задачи группы"}
                  >
                    {#if gState === "all"}
                      <Icon name="check" size={11} strokeWidth={2.8} color="var(--accent-text)" />
                    {:else if gState === "partial"}
                      <span class="chk-dash"></span>
                    {/if}
                  </button>
                  <span class="grp-arrow">
                    <Icon name={collapsedGroups[row.key.replace(/^grp:/, "")] ? "chevron-right" : "chevron-down"} size={17} strokeWidth={2.1} />
                  </span>
                  {#if row.color}
                    <span class="grp-dot" style="background: {row.color}"></span>
                  {/if}
                  <span class="grp-title">{row.title}</span>
                  <span class="grp-cnt tabular">{row.count}</span>
                </span>
                {#if row.groupMeta}
                  <button
                    type="button"
                    class="grp-add-btn"
                    onclick={(e) => row.groupMeta && startAddInGroup(row.groupMeta, e)}
                    title={isEn() ? `Add task to "${row.title}"` : `Добавить задачу в «${row.title}»`}
                    aria-label={isEn() ? `Add task to "${row.title}"` : `Добавить задачу в «${row.title}»`}
                  >
                    <Icon name="plus" size={13} />
                  </button>
                {/if}
              </div>
            {:else}
              {@const item = row.item}
              {@const due = formatDueBadge(item.due_at, item.all_day, item.status)}
              {@const isMultiSel = Boolean(selectedUids[item.uid])}
              {@const isRevealed = revealedSwipeUid === item.uid}
              {@const activeSide = swipeUid === item.uid && Math.abs(swipeDx) > 16 ? (swipeDx > 0 ? "right" : "left") : isRevealed ? revealedSwipeSide : null}
              {@const revealWidthRight = swipeRightActions.length * 52 + 16}
              {@const revealWidthLeft = swipeLeftActions.length * 52 + 16}
              {@const effectiveDx = swipeUid === item.uid ? swipeDx : isRevealed ? (revealedSwipeSide === "right" ? revealWidthRight : -revealWidthLeft) : 0}
              <div
                class="task-row-swipe-wrap"
                class:is-flow={useFlowLayout}
                style={useFlowLayout ? undefined : `position: absolute; top: ${row.offsetTop}px; left: 0; right: 0; height: ${row.height}px;`}
              >
                {#if activeSide === "right" && swipeRightActions.length > 0}
                  <div class="swipe-tray left">
                    {#each swipeRightActions as actId, si (actId)}
                      {@const meta = SWIPE_META[actId]}
                      <button
                        type="button"
                        class="swipe-circle-btn"
                        class:armed={swipeUid === item.uid && swipeStageIdx === si}
                        class:deep-armed={swipeUid === item.uid && swipeDeepArmed && si === swipeRightActions.length - 1}
                        style="background: {meta.bg};"
                        aria-label={isEn() ? meta.labelEn : meta.labelRu}
                        onclick={(e) => void executeSwipeAction(actId, item, e)}
                      >
                        <Icon name={meta.icon} size={17} color="#ffffff" />
                      </button>
                    {/each}
                  </div>
                {:else if activeSide === "left" && swipeLeftActions.length > 0}
                  <div class="swipe-tray right">
                    {#each swipeLeftActions as actId, si (actId)}
                      {@const meta = SWIPE_META[actId]}
                      <button
                        type="button"
                        class="swipe-circle-btn"
                        class:armed={swipeUid === item.uid && swipeStageIdx === si}
                        class:deep-armed={swipeUid === item.uid && swipeDeepArmed && si === swipeLeftActions.length - 1}
                        style="background: {meta.bg};"
                        aria-label={isEn() ? meta.labelEn : meta.labelRu}
                        onclick={(e) => void executeSwipeAction(actId, item, e)}
                      >
                        <Icon name={meta.icon} size={17} color="#ffffff" />
                      </button>
                    {/each}
                  </div>
                {/if}
              <div
                class="task-row"
                class:selected={store.selectedUid === item.uid}
                class:ai-highlight={store.highlightedItemUid === item.uid}
                class:multi-selected={isMultiSel}
                class:completed={item.status === "completed"}
                class:cancelled={item.status === "cancelled"}
                class:is-subtask={row.depth > 0}
                class:is-overdue={due.overdue && item.status === "open"}
                class:swiping-active={swipeUid === item.uid}
                class:touch-drag-source={dragItemUid === item.uid}
                class:drag-over-before={dragOverItemUid === item.uid && dragDropMode === "before"}
                class:drag-over-after={dragOverItemUid === item.uid && dragDropMode === "after"}
                class:drag-over-inside={dragOverItemUid === item.uid && dragDropMode === "inside"}
                data-item-uid={item.uid}
                draggable={!platform.caps.is_mobile}
                ondragstart={(e) => {
                  dragItemUid = item.uid;
                  e.dataTransfer?.setData("text/x-ticklite-uid", item.uid);
                  if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
                }}
                ondragover={(e) => {
                  if (!dragItemUid || dragItemUid === item.uid) return;
                  e.preventDefault();
                  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
                  const relY = (e.clientY - r.top) / Math.max(1, r.height);
                  dragOverItemUid = item.uid;
                  dragDropMode = relY < 0.28 ? "before" : relY > 0.72 ? "after" : "inside";
                }}
                ondragleave={() => {
                  if (dragOverItemUid === item.uid) {
                    dragOverItemUid = null;
                    dragDropMode = null;
                  }
                }}
                ondrop={(e) => void handleTaskDropOnRow(item, e)}
                ondragend={() => {
                  dragItemUid = null;
                  dragOverItemUid = null;
                  dragDropMode = null;
                  dragOverGroupKey = null;
                }}
                style="{useFlowLayout ? '' : `height: ${row.height}px;`} padding-left: {10 + row.depth * 22}px;{effectiveDx ? ` transform: translateX(${effectiveDx}px);` : ''}"
                role="button"
                tabindex="0"
                use:swipeRow={item}
                onmousedown={(e) => {
                  if (e.shiftKey) e.preventDefault();
                }}
                onclick={(e) => {
                  if (revealedSwipeUid === item.uid) {
                    closeRevealedSwipe();
                    return;
                  }
                  handleRowClick(e, item);
                }}
                ondblclick={(e) => {
                  if (!platform.caps.multi_window) return;
                  const target = e.target as HTMLElement | null;
                  if (target?.closest("button, input, textarea, select, a")) return;
                  window.getSelection()?.removeAllRanges();
                  void api.openPopoutWindow("item", item.uid, item.title, false);
                }}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  const bulkUids = selectedUids[item.uid] && selectedCount > 1 ? selectedList : undefined;
                  store.contextMenu = { x: e.clientX, y: e.clientY, item, bulkUids };
                }}
                onkeydown={(e) => e.key === "Enter" && store.selectItem(item.uid)}
              >
                {#if row.depth > 0}
                  <span class="tree-guide" style="left: {10 + (row.depth - 1) * 22 + 8}px;"></span>
                {/if}
                <span class="sub-chev-slot">
                  {#if row.hasTreeChildren}
                    <button
                      type="button"
                      class="sub-chev-btn"
                      class:collapsed={Boolean(collapsedParents[item.uid])}
                      onclick={(e) => toggleParentCollapse(item.uid, e)}
                      title={collapsedParents[item.uid] ? (isEn() ? "Expand subtasks" : "Развернуть подзадачи") : (isEn() ? "Collapse subtasks" : "Свернуть подзадачи")}
                    >
                      <Icon name="chevron-down" size={17} strokeWidth={2.1} />
                    </button>
                  {/if}
                </span>
                {#if item.kind === "note"}
                  {#if !isNoteOnlyView}
                    <span class="note-chk-spacer" title={isEn() ? "Note" : "Заметка"}>
                      <Icon name="note" size={14} color="var(--accent-text)" />
                    </span>
                  {/if}
                {:else}
                  <button
                    type="button"
                    class="ui-chk chk"
                    class:checked={item.status === "completed"}
                    style="border-color: {item.status === 'completed' ? 'var(--chk-done-border)' : prioColor(item.priority)};"
                    onclick={(e) => {
                      e.stopPropagation();
                      store.toggleComplete(item.uid);
                    }}
                    title={isEn() ? "Complete (Ctrl+M)" : "Завершить (Ctrl+M)"}
                  >
                    {#if item.status === "completed"}
                      <svg class="tl-chk-svg" viewBox="0 0 16 16" aria-hidden="true">
                        <path d="M3.2 8.4L6.4 11.6L12.8 4.8" />
                      </svg>
                    {:else if item.status === "cancelled"}
                      <Icon name="ban" size={11} />
                    {/if}
                  </button>
                {/if}

                <div class="row-main">
                  <div class="row-title">
                    {#if item.pinned}<span class="pin"><Icon name="pin" size={12} color="var(--accent-text)" /></span>{/if}
                    {#if item.ai_protected}<span class="pin" title={isEn() ? "Protected by AI shield" : "Защищено щитом AI"}><Icon name="shield" size={11} color="var(--accent-text)" /></span>{/if}
                    {#if item.kind !== "note" && item.is_green}<span class="pin" title={t("jediGreenToggle")}><span class="jedi-green-dot on"></span></span>{/if}
                    <span class="title-text" class:note-clamp={item.kind === "note"}>{item.title}</span>
                  </div>
                  {#if store.viewPrefs.show_details || !platform.caps.is_desktop}
                    <div class="row-meta tabular">
                      {#if item.list_name}
                        <button
                          type="button"
                          class="meta-list meta-btn"
                          onclick={(e) => {
                            e.stopPropagation();
                            if (suppressNextRowClickUid === item.uid) {
                              suppressNextRowClickUid = null;
                              return;
                            }
                            metaPicker = { mode: "list", item, x: e.clientX, y: e.clientY };
                          }}
                          title={isEn() ? "Move to another list" : "Переместить в другой список"}
                        >
                          {item.list_name}
                        </button>
                      {/if}
                      {#if due.text}
                        <span class="meta-due" class:overdue={due.overdue}>{due.text}</span>
                      {/if}
                      {#if (item.kind === "note" || store.currentView.kind === "notes" || store.viewPrefs.sort_by === "created_at") && item.created_at}
                        <span class="meta-created tabular" title={isEn() ? "Created date" : "Дата создания"}>{isEn() ? "Cr:" : "Созд:"} {formatCreatedShort(item.created_at)}</span>
                      {/if}
                      {#if item.repeat_rrule}
                        <span class="meta-repeat"><Icon name="repeat" size={11} /></span>
                      {/if}
                      {#if item.subtask_total > 0}
                        <span class="meta-chk"><Icon name="subtask" size={11} /> {item.subtask_done}/{item.subtask_total}</span>
                      {/if}
                      {#if subtaskFallbackAncestors[item.uid]}
                        <span class="meta-via" title={isEn() ? `Subtask via: ${subtaskFallbackAncestors[item.uid]}` : `Подзадача внутри: ${subtaskFallbackAncestors[item.uid]}`}>
                          ↳ {subtaskFallbackAncestors[item.uid]}
                        </span>
                      {/if}
                      {#if jediProjectsActive && !projectHasWeeklyStep(item)}
                        <span class="jedi-warn-badge">⚠️ {t("jediNoStepThisWeek")}</span>
                      {/if}
                      {#if item.checklist_total > 0}
                        <span class="meta-chk"><Icon name="check-square" size={11} /> {item.checklist_done}/{item.checklist_total}</span>
                      {/if}
                      {#if item.attachment_count > 0}
                        <span class="meta-att"><Icon name="paperclip" size={11} /> {item.attachment_count}</span>
                      {/if}
                      {#each item.tags.slice(0, 3) as tg}
                        <button
                          type="button"
                          class="meta-tag meta-btn"
                          onclick={(e) => {
                            e.stopPropagation();
                            if (suppressNextRowClickUid === item.uid) {
                              suppressNextRowClickUid = null;
                              return;
                            }
                            metaPicker = { mode: "tag", item, x: e.clientX, y: e.clientY };
                          }}
                          title={isEn() ? "Edit tags" : "Изменить метки"}
                        >
                          #{tg}
                        </button>
                      {/each}
                    </div>
                  {/if}
                </div>

                {#if pinnedActions.length > 0}
                  <div class="row-actions" role="presentation" onclick={(e) => e.stopPropagation()}>
                    {#each pinnedActions as qa (qa.id)}
                      <button
                        class="qa-hover-btn"
                        onclick={(e) => {
                          e.stopPropagation();
                          runQuickAction(qa.id, item, e);
                        }}
                        title={qa.label}
                      >
                        <Icon name={qa.icon} size={21} strokeWidth={1.6} color={qa.color ?? "currentColor"} />
                      </button>
                    {/each}
                  </div>
                {/if}
              </div>
              </div>
            {/if}
          {/each}
        </div>
      {/if}

      {#if store.currentView.kind === "today" && activeHabits.length > 0}
        <div class="today-habits">
          <div class="today-habits-head-row">
            <button type="button" class="today-habits-head" onclick={() => (habitsCollapsed = !habitsCollapsed)}>
              <Icon name={habitsCollapsed ? "chevron-right" : "chevron-down"} size={12} />
              <span>{t("todayHabit")}</span>
              <span class="grp-cnt tabular">{activeHabits.length}</span>
            </button>
            <div class="th-head-acts">
              <button type="button" class="th-icon-btn" onclick={openHabitCreate} title={isEn() ? "Create habit" : "Создать привычку"}>
                <Icon name="plus" size={13} />
              </button>
              <button
                type="button"
                class="th-icon-btn"
                onclick={() => {
                  store.activeTab = "habits";
                  void store.refreshHabits();
                }}
                title={isEn() ? "Open Habits tab" : "Открыть раздел «Привычки»"}
              >
                <Icon name="external-link" size={12} />
              </button>
            </div>
          </div>
          {#if !habitsCollapsed}
            <div class="today-habits-list">
              {#each activeHabits as h (h.uid)}
                {@const hColor = h.color || "var(--accent-solid)"}
                <div
                  class="habit-mini-row"
                  class:done={h.checked_today}
                  role="button"
                  tabindex="0"
                  onclick={async () => {
                    const wasDone = h.checked_today;
                    store.habits = await api.toggleHabitToday(h.uid);
                    if (!wasDone) store.playDoneSound();
                    await store.notifyMutated({ habits: true, sidebar: false, sync: true });
                  }}
                  oncontextmenu={(e) => openHabitCtxMenu(e, h)}
                  onkeydown={async (e) => {
                    if (e.key === "Enter") {
                      const wasDone = h.checked_today;
                      store.habits = await api.toggleHabitToday(h.uid);
                      if (!wasDone) store.playDoneSound();
                      await store.notifyMutated({ habits: true, sidebar: false, sync: true });
                    }
                  }}
                >
                  <button
                    type="button"
                    class="ui-chk habit-chk-mini"
                    class:checked={h.checked_today}
                    style="border-color: {h.checked_today ? hColor : h.color || 'var(--ok)'}; {h.checked_today ? `background: ${hColor};` : ''}"
                    onclick={async (e) => {
                      e.stopPropagation();
                      const wasDone = h.checked_today;
                      store.habits = await api.toggleHabitToday(h.uid);
                      if (!wasDone) store.playDoneSound();
                      await store.notifyMutated({ habits: true, sidebar: false, sync: true });
                    }}
                    title={isEn() ? "Check in today" : "Отметить за сегодня"}
                  >
                    {#if h.checked_today}<Icon name="check" size={11} strokeWidth={2.8} color="#fff" />{/if}
                  </button>
                  <span class="habit-mini-title truncate">{h.name}</span>
                  <div class="habit-row-right" role="presentation" onclick={(e) => e.stopPropagation()}>
                    {#if h.goal > 1}
                      <div class="habit-stepper tabular">
                        <button type="button" class="hs-btn" onclick={(e) => void stepHabitValue(h, -1, e)} title={isEn() ? "Decrease" : "Уменьшить"}>−</button>
                        <span class="hs-val">{h.today_value}/{h.goal}</span>
                        <button type="button" class="hs-btn" onclick={(e) => void stepHabitValue(h, 1, e)} title={isEn() ? "Add +1" : "Добавить +1"}>+</button>
                      </div>
                    {:else}
                      <span class="habit-cnt tabular">{h.today_value}/{h.goal}</span>
                    {/if}
                    <div class="habit-hover-acts">
                      <button type="button" class="th-icon-btn" onclick={(e) => openHabitJournal(h, e)} title={isEn() ? "Daily journal" : "Дневник дня"}>
                        <Icon name="book-open" size={12} />
                      </button>
                      <button type="button" class="th-icon-btn" onclick={(e) => openHabitEdit(h, e)} title={isEn() ? "Edit habit" : "Редактировать привычку"}>
                        <Icon name="edit" size={12} />
                      </button>
                      <button type="button" class="th-icon-btn" onclick={(e) => openHabitCtxMenu(e, h)} title={isEn() ? "More actions" : "Ещё действия"}>
                        <Icon name="more-horizontal" size={12} />
                      </button>
                    </div>
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {/if}

      {#if store.hasMoreItems}
        <div class="load-more-wrap">
          <button class="load-more-btn" onclick={() => store.loadView(store.currentView, true)}>
            {t("loadMore")}
          </button>
        </div>
      {/if}
    </div>
  {/if}

  {#if selectedCount > 0}
    <div
      class="bulk-bar hairline-panel"
      role="region"
      aria-label={isEn() ? "Bulk actions" : "Массовые действия"}
      bind:clientHeight={bulkBarHeight}
      style={`--bulk-bar-h: ${bulkBarHeight}px;`}
      onclick={(e) => e.stopPropagation()}
    >
      <div class="bulk-bar-head">
        <span class="bulk-cnt tabular">
          {isEn() ? "Selected:" : "Выбрано:"} {selectedCount}
          {#if selectionScopeLabel}
            <span style="opacity:0.75;font-weight:500;"> · {selectionScopeLabel}</span>
          {/if}
        </span>
        <button type="button" class="bulk-head-btn" onclick={selectAllInCurrentView} title={isEn() ? "Select all in view (Ctrl+A)" : "Выделить все в списке (Ctrl+A)"}>
          <Icon name="check-square" size={15} /> {selectionScopeLabel ? (isEn() ? `All sections (${allVisibleUids().length})` : `Все разделы (${allVisibleUids().length})`) : (isEn() ? "All" : "Все")}
        </button>
        <button type="button" class="bulk-head-btn clear-btn" onclick={() => { selectedUids = {}; selectionScopeLabel = null; bulkSubMode = "none"; bulkAiMenuOpen = false; }} aria-label={isEn() ? "Clear selection" : "Снять выделение"} title={isEn() ? "Clear selection (Esc)" : "Снять выделение (Esc)"}>
          <Icon name="close" size={16} />
        </button>
      </div>
      <div class="bulk-bar-actions">
        {#if store.appPrefs.enabled_modules.ai_agent}
          <div class="bulk-pop-wrap">
            <button type="button" onclick={() => (bulkAiMenuOpen = !bulkAiMenuOpen)} title={isEn() ? "Bulk AI actions on selected tasks" : "Массовые AI-действия по выбранным"}>
              <Icon name="sparkles" size={15} color="var(--accent-text)" /> <span>{isEn() ? "AI" : "ИИ"}</span>
            </button>
            {#if bulkAiMenuOpen}
              <div class="bulk-pop hairline-panel" style="min-width:230px;" use:viewportClamp use:popoverScope={{ id: "bulk-ai-pop", open: bulkAiMenuOpen, close: () => (bulkAiMenuOpen = false) }}>
                <button type="button" onclick={() => openBulkAiAction("simplify3")}>{isEn() ? "Simplify step (3 options)" : "Упростить шаг (3 варианта)"}</button>
                <button type="button" onclick={() => openBulkAiAction("triage")}>{isEn() ? "Sort into Jedi boxes" : "Разложить по коробкам"}</button>
                <button type="button" onclick={() => openBulkAiAction("split")}>{isEn() ? "Split into steps / subtasks" : "Разбить на подзадачи / чек-лист"}</button>
                <button type="button" onclick={() => openBulkAiAction("custom")}>{isEn() ? `Custom prompt (${Math.min(selectedCount, 15)})` : `Свой запрос по выбранным (${Math.min(selectedCount, 15)})`}</button>
              </div>
            {/if}
          </div>
        {/if}
        <button type="button" onclick={() => { const d = new Date(); d.setHours(0, 0, 0, 0); void runBulk("set_due", { due_at: d.toISOString(), all_day: true }); }} title={isEn() ? "Set for today" : "На сегодня"}>
          <Icon name="sun" size={16} /> <span>{isEn() ? "Today" : "Сегодня"}</span>
        </button>
        <button type="button" onclick={() => { const d = new Date(); d.setDate(d.getDate() + 1); d.setHours(0, 0, 0, 0); void runBulk("set_due", { due_at: d.toISOString(), all_day: true }); }} title={isEn() ? "Set for tomorrow" : "На завтра"}>
          <Icon name="sunrise" size={16} /> <span>{isEn() ? "Tomorrow" : "Завтра"}</span>
        </button>
        <button type="button" onclick={() => void runBulk("set_due", { due_at: null, all_day: false })} title={isEn() ? "Clear date" : "Убрать дату"}>
          <Icon name="ban" size={16} /> <span>{isEn() ? "No date" : "Без даты"}</span>
        </button>
        <button type="button" onclick={() => void runBulk("set_priority", { priority: "high" })} title={isEn() ? "High priority" : "Высокий приоритет"}>
          <Icon name="flag" size={16} color="var(--danger)" filled={true} /> <span>{isEn() ? "High" : "Важно"}</span>
        </button>
        <div class="bulk-pop-wrap">
          <button type="button" onclick={() => (bulkSubMode = bulkSubMode === "move" ? "none" : "move")}>
            <Icon name="folder" size={16} /> <span>{isEn() ? "List" : "Список"}</span>
          </button>
          {#if bulkSubMode === "move"}
            <div class="bulk-pop hairline-panel" use:viewportClamp use:popoverScope={{ id: "bulk-move-pop", open: bulkSubMode === "move", close: () => (bulkSubMode = "none") }}>
              {#each store.sidebar?.lists ?? [] as lst (lst.uid)}
                <button type="button" onclick={() => void runBulk("move_list", { list_uid: lst.uid })}>{lst.name}</button>
              {/each}
            </div>
          {/if}
        </div>
        <div class="bulk-pop-wrap">
          <button type="button" onclick={() => (bulkSubMode = bulkSubMode === "tag" ? "none" : "tag")}>
            <Icon name="tag" size={16} /> <span>{isEn() ? "Tag" : "Метка"}</span>
          </button>
          {#if bulkSubMode === "tag"}
            <div class="bulk-pop hairline-panel" use:viewportClamp use:popoverScope={{ id: "bulk-tag-pop", open: bulkSubMode === "tag", close: () => (bulkSubMode = "none") }}>
              {#each store.sidebar?.tags ?? [] as tg (tg.uid)}
                <button type="button" onclick={() => void runBulk("add_tag", { tag: tg.label })}>#{tg.label}</button>
              {/each}
            </div>
          {/if}
        </div>
        <button type="button" class="ok" onclick={() => void runBulk("complete")} title={isEn() ? "Complete selected" : "Завершить выбранные"}>
          <Icon name="check" size={16} /> <span>{isEn() ? "Complete" : "Завершить"}</span>
        </button>
        <button type="button" class="danger" onclick={() => void runBulk("trash")} title={isEn() ? "Move to Trash" : "В корзину"}>
          <Icon name="trash" size={16} /> <span>{isEn() ? "Delete" : "Удалить"}</span>
        </button>
      </div>
    </div>
  {/if}

  {#if metaPicker}
    <InlineMetaPicker
      open={true}
      mode={metaPicker.mode}
      anchorX={metaPicker.x}
      anchorY={metaPicker.y}
      itemUid={metaPicker.item.uid}
      currentListUid={metaPicker.item.list_uid}
      currentTags={metaPicker.item.tags}
      onClose={() => (metaPicker = null)}
    />
  {/if}
  {#if habitCtx}
    <div
      class="habit-ctx-backdrop"
      role="presentation"
      onclick={() => (habitCtx = null)}
      oncontextmenu={(e) => {
        e.preventDefault();
        habitCtx = null;
      }}
    >
      <div
        class="habit-ctx hairline-panel"
        style="left: {habitCtx.x}px; top: {habitCtx.y}px;"
        onclick={(e) => e.stopPropagation()}
      >
        <div class="hc-title truncate">{habitCtx.habit.icon || "✨"} {habitCtx.habit.name}</div>
        <button type="button" onclick={async () => { const h = habitCtx!.habit; habitCtx = null; await stepHabitValue(h, 1); }}>
          <Icon name="plus" size={13} /> <span>{isEn() ? "+1 step today" : "+1 шаг за сегодня"}</span>
        </button>
        {#if habitCtx.habit.today_value > 0}
          <button type="button" onclick={async () => { const h = habitCtx!.habit; habitCtx = null; await stepHabitValue(h, -1); }}>
            <span>−</span> <span>{isEn() ? "−1 step" : "−1 шаг"}</span>
          </button>
          <button type="button" onclick={() => void resetHabitToday(habitCtx!.habit)}>
            <Icon name="refresh" size={12} /> <span>{isEn() ? "Reset today" : "Сбросить за сегодня"}</span>
          </button>
        {/if}
        <div class="hc-sep"></div>
        <button type="button" onclick={() => openHabitJournal(habitCtx!.habit)}>
          <Icon name="book-open" size={13} /> <span>{isEn() ? "Note / daily journal" : "Заметка / дневник дня"}</span>
        </button>
        <button type="button" onclick={() => openHabitEdit(habitCtx!.habit)}>
          <Icon name="edit" size={13} /> <span>{isEn() ? "Edit habit" : "Редактировать привычку"}</span>
        </button>
        <button
          type="button"
          onclick={() => {
            habitCtx = null;
            store.activeTab = "habits";
            void store.refreshHabits();
          }}
        >
          <Icon name="calendar" size={13} /> <span>{isEn() ? "Open habits calendar" : "Открыть календарь привычек"}</span>
        </button>
        <div class="hc-sep"></div>
        <button
          type="button"
          onclick={async () => {
            const h = habitCtx!.habit;
            habitCtx = null;
            await api.archiveHabit(h.uid, true);
            await store.notifyMutated({ habits: true, sidebar: false, sync: true });
            store.showToast(isEn() ? `Habit "${h.name}" archived` : `Привычка «${h.name}» перенесена в архив`);
          }}
        >
          <Icon name="archive" size={13} /> <span>{isEn() ? "Archive" : "Архивировать"}</span>
        </button>
        <button
          type="button"
          class="danger"
          onclick={async () => {
            const h = habitCtx!.habit;
            habitCtx = null;
            await api.deleteHabit(h.uid);
            await store.notifyMutated({ habits: true, sidebar: false, sync: true });
            store.showToast(isEn() ? `Habit "${h.name}" deleted` : `Привычка «${h.name}» удалена`);
          }}
        >
          <Icon name="trash" size={13} color="var(--danger)" /> <span>{isEn() ? "Delete" : "Удалить"}</span>
        </button>
      </div>
    </div>
  {/if}

  <HabitQuickModals
    bind:editorOpen={habitEditorOpen}
    {editingHabit}
    bind:journalOpen={habitJournalOpen}
    {journalHabit}
  />

  {#if jediRadishItem}
    <div class="jedi-ov-backdrop" role="presentation" onclick={() => (jediRadishItem = null)}>
      <div
        class="jedi-ov-modal hairline-panel"
        role="dialog"
        tabindex="-1"
        onclick={(e) => e.stopPropagation()}
        onkeydown={(e) => e.key === "Escape" && (jediRadishItem = null)}
      >
        <div class="jedi-bucket-head">
          <strong>✎ {t("jediRadishBtn")}</strong>
          <button type="button" class="jedi-mini-act" onclick={() => (jediRadishItem = null)}><Icon name="close" size={14} /></button>
        </div>
        <div class="jedi-orig-title">
          <span class="jedi-quiet-hint">{isEn() ? "Original task:" : "Исходная задача:"}</span>
          <strong>{jediRadishItem.title}</strong>
        </div>
        <input
          class="jedi-radish-inp"
          type="text"
          bind:value={jediRadishDraft}
          placeholder={isEn() ? "e.g. call, open file, jot 3 bullets…" : "Например: позвонить, открыть файл, написать 3 тезиса…"}
          autofocus
        />
        <label class="jedi-radish-chk">
          <input
            type="checkbox"
            checked={jediRadishBracketMode}
            onchange={(e) => {
              const checked = (e.currentTarget as HTMLInputElement).checked;
              jediRadishBracketMode = checked;
              if (checked && !jediRadishGoal.trim() && jediRadishItem) {
                jediRadishGoal = jediRadishItem.title;
              }
            }}
          />
          <span>{t("jediRadishBracket")}</span>
        </label>
        {#if jediRadishBracketMode}
          <input class="jedi-radish-inp" type="text" bind:value={jediRadishGoal} placeholder={isEn() ? "Goal in brackets..." : "Конечная цель в скобках..."} />
        {/if}
        {#if jediRadishDraft.trim().length >= 3 && jediRadishOverlaps.length > 0}
          <div class="jedi-overlap-warn">{t("jediRadishOverlap")} {jediRadishOverlaps.join(", ")}</div>
        {/if}
        <div class="jedi-ov-acts">
          {#if jediAiReady}
            <button type="button" class="jedi-triage-btn" onclick={() => askAiRadish(jediRadishItem!)}>{t("jediRadishAi3")}</button>
          {/if}
          <button type="button" class="jedi-triage-btn pri" disabled={!jediRadishDraft.trim()} onclick={() => void saveJediRadish()}>{t("jediRadishReplace")}</button>
        </div>
      </div>
    </div>
  {/if}

  {#if jediPick3Open}
    <div class="jedi-ov-backdrop" role="presentation" onclick={() => (jediPick3Open = false)}>
      <div
        class="jedi-ov-modal hairline-panel"
        role="dialog"
        tabindex="-1"
        onclick={(e) => e.stopPropagation()}
        onkeydown={(e) => e.key === "Escape" && (jediPick3Open = false)}
      >
        <div class="jedi-bucket-head">
          <strong>{isEn() ? `Pick up to ${jediMustLimit} main tasks` : `Выберите до ${jediMustLimit} главных дел`}</strong>
          <button type="button" class="jedi-mini-act" onclick={() => (jediPick3Open = false)}><Icon name="close" size={14} /></button>
        </div>
        <div class="jedi-quiet-hint">
          {isEn()
            ? "Unchecked items will calmly move to This Week (nothing is deleted)."
            : "Неотмеченные дела спокойно переедут в «На этой неделе» (ничего не удалится)."}
        </div>
        <div class="jedi-pick3-list">
          {#each jediPick3Pool as it (it.uid)}
            {@const pTitle = it.parent_uid ? jediTitleByUid.get(it.parent_uid) : null}
            <label class="jedi-pick3-row">
              <input
                type="checkbox"
                checked={Boolean(jediPick3Selected[it.uid])}
                onchange={(e) => {
                  const ch = (e.currentTarget as HTMLInputElement).checked;
                  jediPick3Selected = { ...jediPick3Selected, [it.uid]: ch };
                }}
              />
              <span style="display:flex;flex-direction:column;min-width:0;flex:1;">
                <span class="truncate">{#if it.is_green}<span class="jedi-green-dot on" style="display:inline-block;vertical-align:middle;margin-right:5px;"></span>{/if}{it.title}</span>
                {#if pTitle}<span class="jedi-parent-crumb truncate">← {pTitle}</span>{/if}
              </span>
            </label>
          {/each}
        </div>
        <div class="jedi-ov-acts">
          <button type="button" class="jedi-triage-btn" onclick={() => (jediPick3Open = false)}>{t("cancel")}</button>
          <button type="button" class="jedi-triage-btn pri" onclick={() => void applyPick3Selection()}>
            {isEn()
              ? `Keep ${Object.values(jediPick3Selected).filter(Boolean).length}, move rest`
              : `Оставить ${Object.values(jediPick3Selected).filter(Boolean).length}, остальное на неделю`}
          </button>
        </div>
      </div>
    </div>
  {/if}

  {#if jediTriageOpen && jediBuckets.tails.length > 0}
    {@const cur = jediBuckets.tails[Math.min(jediTriageIdx, jediBuckets.tails.length - 1)]}
    <div class="jedi-ov-backdrop" role="presentation" onclick={() => (jediTriageOpen = false)}>
      <div
        class="jedi-ov-modal hairline-panel"
        role="dialog"
        tabindex="-1"
        onclick={(e) => e.stopPropagation()}
        onkeydown={(e) => e.key === "Escape" && (jediTriageOpen = false)}
      >
        <div class="jedi-bucket-head">
          <strong>{t("jediReviewOneByOne")} ({Math.min(jediTriageIdx + 1, jediBuckets.tails.length)} / {jediBuckets.tails.length})</strong>
          <button type="button" class="jedi-mini-act" onclick={() => (jediTriageOpen = false)}><Icon name="close" size={14} /></button>
        </div>
        <div class="jedi-triage-card">{cur.title}</div>
        <div class="jedi-ov-acts wrap">
          <button type="button" class="jedi-triage-btn" onclick={() => openJediRadish(cur)}>✎ {t("jediRadishBtn")}</button>
          <button type="button" class="jedi-triage-btn" onclick={async () => { await jediMoveBox(cur.uid, "must_today"); if (jediBuckets.tails.length <= 1) jediTriageOpen = false; }}>{t("jediToMust")}</button>
          <button type="button" class="jedi-triage-btn" onclick={async () => { await jediMoveBox(cur.uid, "can_week"); if (jediBuckets.tails.length <= 1) jediTriageOpen = false; }}>{t("jediToWeek")}</button>
          <button type="button" class="jedi-triage-btn" onclick={async () => { await jediMoveToIncubator(cur.uid); if (jediBuckets.tails.length <= 1) jediTriageOpen = false; }}>{t("jediToIncubator")}</button>
          <button type="button" class="jedi-triage-btn" onclick={async () => { await jediForgiveTask(cur.uid); if (jediBuckets.tails.length <= 1) jediTriageOpen = false; }}>{t("jediForgiveWontDo")}</button>
        </div>
      </div>
    </div>
  {/if}

  {#if store.appPrefs.mobile_quick_add_bar !== false && selectedCount === 0}
  <button
    type="button"
    class="mobile-fab"
    onclick={() => store.openMobileQuickAdd()}
    aria-label={t("add")}
    title={t("add")}
  >
    <Icon name="plus" size={26} strokeWidth={2.4} color="#FFFFFF" />
  </button>
  {/if}

  {#if store.mobileQuickAddOpen}
    <div class="mqa-scrim" role="presentation" onclick={() => store.closeMobileQuickAdd()}></div>
    <form class="mqa-sheet" onsubmit={submitQuickAdd}>
      <div class="mqa-handle" aria-hidden="true"></div>
      {#if quickAddError}
        <div class="load-err-banner qa-err-banner" role="alert" style="margin:0 0 8px;">
          <span>{isEn() ? `Save failed (draft kept): ${quickAddError}` : `Ошибка сохранения (черновик сохранён): ${quickAddError}`}</span>
        </div>
      {/if}
      {#if jediEnabled && (store.jediTodayAnchor?.tasks?.length ?? jediBuckets.top3.length) > 0}
        <div class="mqa-jedi-top3" aria-label={t("jediMustToday")}>
          <span class="mqa-jedi-lbl">{t("jediAlreadyTop3Label")}</span>
          {#if store.jediTodayAnchor?.tasks?.length}
            {#each store.jediTodayAnchor.tasks as t3 (t3.id)}
              <span class="mqa-jedi-chip truncate">{t3.is_green ? "🟢" : "○"} {t3.title}</span>
            {/each}
          {:else}
            {#each jediBuckets.top3 as t3 (t3.uid)}
              <span class="mqa-jedi-chip truncate">{t3.is_green ? "🟢" : "○"} {t3.title}</span>
            {/each}
          {/if}
        </div>
      {/if}
      <div class="mqa-input-wrap">
        <input
          bind:this={mobileQaInputEl}
          type="text"
          bind:value={quickInput}
          oninput={handleQuickInput}
          placeholder={t("mobileQuickAddPlaceholder")}
          autocomplete="off"
        />
      </div>
      {#if store.quickAddParent || ((viewCtx.label || contextTagLabel) && !ignoreViewContext && !qaDupViewChip) || qaGroupChipLabel || qaListUid || qaSectionUid || qaDueAt || qaPriority !== "none" || qaRepeatRrule || qaTags.length > 0 || (nlpPreview && (nlpPreview.due_at || nlpPreview.tags.length > 0 || nlpPreview.priority !== "none" || nlpPreview.repeat_rrule))}
        <div class="qa-chips mqa-chips">
          {#if store.quickAddParent}
            <span class="qa-chip accent qa-parent-chip">
              <Icon name="subtask" size={11} />
              <span class="truncate">↳ {store.quickAddParent.title}</span>
              <button type="button" class="chip-x" onclick={() => store.clearSubtaskQuickAdd()}>
                <Icon name="close" size={10} />
              </button>
            </span>
          {/if}
          {#if qaGroupChipLabel}
            <span class="qa-chip accent">
              <Icon name="plus" size={10} />
              <span>{qaGroupChipLabel}</span>
              <button
                type="button"
                class="chip-x"
                onclick={() => {
                  qaGroupChipLabel = null;
                  qaSectionUid = null;
                  qaListUid = null;
                  qaDueAt = null;
                  qaPriority = "none";
                  qaTags = [];
                }}
              >
                <Icon name="close" size={10} />
              </button>
            </span>
          {/if}
          {#if (viewCtx.label || contextTagLabel) && !ignoreViewContext && !qaDupViewChip && !suppressViewDateChip}
            <span class="qa-chip ctx-chip">
              <Icon name={contextTagLabel ? "tag" : viewCtx.kind === "note" ? "note" : "calendar"} size={11} />
              <span>{contextTagLabel ? `#${contextTagLabel}` : viewCtx.label}</span>
              <button type="button" class="chip-x" onclick={() => (ignoreViewContext = true)}><Icon name="close" size={10} /></button>
            </span>
          {/if}
          {#if qaDueAt}
            <span
              class="qa-chip accent"
              role="presentation"
              oncontextmenu={(e) => { e.preventDefault(); qaPicker = "date"; }}
              title={isEn() ? "Right-click to open calendar" : "ПКМ — открыть календарь"}
            >
              <Icon name="clock" size={11} />
              <span>{formatQaDateChip(qaDueAt, qaAllDay)}</span>
              <button type="button" class="chip-x" onclick={() => (qaDueAt = null)}><Icon name="close" size={10} /></button>
            </span>
          {:else if nlpPreview?.due_at}
            <span
              class="qa-chip accent"
              role="presentation"
              oncontextmenu={(e) => { e.preventDefault(); qaPicker = "date"; }}
              title={isEn() ? "Right-click to open calendar" : "ПКМ — открыть календарь"}
            >
              <Icon name="clock" size={11} />
              <span>{nlpPreview.matched_text ? `«${nlpPreview.matched_text}» → ` : ""}{formatQaDateChip(nlpPreview.due_at, nlpPreview.all_day)}</span>
              <button
                type="button"
                class="chip-x"
                onclick={() => (qaPicker = qaPicker === "rem" ? null : "rem")}
                title={isEn() ? "Set reminder" : "Напомнить"}
              >
                <Icon name="bell" size={10} color={qaReminders.length > 0 ? "var(--accent-text)" : "currentColor"} />
              </button>
            </span>
          {/if}
          {#each qaReminders as remVal (remVal)}
            <span class="qa-chip">
              <Icon name="bell" size={10} color="var(--accent-text)" />
              <span>{formatQaRemLabel(remVal)}</span>
              <button type="button" class="chip-x" onclick={() => toggleQaReminder(remVal)}><Icon name="close" size={10} /></button>
            </span>
          {/each}
          {#if qaPriority !== "none" || (nlpPreview && nlpPreview.priority !== "none")}
            {@const p = qaPriority !== "none" ? qaPriority : nlpPreview?.priority ?? "none"}
            <span class="qa-chip" style="border-color: {prioColor(p)}; color: {prioColor(p)}">
              <Icon name="flag" size={11} color={prioColor(p)} filled={true} />
              <span>!{p}</span>
            </span>
          {/if}
          {#if qaRepeatRrule || nlpPreview?.repeat_rrule}
            <span class="qa-chip">
              <Icon name="repeat" size={11} />
              <span>{repeatLabel(qaRepeatRrule ?? nlpPreview?.repeat_rrule ?? null)}</span>
              {#if qaRepeatRrule}
                <button type="button" class="chip-x" onclick={() => (qaRepeatRrule = null)}><Icon name="close" size={10} /></button>
              {/if}
            </span>
          {/if}
          {#each qaTags as tg}
            <span class="qa-chip">#{tg}</span>
          {/each}
          {#each nlpPreview?.tags ?? [] as ntg}
            {#if !qaTags.some((x) => x.toLowerCase() === ntg.toLowerCase())}
              <span class="qa-chip">#{ntg}</span>
            {/if}
          {/each}
        </div>
      {/if}
      <div class="mqa-tools">
        <button type="button" class="mqa-tool" class:active={qaPicker === "date" || !!qaDueAt} onclick={() => (qaPicker = qaPicker === "date" ? null : "date")} oncontextmenu={(e) => { e.preventDefault(); qaPicker = "date"; }} aria-label={t("dueDate")}><Icon name="calendar" size={18} /></button>
        <button type="button" class="mqa-tool" class:active={qaPicker === "rem" || qaReminders.length > 0} onclick={() => (qaPicker = qaPicker === "rem" ? null : "rem")} aria-label={isEn() ? "Reminders" : "Напоминание"}><Icon name="bell" size={18} color={qaReminders.length > 0 ? "var(--accent-text)" : "currentColor"} /></button>
        <button type="button" class="mqa-tool" class:active={qaPicker === "prio" || qaPriority !== "none"} onclick={() => (qaPicker = qaPicker === "prio" ? null : "prio")} aria-label={t("priority")}><Icon name="flag" size={18} color={qaPriority !== "none" ? prioColor(qaPriority) : "currentColor"} /></button>
        <button type="button" class="mqa-tool" class:active={qaPicker === "list" || !!qaListUid} onclick={() => (qaPicker = qaPicker === "list" ? null : "list")} aria-label={t("list")}><Icon name="folder" size={18} /></button>
        <button type="button" class="mqa-tool" class:active={qaPicker === "tags" || qaTags.length > 0} onclick={() => (qaPicker = qaPicker === "tags" ? null : "tags")} aria-label={t("tags")}><Icon name="tag" size={18} /></button>
        <button type="button" class="mqa-tool" class:active={qaPicker === "repeat" || !!qaRepeatRrule} onclick={() => (qaPicker = qaPicker === "repeat" ? null : "repeat")} aria-label={t("repeat")}><Icon name="repeat" size={18} /></button>
      </div>
      {#if qaPicker === "rem"}
        <div class="mqa-sub">
          {#each QA_REM_PRESETS as rp (rp.val)}
            {@const on = qaReminders.includes(rp.val)}
            <button type="button" class:active={on} onclick={() => toggleQaReminder(rp.val)}>
              <Icon name={on ? "check" : "bell"} size={14} color={on ? "var(--accent-text)" : "currentColor"} />
              <span>{isEn() ? rp.en : rp.ru}</span>
            </button>
          {/each}
          {#if qaReminders.length > 0}
            <button type="button" onclick={() => { qaReminders = []; qaPicker = null; }}>{isEn() ? "Clear" : "Очистить"}</button>
          {/if}
        </div>
      {:else if qaPicker === "date"}
        <div class="mqa-sub mqa-date-sub" style="display:flex;justify-content:center;">
          <DateTimePicker
            value={qaDueAt}
            allDay={qaAllDay}
            lang={store.appPrefs.language}
            showTime={true}
            showPresets={true}
            onApply={(iso, isAllDay) => {
              qaDueAt = iso;
              qaAllDay = isAllDay;
              qaPicker = null;
            }}
            onCancel={() => (qaPicker = null)}
          />
        </div>
      {:else if qaPicker === "repeat"}
        <div class="mqa-sub mqa-rec-sub">
          <RecurrencePicker
            value={qaRepeatRrule}
            baseDate={qaDueAt}
            onApply={(r) => {
              qaRepeatRrule = r;
            }}
            onClose={() => (qaPicker = null)}
          />
        </div>
      {:else if qaPicker === "prio"}
        <div class="mqa-sub">
          <button type="button" onclick={() => { qaPriority = "high"; qaPicker = null; }}><Icon name="flag" size={14} color="var(--danger)" filled={true} /> {t("priorityHigh")}</button>
          <button type="button" onclick={() => { qaPriority = "medium"; qaPicker = null; }}><Icon name="flag" size={14} color="var(--warn)" filled={true} /> {t("priorityMedium")}</button>
          <button type="button" onclick={() => { qaPriority = "low"; qaPicker = null; }}><Icon name="flag" size={14} color="var(--info)" filled={true} /> {t("priorityLow")}</button>
          <button type="button" onclick={() => { qaPriority = "none"; qaPicker = null; }}>{t("priorityNone")}</button>
        </div>
      {:else if qaPicker === "list"}
        <div class="qa-combo-row mqa-combo">
          <span class="qa-combo-prefix"><Icon name="folder" size={13} color="var(--ink-muted)" /></span>
          <input
            type="text"
            class="qa-combo-input"
            bind:value={qaListQuery}
            placeholder={isNoteListView
              ? (isEn() ? "Search or create folder / list…" : "Поиск или новая папка / список…")
              : (isEn() ? "Search or create list…" : "Поиск или новый список…")}
            onkeydown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                e.stopPropagation();
                void createOrSelectQaList();
              } else if (e.key === "Escape") {
                e.stopPropagation();
                qaPicker = null;
              }
            }}
          />
        </div>
        <div class="mqa-sub scroll">
          {#if normalizedQaListQuery && isNoteListView && !qaFolderExactMatch}
            <button type="button" class="qa-combo-create" onclick={() => void createOrSelectQaFolder()}>
              + {isEn() ? `Create folder "${normalizedQaListQuery}"` : `Создать папку «${normalizedQaListQuery}»`}
            </button>
          {/if}
          {#if normalizedQaListQuery && !qaListExactMatch && !isNoteListView}
            <button type="button" class="qa-combo-create" onclick={() => void createOrSelectQaList()}>
              + {isEn() ? `Create "${normalizedQaListQuery}"` : `Создать «${normalizedQaListQuery}»`}
            </button>
          {/if}
          {#if isNoteListView && filteredQaNoteFolders.length > 0}
            {#each filteredQaNoteFolders as nf (nf.uid)}
              <button type="button" class:active={qaFolderUid === nf.uid} onclick={() => { qaListUid = activeListObj?.uid ?? null; qaFolderUid = nf.uid; qaPicker = null; }}>
                <span>📁 {nf.name}</span>
              </button>
            {/each}
          {/if}
          {#each filteredQaLists as lst (lst.uid)}
            <button type="button" class:active={qaListUid === lst.uid && !qaFolderUid} onclick={() => { qaListUid = lst.uid; qaFolderUid = null; qaPicker = null; }}>
              <span class="grp-dot" style="background: {lst.color || 'var(--ink-muted)'}"></span>
              <span>{lst.name}</span>
            </button>
          {/each}
        </div>
      {:else if qaPicker === "tags"}
        <div class="qa-combo-row mqa-combo">
          <span class="qa-combo-prefix">#</span>
          <input
            type="text"
            class="qa-combo-input"
            bind:value={qaTagQuery}
            placeholder={isEn() ? "Search or create tag…" : "Поиск или новая метка…"}
            onkeydown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                e.stopPropagation();
                void createOrSelectQaTag();
              } else if (e.key === "Escape") {
                e.stopPropagation();
                qaPicker = null;
              }
            }}
          />
        </div>
        <div class="mqa-sub scroll">
          {#if normalizedQaTagQuery && !qaTagExactMatch}
            <button type="button" class="qa-combo-create" onclick={() => void createOrSelectQaTag()}>
              + {isEn() ? `Create "#${normalizedQaTagQuery}"` : `Создать «#${normalizedQaTagQuery}»`}
            </button>
          {/if}
          {#each filteredQaTags as tg (tg.uid)}
            <button type="button" class:active={qaTags.some((x) => x.toLowerCase() === tg.label.toLowerCase())} onclick={() => toggleQaTag(tg.label)}>#{tg.label}</button>
          {/each}
        </div>
      {/if}
      {#if store.appPrefs.quick_add_presets_enabled !== false}
        {@const activeQaPresets = store.appPrefs.quick_add_date_presets?.length ? store.appPrefs.quick_add_date_presets : ["today", "evening", "tomorrow", "plus_7d"]}
        <div class="mqa-presets">
          {#each activeQaPresets as pid (pid)}
            <button type="button" class="mqa-pill" onclick={() => applyQaPresetById(pid)}>{qaPresetLabel(pid)}</button>
          {/each}
        </div>
      {/if}
      <div class="mqa-footer">
        <button type="button" class="mqa-cancel" onclick={() => store.closeMobileQuickAdd()}>{t("cancel")}</button>
        <button type="submit" class="mqa-submit">
          <Icon name="plus" size={16} strokeWidth={2.4} color="#FFFFFF" />
          <span>{t("add")}</span>
        </button>
      </div>
    </form>
  {/if}
</section>

<style>
  .jedi-hdr-pill.active {
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
  }
  .jedi-nolist-banner {
    margin: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    border-color: color-mix(in srgb, var(--ok) 35%, var(--border-subtle));
    background: color-mix(in srgb, var(--ok) 8%, var(--bg-elevated));
  }
  .jedi-done-list { display: flex; flex-direction: column; gap: 2px; margin-top: 4px; }
  .jedi-done-title { text-decoration: line-through; color: var(--ink-muted); }
  .jedi-done-foot { display: flex; justify-content: flex-end; margin-top: 6px; }
  .jedi-top-banner {
    margin: 4px 12px 6px;
    padding: 6px 12px;
    border-radius: 8px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .jedi-monkey-scroll {
    flex: 1;
    overflow-y: auto;
    padding: 6px 12px 48px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .jedi-top3-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .jedi-top3-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 100%;
    padding: 4px 10px;
    border-radius: 99px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .jedi-top3-chip:hover { border-color: var(--accent-border); color: var(--ink-primary); }
  .jedi-bucket {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 0 10px 8px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    overflow: visible;
  }
  .jedi-bucket.tails {
    background: color-mix(in srgb, var(--warn) 6%, var(--bg-elevated));
    border-color: color-mix(in srgb, var(--warn) 22%, var(--border-subtle));
  }
  .jedi-bucket.jedi-drop-active {
    border-color: var(--accent-border);
    background: color-mix(in srgb, var(--accent) 8%, var(--bg-elevated));
    box-shadow: inset 0 0 0 1px var(--accent-border);
  }
  .jedi-task-row.jedi-dragging {
    opacity: 0.45;
  }
  .jedi-bucket-head-left {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .jedi-head-q {
    width: 18px;
    height: 18px;
    min-width: 18px;
    border-radius: 999px;
    display: inline-grid;
    place-items: center;
    font-size: 10.5px;
    font-weight: 700;
    color: var(--ink-muted);
    background: transparent;
    border: 1px solid var(--border-subtle);
    flex-shrink: 0;
    cursor: pointer;
  }
  .jedi-head-q:hover {
    color: var(--accent-text);
    border-color: var(--accent-border);
    background: var(--bg-interactive);
  }
  .jedi-bucket-head {
    position: sticky;
    top: -6px;
    z-index: 6;
    margin: 0 -10px;
    padding: 8px 10px;
    border-radius: 10px 10px 0 0;
    background: var(--bg-elevated);
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 6px 8px;
    font-size: 12.5px;
    color: var(--ink-primary);
  }
  .jedi-bucket.tails .jedi-bucket-head {
    background: color-mix(in srgb, var(--warn) 8%, var(--bg-elevated));
  }
  .jedi-bucket-head.btn-head {
    justify-content: flex-start;
    width: calc(100% + 20px);
    text-align: left;
    flex-wrap: nowrap;
  }
  .jedi-tails-toggle {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px 6px;
    color: var(--ink-secondary);
    text-align: left;
    min-width: 0;
  }
  .jedi-bucket-cnt { font-size: 11.5px; color: var(--ink-muted); white-space: nowrap; }
  .jedi-bucket-cnt.over { color: var(--warn); font-weight: 600; }
  .jedi-quiet-hint { font-size: 11.5px; color: var(--ink-muted); padding: 2px 2px; }
  .jedi-task-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 8px;
    border-radius: 8px;
    cursor: pointer;
    border: 1px solid transparent;
    outline: none;
  }
  .jedi-task-row:focus { outline: none; }
  .jedi-task-row:focus-visible { box-shadow: var(--focus-ring); }
  .jedi-task-row:hover { background: var(--bg-interactive); }
  .jedi-task-row.selected {
    background: var(--accent-soft);
    box-shadow: inset 2px 0 0 var(--accent);
    border-color: transparent;
  }
  .jedi-task-row.multi-selected {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    border-color: var(--accent-border);
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .jedi-pinned-acts {
    display: none;
    align-items: center;
    gap: 2px;
  }
  .jedi-task-row:hover .jedi-pinned-acts,
  .jedi-task-row:focus-within .jedi-pinned-acts {
    display: inline-flex;
  }
  .jedi-pin-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    display: inline-grid;
    place-items: center;
    padding: 0;
    color: var(--ink-secondary);
    background: transparent;
    border: none;
    cursor: pointer;
  }
  .jedi-pin-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .jedi-row-body { flex: 1; min-width: 0; font-size: 13px; color: var(--ink-primary); }
  .jedi-row-title-line { display: flex; flex-direction: column; gap: 1px; min-width: 0; }
  .jedi-parent-crumb { font-size: 11px; color: var(--ink-muted); max-width: 100%; }
  .jedi-row-acts { display: inline-flex; align-items: center; gap: 4px; flex-shrink: 0; }
  .jedi-mini-act {
    padding: 2px 7px;
    border-radius: 6px;
    font-size: 11.5px;
    color: var(--ink-secondary);
    background: transparent;
    border: 1px solid var(--border-subtle);
  }
  .jedi-mini-act.muted { opacity: 0.7; }
  .jedi-mini-act.hover-show { opacity: 0.38; }
  .jedi-task-row:hover .jedi-mini-act.hover-show,
  .jedi-mini-act:hover {
    opacity: 1;
    background: var(--bg-interactive);
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .jedi-warn-badge {
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 99px;
    background: rgba(245, 158, 11, 0.14);
    color: var(--warn);
  }
  .virtual-sticky-group {
    position: sticky !important;
    top: 0;
    z-index: 8;
    height: 32px;
    margin-bottom: -32px;
    background: var(--bg-canvas);
    border-bottom: 1px solid var(--border-subtle);
  }
  .jedi-triage-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 10px;
    border-radius: 7px;
    font-size: 11.5px;
    white-space: nowrap;
    flex-shrink: 0;
    background: transparent;
    border: 1px solid var(--border-default);
    color: var(--ink-secondary);
  }
  .jedi-triage-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .jedi-triage-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
  .jedi-triage-btn.pri {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
    color: var(--btn-primary-fg);
    font-weight: 600;
  }
  .jedi-ov-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(4, 4, 8, 0.72);
    display: grid;
    place-items: center;
    z-index: 250;
  }
  .jedi-ov-modal {
    width: min(500px, 94vw);
    background: var(--bg-elevated);
    border-radius: 14px;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .jedi-radish-inp {
    width: 100%;
    box-sizing: border-box;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    color: var(--ink-primary);
    font-size: 13px;
  }
  .jedi-overlap-warn {
    font-size: 11.5px;
    color: var(--warn);
    border: 1px dashed var(--warn);
    border-radius: 7px;
    padding: 5px 8px;
  }
  .jedi-triage-card {
    padding: 14px;
    border-radius: 10px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    font-size: 14px;
    color: var(--ink-primary);
  }
  .jedi-ov-acts { display: flex; justify-content: flex-end; gap: 6px; }
  .jedi-ov-acts.wrap { flex-wrap: wrap; justify-content: flex-start; }
  .jedi-orig-title {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    font-size: 13px;
    color: var(--ink-primary);
  }
  .jedi-radish-chk {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--ink-secondary);
    cursor: pointer;
  }
  .task-pane {
    flex: 1;
    min-width: 320px;
    display: flex;
    flex-direction: column;
    background: var(--bg-canvas);
    height: 100%;
    position: relative;
  }
  .task-pane.fluid {
    flex: 1 1 0%;
    width: auto;
    min-width: 320px;
  }
  :global(html.is-mobile-ui) .task-pane,
  :global(html.is-mobile-ui) .task-pane.fluid {
    min-width: 0;
  }
  .pane-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 13px 16px 8px;
    position: relative;
  }
  .pane-header.with-wc {
    padding-top: 34px;
  }
  .expand-sidebar-btn {
    color: var(--accent-text);
    background: var(--accent-soft);
    border-color: var(--accent-border);
  }
  .flow-list {
    display: flex;
    flex-direction: column;
    width: 100%;
  }
  .task-pane.wrap-rows .group-row {
    position: sticky;
    top: 0;
    z-index: 6;
    background: var(--bg-canvas);
    border-bottom: 1px solid var(--border-subtle);
    height: auto;
    min-height: 30px;
    padding: 5px 12px;
  }
  .task-pane.wrap-rows .task-row {
    position: relative;
    height: auto;
    min-height: 40px;
    padding: 7px 12px;
    align-items: flex-start;
  }
  .task-pane.wrap-rows .title-text {
    white-space: normal;
    overflow: visible;
    text-overflow: unset;
    overflow-wrap: anywhere;
    word-break: break-word;
    line-height: 1.32;
  }
  .task-pane.wrap-rows .row-meta {
    flex-wrap: wrap;
    row-gap: 3px;
    white-space: normal;
    overflow: visible;
  }
  .task-pane.fluid .quick-wrap {
    padding: 4px 10px 8px;
  }
  .header-left {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1 1 auto;
    overflow: hidden;
  }
  .task-pane.compact-hdr .fold-lbl,
  .task-pane.compact-hdr .rhythm-lbl {
    display: none;
  }
  .task-pane.compact-hdr .jedi-rhythm-pill {
    padding: 0 7px !important;
    min-width: 28px;
  }
  .task-pane.compact-hdr .bulk-fold-bar {
    display: none;
  }
  .task-pane.compact-hdr .fold-pill-btn {
    padding: 0 5px;
    min-width: 26px;
    justify-content: center;
  }
  .mobile-menu-btn,
  .mobile-search-btn {
    display: none;
  }
  .mobile-menu-btn {
    font-size: 17px;
    color: var(--ink-secondary);
    padding: 2px 6px;
  }
  .pane-header h2 {
    margin: 0;
    font-size: var(--fs-title);
    font-weight: 700;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .badge {
    font-size: 11px;
    color: var(--ink-secondary);
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    padding: 1px 8px;
    border-radius: 99px;
  }
  .header-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    position: relative;
    flex-shrink: 0;
    margin-left: 6px;
  }
  .hdr-icon-btn {
    width: 28px;
    height: 28px;
    border-radius: 7px;
    font-size: 15px;
    display: grid;
    place-items: center;
    color: var(--ink-secondary);
    background: transparent;
    border: 1px solid transparent;
    outline: none;
    -webkit-tap-highlight-color: transparent;
  }
  .hdr-icon-btn:focus {
    outline: none;
  }
  .hdr-icon-btn:focus-visible {
    box-shadow: 0 0 0 2px var(--accent-border);
  }
  @media (hover: hover) and (pointer: fine) {
    .hdr-icon-btn:hover {
      background: var(--bg-interactive);
      color: var(--ink-primary);
      border-color: var(--border-default);
    }
  }
  .hdr-icon-btn.active {
    background: var(--accent-soft);
    color: var(--ink-primary);
    border-color: var(--accent-border);
  }
  .ai-hdr-btn {
    color: var(--accent-text);
  }
  .meta-created {
    color: var(--ink-secondary);
    opacity: 0.85;
  }
  .quick-wrap {
    padding: 4px 14px 8px;
    position: relative;
  }
  .quick-card {
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    border-radius: 10px;
    padding: 8px 10px 7px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    transition: border-color 0.14s, box-shadow 0.14s;
  }
  .quick-card.focused {
    border-color: var(--accent);
    box-shadow: var(--focus-ring);
  }
  .qa-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    align-items: center;
  }
  .qa-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11px;
    padding: 2px 7px;
    border-radius: 6px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
  }
  .qa-chip.accent,
  .qa-chip.ctx-chip {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .chip-x {
    display: inline-grid;
    place-items: center;
    color: var(--ink-muted);
    margin-left: 2px;
  }
  .chip-x:hover {
    color: var(--ink-primary);
  }
  .qa-input-row {
    display: flex;
  }
  .qa-input-row input {
    width: 100%;
    background: transparent;
    border: none;
    outline: none;
    font-size: 13.5px;
    color: var(--ink-primary);
    padding: 2px 2px;
  }
  .qa-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .qa-tools {
    display: flex;
    align-items: center;
    gap: 3px;
  }
  .qa-tool-btn {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    display: grid;
    place-items: center;
    color: var(--ink-muted);
  }
  .qa-tool-btn:hover,
  .qa-tool-btn.active {
    background: var(--bg-interactive);
    color: var(--accent-text);
  }
  .add-btn {
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg, #fff);
    border-radius: 7px;
    padding: 4px 13px;
    font-size: 12.5px;
    font-weight: 600;
    transition: background 0.14s, border-color 0.14s;
  }
  .add-btn:hover {
    background: var(--btn-primary-hover);
    border-color: var(--accent-border);
  }
  .qa-popover {
    position: absolute;
    left: 14px;
    top: calc(100% - 2px);
    z-index: 65;
    background: var(--bg-overlay);
    border-radius: 10px;
    padding: 8px;
    min-width: 240px;
    max-width: 340px;
  }
  .qa-pop-row {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-bottom: 8px;
  }
  .qa-pop-row button,
  .qa-pop-custom button {
    padding: 4px 8px;
    border-radius: 6px;
    background: var(--bg-interactive);
    font-size: 11.5px;
    color: var(--ink-secondary);
  }
  .qa-pop-row button:hover,
  .qa-pop-custom button:hover {
    color: var(--ink-primary);
  }
  .qa-pop-custom {
    display: flex;
    gap: 4px;
    align-items: center;
  }
  .qa-pop-custom input {
    flex: 1;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 6px;
    padding: 4px 6px;
    font-size: 11.5px;
    min-width: 0;
  }
  .qa-pop-ok {
    background: var(--btn-primary-bg) !important;
    border: 1px solid var(--btn-primary-border) !important;
    color: var(--btn-primary-fg, #fff) !important;
    font-weight: 600;
  }
  .qa-pop-ok:hover {
    background: var(--btn-primary-hover) !important;
  }
  .qa-pop-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .qa-pop-list.scroll {
    max-height: 220px;
    overflow-y: auto;
  }
  .qa-pop-list button {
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
  .qa-pop-list button:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .qa-pop-list.rem-list button {
    justify-content: flex-start;
  }
  .qa-combo-row {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 8px;
    margin-bottom: 6px;
    height: 30px;
    border-radius: 7px;
    border: 1px solid var(--border-default);
    background: var(--bg-void);
  }
  .qa-combo-row:focus-within {
    border-color: var(--accent-border);
  }
  .qa-combo-row.mqa-combo {
    height: 36px;
    margin-bottom: 2px;
  }
  .qa-combo-prefix {
    font-size: 13px;
    font-weight: 600;
    color: var(--ink-muted);
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
  }
  .qa-combo-input {
    flex: 1;
    min-width: 0;
    border: none;
    outline: none;
    background: transparent;
    color: var(--ink-primary);
    font-size: 12.5px;
  }
  .qa-combo-create {
    color: var(--accent-text) !important;
    background: var(--accent-soft) !important;
    border: 1px solid var(--accent-border) !important;
    font-weight: 600;
  }
  .qa-pop-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px 2px;
  }
  .virtual-scroll {
    flex: 1;
    overflow-y: auto;
    position: relative;
    overscroll-behavior-y: contain;
  }
  .virtual-scroll.has-bulk-bar {
    padding-bottom: 84px;
  }
  .virtual-spacer {
    position: relative;
    width: 100%;
  }
  .group-row {
    position: absolute;
    left: 0;
    right: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 0 14px;
    background: color-mix(in srgb, var(--bg-canvas) 94%, transparent);
    border-bottom: 1px solid var(--border-subtle);
    text-align: left;
  }
  .grp-add-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--ink-muted);
    background: transparent;
    border: 1px solid transparent;
    flex-shrink: 0;
    transition: background 0.14s, color 0.14s, border-color 0.14s;
  }
  .grp-add-btn:hover {
    color: var(--accent-text);
    background: var(--accent-soft);
    border-color: var(--accent-border);
  }
  .grp-left {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 12px;
    font-weight: 600;
    color: var(--ink-primary);
  }
  .grp-arrow {
    color: var(--ink-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
    flex-shrink: 0;
  }
  .grp-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
  }
  .grp-cnt {
    font-size: 11px;
    color: var(--ink-muted);
    font-weight: 500;
  }
  .task-row-swipe-wrap {
    position: relative;
    overflow: hidden;
    content-visibility: auto;
    contain-intrinsic-size: auto 54px;
  }
  .task-row-swipe-wrap.is-flow {
    width: 100%;
    border-radius: 11px;
  }
  .swipe-tray {
    position: absolute;
    top: 0;
    bottom: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 10px;
    z-index: 1;
  }
  .swipe-tray.left {
    left: 0;
  }
  .swipe-tray.right {
    right: 0;
  }
  .swipe-circle-btn {
    width: 40px;
    height: 40px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    box-shadow: 0 4px 12px rgba(0, 0, 0, 0.45);
    transition: transform 0.14s ease;
    flex-shrink: 0;
  }
  .swipe-circle-btn.armed {
    transform: scale(1.16);
  }
  .swipe-circle-btn.deep-armed {
    transform: scale(1.26);
    box-shadow: 0 0 0 3px rgba(255, 255, 255, 0.5), 0 6px 20px rgba(0, 0, 0, 0.65);
  }
  .mobile-fold-btn {
    display: none;
  }
  .task-row {
    position: relative;
    z-index: 2;
    left: 0;
    right: 0;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 0 14px;
    overflow: hidden;
    background: var(--bg-canvas);
    border-bottom: 1px solid var(--border-subtle);
    cursor: pointer;
  }
  .task-row:hover {
    background: var(--bg-interactive);
  }
  .task-row:hover .row-actions,
  .task-row:focus-within .row-actions {
    display: flex;
  }
  .row-actions {
    display: none;
    align-items: center;
    gap: 4px;
    position: absolute;
    right: 10px;
    top: 50%;
    transform: translateY(-50%);
    padding: 2px 2px 2px 10px;
    border-radius: 7px;
    background: var(--bg-interactive);
    z-index: 3;
  }
  .search-return-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 5px 14px;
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
  .load-err-banner {
    margin: 10px 14px;
    padding: 9px 12px;
    border-radius: 8px;
    background: rgba(255, 77, 109, 0.14);
    border: 1px solid rgba(255, 77, 109, 0.4);
    color: var(--ink-primary);
    font-size: 12.5px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .load-err-banner button {
    padding: 4px 10px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    color: var(--ink-primary);
    font-size: 12px;
    font-weight: 600;
    flex-shrink: 0;
  }
  .qa-hover-btn {
    width: 30px;
    height: 30px;
    border-radius: 7px;
    display: grid;
    place-items: center;
    color: var(--ink-secondary);
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
  }
  .qa-hover-btn:hover {
    color: var(--accent-text);
    border-color: var(--accent-border);
    background: var(--bg-card);
  }
  .task-row.selected {
    background: var(--accent-soft);
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .task-row.multi-selected {
    background: var(--accent-soft);
    box-shadow: inset 3px 0 0 var(--accent);
  }
  .grp-chk {
    width: 14px;
    height: 14px;
    accent-color: var(--accent);
    cursor: pointer;
    flex-shrink: 0;
  }
  .meta-btn {
    cursor: pointer;
  }
  .meta-list.meta-btn {
    padding: 0 4px;
    border-radius: 4px;
  }
  .meta-list.meta-btn:hover,
  .meta-tag.meta-btn:hover {
    color: var(--ink-primary);
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .kanban-shell {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .bulk-bar {
    position: absolute;
    left: 14px;
    right: 14px;
    bottom: 14px;
    z-index: 45;
    background: var(--bg-overlay);
    border-color: var(--accent-border);
    border-radius: 10px;
    padding: 6px 10px;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55);
  }
  .bulk-bar-head,
  .bulk-bar-actions {
    display: contents;
  }
  .bulk-cnt {
    font-size: 11.5px;
    font-weight: 700;
    color: var(--accent-text);
    margin-right: 4px;
  }
  .bulk-head-btn,
  .bulk-bar-actions > button,
  .bulk-pop-wrap > button {
    padding: 4px 8px;
    border-radius: 6px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-subtle);
    font-size: 11.5px;
    color: var(--ink-secondary);
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .bulk-head-btn:hover,
  .bulk-bar-actions > button:hover,
  .bulk-pop-wrap > button:hover {
    color: var(--ink-primary);
    border-color: var(--accent-border);
  }
  .bulk-bar-actions > button.ok {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .bulk-bar-actions > button.danger:hover {
    color: var(--danger);
    border-color: rgba(255, 77, 109, 0.45);
  }
  .bulk-pop-wrap {
    position: static;
  }
  .bulk-pop {
    position: absolute;
    bottom: calc(100% + 6px);
    top: auto;
    left: 10px;
    width: 190px;
    max-height: 220px;
    overflow-y: auto;
    background: var(--bg-overlay);
    border-radius: 8px;
    padding: 4px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    z-index: 50;
  }
  .bulk-pop button {
    text-align: left;
    padding: 5px 8px;
    border-radius: 5px;
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .bulk-pop button:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .task-row.completed .title-text,
  .task-row.cancelled .title-text {
    text-decoration: line-through;
    color: var(--ink-muted);
  }
  .task-row.completed .meta-due,
  .task-row.cancelled .meta-due {
    color: var(--ink-muted);
  }
  .bulk-fold-bar {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border-radius: 8px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
  }
  .fold-pill-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 8px;
    border-radius: 6px;
    border: 1px solid transparent;
    font-size: 11px;
    font-weight: 600;
    color: var(--ink-secondary);
    white-space: nowrap;
    transition: background 0.14s, border-color 0.14s, color 0.14s;
  }
  .fold-pill-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .fold-pill-btn.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .ui-chk {
    width: 16px;
    height: 16px;
    border-radius: 5px;
    border: 1.5px solid var(--ink-muted);
    background: transparent;
    display: inline-grid;
    place-items: center;
    flex-shrink: 0;
    padding: 0;
    transition: background 0.12s, border-color 0.12s, box-shadow 0.12s;
  }
  .ui-chk:hover {
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .ui-chk.checked {
    background: var(--chk-done-bg);
    border-color: var(--chk-done-border);
    color: var(--accent-text);
  }
  .ui-chk.partial {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .chk-dash {
    width: 8px;
    height: 2px;
    border-radius: 2px;
    background: var(--accent);
  }
  .chk {
    width: 16px;
    height: 16px;
    border-radius: 5px;
    flex-shrink: 0;
  }
  .note-chk-spacer {
    width: 16px;
    height: 16px;
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }
  .sub-chev-slot {
    width: 20px;
    height: 20px;
    flex: 0 0 20px;
    display: grid;
    place-items: center;
    margin-right: 0;
  }
  .sub-chev-btn {
    width: 20px;
    height: 20px;
    padding: 0;
    border: none;
    background: transparent;
    box-shadow: none;
    border-radius: 5px;
    display: grid;
    place-items: center;
    color: var(--ink-secondary);
    transition: transform 0.15s ease, color 0.12s;
  }
  .sub-chev-btn.collapsed {
    transform: rotate(-90deg);
  }
  .sub-chev-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .tree-guide {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 1px;
    background: var(--border-subtle);
    pointer-events: none;
  }
  .row-main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .task-row.drag-over-before {
    box-shadow: inset 0 2px 0 0 var(--accent);
  }
  .task-row.drag-over-after {
    box-shadow: inset 0 -2px 0 0 var(--accent);
  }
  .task-row.drag-over-inside {
    background: var(--accent-soft) !important;
    box-shadow: inset 0 0 0 1px var(--accent-border);
  }
  .task-row.touch-drag-source {
    opacity: 0.55;
    transform: scale(0.99);
  }
  .group-row.drag-over-group {
    background: var(--accent-soft);
    outline: 1px dashed var(--accent-border);
    outline-offset: -1px;
  }
  .meta-via {
    font-size: 10.5px;
    color: var(--ink-muted);
    max-width: 160px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .task-row.ai-highlight {
    animation: aiRowPulse 2.4s ease-out;
  }
  @keyframes aiRowPulse {
    0% { background: color-mix(in srgb, var(--accent-solid, var(--accent)) 42%, transparent); }
    40% { background: color-mix(in srgb, var(--accent-solid, var(--accent)) 28%, transparent); }
    100% { background: transparent; }
  }
  .qa-pop-dtp {
    display: flex;
    justify-content: center;
  }
  .row-title {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
  }
  .title-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 13.5px;
  }
  .title-text.note-clamp {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    white-space: normal;
    overflow-wrap: anywhere;
    line-height: 1.3;
  }
  .jedi-rhythm-pill {
    width: auto !important;
    display: inline-flex !important;
    align-items: center;
    justify-content: center;
    gap: 4px;
    padding: 0 9px !important;
    border-radius: 999px !important;
    font-size: 11.5px;
    font-weight: 600;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
    white-space: nowrap;
  }
  .jedi-already-top3 {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
    padding: 4px 12px 6px;
  }
  .jedi-guide-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 6px 10px;
    padding: 7px 10px;
    border-radius: 10px;
    background: color-mix(in srgb, var(--accent) 10%, var(--bg-elevated));
    border: 1px solid var(--accent-border);
    font-size: 12px;
    color: var(--ink-primary);
  }
  .jedi-guide-txt {
    flex: 1;
    min-width: 180px;
    line-height: 1.35;
  }
  .jedi-guide-acts {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
  }
  .jedi-guide-x {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    color: var(--ink-muted);
    display: grid;
    place-items: center;
    font-size: 14px;
  }
  .jedi-guide-x:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .jedi-rest-screen {
    margin: 18px auto;
    max-width: 440px;
    width: 100%;
    padding: 24px 20px;
    border-radius: 14px;
    background: color-mix(in srgb, #22c55e 6%, var(--bg-elevated));
    border: 1px solid color-mix(in srgb, #22c55e 28%, var(--border-subtle));
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 12px;
  }
  .jedi-rest-emoji { font-size: 32px; line-height: 1; }
  .jedi-rest-title { margin: 0; font-size: 18px; font-weight: 700; color: var(--ink-primary); }
  .jedi-rest-sub { margin: 0; font-size: 13px; color: var(--ink-secondary); line-height: 1.45; }
  .jedi-rest-form { display: flex; gap: 6px; width: 100%; }
  .jedi-rest-acts { display: flex; gap: 8px; flex-wrap: wrap; justify-content: center; }
  .jedi-green-btn {
    width: 24px;
    height: 24px;
    padding: 0;
    border-radius: 6px;
    display: inline-grid;
    place-items: center;
    color: var(--ink-muted);
    background: transparent;
    border: 1px solid transparent;
    cursor: pointer;
    flex-shrink: 0;
  }
  .jedi-green-dot {
    width: 11px;
    height: 11px;
    border-radius: 999px;
    border: 1.5px solid var(--ink-muted);
    background: transparent;
    display: block;
    box-sizing: border-box;
  }
  .jedi-green-dot.on {
    background: #22c55e;
    border-color: #22c55e;
    box-shadow: 0 0 6px rgba(34, 197, 94, 0.45);
  }
  .jedi-green-btn:hover {
    background: rgba(34, 197, 94, 0.12);
    border-color: rgba(34, 197, 94, 0.35);
    color: #22c55e;
  }
  .jedi-green-btn.is-green {
    background: rgba(34, 197, 94, 0.12);
    border-color: rgba(34, 197, 94, 0.45);
    color: #22c55e;
  }
  .jedi-pick3-list {
    max-height: 46dvh;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .jedi-pick3-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
    padding: 6px 8px;
    border-radius: 8px;
    background: transparent;
    border: 1px solid var(--border-subtle);
    font-size: 12.5px;
    color: var(--ink-primary);
    cursor: pointer;
  }
  .jedi-pick3-row:hover { background: var(--bg-interactive); }
  .jedi-proj-explain {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .notes-grouped-bar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    padding: 4px 12px 6px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .row-meta {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11px;
    color: var(--ink-muted);
    overflow: hidden;
    white-space: nowrap;
  }
  .meta-due {
    color: var(--due-color);
  }
  .meta-due.overdue {
    color: var(--danger);
  }
  .meta-tag {
    color: var(--ink-secondary);
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 6px;
    padding: 0 6px;
    font-size: 10.5px;
    max-width: 120px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex-shrink: 1;
  }
  .pin,
  .kind-pill,
  .meta-repeat,
  .meta-chk,
  .meta-att {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .today-habits {
    margin: 10px 14px 16px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    overflow: hidden;
  }
  .today-habits-head-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-right: 8px;
  }
  .today-habits-head {
    flex: 1;
    min-width: 0;
    padding: 8px 10px;
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--ink-secondary);
    text-align: left;
  }
  .th-head-acts {
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }
  .th-icon-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    display: grid;
    place-items: center;
    color: var(--ink-muted);
  }
  .th-icon-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .today-habits-list {
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--border-subtle);
  }
  .habit-mini-row {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 7px 10px;
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
    border-bottom: 1px solid rgba(255, 255, 255, 0.04);
  }
  .habit-mini-row:last-child {
    border-bottom: none;
  }
  .habit-mini-row:hover {
    background: var(--bg-interactive);
  }
  .habit-mini-row.done .habit-mini-title {
    color: var(--ink-muted);
    text-decoration: line-through;
  }
  .habit-mini-title {
    flex: 1;
    min-width: 0;
  }
  .habit-row-right {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }
  .habit-stepper {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 1px;
    border-radius: 6px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
  }
  .hs-btn {
    width: 20px;
    height: 20px;
    border-radius: 4px;
    display: grid;
    place-items: center;
    font-size: 13px;
    color: var(--ink-secondary);
  }
  .hs-btn:hover {
    background: var(--accent-soft);
    color: var(--ink-primary);
  }
  .hs-val {
    min-width: 28px;
    text-align: center;
    font-size: 11px;
    color: var(--ink-secondary);
  }
  .habit-hover-acts {
    display: none;
    align-items: center;
    gap: 1px;
  }
  .habit-mini-row:hover .habit-hover-acts {
    display: inline-flex;
  }
  .habit-chk-mini {
    width: 16px;
    height: 16px;
    border-radius: 5px;
  }
  .habit-cnt {
    font-size: 11px;
    color: var(--ink-muted);
  }
  .habit-ctx-backdrop {
    position: fixed;
    inset: 0;
    z-index: 250;
  }
  .habit-ctx {
    position: fixed;
    width: 215px;
    padding: 5px;
    border-radius: 10px;
    background: var(--bg-overlay);
    border: 1px solid var(--border-strong, rgba(255, 255, 255, 0.14));
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.6);
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .hc-title {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--ink-muted);
    padding: 5px 8px;
    border-bottom: 1px solid var(--border-subtle);
    margin-bottom: 2px;
  }
  .habit-ctx button {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 6px 8px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--ink-secondary);
    text-align: left;
  }
  .habit-ctx button:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .habit-ctx button.danger:hover {
    color: var(--danger);
    background: rgba(255, 77, 109, 0.12);
  }
  .hc-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 3px 2px;
  }
  .empty-state {
    padding: 40px 16px;
    text-align: center;
    color: var(--ink-muted);
  }
  .load-more-wrap {
    padding: 12px 16px;
    display: flex;
    justify-content: center;
  }
  .load-more-btn {
    padding: 6px 14px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    font-size: 12px;
  }
  .tl-hist-grp {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    margin-left: 4px;
    border-radius: 8px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-default);
    flex-shrink: 0;
  }
  .tl-hist-btn {
    width: 24px;
    height: 22px;
    border-radius: 6px;
    display: inline-grid;
    place-items: center;
    padding: 0;
    color: var(--ink-primary);
  }
  .tl-hist-btn:hover:not(:disabled) {
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .tl-hist-btn:disabled {
    opacity: 0.35;
    cursor: default;
  }
  :global(html.is-mobile-ui) .tl-hist-btn {
    width: 32px;
    height: 32px;
  }
  .sync-hdr-btn {
    position: relative;
  }
  .sync-hdr-btn.spinning :global(svg) {
    animation: tlSpin360 0.9s linear infinite;
  }
  .sync-pending-dot {
    position: absolute;
    top: 4px;
    right: 4px;
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--accent-text);
  }
  @keyframes tlSpin360 {
    from { transform: rotate(0deg); }
    to { transform: rotate(360deg); }
  }
  .mobile-fab,
  .pull-sync-bar {
    display: none;
  }
  .mqa-scrim {
    position: fixed;
    inset: 0;
    z-index: 79;
    background: rgba(4, 4, 6, 0.72);
  }
  .mqa-sheet {
    position: fixed;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 80;
    background: var(--bg-elevated);
    border-top: 1px solid rgba(255, 255, 255, 0.12);
    border-radius: 20px 20px 0 0;
    padding: 10px 16px calc(16px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
    display: flex;
    flex-direction: column;
    gap: 10px;
    box-shadow: 0 -16px 46px rgba(0, 0, 0, 0.82), 0 -1px 0 rgba(var(--accent-rgb), 0.35);
  }
  .mqa-handle {
    width: 36px;
    height: 4px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.22);
    align-self: center;
  }
  .mqa-input-wrap input {
    width: 100%;
    padding: 10px 12px;
    border-radius: 10px;
    border: 1px solid var(--border-default);
    background: var(--bg-interactive);
    color: var(--ink-primary);
    font-size: 16px;
  }
  .mqa-tools {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .mqa-tool {
    width: 44px;
    height: 40px;
    border-radius: 10px;
    display: grid;
    place-items: center;
    color: var(--ink-secondary);
    background: var(--bg-interactive);
  }
  .mqa-tool.active {
    color: var(--accent-text);
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
  }
  .mqa-sub {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    max-height: 140px;
    overflow-y: auto;
  }
  .mqa-sub button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 36px;
    padding: 4px 10px;
    border-radius: 8px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    font-size: 13px;
    color: var(--ink-secondary);
  }
  .mqa-sub button.active {
    border-color: var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .mqa-presets {
    display: flex;
    gap: 6px;
    overflow-x: auto;
  }
  .mqa-pill {
    flex-shrink: 0;
    min-height: 34px;
    padding: 4px 12px;
    border-radius: 999px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-subtle);
    font-size: 12.5px;
    color: var(--ink-secondary);
  }
  .mqa-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .mqa-cancel {
    min-height: 42px;
    padding: 0 14px;
    border-radius: 10px;
    color: var(--ink-secondary);
    font-size: 14px;
  }
  .mqa-sub.mqa-date-sub {
    flex-direction: column;
    max-height: none;
  }
  .mqa-date-row {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
  }
  .mqa-date-row input {
    flex: 1;
    min-width: 0;
    padding: 7px 9px;
    border-radius: 8px;
    border: 1px solid var(--border-default);
    background: var(--bg-void);
    color: var(--ink-primary);
    font-size: 13px;
  }
  .mqa-date-row .qa-pop-ok {
    min-height: 36px;
    padding: 0 14px;
    border-radius: 8px;
  }
  .mqa-date-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .mqa-sub.mqa-rec-sub {
    max-height: 340px;
    justify-content: center;
  }
  .mqa-submit {
    min-height: 44px;
    padding: 0 22px;
    border-radius: 999px;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    box-shadow: none;
    color: var(--btn-primary-fg, #fff);
    font-weight: 600;
    font-size: 14px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .mqa-submit:hover,
  .mqa-submit:active {
    background: var(--btn-primary-hover);
  }
  :global(html.is-mobile-ui) .task-pane {
    width: 100% !important;
    flex: 1 !important;
    background: var(--bg-canvas);
  }
  :global(html.is-mobile-ui) .mobile-menu-btn {
    display: inline-flex;
    min-width: 38px;
    min-height: 38px;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }
  :global(html.is-mobile-ui) .mobile-search-btn,
  :global(html.is-mobile-ui) .mobile-fold-btn {
    display: grid;
    min-width: 32px;
    min-height: 32px;
  }
  :global(html.is-mobile-ui) .pane-header {
    padding: 6px 8px;
    gap: 6px;
    min-height: 50px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.06);
    background: var(--bg-canvas);
  }
  :global(html.is-mobile-ui) .pane-header .header-left {
    gap: 5px;
    min-width: 0;
    flex: 1 1 auto;
  }
  :global(html.is-mobile-ui) .pane-header .header-actions {
    gap: 3px;
    flex-shrink: 0;
  }
  :global(html.is-mobile-ui) .pane-header h2 {
    font-size: var(--fs-title-mobile);
    font-weight: 700;
    letter-spacing: -0.01em;
    color: var(--ink-primary);
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  :global(html.is-mobile-ui) .pane-header h2.mob-title-hidden,
  .pane-header h2.mob-title-hidden {
    display: none;
  }
  :global(html.is-mobile-ui) .pane-header .badge {
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
    box-shadow: none;
    border-radius: 6px;
    min-width: 22px;
    padding: 1px 7px;
    font-weight: 700;
  }
  :global(html.is-mobile-ui) .quick-wrap,
  :global(html.is-mobile-ui) .bulk-fold-bar,
  :global(html.is-mobile-ui) .expand-sidebar-btn,
  :global(html.is-mobile-ui) .row-actions,
  :global(html.is-mobile-ui) .habit-hover-acts {
    display: none !important;
  }
  :global(html.is-mobile-ui) .group-row {
    padding: 10px 14px 4px;
  }
  :global(html.is-mobile-ui) .flow-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 4px 10px 0;
  }
  :global(html.is-mobile-ui) .flow-list .task-row {
    position: relative;
    top: auto;
    left: auto;
    right: auto;
    height: auto;
    min-height: 48px;
    padding: 9px 11px;
    margin: 0;
    gap: 8px;
    align-items: flex-start;
    border-radius: 11px;
    background: var(--bg-elevated);
    border: 1px solid rgba(255, 255, 255, 0.06);
  }
  :global(html.is-mobile-ui) .flow-list .task-row.selected {
    background: rgba(var(--accent-rgb), 0.14);
    border-color: rgba(var(--accent-rgb), 0.55);
  }
  :global(html.is-mobile-ui) .flow-list .task-row.is-overdue {
    background: rgba(255, 77, 109, 0.10);
    border: 1px solid rgba(255, 77, 109, 0.5);
    box-shadow: inset 0 0 12px rgba(255, 77, 109, 0.08);
    margin: 0;
  }
  :global(html.is-mobile-ui) .flow-list .group-row {
    position: sticky;
    top: 0;
    left: auto;
    right: auto;
    z-index: 6;
    height: auto;
    padding: 10px 4px 2px;
    background: var(--bg-canvas);
  }
  :global(html.is-mobile-ui) .task-row {
    transition: transform 0.16s cubic-bezier(0.22, 1, 0.36, 1), background 0.14s ease;
    touch-action: pan-y;
  }
  :global(html.is-mobile-ui) .task-row.swiping-active,
  .task-row.swiping-active {
    transition: none !important;
    will-change: transform;
  }
  :global(html.is-mobile-ui) .task-row .title-text {
    font-size: 14px;
    color: #ffffff;
    white-space: normal;
    line-height: 1.3;
  }
  :global(html.is-mobile-ui) .row-meta {
    margin-top: 3px;
    gap: 5px;
    font-size: 11.5px;
  }
  :global(html.is-mobile-ui) .sub-chev-slot {
    width: 20px;
    height: 20px;
    flex: 0 0 20px;
    margin-left: -2px;
    margin-right: 0;
    margin-top: 1px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  :global(html.is-mobile-ui) .sub-chev-btn {
    width: 20px;
    height: 20px;
  }
  :global(html.is-mobile-ui) .grp-arrow {
    width: 20px;
    height: 20px;
  }
  :global(html.is-mobile-ui) .meta-tag {
    background: rgba(255, 255, 255, 0.06);
    border-color: rgba(255, 255, 255, 0.09);
    color: var(--ink-secondary);
    padding: 1px 7px;
    border-radius: 6px;
  }
  :global(html.is-mobile-ui) .jedi-guide-bar,
  :global(html.is-mobile-ui) .jedi-rhythm-pill,
  :global(html.is-mobile-ui) .jedi-mini-act.promote {
    display: none !important;
  }
  :global(html.is-mobile-ui) .jedi-task-row {
    flex-wrap: nowrap;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
  }
  :global(html.is-mobile-ui) .jedi-row-body {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
  }
  :global(html.is-mobile-ui) .jedi-row-title-line > span.truncate,
  :global(html.is-mobile-ui) .jedi-row-body.truncate {
    display: block;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  :global(html.is-mobile-ui) .jedi-row-acts {
    flex: 0 0 auto;
    padding-left: 0;
    justify-content: flex-end;
    gap: 4px;
    margin-top: 0;
  }
  :global(html.is-mobile-ui) .jedi-mini-act.hover-show {
    opacity: 0.9;
  }
  @media (max-width: 720px) {
    .jedi-guide-bar,
    .jedi-rhythm-pill,
    .jedi-mini-act.promote {
      display: none !important;
    }
    .jedi-task-row {
      flex-wrap: nowrap;
      align-items: center;
      gap: 8px;
      padding: 8px 10px;
    }
    .jedi-row-body {
      flex: 1 1 auto;
      min-width: 0;
      overflow: hidden;
    }
    .jedi-row-title-line > span.truncate,
    .jedi-row-body.truncate {
      display: block;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
    }
    .jedi-row-acts {
      flex: 0 0 auto;
      padding-left: 0;
      justify-content: flex-end;
      gap: 4px;
      margin-top: 0;
    }
    .jedi-mini-act.hover-show {
      opacity: 0.9;
    }
  }
  :global(html.is-mobile-ui) .today-habits {
    margin: 12px 10px 16px;
    background: var(--bg-elevated);
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 14px;
  }
  :global(html.is-mobile-ui) .ui-chk.chk {
    width: 17px;
    height: 17px;
    min-width: 17px;
    min-height: 17px;
    margin: 2px 2px 0 0;
    border-radius: 5px;
    flex: 0 0 17px;
  }
  :global(html.is-mobile-ui) .ui-chk.grp-chk {
    width: 17px;
    height: 17px;
    min-width: 17px;
    min-height: 17px;
    border-radius: 5px;
    flex: 0 0 17px;
  }
  :global(html.is-mobile-ui) .virtual-scroll {
    padding-bottom: 98px;
  }
  :global(html.is-mobile-ui) .virtual-scroll.has-bulk-bar {
    padding-bottom: calc(var(--bulk-bar-h, 190px) + 96px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
  }
  :global(html.is-mobile-ui) .bulk-bar {
    position: fixed;
    left: 8px;
    right: 8px;
    bottom: calc(68px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
    z-index: 62;
    padding: 12px;
    border-radius: 16px;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 10px;
    box-shadow: 0 -8px 28px rgba(0, 0, 0, 0.62);
  }
  :global(html.is-mobile-ui) .bulk-bar-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  :global(html.is-mobile-ui) .bulk-cnt {
    font-size: 15px;
    margin-right: auto;
  }
  :global(html.is-mobile-ui) .bulk-head-btn {
    min-height: 40px;
    padding: 6px 12px;
    border-radius: 10px;
    font-size: 14px;
    font-weight: 600;
  }
  :global(html.is-mobile-ui) .bulk-head-btn.clear-btn {
    min-width: 40px;
    justify-content: center;
    padding: 6px;
  }
  :global(html.is-mobile-ui) .bulk-bar-actions {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 8px;
  }
  :global(html.is-mobile-ui) .bulk-bar-actions > button,
  :global(html.is-mobile-ui) .bulk-pop-wrap > button {
    width: 100%;
    min-height: 46px;
    padding: 8px 6px;
    border-radius: 10px;
    font-size: 12.5px;
    font-weight: 600;
    justify-content: center;
    flex-direction: column;
    gap: 3px;
    text-align: center;
    white-space: nowrap;
  }
  :global(html.is-mobile-ui) .bulk-pop {
    position: fixed;
    left: 12px;
    right: 12px;
    width: auto;
    bottom: calc(var(--bulk-bar-h, 190px) + 78px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
    max-height: 42dvh;
    border-radius: 14px;
    padding: 8px;
    z-index: 66;
  }
  :global(html.is-mobile-ui) .bulk-pop button {
    min-height: 44px;
    font-size: 14.5px;
    padding: 10px 12px;
    border-radius: 9px;
  }
  .qa-parent-chip {
    max-width: 260px;
  }
  :global(html.is-mobile-ui) .mobile-fab {
    display: grid;
    place-items: center;
    position: fixed;
    right: 16px;
    bottom: calc(74px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
    width: 58px;
    height: 58px;
    border-radius: 999px;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg, #fff);
    box-shadow: 0 8px 20px rgba(0, 0, 0, 0.65);
    z-index: 58;
  }
  :global(html.is-mobile-ui) .pull-sync-bar {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    font-size: 12px;
    color: var(--ink-secondary);
    overflow: hidden;
  }
  @media (max-width: 768px) and (pointer: coarse) {
    .task-pane {
      width: 100% !important;
      flex: 1 !important;
    }
    .mobile-menu-btn {
      display: inline-flex;
      min-width: 44px;
      min-height: 44px;
      align-items: center;
      justify-content: center;
    }
    .mobile-search-btn,
    .mobile-fold-btn {
      display: grid;
      min-width: 34px;
      min-height: 34px;
    }
    .quick-wrap,
    .bulk-fold-bar,
    .row-actions {
      display: none !important;
    }
    .mobile-fab {
      display: grid;
      place-items: center;
      position: fixed;
      right: 16px;
      bottom: calc(74px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
      width: 58px;
      height: 58px;
      border-radius: 999px;
      background: var(--btn-primary-bg);
      border: 1px solid var(--btn-primary-border);
      color: var(--btn-primary-fg, #fff);
      box-shadow: 0 8px 20px rgba(0, 0, 0, 0.65);
      z-index: 58;
    }
  }
  .mqa-jedi-top3 {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 6px;
    padding: 4px 6px 8px;
    font-size: 11px;
    color: var(--ink-secondary);
  }
  .mqa-jedi-lbl {
    font-weight: 600;
    color: var(--ink-muted);
  }
  .mqa-jedi-chip {
    max-width: 100%;
    padding: 2px 7px;
    border-radius: 999px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-default);
    font-size: 11px;
  }
</style>
