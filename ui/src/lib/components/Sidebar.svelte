<script lang="ts">
  import { onMount, tick } from "svelte";
  import { save as saveDialog } from "@tauri-apps/plugin-dialog";
  import {
    api,
    isTauriRuntime,
    type CustomFilterDto,
    type ListDto,
    type SidebarSectionId,
    type SmartView,
    type SyncIntervalMode,
    type TagDto,
    type WindowGroupDto,
  } from "../api";
  import { isEn, t } from "../i18n.svelte";
  import { triggerHaptic } from "../haptics";
  import { platform } from "../platform.svelte";
  import { jediHelpAction } from "../jediHelp.svelte";
  import { clampFixedMenu, popoverMgr, popoverScope } from "../popover.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";
  import ListEditorModal from "./ListEditorModal.svelte";
  import WindowGroupEditor from "./WindowGroupEditor.svelte";

  interface Props {
    width?: number;
    navCollapsed?: boolean;
    compactOverlay?: boolean;
    onToggleNav?: () => void;
  }

  let { width = 274, navCollapsed = false, compactOverlay = false, onToggleNav }: Props = $props();

  type SidebarCtxTarget =
    | { kind: "rail"; tab: "tasks" | "calendar" | "pomodoro" | "habits"; label: string }
    | { kind: "smart"; view: SmartView; token: string; label: string }
    | { kind: "list"; view: SmartView; token: string; label: string; list: ListDto }
    | { kind: "filter"; view: SmartView; token: string; label: string; filterId: string }
    | { kind: "tag"; view: SmartView; token: string; label: string; tag: TagDto }
    | { kind: "window_group"; group: WindowGroupDto }
    | { kind: "sync_interval" };

  let tagsExpanded = $state(true);
  let listsExpanded = $state(true);
  let filtersExpanded = $state(true);
  let windowGroupsExpanded = $state(true);
  let filterModalOpen = $state(false);
  let listEditorOpen = $state(false);
  let editingListModal = $state<ListDto | null>(null);
  let collapsedFolders = $state<Record<string, boolean>>({});
  let peopleExpanded = $state(false);
  let creatingTag = $state(false);

  let jediEnabled = $derived((store.appPrefs.jedi_mode ?? "off") !== "off");
  let hideSidebarCounts = $derived(jediEnabled && Boolean(store.appPrefs.jedi_hide_sidebar_counts));

  async function toggleJediFromSidebar() {
    const enable = (store.appPrefs.jedi_mode ?? "off") === "off";
    triggerHaptic("tap");
    try {
      const applied = await store.applyJediPreset(enable ? "full" : "off");
      if (applied) {
        store.showToast(
          enable
            ? (isEn() ? "Jedi Mode enabled" : "Режим джедая включён")
            : (isEn() ? "Jedi Mode disabled" : "Режим джедая выключен"),
        );
      }
    } catch (err) {
      console.warn("[jedi] toggle failed:", err);
      store.showToast(
        isEn()
          ? `Failed to switch Jedi Mode: ${err instanceof Error ? err.message : String(err)}`
          : `Не удалось переключить режим джедая: ${err instanceof Error ? err.message : String(err)}`,
      );
    }
  }

  let folderGroupedLists = $derived.by(() => {
    const lists = store.sidebar?.lists ?? [];
    const ungrouped: ListDto[] = [];
    const peopleAgenda: ListDto[] = [];
    const folderMap = new Map<string, ListDto[]>();
    for (const lst of lists) {
      if (jediEnabled && lst.list_role === "people_agenda") {
        peopleAgenda.push(lst);
        continue;
      }
      const f = lst.folder_name?.trim();
      if (f) {
        const arr = folderMap.get(f) ?? [];
        arr.push(lst);
        folderMap.set(f, arr);
      } else {
        ungrouped.push(lst);
      }
    }
    return {
      ungrouped,
      peopleAgenda,
      folders: Array.from(folderMap.entries()).map(([name, items]) => ({ name, items })),
      folderNames: Array.from(folderMap.keys()),
    };
  });
  let newTagName = $state("");
  let draggedTagUid = $state<string | null>(null);
  let dropTargetTagUid = $state<string | null>(null);
  let dropTargetTagZone = $state<"before" | "nest" | "after">("before");
  let dropTargetTagRoot = $state(false);
  let tagNestExpandTimer: ReturnType<typeof setTimeout> | undefined;
  let pointerDragTag = $state<{
    uid: string;
    label: string;
    parentUid: string | null;
    startX: number;
    startY: number;
    curX: number;
    curY: number;
    active: boolean;
    pointerType: string;
    pointerId: number;
  } | null>(null);
  let tagHoldTimer: ReturnType<typeof setTimeout> | undefined;
  let suppressNextTagClickUid = $state<string | null>(null);
  let ctxEl: HTMLDivElement | undefined = $state();
  let ctxPos = $state({ x: 8, y: 8 });
  let fltName = $state("");
  let fltPrio = $state("");
  let fltDateScope = $state<CustomFilterDto["date_scope"]>("any");
  let fltAttOnly = $state(false);
  let fltKind = $state<CustomFilterDto["kind"]>("all");
  let sidebarCtx = $state<{ x: number; y: number; target: SidebarCtxTarget } | null>(null);

  // Window Group modal/editor state
  let wgModalOpen = $state(false);
  let wgEditId = $state("");

  $effect(() => {
    if (!filterModalOpen) return;
    return store.pushBackHandler(() => {
      if (!filterModalOpen) return false;
      filterModalOpen = false;
      return true;
    });
  });

  $effect(() => {
    if (!listEditorOpen && !editingListModal) return;
    return store.pushBackHandler(() => {
      if (!listEditorOpen && !editingListModal) return false;
      listEditorOpen = false;
      editingListModal = null;
      return true;
    });
  });

  $effect(() => {
    if (!wgModalOpen) return;
    return store.pushBackHandler(() => {
      if (!wgModalOpen) return false;
      wgModalOpen = false;
      return true;
    });
  });

  function openNewWindowGroupModal() {
    wgEditId = "";
    wgModalOpen = true;
  }

  function openEditWindowGroupModal(grp: WindowGroupDto) {
    wgEditId = grp.id;
    wgModalOpen = true;
  }

  function isGroupPinned(grp: WindowGroupDto): boolean {
    return grp.windows.length > 0 && grp.windows.every((w) => w.always_on_top);
  }

  async function toggleGroup(grp: WindowGroupDto, forceAction?: "toggle" | "show" | "hide") {
    sidebarCtx = null;
    if (grp.windows.length === 0) {
      openEditWindowGroupModal(grp);
      return;
    }
    try {
      const st = await api.toggleWindowGroup(grp.id, "main", forceAction);
      await store.refreshWindowGroupStatuses();
      if (st.state === "active") {
        store.showToast(isEn() ? `Shown group "${grp.name}" (${st.open_count}/${st.total_count})` : `Показана группа «${grp.name}» (${st.open_count}/${st.total_count})`);
      } else if (st.state === "hidden") {
        store.showToast(isEn() ? `Minimized group "${grp.name}"` : `Свёрнута группа «${grp.name}»`);
      } else if (st.state === "closed") {
        store.showToast(isEn() ? `Failed to open windows in group "${grp.name}"` : `Не удалось открыть окна группы «${grp.name}»`);
      }
    } catch (err) {
      store.showToast(isEn() ? `Window group error: ${err instanceof Error ? err.message : String(err)}` : `Ошибка группы окон: ${err instanceof Error ? err.message : String(err)}`);
    }
  }

  async function togglePinGroup(grp: WindowGroupDto) {
    sidebarCtx = null;
    try {
      const next = !isGroupPinned(grp);
      const res = await api.pinWindowGroup(grp.id, next);
      await store.refreshWindowGroups();
      store.showToast(
        isEn()
          ? `${res.pinned ? "Pinned" : "Unpinned"} group "${grp.name}" (${res.affected_count})`
          : `${res.pinned ? "Закреплена" : "Откреплена"} группа «${grp.name}» (${res.affected_count})`,
      );
    } catch (err) {
      store.showToast(isEn() ? `Pin error: ${err instanceof Error ? err.message : String(err)}` : `Ошибка закрепления: ${err instanceof Error ? err.message : String(err)}`);
    }
  }

  async function updateGroupLayout(grp: WindowGroupDto) {
    sidebarCtx = null;
    try {
      await api.updateWindowGroupLayout(grp.id);
      await store.refreshWindowGroups();
      store.showToast(isEn() ? `Saved window positions for "${grp.name}"` : `Позиции окон группы «${grp.name}» обновлены`);
    } catch (err) {
      store.showToast(isEn() ? `Layout update error: ${err instanceof Error ? err.message : String(err)}` : `Ошибка обновления позиций: ${err instanceof Error ? err.message : String(err)}`);
    }
  }

  async function removeWindowGroup(id: string) {
    sidebarCtx = null;
    try {
      await api.deleteWindowGroup(id);
      await store.refreshWindowGroups();
      store.showToast(isEn() ? "Window group deleted" : "Группа окон удалена");
    } catch (err) {
      store.showToast(isEn() ? `Delete group error: ${err instanceof Error ? err.message : String(err)}` : `Ошибка удаления группы: ${err instanceof Error ? err.message : String(err)}`);
    }
  }

  onMount(() => {
    const iv = setInterval(() => {
      if (
        platform.caps.window_groups &&
        store.windowGroups.length > 0 &&
        typeof document !== "undefined" &&
        document.visibilityState === "visible" &&
        document.hasFocus()
      ) {
        void store.refreshWindowGroupStatuses().catch(() => {});
      }
    }, 10000);
    const onFocus = () => {
      if (platform.caps.window_groups && store.windowGroups.length > 0) {
        void store.refreshWindowGroupStatuses().catch(() => {});
      }
    };
    window.addEventListener("focus", onFocus);
    return () => {
      clearInterval(iv);
      window.removeEventListener("focus", onFocus);
    };
  });

  let sectionOrder = $derived<SidebarSectionId[]>(
    store.appPrefs.sidebar_section_order?.length
      ? store.appPrefs.sidebar_section_order
      : ["smart", "lists", "filters", "tags", "window_groups"],
  );

  function openSidebarCtx(e: MouseEvent, target: SidebarCtxTarget) {
    e.preventDefault();
    e.stopPropagation();
    popoverMgr.close();
    ctxPos = clampFixedMenu(ctxEl, e.clientX, e.clientY, 8);
    sidebarCtx = { x: e.clientX, y: e.clientY, target };
    void tick().then(() => {
      if (!sidebarCtx) return;
      ctxPos = clampFixedMenu(ctxEl, e.clientX, e.clientY, 8);
      ctxEl?.focus();
    });
  }

  async function submitCreateTag(e: Event) {
    e.preventDefault();
    const label = newTagName.trim().replace(/^#/, "");
    if (!label) return;
    const tg = await api.createTag(label);
    newTagName = "";
    creatingTag = false;
    await store.notifyMutated({ sync: true, invalidate: true, sidebar: true });
    openTasksView({ kind: "tag", uid: tg.uid });
  }

  function siblingParentOf(tag: TagDto, known: Set<string>): string | null {
    return tag.parent_uid && known.has(tag.parent_uid) && tag.parent_uid !== tag.uid ? tag.parent_uid : null;
  }

  function isTagDescendant(candidateUid: string, ancestorUid: string): boolean {
    const allTags = store.sidebar?.tags ?? [];
    const byUid = new Map(allTags.map((t) => [t.uid, t]));
    let cur: string | null | undefined = byUid.get(candidateUid)?.parent_uid;
    let guard = 0;
    while (cur && guard++ < 64) {
      if (cur === ancestorUid) return true;
      cur = byUid.get(cur)?.parent_uid;
    }
    return false;
  }

  async function handleTagMoveDrop(srcUid: string, targetUid: string | null, zone: "before" | "nest" | "after" | "root") {
    if (!srcUid) return;
    if (targetUid && srcUid === targetUid) return;
    const allTags = store.sidebar?.tags ?? [];
    const known = new Set(allTags.map((t) => t.uid));
    if (zone === "root") {
      const siblings = allTags
        .filter((t) => siblingParentOf(t, known) === null && t.uid !== srcUid)
        .map((t) => t.uid);
      siblings.push(srcUid);
      try {
        await api.moveTag(srcUid, null, siblings);
        await store.notifyMutated({ sync: true, invalidate: true, sidebar: true });
      } catch (err) {
        store.showToast(String(err));
      }
      return;
    }
    if (!targetUid) return;
    const targetTag = allTags.find((t) => t.uid === targetUid);
    if (!targetTag) return;
    if (zone === "nest") {
      if (isTagDescendant(targetUid, srcUid)) {
        store.showToast(isEn() ? "Cannot move a tag into its own child" : "Нельзя вложить метку в саму себя или потомка");
        return;
      }
      const childSibs = allTags
        .filter((t) => siblingParentOf(t, known) === targetUid && t.uid !== srcUid)
        .map((t) => t.uid);
      childSibs.push(srcUid);
      try {
        await api.moveTag(srcUid, targetUid, childSibs);
        expandedTags = { ...expandedTags, [targetUid]: true };
        await store.notifyMutated({ sync: true, invalidate: true, sidebar: true });
      } catch (err) {
        store.showToast(String(err));
      }
      return;
    }
    const parentUid = siblingParentOf(targetTag, known);
    if (parentUid && (parentUid === srcUid || isTagDescendant(parentUid, srcUid))) {
      store.showToast(isEn() ? "Cannot move a tag into its own child" : "Нельзя вложить метку в саму себя или потомка");
      return;
    }
    const siblings = allTags
      .filter((t) => siblingParentOf(t, known) === parentUid && t.uid !== srcUid)
      .map((t) => t.uid);
    const targetIdx = siblings.indexOf(targetTag.uid);
    if (targetIdx === -1) return;
    siblings.splice(zone === "after" ? targetIdx + 1 : targetIdx, 0, srcUid);
    try {
      await api.moveTag(srcUid, parentUid, siblings);
      await store.notifyMutated({ sync: true, invalidate: true, sidebar: true });
    } catch (err) {
      store.showToast(String(err));
    }
  }

  function clearTagHoldTimer() {
    if (tagHoldTimer) {
      clearTimeout(tagHoldTimer);
      tagHoldTimer = undefined;
    }
  }

  function startTagPointerDrag(e: PointerEvent, tag: TagDto) {
    if (e.button !== 0 && e.pointerType === "mouse") return;
    const el = e.target as HTMLElement | null;
    if (el?.closest(".tree-chev")) return;
    clearTagHoldTimer();
    const known = new Set((store.sidebar?.tags ?? []).map((t) => t.uid));
    const pType = e.pointerType || "mouse";
    const isTouchLike = pType === "touch" || pType === "pen";
    const nextState = {
      uid: tag.uid,
      label: tag.label,
      parentUid: siblingParentOf(tag, known),
      startX: e.clientX,
      startY: e.clientY,
      curX: e.clientX,
      curY: e.clientY,
      active: false,
      pointerType: pType,
      pointerId: e.pointerId,
    };
    pointerDragTag = nextState;
    if (isTouchLike) {
      tagHoldTimer = setTimeout(() => {
        tagHoldTimer = undefined;
        if (pointerDragTag && pointerDragTag.uid === tag.uid && !pointerDragTag.active) {
          pointerDragTag = { ...pointerDragTag, active: true };
          draggedTagUid = tag.uid;
          try {
            navigator.vibrate?.(18);
          } catch {
            // ignore
          }
        }
      }, 450);
    }
  }

  function handleWindowPointerMove(e: PointerEvent) {
    if (!pointerDragTag || e.pointerId !== pointerDragTag.pointerId) return;
    const dist = Math.hypot(e.clientX - pointerDragTag.startX, e.clientY - pointerDragTag.startY);
    const isTouchLike = pointerDragTag.pointerType === "touch" || pointerDragTag.pointerType === "pen";
    if (!pointerDragTag.active) {
      if (isTouchLike) {
        if (dist > 8) {
          clearTagHoldTimer();
          pointerDragTag = null;
          draggedTagUid = null;
          dropTargetTagUid = null;
        }
        return;
      }
      if (dist >= 6) {
        pointerDragTag = { ...pointerDragTag, active: true, curX: e.clientX, curY: e.clientY };
        draggedTagUid = pointerDragTag.uid;
      } else {
        return;
      }
    } else {
      if (isTouchLike) e.preventDefault();
      pointerDragTag = { ...pointerDragTag, curX: e.clientX, curY: e.clientY };
    }
    const under = document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null;
    const rootZone = under?.closest?.(".tag-root-drop-zone") as HTMLElement | null;
    if (rootZone) {
      dropTargetTagRoot = true;
      dropTargetTagUid = null;
      if (tagNestExpandTimer) {
        clearTimeout(tagNestExpandTimer);
        tagNestExpandTimer = undefined;
      }
      return;
    }
    dropTargetTagRoot = false;
    const row = under?.closest?.(".tag-tree-row") as HTMLElement | null;
    const hitUid = row?.dataset?.tagUid ?? null;
    if (hitUid && hitUid !== pointerDragTag.uid && !isTagDescendant(hitUid, pointerDragTag.uid) && row) {
      const rect = row.getBoundingClientRect();
      const relY = (e.clientY - rect.top) / Math.max(1, rect.height);
      const nextZone: "before" | "nest" | "after" = relY < 0.25 ? "before" : relY > 0.75 ? "after" : "nest";
      if (dropTargetTagUid !== hitUid || dropTargetTagZone !== nextZone) {
        if (tagNestExpandTimer) {
          clearTimeout(tagNestExpandTimer);
          tagNestExpandTimer = undefined;
        }
        if (nextZone === "nest") {
          tagNestExpandTimer = setTimeout(() => {
            expandedTags = { ...expandedTags, [hitUid]: true };
          }, 550);
        }
      }
      dropTargetTagUid = hitUid;
      dropTargetTagZone = nextZone;
    } else {
      dropTargetTagUid = null;
      dropTargetTagZone = "before";
      if (tagNestExpandTimer) {
        clearTimeout(tagNestExpandTimer);
        tagNestExpandTimer = undefined;
      }
    }
  }

  function handleWindowPointerUp() {
    clearTagHoldTimer();
    if (tagNestExpandTimer) {
      clearTimeout(tagNestExpandTimer);
      tagNestExpandTimer = undefined;
    }
    if (!pointerDragTag) return;
    const drag = pointerDragTag;
    const tgtUid = dropTargetTagUid;
    const zone = dropTargetTagZone;
    const toRoot = dropTargetTagRoot;
    pointerDragTag = null;
    draggedTagUid = null;
    dropTargetTagUid = null;
    dropTargetTagZone = "before";
    dropTargetTagRoot = false;
    if (drag.active) {
      suppressNextTagClickUid = drag.uid;
      setTimeout(() => {
        if (suppressNextTagClickUid === drag.uid) suppressNextTagClickUid = null;
      }, 280);
      if (toRoot) {
        void handleTagMoveDrop(drag.uid, null, "root");
      } else if (tgtUid && tgtUid !== drag.uid) {
        void handleTagMoveDrop(drag.uid, tgtUid, zone);
      }
    }
  }

  let syncIntervalOptions = $derived<{ id: SyncIntervalMode; label: string }[]>([
    { id: "manual_only", label: isEn() ? "Manual only" : "Только вручную" },
    { id: "on_change", label: isEn() ? "On change (1 min)" : "При изменении (1 мин)" },
    { id: "1m", label: isEn() ? "Every 1 minute" : "Каждую 1 минуту" },
    { id: "5m", label: isEn() ? "Every 5 minutes" : "Каждые 5 минут" },
    { id: "15m", label: isEn() ? "Every 15 minutes" : "Каждые 15 минут" },
    { id: "30m", label: isEn() ? "Every 30 minutes" : "Каждые 30 минут" },
  ]);

  function currentViewToken(v: SmartView): string {
    if (v.kind === "list") return `list:${v.uid}`;
    if (v.kind === "tag") return `tag:${v.uid}`;
    if (v.kind === "filter") return `filter:${v.id}`;
    return v.kind;
  }

  async function openInSeparateWindow(target: SidebarCtxTarget) {
    sidebarCtx = null;
    if (target.kind === "window_group" || target.kind === "sync_interval") return;
    if (target.kind === "rail") {
      if (target.tab === "calendar") {
        await api.openPopoutWindow("calendar", "calendar", isEn() ? "TickLite — Calendar" : "TickLite — Календарь", false);
      } else if (target.tab === "pomodoro") {
        await api.openPopoutWindow("pomodoro", "pomodoro", isEn() ? "TickLite — Pomodoro" : "TickLite — Помодоро", false);
      } else if (target.tab === "habits") {
        await api.openPopoutWindow("habits", "habits", isEn() ? "TickLite — Habits" : "TickLite — Привычки", false);
      } else {
        const tok = currentViewToken(store.currentView);
        await api.openPopoutWindow("view", tok, store.viewTitle(), false);
      }
      return;
    }
    await api.openPopoutWindow("view", target.token, target.label, false);
  }

  async function exportSidebarMarkdown(view: SmartView, title: string, copyOnly = false) {
    sidebarCtx = null;
    try {
      if (copyOnly || !isTauriRuntime()) {
        const md = await api.exportViewMarkdown(view, title);
        await navigator.clipboard?.writeText(md);
        store.showToast(isEn() ? `"${title}" copied as Markdown` : `«${title}» скопировано в Markdown`);
        return;
      }
      const safe = title.replace(/[\\/:*?"<>|]+/g, "_").slice(0, 48) || "ticklite_list";
      const path = await saveDialog({
        defaultPath: `${safe}.md`,
        filters: [{ name: "Markdown", extensions: ["md"] }],
      });
      if (!path) return;
      await api.exportViewMarkdown(view, title, path);
      store.showToast(isEn() ? `Saved to ${path}` : `Сохранено в ${path}`);
    } catch (err) {
      store.showToast(isEn() ? `Markdown export error: ${err}` : `Ошибка экспорта MD: ${err}`);
    }
  }

  function loadExpandedTags(): Record<string, boolean> {
    if (typeof localStorage === "undefined") return {};
    try {
      return JSON.parse(localStorage.getItem("ticklite_expanded_tags") || "{}") || {};
    } catch {
      return {};
    }
  }

  let expandedTags = $state<Record<string, boolean>>(loadExpandedTags());

  let allSidebarSectionsCollapsed = $derived.by(() => {
    const wgClosed = !platform.caps.window_groups || !windowGroupsExpanded;
    const anyFolderOpen = folderGroupedLists.folderNames.some((f) => !collapsedFolders[f]);
    const anyTagBranchOpen = Object.values(expandedTags).some(Boolean);
    return !listsExpanded && !filtersExpanded && !tagsExpanded && wgClosed && !anyFolderOpen && !anyTagBranchOpen;
  });

  function toggleAllSidebarSections() {
    const collapse = !allSidebarSectionsCollapsed;
    listsExpanded = !collapse;
    filtersExpanded = !collapse;
    tagsExpanded = !collapse;
    if (platform.caps.window_groups) {
      windowGroupsExpanded = !collapse;
    }
    const nextFolders: Record<string, boolean> = {};
    for (const f of folderGroupedLists.folderNames) {
      nextFolders[f] = collapse;
    }
    collapsedFolders = nextFolders;
    if (collapse) {
      expandedTags = {};
    } else {
      const nextTags: Record<string, boolean> = {};
      for (const tg of store.sidebar?.tags ?? []) {
        if (tg.parent_uid) nextTags[tg.parent_uid] = true;
      }
      expandedTags = nextTags;
    }
    if (typeof localStorage !== "undefined") {
      localStorage.setItem("ticklite_expanded_tags", JSON.stringify(expandedTags));
    }
  }

  function toggleTagExpand(uid: string, e: MouseEvent) {
    e.stopPropagation();
    const next = { ...expandedTags, [uid]: !expandedTags[uid] };
    expandedTags = next;
    if (typeof localStorage !== "undefined") {
      localStorage.setItem("ticklite_expanded_tags", JSON.stringify(next));
    }
  }

  function isSmartVisible(key: string, count: number): boolean {
    const mode = store.appPrefs.smart_list_visibility[key] ?? "show";
    if (mode === "hide") return false;
    if (mode === "show_if_nonempty") return count > 0;
    return true;
  }

  function isViewActive(view: SmartView): boolean {
    if (store.activeTab !== "tasks") return false;
    if (store.currentView.kind !== view.kind) return false;
    if (view.kind === "list" && store.currentView.kind === "list") return view.uid === store.currentView.uid;
    if (view.kind === "tag" && store.currentView.kind === "tag") return view.uid === store.currentView.uid;
    if (view.kind === "filter" && store.currentView.kind === "filter") return view.id === store.currentView.id;
    return true;
  }

  async function saveNewFilter(e: Event) {
    e.preventDefault();
    const name = fltName.trim();
    if (!name) return;
    const saved = await api.saveCustomFilter({
      id: "",
      name,
      color: "#9A7CE0",
      list_uids: [],
      tags: [],
      priorities: fltPrio ? [fltPrio] : [],
      date_scope: fltDateScope,
      only_with_attachments: fltAttOnly,
      kind: fltKind,
    });
    fltName = "";
    fltPrio = "";
    fltDateScope = "any";
    fltAttOnly = false;
    fltKind = "all";
    filterModalOpen = false;
    await Promise.all([
      store.refreshFilters(),
      store.notifyMutated({ sync: true, invalidate: true, sidebar: true }),
    ]);
    openTasksView({ kind: "filter", id: saved.id });
  }

  async function deleteFilter(id: string, e: MouseEvent) {
    e.stopPropagation();
    await api.deleteCustomFilter(id);
    await Promise.all([
      store.refreshFilters(),
      store.notifyMutated({ sync: true, invalidate: true, sidebar: true }),
    ]);
    if (store.currentView.kind === "filter" && store.currentView.id === id) {
      openTasksView({ kind: "today" });
    }
  }

  function openTasksView(view: SmartView) {
    store.activeTab = "tasks";
    store.mobileDrawerOpen = false;
    store.loadView(view);
  }

  interface FlatTagNode {
    tag: TagDto;
    depth: number;
    hasChildren: boolean;
  }

  function buildFlatTagTree(tags: TagDto[], expanded: Record<string, boolean>): FlatTagNode[] {
    const byParent = new Map<string | null, TagDto[]>();
    const knownUids = new Set(tags.map((t) => t.uid));
    for (const t of tags) {
      const p = t.parent_uid && knownUids.has(t.parent_uid) && t.parent_uid !== t.uid ? t.parent_uid : null;
      const arr = byParent.get(p) ?? [];
      arr.push(t);
      byParent.set(p, arr);
    }

    const out: FlatTagNode[] = [];
    const visited = new Set<string>();
    function walk(parent: string | null, depth: number) {
      if (depth > 8) return;
      for (const t of byParent.get(parent) ?? []) {
        if (visited.has(t.uid)) continue;
        visited.add(t.uid);
        const kids = byParent.get(t.uid) ?? [];
        const hasChildren = kids.length > 0;
        out.push({ tag: t, depth, hasChildren });
        if (hasChildren && expanded[t.uid]) {
          walk(t.uid, depth + 1);
        }
      }
    }
    walk(null, 0);
    return out;
  }

  let pinnedTags = $derived((store.sidebar?.tags ?? []).filter((t) => t.pinned));
  let flatTags = $derived(buildFlatTagTree(store.sidebar?.tags ?? [], expandedTags));

  async function togglePinTag(tag: TagDto) {
    sidebarCtx = null;
    await api.toggleTagPin(tag.uid);
    await store.notifyMutated({ sync: true, invalidate: true, sidebar: true });
  }
  let focusActive = $derived(
    Boolean(store.focus && store.focus.phase !== "idle"),
  );
  let focusRunning = $derived(Boolean(store.focus?.running));
  let focusIsBreak = $derived(
    store.focus?.phase === "short_break" || store.focus?.phase === "long_break",
  );
  let focusProgress = $derived.by(() => {
    const f = store.focus;
    if (!f || f.phase === "idle") return 0;
    if (f.target_secs > 0) return Math.max(0, Math.min(1, f.elapsed_secs / f.target_secs));
    return f.running ? 0.35 : 0;
  });
  let focusMinsBadge = $derived.by(() => {
    const f = store.focus;
    if (!f || f.phase === "idle") return "";
    // BL-121: Hide badge whenever timer is stopped/idle at 0 elapsed seconds in any mode.
    if (!f.running && f.elapsed_secs === 0) return "";
    const secs = f.mode === "stopwatch" ? f.elapsed_secs : f.remaining_secs;
    return `${Math.max(1, Math.ceil(secs / 60))}`;
  });

  async function toggleMiniDockVisible() {
    try {
      const next = !store.appPrefs.show_window_dock;
      await api.setWindowDockVisible(next);
      await store.refreshAppPrefs();
    } catch (err) {
      store.showToast(isEn() ? `Mini-Dock error: ${err instanceof Error ? err.message : String(err)}` : `Ошибка Mini-Dock: ${err instanceof Error ? err.message : String(err)}`);
    }
  }

  async function recenterMiniDock() {
    try {
      await api.showAndRecenterWindowDock();
      await store.refreshAppPrefs();
    } catch (err) {
      store.showToast(isEn() ? `Mini-Dock error: ${err instanceof Error ? err.message : String(err)}` : `Ошибка Mini-Dock: ${err instanceof Error ? err.message : String(err)}`);
    }
  }

  function toggleAiForActiveTab() {
    if (store.aiPanelOpen) {
      store.aiPanelOpen = false;
      return;
    }
    if (store.activeTab === "calendar") {
      store.openAiPanel("calendar", null, isEn() ? "Calendar & schedule" : "Календарь и расписание");
    } else if (store.activeTab === "pomodoro") {
      store.openAiPanel("pomodoro", null, isEn() ? "Pomodoro & focus" : "Pomodoro и фокус");
    } else if (store.activeTab === "habits") {
      store.openAiPanel("habits", null, isEn() ? "Habit tracker" : "Трекер привычек");
    } else if (store.activeTab === "statistics") {
      store.openAiPanel("statistics", null, isEn() ? "Productivity analytics" : "Аналитика продуктивности");
    } else if (store.selectedDetail) {
      store.openAiPanel("task", store.selectedDetail.uid, store.selectedDetail.title);
    } else if (store.currentView.kind === "list") {
      store.openAiPanel("list", store.currentView.uid, store.viewTitle());
    } else if (store.currentView.kind === "today") {
      store.openAiPanel("today", null, isEn() ? "Today" : "Сегодня");
    } else if (store.currentView.kind === "next7_days") {
      store.openAiPanel("next7_days", null, isEn() ? "Next 7 days" : "Следующие 7 дней");
    } else if (store.currentView.kind === "notes") {
      store.openAiPanel("notes", null, isEn() ? "Notes" : "Заметки");
    } else if (store.currentView.kind === "inbox") {
      store.openAiPanel("inbox", null, isEn() ? "Inbox" : "Входящие");
    } else {
      store.openAiPanel("all", null, store.viewTitle());
    }
  }
  let drawerSwipeStartX = 0;
  let drawerSwipeStartY = 0;

  function onWindowTouchStart(e: TouchEvent) {
    if (e.touches.length !== 1) return;
    const t0 = e.touches[0];
    drawerSwipeStartX = t0.clientX;
    drawerSwipeStartY = t0.clientY;
  }

  function onWindowTouchEnd(e: TouchEvent) {
    if (e.changedTouches.length !== 1) return;
    if (!document.documentElement.classList.contains("is-mobile-ui")) return;
    const t1 = e.changedTouches[0];
    const dx = t1.clientX - drawerSwipeStartX;
    const dy = Math.abs(t1.clientY - drawerSwipeStartY);
    if (dy > 48 || Math.abs(dx) < 56) return;
    if (!store.mobileDrawerOpen && drawerSwipeStartX < 28 && dx > 56) {
      store.mobileDrawerOpen = true;
    } else if (store.mobileDrawerOpen && dx < -56) {
      store.mobileDrawerOpen = false;
    }
  }
</script>

<svelte:window
  onclick={() => (sidebarCtx = null)}
  onkeydown={(e) => e.key === "Escape" && (sidebarCtx = null)}
  onpointermove={handleWindowPointerMove}
  onpointerup={handleWindowPointerUp}
  onpointercancel={handleWindowPointerUp}
  ontouchstart={onWindowTouchStart}
  ontouchend={onWindowTouchEnd}
/>

{#if store.mobileDrawerOpen}
  <div class="mobile-drawer-scrim" role="presentation" onclick={() => (store.mobileDrawerOpen = false)}></div>
{/if}

<aside
  class="sidebar"
  class:mobile-open={store.mobileDrawerOpen}
  class:nav-collapsed={navCollapsed && !compactOverlay}
  class:nav-overlay={compactOverlay}
  style="width: {navCollapsed && !compactOverlay ? 48 : width}px;"
>
  <div class="rail">
    {#if navCollapsed && onToggleNav}
      <button
        type="button"
        class="rail-btn expand-nav-btn"
        onclick={onToggleNav}
        title={isEn() ? "Expand lists and categories panel" : "Развернуть панель списков и категорий"}
      >
        <Icon name="chevrons-right" size={17} />
      </button>
    {/if}
    <button
      class="rail-btn"
      class:active={store.activeTab === "tasks"}
      onclick={() => {
        store.activeTab = "tasks";
        store.mobileDrawerOpen = false;
      }}
      oncontextmenu={(e) => openSidebarCtx(e, { kind: "rail", tab: "tasks", label: t("tasksAndNotes") })}
      title={`${t("tasksAndNotes")} (${isEn() ? "Right-click: separate window" : "ПКМ — в отдельном окне"})`}
    >
      <Icon name="check-square" size={18} />
    </button>
    {#if store.appPrefs.enabled_modules.calendar}
      <button
        class="rail-btn"
        class:active={store.activeTab === "calendar"}
        onclick={() => {
          store.activeTab = "calendar";
          store.mobileDrawerOpen = false;
        }}
        oncontextmenu={(e) => openSidebarCtx(e, { kind: "rail", tab: "calendar", label: t("calendar") })}
        title={`${t("calendar")} (${isEn() ? "Right-click: separate window" : "ПКМ — в отдельном окне"})`}
      >
        <Icon name="calendar" size={18} />
      </button>
    {/if}
    {#if store.appPrefs.enabled_modules.pomodoro}
      <button
        class="rail-btn pomo-rail-btn"
        class:active={store.activeTab === "pomodoro"}
        class:pomo-active={focusActive}
        class:pomo-running={focusRunning}
        class:pomo-break={focusIsBreak}
        onclick={() => {
          store.activeTab = "pomodoro";
          store.mobileDrawerOpen = false;
          store.refreshFocus();
        }}
        oncontextmenu={(e) => openSidebarCtx(e, { kind: "rail", tab: "pomodoro", label: t("pomodoro") })}
        title={focusActive
          ? `${t("pomodoro")} — ${focusIsBreak ? (isEn() ? "break" : "перерыв") : focusRunning ? (isEn() ? "focusing" : "идёт фокус") : (isEn() ? "paused" : "на паузе")} (${focusMinsBadge}${isEn() ? "m" : "м"}) · ${isEn() ? "Right-click: separate window" : "ПКМ — в отдельном окне"}`
          : `${t("pomodoro")} (${isEn() ? "Right-click: separate window" : "ПКМ — в отдельном окне"})`}
      >
        {#if focusActive}
          <svg class="pomo-rail-ring" viewBox="0 0 36 36" aria-hidden="true">
            <circle class="pr-track" cx="18" cy="18" r="15" />
            <circle
              class="pr-fill"
              cx="18"
              cy="18"
              r="15"
              style="stroke-dasharray: 94.25; stroke-dashoffset: {94.25 * (1 - focusProgress)};"
            />
          </svg>
        {/if}
        <Icon name="pomodoro" size={18} />
        {#if focusMinsBadge}
          <span class="pomo-rail-badge tabular">{focusMinsBadge}</span>
        {/if}
      </button>
    {/if}
    {#if store.appPrefs.enabled_modules.habits}
      <button
        class="rail-btn"
        class:active={store.activeTab === "habits"}
        onclick={() => {
          store.activeTab = "habits";
          store.mobileDrawerOpen = false;
          store.refreshHabits();
        }}
        oncontextmenu={(e) => openSidebarCtx(e, { kind: "rail", tab: "habits", label: t("habits") })}
        title={`${t("habits")} (${isEn() ? "Right-click: separate window" : "ПКМ — в отдельном окне"})`}
      >
        <Icon name="habits" size={18} />
      </button>
    {/if}
    {#if store.appPrefs.enabled_modules.statistics !== false}
      <button
        class="rail-btn"
        class:active={store.activeTab === "statistics"}
        onclick={() => {
          store.activeTab = "statistics";
          store.mobileDrawerOpen = false;
        }}
        title={isEn() ? "Statistics & analytics" : "Статистика и аналитика"}
      >
        <Icon name="bar-chart" size={18} />
      </button>
    {/if}
    {#if store.appPrefs.enabled_modules.ai_agent}
      <button
        class="rail-btn"
        class:active={store.aiPanelOpen}
        onclick={toggleAiForActiveTab}
        title={isEn() ? "AI assistant (Proposal-First)" : "AI-ассистент (Proposal-First)"}
      >
        <Icon name="sparkles" size={18} />
      </button>
    {/if}
    <button
      class="rail-btn"
      class:active={jediEnabled}
      onclick={() => void toggleJediFromSidebar()}
      oncontextmenu={(e) => {
        e.preventDefault();
        store.settingsSection = "more";
        store.settingsDirectOpen = true;
        store.settingsModalOpen = true;
      }}
      aria-label={t("jediEdition")}
      aria-pressed={jediEnabled}
      title={`${t("jediEdition")}: ${jediEnabled ? (isEn() ? "ON (click to turn off · right-click: settings)" : "ВКЛ (клик — выключить · ПКМ — настройки)") : (isEn() ? "OFF (click to enable · right-click: settings)" : "ВЫКЛ (клик — включить · ПКМ — настройки)")}`}
    >
      <Icon name="jedi" size={18} />
    </button>

    <div class="rail-spacer"></div>

    <button
      class="rail-btn sync-rail-btn"
      class:spinning={store.syncing}
      class:has-error={Boolean(store.lastSyncError)}
      onclick={() => void store.runSyncNow(true)}
      oncontextmenu={(e) => openSidebarCtx(e, { kind: "sync_interval" })}
      title={store.lastSyncError
        ? (isEn() ? `Sync error: ${store.lastSyncError} (Click: retry · Right-click: schedule)` : `Ошибка синхронизации: ${store.lastSyncError} (ЛКМ — повторить, ПКМ — расписание)`)
        : store.syncConfigured
          ? (isEn() ? `Sync (pending: ${store.pendingSyncOps}). Click: now · Right-click: interval` : `Синхронизация (ожидает: ${store.pendingSyncOps}). ЛКМ — сейчас, ПКМ — интервал`)
          : (isEn() ? "Sync not configured (click to open settings)" : "Синхронизация не настроена (нажмите, чтобы открыть настройки)")}
    >
      <Icon name="refresh" size={17} />
      {#if store.pendingSyncOps > 0}
        <span class="sync-badge tabular">{store.pendingSyncOps > 99 ? "99+" : store.pendingSyncOps}</span>
      {/if}
    </button>
    <button
      class="rail-btn"
      onclick={() => (store.commandPaletteOpen = true)}
      title="{t('search')} (Ctrl+K)"
    >
      <Icon name="search" size={17} />
    </button>
    {#if store.hasAppLockPin}
      <button
        class="rail-btn"
        onclick={() => (store.appLocked = true)}
        title={isEn() ? "Lock app (Ctrl+Alt+L)" : "Заблокировать приложение (Ctrl+Alt+L)"}
      >
        <Icon name="lock" size={17} />
      </button>
    {/if}
    <button
      class="rail-btn"
      onclick={() => (store.settingsModalOpen = true)}
      title={t("settings")}
    >
      <Icon name="settings" size={17} />
    </button>
  </div>

  {#if !navCollapsed || compactOverlay || store.mobileDrawerOpen}
    {#if compactOverlay && onToggleNav}
      <div class="sidebar-overlay-scrim" role="presentation" onclick={onToggleNav}></div>
    {/if}
    <div class="nav-col" class:overlay={compactOverlay}>
      <div class="brand" data-tauri-drag-region>
        <span class="brand-left" data-tauri-drag-region>
          <span class="brand-logo" aria-hidden="true">
            <svg width="24" height="24" viewBox="0 0 24 24" fill="none">
              <defs>
                <filter id="tl-neon-glow" x="-40%" y="-40%" width="180%" height="180%">
                  <feGaussianBlur stdDeviation="1.1" result="b" />
                  <feMerge>
                    <feMergeNode in="b" />
                    <feMergeNode in="SourceGraphic" />
                  </feMerge>
                </filter>
              </defs>
              <path
                d="M21 10.1 A9.2 9.2 0 1 1 16.9 4.2"
                stroke="var(--accent)"
                stroke-width="2.1"
                stroke-linecap="round"
                filter="url(#tl-neon-glow)"
              />
              <path
                d="M7.6 11.8 L11.1 15.5 L20.8 4.8"
                stroke="#FFFFFF"
                stroke-width="2.4"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
          </span>
          <span class="brand-name" data-tauri-drag-region>TickLite</span>
        </span>
        <div class="mobile-drawer-acts">
          <button
            type="button"
            class="mdr-btn"
            class:active={allSidebarSectionsCollapsed}
            onclick={toggleAllSidebarSections}
            aria-label={allSidebarSectionsCollapsed ? (isEn() ? "Expand all sections" : "Развернуть все разделы") : (isEn() ? "Collapse all sections" : "Свернуть все разделы")}
            title={allSidebarSectionsCollapsed ? (isEn() ? "Expand all sections" : "Развернуть все разделы") : (isEn() ? "Collapse all sections" : "Свернуть все разделы")}
          >
            <Icon name={allSidebarSectionsCollapsed ? "expand-all" : "collapse-all"} size={17} />
          </button>
          <button
            type="button"
            class="mdr-btn"
            onclick={() => {
              store.mobileDrawerOpen = false;
              store.commandPaletteOpen = true;
            }}
            aria-label={t("search")}
            title={t("search")}
          >
            <Icon name="search" size={18} />
          </button>
          <button
            type="button"
            class="mdr-btn sync-rail-btn"
            class:spinning={store.syncing}
            class:has-error={Boolean(store.lastSyncError)}
            onclick={() => void store.runSyncNow(true)}
            aria-label={t("sync")}
            title={t("sync")}
          >
            <Icon name="refresh" size={18} />
            {#if store.pendingSyncOps > 0}
              <span class="sync-badge tabular">{store.pendingSyncOps > 99 ? "99+" : store.pendingSyncOps}</span>
            {/if}
          </button>
          <button
            type="button"
            class="mdr-btn"
            onclick={() => {
              store.mobileDrawerOpen = false;
              store.settingsSection = "integrations";
              store.settingsModalOpen = true;
            }}
            aria-label={t("settings")}
            title={t("settings")}
          >
            <Icon name="settings" size={18} />
          </button>
        </div>
        {#if onToggleNav}
          <div class="brand-desk-acts">
            <button
              type="button"
              class="nav-collapse-btn"
              class:active={allSidebarSectionsCollapsed}
              onclick={toggleAllSidebarSections}
              title={allSidebarSectionsCollapsed ? (isEn() ? "Expand all sections" : "Развернуть все разделы") : (isEn() ? "Collapse all sections" : "Свернуть все разделы")}
              aria-label={allSidebarSectionsCollapsed ? (isEn() ? "Expand all sections" : "Развернуть все разделы") : (isEn() ? "Collapse all sections" : "Свернуть все разделы")}
            >
              <Icon name={allSidebarSectionsCollapsed ? "expand-all" : "collapse-all"} size={14} />
            </button>
            <button
              type="button"
              class="nav-collapse-btn"
              onclick={onToggleNav}
              title={isEn() ? "Collapse lists panel" : "Свернуть панель списков"}
            >
              <Icon name="chevrons-left" size={14} />
            </button>
          </div>
        {/if}
      </div>

    <div class="nav-scroll">
      <div class="mobile-drawer-quick-row">
        {#if store.appPrefs.enabled_modules.statistics !== false}
          <button
            type="button"
            class="mdq-card"
            class:active={store.activeTab === "statistics"}
            onclick={() => {
              store.activeTab = "statistics";
              store.mobileDrawerOpen = false;
            }}
          >
            <Icon name="bar-chart" size={16} color="var(--accent-text)" />
            <span class="mdq-label truncate">{t("statistics")}</span>
            <Icon name="chevron-right" size={13} color="var(--ink-muted)" />
          </button>
        {/if}
        <button
          type="button"
          role="switch"
          aria-checked={jediEnabled}
          aria-label={t("jediEdition")}
          class="mdq-card mdq-jedi"
          class:active={jediEnabled}
          class:span-full={store.appPrefs.enabled_modules.statistics === false}
          onclick={() => void toggleJediFromSidebar()}
        >
          <Icon name="jedi" size={16} color={jediEnabled ? "var(--accent-text)" : "var(--ink-secondary)"} />
          <span class="mdq-label truncate">{isEn() ? "Jedi" : "Джедай"}</span>
          <span class="mdq-switch" class:on={jediEnabled} aria-hidden="true">
            <span class="mdq-knob"></span>
          </span>
        </button>
        {#if jediEnabled}
          <button
            type="button"
            class="mdq-card mdq-rhythm span-full"
            onclick={() => {
              store.mobileDrawerOpen = false;
              store.openJediRitual(null);
            }}
          >
            <Icon name="sun" size={16} color="var(--accent-text)" />
            <span class="mdq-label truncate">{isEn() ? "Daily Rhythm" : "Ритм дня"}</span>
            <span class="mdq-rhythm-sub">{isEn() ? "Morning · Evening · Week" : "Утро · Вечер · Неделя"}</span>
            <Icon name="chevron-right" size={13} color="var(--ink-muted)" />
          </button>
        {/if}
      </div>
      {#if pinnedTags.length > 0}
        <div class="pinned-tags-block">
          <div class="pinned-title">{t("pinnedTags")}</div>
          {#each pinnedTags as ptag (ptag.uid)}
            <button
              class="nav-item pinned-tag-row"
              class:active={isViewActive({ kind: "tag", uid: ptag.uid })}
              onclick={() => openTasksView({ kind: "tag", uid: ptag.uid })}
              oncontextmenu={(e) =>
                openSidebarCtx(e, {
                  kind: "tag",
                  view: { kind: "tag", uid: ptag.uid },
                  token: `tag:${ptag.uid}`,
                  label: `#${ptag.label}`,
                  tag: ptag,
                })
              }
            >
              <span class="nav-label">
                <Icon name="tag" size={13} color={ptag.color || "var(--accent)"} />
                <span class="truncate">{ptag.label}</span>
              </span>
              <span class="nav-right">
                <span class="dot" style="background: {ptag.color || 'var(--accent)'}"></span>
                {#if !hideSidebarCounts}
                  <span class="count tabular">{ptag.open_count > 0 ? ptag.open_count : ""}</span>
                {/if}
              </span>
            </button>
          {/each}
        </div>
      {/if}

      {#each sectionOrder as secId (secId)}
        {#if secId === "smart"}
          <div class="nav-group">
            {#if isSmartVisible("today", store.sidebar?.today ?? 0)}
              <button
                class="nav-item"
                class:active={isViewActive({ kind: "today" })}
                onclick={() => openTasksView({ kind: "today" })}
                oncontextmenu={(e) => openSidebarCtx(e, { kind: "smart", view: { kind: "today" }, token: "today", label: t("today") })}
              >
                <span class="nav-label"><Icon name="sun" size={15} /> <span>{t("today")}</span></span>
                <span class="count tabular">{jediEnabled ? (store.jediMetrics?.must_today_count ?? store.sidebar?.today ?? 0) : (store.sidebar?.today ?? 0)}</span>
              </button>
            {/if}
            {#if isSmartVisible("tomorrow", store.sidebar?.tomorrow ?? 0)}
              <button
                class="nav-item"
                class:active={isViewActive({ kind: "tomorrow" })}
                onclick={() => openTasksView({ kind: "tomorrow" })}
                oncontextmenu={(e) => openSidebarCtx(e, { kind: "smart", view: { kind: "tomorrow" }, token: "tomorrow", label: t("tomorrow") })}
              >
                <span class="nav-label"><Icon name="sunrise" size={15} /> <span>{t("tomorrow")}</span></span>
                {#if !hideSidebarCounts}<span class="count tabular">{store.sidebar?.tomorrow ?? 0}</span>{/if}
              </button>
            {/if}
            {#if isSmartVisible("next7_days", store.sidebar?.next_7_days ?? 0)}
              <button
                class="nav-item"
                class:active={isViewActive({ kind: "next7_days" })}
                onclick={() => openTasksView({ kind: "next7_days" })}
                oncontextmenu={(e) => openSidebarCtx(e, { kind: "smart", view: { kind: "next7_days" }, token: "next7_days", label: t("next7Days") })}
              >
                <span class="nav-label"><Icon name="calendar-week" size={15} /> <span>{t("next7Days")}</span></span>
                {#if !hideSidebarCounts}<span class="count tabular">{store.sidebar?.next_7_days ?? 0}</span>{/if}
              </button>
            {/if}
            {#if isSmartVisible("inbox", store.sidebar?.inbox ?? 0)}
              <button
                class="nav-item"
                class:active={isViewActive({ kind: "inbox" })}
                onclick={() => openTasksView({ kind: "inbox" })}
                oncontextmenu={(e) => openSidebarCtx(e, { kind: "smart", view: { kind: "inbox" }, token: "inbox", label: t("inbox") })}
              >
                <span class="nav-label"><Icon name="inbox" size={15} /> <span>{t("inbox")}</span></span>
                <span class="count tabular">{store.sidebar?.inbox ?? 0}</span>
              </button>
            {/if}
            {#if jediEnabled && isSmartVisible("projects", store.jediMetrics?.active_projects_count ?? 0)}
              <button
                class="nav-item"
                class:active={isViewActive({ kind: "projects" })}
                onclick={() => openTasksView({ kind: "projects" })}
                oncontextmenu={(e) => openSidebarCtx(e, { kind: "smart", view: { kind: "projects" }, token: "projects", label: t("jediProjects") })}
                use:jediHelpAction={{ key: "project", contextMenu: false }}
              >
                <span class="nav-label"><Icon name="folder" size={15} /> <span>{t("jediProjects")}</span></span>
                {#if !hideSidebarCounts}<span class="count tabular">{store.jediMetrics?.active_projects_count ?? 0}</span>{/if}
              </button>
            {/if}
            {#if jediEnabled && isSmartVisible("later", store.sidebar?.later ?? 0)}
              <button
                class="nav-item"
                class:active={isViewActive({ kind: "later" })}
                onclick={() => openTasksView({ kind: "later" })}
                oncontextmenu={(e) => openSidebarCtx(e, { kind: "smart", view: { kind: "later" }, token: "later", label: t("jediLaterView") })}
                use:jediHelpAction={{ key: "later", contextMenu: false }}
              >
                <span class="nav-label"><Icon name="archive" size={15} /> <span>{t("jediLaterView")}</span></span>
                {#if !hideSidebarCounts}<span class="count tabular">{store.sidebar?.later ?? 0}</span>{/if}
              </button>
            {/if}
            {#if store.appPrefs.enabled_modules.notes && isSmartVisible("notes", store.sidebar?.notes ?? 0)}
              <button
                class="nav-item"
                class:active={isViewActive({ kind: "notes" })}
                onclick={() => openTasksView({ kind: "notes" })}
                oncontextmenu={(e) => openSidebarCtx(e, { kind: "smart", view: { kind: "notes" }, token: "notes", label: t("notes") })}
              >
                <span class="nav-label"><Icon name="note" size={15} /> <span>{t("notes")}</span></span>
                {#if !hideSidebarCounts}<span class="count tabular">{store.sidebar?.notes ?? 0}</span>{/if}
              </button>
            {/if}
            {#if isSmartVisible("all_open", store.sidebar?.all_open ?? 0)}
              <button
                class="nav-item"
                class:active={isViewActive({ kind: "all_open" })}
                onclick={() => openTasksView({ kind: "all_open" })}
                oncontextmenu={(e) => openSidebarCtx(e, { kind: "smart", view: { kind: "all_open" }, token: "all_open", label: t("allOpen") })}
              >
                <span class="nav-label"><Icon name="layers" size={15} /> <span>{t("allOpen")}</span></span>
                {#if !hideSidebarCounts}<span class="count tabular">{store.sidebar?.all_open ?? 0}</span>{/if}
              </button>
            {/if}
          </div>

        {:else if secId === "lists"}
          <div class="section-header row-flex">
            <button class="section-toggle" onclick={() => (listsExpanded = !listsExpanded)}>
              <Icon name={listsExpanded ? "chevron-down" : "chevron-right"} size={12} />
              <span>{t("lists")}</span>
            </button>
            <button
              class="sec-add-btn"
              onclick={() => {
                editingListModal = null;
                listEditorOpen = true;
              }}
              title={isEn() ? "Create list" : "Создать список"}
            >
              <Icon name="plus" size={12} />
            </button>
          </div>
          {#if listsExpanded}
            <div class="nav-group">
              {#each folderGroupedLists.ungrouped as lst (lst.uid)}
                <button
                  class="nav-item"
                  class:active={isViewActive({ kind: "list", uid: lst.uid })}
                  onclick={() => openTasksView({ kind: "list", uid: lst.uid })}
                  oncontextmenu={(e) =>
                    openSidebarCtx(e, {
                      kind: "list",
                      view: { kind: "list", uid: lst.uid },
                      token: `list:${lst.uid}`,
                      label: lst.name,
                      list: lst,
                    })
                  }
                  title={isEn() ? "Click: open · Right-click: menu (edit, AI shield, MD)" : "ЛКМ — открыть, ПКМ — меню (редактировать, щит AI, MD)"}
                >
                  <span class="nav-label">
                    <span class="dot" style="background: {lst.color || 'var(--ink-muted)'}"></span>
                    {#if lst.icon}<span class="list-ico">{lst.icon}</span>{/if}
                    <span class="truncate">{lst.name}</span>
                    {#if lst.kind === "note"}
                      <span class="pin-mini" title={isEn() ? "Notes list" : "Список примечаний"}><Icon name="note" size={11} color="var(--accent-text)" /></span>
                    {/if}
                    {#if lst.ai_protected}
                      <span class="pin-mini" title={isEn() ? "List protected by AI shield" : "Список защищён щитом AI"}><Icon name="shield" size={11} color="var(--accent-text)" /></span>
                    {/if}
                  </span>
                  {#if !hideSidebarCounts}<span class="count tabular">{lst.open_count}</span>{/if}
                </button>
              {/each}
              {#each folderGroupedLists.folders as fld (fld.name)}
                <div class="folder-block">
                  <button
                    type="button"
                    class="folder-row"
                    onclick={() => (collapsedFolders = { ...collapsedFolders, [fld.name]: !collapsedFolders[fld.name] })}
                  >
                    <Icon name={collapsedFolders[fld.name] ? "chevron-right" : "chevron-down"} size={11} />
                    <Icon name="folder" size={13} color="var(--accent-text)" />
                    <span class="truncate">{fld.name}</span>
                    {#if !hideSidebarCounts}<span class="count tabular">{fld.items.reduce((s, x) => s + x.open_count, 0)}</span>{/if}
                  </button>
                  {#if !collapsedFolders[fld.name]}
                    <div class="folder-kids">
                      {#each fld.items as lst (lst.uid)}
                        <button
                          class="nav-item"
                          class:active={isViewActive({ kind: "list", uid: lst.uid })}
                          onclick={() => openTasksView({ kind: "list", uid: lst.uid })}
                          oncontextmenu={(e) =>
                            openSidebarCtx(e, {
                              kind: "list",
                              view: { kind: "list", uid: lst.uid },
                              token: `list:${lst.uid}`,
                              label: lst.name,
                              list: lst,
                            })
                          }
                        >
                          <span class="nav-label">
                            <span class="dot" style="background: {lst.color || 'var(--ink-muted)'}"></span>
                            {#if lst.icon}<span class="list-ico">{lst.icon}</span>{/if}
                            <span class="truncate">{lst.name}</span>
                            {#if lst.kind === "note"}
                              <span class="pin-mini" title={isEn() ? "Notes list" : "Список примечаний"}><Icon name="note" size={11} color="var(--accent-text)" /></span>
                            {/if}
                            {#if lst.ai_protected}
                              <span class="pin-mini" title={isEn() ? "List protected by AI shield" : "Список защищён щитом AI"}><Icon name="shield" size={11} color="var(--accent-text)" /></span>
                            {/if}
                          </span>
                          {#if !hideSidebarCounts}<span class="count tabular">{lst.open_count}</span>{/if}
                        </button>
                      {/each}
                    </div>
                  {/if}
                </div>
              {/each}
              {#if folderGroupedLists.peopleAgenda.length > 0}
                <div class="folder-block">
                  <button
                    type="button"
                    class="folder-row"
                    onclick={() => (peopleExpanded = !peopleExpanded)}
                  >
                    <Icon name={peopleExpanded ? "chevron-down" : "chevron-right"} size={11} />
                    <span class="truncate">{t("jediPeopleSection")}</span>
                    {#if !hideSidebarCounts}
                      <span class="count tabular">{folderGroupedLists.peopleAgenda.reduce((s, x) => s + x.open_count, 0)}</span>
                    {/if}
                  </button>
                  {#if peopleExpanded}
                    <div class="folder-kids">
                      {#each folderGroupedLists.peopleAgenda as lst (lst.uid)}
                        <button
                          class="nav-item"
                          class:active={isViewActive({ kind: "list", uid: lst.uid })}
                          onclick={() => openTasksView({ kind: "list", uid: lst.uid })}
                          oncontextmenu={(e) =>
                            openSidebarCtx(e, {
                              kind: "list",
                              view: { kind: "list", uid: lst.uid },
                              token: `list:${lst.uid}`,
                              label: lst.name,
                              list: lst,
                            })
                          }
                        >
                          <span class="nav-label">
                            <span class="dot" style="background: {lst.color || 'var(--ink-muted)'}"></span>
                            {#if lst.icon}<span class="list-ico">{lst.icon}</span>{/if}
                            <span class="truncate">{lst.name}</span>
                          </span>
                          {#if !hideSidebarCounts}<span class="count tabular">{lst.open_count}</span>{/if}
                        </button>
                      {/each}
                    </div>
                  {/if}
                </div>
              {/if}
            </div>
          {/if}

        {:else if secId === "filters"}
          <div class="section-header row-flex">
            <button class="section-toggle" onclick={() => (filtersExpanded = !filtersExpanded)}>
              <Icon name={filtersExpanded ? "chevron-down" : "chevron-right"} size={12} />
              <span>{t("filters")} ({store.customFilters.length})</span>
            </button>
            <button
              class="sec-add-btn"
              onclick={() => (filterModalOpen = !filterModalOpen)}
              title={t("newFilter")}
            >
              <Icon name="plus" size={12} />
            </button>
          </div>
          {#if filterModalOpen}
            <form class="flt-create" onsubmit={saveNewFilter}>
              <input type="text" bind:value={fltName} placeholder={isEn() ? "Filter name..." : "Название фильтра..."} required />
              <div class="flt-row">
                <select bind:value={fltPrio}>
                  <option value="">{isEn() ? "Any priority" : "Любой приор."}</option>
                  <option value="high">{isEn() ? "High" : "Высокий"}</option>
                  <option value="medium">{isEn() ? "Medium" : "Средний"}</option>
                  <option value="low">{isEn() ? "Low" : "Низкий"}</option>
                </select>
                <select bind:value={fltDateScope}>
                  <option value="any">{isEn() ? "Any date" : "Любая дата"}</option>
                  <option value="today">{isEn() ? "Today" : "Сегодня"}</option>
                  <option value="overdue">{isEn() ? "Overdue" : "Просрочено"}</option>
                  <option value="next7">{isEn() ? "7 days" : "7 дней"}</option>
                  <option value="nodate">{isEn() ? "No date" : "Без даты"}</option>
                </select>
              </div>
              <div class="flt-row">
                <select bind:value={fltKind}>
                  <option value="all">{isEn() ? "All types" : "Все типы"}</option>
                  <option value="task">{isEn() ? "Tasks" : "Задачи"}</option>
                  <option value="note">{isEn() ? "Notes" : "Заметки"}</option>
                </select>
                <label class="flt-chk"><input type="checkbox" bind:checked={fltAttOnly} /> {isEn() ? "Attachments" : "Вложения"}</label>
              </div>
              <div class="flt-acts">
                <button type="button" class="flt-btn" onclick={() => (filterModalOpen = false)}>{isEn() ? "Cancel" : "Отмена"}</button>
                <button type="submit" class="flt-btn ok">{isEn() ? "Create" : "Создать"}</button>
              </div>
            </form>
          {/if}
          {#if filtersExpanded && store.customFilters.length > 0}
            <div class="nav-group">
              {#each store.customFilters as flt (flt.id)}
                <div
                  class="nav-item flt-item"
                  class:active={isViewActive({ kind: "filter", id: flt.id })}
                  role="button"
                  tabindex="0"
                  onclick={() => openTasksView({ kind: "filter", id: flt.id })}
                  onkeydown={(e) => e.key === "Enter" && openTasksView({ kind: "filter", id: flt.id })}
                  oncontextmenu={(e) =>
                    openSidebarCtx(e, {
                      kind: "filter",
                      view: { kind: "filter", id: flt.id },
                      token: `filter:${flt.id}`,
                      label: flt.name,
                      filterId: flt.id,
                    })
                  }
                >
                  <span class="nav-label">
                    <Icon name="sliders" size={13} color={flt.color || "var(--accent)"} />
                    <span class="truncate">{flt.name}</span>
                  </span>
                  <button class="flt-del" onclick={(e) => deleteFilter(flt.id, e)} title={isEn() ? "Delete filter" : "Удалить фильтр"}>
                    <Icon name="close" size={11} />
                  </button>
                </div>
              {/each}
            </div>
          {/if}

        {:else if secId === "tags"}
          {#if isSmartVisible("tags", store.sidebar?.tags.length ?? 0)}
            <div class="section-header row-flex">
              <button class="section-toggle" onclick={() => (tagsExpanded = !tagsExpanded)}>
                <Icon name={tagsExpanded ? "chevron-down" : "chevron-right"} size={12} />
                <span>{t("tags")} ({store.sidebar?.tags.length ?? 0})</span>
              </button>
              <button
                class="sec-add-btn"
                onclick={() => (creatingTag = !creatingTag)}
                title={isEn() ? "Create tag" : "Создать метку"}
              >
                <Icon name="plus" size={12} />
              </button>
            </div>
            {#if creatingTag}
              <form class="flt-create inline-mini-create" onsubmit={submitCreateTag}>
                <input type="text" bind:value={newTagName} placeholder={isEn() ? "Tag name..." : "Имя метки..."} autofocus />
                <div class="flt-acts">
                  <button type="button" class="flt-btn" onclick={() => (creatingTag = false)}>{isEn() ? "Cancel" : "Отмена"}</button>
                  <button type="submit" class="flt-btn ok">{isEn() ? "Create" : "Создать"}</button>
                </div>
              </form>
            {/if}
            {#if tagsExpanded}
              {#if pointerDragTag?.active && pointerDragTag.parentUid !== null}
                <div class="tag-root-drop-zone" class:active={dropTargetTagRoot}>
                  {isEn() ? "Drop here to move to root" : "Перетащите сюда → верхний уровень"}
                </div>
              {/if}
              <div class="nav-group">
                {#each flatTags as node (node.tag.uid)}
                  <div
                    class="nav-item tag-tree-row"
                    class:active={isViewActive({ kind: "tag", uid: node.tag.uid })}
                    class:dragging={draggedTagUid === node.tag.uid}
                    class:drop-target={dropTargetTagUid === node.tag.uid && dropTargetTagZone === "before"}
                    class:drop-target-nest={dropTargetTagUid === node.tag.uid && dropTargetTagZone === "nest"}
                    class:drop-target-after={dropTargetTagUid === node.tag.uid && dropTargetTagZone === "after"}
                    data-tag-uid={node.tag.uid}
                    data-tag-parent={node.tag.parent_uid ?? ""}
                    style="padding-left: {4 + node.depth * 14}px;"
                    role="button"
                    tabindex="0"
                    onpointerdown={(e) => startTagPointerDrag(e, node.tag)}
                    onclick={() => {
                      if (suppressNextTagClickUid === node.tag.uid) return;
                      openTasksView({ kind: "tag", uid: node.tag.uid });
                    }}
                    onkeydown={(e) => e.key === "Enter" && openTasksView({ kind: "tag", uid: node.tag.uid })}
                    oncontextmenu={(e) =>
                      openSidebarCtx(e, {
                        kind: "tag",
                        view: { kind: "tag", uid: node.tag.uid },
                        token: `tag:${node.tag.uid}`,
                        label: `#${node.tag.label}`,
                        tag: node.tag,
                      })
                    }
                  >
                    <span class="nav-label">
                      {#if node.hasChildren}
                        <button
                          class="tree-chev"
                          onclick={(e) => toggleTagExpand(node.tag.uid, e)}
                          aria-label={expandedTags[node.tag.uid] ? (isEn() ? "Collapse child tags" : "Свернуть подметки") : (isEn() ? "Expand child tags" : "Развернуть подметки")}
                        >
                          <Icon name={expandedTags[node.tag.uid] ? "chevron-down" : "chevron-right"} size={12} />
                        </button>
                      {:else}
                        <span class="tree-chev-spacer"></span>
                      {/if}
                      <Icon name="tag" size={13} color="var(--ink-secondary)" />
                      <span class="truncate">{node.tag.label}</span>
                      {#if node.tag.ai_protected}
                        <span class="pin-mini" title={isEn() ? "Tag protected by AI shield" : "Метка защищена щитом AI"}><Icon name="shield" size={11} color="var(--accent-text)" /></span>
                      {/if}
                      {#if node.tag.pinned}
                        <span class="pin-mini"><Icon name="pin" size={11} color="var(--accent-text)" /></span>
                      {/if}
                    </span>
                    <span class="nav-right">
                      <span class="dot" style="background: {node.tag.color || 'var(--ink-muted)'}"></span>
                      {#if !hideSidebarCounts}<span class="count tabular">{node.tag.open_count > 0 ? node.tag.open_count : ""}</span>{/if}
                    </span>
                  </div>
                {/each}
              </div>
            {/if}
          {/if}

        {:else if secId === "window_groups" && platform.caps.window_groups}
          <div class="section-header row-flex">
            <button class="section-toggle" onclick={() => (windowGroupsExpanded = !windowGroupsExpanded)}>
              <Icon name={windowGroupsExpanded ? "chevron-down" : "chevron-right"} size={12} />
              <span>{t("windowGroups")} ({store.windowGroups.length})</span>
            </button>
            <div class="wg-head-actions">
              <button
                class="sec-add-btn"
                onclick={async () => {
                  const n = await api.minimizeAllWindowGroups();
                  await store.refreshWindowGroups();
                  store.showToast(isEn() ? `Minimized groups: ${n}` : `Свёрнуто групп: ${n}`);
                }}
                title={isEn() ? "Minimize all active window groups" : "Свернуть все активные группы окон"}
                aria-label={isEn() ? "Minimize all groups" : "Свернуть все группы"}
              >
                <Icon name="layers" size={11} />
              </button>
              <button
                class="sec-add-btn"
                onclick={async () => {
                  const n = await api.closeAllWindowsExceptMain(false);
                  await store.refreshWindowGroups();
                  store.showToast(isEn() ? `Closed popout windows: ${n}` : `Закрыто окон кроме главного: ${n}`);
                }}
                title={isEn() ? "Close all windows except main (keeps saved group layouts)" : "Закрыть все окна, кроме главного (позиции в группах сохранятся)"}
                aria-label={isEn() ? "Close all except main" : "Закрыть все кроме главного"}
              >
                <Icon name="x-circle" size={11} />
              </button>
              <button
                class="sec-add-btn"
                class:dock-on={store.appPrefs.show_window_dock}
                onclick={() => void toggleMiniDockVisible()}
                title={store.appPrefs.show_window_dock ? (isEn() ? "Hide floating Mini-Dock" : "Скрыть Mini-Dock поверх окон") : (isEn() ? "Show floating window-group Mini-Dock" : "Показать плавающий Mini-Dock групп окон")}
              >
                <Icon name="window-group" size={11} />
              </button>
              <button
                class="sec-add-btn"
                onclick={() => void recenterMiniDock()}
                title={isEn() ? "Restore & center Mini-Dock" : "Вернуть и отцентрировать Mini-Dock"}
              >
                <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                  <circle cx="12" cy="12" r="7" />
                  <circle cx="12" cy="12" r="2" fill="currentColor" />
                  <path d="M12 2v3M12 19v3M2 12h3M19 12h3" />
                </svg>
              </button>
              <button
                class="sec-add-btn"
                onclick={() => void openNewWindowGroupModal()}
                title={isEn() ? "Create window group (TickLite & PC windows)" : "Создать группу окон (TickLite и окна ПК)"}
              >
                <Icon name="plus" size={12} />
              </button>
            </div>
          </div>
          {#if windowGroupsExpanded}
            <div class="nav-group">
              {#if store.windowGroups.length === 0}
                <button class="wg-empty-btn" onclick={() => void openNewWindowGroupModal()}>
                  {isEn() ? "+ Save window layout" : "+ Сохранить раскладку окон"}
                </button>
              {:else}
                {#each store.windowGroups as grp (grp.id)}
                  {@const st = store.windowGroupStatuses[grp.id]?.state ?? (grp.windows.length === 0 ? "empty" : "closed")}
                  <div
                    class="nav-item wg-row"
                    class:active={st === "active"}
                    class:wg-hidden={st === "hidden"}
                    role="button"
                    tabindex="0"
                    onclick={() => void toggleGroup(grp)}
                    onkeydown={(e) => e.key === "Enter" && void toggleGroup(grp)}
                    oncontextmenu={(e) => openSidebarCtx(e, { kind: "window_group", group: grp })}
                    title={isEn() ? "Click: show / raise / hide group · Right-click: configure & update positions" : "ЛКМ — открыть / поднять / скрыть группу · ПКМ — настройка и обновление позиций"}
                  >
                    <span class="nav-label">
                      <span class="wg-dot" class:active={st === "active"} class:hidden={st === "hidden"}></span>
                      <span class="truncate">{grp.name}</span>
                    </span>
                    <span class="nav-right">
                      {#if grp.hotkey}
                        <span class="wg-hk tabular">{grp.hotkey}</span>
                      {/if}
                      <span class="count tabular">{grp.windows.length}</span>
                    </span>
                  </div>
                {/each}
              {/if}
            </div>
          {/if}
        {/if}
      {/each}
    </div>

    <div class="nav-footer footer-group">
      {#if isSmartVisible("completed", store.sidebar?.completed ?? 0)}
        <button
          class="nav-item"
          class:active={isViewActive({ kind: "completed" })}
          onclick={() => openTasksView({ kind: "completed" })}
          oncontextmenu={(e) => openSidebarCtx(e, { kind: "smart", view: { kind: "completed" }, token: "completed", label: t("completed") })}
        >
          <span class="nav-label"><Icon name="check-circle" size={15} /> <span>{t("completed")}</span></span>
          {#if !hideSidebarCounts}<span class="count tabular">{store.sidebar?.completed ?? 0}</span>{/if}
        </button>
      {/if}
      {#if isSmartVisible("cancelled", store.sidebar?.cancelled ?? 0)}
        <button
          class="nav-item"
          class:active={isViewActive({ kind: "cancelled" })}
          onclick={() => openTasksView({ kind: "cancelled" })}
          oncontextmenu={(e) => openSidebarCtx(e, { kind: "smart", view: { kind: "cancelled" }, token: "cancelled", label: t("cancelled") })}
        >
          <span class="nav-label"><Icon name="ban" size={15} /> <span>{t("cancelled")}</span></span>
          {#if !hideSidebarCounts}<span class="count tabular">{store.sidebar?.cancelled ?? 0}</span>{/if}
        </button>
      {/if}
      {#if isSmartVisible("trash", store.sidebar?.trash ?? 0)}
        <button
          class="nav-item"
          class:active={isViewActive({ kind: "trash" })}
          onclick={() => openTasksView({ kind: "trash" })}
          oncontextmenu={(e) => openSidebarCtx(e, { kind: "smart", view: { kind: "trash" }, token: "trash", label: t("trash") })}
        >
          <span class="nav-label"><Icon name="trash" size={15} /> <span>{t("trash")}</span></span>
          {#if !hideSidebarCounts}<span class="count tabular">{store.sidebar?.trash ?? 0}</span>{/if}
        </button>
      {/if}
    </div>
  </div>
  {/if}
</aside>

{#if wgModalOpen}
  <div class="wg-backdrop" role="presentation" onclick={() => (wgModalOpen = false)}>
    <div
      class="wg-modal hairline-panel"
      role="dialog"
      aria-modal="true"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.key === "Escape" && (wgModalOpen = false)}
    >
      <div class="wg-m-head">
        <h4>{wgEditId ? (isEn() ? "Edit window group" : "Настройка группы окон") : (isEn() ? "New window group" : "Новая группа окон")}</h4>
        <button type="button" class="sec-add-btn" onclick={() => (wgModalOpen = false)}>
          <Icon name="close" size={14} />
        </button>
      </div>
      <WindowGroupEditor
        groupId={wgEditId || null}
        mode="modal"
        onclose={() => (wgModalOpen = false)}
        onsaved={(grp) => store.showToast(isEn() ? `Window group "${grp.name}" saved` : `Группа окон «${grp.name}» сохранена`)}
      />
    </div>
  </div>
{/if}

{#if sidebarCtx}
  {@const tgt = sidebarCtx.target}
  <div
    class="tag-ctx hairline-panel"
    bind:this={ctxEl}
    style="left: {ctxPos.x}px; top: {ctxPos.y}px;"
    role="menu"
    tabindex="-1"
    use:popoverScope={{ id: "sidebar-ctx", open: Boolean(sidebarCtx), close: () => (sidebarCtx = null) }}
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => e.key === "Escape" && (sidebarCtx = null)}
  >
    {#if tgt.kind === "sync_interval"}
      <div class="ctx-subhead">{isEn() ? "Auto-sync" : "Автосинхронизация"}</div>
      {#each syncIntervalOptions as opt (opt.id)}
        <button
          class="ctx-opt-btn"
          onclick={async () => {
            sidebarCtx = null;
            await store.saveAppPrefs({ sync_interval_mode: opt.id });
            store.showToast(isEn() ? `Interval: ${opt.label}` : `Интервал: ${opt.label}`);
          }}
        >
          <span class="ctx-chk">
            {#if (store.appPrefs.sync_interval_mode || "on_change") === opt.id}
              <Icon name="check" size={12} color="var(--accent-text)" />
            {/if}
          </span>
          <span>{opt.label}</span>
        </button>
      {/each}
      <div class="ctx-sep"></div>
      <button onclick={() => { sidebarCtx = null; void store.runSyncNow(true); }}>
        <Icon name="refresh" size={13} />
        <span>{isEn() ? "Sync now" : "Синхронизировать сейчас"}</span>
      </button>
      <button onclick={() => { sidebarCtx = null; store.settingsSection = "integrations"; store.settingsModalOpen = true; }}>
        <Icon name="settings" size={13} />
        <span>{isEn() ? "Sync settings..." : "Настройки синхронизации..."}</span>
      </button>
    {:else if tgt.kind === "window_group"}
      <button onclick={() => void toggleGroup(tgt.group, "toggle")}>
        <Icon name="external-link" size={13} />
        <span>{isEn() ? "Show / hide group" : "Показать / скрыть группу"}</span>
      </button>
      <button onclick={() => void toggleGroup(tgt.group, "show")}>
        <Icon name="maximize" size={13} />
        <span>{isEn() ? "Show all windows" : "Показать все окна"}</span>
      </button>
      <button onclick={() => void toggleGroup(tgt.group, "hide")}>
        <Icon name="minimize" size={13} />
        <span>{isEn() ? "Minimize all windows" : "Свернуть все окна"}</span>
      </button>
      <button onclick={() => void togglePinGroup(tgt.group)}>
        <Icon name="pin" size={13} />
        <span>{isGroupPinned(tgt.group) ? (isEn() ? "Unpin always on top" : "Открепить поверх всех") : (isEn() ? "Pin always on top" : "Закрепить поверх всех")}</span>
      </button>
      <button onclick={() => void updateGroupLayout(tgt.group)}>
        <Icon name="refresh" size={13} />
        <span>{isEn() ? "Save current positions" : "Запомнить текущие позиции"}</span>
      </button>
      <button onclick={() => { const g = tgt.group; sidebarCtx = null; void openEditWindowGroupModal(g); }}>
        <Icon name="sliders" size={13} />
        <span>{isEn() ? "Windows & hotkey..." : "Состав окон и хоткей..."}</span>
      </button>
      <button onclick={() => void removeWindowGroup(tgt.group.id)}>
        <Icon name="trash" size={13} />
        <span>{isEn() ? "Delete group" : "Удалить группу"}</span>
      </button>
    {:else}
      {#if platform.caps.multi_window}
        <button onclick={() => openInSeparateWindow(tgt)}>
          <Icon name="external-link" size={13} />
          <span>{isEn() ? "Open in separate window" : "Открыть в отдельном окне"}</span>
        </button>
      {/if}
      {#if tgt.kind === "rail" && tgt.tab === "pomodoro" && platform.caps.multi_window}
        <button onclick={() => { sidebarCtx = null; void api.openPopoutWindow("pomo-mini", "pomo-mini", isEn() ? "Pomodoro mini" : "Помодоро мини", true); }}>
          <Icon name="pin" size={13} />
          <span>{isEn() ? "Open mini timer (always on top)" : "Открыть мини-таймер (поверх окон)"}</span>
        </button>
      {/if}
      {#if tgt.kind === "rail" && tgt.tab === "tasks"}
        <button onclick={() => exportSidebarMarkdown(store.currentView, store.viewTitle(), false)}>
          <Icon name="download" size={13} />
          <span>{isEn() ? "Export current list to Markdown (.md)" : "Выгрузить текущий список в Markdown (.md)"}</span>
        </button>
      {/if}
      {#if tgt.kind !== "rail"}
        <button onclick={() => exportSidebarMarkdown(tgt.view, tgt.label, false)}>
          <Icon name="download" size={13} />
          <span>{isEn() ? "Export all contents to Markdown (.md)" : "Выгрузить всё содержимое в Markdown (.md)"}</span>
        </button>
        <button onclick={() => exportSidebarMarkdown(tgt.view, tgt.label, true)}>
          <Icon name="copy" size={13} />
          <span>{isEn() ? "Copy contents as Markdown" : "Копировать содержимое в Markdown"}</span>
        </button>
      {/if}
      {#if tgt.kind === "tag"}
        <button onclick={() => togglePinTag(tgt.tag)}>
          <Icon name="pin" size={13} />
          <span>{tgt.tag.pinned ? (isEn() ? "Unpin tag" : "Открепить метку") : (isEn() ? "Pin tag to top" : "Закрепить метку наверху")}</span>
        </button>
        <button
          onclick={async () => {
            const tg = tgt.tag;
            sidebarCtx = null;
            await api.setEntityAiProtected("tag", tg.uid, !tg.ai_protected);
            await store.refreshAfterMutation(undefined, false);
          }}
        >
          <Icon name="shield" size={13} color={tgt.tag.ai_protected ? "var(--accent)" : "currentColor"} />
          <span>{tgt.tag.ai_protected ? (isEn() ? "Remove AI shield" : "Снять щит AI") : (isEn() ? "Enable AI shield (protect from AI)" : "Включить щит AI (не трогать ИИ)")}</span>
        </button>
      {:else if tgt.kind === "list"}
        <button
          onclick={() => {
            editingListModal = tgt.list;
            listEditorOpen = true;
            sidebarCtx = null;
          }}
        >
          <Icon name="edit" size={13} />
          <span>{isEn() ? "Edit list..." : "Редактировать список..."}</span>
        </button>
        {#if !tgt.list.uid.startsWith("inbox")}
          <button
            onclick={async () => {
              const lst = tgt.list;
              sidebarCtx = null;
              await api.deleteList(lst.uid);
              await store.notifyMutated({ sync: true, invalidate: true, sidebar: true });
              if (store.currentView.kind === "list" && store.currentView.uid === lst.uid) {
                await store.loadView({ kind: "inbox" });
              }
              store.showToast(isEn() ? `List "${lst.name}" deleted` : `Список «${lst.name}» удалён`);
            }}
          >
            <Icon name="trash" size={13} color="var(--danger)" />
            <span>{isEn() ? "Delete list" : "Удалить список"}</span>
          </button>
        {/if}
        <button
          onclick={async () => {
            const lst = tgt.list;
            sidebarCtx = null;
            await api.setEntityAiProtected("list", lst.uid, !lst.ai_protected);
            await store.refreshAfterMutation(undefined, false);
          }}
        >
          <Icon name="shield" size={13} color={tgt.list.ai_protected ? "var(--accent)" : "currentColor"} />
          <span>{tgt.list.ai_protected ? (isEn() ? "Remove AI shield from list" : "Снять щит AI со списка") : (isEn() ? "Protect list from AI (ai_protected)" : "Защитить список от ИИ (ai_protected)")}</span>
        </button>
      {:else if tgt.kind === "filter"}
        <button
          onclick={(e) => {
            const fid = tgt.filterId;
            sidebarCtx = null;
            void deleteFilter(fid, e);
          }}
        >
          <Icon name="trash" size={13} />
          <span>{isEn() ? "Delete filter" : "Удалить фильтр"}</span>
        </button>
      {/if}
    {/if}
  </div>
{/if}

{#if pointerDragTag?.active}
  <div class="tag-drag-ghost hairline-panel" style="left: {pointerDragTag.curX + 12}px; top: {pointerDragTag.curY + 8}px;">
    <Icon name="tag" size={12} color="var(--accent-text)" />
    <span>#{pointerDragTag.label}</span>
  </div>
{/if}

<ListEditorModal
  open={listEditorOpen}
  editingList={editingListModal}
  existingFolders={folderGroupedLists.folderNames}
  onClose={() => {
    listEditorOpen = false;
    editingListModal = null;
  }}
  onSaved={(lst) => {
    void store.notifyMutated({ sync: true, invalidate: true, sidebar: true });
    openTasksView({ kind: "list", uid: lst.uid });
  }}
/>

<style>
  .sidebar {
    display: flex;
    width: 274px;
    min-width: 210px;
    background: var(--bg-sidebar, var(--bg-elevated));
    border-right: 1px solid var(--border-subtle);
    height: 100%;
    flex-shrink: 0;
  }
  .sidebar.nav-collapsed {
    width: 48px !important;
    min-width: 48px;
  }
  .sidebar.nav-overlay {
    width: 48px !important;
    min-width: 48px;
  }
  .expand-nav-btn {
    color: var(--accent-text);
    background: var(--accent-soft);
    border-color: var(--accent-border);
  }
  .nav-collapse-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    display: grid;
    place-items: center;
    color: var(--ink-muted);
  }
  .nav-collapse-btn.active {
    color: var(--accent-text);
    background: var(--accent-soft);
  }
  .brand-desk-acts {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }
  .nav-collapse-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .sidebar-overlay-scrim {
    position: fixed;
    left: 48px;
    right: 0;
    top: 0;
    bottom: 0;
    background: rgba(4, 4, 8, 0.45);
    z-index: 57;
  }
  .nav-col.overlay {
    position: fixed;
    left: 48px;
    top: 0;
    bottom: 0;
    width: min(244px, calc(100vw - 56px));
    z-index: 58;
    background: var(--bg-sidebar, var(--bg-elevated));
    border-right: 1px solid var(--border-default);
    box-shadow: none;
  }
  .rail {
    width: 48px;
    background: var(--bg-rail, var(--bg-void));
    border-right: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 10px 0;
    gap: 8px;
    flex-shrink: 0;
  }
  .rail-btn {
    width: 34px;
    height: 34px;
    border-radius: 8px;
    font-size: 16px;
    display: grid;
    place-items: center;
    color: var(--ink-secondary);
    border: 1px solid transparent;
    transition: background 0.12s, border-color 0.12s, color 0.12s;
  }
  .rail-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .rail-btn.active {
    background: var(--accent-soft);
    color: var(--accent-text);
    border-color: var(--accent-border);
  }
  .sync-rail-btn {
    position: relative;
  }
  .sync-rail-btn.has-error {
    color: var(--danger);
    border-color: rgba(255, 77, 109, 0.45);
  }
  .sync-rail-btn.spinning :global(svg) {
    animation: railSpin 0.9s linear infinite;
  }
  @keyframes railSpin {
    from { transform: rotate(0deg); }
    to { transform: rotate(360deg); }
  }
  .sync-badge {
    position: absolute;
    top: -4px;
    right: -4px;
    min-width: 16px;
    height: 15px;
    padding: 0 3px;
    border-radius: 99px;
    background: var(--rail-badge-bg);
    color: var(--rail-badge-fg);
    border: 1px solid var(--rail-badge-border);
    box-shadow: none;
    font-size: 10px;
    font-variant-numeric: tabular-nums;
    font-weight: 700;
    line-height: 13px;
    display: grid;
    place-items: center;
  }
  .rail-spacer {
    flex: 1;
  }
  .nav-col {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    height: 100%;
    overflow: hidden;
  }
  .nav-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 4px 8px 18px;
    min-width: 0;
  }
  .brand {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 16px 8px;
    flex-shrink: 0;
  }
  .brand-name {
    font-weight: 700;
    font-size: 15px;
    letter-spacing: 0.2px;
    color: var(--ink-primary);
  }
  .pinned-tags-block {
    margin-bottom: 10px;
    padding-bottom: 8px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .pinned-title {
    font-size: 10.5px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.4px;
    color: var(--ink-muted);
    padding: 2px 8px 3px;
  }
  .nav-group {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .nav-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 5px 8px;
    border-radius: 7px;
    font-size: 13px;
    color: var(--ink-secondary);
    text-align: left;
    min-width: 0;
    border: 1px solid transparent;
    cursor: pointer;
    user-select: none;
  }
  .nav-item:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .list-ico {
    font-size: 13px;
    line-height: 1;
    flex-shrink: 0;
  }
  .folder-block {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .folder-row {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 8px;
    border-radius: 7px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--ink-secondary);
    text-align: left;
  }
  .folder-row:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .folder-row .count {
    margin-left: auto;
  }
  .folder-kids {
    padding-left: 14px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .nav-item.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--ink-primary);
    font-weight: 500;
  }
  .tag-tree-row {
    touch-action: pan-y;
    -webkit-user-select: none;
    user-select: none;
  }
  .tag-tree-row.dragging {
    opacity: 0.45;
    touch-action: none;
  }
  .tag-tree-row.drop-target {
    border-top: 2px solid var(--accent);
    background: var(--accent-soft);
  }
  .tag-tree-row.drop-target-nest {
    outline: 1.5px solid var(--accent);
    outline-offset: -1.5px;
    background: color-mix(in srgb, var(--accent) 18%, transparent);
  }
  .tag-tree-row.drop-target-after {
    border-bottom: 2px solid var(--accent);
    background: var(--accent-soft);
  }
  .tag-root-drop-zone {
    margin: 2px 4px 4px;
    padding: 4px 8px;
    border-radius: 6px;
    border: 1px dashed var(--accent-border);
    font-size: 11px;
    color: var(--ink-muted);
    text-align: center;
  }
  .tag-root-drop-zone.active {
    background: var(--accent-soft);
    color: var(--accent-text);
    border-style: solid;
  }
  .tag-drag-ghost {
    position: fixed;
    z-index: 95;
    pointer-events: none;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 10px;
    border-radius: 7px;
    font-size: 12px;
    font-weight: 600;
    background: var(--bg-overlay);
    border: 1px solid var(--accent-border);
    color: var(--ink-primary);
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.28);
  }
  .tree-chev {
    width: 16px;
    height: 18px;
    display: inline-grid;
    place-items: center;
    border-radius: 4px;
    color: var(--ink-muted);
    flex-shrink: 0;
  }
  .tree-chev:hover {
    background: var(--bg-card);
    color: var(--ink-primary);
  }
  .tree-chev-spacer {
    width: 16px;
    flex-shrink: 0;
  }
  .nav-right {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-left: 6px;
    flex-shrink: 0;
  }
  .pin-mini {
    display: inline-flex;
    opacity: 0.85;
    flex-shrink: 0;
  }
  .nav-label {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    flex: 1;
  }
  .truncate {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
  }
  .count {
    font-size: 11px;
    color: var(--ink-muted);
    margin-left: 6px;
    flex-shrink: 0;
  }
  .section-header {
    margin-top: 12px;
    margin-bottom: 4px;
    padding: 0 6px;
  }
  .section-header.row-flex {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .sec-add-btn {
    width: 20px;
    height: 20px;
    border-radius: 5px;
    display: grid;
    place-items: center;
    color: var(--ink-muted);
  }
  .sec-add-btn:hover {
    background: var(--bg-interactive);
    color: var(--accent-text);
  }
  .sec-add-btn.dock-on {
    color: var(--accent-text);
    background: var(--accent-soft);
  }
  .wg-head-actions {
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }
  .pomo-rail-btn {
    position: relative;
  }
  .pomo-rail-ring {
    position: absolute;
    inset: -2px;
    width: calc(100% + 4px);
    height: calc(100% + 4px);
    transform: rotate(-90deg);
    pointer-events: none;
  }
  .pomo-rail-ring .pr-track {
    fill: none;
    stroke: var(--rail-ring-track);
    stroke-width: 2.2;
  }
  .pomo-rail-ring .pr-fill {
    fill: none;
    stroke: var(--rail-ring-fill);
    stroke-width: 2.4;
    stroke-linecap: round;
  }
  .pomo-rail-btn.pomo-break .pomo-rail-ring .pr-fill {
    stroke: var(--pomo-break-border);
  }
  .pomo-rail-btn.pomo-running .pomo-rail-ring {
    filter: none;
  }
  .pomo-rail-badge {
    position: absolute;
    right: -3px;
    bottom: -3px;
    min-width: 16px;
    height: 15px;
    padding: 0 3px;
    border-radius: 99px;
    background: var(--rail-badge-bg);
    color: var(--rail-badge-fg);
    font-size: 10px;
    font-variant-numeric: tabular-nums;
    font-weight: 700;
    line-height: 13px;
    text-align: center;
    box-shadow: none;
    border: 1px solid var(--rail-badge-border);
    pointer-events: none;
  }
  .pomo-rail-btn.pomo-break .pomo-rail-badge {
    background: var(--pomo-break-bg);
    border: 1px solid var(--pomo-break-border);
    color: var(--pomo-break-fg);
  }
  .flt-create {
    background: var(--bg-elevated);
    border: 1px solid var(--accent-border);
    border-radius: 8px;
    padding: 8px;
    margin: 4px 2px 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .flt-create input[type="text"],
  .flt-row select {
    width: 100%;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 6px;
    padding: 4px 6px;
    font-size: 11.5px;
    min-width: 0;
  }
  .flt-row {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 5px;
    align-items: center;
  }
  .flt-chk {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    color: var(--ink-secondary);
  }
  .flt-acts {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }
  .flt-btn {
    padding: 3px 9px;
    border-radius: 6px;
    font-size: 11.5px;
    background: var(--bg-interactive);
    color: var(--ink-secondary);
  }
  .flt-btn.ok {
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg, #fff);
    font-weight: 600;
  }
  .flt-btn.ok:hover {
    background: var(--btn-primary-hover);
  }
  .flt-del {
    opacity: 0;
    color: var(--ink-muted);
    padding: 2px;
    border-radius: 4px;
  }
  .flt-item:hover .flt-del {
    opacity: 1;
  }
  .flt-del:hover {
    color: var(--danger);
  }
  .section-toggle {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.4px;
    color: var(--ink-muted);
  }
  .nav-footer {
    flex-shrink: 0;
    padding: 6px 8px 10px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 2px;
    background: var(--bg-sidebar, var(--bg-elevated));
  }
  .wg-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #52525b;
    flex-shrink: 0;
  }
  .wg-dot.active {
    background: var(--accent);
    box-shadow: none;
  }
  .wg-dot.hidden {
    background: color-mix(in srgb, var(--accent-text) 62%, var(--ink-muted));
  }
  /* Full-button group state fill (BL-117) */
  .nav-item.wg-row {
    border: 1px solid transparent;
    background: transparent;
    transition: background 0.14s ease, border-color 0.14s ease, color 0.14s ease;
  }
  .nav-item.wg-row.active {
    background: color-mix(in srgb, var(--accent-solid, var(--accent)) 28%, transparent);
    border-color: color-mix(in srgb, var(--accent) 68%, transparent);
    color: var(--ink-primary);
    font-weight: 600;
  }
  .nav-item.wg-row.wg-hidden {
    background: transparent;
    border-color: transparent;
    color: var(--ink-secondary);
  }
  .nav-item.wg-row:not(.active):not(.wg-hidden) {
    background: transparent;
    border-color: transparent;
    color: var(--ink-muted);
  }
  .nav-item.wg-row:hover {
    background: color-mix(in srgb, var(--accent-solid, var(--accent)) 20%, transparent);
    border-color: color-mix(in srgb, var(--accent) 44%, transparent);
    color: var(--ink-primary);
  }
  .wg-hk {
    font-size: 9.5px;
    color: var(--ink-muted);
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 4px;
    padding: 0 4px;
  }
  .wg-empty-btn {
    text-align: left;
    padding: 6px 8px;
    font-size: 12px;
    color: var(--ink-muted);
    border-radius: 7px;
    border: 1px dashed var(--border-subtle);
  }
  .wg-empty-btn:hover {
    color: var(--accent-text);
    border-color: var(--accent-border);
  }
  .wg-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(4, 4, 8, 0.72);
    display: grid;
    place-items: center;
    z-index: 82;
  }
  .wg-modal {
    width: 520px;
    max-width: 94vw;
    max-height: 82vh;
    background: var(--bg-elevated);
    border-radius: 12px;
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .wg-m-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .wg-m-head h4 {
    margin: 0;
    font-size: 14px;
  }
  .tag-ctx {
    position: fixed;
    z-index: 80;
    background: var(--bg-overlay);
    border-radius: 8px;
    padding: 4px;
    display: flex;
    flex-direction: column;
    min-width: 210px;
    max-height: calc(100vh - 16px);
    overflow-y: auto;
  }
  .ctx-subhead {
    font-size: 10.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.4px;
    color: var(--ink-muted);
    padding: 5px 10px 3px;
  }
  .ctx-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 3px 4px;
  }
  .ctx-chk {
    width: 14px;
    display: inline-grid;
    place-items: center;
    flex-shrink: 0;
  }
  .tag-ctx button {
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
    padding: 7px 10px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--ink-secondary);
  }
  .tag-ctx button:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .brand-left {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .brand-logo {
    display: none;
  }
  .mobile-drawer-acts {
    display: none;
    align-items: center;
    gap: 2px;
  }
  .mdr-btn {
    position: relative;
    width: 40px;
    height: 40px;
    border-radius: 10px;
    display: grid;
    place-items: center;
    color: var(--ink-secondary);
  }
  .mdr-btn:active {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .mobile-drawer-scrim {
    display: none;
  }
  :global(html.is-mobile-ui) .mobile-drawer-scrim {
    display: block;
    position: fixed;
    inset: 0;
    z-index: 71;
    background: rgba(4, 4, 6, 0.68);
  }
  :global(html.is-mobile-ui) .sidebar {
    position: fixed;
    left: 0;
    top: 0;
    bottom: 0;
    width: min(84vw, 320px) !important;
    z-index: 72;
    background: var(--bg-sidebar);
    border-right: 1px solid rgba(255, 255, 255, 0.08);
    transform: translateX(-100%);
    transition: transform 0.2s cubic-bezier(0.22, 1, 0.36, 1);
    padding-top: var(--mobile-safe-top, env(safe-area-inset-top, 0px));
    padding-bottom: var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px));
  }
  :global(html.is-mobile-ui) .sidebar.mobile-open {
    transform: translateX(0);
    box-shadow: 16px 0 42px rgba(0, 0, 0, 0.78);
  }
  :global(html.is-mobile-ui) .sidebar .rail {
    display: none !important;
  }
  :global(html.is-mobile-ui) .sidebar .nav-col {
    position: static;
    width: 100%;
    height: 100%;
    background: var(--bg-sidebar);
  }
  :global(html.is-mobile-ui) .sidebar .sidebar-overlay-scrim,
  :global(html.is-mobile-ui) .sidebar .nav-collapse-btn {
    display: none !important;
  }
  :global(html.is-mobile-ui) .sidebar .brand {
    min-height: 56px;
    padding: 8px 10px 8px 14px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.07);
    background: var(--bg-sidebar);
  }
  .mobile-drawer-quick-row {
    display: none;
  }
  .mdq-card {
    min-height: 46px;
    padding: 8px 10px;
    border-radius: 11px;
    background: var(--bg-elevated);
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--ink-secondary);
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 13px;
    font-weight: 600;
    min-width: 0;
    text-align: left;
    transition: background 0.14s ease, border-color 0.14s ease, color 0.14s ease;
  }
  .mdq-card.span-full {
    grid-column: 1 / -1;
  }
  .mdq-rhythm {
    min-height: 44px;
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .mdq-rhythm-sub {
    font-size: 11px;
    font-weight: 500;
    color: var(--ink-muted);
    white-space: nowrap;
    flex-shrink: 0;
  }
  .mdq-card:disabled {
    opacity: 0.65;
  }
  .mdq-card.active {
    background: rgba(var(--accent-rgb), 0.16);
    border-color: rgba(var(--accent-rgb), 0.56);
    color: var(--ink-primary);
  }
  .mdq-label {
    flex: 1;
    min-width: 0;
  }
  .mdq-switch {
    width: 28px;
    height: 16px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.16);
    padding: 2px;
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
    transition: background 0.16s ease;
  }
  .mdq-switch.on {
    background: var(--accent);
  }
  .mdq-knob {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: #ffffff;
    transform: translateX(0);
    transition: transform 0.16s ease;
  }
  .mdq-switch.on .mdq-knob {
    transform: translateX(12px);
  }
  :global(html.is-mobile-ui) .sidebar .mobile-drawer-quick-row {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
    margin: 2px 0 8px;
  }
  :global(html.is-mobile-ui) .sidebar .brand-logo {
    display: inline-flex;
    filter: drop-shadow(0 0 8px rgba(var(--accent-rgb), 0.65));
  }
  :global(html.is-mobile-ui) .sidebar .mobile-drawer-acts {
    display: inline-flex;
  }
  :global(html.is-mobile-ui) .sidebar .nav-item {
    min-height: 44px;
    padding: 8px 12px;
    font-size: 14px;
    border-radius: 10px;
    border: 1px solid transparent;
  }
  :global(html.is-mobile-ui) .sidebar .nav-item.active {
    background: rgba(var(--accent-rgb), 0.16);
    border-color: rgba(var(--accent-rgb), 0.56);
    box-shadow: inset 0 0 12px rgba(var(--accent-rgb), 0.12);
    color: #ffffff;
  }
  :global(html.is-mobile-ui) .sidebar .pinned-tags-block {
    padding-bottom: 8px;
    margin-bottom: 4px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.06);
  }
  @media (max-width: 768px) and (pointer: coarse) {
    .mobile-drawer-scrim {
      display: block;
      position: fixed;
      inset: 0;
      z-index: 71;
      background: rgba(4, 4, 6, 0.68);
    }
    .sidebar {
      position: fixed;
      left: 0;
      top: 0;
      bottom: 0;
      width: min(84vw, 320px) !important;
      z-index: 72;
      background: var(--bg-sidebar);
      transform: translateX(-100%);
      transition: transform 0.2s cubic-bezier(0.22, 1, 0.36, 1);
      padding-top: var(--mobile-safe-top, env(safe-area-inset-top, 0px));
      padding-bottom: var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px));
    }
    .sidebar.mobile-open {
      transform: translateX(0);
    }
    .sidebar .rail {
      display: none !important;
    }
    .sidebar .brand-logo {
      display: inline-flex;
    }
    .sidebar .mobile-drawer-quick-row {
      display: grid;
      grid-template-columns: 1fr 1fr;
      gap: 8px;
      margin: 2px 0 8px;
    }
    .sidebar .mobile-drawer-acts {
      display: inline-flex;
    }
    .sidebar .sidebar-overlay-scrim,
    .sidebar .nav-collapse-btn {
      display: none !important;
    }
  }
</style>
