<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { api, isTauriRuntime, type DueReminderDto, type NotifQuickActionId } from "../api";
  import { formatDateTimeByPrefs, formatTimeByPrefs } from "../dateFormat";
  import { isEn } from "../i18n.svelte";
  import { store } from "../store.svelte";
  import { platform } from "../platform.svelte";
  import { playNotificationRingtone } from "../sound";
  import Icon from "./Icon.svelte";

  let queue = $state<DueReminderDto[]>([]);
  let hovered = $state(false);
  let autoHideTimer: ReturnType<typeof setTimeout> | null = null;
  let unlistenReminder: UnlistenFn | null = null;

  function clearAutoHideTimer() {
    if (autoHideTimer) {
      clearTimeout(autoHideTimer);
      autoHideTimer = null;
    }
  }

  $effect(() => {
    clearAutoHideTimer();
    const head = queue[0];
    const secs = Math.max(0, Math.round(Number(store.appPrefs.notifications.toast_auto_hide_secs ?? 0)));
    if (!head || hovered || secs <= 0) return;
    autoHideTimer = setTimeout(() => {
      dismiss(head.id);
    }, secs * 1000);
    return () => clearAutoHideTimer();
  });

  onMount(async () => {
    if (!isTauriRuntime()) return;
    unlistenReminder = await listen<DueReminderDto & { play_sound?: boolean }>("reminder:due", (e) => {
      const rem = e.payload;
      if (!queue.some((x) => x.id === rem.id)) {
        queue = [...queue, rem];
      }
      if (store.appPrefs.notifications.mode !== "system" && rem.play_sound !== false) {
        playNotificationRingtone(
          store.appPrefs.notifications.ringtone,
          store.appPrefs.notifications.volume,
          `rem:${rem.id}`,
        );
      }
    });
  });

  onDestroy(() => {
    clearAutoHideTimer();
    unlistenReminder?.();
  });

  function dismiss(id: number) {
    queue = queue.filter((x) => x.id !== id);
  }

  function formatSnoozeLabel(mins: number): string {
    if (mins % 10080 === 0) return isEn() ? `+${mins / 10080}w` : `+${mins / 10080} нед`;
    if (mins % 1440 === 0) return isEn() ? `+${mins / 1440}d` : `+${mins / 1440} д`;
    if (mins >= 60 && mins % 60 === 0) return isEn() ? `+${mins / 60}h` : `+${mins / 60} ч`;
    return isEn() ? `+${mins}m` : `+${mins} мин`;
  }

  let presets = $derived(
    (store.appPrefs.notifications.snooze_presets?.length > 0
      ? store.appPrefs.notifications.snooze_presets
      : [5, 15, 60, 180]
    ).slice(0, 6),
  );

  // BL-198: Deduplicate Row 1 (primary actions + prominent Start Pomodoro, NO snooze_*) from Row 2 (all snooze_presets)
  let primaryActions = $derived.by<NotifQuickActionId[]>(() => {
    const raw = store.appPrefs.notifications.quick_actions?.length
      ? store.appPrefs.notifications.quick_actions
      : (["complete", "start_focus"] as NotifQuickActionId[]);
    const nonSnooze = raw.filter((id) => !id.startsWith("snooze_"));
    const out: NotifQuickActionId[] = [];
    if (!nonSnooze.includes("complete")) out.push("complete");
    for (const id of nonSnooze) {
      if (!out.includes(id)) out.push(id);
    }
    if (!out.includes("start_focus")) out.push("start_focus");
    return out;
  });

  let hideDetails = $derived(store.appPrefs.notifications.show_details === "hide");
  let showDesc = $derived(!hideDetails && store.appPrefs.notifications.show_description !== false);
  let showChecklist = $derived(!hideDetails && store.appPrefs.notifications.show_checklist !== false);
  let showSubtasks = $derived(!hideDetails && store.appPrefs.notifications.show_subtasks !== false);

  function prioColor(p?: string): string {
    if (p === "high") return "var(--danger)";
    if (p === "medium") return "var(--warn)";
    if (p === "low") return "var(--info)";
    return "var(--accent)";
  }

  function actionLabel(id: NotifQuickActionId): string {
    switch (id) {
      case "complete": return isEn() ? "Done" : "Выполнить";
      case "snooze_15m": return isEn() ? "+15 min" : "+15 мин";
      case "snooze_1h": return isEn() ? "+1 hr" : "+1 час";
      case "snooze_3h": return isEn() ? "+3 hr" : "+3 часа";
      case "snooze_tomorrow": return isEn() ? "Tomorrow 09:00" : "Завтра 09:00";
      case "start_focus": return isEn() ? "Start Pomodoro" : "Запустить Помодоро";
      case "wont_do": return isEn() ? "Won't Do" : "Не буду";
    }
  }

  function actionIcon(id: NotifQuickActionId): string {
    switch (id) {
      case "complete": return "check";
      case "start_focus": return "pomodoro";
      case "wont_do": return "ban";
      default: return "clock";
    }
  }

  function openSnoozeSettings() {
    store.settingsSection = "notifications";
    store.settingsModalOpen = true;
  }

  async function snooze(rem: DueReminderDto, mins: number) {
    await api.snoozeReminder(rem.id, mins);
    dismiss(rem.id);
    await store.refreshAfterMutation(rem.item_uid);
    const nextTime = formatTimeByPrefs(new Date(Date.now() + mins * 60_000), store.appPrefs.date_time);
    store.showToast(`${isEn() ? "Snoozed" : "Отложено"} (${formatSnoozeLabel(mins)} · ${nextTime})`);
  }

  async function complete(rem: DueReminderDto) {
    await store.toggleComplete(rem.item_uid);
    dismiss(rem.id);
  }

  async function startFocus(rem: DueReminderDto) {
    store.focus = await api.focusAction("start_focus", rem.item_uid, rem.title);
    store.activeTab = "pomodoro";
    dismiss(rem.id);
  }

  async function openInPopout(rem: DueReminderDto) {
    try {
      await api.openPopoutWindow("item", rem.item_uid, rem.title, false, true);
      dismiss(rem.id);
    } catch (err) {
      store.showToast(String(err));
    }
  }

  async function runAction(rem: DueReminderDto, id: NotifQuickActionId) {
    if (id === "complete") {
      await complete(rem);
    } else if (id === "snooze_15m") {
      await snooze(rem, 15);
    } else if (id === "snooze_1h") {
      await snooze(rem, 60);
    } else if (id === "snooze_3h") {
      await snooze(rem, 180);
    } else if (id === "snooze_tomorrow") {
      const tom = new Date();
      tom.setDate(tom.getDate() + 1);
      tom.setHours(9, 0, 0, 0);
      const mins = Math.max(15, Math.round((tom.getTime() - Date.now()) / 60_000));
      await snooze(rem, mins);
    } else if (id === "start_focus") {
      await startFocus(rem);
    } else if (id === "wont_do") {
      await api.setItemStatus(rem.item_uid, "cancelled");
      dismiss(rem.id);
      await store.refreshAfterMutation(rem.item_uid);
    }
  }

  async function toggleCheck(rem: DueReminderDto, chkId: string) {
    const updated = await api.toggleChecklistItem(rem.item_uid, chkId);
    if (updated) {
      queue = queue.map((q) => (q.id === rem.id ? { ...q, checklist: updated.checklist } : q));
      store.invalidateCache();
    }
  }
