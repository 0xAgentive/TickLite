<script lang="ts">
  import { onMount } from "svelte";

  let {
    value = null,
    allDay = true,
    lang = "ru",
    showTime = true,
    showPresets = true,
    onApply,
    onCancel,
  }: {
    value?: string | null;
    allDay?: boolean;
    lang?: string;
    showTime?: boolean;
    showPresets?: boolean;
    onApply: (iso: string | null, isAllDay: boolean) => void;
    onCancel?: () => void;
  } = $props();

  const isEn = $derived(lang === "en");
  const weekLabels = $derived(
    isEn ? ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] : ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"]
  );
  const monthNames = $derived(
    isEn
      ? ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]
      : ["Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь"]
  );

  function parseInitial(raw: string | null) {
    if (!raw) return null;
    const d = new Date(raw);
    return Number.isNaN(d.getTime()) ? null : d;
  }

  function pad(n: number) {
    return String(n).padStart(2, "0");
  }

  function fmtDateInput(d: Date, withTime: boolean) {
    const base = `${pad(d.getDate())}.${pad(d.getMonth() + 1)}.${d.getFullYear()}`;
    return withTime ? `${base} ${pad(d.getHours())}:${pad(d.getMinutes())}` : base;
  }

  let viewYear = $state(new Date().getFullYear());
  let viewMonth = $state(new Date().getMonth());
  let selDate = $state<Date | null>(new Date());
  let localAllDay = $state(true);
  let hour = $state(10);
  let minute = $state(0);
  let manualText = $state("");
  let parseErr = $state("");
  let lastSyncedKey = $state("");

  $effect(() => {
    const key = `${value ?? ""}|${allDay}|${showTime}`;
    if (key === lastSyncedKey) return;
    lastSyncedKey = key;
    const parsed = parseInitial(value);
    const base = parsed ?? new Date();
    viewYear = base.getFullYear();
    viewMonth = base.getMonth();
    selDate = parsed ?? new Date(base.getFullYear(), base.getMonth(), base.getDate());
    localAllDay = allDay;
    hour = parsed ? parsed.getHours() : 10;
    minute = parsed ? parsed.getMinutes() : 0;
    manualText = parsed ? fmtDateInput(parsed, !allDay && showTime) : "";
    parseErr = "";
  });

  const todayDate = new Date();
  todayDate.setHours(0, 0, 0, 0);

  const calendarCells = $derived.by(() => {
    const first = new Date(viewYear, viewMonth, 1);
    const startDow = (first.getDay() + 6) % 7; // Monday-first
    const daysInMonth = new Date(viewYear, viewMonth + 1, 0).getDate();
    const prevDays = new Date(viewYear, viewMonth, 0).getDate();
    const cells: Array<{ date: Date; inMonth: boolean; key: string }> = [];
    for (let i = startDow - 1; i >= 0; i--) {
      const d = new Date(viewYear, viewMonth - 1, prevDays - i);
      cells.push({ date: d, inMonth: false, key: d.toDateString() });
    }
    for (let day = 1; day <= daysInMonth; day++) {
      const d = new Date(viewYear, viewMonth, day);
      cells.push({ date: d, inMonth: true, key: d.toDateString() });
    }
    while (cells.length < 42) {
      const nextIdx = cells.length - (startDow + daysInMonth) + 1;
      const d = new Date(viewYear, viewMonth + 1, nextIdx);
      cells.push({ date: d, inMonth: false, key: d.toDateString() });
    }
    return cells;
  });

  function syncManualFromState() {
    if (!selDate) {
      manualText = "";
      return;
    }
    const d = new Date(selDate);
    if (!localAllDay && showTime) {
      d.setHours(hour, minute, 0, 0);
      manualText = fmtDateInput(d, true);
    } else {
      manualText = fmtDateInput(d, false);
    }
    parseErr = "";
  }

  function pickDay(d: Date) {
    selDate = new Date(d.getFullYear(), d.getMonth(), d.getDate());
    viewYear = d.getFullYear();
    viewMonth = d.getMonth();
    syncManualFromState();
  }

  function shiftMonth(delta: number) {
    const next = new Date(viewYear, viewMonth + delta, 1);
    viewYear = next.getFullYear();
    viewMonth = next.getMonth();
  }

  function parseManual(raw: string): { date: Date; hasTime: boolean } | null {
    const s = raw.trim();
    if (!s) return null;
    // DD.MM.YYYY [HH:MM] or YYYY-MM-DD [HH:MM]
    let m = s.match(/^(\d{1,2})\.(\d{1,2})\.(\d{4})(?:\s+(\d{1,2}):(\d{2}))?$/);
    if (m) {
      const d = new Date(Number(m[3]), Number(m[2]) - 1, Number(m[1]));
      if (Number.isNaN(d.getTime())) return null;
      if (m[4] !== undefined && m[5] !== undefined) {
        d.setHours(Math.min(23, Number(m[4])), Math.min(59, Number(m[5])), 0, 0);
        return { date: d, hasTime: true };
      }
      return { date: d, hasTime: false };
    }
    m = s.match(/^(\d{4})-(\d{1,2})-(\d{1,2})(?:[T\s]+(\d{1,2}):(\d{2}))?$/);
    if (m) {
      const d = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
      if (Number.isNaN(d.getTime())) return null;
      if (m[4] !== undefined && m[5] !== undefined) {
        d.setHours(Math.min(23, Number(m[4])), Math.min(59, Number(m[5])), 0, 0);
        return { date: d, hasTime: true };
      }
      return { date: d, hasTime: false };
    }
    return null;
  }

  function onManualInput(val: string) {
    manualText = val;
    parseErr = "";
    const parsed = parseManual(val);
    if (parsed) {
      selDate = new Date(parsed.date.getFullYear(), parsed.date.getMonth(), parsed.date.getDate());
      viewYear = parsed.date.getFullYear();
      viewMonth = parsed.date.getMonth();
      if (parsed.hasTime && showTime) {
        localAllDay = false;
        hour = parsed.date.getHours();
        minute = parsed.date.getMinutes();
      }
    }
  }

  function applySelection() {
    if (manualText.trim()) {
      const parsed = parseManual(manualText);
      if (!parsed) {
        parseErr = isEn ? "Format: DD.MM.YYYY HH:MM" : "Формат: ДД.ММ.ГГГГ ЧЧ:ММ";
        return;
      }
      selDate = new Date(parsed.date.getFullYear(), parsed.date.getMonth(), parsed.date.getDate());
      if (parsed.hasTime && showTime) {
        localAllDay = false;
        hour = parsed.date.getHours();
        minute = parsed.date.getMinutes();
      }
    }
    if (!selDate) {
      onApply(null, false);
      return;
    }
    const out = new Date(selDate.getFullYear(), selDate.getMonth(), selDate.getDate());
    if (localAllDay || !showTime) {
      out.setHours(0, 0, 0, 0);
      onApply(out.toISOString(), true);
    } else {
      out.setHours(Math.min(23, Math.max(0, hour)), Math.min(59, Math.max(0, minute)), 0, 0);
      onApply(out.toISOString(), false);
    }
  }

  function applyPreset(days: number, presetHour?: number) {
    const d = new Date();
    d.setDate(d.getDate() + days);
    selDate = new Date(d.getFullYear(), d.getMonth(), d.getDate());
    viewYear = d.getFullYear();
    viewMonth = d.getMonth();
    if (typeof presetHour === "number" && showTime) {
      localAllDay = false;
      hour = presetHour;
      minute = 0;
    } else {
      localAllDay = true;
    }
    syncManualFromState();
  }

  function sameDay(a: Date | null, b: Date): boolean {
    if (!a) return false;
    return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onCancel?.();
    } else if (e.key === "Enter") {
      e.preventDefault();
      e.stopPropagation();
      applySelection();
    }
  }

  let inputEl: HTMLInputElement | undefined = $state();
  onMount(() => {
    if (!manualText) syncManualFromState();
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="dtp-card" onkeydown={handleKeydown} onclick={(e) => e.stopPropagation()}>
  {#if showPresets}
    <div class="dtp-presets">
      <button type="button" class="dtp-chip" onclick={() => applyPreset(0)}>
        {isEn ? "Today" : "Сегодня"}
      </button>
      <button type="button" class="dtp-chip" onclick={() => applyPreset(0, 19)}>
        {isEn ? "Evening" : "Вечер"}
      </button>
      <button type="button" class="dtp-chip" onclick={() => applyPreset(1)}>
        {isEn ? "Tomorrow" : "Завтра"}
      </button>
      <button type="button" class="dtp-chip" onclick={() => applyPreset(7)}>
        {isEn ? "+7d" : "+7д"}
      </button>
      <button type="button" class="dtp-chip danger" onclick={() => onApply(null, false)}>
        {isEn ? "Clear" : "Сброс"}
      </button>
    </div>
  {/if}

  <div class="dtp-manual-wrap">
    <input
      bind:this={inputEl}
      type="text"
      class="dtp-manual-input"
      value={manualText}
      oninput={(e) => onManualInput((e.currentTarget as HTMLInputElement).value)}
      placeholder={isEn ? "DD.MM.YYYY HH:MM" : "ДД.ММ.ГГГГ ЧЧ:ММ"}
      aria-label={isEn ? "Manual date and time" : "Ручной ввод даты и времени"}
    />
    {#if parseErr}
      <div class="dtp-err">{parseErr}</div>
    {/if}
  </div>

  <div class="dtp-cal-head">
    <button type="button" class="dtp-nav" onclick={() => shiftMonth(-1)} aria-label="Prev">‹</button>
    <span class="dtp-month">{monthNames[viewMonth]} {viewYear}</span>
    <button type="button" class="dtp-nav" onclick={() => shiftMonth(1)} aria-label="Next">›</button>
  </div>

  <div class="dtp-grid dtp-dow">
    {#each weekLabels as wl}
      <span>{wl}</span>
    {/each}
  </div>

  <div class="dtp-grid">
    {#each calendarCells as cell (cell.key)}
      <button
        type="button"
        class="dtp-day"
        class:dim={!cell.inMonth}
        class:today={sameDay(cell.date, todayDate)}
        class:selected={sameDay(selDate, cell.date)}
        onclick={() => pickDay(cell.date)}
      >
        {cell.date.getDate()}
      </button>
    {/each}
  </div>

  {#if showTime}
    <div class="dtp-time-row">
      <label class="dtp-allday">
        <input
          type="checkbox"
          checked={localAllDay}
          onchange={(e) => {
            localAllDay = (e.currentTarget as HTMLInputElement).checked;
            syncManualFromState();
          }}
        />
        <span>{isEn ? "All day" : "Весь день"}</span>
      </label>
      {#if !localAllDay}
        <div class="dtp-hm">
          <input
            type="number"
            min="0"
            max="23"
            class="dtp-num"
            value={hour}
            oninput={(e) => {
              hour = Math.min(23, Math.max(0, Number((e.currentTarget as HTMLInputElement).value) || 0));
              syncManualFromState();
            }}
          />
          <span>:</span>
          <input
            type="number"
            min="0"
            max="59"
            step="5"
            class="dtp-num"
            value={minute}
            oninput={(e) => {
              minute = Math.min(59, Math.max(0, Number((e.currentTarget as HTMLInputElement).value) || 0));
              syncManualFromState();
            }}
          />
        </div>
      {/if}
    </div>
    {#if !localAllDay}
      <div class="dtp-time-chips">
        {#each [9, 12, 15, 18, 20] as h}
          <button
            type="button"
            class="dtp-tchip"
            class:active={hour === h && minute === 0}
            onclick={() => {
              hour = h;
              minute = 0;
              syncManualFromState();
            }}
          >
            {pad(h)}:00
          </button>
        {/each}
      </div>
    {/if}
  {/if}

  <div class="dtp-footer">
    {#if onCancel}
      <button type="button" class="dtp-btn ghost" onclick={onCancel}>
        {isEn ? "Cancel" : "Отмена"}
      </button>
    {/if}
    <button type="button" class="dtp-btn primary" onclick={applySelection}>
      {isEn ? "Apply" : "Применить"}
    </button>
  </div>
</div>

<style>
  .dtp-card {
    background: var(--bg-elev, #14141a);
    border: 1px solid var(--border-strong, rgba(255, 255, 255, 0.14));
    border-radius: 12px;
    padding: 10px;
    width: min(296px, calc(100vw - 20px));
    max-width: 100%;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 8px;
    color: var(--text, #f4f4f6);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55);
  }
  .dtp-presets {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .dtp-chip {
    flex: 1 1 auto;
    font-size: 11px;
    padding: 5px 6px;
    border-radius: 7px;
    border: 1px solid var(--border, rgba(255, 255, 255, 0.1));
    background: var(--bg-card, rgba(255, 255, 255, 0.04));
    color: var(--text, #f4f4f6);
    cursor: pointer;
    white-space: nowrap;
  }
  .dtp-chip:hover {
    border-color: var(--accent, #9a7ce0);
    background: color-mix(in srgb, var(--accent, #9a7ce0) 16%, transparent);
  }
  .dtp-chip.danger {
    color: #f87171;
  }
  .dtp-manual-input {
    width: 100%;
    box-sizing: border-box;
    padding: 6px 9px;
    font-size: 12px;
    border-radius: 8px;
    border: 1px solid var(--border-strong, rgba(255, 255, 255, 0.14));
    background: var(--bg-input, #0c0c10);
    color: var(--text, #f4f4f6);
    outline: none;
  }
  .dtp-manual-input:focus {
    border-color: var(--accent, #9a7ce0);
  }
  .dtp-err {
    font-size: 11px;
    color: #f87171;
    margin-top: 3px;
  }
  .dtp-cal-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 2px;
  }
  .dtp-month {
    font-size: 13px;
    font-weight: 600;
  }
  .dtp-nav {
    width: 26px;
    height: 26px;
    border-radius: 7px;
    border: 1px solid var(--border, rgba(255, 255, 255, 0.1));
    background: transparent;
    color: var(--text, #f4f4f6);
    cursor: pointer;
    font-size: 15px;
    line-height: 1;
  }
  .dtp-nav:hover {
    background: rgba(255, 255, 255, 0.08);
  }
  .dtp-grid {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 2px;
  }
  .dtp-dow span {
    text-align: center;
    font-size: 10px;
    color: var(--muted, #94a3b8);
    padding: 2px 0;
  }
  .dtp-day {
    height: 30px;
    border-radius: 7px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text, #f4f4f6);
    font-size: 12px;
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .dtp-day:hover {
    background: rgba(255, 255, 255, 0.08);
  }
  .dtp-day.dim {
    color: var(--muted, #64748b);
    opacity: 0.45;
  }
  .dtp-day.today {
    border-color: var(--accent, #9a7ce0);
    color: var(--accent, #c4b5fd);
    font-weight: 600;
  }
  .dtp-day.selected {
    background: var(--accent, #9a7ce0);
    color: #fff;
    font-weight: 600;
  }
  .dtp-time-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-top: 4px;
    border-top: 1px solid var(--border, rgba(255, 255, 255, 0.08));
  }
  .dtp-allday {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    cursor: pointer;
  }
  .dtp-hm {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .dtp-num {
    width: 44px;
    text-align: center;
    padding: 4px 2px;
    font-size: 12px;
    border-radius: 6px;
    border: 1px solid var(--border-strong, rgba(255, 255, 255, 0.14));
    background: var(--bg-input, #0c0c10);
    color: var(--text, #f4f4f6);
  }
  .dtp-time-chips {
    display: flex;
    gap: 4px;
  }
  .dtp-tchip {
    flex: 1;
    font-size: 11px;
    padding: 4px 2px;
    border-radius: 6px;
    border: 1px solid var(--border, rgba(255, 255, 255, 0.1));
    background: transparent;
    color: var(--muted, #cbd5e1);
    cursor: pointer;
  }
  .dtp-tchip.active,
  .dtp-tchip:hover {
    border-color: var(--accent, #9a7ce0);
    color: #fff;
    background: color-mix(in srgb, var(--accent, #9a7ce0) 20%, transparent);
  }
  .dtp-footer {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
    padding-top: 4px;
  }
  .dtp-btn {
    padding: 6px 12px;
    border-radius: 8px;
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    border: 1px solid transparent;
  }
  .dtp-btn.ghost {
    background: transparent;
    border-color: var(--border, rgba(255, 255, 255, 0.12));
    color: var(--text, #f4f4f6);
  }
  .dtp-btn.primary {
    background: var(--accent, #9a7ce0);
    color: #fff;
  }
</style>
