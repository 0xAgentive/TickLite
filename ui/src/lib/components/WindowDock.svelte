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
  let collapsed = $state(false);

  let isVertical = $derived(store.appPrefs.window_dock_orientation !== "horizontal");

  $effect(() => {
    void dockCtx;
    void isVertical;
    void groups.length;
    void tick().then(() => syncWindowSize());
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
    setTimeout(() => void syncWindowSize(), 30);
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
    if (dockCtx) {
      dockCtx = null;
      void tick().then(() => syncWindowSize());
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
    const rect = barEl.getBoundingClientRect();
    let w = Math.max(collapsed ? 116 : isVertical ? 148 : 150, Math.min(1240, Math.ceil(rect.width) + 4));
    const barH = Math.max(30, Math.min(740, Math.ceil(rect.height) + 4));
    let h = barH;
    if (dockCtx && menuEl) {
      const mRect = menuEl.getBoundingClientRect();
      const menuH = Math.ceil(mRect.height);
      const menuLeft = Math.max(4, Math.min(dockCtx.x, 120));
      const menuTop = isVertical && !collapsed ? Math.min(48, Math.max(4, barH - 28)) : 34;
      h = Math.max(barH, Math.min(760, menuTop + menuH + 10));
      w = Math.max(w, Math.min(1240, menuLeft + Math.ceil(mRect.width) + 8));
    }
    await api.resizeWindowDock(w, h);
  }

  async function handleGripDragStart() {
    if (!isTauriRuntime()) return;
    try {
      const win = getCurrentWindow();
      await win.startDragging();
      setTimeout(async () => {
        try {
          const pos = await win.outerPosition();
          await api.saveWindowDockPos(pos.x, pos.y);
        } catch {
          // ignore
        }
      }, 250);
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
      if (groups.length === 0 || document.hidden) return;
      void api.getWindowGroupsStatus().then((stList) => {
        const map: Record<string, WindowGroupStatusDto> = {};
        for (const s of stList) map[s.id] = s;
        statuses = map;
      }).catch(() => {});
    }, 3000);

    let unlistenWg: (() => void) | null = null;
    let unlistenItems: (() => void) | null = null;
    let unlistenPicker: (() => void) | null = null;
    let unlistenFocus: (() => void) | null = null;
    if (isTauriRuntime()) {
      getCurrentWindow().onFocusChanged(({ payload: focused }) => {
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
      unlistenWg?.();
      unlistenItems?.();
      unlistenPicker?.();
      unlistenFocus?.();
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
      title={isEn() ? "Drag window groups dock" : "Перетащить панель групп окон"}
      aria-label={isEn() ? "Drag" : "Перетащить"}
    >
      ⋮⋮
    </button>
    {#if !collapsed}
      <div class="dock-quick-icons">
      <button
        class="dock-icon-btn"
        onclick={quickCaptureNewGroup}
        title={isEn() ? "Create group from open TickLite windows" : "Создать группу из открытых окон TickLite"}
        aria-label={isEn() ? "Create group from open TickLite windows" : "Создать группу из открытых окон TickLite"}
      >
        <Icon name="plus" size={12} />
      </button>
      {#if groups.length > 0}
        {@const targetGrp = groups.find((g) => statuses[g.id]?.state === "active") ?? groups[0]}
        {@const targetPinned = targetGrp ? isGroupPinned(targetGrp) : false}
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
      {:else}
        <button
          class="dock-icon-btn"
          onclick={() => {
            void api.openWindowGroupEditor(null);
          }}
          title={isEn() ? "Configure new window group (multi-select)" : "Настройка новой группы окон (мультивыбор)"}
          aria-label={isEn() ? "Configure new window group" : "Настройка новой группы окон"}
        >
          <Icon name="sliders" size={11} />
        </button>
      {/if}
      <button
        class="dock-icon-btn"
        onclick={minimizeAllGroups}
        title={isEn() ? "Minimize all active groups" : "Свернуть все активные группы"}
        aria-label={isEn() ? "Minimize all active groups" : "Свернуть все активные группы"}
      >
        <Icon name="layers" size={11} />
      </button>
      <button
        class="dock-icon-btn"
        onclick={closeAllExceptMain}
        title={isEn() ? "Close all windows except main" : "Закрыть все окна кроме главного"}
        aria-label={isEn() ? "Close all windows except main" : "Закрыть все окна кроме главного"}
      >
        <Icon name="x-circle" size={11} />
      </button>
      <button
        class="dock-icon-btn"
        onclick={toggleCollapsed}
        title={isEn() ? "Collapse Mini-Dock into a compact pill" : "Свернуть Mini-Dock в компактную пилюлю"}
        aria-label={isEn() ? "Collapse Mini-Dock" : "Свернуть Mini-Dock"}
      >
        <Icon name={isVertical ? "chevron-up" : "chevron-left"} size={11} />
      </button>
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
      {#each groups as grp (grp.id)}
        {@const st = statuses[grp.id]?.state ?? (grp.windows.length === 0 ? "empty" : "closed")}
        {@const pinned = isGroupPinned(grp)}
        <button
          class="dock-chip"
          class:active={st === "active"}
          class:hidden={st === "hidden"}
          class:closed={st === "closed"}
          class:empty={st === "empty"}
          onclick={() => toggleGroup(grp.id)}
          oncontextmenu={(e) => {
            e.preventDefault();
            dockCtx = dockCtx?.group.id === grp.id ? null : { x: e.clientX, group: grp };
          }}
          title={isEn()
            ? `${grp.name} (${statuses[grp.id]?.open_count ?? 0}/${grp.windows.length} open · ${st})${pinned ? " · [On top]" : ""}${grp.hotkey ? ` · [${grp.hotkey}]` : ""} — LMB: show/minimize, RMB: actions`
            : `${grp.name} (${statuses[grp.id]?.open_count ?? 0}/${grp.windows.length} откр. · ${st === "active" ? "активна" : st === "hidden" ? "свёрнута" : "закрыта"})${pinned ? " · [Поверх]" : ""}${grp.hotkey ? ` · [${grp.hotkey}]` : ""} — ЛКМ: показать/свернуть, ПКМ: действия`}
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
      <button onclick={() => { const gid = dockCtx!.group.id; closeDockCtx(); void pickExternalWindow(gid); }}>{isEn() ? "Attach window by click…" : "Прикрепить окно кликом…"}</button>
      <button onclick={() => { const gid = dockCtx!.group.id; closeDockCtx(); void api.openWindowGroupEditor(gid); }}>{isEn() ? "Members & hotkey…" : "Настроить состав и хоткей…"}</button>
      <button class="danger" onclick={() => { void api.deleteWindowGroup(dockCtx!.group.id).then(syncDockData); closeDockCtx(); }}>{isEn() ? "Delete group" : "Удалить группу"}</button>
    </div>
  {/if}
</div>

<style>
  .dock-root {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: flex-start;
    justify-content: flex-start;
    background: transparent;
    padding: 1px;
    user-select: none;
  }
  .dock-bar {
    display: inline-flex;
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
</style>
