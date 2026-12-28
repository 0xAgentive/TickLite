<script lang="ts">
  import { isEn, t } from "../i18n.svelte";
  import { store } from "../store.svelte";
  import {
    buildRrule,
    formatRruleHuman,
    parseRrule,
    previewNextDates,
    type RecurrenceFreq,
  } from "../recurrenceFormat";
  import Icon from "./Icon.svelte";

  let {
    value = null,
    baseDate = null,
    repeatMode,
    onApply,
    onClose,
  }: {
    value: string | null;
    baseDate?: string | null;
    repeatMode?: "calendar" | "after_completion" | string;
    onApply: (rrule: string | null, mode?: "calendar" | "after_completion") => void;
    onClose: () => void;
  } = $props();

  let presets = $derived<{ label: string; rrule: string | null }[]>([
    { label: isEn() ? "Don't repeat" : "Не повторять", rrule: null },
    { label: isEn() ? "Daily" : "Ежедневно", rrule: "RRULE:FREQ=DAILY;INTERVAL=1" },
    { label: isEn() ? "Weekdays (Mon–Fri)" : "По будням (Пн–Пт)", rrule: "RRULE:FREQ=WEEKLY;INTERVAL=1;BYDAY=MO,TU,WE,TH,FR" },
    { label: isEn() ? "Weekly" : "Еженедельно", rrule: "RRULE:FREQ=WEEKLY;INTERVAL=1" },
    { label: isEn() ? "Monthly" : "Ежемесячно", rrule: "RRULE:FREQ=MONTHLY;INTERVAL=1" },
    { label: isEn() ? "Yearly" : "Ежегодно", rrule: "RRULE:FREQ=YEARLY;INTERVAL=1" },
  ]);

  let weekdays = $derived([
    { code: "MO", label: isEn() ? "Mon" : "Пн" },
    { code: "TU", label: isEn() ? "Tue" : "Вт" },
    { code: "WE", label: isEn() ? "Wed" : "Ср" },
    { code: "TH", label: isEn() ? "Thu" : "Чт" },
    { code: "FR", label: isEn() ? "Fri" : "Пт" },
    { code: "SA", label: isEn() ? "Sat" : "Сб" },
    { code: "SU", label: isEn() ? "Sun" : "Вс" },
  ]);

  let tab = $state<"presets" | "custom">("presets");
  let freq = $state<RecurrenceFreq>("MONTHLY");
  let interval = $state(1);
  let selectedDays = $state<string[]>(["MO"]);
  let selectedMonthDays = $state<number[]>([]);
  let localMode = $state<"calendar" | "after_completion">("calendar");

  $effect(() => {
    if (value) {
      localMode = repeatMode === "after_completion" ? "after_completion" : "calendar";
    } else if ((store.appPrefs.jedi_mode ?? "off") !== "off") {
      localMode = "after_completion";
    } else {
      localMode = "calendar";
    }
  });

  $effect(() => {
    const p = parseRrule(value);
    if (p && !p.isErule) {
      freq = p.freq;
      interval = p.interval;
      selectedDays = p.byDay.length > 0 ? p.byDay.map((d) => d.slice(-2)) : ["MO"];
      selectedMonthDays = [...p.byMonthDay];
      if (
        p.interval > 1 ||
        p.byMonthDay.length > 0 ||
        (p.freq === "WEEKLY" && p.byDay.length > 0 && p.byDay.length !== 5)
      ) {
        tab = "custom";
      }
    }
  });

  function toggleWeekday(code: string) {
    if (selectedDays.includes(code)) {
      if (selectedDays.length > 1) selectedDays = selectedDays.filter((d) => d !== code);
    } else {
      selectedDays = [...selectedDays, code];
    }
  }

  function toggleMonthDay(day: number) {
    if (selectedMonthDays.includes(day)) {
      selectedMonthDays = selectedMonthDays.filter((d) => d !== day);
    } else {
      selectedMonthDays = [...selectedMonthDays, day];
    }
  }

  let customRrule = $derived(
    buildRrule({
      freq,
      interval,
      byDay: freq === "WEEKLY" ? selectedDays : undefined,
      byMonthDay: freq === "MONTHLY" ? selectedMonthDays : undefined,
    }),
  );
  let previewDates = $derived(previewNextDates(customRrule, baseDate, 3));
</script>

