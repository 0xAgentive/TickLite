<script lang="ts">
  import {
    api,
    type AppPrefsDto,
    type NotifQuickActionId,
    type TelegramPrefsDto,
    type TelegramSendResultDto,
  } from "../../api";
  import { isEn, t } from "../../i18n.svelte";
  import { platform } from "../../platform.svelte";
  import {
    COMPLETION_SOUND_OPTIONS,
    formatRingtoneLabel,
    playCompletionSound,
    playNotificationRingtone,
    playPomoSound,
    RINGTONE_OPTIONS,
  } from "../../sound";
  import { store } from "../../store.svelte";
  import Icon from "../Icon.svelte";

  interface AndroidPermissionsStatus {
    canExactAlarm: boolean;
    ignoringBattery: boolean;
    canDrawOverlays: boolean;
    notificationsEnabled: boolean;
  }

  interface TickLiteAndroidBridge {
    testNotification?: () => boolean;
    openNotificationChannelSettings?: () => void;
    getAndroidPermissionsStatus?: () => string;
  }

  interface Props {
    highlightedSettingId: string | null;
    tgPrefs: TelegramPrefsDto;
    tgLocalDetected: [string, string] | null;
    onSaveTg: (next: TelegramPrefsDto) => Promise<void>;
    onBusyMsg: (msg: string | null) => void;
  }

  let {
    highlightedSettingId,
    tgPrefs,
    tgLocalDetected,
    onSaveTg,
    onBusyMsg,
  }: Props = $props();

  let notifTesting = $state(false);
  let customSnoozeVal = $state(45);
  let customSnoozeUnit = $state<"min" | "h" | "d" | "w">("min");
  let dragSnoozeIdx = $state<number | null>(null);
  let dragOverSnoozeIdx = $state<number | null>(null);
  let tgShowToken = $state(false);
  let tgSmartPaste = $state("");
  let tgGuideOpen = $state(false);
  let tgActiveEventTab = $state<string>("pomo_start");
  let tgTestResult = $state<TelegramSendResultDto | null>(null);
  let tgTesting = $state(false);
  let tgTemplateInput: HTMLTextAreaElement | undefined = $state();
  let androidPerms = $state.raw<AndroidPermissionsStatus | null>(null);

  function getBridge(): TickLiteAndroidBridge | undefined {
    if (typeof window === "undefined") return undefined;
    return (window as unknown as { TickLiteAndroid?: TickLiteAndroidBridge }).TickLiteAndroid;
  }

  function refreshAndroidPerms() {
    if (!platform.caps.is_mobile) return;
    try {
      const raw = getBridge()?.getAndroidPermissionsStatus?.();
      if (!raw) return;
      const parsed = JSON.parse(raw) as Partial<AndroidPermissionsStatus>;
      androidPerms = {
        canExactAlarm: Boolean(parsed.canExactAlarm),
        ignoringBattery: Boolean(parsed.ignoringBattery),
        canDrawOverlays: Boolean(parsed.canDrawOverlays),
        notificationsEnabled: Boolean(parsed.notificationsEnabled),
      };
    } catch {
      androidPerms = null;
    }
  }

  $effect(() => {
    if (!platform.caps.is_mobile) return;
    refreshAndroidPerms();
    const onFocus = () => refreshAndroidPerms();
    const onVis = () => {
      if (document.visibilityState === "visible") refreshAndroidPerms();
    };
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVis);
    return () => {
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVis);
    };
  });

  function openAndroidNotifChannel() {
    const br = getBridge();
    if (typeof br?.openNotificationChannelSettings === "function") {
      br.openNotificationChannelSettings();
    } else {
      store.showToast(
        isEn()
          ? "Channel settings are available in the Android app"
          : "Настройка канала доступна в приложении Android",
      );
    }
  }

  function updateNotifications(patch: Partial<AppPrefsDto["notifications"]>) {
    return store.saveAppPrefs({
      notifications: {
        ...store.appPrefs.notifications,
        ...patch,
      },
    });
  }

  const NOTIF_ACTION_OPTIONS: { id: NotifQuickActionId; labelRu: string; labelEn: string }[] = [
    { id: "complete", labelRu: "Выполнить", labelEn: "Done" },
    { id: "snooze_15m", labelRu: "+15 мин", labelEn: "+15 min" },
    { id: "snooze_1h", labelRu: "+1 час", labelEn: "+1 hour" },
    { id: "snooze_3h", labelRu: "+3 часа", labelEn: "+3 hours" },
    { id: "snooze_tomorrow", labelRu: "Завтра 09:00", labelEn: "Tomorrow 09:00" },
    { id: "start_focus", labelRu: "Начать фокус", labelEn: "Start Focus" },
    { id: "wont_do", labelRu: "Не буду делать", labelEn: "Won't Do" },
  ];

  function toggleNotifQuickAction(id: NotifQuickActionId) {
    const cur = store.appPrefs.notifications.quick_actions ?? ["complete", "snooze_15m", "snooze_1h"];
    if (cur.includes(id)) {
      if (cur.length <= 1) return;
      void updateNotifications({ quick_actions: cur.filter((x) => x !== id) });
    } else if (cur.length < 3) {
      void updateNotifications({ quick_actions: [...cur, id] });
    } else {
      store.showToast(isEn() ? "Maximum 3 quick actions" : "Максимум 3 быстрых действия");
    }
  }

  let quickSnoozeChoices = $derived(
    isEn()
      ? [
          { mins: 5, label: "5 min" },
          { mins: 10, label: "10 min" },
          { mins: 15, label: "15 min" },
          { mins: 30, label: "30 min" },
          { mins: 60, label: "1 h" },
          { mins: 120, label: "2 h" },
          { mins: 180, label: "3 h" },
          { mins: 1440, label: "24 h" },
        ]
      : [
          { mins: 5, label: "5 мин" },
          { mins: 10, label: "10 мин" },
          { mins: 15, label: "15 мин" },
          { mins: 30, label: "30 мин" },
          { mins: 60, label: "1 ч" },
          { mins: 120, label: "2 ч" },
          { mins: 180, label: "3 ч" },
          { mins: 1440, label: "24 ч" },
        ],
  );

  function formatSnoozeChip(mins: number): string {
    const en = isEn();
    if (mins % 10080 === 0) return `${mins / 10080} ${en ? "w" : "нед"}`;
    if (mins % 1440 === 0) return `${mins / 1440} ${en ? "d" : "д"}`;
    if (mins >= 60 && mins % 60 === 0) return `${mins / 60} ${en ? "h" : "ч"}`;
    return `${mins} ${en ? "min" : "мин"}`;
  }

  function unitMultiplier(u: "min" | "h" | "d" | "w"): number {
    if (u === "w") return 10080;
    if (u === "d") return 1440;
    if (u === "h") return 60;
    return 1;
  }

  function addSnoozePreset(mins: number) {
    const clean = Math.max(1, Math.min(43200, Math.round(mins)));
    const cur = [...(store.appPrefs.notifications.snooze_presets ?? [5, 15, 60, 180])];
    if (cur.includes(clean)) return;
    if (cur.length >= 6) {
      store.showToast(isEn() ? "Maximum 6 snooze presets" : "Максимум 6 пресетов откладывания");
      return;
    }
    // BL-198: Preserve user-defined order (NO auto-sort)
    void updateNotifications({ snooze_presets: [...cur, clean] });
  }

  function moveSnoozePreset(idx: number, toIdx: number) {
    const cur = [...(store.appPrefs.notifications.snooze_presets ?? [5, 15, 60, 180])];
    if (idx < 0 || toIdx < 0 || idx >= cur.length || toIdx >= cur.length || idx === toIdx) return;
    const [item] = cur.splice(idx, 1);
    cur.splice(toIdx, 0, item);
    void updateNotifications({ snooze_presets: cur });
  }

  function removeSnoozePreset(mins: number) {
    const cur = store.appPrefs.notifications.snooze_presets ?? [5, 15, 60, 180];
    const next = cur.filter((x) => x !== mins);
    if (next.length === 0) return;
    void updateNotifications({ snooze_presets: next });
  }

  async function runTestDesktopNotification() {
    notifTesting = true;
    try {
      const br = getBridge();
      if (!platform.caps.is_desktop && typeof br?.testNotification === "function") {
        const ok = br.testNotification();
        refreshAndroidPerms();
        store.showToast(
          ok
            ? isEn()
              ? "Android reminder notification sent"
              : "Тестовое уведомление Android отправлено"
            : isEn()
              ? "Notification permission is disabled in Android settings"
              : "Нет разрешения на уведомления в настройках Android",
        );
        return;
      }
      await api.testNotification(store.appPrefs.notifications.mode);
      store.showToast(
        isEn()
          ? `Test sent (mode: ${store.appPrefs.notifications.mode})`
          : `Тест отправлен (режим: ${store.appPrefs.notifications.mode})`,
      );
    } catch (e) {
      store.showToast(
        isEn() ? `Notification test error: ${e}` : `Ошибка теста уведомления: ${e}`,
      );
    } finally {
      notifTesting = false;
    }
  }

  const tgPresetMap: Record<"concise" | "detailed" | "minimal", string> = {
    concise: "{emoji} TickLite: {event} ({duration})\n📌 {task}",
    detailed: "{emoji} <b>{event}</b> · {time}\n📌 {task}\n📂 {list} · ⏱ {duration} · 🍅 #{cycle}",
    minimal: "{emoji} {event} — {task} ({duration})",
  };

  const tgVarTokens = ["{emoji}", "{event}", "{task}", "{duration}", "{time}", "{list}", "{due}", "{cycle}", "{today_pomo}"];
  let tgEventMeta = $derived<{ key: keyof TelegramPrefsDto["events"]; label: string; emoji: string; sampleLabel: string }[]>([
    { key: "pomo_start", label: isEn() ? "Pomodoro start" : "Начало Помодоро", emoji: "🍅", sampleLabel: isEn() ? "Focus started" : "Фокус запущен" },
    { key: "pomo_end", label: isEn() ? "Pomodoro end" : "Окончание Помодоро", emoji: "✅", sampleLabel: isEn() ? "Pomodoro completed" : "Помодоро завершён" },
    { key: "break_start", label: isEn() ? "Break start" : "Начало перерыва", emoji: "☕", sampleLabel: isEn() ? "Break started" : "Начался перерыв" },
    { key: "break_end", label: isEn() ? "Break end" : "Окончание перерыва", emoji: "🔔", sampleLabel: isEn() ? "Break ended" : "Перерыв завершён" },
    { key: "pomo_stop", label: isEn() ? "Stop / reset" : "Остановка / сброс", emoji: "🛑", sampleLabel: isEn() ? "Focus stopped" : "Фокус остановлен" },
    { key: "stopwatch_end", label: isEn() ? "Stopwatch" : "Секундомер", emoji: "⏱", sampleLabel: isEn() ? "Stopwatch finished" : "Секундомер завершён" },
    { key: "task_reminder", label: isEn() ? "Task reminders" : "Напоминания задач", emoji: "⏰", sampleLabel: isEn() ? "Reminder" : "Напоминание" },
  ]);

  function handleTgSmartPaste(val: string) {
    tgSmartPaste = val;
    const tokM = val.match(/\b(\d{6,14}:[A-Za-z0-9_-]{25,})\b/);
    const cidM = val.replace(tokM?.[0] ?? "", " ").match(/(-?\d{6,16})\b/);
    if (tokM || cidM) {
      const next: TelegramPrefsDto = {
        ...tgPrefs,
        enabled: true,
        bot_token: tokM ? tokM[1] : tgPrefs.bot_token,
        chat_id: cidM ? cidM[1] : tgPrefs.chat_id,
      };
      void onSaveTg(next);
      tgSmartPaste = "";
      onBusyMsg(isEn() ? "Bot Token and Chat ID auto-detected and saved" : "Bot Token и Chat ID автоматически распознаны и сохранены");
    }
  }

  function insertTgTokenChip(chip: string) {
    const curText = tgPrefs.per_event_templates
      ? (tgPrefs.event_templates[tgActiveEventTab] || tgPrefs.template)
      : tgPrefs.template;
    let nextText = curText + chip;
    if (tgTemplateInput && typeof tgTemplateInput.selectionStart === "number") {
      const st = tgTemplateInput.selectionStart;
      const en = tgTemplateInput.selectionEnd ?? st;
      nextText = curText.slice(0, st) + chip + curText.slice(en);
    }
    if (tgPrefs.per_event_templates) {
      void onSaveTg({
        ...tgPrefs,
        format_preset: "custom",
        event_templates: { ...tgPrefs.event_templates, [tgActiveEventTab]: nextText },
      });
    } else {
      void onSaveTg({ ...tgPrefs, format_preset: "custom", template: nextText });
    }
  }

  function renderTgPreview(): string {
    const ev = tgEventMeta.find((e) => e.key === tgActiveEventTab) ?? tgEventMeta[0];
    const tpl = tgPrefs.per_event_templates
      ? (tgPrefs.event_templates[tgActiveEventTab] || tgPrefs.template)
      : tgPrefs.template;
    return tpl
      .replaceAll("{emoji}", ev.emoji)
      .replaceAll("{event}", ev.sampleLabel)
      .replaceAll("{task}", isEn() ? "Prepare TickLite release" : "Подготовить релиз TickLite")
      .replaceAll("{duration}", isEn() ? "25 min" : "25 мин")
      .replaceAll("{time}", "14:50")
      .replaceAll("{list}", "tools")
      .replaceAll("{due}", "17.12 18:00")
      .replaceAll("{cycle}", "3")
      .replaceAll("{today_pomo}", "4");
  }

  async function runTgTest() {
    tgTesting = true;
    tgTestResult = null;
    try {
      await api.saveTelegramPrefs(tgPrefs);
      tgTestResult = await api.testTelegramNotification(tgPrefs);
    } finally {
      tgTesting = false;
    }
  }
