<script lang="ts">
  import { onMount } from "svelte";
  import { api, type JediMigrationHintDto, type ListDto } from "../api";
  import { isEn, t } from "../i18n.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  let step = $state<1 | 2>(1);
  let busy = $state(false);
  let hint = $state<JediMigrationHintDto | null>(null);
  let selectedLists = $state<Record<string, boolean>>({});
  let applyGreenTags = $state(true);
  let hasFreshHabit = $state(false);
  let quietAlarms = $derived(store.appPrefs.jedi_quiet_alarms !== false);

  let detectedLists = $derived.by(() => {
    if (!hint) return [] as Array<{ list: ListDto; role: "incubator" | "waiting" | "people_agenda"; roleLabel: string }>;
    const byUid = new Map((store.sidebar?.lists ?? []).map((l) => [l.uid, l]));
    const out: Array<{ list: ListDto; role: "incubator" | "waiting" | "people_agenda"; roleLabel: string }> = [];
    const seen = new Set<string>();
    const pushAll = (uids: string[], role: "incubator" | "waiting" | "people_agenda", roleLabel: string) => {
      for (const uid of uids) {
        if (seen.has(uid)) continue;
        seen.add(uid);
        const list = byUid.get(uid);
        if (list) out.push({ list, role, roleLabel });
      }
    };
    pushAll(hint.incubator_list_uids, "incubator", isEn() ? "Incubator" : "Инкубатор");
    pushAll(hint.waiting_list_uids, "waiting", isEn() ? "Waiting" : "Ожидание");
    pushAll(hint.people_list_uids, "people_agenda", isEn() ? "People" : "По людям");
    return out;
  });

  async function hydrate() {
    busy = true;
    try {
      const h = await api.detectJediMigrationHint().catch(() => null);
      hint = h;
      if (h) {
        const initSel: Record<string, boolean> = {};
        for (const uid of [
          ...h.incubator_list_uids,
          ...h.waiting_list_uids,
          ...h.people_list_uids,
        ]) {
          initSel[uid] = true;
        }
        selectedLists = initSel;
        applyGreenTags = h.green_tag_count > 0;
      }
      hasFreshHabit = store.habits.some(
        (hb) => hb.jedi_kind === "indicator" && /свеж|refresh|rested/i.test(hb.name),
      );
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    void hydrate();
    return store.pushBackHandler(() => {
      closeWizard();
      return true;
    });
  });

  function closeWizard() {
    try {
      localStorage.setItem("ticklite_jedi_onboarded_v1", "1");
    } catch {
      // ignore storage errors
    }
    store.jediOnboardingOpen = false;
  }

  async function applyStep1Migration() {
    busy = true;
    try {
      let updatedLists = 0;
      for (const entry of detectedLists) {
        if (!selectedLists[entry.list.uid]) continue;
        await api.saveListFull({
          uid: entry.list.uid,
          name: entry.list.name,
          color: entry.list.color ?? null,
          kind: entry.list.kind === "note" ? "note" : "task",
          view_mode: (entry.list.view_mode as "list" | "kanban" | "timeline") ?? "list",
          icon: entry.list.icon ?? null,
          folder_name: entry.list.folder_name ?? null,
          smart_list_visibility: "hide",
          list_role: entry.role,
          is_work_scope: Boolean(entry.list.is_work_scope),
        });
        updatedLists += 1;
      }
      let updatedItems = 0;
      if (applyGreenTags && (hint?.green_tag_count ?? 0) > 0) {
        const res = await api.applyJediMigrationHint(false, true);
        updatedItems = res.updated_items;
      }
      await store.saveAppPrefs({ jedi_migration_prompt_dismissed: true });
      await store.refreshSidebar();
      await store.refreshJediState();
      hint = null;
      store.showToast(
        isEn()
          ? `Updated ${updatedLists} list(s), ${updatedItems} goal task(s)`
          : `Обновлено списков: ${updatedLists}, задач «К цели»: ${updatedItems}`,
      );
    } catch (err) {
      store.showToast(String(err));
    } finally {
      busy = false;
    }
  }

  async function addFreshnessIndicator() {
    if (hasFreshHabit) return;
    busy = true;
    try {
      await api.saveHabitFull({
        uid: null,
        name: isEn() ? "Woke up refreshed (1–10)" : "Проснулся свежим (1–10)",
        icon: "🌡️",
        color: "#22C55E",
        section_name: isEn() ? "Morning" : "Утро",
        habit_type: "Real",
        goal: 10,
        step: 1,
        unit: isEn() ? "pts" : "балл",
        repeat_rrule: "RRULE:FREQ=DAILY",
        start_date: null,
        target_days: null,
        reminders: [],
        encouragement: isEn()
          ? "Check rest and sleep first before blaming willpower."
          : "Главный сигнал сил на день.",
        auto_journal: false,
        jedi_kind: "indicator",
        input_mode: "scale_1_10",
      });
      await store.refreshHabits();
      hasFreshHabit = true;
      store.showToast(isEn() ? "Indicator added" : "Индикатор добавлен");
    } catch (err) {
      store.showToast(String(err));
    } finally {
      busy = false;
    }
  }
