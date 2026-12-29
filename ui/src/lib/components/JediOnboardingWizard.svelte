<script lang="ts">
  import { onMount } from "svelte";
  import { api, type ItemSummaryDto, type JediMigrationHintDto } from "../api";
  import { isEn, t } from "../i18n.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  let step = $state<1 | 2 | 3 | 4>(1);
  let busy = $state(false);
  let hint = $state<JediMigrationHintDto | null>(null);
  let todayItems = $state<ItemSummaryDto[]>([]);
  let selectedKeep = $state<Record<string, boolean>>({});
  let pickedGreenUid = $state<string | null>(null);
  let hasFreshHabit = $state(false);
  let quietAlarms = $derived(store.appPrefs.jedi_quiet_alarms !== false);
  let limit = $derived(Math.max(1, store.appPrefs.jedi_must_today_limit ?? 3));

  async function hydrate() {
    busy = true;
    try {
      const [h, items] = await Promise.all([
        api.detectJediMigrationHint().catch(() => null),
        api.querySmartView({ kind: "today" }, 200, 0).catch(() => [] as ItemSummaryDto[]),
      ]);
      hint = h;
      const openTasks = items.filter((i) => i.status === "open" && i.kind !== "note" && !i.is_project && !i.list_uid.startsWith("inbox"));
      todayItems = openTasks;
      const keep: Record<string, boolean> = {};
      for (const it of openTasks.slice(0, limit)) keep[it.uid] = true;
      selectedKeep = keep;
      pickedGreenUid = openTasks.find((i) => i.is_green)?.uid ?? null;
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
      const res = await api.applyJediMigrationHint(true, true);
      await store.saveAppPrefs({ jedi_migration_prompt_dismissed: true });
      await store.refreshSidebar();
      await store.refreshJediState();
      hint = null;
      store.showToast(
        isEn()
          ? `Updated ${res.updated_lists} list(s), ${res.updated_items} task(s)`
          : `Обновлено списков: ${res.updated_lists}, задач: ${res.updated_items}`,
      );
    } catch (err) {
      store.showToast(String(err));
    } finally {
      busy = false;
    }
  }

  async function applyStep2Trim() {
    const toMove = todayItems.filter((it) => !selectedKeep[it.uid]);
    if (toMove.length === 0) {
      step = 3;
      return;
    }
    busy = true;
    try {
      for (const it of toMove) {
        await api.moveItemJediBox(it.uid, "can_week");
      }
      await store.refreshAfterMutation(store.selectedUid, false, true);
      todayItems = todayItems.filter((it) => selectedKeep[it.uid]);
      step = 3;
    } catch (err) {
      store.showToast(String(err));
    } finally {
      busy = false;
    }
  }

  async function pickMorningGreen(uid: string) {
    busy = true;
    try {
      await api.setItemJediFlags({ uid, isGreen: true });
      pickedGreenUid = uid;
      await store.refreshAfterMutation(uid, false, true);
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
        <h2>{isEn() ? "Quick setup (60 sec)" : "Быстрая настройка (60 сек)"}</h2>
        <div class="jow-sub">{t("jediUnifiedDbNote")}</div>
      </div>
      <button type="button" class="jow-x" onclick={closeWizard} aria-label={t("close")}>
        <Icon name="close" size={16} />
      </button>
    </header>

    <div class="jow-steps">
      {#each [1, 2, 3, 4] as s (s)}
        <button type="button" class="jow-dot" class:active={step === s} class:done={step > s} onclick={() => (step = s as 1 | 2 | 3 | 4)}>
          {s}
        </button>
      {/each}
    </div>

    <div class="jow-body">
      {#if step === 1}
        <h3>{isEn() ? "1. Lists & goal markers" : "1. Роли списков и метки «К цели»"}</h3>
        <p class="jow-p">
          {isEn()
            ? "Hide 'Incubator' / 'People' lists from Today so ideas don't clutter daily work, and turn #green tags into 🟢 goal markers."
            : "Скроем списки «Инкубатор» / «По людям» из экрана «Сегодня», чтобы идеи не мешали текущим делам, и переведём тег #зеленые в чистый маркер «🟢 К цели»."}
        </p>
        {#if hint?.has_suggestions}
          <div class="jow-box">
            <div>
              {isEn()
                ? `Found lists: ${hint.incubator_list_uids.length + hint.waiting_list_uids.length + hint.people_list_uids.length} · #green tasks: ${hint.green_tag_count}`
                : `Найдено списков: ${hint.incubator_list_uids.length + hint.waiting_list_uids.length + hint.people_list_uids.length} · задач с #зеленые: ${hint.green_tag_count}`}
            </div>
            <button type="button" class="jow-btn pri" disabled={busy} onclick={() => void applyStep1Migration()}>
              {t("jediMigrationApply")}
            </button>
          </div>
        {:else}
          <div class="jow-ok">✓ {isEn() ? "All existing lists and tags are ready." : "Всё уже аккуратно настроено — можно идти дальше."}</div>
        {/if}
      {:else if step === 2}
        <h3>{isEn() ? "2. Unload Focus Today" : "2. Разгрузить «Главные на сегодня»"}</h3>
        <p class="jow-p">
          {isEn()
            ? `Keep 1–${limit} priorities for today. Unchecked tasks calmly move to 'This Week' — nothing is deleted.`
            : `Оставьте 1–${limit} главных дела на сегодня. Неотмеченные спокойно переедут в «На этой неделе» — ничего не удаляется.`}
        </p>
        {#if todayItems.length <= limit}
          <div class="jow-ok">✓ {isEn() ? `Already balanced (${todayItems.length} / ${limit}).` : `Уже отличный баланс (${todayItems.length} из ${limit}).`}</div>
        {:else}
          <div class="jow-list">
            {#each todayItems as it (it.uid)}
              <label class="jow-row">
                <input
                  type="checkbox"
                  checked={Boolean(selectedKeep[it.uid])}
                  onchange={(e) => {
                    selectedKeep = { ...selectedKeep, [it.uid]: (e.currentTarget as HTMLInputElement).checked };
                  }}
                />
                <span class="truncate">{it.is_green ? "🟢 " : ""}{it.title}</span>
              </label>
            {/each}
          </div>
        {/if}
      {:else if step === 3}
        <h3>{isEn() ? "3. Pick 1 goal task for the morning" : "3. Выбрать 1 дело «🟢 К цели» на утро"}</h3>
        <p class="jow-p">
          {isEn()
            ? "Even 15 minutes on one meaningful task before mail and chats gives momentum without stress."
            : "Даже 15 минут по одному важному личному делу до почты и чатов дают спокойный импульс на весь день."}
        </p>
        <div class="jow-list">
          {#each todayItems.slice(0, 8) as it (it.uid)}
            <button
              type="button"
              class="jow-pick"
              class:selected={pickedGreenUid === it.uid || Boolean(it.is_green)}
              disabled={busy}
              onclick={() => void pickMorningGreen(it.uid)}
            >
              <span>{pickedGreenUid === it.uid || it.is_green ? "🟢" : "○"}</span>
              <span class="truncate">{it.title}</span>
            </button>
          {:else}
            <div class="jow-ok">{isEn() ? "No tasks for today yet — you can mark any task later." : "Пока нет задач на сегодня — отметите любую позже."}</div>
          {/each}
        </div>
      {:else}
        <h3>{isEn() ? "4. Quiet alarms & morning energy" : "4. Тихие будильники и индикатор сил"}</h3>
        <label class="jow-row">
          <input
            type="checkbox"
            checked={quietAlarms}
            onchange={(e) => void store.saveAppPrefs({ jedi_quiet_alarms: (e.currentTarget as HTMLInputElement).checked })}
          />
          <span>{t("jediQuietAlarms")}</span>
        </label>
        <div class="jow-box">
          <div>
            <strong>{isEn() ? "Woke up refreshed (1–10)" : "Проснулся свежим (1–10)"}</strong>
            <div class="jow-sub">{isEn() ? "Helps distinguish real fatigue from procrastination." : "Помогает отличать усталость от прокрастинации без чувства вины."}</div>
          </div>
          <button type="button" class="jow-btn" class:pri={!hasFreshHabit} disabled={busy || hasFreshHabit} onclick={() => void addFreshnessIndicator()}>
            {hasFreshHabit ? (isEn() ? "✓ Added" : "✓ Добавлено") : (isEn() ? "+ Add" : "+ Добавить")}
          </button>
        </div>
      {/if}
    </div>

    <footer class="jow-foot">
      <button type="button" class="jow-btn" onclick={closeWizard}>{isEn() ? "Skip" : "Пропустить"}</button>
      <div style="display:flex;gap:6px;">
        {#if step > 1}
          <button type="button" class="jow-btn" onclick={() => (step = (step - 1) as 1 | 2 | 3 | 4)}>{t("back")}</button>
        {/if}
        {#if step === 2 && todayItems.length > limit}
          <button type="button" class="jow-btn pri" disabled={busy} onclick={() => void applyStep2Trim()}>
            {isEn() ? "Move rest & continue →" : "Разгрузить и дальше →"}
          </button>
        {:else if step < 4}
          <button type="button" class="jow-btn pri" onclick={() => (step = (step + 1) as 1 | 2 | 3 | 4)}>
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
  .jow-row,
  .jow-pick {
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
  .jow-pick.selected {
    background: rgba(34, 197, 94, 0.12);
    border-color: rgba(34, 197, 94, 0.5);
  }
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