</script>

<div class="st-note">
  {#if platform.caps.is_desktop}
    {#if isEn()}
      Notifications work locally without cloud email. The styled overlay (graphite / violet accent) floats above windows with +10m / +1h / Done buttons, while system Windows Toasts appear in the Windows 11 Action Center.
    {:else}
      Уведомления работают локально без облачной почты. Фирменный оверлей (графитовый / фиолетовый акцент) появляется поверх окон с кнопками +10м / +1ч / Готово, а системный Windows Toast — в Центре уведомлений Windows 11.
    {/if}
  {:else}
    {#if isEn()}
      Reminders work locally via exact Android system alarms (channel <code>ticklite_reminders</code>) with "Done", "+15 min", and "+1 hour" actions.
    {:else}
      Напоминания работают локально через точные системные будильники Android (канал <code>ticklite_reminders</code>) с кнопками «Выполнить», «+15 мин» и «+1 час».
    {/if}
  {/if}
</div>

{#if platform.caps.is_mobile}
  <div class="st-card">
    <div class="card-title">{isEn() ? "Android Reminder Permissions" : "Разрешения Android для напоминаний"}</div>
    <div class="perm-pills-row">
      <span class="perm-pill" class:ok={androidPerms?.notificationsEnabled} class:warn={androidPerms !== null && !androidPerms.notificationsEnabled}>
        <span class="perm-dot"></span>
        {isEn() ? "Notifications" : "Уведомления"}:
        {androidPerms === null ? (isEn() ? "unknown" : "нет данных") : (androidPerms.notificationsEnabled ? (isEn() ? "ON" : "ВКЛ") : (isEn() ? "OFF" : "ВЫКЛ"))}
      </span>
      <span class="perm-pill" class:ok={androidPerms?.canExactAlarm} class:warn={androidPerms !== null && !androidPerms.canExactAlarm}>
        <span class="perm-dot"></span>
        {isEn() ? "Exact alarms" : "Точные будильники"}:
        {androidPerms === null ? (isEn() ? "unknown" : "нет данных") : (androidPerms.canExactAlarm ? (isEn() ? "OK" : "ОК") : (isEn() ? "Required" : "Нужно"))}
      </span>
      <span class="perm-pill" class:ok={androidPerms?.ignoringBattery} class:warn={androidPerms !== null && !androidPerms.ignoringBattery}>
        <span class="perm-dot"></span>
        {isEn() ? "Battery unrestricted" : "Без ограничений батареи"}:
        {androidPerms === null ? (isEn() ? "unknown" : "нет данных") : (androidPerms.ignoringBattery ? (isEn() ? "OK" : "ОК") : (isEn() ? "Restricted" : "Ограничено"))}
      </span>
    </div>
    <div class="btn-row">
      <button type="button" class="btn sm" onclick={openAndroidNotifChannel}>
        <Icon name="bell" size={13} />
        <span>{isEn() ? "System notification channel sound" : "Звук канала уведомлений Android"}</span>
      </button>
      <button type="button" class="btn sm" onclick={refreshAndroidPerms}>
        <Icon name="refresh" size={13} />
        <span>{isEn() ? "Check" : "Проверить"}</span>
      </button>
    </div>
  </div>
{/if}

<div class="st-group" data-setting-id="notif_mode" class:setting-pulse={highlightedSettingId === "notif_mode"}>
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Notification mode (Pomodoro & tasks)" : "Режим уведомлений (Помодоро и задачи)"}</span>
    <div class="st-ctrl">
      <select
        class="st-select"
        value={(store.appPrefs.notifications.mode as string) === "auto" ? "smart" : store.appPrefs.notifications.mode}
        onchange={(e) => void updateNotifications({ mode: (e.currentTarget as HTMLSelectElement).value as AppPrefsDto["notifications"]["mode"] })}
      >
        {#if platform.caps.is_desktop}
          <option value="smart">{isEn() ? "Auto: overlay when minimized" : "Авто: оверлей при свёрнутом окне"}</option>
          <option value="in_app">{isEn() ? "TickLite overlay only" : "Только фирменный оверлей TickLite"}</option>
          <option value="system">{isEn() ? "Windows Toast only" : "Только системные Windows Toast"}</option>
          <option value="both">{isEn() ? "Both (overlay + Windows)" : "Оба одновременно (оверлей + Windows)"}</option>
        {:else}
          <option value="smart">{isEn() ? "Auto: Android system notifications" : "Авто: системные уведомления Android"}</option>
          <option value="in_app">{isEn() ? "In-app only" : "Только внутри приложения"}</option>
          <option value="system">{isEn() ? "Android system notifications" : "Системные уведомления Android"}</option>
          <option value="both">{isEn() ? "In-app + Android" : "Внутри приложения + Android"}</option>
        {/if}
        <option value="off">{isEn() ? "Disabled" : "Отключены"}</option>
      </select>
      <button type="button" class="btn sm" disabled={notifTesting} onclick={() => void runTestDesktopNotification()}>
        {notifTesting ? "..." : (isEn() ? "Test" : "Тест")}
      </button>
    </div>
  </div>
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Show details" : "Показать детали"}</span>
    <select
      class="st-select"
      value={store.appPrefs.notifications.show_details}
      onchange={(e) => void updateNotifications({ show_details: (e.currentTarget as HTMLSelectElement).value as AppPrefsDto["notifications"]["show_details"] })}
    >
      <option value="always">{isEn() ? "Always show title" : "Всегда показывать заголовок"}</option>
      <option value="unlocked">{isEn() ? "Only when window is unlocked" : "Только при открытом окне"}</option>
      <option value="hide">{isEn() ? "Hide task details" : "Скрывать детали задачи"}</option>
    </select>
  </div>
  <div class="st-row sound-row">
    <span class="st-row-lbl">{isEn() ? "Notification ringtone" : "Рингтон уведомлений"}</span>
    <div class="st-ctrl sound-ctrl">
      <select
        class="st-select"
        value={store.appPrefs.notifications.ringtone}
        onchange={(e) => void updateNotifications({ ringtone: (e.currentTarget as HTMLSelectElement).value })}
      >
        {#each RINGTONE_OPTIONS as opt (opt.id)}
          <option value={opt.id}>{isEn() ? opt.labelEn : opt.labelRu}</option>
        {/each}
        {#if store.appPrefs.notifications.ringtone?.startsWith("custom:")}
          <option value={store.appPrefs.notifications.ringtone}>{formatRingtoneLabel(store.appPrefs.notifications.ringtone, isEn())}</option>
        {/if}
      </select>
      <button
        type="button"
        class="btn sm"
        onclick={async () => {
          const picked = await api.pickCustomRingtone();
          if (picked) {
            await updateNotifications({ ringtone: picked });
            playNotificationRingtone(picked, store.appPrefs.notifications.volume);
          }
        }}
        title={isEn() ? "Choose custom audio file" : "Выбрать свой аудиофайл"}
      >
        {isEn() ? "File" : "Файл"}
      </button>
      <button
        type="button"
        class="btn sm"
        onclick={() => playNotificationRingtone(store.appPrefs.notifications.ringtone, store.appPrefs.notifications.volume)}
      >
        {isEn() ? "Test" : "Тест"}
      </button>
    </div>
  </div>
  <div class="st-row sound-row">
    <span class="st-row-lbl">{isEn() ? "Pomodoro focus end ringtone" : "Рингтон окончания Помодоро"}</span>
    <div class="st-ctrl sound-ctrl">
      <select
        class="st-select"
        value={store.focus?.config?.pomo_sound ?? "chime"}
        onchange={async (e) => {
          if (!store.focus) return;
          const next = (e.currentTarget as HTMLSelectElement).value;
          store.focus = await api.updateFocusConfig({ ...store.focus.config, pomo_sound: next });
        }}
      >
        {#each RINGTONE_OPTIONS as opt (opt.id)}
          <option value={opt.id}>{isEn() ? opt.labelEn : opt.labelRu}</option>
        {/each}
        {#if store.focus?.config?.pomo_sound?.startsWith("custom:")}
          <option value={store.focus.config.pomo_sound}>{formatRingtoneLabel(store.focus.config.pomo_sound, isEn())}</option>
        {/if}
      </select>
      <button
        type="button"
        class="btn sm"
        onclick={async () => {
          if (!store.focus) return;
          const picked = await api.pickCustomRingtone();
          if (picked) {
            store.focus = await api.updateFocusConfig({ ...store.focus.config, pomo_sound: picked });
            playPomoSound(picked, store.appPrefs.notifications.volume);
          }
        }}
      >
        {isEn() ? "File" : "Файл"}
      </button>
      <button
        type="button"
        class="btn sm"
        onclick={() => playPomoSound(store.focus?.config?.pomo_sound ?? "chime", store.appPrefs.notifications.volume)}
      >
        {isEn() ? "Test" : "Тест"}
      </button>
    </div>
  </div>
  <div class="st-row sound-row">
    <span class="st-row-lbl">{isEn() ? "Break end ringtone" : "Рингтон окончания перерыва"}</span>
    <div class="st-ctrl sound-ctrl">
      <select
        class="st-select"
        value={store.focus?.config?.break_sound ?? "bell"}
        onchange={async (e) => {
          if (!store.focus) return;
          const next = (e.currentTarget as HTMLSelectElement).value;
          store.focus = await api.updateFocusConfig({ ...store.focus.config, break_sound: next });
        }}
      >
        {#each RINGTONE_OPTIONS as opt (opt.id)}
          <option value={opt.id}>{isEn() ? opt.labelEn : opt.labelRu}</option>
        {/each}
        {#if store.focus?.config?.break_sound?.startsWith("custom:")}
          <option value={store.focus.config.break_sound}>{formatRingtoneLabel(store.focus.config.break_sound, isEn())}</option>
        {/if}
      </select>
      <button
        type="button"
        class="btn sm"
        onclick={async () => {
          if (!store.focus) return;
          const picked = await api.pickCustomRingtone();
          if (picked) {
            store.focus = await api.updateFocusConfig({ ...store.focus.config, break_sound: picked });
            playPomoSound(picked, store.appPrefs.notifications.volume);
          }
        }}
      >
        {isEn() ? "File" : "Файл"}
      </button>
      <button
        type="button"
        class="btn sm"
        onclick={() => playPomoSound(store.focus?.config?.break_sound ?? "bell", store.appPrefs.notifications.volume)}
      >
        {isEn() ? "Test" : "Тест"}
      </button>
    </div>
  </div>
  <div class="st-row">
    <div>
      <div class="st-row-lbl">{isEn() ? "Enable completion sound" : "Включить звук выполнения"}</div>
      <div class="st-note">{isEn() ? "Plays on tasks, subtasks, checklist items, and habits." : "Воспроизводится при завершении задач, подзадач, чек-листов и привычек."}</div>
    </div>
    <input
      type="checkbox"
      class="p5-switch"
      checked={store.appPrefs.notifications.completion_sound_enabled !== false}
      onchange={(e) => void updateNotifications({ completion_sound_enabled: (e.currentTarget as HTMLInputElement).checked })}
    />
  </div>
  <div class="st-row sound-row">
    <span class="st-row-lbl">{isEn() ? "Task completion sound" : "Звук завершения"}</span>
    <div class="st-ctrl sound-ctrl">
      <select
        class="st-select"
        disabled={store.appPrefs.notifications.completion_sound_enabled === false}
        value={store.appPrefs.notifications.completion_sound}
        onchange={(e) => void updateNotifications({ completion_sound: (e.currentTarget as HTMLSelectElement).value })}
      >
        {#each COMPLETION_SOUND_OPTIONS as opt (opt.id)}
          <option value={opt.id}>{isEn() ? opt.labelEn : opt.labelRu}</option>
        {/each}
        {#if store.appPrefs.notifications.completion_sound?.startsWith("custom:")}
          <option value={store.appPrefs.notifications.completion_sound}>{formatRingtoneLabel(store.appPrefs.notifications.completion_sound, isEn())}</option>
        {/if}
      </select>
      <button
        type="button"
        class="btn sm"
        disabled={store.appPrefs.notifications.completion_sound_enabled === false}
        onclick={async () => {
          const picked = await api.pickCustomRingtone();
          if (picked) {
            await updateNotifications({ completion_sound: picked });
            playCompletionSound(picked, store.appPrefs.notifications.volume, true);
          }
        }}
        title={isEn() ? "Choose custom audio file" : "Выбрать свой аудиофайл"}
      >
        {isEn() ? "File" : "Файл"}
      </button>
      <button
        type="button"
        class="btn sm"
        onclick={() => playCompletionSound(store.appPrefs.notifications.completion_sound, store.appPrefs.notifications.volume, true)}
      >
        {isEn() ? "Test" : "Тест"}
      </button>
    </div>
  </div>
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Sound volume" : "Громкость звука"}</span>
    <div class="st-ctrl">
      <input
        type="range"
        min="0"
        max="100"
        value={store.appPrefs.notifications.volume}
        onchange={(e) => void updateNotifications({ volume: Number((e.currentTarget as HTMLInputElement).value) })}
      />
      <span class="vol-num tabular">{store.appPrefs.notifications.volume}%</span>
    </div>
  </div>
  <div class="st-row">
    <div>
      <div class="st-row-lbl">{isEn() ? "Toast auto-dismiss timer" : "Автосворачивание уведомлений"}</div>
      <div class="st-note">{isEn() ? "Default is manual close (×) so notifications are never missed." : "По умолчанию закрывается вручную (×), чтобы ничего не пропустить."}</div>
    </div>
    <div class="st-ctrl">
      <select
        class="st-select"
        value={String(store.appPrefs.notifications.toast_auto_hide_secs ?? 0)}
        onchange={(e) => void updateNotifications({ toast_auto_hide_secs: Number((e.currentTarget as HTMLSelectElement).value) })}
      >
        <option value="0">{isEn() ? "Manual (close with ×)" : "Вручную (по крестику)"}</option>
        <option value="10">{isEn() ? "10 sec" : "10 с"}</option>
        <option value="15">{isEn() ? "15 sec" : "15 с"}</option>
        <option value="30">{isEn() ? "30 sec" : "30 с"}</option>
        <option value="60">{isEn() ? "60 sec" : "60 с"}</option>
        {#if ![0, 10, 15, 30, 60].includes(store.appPrefs.notifications.toast_auto_hide_secs ?? 0)}
          <option value={String(store.appPrefs.notifications.toast_auto_hide_secs)}>{store.appPrefs.notifications.toast_auto_hide_secs} {isEn() ? "sec" : "с"}</option>
        {/if}
      </select>
      {#if (store.appPrefs.notifications.toast_auto_hide_secs ?? 0) > 0}
        <input
          class="st-num"
          style="width:62px"
          type="number"
          min="1"
          max="3600"
          value={store.appPrefs.notifications.toast_auto_hide_secs ?? 0}
          title={isEn() ? "1–3600 seconds" : "1–3600 секунд"}
          onchange={(e) => {
            const v = Math.max(0, Math.min(3600, Math.round(Number((e.currentTarget as HTMLInputElement).value) || 0)));
            void updateNotifications({ toast_auto_hide_secs: v });
          }}
        />
        <span class="unit">{isEn() ? "s" : "с"}</span>
      {/if}
    </div>
  </div>
</div>

<div class="st-card">
  <div class="card-title">{isEn() ? "Snooze presets (drag to reorder)" : "Режимы временного откладывания (Snooze · перетаскивание)"}</div>
  <div class="st-note">{isEn() ? "Quick reschedule buttons in exact order shown in reminders (up to 6 options)." : "Порядок кнопок быстрого переноса в напоминаниях (до 6 вариантов, без авто-сортировки)."}</div>
  <div class="qa-chips-preview">
    {#each store.appPrefs.notifications.snooze_presets ?? [5, 15, 60, 180] as mins, idx (mins)}
      <span
        class="qa-pill tabular"
        draggable="true"
        role="listitem"
        style={dragOverSnoozeIdx === idx && dragSnoozeIdx !== idx ? "outline: 1.5px solid var(--accent); outline-offset: 1px;" : undefined}
        ondragstart={() => (dragSnoozeIdx = idx)}
        ondragover={(e) => { e.preventDefault(); dragOverSnoozeIdx = idx; }}
        ondragleave={() => { if (dragOverSnoozeIdx === idx) dragOverSnoozeIdx = null; }}
        ondrop={(e) => {
          e.preventDefault();
          if (dragSnoozeIdx !== null) moveSnoozePreset(dragSnoozeIdx, idx);
          dragSnoozeIdx = null;
          dragOverSnoozeIdx = null;
        }}
        ondragend={() => { dragSnoozeIdx = null; dragOverSnoozeIdx = null; }}
      >
        <Icon name="clock" size={13} color="var(--accent-text)" />
        <span>+{formatSnoozeChip(mins)}</span>
        <button type="button" disabled={idx === 0} onclick={() => moveSnoozePreset(idx, idx - 1)} title={isEn() ? "Move left" : "Влево"} style="opacity:{idx === 0 ? 0.3 : 1};font-size:10px;padding:0 2px;">←</button>
        <button type="button" disabled={idx === (store.appPrefs.notifications.snooze_presets?.length ?? 1) - 1} onclick={() => moveSnoozePreset(idx, idx + 1)} title={isEn() ? "Move right" : "Вправо"} style="opacity:{idx === (store.appPrefs.notifications.snooze_presets?.length ?? 1) - 1 ? 0.3 : 1};font-size:10px;padding:0 2px;">→</button>
        {#if (store.appPrefs.notifications.snooze_presets?.length ?? 0) > 1}
          <button type="button" onclick={() => removeSnoozePreset(mins)} title={isEn() ? "Remove preset" : "Убрать пресет"}>
            <Icon name="close" size={11} />
          </button>
        {/if}
      </span>
    {/each}
  </div>
  <div class="btn-row">
    {#each quickSnoozeChoices as ch (ch.mins)}
      <button
        type="button"
        class="btn sm"
        onclick={() => addSnoozePreset(ch.mins)}
        disabled={(store.appPrefs.notifications.snooze_presets ?? []).includes(ch.mins)}
      >
        + {ch.label}
      </button>
    {/each}
  </div>
  <div class="st-ctrl">
    <input
      class="st-num"
      type="number"
      min="1"
      max={customSnoozeUnit === "min" ? 1440 : customSnoozeUnit === "h" ? 168 : customSnoozeUnit === "d" ? 30 : 4}
      bind:value={customSnoozeVal}
    />
    <select class="st-select" bind:value={customSnoozeUnit}>
      <option value="min">{isEn() ? "min" : "мин"}</option>
      <option value="h">{isEn() ? "hours" : "ч"}</option>
      <option value="d">{isEn() ? "days" : "д"}</option>
      <option value="w">{isEn() ? "weeks" : "нед"}</option>
    </select>
    <button
      type="button"
      class="btn sm primary"
      onclick={() => addSnoozePreset(customSnoozeVal * unitMultiplier(customSnoozeUnit))}
    >{isEn() ? "+ Add interval" : "+ Добавить интервал"}</button>
  </div>
</div>

<div class="st-card">
  <div class="card-title">{isEn() ? "Notification content" : "Содержимое уведомления"}</div>
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Show description preview" : "Показывать описание задачи"}</span>
    <input type="checkbox" class="p5-switch" checked={store.appPrefs.notifications.show_description !== false} onchange={(e) => void updateNotifications({ show_description: (e.currentTarget as HTMLInputElement).checked })} />
  </div>
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Show checklist items" : "Показывать пункты чек-листа"}</span>
    <input type="checkbox" class="p5-switch" checked={store.appPrefs.notifications.show_checklist !== false} onchange={(e) => void updateNotifications({ show_checklist: (e.currentTarget as HTMLInputElement).checked })} />
  </div>
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Show subtasks" : "Показывать подзадачи"}</span>
    <input type="checkbox" class="p5-switch" checked={store.appPrefs.notifications.show_subtasks !== false} onchange={(e) => void updateNotifications({ show_subtasks: (e.currentTarget as HTMLInputElement).checked })} />
  </div>
  <div class="card-title" style="margin-top:8px;">
    {isEn() ? "Quick action buttons (up to 3)" : "Быстрые действия уведомления (до 3)"} ({(store.appPrefs.notifications.quick_actions ?? ["complete", "snooze_15m", "snooze_1h"]).length}/3)
  </div>
  <div class="qa-chips-preview">
    {#each NOTIF_ACTION_OPTIONS as na (na.id)}
      {@const checked = (store.appPrefs.notifications.quick_actions ?? ["complete", "snooze_15m", "snooze_1h"]).includes(na.id)}
      <button type="button" class="btn sm" class:primary={checked} onclick={() => toggleNotifQuickAction(na.id)}>
        {checked ? "✓ " : ""}{isEn() ? na.labelEn : na.labelRu}
      </button>
    {/each}
  </div>
</div>

<div class="st-card">
  <div class="tg-head-row">
    <div>
      <div class="card-title" data-setting-id="tg_bot" class:setting-pulse={highlightedSettingId === "tg_bot"}>{isEn() ? "Telegram bot (Pomodoro & reminders)" : "Telegram-бот (Помодоро и напоминания)"}</div>
      <div class="st-note">
        {#if tgPrefs.jedi_inbound_polling_enabled}
          {isEn()
            ? "Outbound + opt-in inbound getUpdates for \"Thanks:\" and Inbox (409 backoff 10m)."
            : "Исходящая отправка + опциональный опрос getUpdates для «Спасибо:» и Входящих (backoff 10м при 409)."}
        {:else}
          {isEn()
            ? "Outbound sending (sendMessage) by default; inbound getUpdates is opt-in below."
            : "По умолчанию только отправка (sendMessage); опрос getUpdates включается вручную ниже."}
        {/if}
      </div>
    </div>
    <label class="st-check">
      <input
        type="checkbox"
        class="p5-switch"
        checked={tgPrefs.enabled}
        onchange={(e) => void onSaveTg({ ...tgPrefs, enabled: (e.currentTarget as HTMLInputElement).checked })}
      />
      <b>{tgPrefs.enabled ? (isEn() ? "Enabled" : "Включён") : (isEn() ? "Disabled" : "Выключен")}</b>
    </label>
  </div>

  <label class="field">
    <span>{isEn() ? "Quick paste (paste Token and Chat ID on one line or separately)" : "Быстрая вставка (вставьте Token и Chat ID одной строкой или по отдельности)"}</span>
    <div class="st-ctrl">
      <input
        type="text"
        style="flex:1"
        value={tgSmartPaste}
        oninput={(e) => handleTgSmartPaste((e.currentTarget as HTMLInputElement).value)}
        placeholder={isEn() ? "123456:ABC... and 987654321" : "123456:ABC... и 987654321"}
      />
      {#if tgLocalDetected && platform.caps.is_desktop}
        <button
          type="button"
          class="btn sm"
          onclick={() => void onSaveTg({ ...tgPrefs, enabled: true, bot_token: tgLocalDetected![0], chat_id: tgLocalDetected![1] })}
        >
          {isEn() ? "Import from PC" : "Подтянуть с ПК"}
        </button>
      {/if}
      <button type="button" class="btn sm" onclick={() => (tgGuideOpen = !tgGuideOpen)}>
        {isEn() ? "How to get?" : "Где взять?"}
      </button>
    </div>
  </label>

  {#if tgGuideOpen}
    <div class="tg-guide">
      {#if isEn()}
        <div>1. Open <b>@BotFather</b> → send <code>/newbot</code> → copy the <b>Bot Token</b>.</div>
        <div>2. Open your new bot and press <b>Start</b> (so it can message you).</div>
        <div>3. Find your numeric ID via <b>@userinfobot</b> (or <b>@getmyid_bot</b>) and paste it into <b>Chat ID</b>.</div>
      {:else}
        <div>1. Откройте <b>@BotFather</b> → команда <code>/newbot</code> → скопируйте <b>Bot Token</b>.</div>
        <div>2. Откройте созданного бота и нажмите <b>Start</b> (чтобы он мог писать вам).</div>
        <div>3. Узнайте свой числовой ID в <b>@userinfobot</b> (или <b>@getmyid_bot</b>) и вставьте в поле <b>Chat ID</b>.</div>
      {/if}
    </div>
  {/if}

  <div class="two-col">
    <label class="field">
      <span>Bot Token</span>
      <div class="st-ctrl">
        <input
          style="flex:1; min-width:0"
          type={tgShowToken ? "text" : "password"}
          value={tgPrefs.bot_token}
          onchange={(e) => void onSaveTg({ ...tgPrefs, bot_token: (e.currentTarget as HTMLInputElement).value.trim() })}
          placeholder="123456:ABC..."
        />
        <button type="button" class="btn sm" onclick={() => (tgShowToken = !tgShowToken)}>
          {tgShowToken ? (isEn() ? "Hide" : "Скрыть") : (isEn() ? "Show" : "Показать")}
        </button>
      </div>
    </label>
    <label class="field">
      <span>Chat ID</span>
      <input
        type="text"
        value={tgPrefs.chat_id}
        onchange={(e) => void onSaveTg({ ...tgPrefs, chat_id: (e.currentTarget as HTMLInputElement).value.trim() })}
        placeholder="987654321"
      />
    </label>
  </div>

  <div class="two-col">
    <label class="field">
      <span>{isEn() ? "Fallback proxy (if direct is blocked)" : "Резервный прокси (если direct заблокирован)"}</span>
      <input
        type="text"
        value={tgPrefs.proxy_fallback_url}
        onchange={(e) => void onSaveTg({ ...tgPrefs, proxy_fallback_url: (e.currentTarget as HTMLInputElement).value.trim() })}
        placeholder={platform.caps.is_desktop ? "http://127.0.0.1:8080" : (isEn() ? "https://proxy.example:8080 (optional)" : "https://proxy.example:8080 (опционально)")}
      />
    </label>
    <div class="field">
      <span>{isEn() ? "Quiet hours (send silently)" : "Тихие часы (отправка без звука)"}</span>
      <div class="st-ctrl">
        <input
          type="checkbox"
          class="p5-switch sm"
          checked={tgPrefs.quiet_hours_enabled}
          onchange={(e) => void onSaveTg({ ...tgPrefs, quiet_hours_enabled: (e.currentTarget as HTMLInputElement).checked })}
        />
        <input
          class="st-num"
          style="width:76px"
          type="text"
          value={tgPrefs.quiet_start}
          onchange={(e) => void onSaveTg({ ...tgPrefs, quiet_start: (e.currentTarget as HTMLInputElement).value.trim() })}
        />
        <span>—</span>
        <input
          class="st-num"
          style="width:76px"
          type="text"
          value={tgPrefs.quiet_end}
          onchange={(e) => void onSaveTg({ ...tgPrefs, quiet_end: (e.currentTarget as HTMLInputElement).value.trim() })}
        />
      </div>
    </div>
  </div>

  <div class="st-subhead">{isEn() ? "Events to send" : "События для отправки"}</div>
  <div class="tg-events-grid">
    {#each tgEventMeta as ev (ev.key)}
      <label class="st-check">
        <input
          type="checkbox"
          class="p5-switch sm"
          checked={tgPrefs.events[ev.key]}
          onchange={(e) =>
            void onSaveTg({
              ...tgPrefs,
              events: { ...tgPrefs.events, [ev.key]: (e.currentTarget as HTMLInputElement).checked },
            })
          }
        />
        <span>{ev.emoji} {ev.label}</span>
      </label>
    {/each}
  </div>

  <div class="st-subhead">{isEn() ? "Daily digests & inbound" : "Ежедневные сводки и ответы"}</div>
  <div class="tg-jedi-grid">
    <div class="st-row">
      <label class="st-check">
        <input
          type="checkbox"
          class="p5-switch sm"
          checked={Boolean(tgPrefs.jedi_morning_anchor_enabled)}
          onchange={(e) => void onSaveTg({ ...tgPrefs, jedi_morning_anchor_enabled: (e.currentTarget as HTMLInputElement).checked })}
        />
        <span>🌱 {isEn() ? "Morning plan (Top-3)" : "Утренний план (Топ-3)"}</span>
      </label>
      <input
        class="st-num"
        style="width:76px"
        type="text"
        value={tgPrefs.jedi_morning_time ?? "08:30"}
        onchange={(e) => void onSaveTg({ ...tgPrefs, jedi_morning_time: (e.currentTarget as HTMLInputElement).value.trim() || "08:30" })}
      />
    </div>
    <div class="st-row">
      <label class="st-check">
        <input
          type="checkbox"
          class="p5-switch sm"
          checked={Boolean(tgPrefs.jedi_evening_crowbar_enabled)}
          onchange={(e) => void onSaveTg({ ...tgPrefs, jedi_evening_crowbar_enabled: (e.currentTarget as HTMLInputElement).checked })}
        />
        <span>🧠 {isEn() ? "Evening brain dump (90s)" : "Вечерняя выгрузка мыслей (90с)"}</span>
      </label>
      <input
        class="st-num"
        style="width:76px"
        type="text"
        value={tgPrefs.jedi_evening_time ?? "21:00"}
        onchange={(e) => void onSaveTg({ ...tgPrefs, jedi_evening_time: (e.currentTarget as HTMLInputElement).value.trim() || "21:00" })}
      />
    </div>
    <div class="st-row">
      <div>
        <label class="st-check">
          <input
            type="checkbox"
            class="p5-switch sm"
            checked={Boolean(tgPrefs.jedi_inbound_polling_enabled)}
            onchange={(e) => void onSaveTg({ ...tgPrefs, jedi_inbound_polling_enabled: (e.currentTarget as HTMLInputElement).checked })}
          />
          <span>📥 {isEn() ? "Inbound replies (opt-in getUpdates)" : "Входящие ответы (opt-in getUpdates)"}</span>
        </label>
        <div class="st-note">
          {isEn()
            ? "\"Thanks: ...\" appends to Diary, other text goes to Inbox. Skips /commands. 10m backoff on HTTP 409 Conflict."
            : "«Спасибо: …» дописывается в Дневник, остальной текст — во Входящие. Команды /… не перехватываются. Пауза 10 мин при 409 Conflict."}
        </div>
      </div>
    </div>
  </div>

  <div class="tg-head-row" style="margin-top:4px">
    <div class="st-subhead" style="margin:0">{isEn() ? "Message format" : "Формат сообщения"}</div>
    <div class="btn-row">
      <button
        type="button"
        class="btn sm"
        class:primary={tgPrefs.format_preset === "concise" && !tgPrefs.per_event_templates}
        onclick={() => void onSaveTg({ ...tgPrefs, format_preset: "concise", per_event_templates: false, template: tgPresetMap.concise })}
      >
        {isEn() ? "Concise" : "Лаконичный"}
      </button>
      <button
        type="button"
        class="btn sm"
        class:primary={tgPrefs.format_preset === "detailed" && !tgPrefs.per_event_templates}
        onclick={() => void onSaveTg({ ...tgPrefs, format_preset: "detailed", per_event_templates: false, template: tgPresetMap.detailed })}
      >
        {isEn() ? "Detailed" : "Подробный"}
      </button>
      <button
        type="button"
        class="btn sm"
        class:primary={tgPrefs.format_preset === "minimal" && !tgPrefs.per_event_templates}
        onclick={() => void onSaveTg({ ...tgPrefs, format_preset: "minimal", per_event_templates: false, template: tgPresetMap.minimal })}
      >
        {isEn() ? "Compact" : "Компактный"}
      </button>
    </div>
  </div>

  <div class="tg-head-row">
    <label class="st-check">
      <input
        type="checkbox"
        class="p5-switch sm"
        checked={tgPrefs.per_event_templates}
        onchange={(e) => void onSaveTg({ ...tgPrefs, per_event_templates: (e.currentTarget as HTMLInputElement).checked })}
      />
      <span>{isEn() ? "Separate template per event" : "Отдельный шаблон для каждого события"}</span>
    </label>
    {#if tgPrefs.per_event_templates}
      <select class="st-select" bind:value={tgActiveEventTab}>
        {#each tgEventMeta as ev (ev.key)}
          <option value={ev.key}>{ev.emoji} {ev.label}</option>
        {/each}
      </select>
    {/if}
  </div>

  <div class="field">
    <textarea
      rows="3"
      bind:this={tgTemplateInput}
      value={tgPrefs.per_event_templates ? (tgPrefs.event_templates[tgActiveEventTab] || tgPrefs.template) : tgPrefs.template}
      onchange={(e) => {
        const val = (e.currentTarget as HTMLTextAreaElement).value;
        if (tgPrefs.per_event_templates) {
          void onSaveTg({ ...tgPrefs, format_preset: "custom", event_templates: { ...tgPrefs.event_templates, [tgActiveEventTab]: val } });
        } else {
          void onSaveTg({ ...tgPrefs, format_preset: "custom", template: val });
        }
      }}
    ></textarea>
  </div>

  <div class="qa-chips-preview">
    {#each tgVarTokens as tok (tok)}
      <button type="button" class="btn sm tabular" onclick={() => insertTgTokenChip(tok)}>{tok}</button>
    {/each}
  </div>

  <div class="tg-preview-bubble">
    <div class="tg-pv-lbl">{isEn() ? "Telegram message preview:" : "Предпросмотр сообщения в Telegram:"}</div>
    <pre class="tg-pv-text">{renderTgPreview()}</pre>
  </div>

  <div class="btn-row" style="align-items:center">
    <button type="button" class="btn primary" disabled={tgTesting} onclick={() => void runTgTest()}>
      {tgTesting ? (isEn() ? "Sending..." : "Отправка...") : (isEn() ? "Send Telegram test" : "Отправить тест в Telegram")}
    </button>
    {#if tgTestResult}
      <span class={tgTestResult.ok ? "st-note" : "conn-err"}>
        {tgTestResult.ok
          ? (isEn() ? `✓ Delivered (${tgTestResult.route})` : `✓ Доставлено (${tgTestResult.route})`)
          : `✗ ${tgTestResult.error ?? (isEn() ? "Error" : "Ошибка")}`}
      </span>
    {/if}
  </div>
</div>

<style>
  .perm-pills-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .perm-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 9px;
    border-radius: 999px;
    font-size: var(--fs-xs);
    background: var(--bg-interactive);
    border: 1px solid var(--border-default);
    color: var(--ink-secondary);
  }
  .perm-pill.ok {
    background: rgba(34, 197, 94, 0.14);
    border-color: rgba(34, 197, 94, 0.36);
    color: var(--ok);
  }
  .perm-pill.warn {
    background: rgba(229, 169, 76, 0.14);
    border-color: rgba(229, 169, 76, 0.4);
    color: var(--warn);
  }
  .perm-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
  }
  .tg-head-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }
  .tg-guide {
    background: var(--bg-void);
    border: 1px solid var(--accent-border);
    border-radius: 8px;
    padding: 8px 10px;
    font-size: var(--fs-xs);
    color: var(--ink-secondary);
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .tg-events-grid {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 6px 12px;
  }
  .tg-jedi-grid {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 6px 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 8px;
  }
  .tg-preview-bubble {
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-left: 3px solid var(--accent-border);
    border-radius: 8px;
    padding: 8px 10px;
  }
  .tg-pv-lbl {
    font-size: 10.5px;
    color: var(--ink-muted);
    margin-bottom: 4px;
  }
  .tg-pv-text {
    margin: 0;
    font-family: var(--font-sans, inherit);
    font-size: var(--fs-sm);
    color: var(--ink-primary);
    white-space: pre-wrap;
    line-height: 1.4;
  }
  :global(html.is-mobile-ui) .tg-events-grid {
    grid-template-columns: 1fr;
  }
  :global(html.is-mobile-ui) .sound-row {
    flex-direction: column;
    align-items: stretch;
    gap: 6px;
  }
  :global(html.is-mobile-ui) .sound-row > .sound-ctrl {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    align-items: center;
    gap: 6px;
    width: 100%;
    flex: 0 0 auto !important;
  }
  :global(html.is-mobile-ui) .sound-ctrl .st-select {
    width: 100%;
    min-width: 0;
  }
</style>
