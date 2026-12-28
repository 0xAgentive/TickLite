<script lang="ts">
  import { onMount, tick } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { api, isTauriRuntime, type WindowGroupDto, type WindowGroupStatusDto } from "../api";
  import { initDiagHandlers } from "../diag";
  import { isEn } from "../i18n.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  let picking = $state(false);
  let pickerFeedback = $state<{ text: string; kind: "ok" | "cancel" } | null>(null);
  let feedbackTimer: ReturnType<typeof setTimeout> | undefined;

  function showPickerFeedback(text: string, kind: "ok" | "cancel") {
    clearTimeout(feedbackTimer);
    pickerFeedback = { text, kind };
    void tick().then(() => syncWindowSize());
    feedbackTimer = setTimeout(() => {
      pickerFeedback = null;
      void tick().then(() => syncWindowSize());
    }, 2800);
  }

  async function pickExternalWindow(groupId: string) {
    if (picking) return;
    picking = true;
    pickerFeedback = null;
    void tick().then(() => syncWindowSize());
    try {
      const added = await api.pickWindowForGroup(groupId);
      if (added) {
        showPickerFeedback(isEn() ? `Added: ${truncateName(added.title, 18)}` : `Добавлено: ${truncateName(added.title, 18)}`, "ok");
        await store.refreshWindowGroups();
        await syncDockData();
      } else {
        showPickerFeedback(isEn() ? "Selection cancelled" : "Выбор отменён", "cancel");
      }
    } catch (err) {
      showPickerFeedback(isEn() ? "Selection error" : "Ошибка выбора", "cancel");
      void api.logClientEvent("error", "dock_pick_window", String(err), { groupId });
    } finally {
      picking = false;
      void tick().then(() => syncWindowSize());
    }
  }

  let groups = $state.raw<WindowGroupDto[]>([]);
  let statuses = $state.raw<Record<string, WindowGroupStatusDto>>({});
  let barEl: HTMLDivElement | undefined = $state();
  let menuEl: HTMLDivElement | undefined = $state();
  let dockCtx = $state<{ x: number; group: WindowGroupDto } | null>(null);
  let customizeOpen = $state(false);
  let collapsed = $state(false);
  let dragGrpId = $state<string | null>(null);
  let dragOverGrpId = $state<string | null>(null);
  let lastResizeAt = Date.now();
  let mountedAt = Date.now();
  let moveSaveTimer: ReturnType<typeof setTimeout> | undefined;

  const DOCK_ACTION_META: { id: string; labelRu: string; labelEn: string }[] = [
    { id: "create_group", labelRu: "Создать группу (+)", labelEn: "Create group (+)" },
    { id: "pin_group", labelRu: "Закрепить группу поверх", labelEn: "Pin active group" },
    { id: "pick_window", labelRu: "Прикрепить окно кликом", labelEn: "Attach window by click" },
    { id: "group_editor", labelRu: "Настройка состава группы", labelEn: "Configure group members" },
    { id: "minimize_all", labelRu: "Свернуть все группы", labelEn: "Minimize all groups" },
    { id: "close_except_main", labelRu: "Закрыть все кроме главного", labelEn: "Close all except main" },
    { id: "collapse", labelRu: "Свернуть/развернуть Mini-Dock", labelEn: "Collapse/expand Mini-Dock" },
  ];

  let activeDockActions = $derived.by(() => {
    const raw = store.appPrefs.window_dock_actions;
    const valid = new Set(DOCK_ACTION_META.map((a) => a.id));
    if (Array.isArray(raw)) {
      return raw.filter((id) => valid.has(id));
    }
    return DOCK_ACTION_META.map((a) => a.id);
  });

  function toggleDockAction(id: string) {
    const cur = [...activeDockActions];
    const next = cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id];
    void store.saveAppPrefs({ window_dock_actions: next }).then(() => scheduleSyncSize());
  }

  function moveDockAction(id: string, dir: -1 | 1) {
    const cur = [...activeDockActions];
    const idx = cur.indexOf(id);
    if (idx < 0) return;
    const swap = idx + dir;
    if (swap < 0 || swap >= cur.length) return;
    [cur[idx], cur[swap]] = [cur[swap], cur[idx]];
    void store.saveAppPrefs({ window_dock_actions: cur }).then(() => scheduleSyncSize());
  }

  function resetDockActions() {
    void store.saveAppPrefs({ window_dock_actions: DOCK_ACTION_META.map((a) => a.id) }).then(() => scheduleSyncSize());
  }

  async function moveGroupOrder(groupId: string, dir: -1 | 1) {
    const ids = groups.map((g) => g.id);
    const idx = ids.indexOf(groupId);
    if (idx < 0) return;
    const swap = idx + dir;
    if (swap < 0 || swap >= ids.length) return;
    [ids[idx], ids[swap]] = [ids[swap], ids[idx]];
    dockCtx = null;
    try {
      groups = await api.reorderWindowGroups(ids);
      await store.refreshWindowGroups();
    } catch (err) {
      void api.logClientEvent("error", "dock_reorder_groups", String(err));
    }
  }

  async function handleGroupDrop(targetId: string) {
    const srcId = dragGrpId;
    dragGrpId = null;
    dragOverGrpId = null;
    if (!srcId || srcId === targetId) return;
    const ids = groups.map((g) => g.id).filter((id) => id !== srcId);
    const tIdx = ids.indexOf(targetId);
    if (tIdx < 0) return;
    ids.splice(tIdx, 0, srcId);
    try {
      groups = await api.reorderWindowGroups(ids);
      await store.refreshWindowGroups();
    } catch (err) {
      void api.logClientEvent("error", "dock_drop_reorder", String(err));
    }
  }

  let isVertical = $derived(store.appPrefs.window_dock_orientation !== "horizontal");

  function scheduleSyncSize() {
    void tick().then(() => {
      requestAnimationFrame(() => {
        requestAnimationFrame(() => void syncWindowSize());
      });
    });
  }

  $effect(() => {
    void collapsed;
    void dockCtx;
    void customizeOpen;
    void isVertical;
    void groups.length;
    void activeDockActions.join(",");
    scheduleSyncSize();
  });

  function isGroupPinned(grp: WindowGroupDto): boolean {
    return grp.windows.length > 0 && grp.windows.every((w) => w.always_on_top);
  }

  async function togglePinGroup(grp: WindowGroupDto) {
    dockCtx = null;
    try {
      await api.pinWindowGroup(grp.id, !isGroupPinned(grp));
      await syncDockData();
    } catch (err) {
      void api.logClientEvent("error", "dock_pin_group", String(err), { id: grp.id });
    }
  }

  function toggleCollapsed() {
    collapsed = !collapsed;
    dockCtx = null;
    customizeOpen = false;
    scheduleSyncSize();
  }

  function truncateName(name: string, maxLen = 14): string {
    return name.length <= maxLen ? name : `${name.slice(0, maxLen)}…`;
  }

  async function syncDockData() {
    try {
      await store.refreshAppPrefs();
      const [gList, stList] = await Promise.all([
        api.listWindowGroups(),
        api.getWindowGroupsStatus(),
      ]);
      groups = gList;
      const map: Record<string, WindowGroupStatusDto> = {};
      for (const s of stList) map[s.id] = s;
      statuses = map;
      await tick();
      await syncWindowSize();
    } catch {
      // keep dock responsive
    }
  }

  function closeDockCtx() {
    if (dockCtx || customizeOpen) {
      dockCtx = null;
      customizeOpen = false;
      scheduleSyncSize();
    }
  }

  async function minimizeAllGroups() {
    closeDockCtx();
    try {
      await api.minimizeAllWindowGroups();
      await syncDockData();
    } catch (err) {
      void api.logClientEvent("error", "dock_minimize_all", String(err));
    }
  }

  async function closeAllExceptMain() {
    closeDockCtx();
    try {
      await api.closeAllWindowsExceptMain(false);
      await syncDockData();
    } catch (err) {
      void api.logClientEvent("error", "dock_close_except_main", String(err));
    }
  }

  async function syncWindowSize() {
    if (!isTauriRuntime() || !barEl) return;
    // BL-178: Measure intrinsic unconstrained content dimensions (scrollWidth/scrollHeight)
    // so shrinking the window during collapse NEVER clips controls on re-expand.
    const rect = barEl.getBoundingClientRect();
    const intrinsicW = Math.max(barEl.scrollWidth, Math.ceil(rect.width));
    const intrinsicH = Math.max(barEl.scrollHeight, Math.ceil(rect.height));
    let w = Math.max(collapsed ? 116 : isVertical ? 148 : 150, Math.min(1240, intrinsicW + 6));
    const barH = Math.max(30, Math.min(740, intrinsicH + 6));
    let h = barH;
    if ((dockCtx || customizeOpen) && menuEl) {
      const mRect = menuEl.getBoundingClientRect();
      const menuH = Math.max(menuEl.scrollHeight, Math.ceil(mRect.height));
      const menuW = Math.max(menuEl.scrollWidth, Math.ceil(mRect.width));
      const menuLeft = Math.max(4, Math.min(dockCtx?.x ?? 8, isVertical ? 40 : 220));
      const menuTop = isVertical && !collapsed ? Math.min(48, Math.max(4, barH - 28)) : 34;
      h = Math.max(barH, Math.min(760, menuTop + menuH + 12));
      w = Math.max(w, Math.min(1240, menuLeft + menuW + 12));
    }
    lastResizeAt = Date.now();
    await api.resizeWindowDock(w, h);
  }

  async function handleGripDragStart(e: MouseEvent) {
    if (!isTauriRuntime() || e.button !== 0 || e.detail >= 2) return;
    try {
      // BL-178: Final coordinates are persisted strictly by the debounced onMoved listener
      await getCurrentWindow().startDragging();
    } catch {
      // ignore
    }
  }

  async function toggleGroup(id: string, forceAction?: "toggle" | "show" | "hide" | "close") {
    dockCtx = null;
    try {
      await api.toggleWindowGroup(id, "window_dock", forceAction);
      await syncDockData();
    } catch (err) {
      void api.logClientEvent("error", "dock_toggle_group", String(err), { id });
    }
  }

  async function quickCaptureNewGroup() {
    try {
      const nextNum = groups.length + 1;
      await api.captureWindowGroup(isEn() ? `Group ${nextNum}` : `Группа ${nextNum}`, false);
      await syncDockData();
    } catch (err) {
      void api.logClientEvent("error", "dock_quick_capture", String(err));
    }
  }

  async function updateGroupLayout(id: string) {
    dockCtx = null;
    try {
      await api.updateWindowGroupLayout(id);
      await syncDockData();
    } catch (err) {
      void api.logClientEvent("error", "dock_update_layout", String(err), { id });
    }
  }

  onMount(() => {
    document.documentElement.classList.add("is-dock-route");
    initDiagHandlers();
    store.applyTheme();
    void syncDockData();
    const timer = setInterval(() => {
      if (groups.length === 0 || document.hidden || !document.hasFocus()) return;
      void api.getWindowGroupsStatus().then((stList) => {
        const map: Record<string, WindowGroupStatusDto> = {};
        for (const s of stList) map[s.id] = s;
        statuses = map;
      }).catch(() => {});
    }, 10000);

    let unlistenWg: (() => void) | null = null;
    let unlistenItems: (() => void) | null = null;
    let unlistenPicker: (() => void) | null = null;
    let unlistenFocus: (() => void) | null = null;
    let unlistenMoved: (() => void) | null = null;
    if (isTauriRuntime()) {
      const curWin = getCurrentWindow();
      curWin.onMoved(({ payload }) => {
        // BL-178: Ignore initial startup & programmatic resize adjustments
        const now = Date.now();
        if (now - mountedAt < 400 || now - lastResizeAt < 350) return;
        clearTimeout(moveSaveTimer);
        moveSaveTimer = setTimeout(() => {
          void api.saveWindowDockPos(payload.x, payload.y).catch(() => {});
        }, 260);
      }).then((fn) => (unlistenMoved = fn)).catch(() => {});
      curWin.onFocusChanged(({ payload: focused }) => {
        if (!focused) closeDockCtx();
      }).then((fn) => (unlistenFocus = fn)).catch(() => {});
      listen("window_groups:changed", () => {
        void syncDockData();
      }).then((fn) => (unlistenWg = fn));
      listen<string>("items:changed", (e) => {
        if (e.payload === "prefs") {
          void store.refreshAppPrefs().then(() => tick()).then(() => syncWindowSize());
        }
      }).then((fn) => (unlistenItems = fn));
      listen<{ active: boolean; status?: string; title?: string }>("window_picker:state", (e) => {
        const p = e.payload;
        if (!p) return;
        picking = Boolean(p.active);
        if (!p.active) {
          if (p.status === "added" && p.title) {
            showPickerFeedback(isEn() ? `Added: ${truncateName(p.title, 18)}` : `Добавлено: ${truncateName(p.title, 18)}`, "ok");
          } else if (p.status === "cancelled") {
            showPickerFeedback(isEn() ? "Selection cancelled" : "Выбор отменён", "cancel");
          }
        }
        void tick().then(() => syncWindowSize());
      }).then((fn) => (unlistenPicker = fn));
    }

    return () => {
      document.documentElement.classList.remove("is-dock-route");
      clearInterval(timer);
      clearTimeout(feedbackTimer);
      clearTimeout(moveSaveTimer);
      unlistenWg?.();
      unlistenItems?.();
      unlistenPicker?.();
      unlistenFocus?.();
      unlistenMoved?.();
    };
  });
