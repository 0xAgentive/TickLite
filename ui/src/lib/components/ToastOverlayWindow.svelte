<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { api, isTauriRuntime, type ToastOverlayPayload } from "../api";
  import { initDiagHandlers } from "../diag";
  import { isEn } from "../i18n.svelte";
  import { playNotificationRingtone } from "../sound";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  let toasts = $state<ToastOverlayPayload[]>([]);
  let hovered = $state(false);
  let busy = $state(false);
  let unlistenPush: UnlistenFn | null = null;
  let unlistenItems: UnlistenFn | null = null;
  let timerId: ReturnType<typeof setTimeout> | null = null;

  let current = $derived(toasts[0] ?? null);

  function scheduleAutoHide() {
    if (timerId) {
      clearTimeout(timerId);
      timerId = null;
    }
    if (!current || hovered) return;
    timerId = setTimeout(() => {
      void dismissCurrent();
    }, 15000);
  }

  function playToastSound(payload: ToastOverlayPayload) {
    if ((payload as ToastOverlayPayload & { play_sound?: boolean }).play_sound === false) return;
    const kind = payload.sound_kind;
    if (!kind || kind === "mute") return;
    const vol = typeof payload.sound_volume === "number" ? payload.sound_volume : store.appPrefs.notifications.volume;
    playNotificationRingtone(kind, vol, `toast:${payload.id}`);
  }

  function pushToast(payload: ToastOverlayPayload) {
    if (!payload) return;
    if (toasts.some((t) => t.id === payload.id)) return;
    toasts = [...toasts, payload].slice(-4);
    playToastSound(payload);
    scheduleAutoHide();
  }

  async function dismissCurrent() {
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

  async function handleOpen() {
    const t = current;
    if (!t || busy) return;
    busy = true;
    try {
      // Pomodoro alerts ALWAYS prioritize opening the Pomodoro window even if linked to a task
      if (t.kind === "pomo" || t.kind === "pomo_focus_done" || t.kind === "pomo_break_done" || t.kind.startsWith("pomo")) {
        await api.openPopoutWindow("pomodoro", "pomodoro", isEn() ? "Pomodoro" : "Помодоро", false);
      } else if (t.item_uid) {
        await api.openPopoutWindow("item", t.item_uid, t.title || (isEn() ? "Task" : "Задача"), false);
      } else {
        await api.showMainWindow?.();
      }
      await dismissCurrent();
    } finally {
      busy = false;
    }
  }

  function handleCardClick(e: MouseEvent) {
    const target = e.target as HTMLElement | null;
    if (target?.closest("button, a, input, select")) return;
    if (!current) return;
    void handleOpen();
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
        const recent = pending.slice(-4);
        toasts = recent;
        playToastSound(recent[recent.length - 1]);
        scheduleAutoHide();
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
<!-- svelte-ignore a11y_click_events_have_key_events -->
<div
  class="toast-shell"
  class:clickable={Boolean(current)}
  onclick={handleCardClick}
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
        <Icon name={meta.icon} size={13} color="var(--accent)" />
        <span>{meta.label}</span>
        {#if toasts.length > 1}
          <span class="queue-pill">1/{toasts.length}</span>
        {/if}
      </div>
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

    <div class="toast-body" title={current.kind.startsWith("pomo") ? (isEn() ? "Click to open Pomodoro" : "Нажмите, чтобы открыть Помодоро") : (isEn() ? "Click to open" : "Нажмите, чтобы открыть")}>
      <div class="toast-title" title={current.title}>{current.title}</div>
      {#if current.body}
        <div class="toast-text" title={current.body}>{current.body}</div>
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
        <button class="t-btn primary" disabled={busy} onclick={() => void handlePomoAction("toggle_pause")}>
          <Icon name="play" size={12} />
          <span>{isEn() ? "Start focus" : "Начать фокус"}</span>
        </button>
        <button class="t-btn" disabled={busy} onclick={() => void handleOpen()}>{isEn() ? "Focus" : "Фокус"}</button>
        <button class="t-btn" disabled={busy} onclick={() => void dismissCurrent()}>{isEn() ? "OK" : "Ок"}</button>
      {:else if current.item_uid}
        <button class="t-btn primary" disabled={busy} onclick={() => void handleComplete()}>
          <Icon name="check" size={12} />
          <span>{isEn() ? "Done" : "Готово"}</span>
        </button>
        {#if current.reminder_id != null}
          <button class="t-btn" disabled={busy} onclick={() => void handleSnooze(10)}>{isEn() ? "+10m" : "+10м"}</button>
          <button class="t-btn" disabled={busy} onclick={() => void handleSnooze(60)}>{isEn() ? "+1h" : "+1ч"}</button>
        {/if}
        <button class="t-btn" disabled={busy} onclick={() => void handleOpen()} title={isEn() ? "Open task" : "Открыть задачу"}>
          <Icon name="external-link" size={12} />
        </button>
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

  .toast-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 2px;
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
</style>