</script>

{#if queue.length > 0 && store.appPrefs.notifications.mode !== "off"}
  <div class="rem-stack">
    {#each queue as rem (rem.id)}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="rem-card hairline-panel"
        onmouseenter={() => (hovered = true)}
        onmouseleave={() => (hovered = false)}
        ondblclick={(e) => {
          const target = e.target as HTMLElement | null;
          if (target?.closest("button, a, input, select")) return;
          if (platform.caps.multi_window) {
            void openInPopout(rem);
          } else {
            store.activeTab = "tasks";
            void store.openDetailOverlay(rem.item_uid);
            dismiss(rem.id);
          }
        }}
      >
        <div class="rem-top">
          <span class="rem-badge">
            <Icon name="flag" size={13} color={prioColor(rem.priority)} filled={rem.priority === "high" || rem.priority === "medium"} />
            <span>{rem.due_at ? formatDateTimeByPrefs(rem.due_at, false, store.appPrefs.date_time, true) : (isEn() ? "Reminder" : "Напоминание")}</span>
            {#if rem.list_name && !hideDetails}
              <span class="rem-list-chip">{rem.list_name}</span>
            {/if}
          </span>
          <div class="rem-top-btns">
            {#if platform.caps.multi_window}
              <button class="rem-x" onclick={() => void openInPopout(rem)} title={isEn() ? "Open in separate window" : "Открыть в отдельном окне"} aria-label={isEn() ? "Open in separate window" : "Открыть в отдельном окне"}>
                <Icon name="external-link" size={13} />
              </button>
            {/if}
            <button class="rem-x" onclick={() => startFocus(rem)} title={isEn() ? "Focus" : "Фокус"}>
              <Icon name="pomodoro" size={14} color="var(--accent-text)" />
            </button>
            <button class="rem-x" onclick={openSnoozeSettings} title={isEn() ? "Notification settings" : "Настроить напоминания"}>
              <Icon name="settings" size={13} />
            </button>
            <button class="rem-x" onclick={() => dismiss(rem.id)} aria-label={isEn() ? "Close" : "Закрыть"}>
              <Icon name="close" size={15} />
            </button>
          </div>
        </div>

        <button
          type="button"
          class="rem-title"
          onclick={() => {
            store.activeTab = "tasks";
            void store.openDetailOverlay(rem.item_uid);
            dismiss(rem.id);
          }}
        >
          {hideDetails ? (isEn() ? "Scheduled task" : "Запланированная задача") : rem.title}
        </button>

        {#if showDesc && rem.desc_preview}
          <div class="rem-desc">{rem.desc_preview}</div>
        {/if}

        {#if showChecklist && (rem.checklist?.length ?? 0) > 0}
          <div class="rem-sub-list">
            {#each rem.checklist!.slice(0, 6) as chk (chk.id)}
              <button type="button" class="rem-chk-row" onclick={() => void toggleCheck(rem, chk.id)}>
                <span class="rem-chk-box" class:done={chk.completed}>
                  {#if chk.completed}<Icon name="check" size={10} strokeWidth={2.8} color="var(--ink-secondary)" />{/if}
                </span>
                <span class:done={chk.completed}>{chk.title}</span>
              </button>
            {/each}
          </div>
        {/if}

        {#if showSubtasks && (rem.subtasks?.length ?? 0) > 0}
          <div class="rem-sub-list">
            {#each rem.subtasks!.slice(0, 4) as sub (sub.uid)}
              <div class="rem-sub-row">↳ {sub.title}</div>
            {/each}
          </div>
        {/if}

        <div class="rem-actions">
          {#each primaryActions as actId (actId)}
            <button
              class="r-btn"
              class:ok={actId === "complete"}
              class:pomo={actId === "start_focus"}
              class:danger={actId === "wont_do"}
              onclick={() => void runAction(rem, actId)}
            >
              <Icon name={actionIcon(actId)} size={13} />
              <span>{actionLabel(actId)}</span>
            </button>
          {/each}
        </div>

        <div class="rem-snooze-row">
          {#each presets as mins (mins)}
            <button class="r-snz" onclick={() => void snooze(rem, mins)}>{formatSnoozeLabel(mins)}</button>
          {/each}
        </div>
      </div>
    {/each}
  </div>
{/if}

<style>
  .rem-stack {
    position: fixed;
    right: 18px;
    bottom: 54px;
    z-index: 96;
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: 348px;
    max-width: calc(100vw - 24px);
  }
  .rem-card {
    background: var(--bg-overlay);
    border-color: var(--accent-border);
    border-radius: 14px;
    padding: 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    box-shadow: 0 18px 48px rgba(0, 0, 0, 0.72);
  }
  .rem-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .rem-top-btns {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }
  .rem-badge {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--ink-secondary);
    min-width: 0;
  }
  .rem-list-chip {
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--bg-interactive);
    color: var(--ink-muted);
    font-size: 10.5px;
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .rem-x {
    color: var(--ink-muted);
    padding: 3px;
    border-radius: 6px;
  }
  .rem-x:hover {
    color: var(--ink-primary);
    background: var(--bg-interactive);
  }
  .rem-title {
    text-align: left;
    font-size: 14.5px;
    font-weight: 600;
    color: var(--ink-primary);
    line-height: 1.3;
  }
  .rem-desc {
    font-size: 12px;
    color: var(--ink-secondary);
    line-height: 1.38;
    max-height: 60px;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    -webkit-box-orient: vertical;
  }
  .rem-sub-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px 8px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
  }
  .rem-chk-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--ink-primary);
    text-align: left;
  }
  .rem-chk-row .done {
    text-decoration: line-through;
    color: var(--ink-muted);
  }
  .rem-chk-box {
    width: 15px;
    height: 15px;
    border-radius: 4px;
    border: 1.5px solid var(--ink-muted);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }
  .rem-chk-box.done {
    background: var(--chk-done-bg);
    border-color: var(--chk-done-border);
  }
  .rem-sub-row {
    font-size: 11.5px;
    color: var(--ink-secondary);
  }
  .rem-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .r-btn {
    padding: 6px 10px;
    border-radius: 8px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-default);
    font-size: 12px;
    color: var(--ink-secondary);
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-weight: 500;
  }
  .r-btn:hover {
    color: var(--ink-primary);
    border-color: var(--accent-border);
  }
  .r-btn.ok {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
    color: var(--btn-primary-fg);
  }
  .r-btn.ok:hover {
    background: var(--btn-primary-hover);
  }
  .r-btn.danger {
    color: var(--danger);
    border-color: rgba(255, 77, 109, 0.35);
  }
  .r-btn.pomo {
    border-color: var(--accent-border);
    color: var(--accent-text);
  }
  .r-btn.pomo:hover {
    background: var(--accent-soft);
  }
  .rem-snooze-row {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
  .r-snz {
    padding: 3px 8px;
    border-radius: 999px;
    background: transparent;
    border: 1px solid var(--border-subtle);
    font-size: 11px;
    color: var(--ink-muted);
  }
  .r-snz:hover {
    color: var(--ink-primary);
    border-color: var(--accent-border);
  }
  :global(html.is-mobile-ui) .rem-stack {
    left: 10px;
    right: 10px;
    width: auto;
    bottom: calc(68px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
  }
  :global(html.is-mobile-ui) .rem-card {
    border-radius: 18px;
    padding: 14px;
  }
  :global(html.is-mobile-ui) .rem-actions .r-btn {
    min-height: 40px;
    flex: 1 1 auto;
    justify-content: center;
  }
</style>