</script>

<svelte:window onclick={closeDockCtx} onblur={closeDockCtx} onkeydown={(e) => e.key === "Escape" && closeDockCtx()} />

<div class="dock-root" class:vertical={isVertical && !collapsed}>
  <div class="dock-bar" class:vertical={isVertical && !collapsed} class:collapsed class:is-picking={picking} bind:this={barEl}>
    <div class="dock-head-row" class:vertical={isVertical && !collapsed}>
    <button
      class="dock-grip"
      onmousedown={handleGripDragStart}
      ondblclick={toggleCollapsed}
      oncontextmenu={(e) => {
        e.preventDefault();
        dockCtx = null;
        customizeOpen = !customizeOpen;
        scheduleSyncSize();
      }}
      title={isEn() ? "Drag dock · Double-click to collapse · RMB to customize" : "Перетащить · Двойной клик — свернуть · ПКМ — настроить"}
      aria-label={isEn() ? "Drag" : "Перетащить"}
    >
      ⋮⋮
    </button>
    {#if !collapsed}
      {@const targetGrp = groups.find((g) => statuses[g.id]?.state === "active") ?? groups[0]}
      {@const targetPinned = targetGrp ? isGroupPinned(targetGrp) : false}
      <div class="dock-quick-icons">
        {#each activeDockActions as aid (aid)}
          {#if aid === "create_group"}
            <button
              class="dock-icon-btn"
              onclick={quickCaptureNewGroup}
              title={isEn() ? "Create group from open TickLite windows" : "Создать группу из открытых окон TickLite"}
              aria-label={isEn() ? "Create group from open TickLite windows" : "Создать группу из открытых окон TickLite"}
            >
              <Icon name="plus" size={12} />
            </button>
          {:else if aid === "pin_group" && groups.length > 0}
            <button
              class="dock-icon-btn"
              class:pinned={targetPinned}
              onclick={() => {
                if (targetGrp) void togglePinGroup(targetGrp);
              }}
              title={targetPinned ? (isEn() ? "Unpin active group windows" : "Открепить окна активной группы поверх всех") : (isEn() ? "Pin entire active group on top" : "Закрепить всю активную группу поверх всех окон")}
              aria-label={targetPinned ? (isEn() ? "Unpin active group windows" : "Открепить окна активной группы") : (isEn() ? "Pin entire active group on top" : "Закрепить всю активную группу поверх всех окон")}
            >
              <Icon name="pin" size={11} />
            </button>
          {:else if aid === "pick_window" && groups.length > 0}
            <button
              class="dock-icon-btn"
              class:picking={picking}
              disabled={picking}
              onclick={() => {
                if (targetGrp) void pickExternalWindow(targetGrp.id);
              }}
              title={picking ? (isEn() ? "Click a window on screen (Esc to cancel)" : "Кликните по нужному окну на экране (Esc — отмена)") : (isEn() ? "Attach window to active group by click" : "Прикрепить окно кликом в активную группу")}
              aria-label={isEn() ? "Attach window to active group by click" : "Прикрепить окно кликом в активную группу"}
            >
              <Icon name="crosshair" size={11} />
            </button>
          {:else if aid === "group_editor"}
            <button
              class="dock-icon-btn"
              onclick={() => {
                void api.openWindowGroupEditor(targetGrp?.id ?? null);
              }}
              title={isEn() ? "Configure group members (multi-select windows)" : "Настройка состава группы (мультивыбор окон)"}
              aria-label={isEn() ? "Configure group members" : "Настройка состава группы"}
            >
              <Icon name="sliders" size={11} />
            </button>
          {:else if aid === "minimize_all"}
            <button
              class="dock-icon-btn"
              onclick={minimizeAllGroups}
              title={isEn() ? "Minimize all active groups" : "Свернуть все активные группы"}
              aria-label={isEn() ? "Minimize all active groups" : "Свернуть все активные группы"}
            >
              <Icon name="layers" size={11} />
            </button>
          {:else if aid === "close_except_main"}
            <button
              class="dock-icon-btn"
              onclick={closeAllExceptMain}
              title={isEn() ? "Close all windows except main" : "Закрыть все окна кроме главного"}
              aria-label={isEn() ? "Close all windows except main" : "Закрыть все окна кроме главного"}
            >
              <Icon name="x-circle" size={11} />
            </button>
          {:else if aid === "collapse"}
            <button
              class="dock-icon-btn"
              onclick={toggleCollapsed}
              title={isEn() ? "Collapse Mini-Dock into a compact pill" : "Свернуть Mini-Dock в компактную пилюлю"}
              aria-label={isEn() ? "Collapse Mini-Dock" : "Свернуть Mini-Dock"}
            >
              <Icon name={isVertical ? "chevron-up" : "chevron-left"} size={11} />
            </button>
          {/if}
        {/each}
      </div>
    {/if}
    </div>

    {#if collapsed}
      <button
        class="dock-chip collapsed-pill active"
        onclick={toggleCollapsed}
        title={isEn() ? "Expand floating window groups Mini-Dock" : "Развернуть плавающий Mini-Dock групп окон"}
      >
        <Icon name="window-group" size={11} />
        <span class="chip-name">{isEn() ? "Windows" : "Окна"}</span>
        <span class="chip-cnt tabular">{groups.length}</span>
        <Icon name="chevron-down" size={10} />
      </button>
    {:else if groups.length === 0}
      <button class="dock-chip empty" onclick={quickCaptureNewGroup} title={isEn() ? "Save currently open windows to a group" : "Сохранить текущие открытые окна в группу"}>
        <span>{isEn() ? "+ Window group" : "+ Группа окон"}</span>
      </button>
    {:else}
      <div class="dock-chips-list" class:vertical={isVertical}>
      {#each groups as grp, gIdx (grp.id)}
        {@const st = statuses[grp.id]?.state ?? (grp.windows.length === 0 ? "empty" : "closed")}
        {@const pinned = isGroupPinned(grp)}
        <button
          class="dock-chip"
          class:active={st === "active"}
          class:hidden={st === "hidden"}
          class:closed={st === "closed"}
          class:empty={st === "empty"}
          class:drag-over={dragOverGrpId === grp.id}
          draggable={true}
          ondragstart={() => (dragGrpId = grp.id)}
          ondragover={(e) => {
            if (dragGrpId && dragGrpId !== grp.id) {
              e.preventDefault();
              dragOverGrpId = grp.id;
            }
          }}
          ondragleave={() => {
            if (dragOverGrpId === grp.id) dragOverGrpId = null;
          }}
          ondrop={(e) => {
            e.preventDefault();
            void handleGroupDrop(grp.id);
          }}
          ondragend={() => {
            dragGrpId = null;
            dragOverGrpId = null;
          }}
          onclick={() => toggleGroup(grp.id)}
          oncontextmenu={(e) => {
            e.preventDefault();
            customizeOpen = false;
            dockCtx = dockCtx?.group.id === grp.id ? null : { x: e.clientX, group: grp };
          }}
          title={isEn()
            ? `${grp.name} (${statuses[grp.id]?.open_count ?? 0}/${grp.windows.length} open · ${st})${pinned ? " · [On top]" : ""}${grp.hotkey ? ` · [${grp.hotkey}]` : ""} — LMB: show/minimize, Drag: reorder, RMB: actions`
            : `${grp.name} (${statuses[grp.id]?.open_count ?? 0}/${grp.windows.length} откр. · ${st === "active" ? "активна" : st === "hidden" ? "свёрнута" : "закрыта"})${pinned ? " · [Поверх]" : ""}${grp.hotkey ? ` · [${grp.hotkey}]` : ""} — ЛКМ: показать/свернуть, Drag: порядок, ПКМ: действия`}
        >
          <span class="chip-name">{truncateName(grp.name)}</span>
          {#if pinned}
            <Icon name="pin" size={9} color="var(--accent-text)" />
          {/if}
          <span class="chip-cnt tabular">{grp.windows.length}</span>
        </button>
      {/each}
      </div>
    {/if}

    {#if picking}
      <span class="dock-status-pill picking" role="status">
        <span class="pulse-dot"></span>
        <span>{isEn() ? "Click a window… (Esc)" : "Кликните по окну… (Esc)"}</span>
      </span>
    {:else if pickerFeedback}
      <span class="dock-status-pill" class:ok={pickerFeedback.kind === "ok"} role="status">
        {pickerFeedback.kind === "ok" ? "✓" : "×"} {pickerFeedback.text}
      </span>
    {/if}
  </div>

  {#if dockCtx}
    <div class="dock-menu" class:vertical={isVertical && !collapsed} bind:this={menuEl} style="left: {Math.max(4, Math.min(dockCtx.x, isVertical ? 40 : 220))}px;" role="menu" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && closeDockCtx()}>
      <button onclick={() => toggleGroup(dockCtx!.group.id, "show")}>{isEn() ? "Show workspace" : "Показать группу"}</button>
      <button onclick={() => toggleGroup(dockCtx!.group.id, "hide")}>{isEn() ? "Minimize to taskbar" : "Свернуть в панель задач"}</button>
      <button onclick={() => toggleGroup(dockCtx!.group.id, "close")}>{isEn() ? "Close group" : "Закрыть группу"}</button>
      <button onclick={() => void togglePinGroup(dockCtx!.group)}>
        {isGroupPinned(dockCtx.group) ? (isEn() ? "Unpin group from top" : "Открепить группу от верха") : (isEn() ? "Pin entire group on top" : "Закрепить всю группу поверх")}
      </button>
      <button onclick={() => void moveGroupOrder(dockCtx!.group.id, -1)}>{isEn() ? "Move group up" : "Переместить группу выше"}</button>
      <button onclick={() => void moveGroupOrder(dockCtx!.group.id, 1)}>{isEn() ? "Move group down" : "Переместить группу ниже"}</button>
      <button onclick={() => { const gid = dockCtx!.group.id; closeDockCtx(); void pickExternalWindow(gid); }}>{isEn() ? "Attach window by click…" : "Прикрепить окно кликом…"}</button>
      <button onclick={() => { const gid = dockCtx!.group.id; closeDockCtx(); void api.openWindowGroupEditor(gid); }}>{isEn() ? "Members & hotkey…" : "Настроить состав и хоткей…"}</button>
      <button onclick={() => { dockCtx = null; customizeOpen = true; scheduleSyncSize(); }}>{isEn() ? "Customize Mini-Dock icons…" : "Настроить иконки Mini-Dock…"}</button>
      <button class="danger" onclick={() => {
        const gid = dockCtx!.group.id;
        closeDockCtx();
        void api.deleteWindowGroup(gid).then(syncDockData).catch((err) => {
          void api.logClientEvent("error", "dock_delete_group", String(err), { id: gid });
        });
      }}>{isEn() ? "Delete group" : "Удалить группу"}</button>
    </div>
  {:else if customizeOpen}
    <div class="dock-menu" class:vertical={isVertical && !collapsed} bind:this={menuEl} style="left: 6px;" role="dialog" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && closeDockCtx()}>
      <div class="dock-cust-hd">{isEn() ? "Mini-Dock icons" : "Ярлыки Mini-Dock"}</div>
      {#each [...activeDockActions, ...DOCK_ACTION_META.map((a) => a.id).filter((id) => !activeDockActions.includes(id))] as aid (aid)}
        {@const meta = DOCK_ACTION_META.find((a) => a.id === aid)}
        {#if meta}
          {@const checked = activeDockActions.includes(aid)}
          {@const idx = activeDockActions.indexOf(aid)}
          <div class="dock-cust-row">
            <label class="dock-cust-lbl">
              <input type="checkbox" {checked} onchange={() => toggleDockAction(aid)} />
              <span>{isEn() ? meta.labelEn : meta.labelRu}</span>
            </label>
            {#if checked}
              <div class="dock-cust-move">
                <button type="button" disabled={idx <= 0} onclick={() => moveDockAction(aid, -1)}>↑</button>
                <button type="button" disabled={idx >= activeDockActions.length - 1} onclick={() => moveDockAction(aid, 1)}>↓</button>
              </div>
            {/if}
          </div>
        {/if}
      {/each}
      <div class="dock-cust-foot">
        <button type="button" onclick={resetDockActions}>{isEn() ? "Reset" : "Сброс"}</button>
        <button type="button" class="ok" onclick={closeDockCtx}>{isEn() ? "Done" : "Готово"}</button>
      </div>
    </div>
  {/if}
</div>

<style>
  .dock-root {
    width: max-content;
    min-width: 100%;
    height: max-content;
    display: flex;
    align-items: flex-start;
    justify-content: flex-start;
    background: transparent;
    padding: 1px;
    user-select: none;
    overflow: visible;
  }
  .dock-bar {
    display: inline-flex;
    width: max-content;
    align-items: center;
    gap: 5px;
    padding: 4px 7px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    white-space: nowrap;
    transition: border-color 0.16s;
  }
  .dock-bar.vertical {
    flex-direction: column;
    align-items: stretch;
    min-width: 148px;
    padding: 6px;
    gap: 5px;
  }
  .dock-head-row {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .dock-head-row.vertical {
    justify-content: space-between;
    padding-bottom: 4px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .dock-quick-icons {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .dock-chips-list {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .dock-chips-list.vertical {
    flex-direction: column;
    align-items: stretch;
    gap: 4px;
  }
  .dock-bar.is-picking {
    border-color: var(--accent-border);
  }
  .dock-grip {
    cursor: grab;
    color: var(--ink-muted);
    font-size: 11px;
    letter-spacing: -1px;
    padding: 2px 4px;
    border-radius: 5px;
    line-height: 1;
  }
  .dock-grip:hover {
    color: var(--ink-primary);
    background: var(--bg-interactive);
  }
  .dock-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 24px;
    padding: 0 8px;
    border-radius: 6px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--ink-primary);
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    transition: border-color 0.12s, background 0.12s;
  }
  .dock-bar.vertical .dock-chip {
    width: 100%;
    justify-content: flex-start;
  }
  .dock-bar.vertical .chip-cnt {
    margin-left: auto;
  }
  .dock-chip:hover {
    border-color: var(--accent-border);
    background: var(--bg-interactive);
  }
  .dock-bar.collapsed {
    flex-direction: row !important;
    align-items: center !important;
    min-width: 0;
    padding: 3px 6px;
    gap: 5px;
  }
  .dock-chip.active {
    border-color: var(--accent-border);
    background: color-mix(in srgb, var(--accent) 32%, var(--bg-canvas));
    color: #fff;
  }
  .dock-chip.hidden {
    border-color: rgba(255, 255, 255, 0.16);
    background: color-mix(in srgb, var(--ink-secondary) 12%, var(--bg-canvas));
    color: var(--ink-secondary);
  }
  .dock-chip.closed,
  .dock-chip.empty {
    color: var(--ink-muted);
    background: var(--bg-canvas);
    border-color: var(--border-subtle);
  }
  .dock-chip.collapsed-pill {
    padding: 0 7px;
    gap: 5px;
  }
  .st-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--ink-muted);
    flex-shrink: 0;
  }
  .st-dot.active {
    background: var(--ok);
  }
  .st-dot.hidden {
    background: var(--warn);
  }
  .chip-name {
    max-width: 112px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .chip-cnt {
    font-size: 10px;
    color: var(--ink-muted);
  }
  .dock-icon-btn {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    display: grid;
    place-items: center;
    color: var(--ink-secondary);
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
  }
  .dock-icon-btn:hover {
    border-color: var(--accent-border);
    color: var(--ink-primary);
    background: var(--bg-interactive);
  }
  .dock-icon-btn.pinned {
    border-color: var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .dock-icon-btn.picking {
    border-color: var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-text);
    animation: dockPickPulse 1.1s ease-in-out infinite;
  }
  @keyframes dockPickPulse {
    0%, 100% { opacity: 1; }
    50% { opacity: 0.62; }
  }
  .dock-status-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 20px;
    padding: 0 7px;
    border-radius: 6px;
    font-size: 10.5px;
    font-weight: 500;
    color: var(--ink-secondary);
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
  }
  .dock-status-pill.picking {
    color: var(--ink-primary);
    background: var(--accent-soft);
    border-color: var(--accent-border);
    font-weight: 600;
  }
  .dock-status-pill.ok {
    color: var(--ok);
    border-color: color-mix(in srgb, var(--ok) 40%, transparent);
    background: color-mix(in srgb, var(--ok) 12%, transparent);
  }
  .pulse-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
    animation: dockPickPulse 0.9s ease-in-out infinite;
  }
  .dock-menu {
    position: fixed;
    top: 34px;
    z-index: 90;
    background: var(--bg-overlay);
    border: 1px solid var(--border-default);
    border-radius: 9px;
    padding: 5px;
    display: flex;
    flex-direction: column;
    min-width: 196px;
    box-shadow: var(--specular-shadow);
  }
  .dock-menu.vertical {
    top: 42px;
  }
  .dock-menu button {
    text-align: left;
    padding: 6px 9px;
    border-radius: 6px;
    font-size: 11.5px;
    color: var(--ink-secondary);
  }
  .dock-menu button:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .dock-menu button.danger:hover {
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 14%, transparent);
  }
  .dock-chip.drag-over {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  .dock-cust-hd {
    font-size: 10.5px;
    font-weight: 700;
    color: var(--ink-muted);
    text-transform: uppercase;
    padding: 3px 6px 5px;
  }
  .dock-cust-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 3px 6px;
    font-size: 11px;
    color: var(--ink-secondary);
  }
  .dock-cust-lbl {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    white-space: nowrap;
  }
  .dock-cust-move {
    display: inline-flex;
    gap: 2px;
  }
  .dock-cust-move button {
    width: 18px;
    height: 18px;
    padding: 0;
    text-align: center;
    background: var(--bg-interactive);
  }
  .dock-cust-foot {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
    border-top: 1px solid var(--border-subtle);
    margin-top: 4px;
    padding-top: 5px;
  }
  .dock-cust-foot button.ok {
    background: var(--btn-primary-bg);
    color: var(--btn-primary-fg);
    border: 1px solid var(--btn-primary-border);
  }
</style>
