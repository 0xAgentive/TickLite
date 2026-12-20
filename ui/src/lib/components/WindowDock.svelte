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

  $effect(() => {
    void dockCtx;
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

  async function syncWindowSize() {
    if (!isTauriRuntime() || !barEl) return;
    const rect = barEl.getBoundingClientRect();
    let w = Math.max(150, Math.min(1240, Math.ceil(rect.width) + 2));
    const barH = Math.max(32, Math.min(64, Math.ceil(rect.height) + 2));
    let h = barH;
    if (dockCtx && menuEl) {
      const mRect = menuEl.getBoundingClientRect();
      const menuH = Math.ceil(mRect.height);
      const menuLeft = Math.max(4, Math.min(dockCtx.x, 220));
      h = Math.max(barH, 32 + menuH + 10);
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

  async function toggleGroup(id: string) {
    dockCtx = null;
    try {
      await api.toggleWindowGroup(id, "window_dock");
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
    if (isTauriRuntime()) {
      listen("window_groups:changed", () => {
        void syncDockData();
      }).then((fn) => (unlistenWg = fn));
      listen<string>("items:changed", (e) => {
        if (e.payload === "prefs") void store.refreshAppPrefs();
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
      clearInterval(timer);
      clearTimeout(feedbackTimer);
      unlistenWg?.();
      unlistenItems?.();
      unlistenPicker?.();
    };
  });
</script>

<svelte:window onclick={() => (dockCtx = null)} onkeydown={(e) => e.key === "Escape" && (dockCtx = null)} />

<div class="dock-root">
  <div class="dock-bar hairline-panel" class:is-picking={picking} bind:this={barEl}>
    <button
      class="dock-grip"
      onmousedown={handleGripDragStart}
      title={isEn() ? "Drag window groups dock" : "Перетащить панель групп окон"}
      aria-label={isEn() ? "Drag" : "Перетащить"}
    >
      ⋮⋮
    </button>

    {#if collapsed}
      <button
        class="dock-chip active"
        onclick={toggleCollapsed}
        title={isEn() ? "Expand floating window groups Mini-Dock" : "Развернуть плавающий Mini-Dock групп окон"}
      >
        <Icon name="window-group" size={11} />
        <span class="chip-name">{isEn() ? "Windows" : "Окна"}</span>
        <span class="chip-cnt tabular">{groups.length}</span>
      </button>
    {:else if groups.length === 0}
      <button class="dock-chip empty" onclick={quickCaptureNewGroup} title={isEn() ? "Save currently open windows to a group" : "Сохранить текущие открытые окна в группу"}>
        <span class="st-dot empty"></span>
        <span>{isEn() ? "+ Window group" : "+ Группа окон"}</span>
      </button>
    {:else}
      {#each groups as grp (grp.id)}
        {@const st = statuses[grp.id]?.state ?? (grp.windows.length === 0 ? "empty" : "closed")}
        {@const pinned = isGroupPinned(grp)}
        <button
          class="dock-chip"
          class:active={st === "active"}
          class:hidden={st === "hidden"}
          class:empty={st === "empty"}
          onclick={() => toggleGroup(grp.id)}
          oncontextmenu={(e) => {
            e.preventDefault();
            dockCtx = dockCtx?.group.id === grp.id ? null : { x: e.clientX, group: grp };
          }}
          title={isEn()
            ? `${grp.name} (${grp.windows.length} win.)${pinned ? " · [On top]" : ""}${grp.hotkey ? ` · [${grp.hotkey}]` : ""} — LMB: show/collapse, RMB: actions`
            : `${grp.name} (${grp.windows.length} ок.)${pinned ? " · [Поверх]" : ""}${grp.hotkey ? ` · [${grp.hotkey}]` : ""} — ЛКМ: показать/свернуть, ПКМ: действия`}
        >
          <span class="st-dot" class:active={st === "active"} class:hidden={st === "hidden"} class:empty={st === "empty"}></span>
          <span class="chip-name">{truncateName(grp.name)}</span>
          {#if pinned}
            <Icon name="pin" size={9} color="var(--accent)" />
          {/if}
          <span class="chip-cnt tabular">{grp.windows.length}</span>
        </button>
      {/each}
    {/if}

    {#if !collapsed}
      <span class="dock-sep"></span>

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
        onclick={toggleCollapsed}
        title={isEn() ? "Collapse Mini-Dock into a compact pill" : "Свернуть Mini-Dock в компактную пилюлю"}
        aria-label={isEn() ? "Collapse Mini-Dock" : "Свернуть Mini-Dock"}
      >
        <Icon name="chevron-left" size={11} />
      </button>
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
    <div class="dock-menu hairline-panel" bind:this={menuEl} style="left: {Math.max(4, Math.min(dockCtx.x, 220))}px;" role="menu" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (dockCtx = null)}>
      <button onclick={() => toggleGroup(dockCtx!.group.id)}>{isEn() ? "Show / hide" : "Показать / скрыть"}</button>
      <button onclick={() => void togglePinGroup(dockCtx!.group)}>
        {isGroupPinned(dockCtx.group) ? (isEn() ? "Unpin group from top" : "Открепить группу от верха") : (isEn() ? "Pin entire group on top" : "Закрепить всю группу поверх")}
      </button>
      <button onclick={() => { const gid = dockCtx!.group.id; dockCtx = null; void pickExternalWindow(gid); }}>{isEn() ? "Attach window by click…" : "Прикрепить окно кликом…"}</button>
      <button onclick={() => { const gid = dockCtx!.group.id; dockCtx = null; void api.openWindowGroupEditor(gid); }}>{isEn() ? "Members & hotkey…" : "Настроить состав и хоткей…"}</button>
      <button onclick={() => updateGroupLayout(dockCtx!.group.id)}>{isEn() ? "Remember current positions" : "Запомнить текущие позиции"}</button>
      <button onclick={() => { void api.deleteWindowGroup(dockCtx!.group.id).then(syncDockData); dockCtx = null; }}>{isEn() ? "Delete group" : "Удалить группу"}</button>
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
    gap: 4px;
    height: 30px;
    padding: 2px 6px;
    border-radius: 9px;
    background: color-mix(in srgb, var(--bg-void, #050507) 94%, transparent);
    border: 1px solid var(--border-default, rgba(255, 255, 255, 0.12));
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.6), inset 0 1px 0 rgba(255, 255, 255, 0.05);
    white-space: nowrap;
    transition: border-color 0.16s, box-shadow 0.16s;
  }
  .dock-bar.is-picking {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent-border), 0 6px 24px rgba(0, 0, 0, 0.65);
  }
  .dock-grip {
    cursor: grab;
    color: var(--ink-muted, #71717a);
    font-size: 11px;
    letter-spacing: -1px;
    padding: 2px 4px;
    border-radius: 5px;
    line-height: 1;
  }
  .dock-grip:hover {
    color: var(--ink-primary, #fff);
    background: var(--bg-interactive, #1d1d24);
  }
  .dock-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 22px;
    padding: 0 8px;
    border-radius: 6px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--ink-primary, #fff);
    background: var(--bg-elevated, #121216);
    border: 1px solid var(--border-default, #2a2a35);
    transition: border-color 0.12s, background 0.12s;
  }
  .dock-chip:hover {
    border-color: var(--accent);
    background: var(--bg-interactive, #1d1d24);
  }
  .dock-chip.active {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .dock-chip.empty {
    color: var(--ink-muted, #8e8e98);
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
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--ok) 25%, transparent);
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
    color: var(--ink-muted, #8e8e98);
  }
  .dock-sep {
    width: 1px;
    height: 16px;
    background: var(--border-subtle, #24242d);
    margin: 0 2px;
  }
  .dock-icon-btn {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    display: grid;
    place-items: center;
    color: var(--ink-secondary, #c4c4cc);
    background: var(--bg-elevated, #121216);
    border: 1px solid var(--border-default, #2a2a35);
  }
  .dock-icon-btn:hover {
    border-color: var(--accent);
    color: var(--ink-primary, #fff);
  }
  .dock-icon-btn.pinned {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .dock-icon-btn.picking {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent-text);
    animation: dockPickPulse 1.1s ease-in-out infinite;
  }
  @keyframes dockPickPulse {
    0%, 100% { opacity: 1; }
    50% { opacity: 0.62; }
  }
  .dock-hint-pill,
  .dock-status-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 20px;
    padding: 0 7px;
    margin-left: 2px;
    border-radius: 6px;
    font-size: 10.5px;
    font-weight: 500;
    color: var(--ink-secondary);
    background: var(--bg-elevated);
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
    border-color: rgba(56, 184, 124, 0.4);
    background: rgba(56, 184, 124, 0.12);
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
    top: 32px;
    z-index: 90;
    background: var(--bg-overlay, #18181f);
    border-radius: 8px;
    padding: 4px;
    display: flex;
    flex-direction: column;
    min-width: 160px;
  }
  .dock-menu button {
    text-align: left;
    padding: 5px 8px;
    border-radius: 5px;
    font-size: 11.5px;
    color: var(--ink-secondary, #c4c4cc);
  }
  .dock-menu button:hover {
    background: var(--bg-interactive, #24242d);
    color: var(--ink-primary, #fff);
  }
</style>
