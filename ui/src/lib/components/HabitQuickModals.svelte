<script lang="ts">
  import { api, type HabitViewDto } from "../api";
  import { localDateStamp, localIsoDate } from "../dateFormat";
  import { isEn, t } from "../i18n.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  let {
    editorOpen = $bindable(false),
    editingHabit = null,
    journalOpen = $bindable(false),
    journalHabit = null,
    onSaved,
    onJournalSaved,
  }: {
    editorOpen: boolean;
    editingHabit: HabitViewDto | null;
    journalOpen?: boolean;
    journalHabit?: HabitViewDto | null;
    onSaved?: (saved: HabitViewDto, wasEdit: boolean) => void;
    onJournalSaved?: (habitUid: string) => void;
  } = $props();

  let fName = $state("");
  let fIcon = $state("✨");
  let fColor = $state("#9A7CE0");
  let fSection = $state("День");
  let fRepeat = $state("RRULE:FREQ=DAILY");
  let fGoal = $state(1);
  let fStep = $state(1);
  let fUnit = $state(isEn() ? "times" : "раз");
  let fStartDate = $state(localIsoDate());
  let fTargetDays = $state<number | null>(null);
  let fReminders = $state("");
  let fEncouragement = $state("");
  let fAutoJournal = $state(true);
  let fJediKind = $state<"practice" | "vaccine" | "indicator">("practice");
  let fInputMode = $state<"boolean" | "scale_1_10" | "number">("boolean");

  let jMood = $state("good");
  let jNote = $state("");
  let jSaving = $state(false);

  const habitEmojis = ["✨", "🏋️", "💧", "📚", "🧘‍♂️", "🌙", "🏃", "🥗", "💊", "🧠", "🎸", "✍", "🌿", "⚡"];
  const habitColors = ["#9A7CE0", "#38BDF8", "#22C55E", "#F59E0B", "#EF4444", "#14B8A6", "#EC4899"];
  let moodChoices = $derived([
    { key: "great", emoji: "🔥", label: isEn() ? "Great" : "Супер" },
    { key: "good", emoji: "😊", label: isEn() ? "Good" : "Хорошо" },
    { key: "neutral", emoji: "😐", label: isEn() ? "Okay" : "Норм" },
    { key: "tired", emoji: "😴", label: isEn() ? "Tired" : "Устал" },
    { key: "hard", emoji: "😣", label: isEn() ? "Hard" : "Тяжело" },
  ]);

  $effect(() => {
    if (editorOpen) {
      if (editingHabit) {
        fName = editingHabit.name;
        fIcon = editingHabit.icon || "✨";
        fColor = editingHabit.color || "#9A7CE0";
        fSection = editingHabit.section_name || "День";
        fRepeat = editingHabit.repeat_rrule || "RRULE:FREQ=DAILY";
        fGoal = editingHabit.goal || 1;
        fStep = 1;
        fUnit = editingHabit.unit || (isEn() ? "times" : "раз");
        fStartDate = editingHabit.start_date || localIsoDate();
        fTargetDays = editingHabit.target_days ?? null;
        fReminders = "";
        fEncouragement = editingHabit.encouragement || "";
        fAutoJournal = editingHabit.auto_journal !== false;
        fJediKind = editingHabit.jedi_kind === "vaccine" || editingHabit.jedi_kind === "indicator" ? editingHabit.jedi_kind : "practice";
        fInputMode = editingHabit.input_mode === "scale_1_10" || editingHabit.input_mode === "number" ? editingHabit.input_mode : "boolean";
      } else {
        fName = "";
        fIcon = "✨";
        fColor = "#9A7CE0";
        fSection = "День";
        fRepeat = "RRULE:FREQ=DAILY";
        fGoal = 1;
        fStep = 1;
        fUnit = isEn() ? "times" : "раз";
        fStartDate = localIsoDate();
        fTargetDays = null;
        fReminders = "";
        fEncouragement = "";
        fAutoJournal = true;
        fJediKind = "practice";
        fInputMode = "boolean";
      }
    }
  });

  $effect(() => {
    if (journalOpen) {
      jMood = "good";
      jNote = "";
    }
  });

  $effect(() => {
    if (!editorOpen && !journalOpen) return;
    return store.pushBackHandler(() => {
      if (journalOpen) {
        journalOpen = false;
        return true;
      }
      if (editorOpen) {
        editorOpen = false;
        return true;
      }
      return false;
    });
  });

  async function submitHabitForm(e: Event) {
    e.preventDefault();
    if (!fName.trim()) return;
    const wasEdit = Boolean(editingHabit?.uid);
    const saved = await api.saveHabitFull({
      uid: editingHabit?.uid ?? null,
      name: fName.trim(),
      icon: fIcon.trim() || "✨",
      color: fColor,
      section_name: fSection.trim() || null,
      habit_type: fGoal > 1 ? "Real" : "Boolean",
      goal: Math.max(1, Number(fGoal) || 1),
      step: Math.max(1, Number(fStep) || 1),
      unit: fUnit.trim() || null,
      repeat_rrule: fRepeat.trim() || "RRULE:FREQ=DAILY",
      start_date: fStartDate || null,
      target_days: fTargetDays ? Number(fTargetDays) : null,
      reminders: fReminders
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean),
      encouragement: fEncouragement.trim() || null,
      auto_journal: fAutoJournal,
      jedi_kind: fJediKind,
      input_mode: fInputMode,
    });
    await store.notifyMutated({ sync: true, invalidate: true, habits: true });
    editorOpen = false;
    store.showToast(
      wasEdit
        ? (isEn() ? `Habit "${saved.name}" updated` : `Привычка «${saved.name}» обновлена`)
        : (isEn() ? `Habit "${saved.name}" created` : `Привычка «${saved.name}» создана`),
    );
    onSaved?.(saved, wasEdit);
  }

  async function submitJournal(e: Event) {
    e.preventDefault();
    if (!journalHabit || !jNote.trim()) return;
    jSaving = true;
    try {
      const stamp = Number(store.todayKey.replace(/-/g, "")) || localDateStamp();
      await api.upsertHabitJournal(journalHabit.uid, stamp, jMood, jNote.trim());
      await store.notifyMutated({ sync: true, invalidate: true, habits: true });
      journalOpen = false;
      store.showToast(isEn() ? "Habit journal entry added" : "Запись в журнал привычки добавлена");
      onJournalSaved?.(journalHabit.uid);
    } finally {
      jSaving = false;
    }
  }
