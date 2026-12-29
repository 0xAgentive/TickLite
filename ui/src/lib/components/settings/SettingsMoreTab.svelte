<script lang="ts">
  import {
    api,
    defaultAppPrefs,
    type AppPrefsDto,
    type JediMigrationHintDto,
    type MobileShortcutId,
    type MobileSwipeActionId,
  } from "../../api";
  import { isEn, t } from "../../i18n.svelte";
  import { platform } from "../../platform.svelte";
  import { popoverScope } from "../../popover.svelte";
  import { store } from "../../store.svelte";
  import { triggerHaptic } from "../../haptics";
  import Icon from "../Icon.svelte";

  interface TickLiteAndroidBridge {
    setQuickBallEnabled?: (enabled: boolean) => string;
    setQuickBallOpacity?: (percent: number) => number;
    isQuickBallRunning?: () => boolean;
    getAndroidPermissionsStatus?: () => string;
    openOverlayPermissionSettings?: () => void;
  }

  interface Props {
    highlightedSettingId: string | null;
    defaultListOpen?: boolean;
    onPopoverDismissed?: () => void;
    onBusyMsg: (msg: string | null) => void;
  }

  let {
    highlightedSettingId,
    defaultListOpen = $bindable(false),
    onPopoverDismissed,
    onBusyMsg,
  }: Props = $props();

  let defaultListSearch = $state("");
  let remPresetNum = $state(15);
  let remPresetUnit = $state<"M" | "H" | "D">("M");
  let appLockPinDraft = $state("");
  let appLockMsg = $state<string | null>(null);

  let tplTitle = $state("");
  let tplContent = $state("");
  let tplPriority = $state("medium");
  let tplTagsStr = $state("");
  let tplChkStr = $state("");
  let tplFormOpen = $state(false);

  let quickBallRunning = $state<boolean | null>(null);
  let canDrawOverlays = $state<boolean | null>(null);
  let quickBallOpacityDraft = $state<number>(store.appPrefs.mobile_quick_ball_opacity ?? 85);
  let jediMigrationHint = $state<JediMigrationHintDto | null>(null);
  let jediBusy = $state(false);

  $effect(() => {
    if (store.appPrefs.jedi_migration_prompt_dismissed) {
      jediMigrationHint = null;
      return;
    }
    void api.detectJediMigrationHint().then((hint) => {
      jediMigrationHint = hint.has_suggestions ? hint : null;
    }).catch((err) => {
      console.warn("[jedi] detectJediMigrationHint failed:", err);
    });
  });

  async function installJediTemplatesNow() {
    jediBusy = true;
    try {
      const lang = store.appPrefs.language === "en" ? "en" : "ru";
      const n = await api.installJediTemplates(lang);
      await store.refreshTemplates();
      store.showToast(t("jediTemplatesInstalled").replace("{n}", String(n)));
    } catch (err) {
      store.showToast(String(err));
    } finally {
      jediBusy = false;
    }
  }

  async function applyJediMigrationNow() {
    jediBusy = true;
    try {
      const res = await api.applyJediMigrationHint(true, true);
      await store.saveAppPrefs({ jedi_migration_prompt_dismissed: true });
      jediMigrationHint = null;
      await store.notifyMutated({ sync: true, invalidate: true, sidebar: true });
      store.showToast(
        isEn()
          ? `Updated ${res.updated_lists} list(s), ${res.updated_items} task(s)`
          : `Обновлено списков: ${res.updated_lists}, задач: ${res.updated_items}`,
      );
    } catch (err) {
      store.showToast(String(err));
    } finally {
      jediBusy = false;
    }
  }

  $effect(() => {
    quickBallOpacityDraft = store.appPrefs.mobile_quick_ball_opacity ?? 85;
  });

  function previewQuickBallOpacity(pct: number) {
    const clamped = Math.max(20, Math.min(100, Math.round(pct)));
    quickBallOpacityDraft = clamped;
    try {
      getBridge()?.setQuickBallOpacity?.(clamped);
    } catch {
      // ignore outside Android WebView
    }
  }

  function commitQuickBallOpacity(pct: number) {
    const clamped = Math.max(20, Math.min(100, Math.round(pct)));
    quickBallOpacityDraft = clamped;
    void store.saveAppPrefs({ mobile_quick_ball_opacity: clamped });
  }

  let defaultListCur = $derived(
    (store.sidebar?.lists ?? []).find((l) => l.uid === store.appPrefs.defaults.default_list_uid) ?? null,
  );

  function getBridge(): TickLiteAndroidBridge | undefined {
    if (typeof window === "undefined") return undefined;
    return (window as unknown as { TickLiteAndroid?: TickLiteAndroidBridge }).TickLiteAndroid;
  }

  function refreshQuickBallStatus() {
    if (!platform.caps.is_mobile) return;
    try {
      const br = getBridge();
      if (typeof br?.isQuickBallRunning === "function") {
        quickBallRunning = Boolean(br.isQuickBallRunning());
      }
      const rawPerms = br?.getAndroidPermissionsStatus?.();
      if (rawPerms) {
        const parsed = JSON.parse(rawPerms) as { canDrawOverlays?: boolean };
        canDrawOverlays = Boolean(parsed.canDrawOverlays);
      }
    } catch {
      // ignore outside Android WebView
    }
  }

  $effect(() => {
    if (!platform.caps.is_mobile) return;
    refreshQuickBallStatus();
    const onFocus = () => refreshQuickBallStatus();
    const onVis = () => {
      if (document.visibilityState === "visible") refreshQuickBallStatus();
    };
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVis);
    return () => {
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVis);
    };
  });

  const SWIPE_ACTION_OPTIONS: { id: MobileSwipeActionId; labelRu: string; labelEn: string }[] = [
    { id: "none", labelRu: "Не включено", labelEn: "Disabled" },
    { id: "due", labelRu: "Срок исполнения", labelEn: "Due date" },
    { id: "tags", labelRu: "Добавить тег", labelEn: "Tags" },
    { id: "move", labelRu: "Переместить в", labelEn: "Move to list" },
    { id: "priority", labelRu: "Приоритет", labelEn: "Priority" },
    { id: "complete", labelRu: "Завершить", labelEn: "Complete" },
    { id: "pin", labelRu: "Закрепить", labelEn: "Pin" },
    { id: "focus", labelRu: "Фокус", labelEn: "Focus" },
    { id: "subtask", labelRu: "Подзадача", labelEn: "Subtask" },
    { id: "cancel", labelRu: "Не буду делать", labelEn: "Won't Do" },
    { id: "duplicate", labelRu: "Дублировать", labelEn: "Duplicate" },
    { id: "delete", labelRu: "Удалить", labelEn: "Delete" },
  ];

  const SHORTCUT_OPTIONS: { id: MobileShortcutId; labelRu: string; labelEn: string; icon: string }[] = [
    { id: "quick_add", labelRu: "Новая задача", labelEn: "New Task", icon: "plus" },
    { id: "today", labelRu: "Сегодня", labelEn: "Today", icon: "sun" },
    { id: "tomorrow", labelRu: "Завтра", labelEn: "Tomorrow", icon: "sunrise" },
    { id: "next7", labelRu: "Следующие 7 дней", labelEn: "Next 7 Days", icon: "calendar-week" },
    { id: "inbox", labelRu: "Входящие", labelEn: "Inbox", icon: "inbox" },
    { id: "all", labelRu: "Все задачи", labelEn: "All Tasks", icon: "layers" },
    { id: "focus", labelRu: "Фокус", labelEn: "Focus", icon: "pomodoro" },
    { id: "search", labelRu: "Поиск", labelEn: "Search", icon: "search" },
  ];

  function updateSwipeSlot(side: "left" | "right", idx: number, val: MobileSwipeActionId) {
    const cur = store.appPrefs.mobile_swipes ?? { left: ["tags", "none", "move"], right: ["due", "delete"] };
    const nextSide = [...cur[side]];
    nextSide[idx] = val;
    void store.saveAppPrefs({ mobile_swipes: { ...cur, [side]: nextSide } });
  }

  function toggleMobileShortcut(id: MobileShortcutId) {
    const cur = store.appPrefs.mobile_shortcuts ?? ["quick_add", "today", "focus", "search"];
    if (cur.includes(id)) {
      if (cur.length <= 1) return;
      void store.saveAppPrefs({ mobile_shortcuts: cur.filter((x) => x !== id) });
    } else if (cur.length < 4) {
      void store.saveAppPrefs({ mobile_shortcuts: [...cur, id] });
    } else {
      store.showToast(isEn() ? "Up to 4 launcher shortcuts allowed" : "Можно выбрать не более 4 ярлыков");
    }
  }

  function toggleQuickBall(enabled: boolean) {
    try {
      const br = getBridge();
      if (typeof br?.setQuickBallEnabled === "function") {
        const res = br.setQuickBallEnabled(enabled);
        refreshQuickBallStatus();
        if (res === "permission_required") {
          store.showToast(isEn() ? "Grant overlay permission, then enable again" : "Выдайте разрешение «Поверх других окон», затем включите снова");
          void store.saveAppPrefs({ mobile_quick_ball: false });
          return;
        }
        if (res === "error") {
          store.showToast(isEn() ? "Failed to start Quick Ball" : "Не удалось запустить Быстрый мяч");
          void store.saveAppPrefs({ mobile_quick_ball: false });
          return;
        }
      }
    } catch {
      // ignore outside Android WebView
    }
    void store.saveAppPrefs({ mobile_quick_ball: enabled });
  }

  function updateSmartRecog(patch: Partial<AppPrefsDto["smart_recognition"]>) {
    void store.saveAppPrefs({
      smart_recognition: { ...store.appPrefs.smart_recognition, ...patch },
    });
  }

  function updateDefaults(patch: Partial<AppPrefsDto["defaults"]>) {
    void store.saveAppPrefs({
      defaults: {
        ...store.appPrefs.defaults,
        ...patch,
      },
    });
  }

  function resetDefaultsSection() {
    void store.saveAppPrefs({
      defaults: { ...defaultAppPrefs().defaults },
    });
    store.showToast(isEn() ? "Defaults reset" : "Значения по умолчанию сброшены");
  }

  function formatReminderPresetLabel(preset: string): string {
    const clean = preset.trim().replace(/^TRIGGER:/, "");
    const m = clean.match(/^(-)?P(?:(\d+)W)?(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+)S)?)?$/);
    if (!m) return clean;
    const neg = Boolean(m[1]);
    const weeks = Number(m[2] || 0);
    const days = Number(m[3] || 0) + weeks * 7;
    const hours = Number(m[4] || 0);
    const mins = Number(m[5] || 0);
    const secs = Number(m[6] || 0);
    const totalSecs = days * 86_400 + hours * 3_600 + mins * 60 + secs;
    if (totalSecs === 0) return t("onTime");
    const pad = (n: number) => String(n).padStart(2, "0");
    if (!neg && days === 0 && (hours > 0 || mins > 0)) {
      return isEn() ? `At ${pad(hours)}:${pad(mins)}` : `В ${pad(hours)}:${pad(mins)}`;
    }
    if (neg && hours === 0 && mins === 0 && secs === 0 && days > 0) {
      return isEn() ? `${days}d before` : `За ${days} д`;
    }
    if (neg && days === 0 && mins === 0 && secs === 0 && hours > 0) {
      return isEn() ? `${hours}h before` : `За ${hours} ч`;
    }
    if (neg && days === 0 && hours === 0 && secs === 0 && mins > 0) {
      return isEn() ? `${mins}m before` : `За ${mins} мин`;
    }
    const parts: string[] = [];
    if (days > 0) parts.push(isEn() ? `${days}d` : `${days} д.`);
    if (hours > 0) parts.push(isEn() ? `${hours}h` : `${hours} ч`);
    if (mins > 0) parts.push(isEn() ? `${mins}m` : `${mins} мин`);
    if (parts.length === 0 && secs > 0) parts.push(isEn() ? `${secs}s` : `${secs} с`);
    return neg ? (isEn() ? `${parts.join(" ")} before` : `За ${parts.join(" ")}`) : parts.join(" ");
  }

  function addCustomReminderPreset() {
    const val = Math.max(0, Math.min(365, Math.round(Number(remPresetNum) || 0)));
    const token = val === 0 ? "PT0S" : remPresetUnit === "D" ? `-P${val}D` : `-PT${val}${remPresetUnit}`;
    const cur = store.appPrefs.defaults.reminder_presets ?? ["PT0S", "-PT10M", "-PT30M", "-PT1H", "-P1D", "-P2D", "-P7D"];
    if (cur.includes(token)) return;
    updateDefaults({ reminder_presets: [...cur, token] });
  }

  function removeCustomReminderPreset(token: string) {
    const cur = store.appPrefs.defaults.reminder_presets ?? ["PT0S", "-PT10M", "-PT30M", "-PT1H", "-P1D", "-P2D", "-P7D"];
    const next = cur.filter((x) => x !== token);
    if (next.length === 0) return;
    updateDefaults({ reminder_presets: next });
  }

  async function saveNewAppLockPin(e?: Event) {
    e?.preventDefault();
    appLockMsg = null;
    const clean = appLockPinDraft.trim();
    if (clean.length < 3) {
      appLockMsg = isEn() ? "Enter at least 3 characters for PIN/password" : "Введите минимум 3 символа для PIN/пароля";
      return;
    }
    const ok = await api.setAppLockPin(clean);
    store.hasAppLockPin = ok;
    await store.saveAppPrefs({ app_lock_enabled: ok });
    appLockPinDraft = "";
    appLockMsg = platform.caps.is_desktop
      ? (isEn() ? "Unlock password saved (Ctrl+Alt+L)" : "Пароль разблокировки сохранён (Ctrl+Alt+L)")
      : (isEn() ? "Unlock PIN saved" : "PIN-код разблокировки сохранён");
  }

  async function removeAppLockPin() {
    appLockMsg = null;
    await api.setAppLockPin("");
    store.hasAppLockPin = false;
    store.appLocked = false;
    await store.saveAppPrefs({ app_lock_enabled: false });
    appLockMsg = isEn() ? "Password protection disabled" : "Защита паролем отключена";
  }

  async function saveNewTemplate(e: Event) {
    e.preventDefault();
    if (!tplTitle.trim()) return;
    await api.saveTaskTemplate({
      title: tplTitle.trim(),
      content: tplContent.trim() || null,
      priority: tplPriority,
      tags: tplTagsStr.split(",").map((s) => s.trim()).filter(Boolean),
      checklist: tplChkStr.split("\n").map((s) => s.trim()).filter(Boolean),
    });
    tplTitle = "";
    tplContent = "";
    tplTagsStr = "";
    tplChkStr = "";
    tplFormOpen = false;
    await store.refreshTemplates();
    onBusyMsg(isEn() ? "Task template saved" : "Шаблон задачи сохранён");
  }