<div class="rec-pop hairline-panel" role="dialog" aria-label={isEn() ? "Recurrence settings" : "Настройка повторения"} onclick={(e) => e.stopPropagation()}>
  <div class="rec-tabs">
    <button type="button" class:active={tab === "presets"} onclick={() => (tab = "presets")}>{isEn() ? "Presets" : "Пресеты"}</button>
    <button type="button" class:active={tab === "custom"} onclick={() => (tab = "custom")}>{isEn() ? "Custom" : "Настроить"}</button>
    <button type="button" class="rec-x" onclick={onClose} title={isEn() ? "Close" : "Закрыть"}><Icon name="close" size={12} /></button>
  </div>

  {#if tab === "presets"}
    <div class="rec-presets">
      {#each presets as pr (pr.rrule ?? "none")}
        <button
          type="button"
          class="rec-preset-btn"
          class:active={(value || null) === pr.rrule}
          onclick={() => {
            onApply(pr.rrule, pr.rrule ? localMode : "calendar");
            onClose();
          }}
        >
          <span>{pr.label}</span>
          {#if (value || null) === pr.rrule}
            <Icon name="check" size={13} color="var(--accent-text)" />
          {/if}
        </button>
      {/each}
    </div>
  {:else}
    <div class="rec-custom">
      <div class="rec-row">
        <span class="rec-lbl">{isEn() ? "Every" : "Каждые"}</span>
        <input class="rec-num tabular" type="number" min="1" max="99" bind:value={interval} />
        <select class="rec-sel" bind:value={freq}>
          <option value="DAILY">{isEn() ? "day(s)" : "дн."}</option>
          <option value="WEEKLY">{isEn() ? "wk(s)" : "нед."}</option>
          <option value="MONTHLY">{isEn() ? "mo(s)" : "мес."}</option>
          <option value="YEARLY">{isEn() ? "yr(s)" : "г."}</option>
        </select>
      </div>

      {#if freq === "WEEKLY"}
        <div class="rec-wd-row">
          {#each weekdays as wd (wd.code)}
            <button
              type="button"
              class="rec-wd-btn"
              class:active={selectedDays.includes(wd.code)}
              onclick={() => toggleWeekday(wd.code)}
            >
              {wd.label}
            </button>
          {/each}
        </div>
      {/if}

      {#if freq === "MONTHLY"}
        <div class="rec-md-head">
          <span class="rec-lbl">{isEn() ? "Days of month (multi-select):" : "Числа месяца (можно несколько):"}</span>
          {#if selectedMonthDays.length > 0}
            <button type="button" class="rec-clear-md" onclick={() => (selectedMonthDays = [])}>{isEn() ? "clear" : "сброс"}</button>
          {/if}
        </div>
        <div class="rec-md-grid tabular">
          {#each Array.from({ length: 31 }, (_, i) => i + 1) as day (day)}
            <button
              type="button"
              class="rec-md-btn"
              class:active={selectedMonthDays.includes(day)}
              onclick={() => toggleMonthDay(day)}
            >
              {day}
            </button>
          {/each}
        </div>
        <button
          type="button"
          class="rec-last-btn"
          class:active={selectedMonthDays.includes(-1)}
          onclick={() => toggleMonthDay(-1)}
        >
          {isEn() ? "Last day of month" : "Последний день месяца"}
        </button>
      {/if}

      <div class="rec-preview">
        <div class="rec-prev-title">{formatRruleHuman(customRrule)}</div>
        {#if previewDates.length > 0}
          <div class="rec-prev-dates tabular">{isEn() ? "Next" : "Далее"}: {previewDates.join(" · ")}</div>
        {/if}
      </div>

      <div class="rec-acts">
        <button
          type="button"
          class="rec-btn ghost"
          onclick={() => {
            onApply(null, "calendar");
            onClose();
          }}
        >
          {isEn() ? "Reset" : "Сбросить"}
        </button>
        <button
          type="button"
          class="rec-btn primary"
          onclick={() => {
            onApply(customRrule, localMode);
            onClose();
          }}
        >
          {isEn() ? "Apply" : "Применить"}
        </button>
      </div>
    </div>
  {/if}

  {#if (store.appPrefs.jedi_mode ?? "off") !== "off" || localMode === "after_completion"}
    <div class="rec-mode-row">
      <button
        type="button"
        class="rec-mode-btn"
        class:active={localMode === "after_completion"}
        onclick={() => (localMode = "after_completion")}
      >
        {t("jediRepeatAfterCompletion")}
      </button>
      <button
        type="button"
        class="rec-mode-btn"
        class:active={localMode === "calendar"}
        onclick={() => (localMode = "calendar")}
      >
        {t("jediRepeatCalendar")}
      </button>
    </div>
  {/if}

  <div class="rec-syntax-hint">
    <div class="rec-sh-title">{isEn() ? "Natural triggers (Quick-Add)" : "Триггеры в тексте (Быстрый ввод)"}</div>
    <div class="rec-sh-list">
      {#if isEn()}
        <span><code>daily</code> · <code>weekdays</code> · <code>weekends</code></span>
        <span><code>every mon and wed</code> · <code>every 2 weeks</code></span>
        <span><code>monthly on the 29th</code> · <code>last day of month</code></span>
        <span><code>yearly Jan 30</code></span>
      {:else}
        <span><code>ежедневно</code> · <code>по будням</code> · <code>по выходным</code></span>
        <span><code>по пн и ср</code> · <code>каждые 2 недели</code> · <code>раз в 3 дня</code></span>
        <span><code>ежемесячно 29-го числа</code> · <code>двадцать девятого числа</code></span>
        <span><code>в последний день месяца</code> · <code>ежегодно 30 января</code></span>
      {/if}
    </div>
  </div>
</div>

<style>
  .rec-pop {
    width: min(286px, calc(100vw - 20px));
    max-width: 100%;
    box-sizing: border-box;
    padding: 8px;
    border-radius: 10px;
    background: var(--bg-overlay, #1a1822);
    border: 1px solid var(--border-strong, rgba(255, 255, 255, 0.14));
    box-shadow: 0 12px 30px rgba(0, 0, 0, 0.55);
    display: flex;
    flex-direction: column;
    gap: 8px;
    z-index: 220;
  }
  .rec-tabs {
    display: flex;
    align-items: center;
    gap: 4px;
    border-bottom: 1px solid var(--border-subtle);
    padding-bottom: 6px;
  }
  .rec-tabs > button {
    font-size: 11.5px;
    font-weight: 600;
    padding: 3px 9px;
    border-radius: 6px;
    color: var(--ink-muted);
  }
  .rec-tabs > button.active {
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
  }
  .rec-tabs > button.rec-x {
    margin-left: auto;
    padding: 3px 5px;
    color: var(--ink-muted);
  }
  .rec-tabs > button.rec-x:hover {
    color: var(--ink-primary);
  }
  .rec-presets {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .rec-preset-btn {
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    padding: 6px 9px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--ink-primary);
    text-align: left;
  }
  .rec-preset-btn:hover {
    background: var(--bg-interactive);
  }
  .rec-preset-btn.active {
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .rec-custom {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .rec-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .rec-lbl {
    font-size: 11.5px;
    color: var(--ink-secondary);
  }
  .rec-num {
    width: 56px;
    padding: 4px 6px;
    border-radius: 6px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    color: var(--ink-primary);
    font-size: 12.5px;
  }
  .rec-sel {
    flex: 1;
    padding: 4px 6px;
    border-radius: 6px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    color: var(--ink-primary);
    font-size: 12.5px;
  }
  .rec-wd-row {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 3px;
  }
  .rec-wd-btn {
    padding: 5px 0;
    border-radius: 6px;
    font-size: 11px;
    font-weight: 600;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
  }
  .rec-wd-btn.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }
  .rec-md-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .rec-clear-md {
    font-size: 10.5px;
    color: var(--accent-text);
    padding: 1px 4px;
  }
  .rec-md-grid {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 3px;
  }
  .rec-md-btn {
    height: 26px;
    border-radius: 5px;
    font-size: 11px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
  }
  .rec-md-btn:hover {
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .rec-md-btn.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
    font-weight: 600;
  }
  .rec-last-btn {
    width: 100%;
    padding: 4px 8px;
    border-radius: 6px;
    font-size: 11.5px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
  }
  .rec-last-btn.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }
  .rec-preview {
    padding: 6px 8px;
    border-radius: 7px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .rec-prev-title {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--accent-text);
  }
  .rec-prev-dates {
    font-size: 10.5px;
    color: var(--ink-muted);
    line-height: 1.3;
  }
  .rec-acts {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }
  .rec-btn {
    padding: 5px 11px;
    border-radius: 7px;
    font-size: 12px;
    font-weight: 600;
  }
  .rec-btn.ghost {
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
  }
  .rec-btn.primary {
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
  }
  .rec-btn.primary:hover {
    background: var(--btn-primary-hover);
  }
  .rec-mode-row {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 4px;
    border-top: 1px solid var(--border-subtle);
    padding-top: 6px;
  }
  .rec-mode-btn {
    padding: 5px 6px;
    border-radius: 6px;
    font-size: 11px;
    font-weight: 600;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
  }
  .rec-mode-btn.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }
  .rec-syntax-hint {
    border-top: 1px solid var(--border-subtle);
    padding-top: 6px;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .rec-sh-title {
    font-size: 10px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.35px;
    color: var(--ink-muted);
  }
  .rec-sh-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 10.5px;
    color: var(--ink-secondary);
    line-height: 1.35;
  }
  .rec-sh-list code {
    font-family: var(--font-mono);
    font-size: 10px;
    padding: 0 3px;
    border-radius: 3px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    color: var(--accent-text);
  }
</style>
