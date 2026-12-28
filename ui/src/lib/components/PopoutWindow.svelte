<script lang="ts">
  import { onMount } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { emit, listen } from "@tauri-apps/api/event";
  import { api, isTauriRuntime, type FocusSnapshot, type SmartView, type WindowGroupDto } from "../api";
  import { initDiagHandlers, reportUiMounted } from "../diag";
  import { isEn } from "../i18n.svelte";
  import { popoverScope } from "../popover.svelte";
  import { store } from "../store.svelte";
  import CalendarView from "./CalendarView.svelte";
  import DetailPane from "./DetailPane.svelte";
  import FocusSettingsModal from "./FocusSettingsModal.svelte";
  import HabitsView from "./HabitsView.svelte";
  import NoteImportModal from "./NoteImportModal.svelte";
  import PdfExportModal from "./PdfExportModal.svelte";
  import PomodoroView from "./PomodoroView.svelte";
  import TaskList from "./TaskList.svelte";
  import WindowControls from "./WindowControls.svelte";
  import WindowGroupEditor from "./WindowGroupEditor.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    route: string;
  }

  let { route }: Props = $props();
  let alwaysOnTop = $state(false);
  let popKind = $state<"item" | "view" | "calendar" | "pomodoro" | "habits" | "window-group-editor">("item");
  let popId = $state<string>("");
  let popWgId = $state<string | null>(null);
  let syncError = $state<string | null>(null);
  let debounceTimer: ReturnType<typeof setTimeout> | undefined;
  let unlistenChanged: (() => void) | null = null;
  let unlistenPomo: (() => void) | null = null;
  let unlistenWg: (() => void) | null = null;
  let unlistenPin: (() => void) | null = null;

  // BL-013 + BL-065 + BL-172: Popout header Window Groups controls, customizable toolbar & edge-clamped tooltips
  let wgDropOpen = $state(false);
  let wgCreateOpen = $state(false);
  let toolbarCustomizeOpen = $state(false);
  let newGroupName = $state("");
  let headerTip = $state<{ title: string; desc?: string; hotkey?: string; x: number; y: number } | null>(null);

  const POPOUT_ACTION_META: { id: string; labelRu: string; labelEn: string }[] = [
    { id: "create_group", labelRu: "Создать группу (+)", labelEn: "Create group (+)" },
    { id: "groups_menu", labelRu: "Меню групп окон", labelEn: "Window groups menu" },
    { id: "detach_group", labelRu: "Убрать окно из группы", labelEn: "Remove window from group" },
    { id: "minimize_group", labelRu: "Свернуть группу", labelEn: "Minimize group" },
    { id: "close_group", labelRu: "Закрыть группу", labelEn: "Close group" },
    { id: "pick_window", labelRu: "Прикрепить окно кликом", labelEn: "Attach window by click" },
    { id: "group_editor", labelRu: "Состав и хоткей", labelEn: "Members & hotkey" },
    { id: "toggle_dock", labelRu: "Показать/скрыть Mini-Dock", labelEn: "Toggle Mini-Dock" },
    { id: "pin", labelRu: "Закрепить поверх (F12)", labelEn: "Pin on top (F12)" },
  ];

  let activeToolbarActions = $derived.by(() => {
    const raw = store.appPrefs.popout_toolbar_actions;
    const valid = new Set(POPOUT_ACTION_META.map((a) => a.id));
    if (Array.isArray(raw)) {
      return raw.filter((id) => valid.has(id));
    }
    return POPOUT_ACTION_META.map((a) => a.id);
  });

  function togglePopoutToolbarAction(actionId: string) {
    const cur = [...activeToolbarActions];
    const next = cur.includes(actionId)
      ? cur.filter((id) => id !== actionId)
      : [...cur, actionId];
    void store.saveAppPrefs({ popout_toolbar_actions: next });
  }

  function movePopoutToolbarAction(actionId: string, dir: -1 | 1) {
    const cur = [...activeToolbarActions];
    const idx = cur.indexOf(actionId);
    if (idx < 0) return;
    const swap = idx + dir;
    if (swap < 0 || swap >= cur.length) return;
    [cur[idx], cur[swap]] = [cur[swap], cur[idx]];
    void store.saveAppPrefs({ popout_toolbar_actions: cur });
  }

  function resetPopoutToolbarActions() {
    void store.saveAppPrefs({ popout_toolbar_actions: POPOUT_ACTION_META.map((a) => a.id) });
  }

  async function detachFromActiveGroups() {
    const targets = [...memberGroupsList];
    if (targets.length === 0) return;
    try {
      for (const grp of targets) {
        await api.toggleWindowInGroup(grp.id, currentWinLabel);
      }
      await store.refreshWindowGroups();
      const names = targets.map((g) => g.name).join(", ");
      store.showToast(
        isEn() ? `Removed window from: ${names}` : `Окно убрано из: ${names}`,
      );
    } catch (err) {
      store.showToast(isEn() ? `Detach error: ${err}` : `Ошибка открепления: ${err}`);
    }
  }

  function showHeaderTip(e: MouseEvent | FocusEvent, title: string, desc?: string, hotkey?: string) {
    const el = e.currentTarget as HTMLElement | null;
    if (!el) return;
    const r = el.getBoundingClientRect();
    const clampedX = Math.max(12, Math.min(window.innerWidth - 220, r.left + r.width / 2 - 104));
    headerTip = { title, desc, hotkey, x: clampedX, y: Math.min(window.innerHeight - 64, r.bottom + 6) };
  }
  function hideHeaderTip() {
    headerTip = null;
  }
  let currentWinLabel = $state("popout");
  let lastSyncedRoute = "";
  let mountedReported = false;
  let picking = $state(false);
  let pickerFeedback = $state<{ text: string; kind: "ok" | "cancel" } | null>(null);
  let pickerFeedbackTimer: ReturnType<typeof setTimeout> | undefined;

  function showPickerFeedback(text: string, kind: "ok" | "cancel") {
    clearTimeout(pickerFeedbackTimer);
    pickerFeedback = { text, kind };
    pickerFeedbackTimer = setTimeout(() => {
      pickerFeedback = null;
    }, 2800);
  }

  function parseViewToken(token: string): SmartView {
    const decoded = decodeURIComponent(token);
    if (decoded.startsWith("list:")) return { kind: "list", uid: decoded.slice(5) };
    if (decoded.startsWith("tag:")) return { kind: "tag", uid: decoded.slice(4) };
    if (decoded.startsWith("filter:")) return { kind: "filter", id: decoded.slice(7) };
    return { kind: decoded as SmartView["kind"] } as SmartView;
  }

  async function syncPopoutState(fromEvent = false) {
    try {
      syncError = null;
      // BL-184: Slim per-popKind hydration to avoid cloning full sidebar/items/focus history into every WebView2 isolate
      if (route === "#popout/window-group-editor" || route.startsWith("#popout/window-group-editor/")) {
        popKind = "window-group-editor";
        const raw = route.startsWith("#popout/window-group-editor/")
          ? route.replace("#popout/window-group-editor/", "")
          : "";
        const decoded = raw ? decodeURIComponent(raw) : "";
        popWgId = decoded && decoded !== "new" ? decoded : null;
        popId = popWgId ?? "";
        await Promise.all([store.refreshAppPrefs(), store.refreshWindowGroups()]);
      } else if (route === "#popout/pomodoro") {
        popKind = "pomodoro";
        popId = "pomodoro";
        const [, , snap, log] = await Promise.all([
          store.refreshAppPrefs(),
          store.refreshWindowGroups(),
          api.getFocusSnapshot(),
          api.listFocusLog(40),
        ]);
        store.focus = snap;
        store.focusLog = log;
      } else if (route === "#popout/habits") {
        popKind = "habits";
        popId = "habits";
        await Promise.all([store.refreshAppPrefs(), store.refreshWindowGroups(), store.refreshHabits()]);
      } else if (route === "#popout/calendar") {
        popKind = "calendar";
        popId = "calendar";
        await Promise.all([
          store.refreshAppPrefs(),
          store.refreshSidebar(),
          store.refreshWindowGroups(),
          store.refreshDatePresets(),
        ]);
        store.invalidateCache();
      } else if (route.startsWith("#popout/item/")) {
        popKind = "item";
        const uid = decodeURIComponent(route.replace("#popout/item/", ""));
        popId = uid;
        const [, , , , focusSnap] = await Promise.all([
          store.refreshAppPrefs(),
          store.refreshSidebar(),
          store.refreshWindowGroups(),
          store.refreshDatePresets(),
          api.getFocusSnapshot().catch(() => null),
        ]);
        if (focusSnap) store.focus = focusSnap;
        if (isTauriRuntime() && currentWinLabel && currentWinLabel !== "popout") {
          void api.updatePopoutTarget(currentWinLabel, "item", uid).catch(() => {});
        }
        const activeEl = document.activeElement as HTMLElement | null;
        if (
          fromEvent &&
          activeEl &&
          (activeEl.tagName === "INPUT" ||
            activeEl.tagName === "TEXTAREA" ||
            activeEl.isContentEditable ||
            Boolean(activeEl.closest(".cm-editor")))
        ) {
          return;
        }
        await store.selectItem(uid);
      } else if (route.startsWith("#popout/view/")) {
        popKind = "view";
        const rawToken = decodeURIComponent(route.replace("#popout/view/", ""));
        const view = parseViewToken(route.replace("#popout/view/", ""));
        popId = rawToken;
        await Promise.all([
          store.refreshAppPrefs(),
          store.refreshSidebar(),
          store.refreshWindowGroups(),
          store.refreshDatePresets(),
          store.refreshFilters(),
          store.refreshTemplates(),
        ]);
        await store.loadView(view, false, true);
      }
    } catch (err) {
      syncError = err instanceof Error ? err.message : String(err);
    }
  }

  $effect(() => {
    const r = route;
    if (r && r !== lastSyncedRoute) {
      lastSyncedRoute = r;
      void syncPopoutState(false).then(() => {
        if (!mountedReported) {
          mountedReported = true;
          reportUiMounted({ route: r, popout: true });
        }
      });
    }
  });

  onMount(() => {
    initDiagHandlers();
    store.applyTheme();
    if (isTauriRuntime()) {
      try {
        currentWinLabel = getCurrentWindow().label;
      } catch {
        // ignore
      }
    }
    let unlistenPicker: (() => void) | null = null;
    if (isTauriRuntime()) {
      let pendingPrefs = false;
      let pendingItems = false;
      listen<string>("items:changed", (e) => {
        if (e.payload === "prefs") pendingPrefs = true;
        else pendingItems = true;
        const lastPayload = e.payload;
        clearTimeout(debounceTimer);
        debounceTimer = setTimeout(async () => {
          const doPrefs = pendingPrefs;
          const doItems = pendingItems;
          pendingPrefs = false;
          pendingItems = false;
          // BL-173: NEVER suppress "prefs" broadcasts across sibling popout windows!
          if (doPrefs) {
            await store.refreshAppPrefs();
          }
          if (doItems) {
            if (lastPayload !== "sync" && lastPayload !== "ai_apply" && lastPayload !== "ai_rollback" && store.isRecentLocalMutation()) return;
            await syncPopoutState(true);
          }
        }, 120);
      }).then((fn) => {
        unlistenChanged = fn;
      });
      listen<FocusSnapshot>("pomo:tick", (e) => {
        // BL-183: Ignore 1Hz ticks on unrelated or hidden popout windows
        if (document.hidden) return;
        const snap = e.payload;
        if (
          popKind === "pomodoro" ||
          popKind === "view" ||
          (popKind === "item" && snap?.linked_item_uid === popId)
        ) {
          store.focus = snap;
        }
      }).then((fn) => {
        unlistenPomo = fn;
      });
      listen("window_groups:changed", () => {
        void store.refreshWindowGroups();
      }).then((fn) => {
        unlistenWg = fn;
      });
      listen<{ active: boolean; status?: string; title?: string }>("window_picker:state", (e) => {
        const p = e.payload;
        if (!p) return;
        picking = Boolean(p.active);
        if (!p.active) {
          if (p.status === "added" && p.title) {
            showPickerFeedback(isEn() ? `Window added: ${p.title}` : `Окно добавлено: ${p.title}`, "ok");
          } else if (p.status === "cancelled") {
            showPickerFeedback(isEn() ? "Window selection cancelled" : "Выбор окна отменён", "cancel");
          }
        }
      }).then((fn) => {
        unlistenPicker = fn;
      });
      listen<{ pinned: boolean; group_id?: string; group_name?: string; label?: string }>("window:pin-changed", (e) => {
        const p = e.payload;
        if (!p) return;
        const lbl = currentWinLabel || getCurrentWindow().label;
        if (p.label && p.label === lbl) {
          alwaysOnTop = Boolean(p.pinned);
          return;
        }
        if (p.group_id) {
          const grp = store.windowGroups.find((g) => g.id === p.group_id);
          const inGroup = grp?.windows.some(
            (m) => m.kind === "ticklite" && ((m.target_kind === popKind && m.target_id === popId) || m.target_id === lbl),
          );
          if (inGroup) {
            alwaysOnTop = Boolean(p.pinned);
          }
        }
      }).then((fn) => {
        unlistenPin = fn;
      });
    }
    return () => {
      clearTimeout(debounceTimer);
      clearTimeout(pickerFeedbackTimer);
      unlistenChanged?.();
      unlistenPomo?.();
      unlistenWg?.();
      unlistenPin?.();
      unlistenPicker?.();
    };
  });

  async function togglePinTop() {
    const nextPinned = !alwaysOnTop;
    alwaysOnTop = nextPinned;
    if (isTauriRuntime()) {
      const label = currentWinLabel || getCurrentWindow().label;
      const res = await api.toggleWindowPinSmart(label, nextPinned);
      alwaysOnTop = res.pinned;
      if (res.group_name) {
        store.showToast(
          isEn()
            ? `${res.pinned ? "Pinned" : "Unpinned"} group "${res.group_name}" (${res.affected_count} windows)`
            : `${res.pinned ? "Закреплена" : "Откреплена"} группа «${res.group_name}» (окон: ${res.affected_count})`,
        );
      }
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === "F12") {
      e.preventDefault();
      togglePinTop();
    }
  }

  let windowTitle = $derived.by(() => {
    if (popKind === "calendar") return isEn() ? "Calendar" : "Календарь";
    if (popKind === "pomodoro") return isEn() ? "Pomodoro" : "Помодоро";
    if (popKind === "habits") return isEn() ? "Habits" : "Привычки";
    if (popKind === "window-group-editor") return isEn() ? "Window Group Settings" : "Настройка группы окон";
    if (popKind === "item") return store.selectedDetail?.title?.trim() || (isEn() ? "Task" : "Задача");
    if (popKind === "view") return store.viewTitle() || (isEn() ? "List" : "Список");
    return isEn() ? "Window" : "Окно";
  });

  function isThisWindowInGroup(grp: WindowGroupDto): boolean {
    const targetKind =
      popKind === "calendar" || popKind === "pomodoro" || popKind === "habits" || popKind === "view"
        ? popKind
        : "item";
    const targetId =
      popKind === "item"
        ? decodeURIComponent(route.replace("#popout/item/", ""))
        : popKind === "view"
          ? decodeURIComponent(route.replace("#popout/view/", ""))
          : popKind;
    return grp.windows.some(
      (m) =>
        m.kind === "ticklite" &&
        m.target_kind === targetKind &&
        m.target_id === targetId,
    );
  }

  let memberGroup = $derived(store.windowGroups.find(isThisWindowInGroup) ?? null);
  let activeTargetGroup = $derived(memberGroup ?? store.windowGroups[0] ?? null);
  let groupPinned = $derived(
    memberGroup ? memberGroup.windows.length > 0 && memberGroup.windows.every((w) => w.always_on_top) : false,
  );

  async function toggleInGroup(grp: WindowGroupDto) {
    try {
      await api.toggleWindowInGroup(grp.id, currentWinLabel);
      await store.refreshWindowGroups();
    } catch (err) {
      store.showToast(isEn() ? `Window group error: ${err}` : `Ошибка группы окон: ${err}`);
    }
  }

  async function triggerPickExternalWindow() {
    if (picking) return;
    try {
      let gid = activeTargetGroup?.id;
      if (!gid) {
        const created = await api.quickCreateGroupForWindow(windowTitle, currentWinLabel);
        await store.refreshWindowGroups();
        gid = created.id;
      }
      picking = true;
      pickerFeedback = null;
      const added = await api.pickWindowForGroup(gid);
      if (added) {
        showPickerFeedback(isEn() ? `Window added: ${added.title}` : `Окно добавлено: ${added.title}`, "ok");
        await store.refreshWindowGroups();
      } else {
        showPickerFeedback(isEn() ? "Window selection cancelled" : "Выбор окна отменён", "cancel");
      }
    } catch (err) {
      store.showToast(isEn() ? `Window picker error: ${err}` : `Ошибка выбора окна: ${err}`);
    } finally {
      picking = false;
    }
  }

  async function toggleMemberGroupVisibility(grp: WindowGroupDto, forceAction?: "toggle" | "show" | "hide" | "close") {
    wgDropOpen = false;
    try {
      await api.toggleWindowGroup(grp.id, currentWinLabel, forceAction);
      await store.refreshWindowGroups();
    } catch (err) {
      store.showToast(isEn() ? `Group toggle error: ${err}` : `Ошибка переключения группы: ${err}`);
    }
  }

  async function toggleMemberGroupPin(grp: WindowGroupDto) {
    wgDropOpen = false;
    try {
      const nextPin = !(grp.windows.length > 0 && grp.windows.every((w) => w.always_on_top));
      await api.pinWindowGroup(grp.id, nextPin);
      alwaysOnTop = nextPin;
      await store.refreshWindowGroups();
      store.showToast(
        isEn()
          ? (nextPin ? `Group "${grp.name}" pinned on top` : `Group "${grp.name}" unpinned`)
          : (nextPin ? `Группа «${grp.name}» поверх всех` : `Группа «${grp.name}» откреплена`),
      );
    } catch (err) {
      store.showToast(isEn() ? `Group pin error: ${err}` : `Ошибка закрепления группы: ${err}`);
    }
  }

  async function rememberGroupPositions(grp: WindowGroupDto) {
    wgDropOpen = false;
    try {
      await api.updateWindowGroupLayout(grp.id);
      await store.refreshWindowGroups();
      store.showToast(isEn() ? `Positions saved for group "${grp.name}"` : `Позиции окон группы «${grp.name}» сохранены`);
    } catch (err) {
      store.showToast(isEn() ? `Failed to save positions: ${err}` : `Ошибка сохранения позиций: ${err}`);
    }
  }

  async function toggleMiniDockVisibility() {
    wgDropOpen = false;
    try {
      const next = !store.appPrefs.show_window_dock;
      await store.saveAppPrefs({ show_window_dock: next });
      await api.setWindowDockVisible(next);
    } catch (err) {
      store.showToast(isEn() ? `Mini-Dock error: ${err}` : `Ошибка мини-дока: ${err}`);
    }
  }

  let pickLoopActive = $state(false);
  let pickLoopStop = $state(false);
  let attachedInLoop = $state(0);
  let memberGroupsList = $derived(store.windowGroups.filter(isThisWindowInGroup));

  function stopPickLoop() {
    pickLoopStop = true;
    pickLoopActive = false;
  }

  async function runPickLoopForGroup(gid: string) {
    pickLoopActive = true;
    pickLoopStop = false;
    attachedInLoop = 0;
    picking = true;
    try {
      while (!pickLoopStop) {
        pickerFeedback = null;
        const added = await api.pickWindowForGroup(gid);
        if (!added) {
          if (attachedInLoop === 0) {
            showPickerFeedback(isEn() ? "Window selection cancelled" : "Выбор окна отменён", "cancel");
          } else {
            showPickerFeedback(
              isEn() ? `Attached windows: ${attachedInLoop}` : `Прикреплено окон: ${attachedInLoop}`,
              "ok",
            );
          }
          break;
        }
        attachedInLoop += 1;
        showPickerFeedback(isEn() ? `Added (${attachedInLoop}): ${added.title}` : `Добавлено (${attachedInLoop}): ${added.title}`, "ok");
        await store.refreshWindowGroups();
      }
    } catch (err) {
      store.showToast(isEn() ? `Window picker error: ${err}` : `Ошибка выбора окна: ${err}`);
    } finally {
      picking = false;
      pickLoopActive = false;
    }
  }

  async function submitQuickGroup(e: Event) {
    e.preventDefault();
    const nm = newGroupName.trim() || windowTitle;
    try {
      const created = await api.quickCreateGroupForWindow(nm, currentWinLabel);
      newGroupName = "";
      wgCreateOpen = false;
      await store.refreshWindowGroups();
      store.showToast(isEn() ? `Group "${nm}" created — click windows to attach (Esc to finish)` : `Группа «${nm}» создана — кликайте по окнам (Esc — готово)`);
      if (created?.id) {
        void runPickLoopForGroup(created.id);
      }
    } catch (err) {
      store.showToast(isEn() ? `Failed to create group: ${err}` : `Ошибка создания группы: ${err}`);
    }
  }

  $effect(() => {
    const titleText = windowTitle;
    if (isTauriRuntime() && titleText) {
      void getCurrentWindow().setTitle(`${titleText} — TickLite`).catch(() => {});
    }
  });

  $effect(() => {
    if (store.aiPanelOpen) {
      const ctx = store.aiContextScope;
      store.aiPanelOpen = false;
      void emit("main:open_panel", { panel: "ai", scope: ctx.scope, scopeId: ctx.scopeId, label: ctx.label });
      void api.showMainWindow();
    }
  });
  $effect(() => {
    if (store.settingsModalOpen) {
      const section = store.settingsSection;
      store.settingsModalOpen = false;
      void emit("main:open_panel", { panel: "settings", section });
      void api.showMainWindow();
    }
  });
  $effect(() => {
    if (store.activeTab === "statistics") {
      store.activeTab = "tasks";
      void emit("main:open_panel", { panel: "statistics" });
      void api.showMainWindow();
    }
  });
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="popout-shell">
  {#if !store.appPrefs.popout_hide_top_bar || popKind !== "item"}
  <header
    class="popout-bar"
    class:with-wc={isTauriRuntime()}
    data-tauri-drag-region
    oncontextmenu={(e) => {
      if (popKind === "window-group-editor") return;
      e.preventDefault();
      toolbarCustomizeOpen = !toolbarCustomizeOpen;
      wgDropOpen = false;
      wgCreateOpen = false;
    }}
  >
    <span class="pop-badge" data-tauri-drag-region title={windowTitle}>
      {windowTitle}
    </span>

    <div class="pop-right">
      {#if popKind !== "window-group-editor"}
      {#each activeToolbarActions as actId (actId)}
        {#if actId === "create_group"}
          <div
            class="wg-pop-wrap"
            use:popoverScope={{ id: "popout-wg-create", open: wgCreateOpen, close: () => (wgCreateOpen = false) }}
          >
            <button
              type="button"
              class="icon-hdr-btn"
              class:active={wgCreateOpen}
              onclick={() => {
                wgDropOpen = false;
                toolbarCustomizeOpen = false;
                newGroupName = windowTitle;
                wgCreateOpen = !wgCreateOpen;
              }}
              onmouseenter={(e) => showHeaderTip(
                e,
                isEn() ? "New group + attach windows" : "Новая группа и прикрепление окон",
                isEn() ? "Create group with this window, then click other windows to attach" : "Создать группу и сразу прикреплять другие окна кликами",
              )}
              onmouseleave={hideHeaderTip}
              aria-label={isEn() ? "Create new window group" : "Создать новую группу окон"}
            >
              <Icon name="plus" size={14} />
            </button>
            {#if wgCreateOpen}
              <form class="wg-drop wg-create hairline-panel" onsubmit={submitQuickGroup}>
                <div class="wg-drop-hd">{isEn() ? "New window group" : "Новая группа окон"}</div>
                <input type="text" bind:value={newGroupName} placeholder={isEn() ? "Group name..." : "Название группы..."} autofocus />
                <div class="wg-cr-acts">
                  <button type="button" class="mini-btn" onclick={() => (wgCreateOpen = false)}>{isEn() ? "Cancel" : "Отмена"}</button>
                  <button type="submit" class="mini-btn ok">{isEn() ? "Create & attach" : "Создать и прикрепить"}</button>
                </div>
              </form>
            {/if}
          </div>
        {:else if actId === "groups_menu"}
          <div
            class="wg-pop-wrap"
            use:popoverScope={{ id: "popout-wg-drop", open: wgDropOpen, close: () => (wgDropOpen = false) }}
          >
            <button
              type="button"
              class="icon-hdr-btn"
              class:active={wgDropOpen || memberGroupsList.length > 0}
              onclick={() => {
                wgCreateOpen = false;
                toolbarCustomizeOpen = false;
                wgDropOpen = !wgDropOpen;
              }}
              onmouseenter={(e) => showHeaderTip(
                e,
                memberGroupsList.length > 0
                  ? (isEn() ? `Groups: ${memberGroupsList.map((g) => g.name).join(", ")}` : `Группы: ${memberGroupsList.map((g) => g.name).join(", ")}`)
                  : (isEn() ? "Window groups" : "Группы окон"),
                isEn() ? "Membership & workspace actions" : "Состав и действия рабочей группы",
              )}
              onmouseleave={hideHeaderTip}
              aria-label={isEn() ? "Window groups" : "Группы окон"}
            >
              {#if memberGroupsList.length > 0}<span class="wg-hdr-dot"></span>{/if}
              <Icon name="window-group" size={14} />
            </button>
            {#if wgDropOpen}
              <div class="wg-drop hairline-panel" role="menu">
                {#if activeTargetGroup}
                  <div class="wg-drop-hd">{isEn() ? `Group: ${activeTargetGroup.name}` : `Группа: ${activeTargetGroup.name}`}</div>
                  <button type="button" class="wg-drop-row" onclick={() => void toggleMemberGroupVisibility(activeTargetGroup!, "hide")}>
                    <span class="wg-row-l"><Icon name="minimize" size={12} /> {isEn() ? "Minimize group (taskbar)" : "Свернуть группу (в панель задач)"}</span>
                  </button>
                  <button type="button" class="wg-drop-row" onclick={() => void toggleMemberGroupVisibility(activeTargetGroup!, "close")}>
                    <span class="wg-row-l"><Icon name="close" size={12} /> {isEn() ? "Close group (keep positions)" : "Закрыть группу (сохранить позиции)"}</span>
                  </button>
                  <button type="button" class="wg-drop-row" onclick={() => { wgDropOpen = false; void triggerPickExternalWindow(); }}>
                    <span class="wg-row-l"><Icon name="crosshair" size={12} /> {isEn() ? "Attach window by click" : "Прикрепить окно кликом"}</span>
                  </button>
                  <button type="button" class="wg-drop-row" onclick={() => void toggleMemberGroupPin(activeTargetGroup!)}>
                    <span class="wg-row-l"><Icon name="pin" size={12} /> {groupPinned ? (isEn() ? "Unpin entire group" : "Открепить всю группу") : (isEn() ? "Pin entire group" : "Закрепить всю группу")}</span>
                  </button>
                  <button type="button" class="wg-drop-row" onclick={() => { const gid = activeTargetGroup!.id; wgDropOpen = false; void api.openWindowGroupEditor(gid); }}>
                    <span class="wg-row-l"><Icon name="sliders" size={12} /> {isEn() ? "Members & hotkey…" : "Состав и хоткей…"}</span>
                  </button>
                  <div class="wg-sep"></div>
                {/if}
                <div class="wg-drop-hd">{isEn() ? "This window membership" : "Участие этого окна"}</div>
                {#if store.windowGroups.length === 0}
                  <div class="wg-empty">{isEn() ? "No groups yet" : "Пока нет групп"}</div>
                {:else}
                  {#each store.windowGroups as grp (grp.id)}
                    {@const included = isThisWindowInGroup(grp)}
                    <button type="button" class="wg-drop-row" class:included onclick={() => void toggleInGroup(grp)}>
                      <span class="truncate">{grp.name} ({grp.windows.length})</span>
                      {#if included}<Icon name="check" size={12} color="var(--accent-text)" />{/if}
                    </button>
                  {/each}
                {/if}
                <div class="wg-sep"></div>
                <button type="button" class="wg-drop-row" onclick={() => { wgDropOpen = false; newGroupName = windowTitle; wgCreateOpen = true; }}>
                  <span class="wg-row-l"><Icon name="plus" size={12} /> {isEn() ? "New group with this window" : "Новая группа с этим окном"}</span>
                </button>
                <button type="button" class="wg-drop-row" onclick={() => void toggleMiniDockVisibility()}>
                  <span class="wg-row-l"><Icon name="external-link" size={12} /> {store.appPrefs.show_window_dock ? (isEn() ? "Hide floating Mini-Dock" : "Скрыть плавающий Mini-Dock") : (isEn() ? "Show floating Mini-Dock" : "Показать плавающий Mini-Dock")}</span>
                </button>
                <button type="button" class="wg-drop-row" onclick={() => { wgDropOpen = false; toolbarCustomizeOpen = true; }}>
                  <span class="wg-row-l"><Icon name="settings" size={12} /> {isEn() ? "Customize toolbar…" : "Настроить кнопки панели…"}</span>
                </button>
                {#if activeTargetGroup}
                  <button type="button" class="wg-drop-row muted" onclick={() => void rememberGroupPositions(activeTargetGroup!)}>
                    <span class="wg-row-l"><Icon name="refresh" size={12} /> {isEn() ? "Save positions now (auto-saved)" : "Сохранить позиции (авто)"}</span>
                  </button>
                {/if}
              </div>
            {/if}
          </div>
        {:else if actId === "detach_group" && memberGroupsList.length > 0}
          <button
            type="button"
            class="icon-hdr-btn detach-btn"
            onclick={() => void detachFromActiveGroups()}
            onmouseenter={(e) => showHeaderTip(
              e,
              isEn() ? "Remove from group" : "Убрать из группы",
              isEn() ? `Detach from: ${memberGroupsList.map((g) => g.name).join(", ")}` : `Исключить окно из: ${memberGroupsList.map((g) => g.name).join(", ")}`,
            )}
            onmouseleave={hideHeaderTip}
            aria-label={isEn() ? "Remove window from group" : "Убрать окно из группы"}
          >
            <Icon name="logout" size={13} />
          </button>
        {:else if actId === "minimize_group" && activeTargetGroup}
          <button
            type="button"
            class="icon-hdr-btn"
            onclick={() => void toggleMemberGroupVisibility(activeTargetGroup!, "hide")}
            onmouseenter={(e) => showHeaderTip(
              e,
              isEn() ? "Minimize group" : "Свернуть группу",
              isEn() ? "Keep in taskbar for instant restore" : "Оставить в панели задач для быстрого возврата",
              activeTargetGroup?.hotkey || undefined,
            )}
            onmouseleave={hideHeaderTip}
            aria-label={isEn() ? "Minimize group" : "Свернуть группу"}
          >
            <Icon name="layers" size={13} />
          </button>
        {:else if actId === "close_group" && activeTargetGroup}
          <button
            type="button"
            class="icon-hdr-btn"
            onclick={() => void toggleMemberGroupVisibility(activeTargetGroup!, "close")}
            onmouseenter={(e) => showHeaderTip(
              e,
              isEn() ? "Close group completely" : "Закрыть группу полностью",
              isEn() ? "Close TickLite windows; keep members & positions saved" : "Закрыть окна TickLite; состав и координаты сохранятся",
            )}
            onmouseleave={hideHeaderTip}
            aria-label={isEn() ? "Close group completely" : "Закрыть группу полностью"}
          >
            <Icon name="x-circle" size={13} />
          </button>
        {:else if actId === "pick_window"}
          <button
            type="button"
            class="icon-hdr-btn"
            class:picking={picking}
            disabled={picking}
            onclick={() => void triggerPickExternalWindow()}
            onmouseenter={(e) => showHeaderTip(
              e,
              isEn() ? "Attach window by click" : "Прикрепить окно кликом",
              isEn() ? "Click any window on screen (Esc to cancel)" : "Кликните по любому окну (Esc — отмена)",
            )}
            onmouseleave={hideHeaderTip}
            aria-label={isEn() ? "Attach window to group by click" : "Прикрепить окно кликом в группу"}
          >
            <Icon name="crosshair" size={13} />
          </button>
        {:else if actId === "group_editor"}
          <button
            type="button"
            class="icon-hdr-btn"
            onclick={() => void api.openWindowGroupEditor(activeTargetGroup?.id ?? null)}
            onmouseenter={(e) => showHeaderTip(
              e,
              isEn() ? "Members & hotkey" : "Состав и хоткей",
              isEn() ? "Open Window Group settings" : "Открыть настройку группы окон",
            )}
            onmouseleave={hideHeaderTip}
            aria-label={isEn() ? "Configure group members" : "Настройка состава группы"}
          >
            <Icon name="sliders" size={13} />
          </button>
        {:else if actId === "toggle_dock"}
          <button
            type="button"
            class="icon-hdr-btn"
            class:active={store.appPrefs.show_window_dock}
            onclick={() => void toggleMiniDockVisibility()}
            onmouseenter={(e) => showHeaderTip(
              e,
              store.appPrefs.show_window_dock ? (isEn() ? "Hide Mini-Dock" : "Скрыть Mini-Dock") : (isEn() ? "Show Mini-Dock" : "Показать Mini-Dock"),
              isEn() ? "Toggle floating workspace bar" : "Показать/скрыть плавающую панель групп",
            )}
            onmouseleave={hideHeaderTip}
            aria-label={isEn() ? "Toggle Mini-Dock" : "Переключить Mini-Dock"}
          >
            <Icon name="external-link" size={13} />
          </button>
        {:else if actId === "pin"}
          <button
            type="button"
            class="icon-hdr-btn"
            class:active={alwaysOnTop}
            onclick={togglePinTop}
            onmouseenter={(e) => showHeaderTip(
              e,
              memberGroup
                ? (alwaysOnTop ? (isEn() ? "Unpin group" : "Открепить группу") : (isEn() ? "Pin entire group" : "Закрепить всю группу"))
                : (alwaysOnTop ? (isEn() ? "Unpin window" : "Открепить окно") : (isEn() ? "Keep on top" : "Закрепить поверх")),
              isEn() ? "Keep above other windows (auto-saves group positions)" : "Удерживать поверх других окон",
              "F12",
            )}
            onmouseleave={hideHeaderTip}
            aria-label={isEn() ? "Pin on top (F12)" : "Закрепить поверх (F12)"}
          >
            <Icon name="pin" size={13} />
          </button>
        {/if}
      {/each}

      {#if toolbarCustomizeOpen}
        <div
          class="wg-drop wg-customize hairline-panel"
          use:popoverScope={{ id: "popout-toolbar-customize", open: toolbarCustomizeOpen, close: () => (toolbarCustomizeOpen = false) }}
          onclick={(e) => e.stopPropagation()}
        >
          <div class="wg-drop-hd">{isEn() ? "Popout toolbar buttons" : "Кнопки панели окна"}</div>
          {#each [...activeToolbarActions, ...POPOUT_ACTION_META.map((a) => a.id).filter((id) => !activeToolbarActions.includes(id))] as aid (aid)}
            {@const meta = POPOUT_ACTION_META.find((a) => a.id === aid)}
            {#if meta}
              {@const checked = activeToolbarActions.includes(aid)}
              {@const idx = activeToolbarActions.indexOf(aid)}
              <div class="wg-cust-row">
                <label class="wg-cust-lbl">
                  <input type="checkbox" {checked} onchange={() => togglePopoutToolbarAction(aid)} />
                  <span>{isEn() ? meta.labelEn : meta.labelRu}</span>
                </label>
                {#if checked}
                  <div class="wg-cust-move">
                    <button type="button" disabled={idx <= 0} onclick={() => movePopoutToolbarAction(aid, -1)}>↑</button>
                    <button type="button" disabled={idx >= activeToolbarActions.length - 1} onclick={() => movePopoutToolbarAction(aid, 1)}>↓</button>
                  </div>
                {/if}
              </div>
            {/if}
          {/each}
          <div class="wg-sep"></div>
          <div class="wg-cr-acts">
            <button type="button" class="mini-btn" onclick={resetPopoutToolbarActions}>{isEn() ? "Reset" : "Сброс"}</button>
            <button type="button" class="mini-btn ok" onclick={() => (toolbarCustomizeOpen = false)}>{isEn() ? "Done" : "Готово"}</button>
          </div>
        </div>
      {/if}
      {/if}
    </div>
  </header>
  {/if}
  <WindowControls />

  {#if picking}
    <div class="picker-banner" role="status">
      <span class="picker-dot"></span>
      <span>
        {pickLoopActive
          ? (isEn() ? `Click windows to attach (${attachedInLoop} added · Esc to finish)` : `Кликайте по окнам для прикрепления (${attachedInLoop} доб. · Esc — готово)`)
          : (isEn() ? "Window picker mode: click any window on screen (Esc to cancel)" : "Режим выбора окна: кликните по любому окну на экране (Esc — отмена)")}
      </span>
      {#if pickLoopActive}
        <button type="button" class="mini-btn ok" onclick={stopPickLoop}>{isEn() ? "Done" : "Готово"}</button>
      {/if}
    </div>
  {:else if pickerFeedback}
    <div class="picker-banner" class:ok={pickerFeedback.kind === "ok"} role="status">
      <span>{pickerFeedback.kind === "ok" ? "✓" : "×"} {pickerFeedback.text}</span>
    </div>
  {/if}

  {#if syncError}
    <div class="popout-error">{isEn() ? `Window error: ${syncError}` : `Ошибка окна: ${syncError}`}</div>
  {/if}

  <div class="popout-body">
    {#if popKind === "item"}
      <DetailPane
        standalone={true}
        onNavigateItem={(uid) => {
          const nextHash = `#popout/item/${encodeURIComponent(uid)}`;
          popKind = "item";
          popId = uid;
          lastSyncedRoute = nextHash;
          if (window.location.hash !== nextHash) {
            window.location.hash = nextHash;
          }
          if (isTauriRuntime() && currentWinLabel && currentWinLabel !== "popout") {
            void api.updatePopoutTarget(currentWinLabel, "item", uid).catch(() => {});
          }
          void store.selectItem(uid);
        }}
      />
    {:else if popKind === "calendar"}
      <CalendarView standalone={true} />
    {:else if popKind === "pomodoro"}
      <PomodoroView />
      <FocusSettingsModal />
    {:else if popKind === "habits"}
      <HabitsView />
    {:else if popKind === "window-group-editor"}
      <WindowGroupEditor
        groupId={popWgId}
        mode="popout"
        onclose={() => {
          if (isTauriRuntime()) {
            void getCurrentWindow().close();
          }
        }}
      />
    {:else}
      <TaskList />
      <DetailPane hideWcTop={true} />
    {/if}
  </div>
  {#if headerTip}
    <div class="pop-hdr-tip hairline-panel" style="left: {headerTip.x}px; top: {headerTip.y}px;" role="tooltip">
      <div class="pht-top">
        <strong>{headerTip.title}</strong>
        {#if headerTip.hotkey}<span class="kbd-pill">{headerTip.hotkey}</span>{/if}
      </div>
      {#if headerTip.desc}<div class="pht-desc">{headerTip.desc}</div>{/if}
    </div>
  {/if}
  {#if store.pdfExportTarget}
    <PdfExportModal item={store.pdfExportTarget} onClose={() => (store.pdfExportTarget = null)} />
  {/if}
  {#if store.noteImportModal?.open}
    <NoteImportModal
      listUid={store.noteImportModal.listUid ?? null}
      folderUid={store.noteImportModal.folderUid ?? null}
      onClose={() => (store.noteImportModal = null)}
    />
  {/if}
</div>

<style>
  .popout-shell {
    display: flex;
    flex-direction: column;
    width: 100%;
    height: 100%;
    background: var(--bg-canvas);
  }
  .popout-bar {
    height: 36px;
    padding: 0 10px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    background: var(--bg-void);
    border-bottom: 1px solid var(--border-subtle);
  }
  .popout-bar.with-wc {
    padding-right: 120px;
  }
  .pop-badge {
    font-size: 11.5px;
    color: var(--ink-muted);
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex: 1;
    min-width: 0;
  }
  .pop-right {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }
  .wg-pop-wrap {
    position: relative;
  }
  .icon-hdr-btn {
    min-width: 26px;
    height: 26px;
    padding: 0 5px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    color: var(--ink-secondary);
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
  }
  .icon-hdr-btn.has-cnt {
    padding: 0 7px;
  }
  .icon-hdr-btn:hover,
  .icon-hdr-btn.active {
    color: var(--accent-text);
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .icon-hdr-btn.picking {
    color: var(--accent-text);
    border-color: var(--accent);
    background: var(--accent-soft);
    animation: popPickPulse 1.05s ease-in-out infinite;
  }
  .wg-hdr-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
  }
  .wg-hdr-cnt {
    font-size: 10.5px;
    font-weight: 700;
    color: var(--ink-primary);
  }
  .tip-btn {
    position: relative;
  }
  .tip-btn::after {
    content: attr(data-tip);
    position: absolute;
    top: calc(100% + 7px);
    right: 0;
    padding: 4px 8px;
    border-radius: 6px;
    background: var(--bg-overlay);
    border: 1px solid var(--border-default);
    color: var(--ink-primary);
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
    box-shadow: 0 8px 22px rgba(0, 0, 0, 0.55);
    pointer-events: none;
    opacity: 0;
    transform: translateY(-2px);
    transition: opacity 0.12s ease, transform 0.12s ease;
    z-index: 140;
  }
  .tip-btn:hover::after,
  .tip-btn:focus-visible::after {
    opacity: 1;
    transform: translateY(0);
  }
  .tip-btn.active::after,
  .tip-btn[aria-expanded="true"]::after {
    opacity: 0 !important;
    pointer-events: none;
  }
  .wg-row-l {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .wg-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 3px 2px;
  }
  .picker-banner {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 28px;
    padding: 0 12px;
    background: var(--accent-soft);
    border-bottom: 1px solid var(--accent-border);
    color: var(--ink-primary);
    font-size: 11.5px;
    font-weight: 500;
    flex-shrink: 0;
  }
  .picker-banner.ok {
    background: rgba(56, 184, 124, 0.14);
    border-bottom-color: rgba(56, 184, 124, 0.42);
    color: var(--ok);
  }
  .picker-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent);
    animation: popPickPulse 0.9s ease-in-out infinite;
  }
  @keyframes popPickPulse {
    0%, 100% { opacity: 1; }
    50% { opacity: 0.55; }
  }
  .wg-drop {
    position: absolute;
    top: 32px;
    right: 0;
    width: 256px;
    max-height: 380px;
    overflow-y: auto;
    background: var(--bg-overlay);
    border-radius: 10px;
    padding: 6px;
    z-index: 80;
    display: flex;
    flex-direction: column;
    gap: 2px;
    box-shadow: 0 12px 30px rgba(0, 0, 0, 0.65);
  }
  .wg-drop-hd {
    font-size: 10.5px;
    font-weight: 600;
    color: var(--ink-muted);
    text-transform: uppercase;
    padding: 4px 6px 2px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .wg-empty {
    font-size: 11.5px;
    color: var(--ink-muted);
    padding: 6px 4px;
  }
  .wg-drop-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 5px 7px;
    border-radius: 6px;
    font-size: 12px;
    color: var(--ink-secondary);
    text-align: left;
    white-space: nowrap;
    flex-shrink: 0;
  }
  .wg-drop-row .truncate {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .wg-drop-row:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .wg-drop-row.included {
    background: var(--accent-soft);
    color: var(--ink-primary);
  }
  .wg-create input {
    width: 100%;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 6px;
    padding: 5px 8px;
    font-size: 12px;
    color: var(--ink-primary);
  }
  .wg-cr-acts {
    display: flex;
    justify-content: flex-end;
    gap: 5px;
  }
  .mini-btn {
    padding: 3px 8px;
    border-radius: 5px;
    font-size: 11.5px;
    background: var(--bg-interactive);
    color: var(--ink-secondary);
  }
  .mini-btn.ok {
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--ink-primary);
    font-weight: 600;
  }
  .pin-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 8px;
    border-radius: 6px;
    font-size: 11.5px;
    color: var(--ink-secondary);
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    white-space: nowrap;
  }
  .pin-btn.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .popout-error {
    padding: 8px 12px;
    background: color-mix(in srgb, var(--danger) 14%, transparent);
    border-bottom: 1px solid color-mix(in srgb, var(--danger) 35%, transparent);
    color: var(--danger);
    font-size: 12px;
  }
  .popout-body {
    flex: 1;
    min-height: 0;
    min-width: 0;
    overflow: hidden;
    display: flex;
  }
  .pop-hdr-tip {
    position: fixed;
    z-index: 160;
    width: 208px;
    max-width: calc(100vw - 16px);
    padding: 7px 9px;
    border-radius: 8px;
    background: var(--bg-overlay);
    border: 1px solid var(--border-strong);
    pointer-events: none;
  }
  .pht-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    font-size: 11.5px;
    color: var(--ink-primary);
  }
  .pht-desc {
    margin-top: 2px;
    font-size: 10.5px;
    color: var(--ink-secondary);
    line-height: 1.3;
  }
  .wg-drop-row.muted {
    color: var(--ink-muted);
    font-size: 11px;
  }
  .wg-customize {
    position: fixed;
    top: 38px;
    right: 12px;
    z-index: 170;
    width: 248px;
  }
  .wg-cust-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 3px 6px;
    font-size: 11.5px;
    color: var(--ink-secondary);
  }
  .wg-cust-lbl {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    min-width: 0;
  }
  .wg-cust-move {
    display: inline-flex;
    gap: 2px;
  }
  .wg-cust-move button {
    width: 18px;
    height: 18px;
    border-radius: 4px;
    background: var(--bg-interactive);
    color: var(--ink-secondary);
    font-size: 10px;
  }
  .wg-cust-move button:disabled {
    opacity: 0.3;
  }
  .detach-btn:hover {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 40%, transparent);
    background: color-mix(in srgb, var(--danger) 12%, transparent);
  }
  @media (max-width: 390px) {
    .pin-lbl {
      display: none;
    }
  }
</style>
