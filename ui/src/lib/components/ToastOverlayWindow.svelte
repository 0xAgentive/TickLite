<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { api, isTauriRuntime, type ToastOverlayPayload } from "../api";
  import { initDiagHandlers } from "../diag";
  import { isEn } from "../i18n.svelte";
  import { formatDateTimeByPrefs } from "../dateFormat";
  import { playNotificationRingtone } from "../sound";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  let toasts = $state<ToastOverlayPayload[]>([]);
  let shellEl: HTMLDivElement | undefined = $state();
  let hovered = $state(false);
  let busy = $state(false);
  let editingActions = $state(false);
  let unlistenPush: UnlistenFn | null = null;
  let unlistenItems: UnlistenFn | null = null;
  let timerId: ReturnType<typeof setTimeout> | null = null;

  const ALL_QUICK_ACTIONS = [
    "complete",
    "snooze_15m",
    "snooze_1h",
    "snooze_3h",
    "snooze_tomorrow",
    "start_focus",
    "wont_do",
  ] as const;

  let current = $derived(toasts[0] ?? null);

  function scheduleAutoHide() {
    if (timerId) {
      clearTimeout(timerId);
      timerId = null;
    }
    if (!current || hovered || editingActions) return;
    // BL-209: Default 0 = manual dismiss via × or action button
    const secs = Math.max(0, Math.round(Number(store.appPrefs.notifications.toast_auto_hide_secs ?? 0)));
    if (secs <= 0) return;
    timerId = setTimeout(() => {
      void dismissCurrent();
    }, secs * 1000);
  }

  async function toggleActionsEditor(e: MouseEvent) {
    e.stopPropagation();
    editingActions = !editingActions;
    if (editingActions) {
      if (timerId) {
        clearTimeout(timerId);
        timerId = null;
      }
      await api.resizeToastOverlay(360);
    } else {
      await api.resizeToastOverlay(current?.desc_preview || (current?.checklist?.length ?? 0) > 0 || (current?.subtasks?.length ?? 0) > 0 ? 292 : 196);
      scheduleAutoHide();
    }
  }

  async function toggleQuickActionPref(actId: string) {
    const curList = [...(store.appPrefs.notifications.quick_actions ?? ["complete", "snooze_15m", "snooze_1h"])];
    const idx = curList.indexOf(actId as any);
    let next: string[];
    if (idx >= 0) {
      if (curList.length <= 1) return;
      next = curList.filter((x) => x !== actId);
    } else {
      next = [...curList.slice(0, 2), actId];
    }
    await store.saveAppPrefs({
      notifications: { ...store.appPrefs.notifications, quick_actions: next as any },
    });
  }

  async function moveQuickActionPref(actId: string, dir: -1 | 1) {
    const curList = [...(store.appPrefs.notifications.quick_actions ?? ["complete", "snooze_15m", "snooze_1h"])];
    const idx = curList.indexOf(actId as any);
    const swapIdx = idx + dir;
    if (idx < 0 || swapIdx < 0 || swapIdx >= curList.length) return;
    const tmp = curList[idx];
    curList[idx] = curList[swapIdx];
    curList[swapIdx] = tmp;
    await store.saveAppPrefs({
      notifications: { ...store.appPrefs.notifications, quick_actions: curList as any },
    });
  }

  function playToastSound(payload: ToastOverlayPayload) {
    if ((payload as ToastOverlayPayload & { play_sound?: boolean }).play_sound === false) return;
    const kind = payload.sound_kind;
    if (!kind || kind === "mute") return;
    const vol = typeof payload.sound_volume === "number" ? payload.sound_volume : store.appPrefs.notifications.volume;
    playNotificationRingtone(kind, vol, `toast:${payload.id}`);
  }

  const TOAST_TTL_MS = 90_000;

  function isFreshToast(payload: ToastOverlayPayload): boolean {
    if (!payload?.created_at) return true;
    const ms = Date.parse(payload.created_at);
    if (Number.isNaN(ms)) return true;
    return Date.now() - ms <= TOAST_TTL_MS;
  }

  function collapsePomoToasts(list: ToastOverlayPayload[]): ToastOverlayPayload[] {
    let lastPomoIdx = -1;
    for (let i = list.length - 1; i >= 0; i--) {
      if (list[i].kind.startsWith("pomo")) {
        lastPomoIdx = i;
        break;
      }
    }
    if (lastPomoIdx === -1) return list;
    return list.filter((t, i) => !t.kind.startsWith("pomo") || i === lastPomoIdx);
  }

  function pushToast(payload: ToastOverlayPayload) {
    if (!payload || !isFreshToast(payload)) return;
    if (toasts.some((t) => t.id === payload.id)) return;
    const base = payload.kind.startsWith("pomo")
      ? toasts.filter((t) => !t.kind.startsWith("pomo"))
      : toasts.filter(isFreshToast);
    toasts = [...base, payload].slice(-4);
    playToastSound(payload);
    scheduleAutoHide();
  }

  async function dismissCurrent() {
    editingActions = false;
    if (toasts.length <= 1) {
      toasts = [];
      if (timerId) {
        clearTimeout(timerId);
        timerId = null;
      }
      await api.hideToastOverlay();
      return;
    }
    toasts = toasts.slice(1);
    scheduleAutoHide();
  }

  async function handleComplete() {
    const uid = current?.item_uid;
    if (!uid || busy) return;
    busy = true;
    try {
      await api.toggleComplete(uid);
      await dismissCurrent();
    } finally {
      busy = false;
    }
  }

  async function handleSnooze(minutes: number) {
    const t = current;
    if (!t || busy) return;
    busy = true;
    try {
      if (t.reminder_id != null) {
        await api.snoozeReminder(t.reminder_id, minutes);
      } else if (t.item_uid) {
        const nextIso = new Date(Date.now() + minutes * 60_000).toISOString();
        await api.setItemDue(t.item_uid, nextIso, false);
      }
      await dismissCurrent();
    } finally {
      busy = false;
    }
  }

  async function handleOpen(spacious = false) {
    const t = current;
    if (!t || busy) return;
    busy = true;
    try {
      // Pomodoro alerts ALWAYS prioritize opening the Pomodoro window even if linked to a task
      if (t.kind === "pomo" || t.kind === "pomo_focus_done" || t.kind === "pomo_break_done" || t.kind.startsWith("pomo")) {
        await api.openPopoutWindow("pomodoro", "pomodoro", isEn() ? "Pomodoro" : "Помодоро", false, false);
      } else if (t.item_uid) {
        await api.openPopoutWindow("item", t.item_uid, t.title || (isEn() ? "Task" : "Задача"), false, spacious);
      } else {
        await api.showMainWindow?.();
      }
      await dismissCurrent();
    } finally {
      busy = false;
    }
  }

  async function handlePomoAction(action: "skip_break" | "start_focus" | "toggle_pause") {
    if (busy) return;
    busy = true;
    try {
      await api.focusAction(action, current?.item_uid ?? undefined);
      await dismissCurrent();
    } finally {
      busy = false;
    }
  }

  function fmtDueShort(iso?: string | null): string {
    if (!iso) return "";
    return formatDateTimeByPrefs(iso, false, store.appPrefs.date_time);
  }

  function priorityLabel(p?: string | null): string {
    if (p === "high") return isEn() ? "High" : "Высокий";
    if (p === "medium") return isEn() ? "Med" : "Средний";
    if (p === "low") return isEn() ? "Low" : "Низкий";
    return "";
  }

  function fmtSnoozeLabel(minutes: number): string {
    if (minutes % 10080 === 0) return isEn() ? `+${minutes / 10080}w` : `+${minutes / 10080}нед`;
    if (minutes >= 1440 && minutes % 1440 === 0) return isEn() ? `+${minutes / 1440}d` : `+${minutes / 1440}д`;
    if (minutes >= 60 && minutes % 60 === 0) return isEn() ? `+${minutes / 60}h` : `+${minutes / 60}ч`;
    return isEn() ? `+${minutes}m` : `+${minutes}м`;
  }

  let effectiveSnoozes = $derived.by(() => {
    const raw = store.appPrefs.notifications.snooze_presets;
    return Array.isArray(raw) && raw.length > 0 ? raw.slice(0, 6) : [5, 15, 60, 180];
  });

  $effect(() => {
    const _cur = current;
    const _edit = editingActions;
    const _snz = effectiveSnoozes.length;
    const _acts = primaryTaskActions.length;
    const _prefs = store.appPrefs.notifications;
    void _snz;
    void _acts;
    void _prefs;
    if (!_cur || _edit || !isTauriRuntime()) return;
    const raf = requestAnimationFrame(() => {
      const h = shellEl?.scrollHeight ?? 0;
      if (h > 0) {
        void api.resizeToastOverlay(Math.max(180, Math.min(520, h + 4)));
      }
    });
    return () => cancelAnimationFrame(raf);
  });

  // BL-198: Non-snooze primary actions for Row 1 (always includes Done + prominent Start Pomodoro)
  let primaryTaskActions = $derived.by(() => {
    const raw = Array.isArray(store.appPrefs.notifications.quick_actions)
      ? store.appPrefs.notifications.quick_actions
      : ["complete", "start_focus"];
    const nonSnooze = raw.filter((id) => !id.startsWith("snooze_"));
    const out: string[] = [];
    if (!nonSnooze.includes("complete")) out.push("complete");
    for (const id of nonSnooze) {
      if (!out.includes(id)) out.push(id);
    }
    if (!out.includes("start_focus")) out.push("start_focus");
    return out;
  });

  async function handleActionById(actionId: string) {
    if (actionId === "complete") {
      await handleComplete();
    } else if (actionId === "snooze_15m") {
      await handleSnooze(15);
    } else if (actionId === "snooze_1h") {
      await handleSnooze(60);
    } else if (actionId === "snooze_3h") {
      await handleSnooze(180);
    } else if (actionId === "snooze_tomorrow") {
      await handleSnooze(24 * 60);
    } else if (actionId === "start_focus") {
      await handlePomoAction("start_focus");
    } else if (actionId === "wont_do" && current?.item_uid) {
      busy = true;
      try {
        await api.setItemStatus(current.item_uid, "cancelled");
        await dismissCurrent();
      } finally {
        busy = false;
      }
    }
  }

  function quickActionLabel(actionId: string): string {
    const en = isEn();
    switch (actionId) {
      case "complete": return en ? "Done" : "Готово";
      case "snooze_15m": return en ? "+15m" : "+15м";
      case "snooze_1h": return en ? "+1h" : "+1ч";
      case "snooze_3h": return en ? "+3h" : "+3ч";
      case "snooze_tomorrow": return en ? "Tomorrow" : "Завтра";
      case "start_focus": return en ? "Start Pomodoro" : "Запустить Помодоро";
      case "wont_do": return en ? "Won't do" : "Не буду";
      default: return actionId;
    }
  }

  function kindMeta(kind: string): { label: string; icon: string } {
    if (kind === "pomo" || kind === "pomo_focus_done" || kind === "pomo_break_done" || kind.startsWith("pomo")) {
      return { label: "Pomodoro", icon: "pomodoro" };
    }
    if (kind === "reminder") return { label: isEn() ? "Reminder" : "Напоминание", icon: "bell" };
    return { label: "TickLite", icon: "info" };
  }

  onMount(async () => {
    initDiagHandlers();
    try {
      await store.refreshAppPrefs();
    } catch {
      store.applyTheme();
    }
    try {
      const pending = await api.takePendingToasts();
      if (Array.isArray(pending) && pending.length > 0) {
        const fresh = collapsePomoToasts(pending.filter(isFreshToast)).slice(-4);
        if (fresh.length > 0) {
          toasts = fresh;
          playToastSound(fresh[fresh.length - 1]);
          scheduleAutoHide();
        } else {
          await api.hideToastOverlay();
        }
      }
    } catch {
      // ignore initial pull failures
    }
    if (isTauriRuntime()) {
      unlistenPush = await listen<ToastOverlayPayload>("toast_overlay:push", (e) => {
        if (e.payload) pushToast(e.payload);
      });
      unlistenItems = await listen<string>("items:changed", (e) => {
        if (e.payload === "prefs") {
          void store.refreshAppPrefs();
        }
      });
    }
  });

  onDestroy(() => {
    if (timerId) clearTimeout(timerId);
    unlistenPush?.();
    unlistenItems?.();
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  bind:this={shellEl}
  class="toast-shell"
  class:clickable={Boolean(current)}
  ondblclick={(e) => {
    const target = e.target as HTMLElement | null;
    if (target?.closest("button, a, input, select")) return;
    if (!current) return;
    void handleOpen(true);
  }}
  onmouseenter={() => {
    hovered = true;
    if (timerId) {
      clearTimeout(timerId);
      timerId = null;
    }
  }}
  onmouseleave={() => {
    hovered = false;
    scheduleAutoHide();
  }}
>
  {#if current}
    {@const meta = kindMeta(current.kind)}
    <div class="toast-head">
      <div class="toast-badge">
        <span class="badge-dot"></span>
        <Icon name={meta.icon} size={13} color="var(--accent-text)" />
        <span>{meta.label}</span>
        {#if toasts.length > 1}
          <span class="queue-pill">1/{toasts.length}</span>
        {/if}
      </div>
      <div style="display:inline-flex;align-items:center;gap:4px;">
        <button
          class="toast-close"
          class:active-gear={editingActions}
          onclick={(e) => void toggleActionsEditor(e)}
          title={isEn() ? "Customize quick actions" : "Настроить быстрые кнопки"}
          aria-label={isEn() ? "Customize quick actions" : "Настроить быстрые кнопки"}
        >
          <Icon name="settings" size={12} />
        </button>
        <button
          class="toast-close"
          onclick={(e) => {
            e.stopPropagation();
            void dismissCurrent();
          }}
          title={isEn() ? "Dismiss notification" : "Закрыть уведомление"}
        >
          <Icon name="close" size={13} />
        </button>
      </div>
    </div>

    <div class="toast-body" title={current.kind.startsWith("pomo") ? (isEn() ? "Double-click to open Pomodoro" : "Двойной клик, чтобы открыть Помодоро") : (isEn() ? "Double-click to open in large window" : "Двойной клик, чтобы открыть крупнее")}>
      <div class="toast-title" title={current.title}>{current.title}</div>
      {#if current.body && current.body !== current.title}
        <div class="toast-text" title={current.body}>{current.body}</div>
      {/if}
      {#if current.list_name || (current.priority && current.priority !== "none") || current.due_at}
        <div class="toast-meta">
          {#if current.list_name}
            <span class="tm-pill">{current.list_name}</span>
          {/if}
          {#if current.priority && current.priority !== "none"}
            <span class="tm-pill prio-{current.priority}">{priorityLabel(current.priority)}</span>
          {/if}
          {#if current.due_at}
            <span class="tm-pill tabular">{fmtDueShort(current.due_at)}</span>
          {/if}
        </div>
      {/if}
      {#if store.appPrefs.notifications.show_description !== false && current.desc_preview}
        <div class="toast-desc">{current.desc_preview}</div>
      {/if}
      {#if store.appPrefs.notifications.show_checklist !== false && current.checklist && current.checklist.length > 0}
        <div class="toast-lines">
          {#each current.checklist.slice(0, 3) as chk (chk.id)}
            <div class="toast-line" class:done={chk.completed}>
              <span>{chk.completed ? "☑" : "☐"}</span>
              <span class="tl-txt">{chk.title}</span>
            </div>
          {/each}
        </div>
      {/if}
      {#if store.appPrefs.notifications.show_subtasks !== false && current.subtasks && current.subtasks.length > 0}
        {@const openSubs = current.subtasks.filter((s) => s.status === "open").slice(0, 2)}
        {#if openSubs.length > 0}
          <div class="toast-lines">
            {#each openSubs as sub (sub.uid)}
              <div class="toast-line">
                <span>↳</span>
                <span class="tl-txt">{sub.title}</span>
              </div>
            {/each}
          </div>
        {/if}
      {/if}
    </div>

    <div class="toast-actions">
      {#if current.kind === "pomo_focus_done"}
        <button class="t-btn primary" disabled={busy} onclick={() => void handlePomoAction("skip_break")}>
          <Icon name="skip-forward" size={12} />
          <span>{isEn() ? "Skip break" : "Пропустить перерыв"}</span>
        </button>
        <button class="t-btn" disabled={busy} onclick={() => void handleOpen()}>{isEn() ? "Focus" : "Фокус"}</button>
        <button class="t-btn" disabled={busy} onclick={() => void dismissCurrent()}>{isEn() ? "OK" : "Ок"}</button>
      {:else if current.kind === "pomo_break_done"}
        <button class="t-btn primary" disabled={busy} onclick={() => void handlePomoAction("start_focus")}>
          <Icon name="play" size={12} />
          <span>{isEn() ? "Start focus" : "Начать фокус"}</span>
        </button>
        <button class="t-btn" disabled={busy} onclick={() => void handleOpen()}>{isEn() ? "Focus" : "Фокус"}</button>
        <button class="t-btn" disabled={busy} onclick={() => void dismissCurrent()}>{isEn() ? "OK" : "Ок"}</button>
      {:else if current.item_uid}
        <div class="toast-actions-stack">
          <div class="toast-actions-row">
            {#each primaryTaskActions as actId (actId)}
              <button
                class="t-btn"
                class:primary={actId === "complete"}
                class:pomo={actId === "start_focus"}
                disabled={busy}
                onclick={() => void handleActionById(actId)}
              >
                {#if actId === "complete"}<Icon name="check" size={12} />{:else if actId === "start_focus"}<Icon name="pomodoro" size={12} />{/if}
                <span>{quickActionLabel(actId)}</span>
              </button>
            {/each}
            <button class="t-btn" disabled={busy} onclick={() => void handleOpen()} title={isEn() ? "Open in separate window" : "Открыть в отдельном окне"}>
              <Icon name="external-link" size={12} />
            </button>
          </div>
          {#if current.reminder_id != null}
            <div class="toast-snooze-row">
              {#each effectiveSnoozes as mins (mins)}
                <button class="t-snz" disabled={busy} onclick={() => void handleSnooze(mins)}>{fmtSnoozeLabel(mins)}</button>
              {/each}
            </div>
          {/if}
        </div>
      {:else if current.kind === "pomo"}
        <button class="t-btn primary" disabled={busy} onclick={() => void handleOpen()}>
          <Icon name="pomodoro" size={12} />
          <span>{isEn() ? "Open focus" : "Открыть фокус"}</span>
        </button>
        <button class="t-btn" disabled={busy} onclick={() => void dismissCurrent()}>{isEn() ? "OK" : "Ок"}</button>
      {:else}
        <button class="t-btn primary" disabled={busy} onclick={() => void dismissCurrent()}>{isEn() ? "Got it" : "Понятно"}</button>
      {/if}
    </div>
    {#if editingActions}
      {@const activeActs = store.appPrefs.notifications.quick_actions ?? ["complete", "snooze_15m", "snooze_1h"]}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="qa-editor" onclick={(e) => e.stopPropagation()}>
        <div class="qa-ed-title">{isEn() ? "Quick actions (up to 3)" : "Быстрые кнопки (до 3)"}</div>
        <div class="qa-ed-list">
          {#each ALL_QUICK_ACTIONS as actId (actId)}
            {@const pos = activeActs.indexOf(actId)}
            <div class="qa-ed-row">
              <label class="qa-ed-chk">
                <input
                  type="checkbox"
                  checked={pos >= 0}
                  onchange={() => void toggleQuickActionPref(actId)}
                />
                <span>{quickActionLabel(actId)}</span>
              </label>
              {#if pos >= 0}
                <div class="qa-ed-move">
                  <button type="button" disabled={pos === 0} onclick={() => void moveQuickActionPref(actId, -1)}>↑</button>
                  <button type="button" disabled={pos === activeActs.length - 1} onclick={() => void moveQuickActionPref(actId, 1)}>↓</button>
                </div>
              {/if}
            </div>
          {/each}
        </div>
      </div>
    {/if}
  {:else}
    <div class="toast-empty">
      <span>{isEn() ? "No active notifications" : "Нет активных уведомлений"}</span>
      <button class="t-btn" onclick={() => void api.hideToastOverlay()}>{isEn() ? "Hide" : "Скрыть"}</button>
    </div>
  {/if}
</div>

<style>
  .toast-shell {
    width: 100%;
    height: 100%;
    background: var(--bg-canvas);
    color: var(--ink-primary);
    border: 1px solid var(--accent-border);
    border-radius: 10px;
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.55);
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 6px;
    box-sizing: border-box;
    overflow: hidden;
    transition: border-color 0.14s ease, background 0.14s ease;
  }

  .toast-shell.clickable {
    cursor: pointer;
  }

  .toast-shell.clickable:hover {
    border-color: var(--accent);
    background: var(--bg-elevated);
  }

  .toast-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .toast-badge {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    font-weight: 600;
    color: var(--accent-text);
    letter-spacing: 0.02em;
  }

  .badge-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent-text);
  }

  .queue-pill {
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 99px;
    background: var(--accent-soft);
    color: var(--ink-primary);
  }

  .toast-close {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    display: grid;
    place-items: center;
    color: var(--ink-muted, #8e8c99);
    background: transparent;
    transition: background 0.15s, color 0.15s;
    cursor: pointer;
  }

  .toast-close:hover {
    background: var(--bg-elevated, #18171c);
    color: var(--ink-primary, #ffffff);
  }

  .toast-body {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .toast-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--ink-primary, #ffffff);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .toast-text {
    font-size: 12px;
    color: var(--ink-secondary, #b5b3c0);
    line-height: 1.3;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .toast-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
    margin-top: 2px;
  }

  .tm-pill {
    font-size: 10px;
    padding: 1px 6px;
    border-radius: 99px;
    background: var(--bg-interactive, rgba(255, 255, 255, 0.06));
    color: var(--ink-secondary, #b5b3c0);
    border: 1px solid var(--border-subtle, rgba(255, 255, 255, 0.08));
    max-width: 140px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tm-pill.prio-high { color: var(--danger); border-color: color-mix(in srgb, var(--danger) 40%, transparent); }
  .tm-pill.prio-medium { color: var(--warn); border-color: color-mix(in srgb, var(--warn) 40%, transparent); }
  .tm-pill.prio-low { color: var(--accent-text); }

  .toast-desc {
    font-size: 11.5px;
    color: var(--ink-secondary, #b5b3c0);
    line-height: 1.3;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    margin-top: 2px;
  }

  .toast-lines {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin-top: 2px;
  }

  .toast-line {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 11px;
    color: var(--ink-secondary, #d4d2dd);
    min-width: 0;
  }

  .toast-line.done {
    color: var(--ink-muted, #8e8c99);
    text-decoration: line-through;
  }

  .tl-txt {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }

  .toast-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 2px;
  }
  .toast-actions-stack {
    display: flex;
    flex-direction: column;
    gap: 5px;
    width: 100%;
  }
  .toast-actions-row,
  .toast-snooze-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
  }
  .t-snz {
    height: 21px;
    padding: 0 7px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle, rgba(255, 255, 255, 0.1));
    background: transparent;
    color: var(--ink-muted, #9a98a6);
    font-size: 10.5px;
    cursor: pointer;
  }
  .t-snz:hover:not(:disabled) {
    color: var(--ink-primary);
    border-color: var(--accent-border);
  }
  .t-btn.pomo {
    border-color: var(--accent-border);
    color: var(--accent-text);
  }

  .t-btn {
    height: 24px;
    padding: 0 8px;
    border-radius: 6px;
    border: 1px solid var(--border-default, rgba(255, 255, 255, 0.12));
    background: var(--bg-elevated, #151419);
    color: var(--ink-secondary, #d4d2dd);
    font-size: 11px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    cursor: pointer;
    transition: border-color 0.15s, background 0.15s, color 0.15s;
  }

  .t-btn:hover:not(:disabled) {
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }

  .t-btn.primary {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
    color: var(--btn-primary-fg);
  }

  .t-btn.primary:hover:not(:disabled) {
    background: var(--btn-primary-hover);
  }

  .t-btn:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .toast-empty {
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12px;
    color: var(--ink-muted, #8e8c99);
  }
  .toast-close.active-gear {
    color: var(--accent-text);
    background: var(--accent-soft);
  }
  .qa-editor {
    margin-top: 6px;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle, rgba(255, 255, 255, 0.1));
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 11px;
  }
  .qa-ed-title {
    font-weight: 600;
    color: var(--ink-secondary);
  }
  .qa-ed-list {
    display: flex;
    flex-direction: column;
    gap: 3px;
    max-height: 150px;
    overflow-y: auto;
  }
  .qa-ed-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }
  .qa-ed-chk {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    color: var(--ink-primary);
  }
  .qa-ed-move {
    display: inline-flex;
    gap: 3px;
  }
  .qa-ed-move button {
    width: 20px;
    height: 20px;
    border-radius: 4px;
    border: 1px solid var(--border-default);
    background: var(--bg-elevated);
    color: var(--ink-secondary);
    cursor: pointer;
    padding: 0;
  }
  .qa-ed-move button:disabled {
    opacity: 0.35;
    cursor: default;
  }
</style>