</script>

{#if platform.caps.is_mobile}
  <div class="st-subhead" data-setting-id="mobile_gestures" class:setting-pulse={highlightedSettingId === "mobile_gestures"}>{isEn() ? "Swipe Gestures" : "Жесты (свайпы задач)"}</div>
  <div class="st-card">
    <div class="st-note">{isEn() ? "Configure quick actions revealed when swiping left or right on a task." : "Настройте быстрые действия при свайпе задачи влево и вправо."}</div>
    <div class="card-title">{isEn() ? "Swipe Left" : "Свайп влево"}</div>
    {#each [isEn() ? "Left" : "Влево", isEn() ? "Center" : "Центр", isEn() ? "Right" : "Справа"] as slotLbl, si}
      <div class="st-row">
        <span class="st-row-lbl">{slotLbl}</span>
        <select
          class="st-select"
          value={store.appPrefs.mobile_swipes?.left?.[si] ?? "none"}
          onchange={(e) => updateSwipeSlot("left", si, (e.currentTarget as HTMLSelectElement).value as MobileSwipeActionId)}
        >
          {#each SWIPE_ACTION_OPTIONS as opt (opt.id)}
            <option value={opt.id}>{isEn() ? opt.labelEn : opt.labelRu}</option>
          {/each}
        </select>
      </div>
    {/each}
    <div class="card-title" style="margin-top:8px;">{isEn() ? "Swipe Right" : "Свайп вправо"}</div>
    {#each [isEn() ? "Left" : "Влево", isEn() ? "Right" : "Справа"] as slotLbl, si}
      <div class="st-row">
        <span class="st-row-lbl">{slotLbl}</span>
        <select
          class="st-select"
          value={store.appPrefs.mobile_swipes?.right?.[si] ?? "none"}
          onchange={(e) => updateSwipeSlot("right", si, (e.currentTarget as HTMLSelectElement).value as MobileSwipeActionId)}
        >
          {#each SWIPE_ACTION_OPTIONS as opt (opt.id)}
            <option value={opt.id}>{isEn() ? opt.labelEn : opt.labelRu}</option>
          {/each}
        </select>
      </div>
    {/each}
    <div class="btn-row end">
      <button
        type="button"
        class="btn sm"
        onclick={() => void store.saveAppPrefs({ mobile_swipes: { left: ["tags", "none", "move"], right: ["due", "delete"] } })}
      >
        {isEn() ? "Reset gestures" : "Сбросить настройки"}
      </button>
    </div>
  </div>

  <div class="st-subhead" data-setting-id="mobile_quick_add_cfg" class:setting-pulse={highlightedSettingId === "mobile_quick_add_cfg"}>{isEn() ? "Quick Add" : "Быстрое добавление задач"}</div>
  <div class="st-group">
    <div class="st-row">
      <div>
        <div class="st-row-lbl">{isEn() ? "Quick Add button (+)" : "Быстрое добавление (+)"}</div>
        <div class="st-note">{isEn() ? "Floating + button inside task list." : "Плавающая кнопка «+» в списке задач."}</div>
      </div>
      <input type="checkbox" class="p5-switch" checked={store.appPrefs.mobile_quick_add_bar !== false} onchange={(e) => void store.saveAppPrefs({ mobile_quick_add_bar: (e.currentTarget as HTMLInputElement).checked })} />
    </div>
    <div class="st-row">
      <div>
        <div class="st-row-lbl">{isEn() ? "Ongoing status-bar notification" : "Строка состояния (уведомление быстрого ввода)"}</div>
        <div class="st-note">{isEn() ? "Persistent quick-add shortcut in Android notification shade." : "Постоянная строка быстрого добавления в шторке Android."}</div>
      </div>
      <input type="checkbox" class="p5-switch" checked={Boolean(store.appPrefs.mobile_ongoing_notif)} onchange={(e) => void store.saveAppPrefs({ mobile_ongoing_notif: (e.currentTarget as HTMLInputElement).checked })} />
    </div>
    <div class="st-row">
      <div>
        <div class="st-row-lbl">
          {isEn() ? "Quick Ball (overlay bubble)" : "Быстрый мяч (поверх экрана)"}
          {#if quickBallRunning !== null}
            <span class="qb-pill" class:ok={quickBallRunning}>
              {quickBallRunning ? (isEn() ? "Active" : "Активен") : (isEn() ? "Stopped" : "Остановлен")}
            </span>
          {/if}
        </div>
        <div class="st-note">
          {isEn() ? "Draggable + bubble on desktop / other apps." : "Плавающий значок «+» поверх рабочего стола и приложений."}
          {#if canDrawOverlays === false}
            <div style="margin-top:6px; display:flex; align-items:center; flex-wrap:wrap; gap:8px;">
              <span style="color:var(--warn);">{isEn() ? "Overlay permission required" : "Нужно разрешение «Поверх окон»"}</span>
              <button
                type="button"
                class="btn sm"
                onclick={() => {
                  const br = (window as unknown as { TickLiteAndroid?: TickLiteAndroidBridge }).TickLiteAndroid;
                  if (typeof br?.openOverlayPermissionSettings === "function") {
                    br.openOverlayPermissionSettings();
                  } else {
                    toggleQuickBall(true);
                  }
                }}
              >
                {isEn() ? "Grant permission" : "Выдать разрешение"}
              </button>
            </div>
          {/if}
        </div>
      </div>
      <input type="checkbox" class="p5-switch" checked={Boolean(store.appPrefs.mobile_quick_ball)} onchange={(e) => toggleQuickBall((e.currentTarget as HTMLInputElement).checked)} />
    </div>
    <div class="st-row">
      <div>
        <div class="st-row-lbl">{isEn() ? "Quick Ball opacity" : "Прозрачность Быстрого мяча"}</div>
        <div class="st-note">{isEn() ? "Applied live to the floating bubble (drag down to trash to hide)." : "Применяется мгновенно (перетащите вниз в корзину, чтобы скрыть)."}</div>
      </div>
      <div class="st-ctrl qb-opacity-ctrl">
        <input
          type="range"
          min="20"
          max="100"
          step="5"
          value={quickBallOpacityDraft}
          oninput={(e) => previewQuickBallOpacity(Number((e.currentTarget as HTMLInputElement).value))}
          onchange={(e) => commitQuickBallOpacity(Number((e.currentTarget as HTMLInputElement).value))}
        />
        <span class="qb-pct tabular">{quickBallOpacityDraft}%</span>
      </div>
    </div>
    <div class="st-row">
      <div>
        <div class="st-row-lbl">{isEn() ? "Text selection menu" : "Меню выбора текста"}</div>
        <div class="st-note">{isEn() ? "Show TickLite in Android text selection actions." : "Показывать TickLite в меню выделенного текста Android."}</div>
      </div>
      <input type="checkbox" class="p5-switch" checked={store.appPrefs.mobile_process_text !== false} onchange={(e) => void store.saveAppPrefs({ mobile_process_text: (e.currentTarget as HTMLInputElement).checked })} />
    </div>
  </div>

  <div class="st-subhead" data-setting-id="mobile_shortcuts_cfg" class:setting-pulse={highlightedSettingId === "mobile_shortcuts_cfg"}>
    {isEn() ? "App Icon Shortcuts" : "Ярлыки иконки приложения"} ({(store.appPrefs.mobile_shortcuts ?? ["quick_add", "today", "focus", "search"]).length}/4)
  </div>
  <div class="st-card">
    <div class="st-note">{isEn() ? "Long press the app icon for quick actions (up to 4)." : "Длинное нажатие на значок приложения (не более 4 опций)."}</div>
    <div class="shortcut-pick-grid">
      {#each SHORTCUT_OPTIONS as sc (sc.id)}
        {@const active = (store.appPrefs.mobile_shortcuts ?? ["quick_add", "today", "focus", "search"]).includes(sc.id)}
        <button type="button" class="sc-opt-btn" class:active onclick={() => toggleMobileShortcut(sc.id)}>
          <span class="sc-opt-left">
            <Icon name={sc.icon} size={15} color={active ? "var(--accent-text)" : "currentColor"} />
            <span>{isEn() ? sc.labelEn : sc.labelRu}</span>
          </span>
          {#if active}<Icon name="check" size={14} color="var(--accent-text)" />{/if}
        </button>
      {/each}
    </div>
  </div>
{/if}

<div class="st-subhead" data-setting-id="jedi_edition" class:setting-pulse={highlightedSettingId === "jedi_edition"}>{t("jediEdition")}</div>
<div class="st-group">
  <div class="st-row">
    <div>
      <div class="st-row-lbl">{t("jediEdition")}</div>
      <div class="st-note">
        {isEn()
          ? "Calm focus screen, Top-3 priorities, Practice Diary, and low-noise stats."
          : "Спокойный экран «Сегодня», 1–3 главных дела, Дневник практик и статистика без шума."}
      </div>
      <div class="st-note" style="margin-top:3px;color:var(--accent-text);">{t("jediUnifiedDbNote")}</div>
    </div>
    <select
      class="st-select"
      disabled={store.jediSwitching}
      value={store.appPrefs.jedi_mode ?? "off"}
      onchange={(e) => {
        const mode = (e.currentTarget as HTMLSelectElement).value as "off" | "calm_start" | "full" | "custom";
        void store.applyJediPreset(mode);
      }}
    >
      <option value="off">{t("jediModeOff")}</option>
      <option value="calm_start">{t("jediModeCalm")}</option>
      <option value="full">{t("jediModeFull")}</option>
      <option value="custom">{t("jediModeCustom")}</option>
    </select>
  </div>

  {#if (store.appPrefs.jedi_mode ?? "off") !== "off"}
    <div class="st-row">
      <span class="st-row-lbl">{t("jediSetupWizardBtn")}</span>
      <button type="button" class="btn sm primary" onclick={() => { store.settingsModalOpen = false; store.jediOnboardingOpen = true; }}>
        {isEn() ? "Open wizard" : "Запустить"}
      </button>
    </div>
    <div class="st-row">
      <span class="st-row-lbl">{isEn() ? "Focus Today limit" : "Лимит «Главных на сегодня»"}</span>
      <input
        class="st-num"
        type="number"
        min="1"
        max="10"
        value={store.appPrefs.jedi_must_today_limit ?? 3}
        onchange={(e) => void store.saveAppPrefs({ jedi_must_today_limit: Math.max(1, Math.min(10, Number((e.currentTarget as HTMLInputElement).value) || 3)) })}
      />
    </div>
    <div class="st-row">
      <span class="st-row-lbl">{isEn() ? "Hide project parents in Today" : "Скрывать родителя-проект в «Сегодня»"}</span>
      <input
        type="checkbox"
        class="p5-switch"
        checked={store.appPrefs.jedi_hide_parents_in_monkey_view !== false}
        onchange={(e) => void store.saveAppPrefs({ jedi_hide_parents_in_monkey_view: (e.currentTarget as HTMLInputElement).checked })}
      />
    </div>
    <div class="st-row">
      <span class="st-row-lbl">{isEn() ? "Zero-Badge sidebar counts" : "Скрывать лишние счётчики в сайдбаре"}</span>
      <input
        type="checkbox"
        class="p5-switch"
        checked={store.appPrefs.jedi_hide_sidebar_counts !== false}
        onchange={(e) => void store.saveAppPrefs({ jedi_hide_sidebar_counts: (e.currentTarget as HTMLInputElement).checked })}
      />
    </div>
    <div class="st-row">
      <span class="st-row-lbl">{t("jediVacationMode")}</span>
      <input
        type="checkbox"
        class="p5-switch"
        checked={Boolean(store.appPrefs.jedi_vacation_mode)}
        onchange={async (e) => {
          await store.saveAppPrefs({ jedi_vacation_mode: (e.currentTarget as HTMLInputElement).checked });
          await store.refreshJediState();
          await store.refreshAfterMutation(store.selectedUid, false, true);
        }}
      />
    </div>
    <div class="st-row">
      <div>
        <div class="st-row-lbl">{t("jediQuietAlarms")}</div>
        <div class="st-note">
          {isEn()
            ? "Play alarms only for timed meetings (all-day tasks stay quiet)."
            : "Будильники и уведомления только для встреч со временем (весь день — тихо)."}
        </div>
      </div>
      <input
        type="checkbox"
        class="p5-switch"
        checked={store.appPrefs.jedi_quiet_alarms !== false}
        onchange={(e) => void store.saveAppPrefs({ jedi_quiet_alarms: (e.currentTarget as HTMLInputElement).checked })}
      />
    </div>
    <div class="st-row">
      <span class="st-row-lbl">{isEn() ? "Hide achievement score in Statistics" : "Скрывать «Очки достижений» в Статистике"}</span>
      <input
        type="checkbox"
        class="p5-switch"
        checked={store.appPrefs.jedi_hide_achievement_score !== false}
        onchange={(e) => void store.saveAppPrefs({ jedi_hide_achievement_score: (e.currentTarget as HTMLInputElement).checked })}
      />
    </div>
    <div class="st-row">
      <span class="st-row-lbl">{t("jediInstallTemplates")}</span>
      <button type="button" class="btn sm" disabled={jediBusy} onclick={() => void installJediTemplatesNow()}>
        {t("create")}
      </button>
    </div>
    <div class="st-subhead" data-setting-id="jedi_rituals" class:setting-pulse={highlightedSettingId === "jedi_rituals"} style="margin-top:8px;">
      {isEn() ? "Daily Rhythm notifications" : "Уведомления о «Ритме дня»"}
    </div>
    <div class="st-card" style="padding:4px 12px;">
      <div class="st-row">
        <div style="display:flex;align-items:flex-start;gap:10px;min-width:0;">
          <span style="color:var(--accent-text);margin-top:2px;flex-shrink:0;"><Icon name="sun" size={15} /></span>
          <div style="min-width:0;">
            <div class="st-row-lbl">{isEn() ? "Morning start (2 min)" : "Утренний старт (2 мин)"}</div>
            <div class="st-note">{isEn() ? "Check energy and pick 1–3 priorities." : "Отметить силы и выбрать 1–3 главных дела."}</div>
          </div>
        </div>
        <div style="display:flex;align-items:center;gap:8px;flex-shrink:0;">
          <input
            class="st-num tabular"
            style="width:68px;padding:3px 6px;text-align:center;"
            type="text"
            inputmode="numeric"
            maxlength="5"
            placeholder="09:00"
            aria-label={isEn() ? "Morning time (24h HH:MM)" : "Утреннее время (ЧЧ:ММ)"}
            value={store.appPrefs.jedi_ritual_morning_time ?? "09:00"}
            onchange={(e) => {
              const raw = (e.currentTarget as HTMLInputElement).value.trim();
              const ok = /^([01]\d|2[0-3]):[0-5]\d$/.test(raw);
              void store.saveAppPrefs({ jedi_ritual_morning_time: ok ? raw : "09:00" });
            }}
          />
          <input
            type="checkbox"
            class="p5-switch sm"
            checked={Boolean(store.appPrefs.jedi_ritual_morning_ping_enabled)}
            onchange={(e) => void store.saveAppPrefs({ jedi_ritual_morning_ping_enabled: (e.currentTarget as HTMLInputElement).checked })}
          />
        </div>
      </div>
      <div class="st-row">
        <div style="display:flex;align-items:flex-start;gap:10px;min-width:0;">
          <span style="color:var(--accent-text);margin-top:2px;flex-shrink:0;"><Icon name="moon" size={15} /></span>
          <div style="min-width:0;">
            <div class="st-row-lbl">{isEn() ? "Evening wrap-up (3 min)" : "Вечернее закрытие (3 мин)"}</div>
            <div class="st-note">{isEn() ? "Unload thoughts and review what you finished." : "Выгрузить мысли и отметить сделанное за день."}</div>
          </div>
        </div>
        <div style="display:flex;align-items:center;gap:8px;flex-shrink:0;">
          <input
            class="st-num tabular"
            style="width:68px;padding:3px 6px;text-align:center;"
            type="text"
            inputmode="numeric"
            maxlength="5"
            placeholder="20:30"
            aria-label={isEn() ? "Evening time (24h HH:MM)" : "Вечернее время (ЧЧ:ММ)"}
            value={store.appPrefs.jedi_ritual_evening_time ?? "20:30"}
            onchange={(e) => {
              const raw = (e.currentTarget as HTMLInputElement).value.trim();
              const ok = /^([01]\d|2[0-3]):[0-5]\d$/.test(raw);
              void store.saveAppPrefs({ jedi_ritual_evening_time: ok ? raw : "20:30" });
            }}
          />
          <input
            type="checkbox"
            class="p5-switch sm"
            checked={Boolean(store.appPrefs.jedi_ritual_evening_ping_enabled)}
            onchange={(e) => void store.saveAppPrefs({ jedi_ritual_evening_ping_enabled: (e.currentTarget as HTMLInputElement).checked })}
          />
        </div>
      </div>
      <div class="st-row">
        <div style="display:flex;align-items:flex-start;gap:10px;min-width:0;">
          <span style="color:var(--accent-text);margin-top:2px;flex-shrink:0;"><Icon name="calendar" size={15} /></span>
          <div style="min-width:0;">
            <div class="st-row-lbl">{isEn() ? "Weekly review (15 min)" : "Обзор недели (15 мин)"}</div>
            <div class="st-note">{isEn() ? "Clear Inbox and check active projects once a week." : "Разобрать Входящие и проекты раз в неделю."}</div>
          </div>
        </div>
        <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;justify-content:flex-end;flex-shrink:0;">
          <select
            class="st-select"
            style="min-width:64px;"
            value={String(store.appPrefs.jedi_ritual_weekly_day ?? 0)}
            onchange={(e) => void store.saveAppPrefs({ jedi_ritual_weekly_day: Number((e.currentTarget as HTMLSelectElement).value) || 0 })}
          >
            <option value="0">{isEn() ? "Sun" : "Вс"}</option>
            <option value="1">{isEn() ? "Mon" : "Пн"}</option>
            <option value="2">{isEn() ? "Tue" : "Вт"}</option>
            <option value="3">{isEn() ? "Wed" : "Ср"}</option>
            <option value="4">{isEn() ? "Thu" : "Чт"}</option>
            <option value="5">{isEn() ? "Fri" : "Пт"}</option>
            <option value="6">{isEn() ? "Sat" : "Сб"}</option>
          </select>
          <input
            class="st-num tabular"
            style="width:68px;padding:3px 6px;text-align:center;"
            type="text"
            inputmode="numeric"
            maxlength="5"
            placeholder="19:00"
            aria-label={isEn() ? "Weekly review time (24h HH:MM)" : "Время обзора недели (ЧЧ:ММ)"}
            value={store.appPrefs.jedi_ritual_weekly_time ?? "19:00"}
            onchange={(e) => {
              const raw = (e.currentTarget as HTMLInputElement).value.trim();
              const ok = /^([01]\d|2[0-3]):[0-5]\d$/.test(raw);
              void store.saveAppPrefs({ jedi_ritual_weekly_time: ok ? raw : "19:00" });
            }}
          />
          <input
            type="checkbox"
            class="p5-switch sm"
            checked={Boolean(store.appPrefs.jedi_ritual_weekly_ping_enabled)}
            onchange={(e) => void store.saveAppPrefs({ jedi_ritual_weekly_ping_enabled: (e.currentTarget as HTMLInputElement).checked })}
          />
        </div>
      </div>
    </div>
  {/if}
</div>

{#if jediMigrationHint && (store.appPrefs.jedi_mode ?? "off") !== "off" && !store.appPrefs.jedi_migration_prompt_dismissed}
  <div class="st-card" style="margin-top:8px;border-color:var(--accent-border);">
    <div class="card-title">{t("jediMigrationTitle")}</div>
    <div class="st-note">
      {#if jediMigrationHint.incubator_list_uids.length > 0 || jediMigrationHint.waiting_list_uids.length > 0 || jediMigrationHint.people_list_uids.length > 0 || jediMigrationHint.green_tag_count > 0}
        {isEn()
          ? `Lists: ${jediMigrationHint.incubator_list_uids.length + jediMigrationHint.waiting_list_uids.length + jediMigrationHint.people_list_uids.length} · #green tasks: ${jediMigrationHint.green_tag_count}`
          : `Списков: ${jediMigrationHint.incubator_list_uids.length + jediMigrationHint.waiting_list_uids.length + jediMigrationHint.people_list_uids.length} · задач с #зеленые: ${jediMigrationHint.green_tag_count}`}
      {/if}
    </div>
    <div class="btn-row end">
      <button
        type="button"
        class="btn sm"
        onclick={() => {
          jediMigrationHint = null;
          void store.saveAppPrefs({ jedi_migration_prompt_dismissed: true });
        }}
      >{t("jediMigrationDismiss")}</button>
      <button type="button" class="btn sm primary" disabled={jediBusy} onclick={() => void applyJediMigrationNow()}>
        {t("jediMigrationApply")}
      </button>
    </div>
  </div>
{/if}

<div class="st-subhead">{t("smartRecognitionTitle")}</div>
<div class="st-group">
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Parse date in quick add" : "Распознавание даты в быстром вводе"}</span>
    <input type="checkbox" class="p5-switch" checked={store.appPrefs.smart_recognition.parse_date} onchange={(e) => updateSmartRecog({ parse_date: (e.currentTarget as HTMLInputElement).checked })} />
  </div>
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Strip recognized date text" : "Удалять распознанный текст даты"}</span>
    <input type="checkbox" class="p5-switch" checked={store.appPrefs.smart_recognition.strip_date_text} onchange={(e) => updateSmartRecog({ strip_date_text: (e.currentTarget as HTMLInputElement).checked })} />
  </div>
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Parse #tags" : "Распознавание #меток"}</span>
    <input type="checkbox" class="p5-switch" checked={store.appPrefs.smart_recognition.parse_tags} onchange={(e) => updateSmartRecog({ parse_tags: (e.currentTarget as HTMLInputElement).checked })} />
  </div>
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Strip recognized tag text" : "Удалять текст распознанных меток"}</span>
    <input type="checkbox" class="p5-switch" checked={store.appPrefs.smart_recognition.strip_tag_text} onchange={(e) => updateSmartRecog({ strip_tag_text: (e.currentTarget as HTMLInputElement).checked })} />
  </div>
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Fetch title from URL" : "Разбор заголовка из URL"}</span>
    <input type="checkbox" class="p5-switch" checked={store.appPrefs.smart_recognition.parse_url_title} onchange={(e) => updateSmartRecog({ parse_url_title: (e.currentTarget as HTMLInputElement).checked })} />
  </div>
</div>

<div class="st-subhead" data-setting-id="defaults_more" class:setting-pulse={highlightedSettingId === "defaults_more"}>{t("defaultsTitle")}</div>
<div class="st-group">
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Default date" : "Дата по умолчанию"}</span>
    <select class="st-select" value={store.appPrefs.defaults.default_date} onchange={(e) => updateDefaults({ default_date: (e.currentTarget as HTMLSelectElement).value as AppPrefsDto["defaults"]["default_date"] })}>
      <option value="none">{t("priorityNone")}</option>
      <option value="today">{t("today")}</option>
      <option value="tomorrow">{t("tomorrow")}</option>
    </select>
  </div>
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Date display format" : "Формат даты"}</span>
    <select class="st-select" value={store.appPrefs.defaults.date_format} onchange={(e) => updateDefaults({ date_format: (e.currentTarget as HTMLSelectElement).value as AppPrefsDto["defaults"]["date_format"] })}>
      <option value="date">{isEn() ? "Date (Dec 18)" : "Дата (18 дек)"}</option>
      <option value="relative">{isEn() ? "Relative (in 2d)" : "Относительная (через 2 дн)"}</option>
    </select>
  </div>
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Default duration" : "Продолжительность по умолчанию"}</span>
    <div class="st-ctrl">
      <select
        class="st-select"
        value={[0, 15, 30, 45, 60, 90, 120].includes(store.appPrefs.defaults.duration_min) ? String(store.appPrefs.defaults.duration_min) : "custom"}
        onchange={(e) => {
          const v = (e.currentTarget as HTMLSelectElement).value;
          if (v !== "custom") updateDefaults({ duration_min: Number(v) });
        }}
      >
        <option value="0">{isEn() ? "Not set" : "Не задавать"}</option>
        <option value="15">{isEn() ? "15 min" : "15 мин"}</option>
        <option value="30">{isEn() ? "30 min" : "30 мин"}</option>
        <option value="45">{isEn() ? "45 min" : "45 мин"}</option>
        <option value="60">{isEn() ? "1 h" : "1 ч"}</option>
        <option value="90">{isEn() ? "1.5 h" : "1.5 ч"}</option>
        <option value="120">{isEn() ? "2 h" : "2 ч"}</option>
        {#if ![0, 15, 30, 45, 60, 90, 120].includes(store.appPrefs.defaults.duration_min)}
          <option value="custom">{isEn() ? `Custom (${store.appPrefs.defaults.duration_min} min)` : `Своя (${store.appPrefs.defaults.duration_min} мин)`}</option>
        {/if}
      </select>
      <input
        class="st-num"
        type="number"
        min="0"
        max="480"
        value={store.appPrefs.defaults.duration_min}
        onchange={(e) => updateDefaults({ duration_min: Math.max(0, Math.min(480, Number((e.currentTarget as HTMLInputElement).value) || 0)) })}
      />
      <span class="unit">{t("minSuffix")}</span>
    </div>
  </div>
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Timed reminder" : "Напоминание со временем"}</span>
    <select class="st-select" value={store.appPrefs.defaults.timed_reminder} onchange={(e) => updateDefaults({ timed_reminder: (e.currentTarget as HTMLSelectElement).value as AppPrefsDto["defaults"]["timed_reminder"] })}>
      <option value="at_time">{t("onTime")}</option>
      <option value="min_10">{isEn() ? "10 min before" : "За 10 минут"}</option>
      <option value="min_30">{isEn() ? "30 min before" : "За 30 минут"}</option>
      <option value="none">{t("priorityNone")}</option>
    </select>
  </div>
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "All-day reminder" : "Напоминание на весь день"}</span>
    <select class="st-select" value={store.appPrefs.defaults.all_day_reminder} onchange={(e) => updateDefaults({ all_day_reminder: (e.currentTarget as HTMLSelectElement).value as AppPrefsDto["defaults"]["all_day_reminder"] })}>
      <option value="none">{t("priorityNone")}</option>
      <option value="morning_9">{isEn() ? "On the day at 09:00" : "В день события в 09:00"}</option>
    </select>
  </div>
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Default priority" : "Приоритет по умолчанию"}</span>
    <select class="st-select" value={store.appPrefs.defaults.priority} onchange={(e) => updateDefaults({ priority: (e.currentTarget as HTMLSelectElement).value as AppPrefsDto["defaults"]["priority"] })}>
      <option value="none">{t("priorityNone")}</option>
      <option value="low">{t("priorityLow")}</option>
      <option value="medium">{t("priorityMedium")}</option>
      <option value="high">{t("priorityHigh")}</option>
    </select>
  </div>
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "Default tag" : "Метка по умолчанию"}</span>
    <select class="st-select" value={store.appPrefs.defaults.default_tag ?? ""} onchange={(e) => updateDefaults({ default_tag: (e.currentTarget as HTMLSelectElement).value || null })}>
      <option value="">{t("priorityNone")}</option>
      {#each store.sidebar?.tags ?? [] as tg (tg.uid)}
        <option value={tg.label}>#{tg.label}</option>
      {/each}
    </select>
  </div>
  <div class="st-row" style="position:relative">
    <span class="st-row-lbl">{isEn() ? "Default list" : "Список по умолчанию"}</span>
    <div
      class="def-list-wrap"
      use:popoverScope={{
        id: "settings-default-list",
        open: defaultListOpen,
        close: () => {
          if (defaultListOpen) {
            defaultListOpen = false;
            onPopoverDismissed?.();
          }
        },
      }}
    >
      <button
        type="button"
        class="st-select def-list-btn"
        aria-expanded={defaultListOpen}
        onclick={() => {
          defaultListOpen = !defaultListOpen;
          defaultListSearch = "";
        }}
      >
        <span class="def-list-cur">
          {#if defaultListCur?.color}
            <span class="def-list-dot" style="background:{defaultListCur.color}"></span>
          {/if}
          <span>{defaultListCur ? defaultListCur.name : (isEn() ? "Inbox (contextual)" : "Входящие (по контексту)")}</span>
        </span>
        <span class="def-list-chev">▾</span>
      </button>
      {#if defaultListOpen}
        <div class="def-list-menu">
          <input
            type="text"
            class="def-list-search"
            bind:value={defaultListSearch}
            placeholder={isEn() ? "Search list..." : "Поиск списка..."}
          />
          <div class="def-list-scroll">
            {#if !defaultListSearch.trim() || "входящие по контексту inbox contextual".includes(defaultListSearch.toLowerCase())}
              <button
                type="button"
                class="btn sm def-list-opt"
                class:selected={!store.appPrefs.defaults.default_list_uid}
                onclick={() => {
                  updateDefaults({ default_list_uid: null });
                  defaultListOpen = false;
                }}
              >
                {isEn() ? "Inbox (contextual)" : "Входящие (по контексту)"}
              </button>
            {/if}
            {#each (store.sidebar?.lists ?? []).filter((l) => !defaultListSearch.trim() || l.name.toLowerCase().includes(defaultListSearch.trim().toLowerCase())) as lst (lst.uid)}
              <button
                type="button"
                class="btn sm def-list-opt"
                class:selected={store.appPrefs.defaults.default_list_uid === lst.uid}
                onclick={() => {
                  updateDefaults({ default_list_uid: lst.uid });
                  defaultListOpen = false;
                }}
              >
                <span class="def-list-dot" style="background:{lst.color || 'var(--accent-text)'}"></span>
                <span class="def-list-name">{lst.name}</span>
              </button>
            {/each}
          </div>
        </div>
      {/if}
    </div>
  </div>
  <div class="st-row" style="flex-direction:column;align-items:stretch;gap:8px">
    <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap">
      <span class="st-row-lbl">{isEn() ? "Reminder presets in task card" : "Предустановки напоминаний в карточке задачи"}</span>
      <div class="st-ctrl">
        <input class="st-num" type="number" min="0" max="365" bind:value={remPresetNum} style="width:64px" />
        <select class="st-select" bind:value={remPresetUnit}>
          <option value="M">{t("minSuffix")}</option>
          <option value="H">{t("focusHoursShort")}</option>
          <option value="D">{t("daysShort")}</option>
        </select>
        <button type="button" class="btn sm" onclick={addCustomReminderPreset}>{isEn() ? "+ Preset" : "+ Пресет"}</button>
      </div>
    </div>
    <div style="display:flex;flex-wrap:wrap;gap:6px">
      {#each store.appPrefs.defaults.reminder_presets ?? ["PT0S", "-PT10M", "-PT30M", "-PT1H", "-P1D", "-P2D", "-P7D"] as rp (rp)}
        <span class="qa-pill tabular">
          <span>{formatReminderPresetLabel(rp)}</span>
          <button type="button" onclick={() => removeCustomReminderPreset(rp)} title={isEn() ? "Remove preset" : "Удалить пресет"}>
            <Icon name="close" size={11} />
          </button>
        </span>
      {/each}
    </div>
  </div>
  <div class="st-row">
    <div>
      <div class="st-row-lbl">{isEn() ? "Cascade parent date & completion to subtasks" : "Каскадное изменение даты и завершения подзадач"}</div>
      <div class="st-note">
        {isEn()
          ? "When ON (default), changing/clearing a parent due date or completing it propagates to open child subtasks (synced across Desktop & Mobile). Turn OFF to keep subtasks independent."
          : "Когда включено (по умолчанию), изменение/сброс даты и завершение родительской задачи автоматически применяются ко всем открытым подзадачам (синхронно ПК и телефон)."}
      </div>
    </div>
    <input
      type="checkbox"
      class="p5-switch"
      checked={store.appPrefs.cascade_parent_changes !== false}
      onchange={(e) => store.saveAppPrefs({ cascade_parent_changes: (e.currentTarget as HTMLInputElement).checked })}
    />
  </div>
  {#if platform.caps.is_mobile}
    <div class="st-row">
      <div>
        <div class="st-row-lbl">{isEn() ? "Haptic feedback (vibration)" : "Тактильный отклик (вибрация)"}</div>
        <div class="st-note">{isEn() ? "Tactile pulses on task completion, swipe actions, and long-press reorder." : "Мягкий отклик при завершении задач, свайпах и перетаскивании чек-листа."}</div>
      </div>
      <input
        type="checkbox"
        class="p5-switch"
        checked={store.appPrefs.haptic_enabled !== false}
        onchange={(e) => {
          const on = (e.currentTarget as HTMLInputElement).checked;
          void store.saveAppPrefs({ haptic_enabled: on });
          if (on) triggerHaptic("complete");
        }}
      />
    </div>
    {#if store.appPrefs.haptic_enabled !== false}
      <div class="st-row">
        <span class="st-row-lbl">{isEn() ? "Haptic intensity" : "Сила тактильного отклика"}</span>
        <select
          class="st-select"
          value={store.appPrefs.haptic_intensity ?? "medium"}
          onchange={(e) => {
            const val = (e.currentTarget as HTMLSelectElement).value as "off" | "light" | "medium" | "strong";
            void store.saveAppPrefs({ haptic_intensity: val, haptic_enabled: val !== "off" });
            if (val !== "off") setTimeout(() => triggerHaptic("complete"), 40);
          }}
        >
          <option value="off">{isEn() ? "Off" : "Выкл"}</option>
          <option value="light">{isEn() ? "Light" : "Слабый"}</option>
          <option value="medium">{isEn() ? "Medium" : "Средний"}</option>
          <option value="strong">{isEn() ? "Strong" : "Сильный"}</option>
        </select>
      </div>
    {/if}
  {/if}
  <div class="st-row">
    <span class="st-row-lbl">{isEn() ? "When all checklist items are done" : "При выполнении всех пунктов чек-листа"}</span>
    <select
      class="st-select"
      value={store.appPrefs.defaults.auto_complete_on_checklist_done ?? "prompt"}
      onchange={(e) => updateDefaults({ auto_complete_on_checklist_done: (e.currentTarget as HTMLSelectElement).value as "prompt" | "auto" | "off" })}
    >
      <option value="prompt">{isEn() ? "Ask (banner in task)" : "Спрашивать (баннер в задаче)"}</option>
      <option value="auto">{isEn() ? "Complete task automatically" : "Завершать задачу автоматически"}</option>
      <option value="off">{isEn() ? "Do nothing" : "Не завершать"}</option>
    </select>
  </div>
</div>

<div class="btn-row end">
  <button type="button" class="btn" onclick={resetDefaultsSection}>{t("resetDefaults")}</button>
</div>

<div class="st-subhead" data-setting-id="app_lock" class:setting-pulse={highlightedSettingId === "app_lock"}>{isEn() ? "App Options & Lock" : "Параметры приложения и блокировка"}</div>
<div class="st-group">
  {#if platform.caps.is_desktop}
    <div class="st-row">
      <div>
        <div class="st-row-lbl">{isEn() ? "Launch TickLite with Windows" : "Запускать TickLite вместе с Windows"}</div>
        <div class="st-note">{isEn() ? "Registers current-user startup (HKCU Run) with --autostart" : "Регистрация автозапуска текущего пользователя (HKCU Run) с флагом --autostart"}</div>
      </div>
      <input
        type="checkbox"
        class="p5-switch"
        checked={store.appPrefs.launch_at_startup}
        onchange={(e) => store.saveAppPrefs({ launch_at_startup: (e.currentTarget as HTMLInputElement).checked })}
      />
    </div>
    <div class="st-row">
      <span class="st-row-lbl">{isEn() ? "Start minimized to tray" : "При автозапуске сворачивать в системный трей"}</span>
      <input
        type="checkbox"
        class="p5-switch"
        checked={store.appPrefs.start_minimized_to_tray}
        onchange={(e) => store.saveAppPrefs({ start_minimized_to_tray: (e.currentTarget as HTMLInputElement).checked })}
      />
    </div>
  {/if}
  <div class="st-row" style="flex-direction:column;align-items:stretch;gap:8px">
    <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap">
      <div>
        <div class="st-row-lbl">
          {platform.caps.is_desktop
            ? (isEn() ? "Password / PIN lock on start & Ctrl+Alt+L" : "Защита паролем / PIN при запуске и по Ctrl+Alt+L")
            : (isEn() ? "PIN lock on launch" : "Защита PIN-кодом при запуске")}
        </div>
        <div class="st-note">
          {isEn() ? "Status:" : "Статус:"} {store.hasAppLockPin ? (isEn() ? "✓ Password set (salted SHA-256)" : "✓ Пароль установлен (хэш SHA-256 с солью)") : (isEn() ? "Not set" : "Не установлен")}
        </div>
      </div>
      {#if store.hasAppLockPin}
        <div class="btn-row">
          <button type="button" class="btn sm" onclick={() => { store.appLocked = true; store.settingsModalOpen = false; }}>
            {isEn() ? "Lock now" : "Заблокировать сейчас"}
          </button>
          <button type="button" class="btn sm danger" onclick={() => void removeAppLockPin()}>{isEn() ? "Disable" : "Отключить"}</button>
        </div>
      {/if}
    </div>
    <form class="st-ctrl" onsubmit={saveNewAppLockPin}>
      <input
        type="password"
        class="pin-inp"
        bind:value={appLockPinDraft}
        placeholder={store.hasAppLockPin ? (isEn() ? "New PIN / password" : "Новый PIN / пароль (для смены)") : (isEn() ? "Enter PIN / password (3+ chars)" : "Введите PIN / пароль (от 3 символов)")}
        style="flex:1"
      />
      <button type="submit" class="btn sm primary">
        {store.hasAppLockPin ? (isEn() ? "Change PIN" : "Сменить PIN") : (isEn() ? "Set PIN" : "Установить PIN")}
      </button>
    </form>
    {#if appLockMsg}
      <div class="st-note">{appLockMsg}</div>
    {/if}
  </div>
</div>

<div class="tpl-head-row" data-setting-id="templates" class:setting-pulse={highlightedSettingId === "templates"}>
  <div class="st-subhead">{t("templatesTitle")} ({store.taskTemplates.length})</div>
  <button type="button" class="btn sm primary" onclick={() => (tplFormOpen = !tplFormOpen)}>{isEn() ? "+ New template" : "+ Создать шаблон"}</button>
</div>
{#if tplFormOpen}
  <form class="st-card" onsubmit={saveNewTemplate}>
    <label class="field"><span>{isEn() ? "Template name" : "Название шаблона"}</span><input type="text" bind:value={tplTitle} required /></label>
    <label class="field"><span>{isEn() ? "Description (Markdown)" : "Описание (Markdown)"}</span><input type="text" bind:value={tplContent} /></label>
    <div class="two-col">
      <label class="field">
        <span>{t("priority")}</span>
        <select class="st-select" bind:value={tplPriority}>
          <option value="none">{t("priorityNone")}</option>
          <option value="low">{t("priorityLow")}</option>
          <option value="medium">{t("priorityMedium")}</option>
          <option value="high">{t("priorityHigh")}</option>
        </select>
      </label>
      <label class="field"><span>{isEn() ? "Tags (comma-separated)" : "Метки (через запятую)"}</span><input type="text" bind:value={tplTagsStr} placeholder={isEn() ? "work, review" : "работа, обзор"} /></label>
    </div>
    <label class="field"><span>{isEn() ? "Checklist items (one per line)" : "Пункты чек-листа (по одному на строку)"}</span><textarea rows="3" bind:value={tplChkStr}></textarea></label>
    <div class="btn-row end">
      <button type="button" class="btn sm" onclick={() => (tplFormOpen = false)}>{t("cancel")}</button>
      <button type="submit" class="btn sm primary">{isEn() ? "Save template" : "Сохранить шаблон"}</button>
    </div>
  </form>
{/if}
<div class="tpl-grid">
  {#each store.taskTemplates as tpl (tpl.id)}
    <div class="tpl-card">
      <div class="tpl-title">{tpl.title}</div>
      <div class="tpl-meta tabular">{tpl.priority} · {tpl.checklist.length} {isEn() ? "chk" : "чк"}</div>
      <div class="tpl-acts">
        <button
          type="button"
          class="btn sm"
          onclick={async () => {
            const created = await api.instantiateTemplate(tpl.id, null);
            await store.refreshAfterMutation(created?.uid);
            store.showToast(isEn() ? `Task created from template "${tpl.title}"` : `Задача по шаблону «${tpl.title}» создана`);
          }}
        >
          {t("create")}
        </button>
        <button
          type="button"
          class="btn sm danger"
          onclick={async () => {
            await api.deleteTaskTemplate(tpl.id);
            await store.refreshTemplates();
          }}
        >
          {t("delete")}
        </button>
      </div>
    </div>
  {/each}
</div>

<style>
  .qb-pill {
    display: inline-flex;
    align-items: center;
    padding: 1px 7px;
    border-radius: 999px;
    font-size: 10.5px;
    background: var(--bg-interactive);
    color: var(--ink-muted);
    border: 1px solid var(--border-subtle);
  }
  .qb-pill.ok {
    background: rgba(34, 197, 94, 0.14);
    border-color: rgba(34, 197, 94, 0.36);
    color: var(--ok);
  }
  .qb-opacity-ctrl {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 140px;
  }
  .qb-opacity-ctrl input[type="range"] {
    width: 100px;
    accent-color: var(--accent-solid);
  }
  .qb-pct {
    min-width: 36px;
    text-align: right;
    font-size: 12px;
    color: var(--accent-text);
    font-weight: 600;
  }
  .shortcut-pick-grid {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .sc-opt-btn {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 9px 10px;
    border-radius: 9px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
    font-size: var(--fs-base);
    min-height: 42px;
  }
  .sc-opt-btn.active {
    border-color: var(--accent-border);
    background: var(--accent-soft);
    color: var(--ink-primary);
  }
  .sc-opt-left {
    display: inline-flex;
    align-items: center;
    gap: 9px;
  }
  .def-list-wrap {
    position: relative;
    min-width: 230px;
    max-width: 100%;
  }
  .def-list-btn {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    text-align: left;
  }
  .def-list-cur {
    display: flex;
    align-items: center;
    gap: 6px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .def-list-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
  }
  .def-list-chev {
    opacity: 0.6;
    font-size: 11px;
  }
  .def-list-menu {
    position: absolute;
    right: 0;
    top: calc(100% + 4px);
    z-index: 40;
    width: min(260px, calc(100vw - 48px));
    max-width: 100%;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    border-radius: 10px;
    padding: 6px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55);
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .def-list-search {
    width: 100%;
    box-sizing: border-box;
    padding: 5px 8px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-void);
    color: var(--ink-primary);
    font-size: var(--fs-sm);
  }
  .def-list-scroll {
    max-height: 190px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .def-list-opt {
    justify-content: flex-start;
    text-align: left;
    gap: 6px;
    background: transparent;
    border-color: transparent;
  }
  .def-list-opt.selected {
    background: var(--accent-soft);
    border-color: var(--accent-border);
  }
  .def-list-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pin-inp {
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 7px;
    padding: 7px 10px;
    font-size: var(--fs-sm);
    color: var(--ink-primary);
  }
  .tpl-head-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .tpl-grid {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 8px;
  }
  .tpl-card {
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 9px;
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .tpl-title {
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--ink-primary);
  }
  .tpl-meta {
    font-size: var(--fs-xs);
    color: var(--ink-muted);
  }
  .tpl-acts {
    display: flex;
    gap: 6px;
    margin-top: auto;
  }
  :global(html.is-mobile-ui) .def-list-wrap {
    width: 100%;
    min-width: 0;
  }
  :global(html.is-mobile-ui) .tpl-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  @media (max-width: 720px) {
    .tpl-grid {
      grid-template-columns: repeat(2, 1fr);
    }
  }
</style>