</script>

<div
  class="jow-backdrop"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) closeWizard();
  }}
>
  <div class="jow-card hairline-panel" role="dialog" aria-modal="true" aria-label={t("jediSetupWizardBtn")}>
    <header class="jow-head">
      <div>
        <h2>{isEn() ? "One-time setup (30 sec)" : "Быстрая настройка (1 раз)"}</h2>
        <div class="jow-sub">{t("jediUnifiedDbNote")}</div>
      </div>
      <button type="button" class="jow-x" onclick={closeWizard} aria-label={t("close")}>
        <Icon name="close" size={16} />
      </button>
    </header>

    <div class="jow-steps">
      {#each [1, 2] as s (s)}
        <button type="button" class="jow-dot" class:active={step === s} class:done={step > s} onclick={() => (step = s as 1 | 2)}>
          {s}
        </button>
      {/each}
    </div>

    <div class="jow-body">
      {#if step === 1}
        <h3>{isEn() ? "1. Lists & #green goal tags" : "1. Какие списки и метки обновить"}</h3>
        <p class="jow-p">
          {isEn()
            ? "Check which lists to hide from Today (so ideas/waiting lists stay out of daily view) and whether to convert #green tags into the 🟢 Goal marker. Daily triage lives in Daily Rhythm."
            : "Отметьте списки, которые стоит скрыть из «Сегодня» (чтобы идеи и списки ожидания не мешали текущим делам), и перевод тега #зеленые в чистый маркер «🟢 К цели». Ежедневный выбор главных дел — в кнопке «Ритм дня»."}
        </p>
        {#if detectedLists.length > 0 || (hint?.green_tag_count ?? 0) > 0}
          <div class="jow-list">
            {#each detectedLists as entry (entry.list.uid)}
              <label class="jow-row">
                <input
                  type="checkbox"
                  checked={Boolean(selectedLists[entry.list.uid])}
                  onchange={(e) => {
                    selectedLists = { ...selectedLists, [entry.list.uid]: (e.currentTarget as HTMLInputElement).checked };
                  }}
                />
                <span class="truncate" style="flex:1;">{entry.list.icon ? `${entry.list.icon} ` : ""}{entry.list.name}</span>
                <span class="jow-role-pill">{entry.roleLabel}</span>
              </label>
            {/each}
            {#if (hint?.green_tag_count ?? 0) > 0}
              <label class="jow-row">
                <input type="checkbox" bind:checked={applyGreenTags} />
                <span style="flex:1;">
                  {isEn()
                    ? `Convert #green tag → 🟢 Goal (${hint!.green_tag_count} tasks)`
                    : `Перевести #зеленые → 🟢 К цели (${hint!.green_tag_count} задач)`}
                </span>
              </label>
            {/if}
          </div>
          <div>
            <button type="button" class="jow-btn pri" disabled={busy} onclick={() => void applyStep1Migration()}>
              {isEn() ? "Apply selected" : "Применить выбранное"}
            </button>
          </div>
        {:else}
          <div class="jow-ok">✓ {isEn() ? "All existing lists and tags are already clean." : "Подходящих списков и тегов для переноса не найдено — всё готово."}</div>
        {/if}
      {:else}
        <h3>{isEn() ? "2. Quiet alarms, energy & weekly review" : "2. Тихие будильники, свежесть и обзор недели"}</h3>
        <div class="jow-box">
          <div style="flex:1;min-width:180px;">
            <label class="jow-inline-chk">
              <input
                type="checkbox"
                checked={quietAlarms}
                onchange={(e) => void store.saveAppPrefs({ jedi_quiet_alarms: (e.currentTarget as HTMLInputElement).checked })}
              />
              <strong>{t("jediQuietAlarms")}</strong>
            </label>
            <div class="jow-sub">
              {isEn()
                ? "Sound alerts play only for meetings with an exact time; all-day tasks stay silent."
                : "Звуковые напоминания срабатывают только для встреч с точным временем; задачи «весь день» не звенят."}
            </div>
          </div>
        </div>
        <div class="jow-box">
          <div style="flex:1;min-width:180px;">
            <strong>{isEn() ? "Morning freshness (1–10)" : "Утренняя свежесть (1–10)"}</strong>
            <div class="jow-sub">
              {isEn()
                ? "A gentle daily check-in so you spot real fatigue before blaming willpower."
                : "Короткая отметка с утра помогает отличать настоящую усталость от прокрастинации."}
            </div>
          </div>
          <button type="button" class="jow-btn" class:pri={!hasFreshHabit} disabled={busy || hasFreshHabit} onclick={() => void addFreshnessIndicator()}>
            {hasFreshHabit ? (isEn() ? "✓ Added" : "✓ Добавлено") : (isEn() ? "+ Add" : "+ Добавить")}
          </button>
        </div>
        <div class="jow-box">
          <div style="flex:1;min-width:180px;">
            <strong>{isEn() ? "Weekly review schedule" : "Расписание обзора недели"}</strong>
            <div class="jow-sub">
              {isEn()
                ? "We'll remind you calmly on Today only on this day or after 7+ days."
                : "Полоса «Пора на обзор недели» появится только в выбранный день или при пропуске ≥7 дней."}
            </div>
          </div>
          <div style="display:flex;gap:6px;align-items:center;">
            <select
              class="jow-select"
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
              class="jow-time"
              type="text"
              value={store.appPrefs.jedi_ritual_weekly_time ?? "19:00"}
              onchange={(e) => void store.saveAppPrefs({ jedi_ritual_weekly_time: (e.currentTarget as HTMLInputElement).value.trim() || "19:00" })}
            />
          </div>
        </div>
      {/if}
    </div>

    <footer class="jow-foot">
      <button type="button" class="jow-btn" onclick={closeWizard}>{isEn() ? "Skip" : "Пропустить"}</button>
      <div style="display:flex;gap:6px;">
        {#if step > 1}
          <button type="button" class="jow-btn" onclick={() => (step = 1)}>{t("back")}</button>
        {/if}
        {#if step < 2}
          <button type="button" class="jow-btn pri" onclick={() => (step = 2)}>
            {isEn() ? "Next →" : "Дальше →"}
          </button>
        {:else}
          <button type="button" class="jow-btn pri" onclick={closeWizard}>
            {t("done")}
          </button>
        {/if}
      </div>
    </footer>
  </div>
</div>

<style>
  .jow-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(6, 6, 12, 0.72);
    backdrop-filter: blur(4px);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 1400;
    padding: 12px;
  }
  .jow-card {
    width: min(520px, 100%);
    max-height: 90dvh;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    border-radius: 14px;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    overflow: hidden;
  }
  .jow-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 10px;
  }
  .jow-head h2 {
    margin: 0;
    font-size: 16px;
    color: var(--ink-primary);
  }
  .jow-sub {
    font-size: 11.5px;
    color: var(--ink-muted);
    margin-top: 2px;
    line-height: 1.35;
  }
  .jow-x {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    color: var(--ink-muted);
    flex-shrink: 0;
  }
  .jow-x:hover { background: var(--bg-interactive); color: var(--ink-primary); }
  .jow-steps { display: flex; gap: 6px; }
  .jow-dot {
    width: 28px;
    height: 24px;
    border-radius: 999px;
    border: 1px solid var(--border-default);
    background: var(--bg-void);
    color: var(--ink-muted);
    font-size: 11.5px;
    font-weight: 600;
  }
  .jow-dot.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }
  .jow-dot.done {
    background: rgba(34, 197, 94, 0.14);
    border-color: rgba(34, 197, 94, 0.45);
    color: #22c55e;
  }
  .jow-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .jow-body h3 { margin: 0; font-size: 14px; color: var(--ink-primary); }
  .jow-p { margin: 0; font-size: 12.5px; color: var(--ink-secondary); line-height: 1.45; }
  .jow-box {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    font-size: 12.5px;
    color: var(--ink-primary);
  }
  .jow-inline-chk {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    cursor: pointer;
  }
  .jow-ok {
    padding: 10px 12px;
    border-radius: 10px;
    background: rgba(34, 197, 94, 0.1);
    border: 1px solid rgba(34, 197, 94, 0.35);
    color: #22c55e;
    font-size: 12.5px;
  }
  .jow-list {
    display: flex;
    flex-direction: column;
    gap: 5px;
    max-height: 44dvh;
    overflow-y: auto;
  }
  .jow-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    font-size: 12.5px;
    color: var(--ink-primary);
    text-align: left;
    cursor: pointer;
  }
  .jow-role-pill {
    font-size: 11px;
    padding: 2px 7px;
    border-radius: 999px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--ink-muted);
    white-space: nowrap;
  }
  .jow-select,
  .jow-time {
    height: 30px;
    padding: 0 8px;
    border-radius: 7px;
    border: 1px solid var(--border-default);
    background: var(--bg-elevated);
    color: var(--ink-primary);
    font-size: 12px;
  }
  .jow-time { width: 68px; text-align: center; }
  .jow-foot {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    border-top: 1px solid var(--border-subtle);
    padding-top: 10px;
  }
  .jow-btn {
    padding: 6px 12px;
    border-radius: 8px;
    border: 1px solid var(--border-default);
    background: var(--bg-interactive);
    color: var(--ink-primary);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
  }
  .jow-btn.pri {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
    color: var(--btn-primary-fg);
    font-weight: 600;
  }
  .jow-btn:disabled { opacity: 0.55; cursor: not-allowed; }
</style>