</script>

{#if editorOpen}
  <div class="h-backdrop" role="presentation" onclick={() => (editorOpen = false)}>
    <form
      class="h-modal hairline-panel"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.key === "Escape" && (editorOpen = false)}
      onsubmit={submitHabitForm}
    >
      <div class="hm-head">
        <h3>{editingHabit ? (isEn() ? "Edit habit" : "Редактировать привычку") : (isEn() ? "New habit" : "Новая привычка")}</h3>
        <button type="button" onclick={() => (editorOpen = false)}><Icon name="close" size={16} /></button>
      </div>

      <div class="hm-name-row">
        <input class="hm-ico-inp" type="text" maxlength="4" bind:value={fIcon} />
        <input class="hm-inp" type="text" bind:value={fName} placeholder={isEn() ? "Habit name..." : "Название привычки..."} autofocus required />
      </div>
      <div class="hm-chips">
        {#each habitEmojis as em}
          <button type="button" class:active={fIcon === em} onclick={() => (fIcon = em)}>{em}</button>
        {/each}
      </div>

      <div class="hm-colors">
        {#each habitColors as c}
          <button type="button" class="h-sw" class:active={fColor === c} style="background: {c};" onclick={() => (fColor = c)} aria-label={c}></button>
        {/each}
        <input type="color" bind:value={fColor} class="hm-c-nat" />
      </div>

      <div class="hm-grid">
        <label>
          <span>{isEn() ? "Section" : "Секция"}</span>
          <select bind:value={fSection}>
            <option value="Утро">{isEn() ? "Morning" : "Утро"}</option>
            <option value="День">{isEn() ? "Day" : "День"}</option>
            <option value="Вечер">{isEn() ? "Evening" : "Вечер"}</option>
            <option value="Другие">{isEn() ? "Other" : "Другие"}</option>
          </select>
        </label>
        <label>
          <span>{isEn() ? "Frequency" : "Частота"}</span>
          <select bind:value={fRepeat}>
            <option value="RRULE:FREQ=DAILY">{isEn() ? "Daily" : "Ежедневно"}</option>
            <option value="RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR">{isEn() ? "Weekdays" : "По будням"}</option>
            <option value="RRULE:FREQ=WEEKLY;BYDAY=MO,WE,FR">{isEn() ? "Mon / Wed / Fri" : "Пн / Ср / Пт"}</option>
            <option value="RRULE:FREQ=WEEKLY">{isEn() ? "Weekly" : "Еженедельно"}</option>
          </select>
        </label>
      </div>

      <div class="hm-grid three">
        <label>
          <span>{isEn() ? "Daily goal" : "Дневная цель"}</span>
          <input type="number" min="1" max="1000" bind:value={fGoal} />
        </label>
        <label>
          <span>{isEn() ? "Step" : "Шаг"}</span>
          <input type="number" min="1" max="100" bind:value={fStep} />
        </label>
        <label>
          <span>{isEn() ? "Unit" : "Ед. измерения"}</span>
          <input type="text" bind:value={fUnit} placeholder={isEn() ? "times, L, min" : "раз, л, мин"} />
        </label>
      </div>

      <div class="hm-grid">
        <label>
          <span>{isEn() ? "Start date" : "Дата начала"}</span>
          <input type="date" bind:value={fStartDate} />
        </label>
        <label>
          <span>{isEn() ? "Target days" : "Цель в днях"}</span>
          <select value={fTargetDays ?? ""} onchange={(e) => { const v = (e.currentTarget as HTMLSelectElement).value; fTargetDays = v ? Number(v) : null; }}>
            <option value="">{isEn() ? "Forever" : "Вечно"}</option>
            <option value="7">{isEn() ? "7 days" : "7 дней"}</option>
            <option value="21">{isEn() ? "21 days" : "21 день"}</option>
            <option value="30">{isEn() ? "30 days" : "30 дней"}</option>
            <option value="66">{isEn() ? "66 days" : "66 дней"}</option>
            <option value="100">{isEn() ? "100 days" : "100 дней"}</option>
          </select>
        </label>
      </div>

      <div class="hm-grid">
        <label>
          <span>{isEn() ? "Reminders (HH:MM, comma-separated)" : "Напоминания (HH:MM через запятую)"}</span>
          <input type="text" bind:value={fReminders} placeholder="09:00, 21:00" />
        </label>
        <label>
          <span>{isEn() ? "Encouragement quote" : "Мотивационная фраза"}</span>
          <input type="text" bind:value={fEncouragement} placeholder={isEn() ? "One step at a time!" : "Шаг за шагом к цели!"} />
        </label>
      </div>

      <label class="hm-sw-row">
        <span>{isEn() ? "Habit journal (mood notes)" : "Журнал привычки (заметки настроения)"}</span>
        <input class="hm-chk" type="checkbox" bind:checked={fAutoJournal} />
      </label>

      {#if (store.appPrefs.jedi_mode ?? "off") !== "off" || fJediKind !== "practice" || fInputMode !== "boolean"}
        <div class="hm-grid">
          <label>
            <span>{isEn() ? "Experiment type" : "Тип в дневнике"}</span>
            <select bind:value={fJediKind}>
              <option value="practice">{isEn() ? "Practice" : "Практика"}</option>
              <option value="vaccine">{isEn() ? "Vaccine" : "Вакцина"}</option>
              <option value="indicator">{isEn() ? "Indicator" : "Индикатор"}</option>
            </select>
          </label>
          <label>
            <span>{isEn() ? "Input mode" : "Формат ввода"}</span>
            <select bind:value={fInputMode}>
              <option value="boolean">{isEn() ? "Yes / No" : "Да / Нет"}</option>
              <option value="scale_1_10">{isEn() ? "Scale 1–10" : "Шкала 1–10"}</option>
              <option value="number">{isEn() ? "Number" : "Число"}</option>
            </select>
          </label>
        </div>
      {/if}

      <div class="hm-acts">
        <button type="button" class="btn-sec" onclick={() => (editorOpen = false)}>{isEn() ? "Cancel" : "Отмена"}</button>
        <button type="submit" class="btn-pri">{isEn() ? "Save" : "Сохранить"}</button>
      </div>
    </form>
  </div>
{/if}

{#if journalOpen && journalHabit}
  <div class="h-backdrop" role="presentation" onclick={() => (journalOpen = false)}>
    <form
      class="h-modal small hairline-panel"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.key === "Escape" && (journalOpen = false)}
      onsubmit={submitJournal}
    >
      <div class="hm-head">
        <h3>{isEn() ? "Journal" : "Дневник"}: {journalHabit.icon || "✨"} {journalHabit.name}</h3>
        <button type="button" onclick={() => (journalOpen = false)}><Icon name="close" size={16} /></button>
      </div>
      <div class="mood-row">
        {#each moodChoices as mc (mc.key)}
          <button
            type="button"
            class="mood-btn"
            class:active={jMood === mc.key}
            onclick={() => (jMood = mc.key)}
            title={mc.label}
          >
            <span>{mc.emoji}</span> <span>{mc.label}</span>
          </button>
        {/each}
      </div>
      <textarea
        class="hm-textarea"
        rows="4"
        bind:value={jNote}
        placeholder={isEn() ? "How did today go? What helped or got in the way..." : "Как прошёл сегодняшний подход? Что помогло или помешало..."}
        autofocus
      ></textarea>
      <div class="hm-acts">
        <button type="button" class="btn-sec" onclick={() => (journalOpen = false)}>{isEn() ? "Cancel" : "Отмена"}</button>
        <button type="submit" class="btn-pri" disabled={jSaving || !jNote.trim()}>{isEn() ? "Save entry" : "Сохранить запись"}</button>
      </div>
    </form>
  </div>
{/if}

<style>
  .h-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(4, 4, 6, 0.78);
    display: grid;
    place-items: center;
    z-index: 260;
  }
  .h-modal {
    width: min(520px, calc(100vw - 16px));
    max-width: calc(100vw - 16px);
    box-sizing: border-box;
    max-width: 95vw;
    max-height: 88dvh;
    overflow-y: auto;
    background: var(--bg-elevated);
    border-radius: 16px;
    padding: 18px 20px;
    display: flex;
    flex-direction: column;
    gap: 11px;
  }
  .h-modal.small { width: 440px; }
  .hm-head { display: flex; justify-content: space-between; align-items: center; }
  .hm-head h3 { margin: 0; font-size: var(--fs-modal-title); }
  .hm-name-row { display: flex; gap: 8px; }
  .hm-ico-inp {
    width: 42px;
    text-align: center;
    font-size: 18px;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 8px;
  }
  .hm-inp {
    flex: 1;
    height: 36px;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 8px;
    padding: 0 10px;
    font-size: 13.5px;
    color: var(--ink-primary);
  }
  .hm-textarea {
    width: 100%;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 8px;
    padding: 8px 10px;
    font-size: 13px;
    color: var(--ink-primary);
    resize: vertical;
  }
  .hm-chips { display: flex; flex-wrap: wrap; gap: 4px; }
  .hm-chips button {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
  }
  .hm-chips button.active { border-color: var(--accent-border); background: var(--accent-soft); }
  .hm-colors { display: flex; align-items: center; gap: 7px; }
  .h-sw { width: 20px; height: 20px; border-radius: 50%; border: 2px solid transparent; }
  .h-sw.active { border-color: #fff; box-shadow: 0 0 0 2px var(--accent); }
  .hm-c-nat { width: 24px; height: 20px; background: transparent; border: none; padding: 0; }
  .hm-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
  .hm-grid.three { grid-template-columns: 1fr 1fr 1fr; }
  .hm-grid label { display: flex; flex-direction: column; gap: 4px; font-size: 11.5px; color: var(--ink-muted); }
  .hm-grid input, .hm-grid select {
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 7px;
    padding: 6px 8px;
    font-size: 12.5px;
    color: var(--ink-primary);
  }
  .hm-sw-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12.5px;
    color: var(--ink-secondary);
  }
  .mood-row { display: flex; flex-wrap: wrap; gap: 5px; }
  .mood-btn {
    padding: 4px 9px;
    border-radius: 99px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .mood-btn.active { border-color: var(--accent-border); background: var(--accent-soft); color: var(--accent-text); }
  .hm-acts { display: flex; justify-content: flex-end; gap: 8px; margin-top: 4px; }
  .btn-sec {
    padding: 7px 14px;
    border-radius: 8px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-default);
    color: var(--ink-primary);
  }
  .btn-pri {
    padding: 7px 16px;
    border-radius: 8px;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    font-weight: 600;
  }
  .btn-pri:hover:not(:disabled) {
    background: var(--btn-primary-hover);
  }
  .btn-pri:disabled { opacity: 0.45; cursor: default; }
</style>
