<script lang="ts">
  import { api, isTauriRuntime, type ExternalCalendarEventDto, type ItemSummaryDto } from "../api";
  import { formatDateByPrefs, formatTimeByPrefs, getLunarDayLabel } from "../dateFormat";
  import { popoverScope } from "../popover.svelte";
  import { isEn, localeCode, t } from "../i18n.svelte";
  import { platform } from "../platform.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    standalone?: boolean;
    active?: boolean;
  }

  let { standalone = false, active = true }: Props = $props();

  type CalMode = "month" | "week" | "day" | "timeline";
  let mode = $state<CalMode>("month");
  let anchor = $state(new Date());
  let includeCompleted = $state(true);
  let calItems = $state.raw<ItemSummaryDto[]>([]);
  let extEvents = $state.raw<ExternalCalendarEventDto[]>([]);
  let draggedUid = $state<string | null>(null);
  let overflowDay = $state<string | null>(null);
  let addingDayKey = $state<string | null>(null);
  let addingTitle = $state("");
  let calGridHeight = $state(680);
  let selectedDayKey = $state(store.todayKey);
  let calTouchStartX = 0;
  let calTouchStartY = 0;

  const MAX_RANGE_CACHE = 16;
  const rangeCache = new Map<
    string,
    { items: ItemSummaryDto[]; ext: ExternalCalendarEventDto[]; version: number }
  >();
  let reqSeq = 0;

  function setRangeCache(
    key: string,
    val: { items: ItemSummaryDto[]; ext: ExternalCalendarEventDto[]; version: number },
  ) {
    if (rangeCache.has(key)) rangeCache.delete(key);
    rangeCache.set(key, val);
    while (rangeCache.size > MAX_RANGE_CACHE) {
      const oldest = rangeCache.keys().next().value;
      if (oldest === undefined) break;
      rangeCache.delete(oldest);
    }
  }

  $effect(() => {
    const mobileSel =
      typeof document !== "undefined" &&
      document.documentElement.classList.contains("is-mobile-ui") &&
      selectedDayKey !== store.todayKey;
    if (!overflowDay && !addingDayKey && !mobileSel) return;
    return store.pushBackHandler(() => {
      if (overflowDay) {
        overflowDay = null;
        return true;
      }
      if (addingDayKey) {
        addingDayKey = null;
        return true;
      }
      if (
        document.documentElement.classList.contains("is-mobile-ui") &&
        selectedDayKey !== store.todayKey
      ) {
        selectedDayKey = store.todayKey;
        return true;
      }
      return false;
    });
  });

  function onCalTouchStart(e: TouchEvent) {
    if (e.touches.length !== 1) return;
    calTouchStartX = e.touches[0].clientX;
    calTouchStartY = e.touches[0].clientY;
  }

  function onCalTouchEnd(e: TouchEvent) {
    if (e.changedTouches.length !== 1) return;
    const dx = e.changedTouches[0].clientX - calTouchStartX;
    const dy = Math.abs(e.changedTouches[0].clientY - calTouchStartY);
    if (dy < 44 && Math.abs(dx) > 64) {
      shiftPeriod(dx < 0 ? 1 : -1);
    }
  }

  function openCalItem(item: ItemSummaryDto) {
    if (document.documentElement.classList.contains("is-mobile-ui") || !platform.caps.multi_window) {
      void store.openDetailOverlay(item.uid);
    } else {
      void api.openPopoutWindow("item", item.uid, item.title, false);
    }
  }

  const monthNamesRu = [
    "Январь", "Февраль", "Март", "Апрель", "Май", "Июнь",
    "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь",
  ];
  const monthNamesEn = [
    "January", "February", "March", "April", "May", "June",
    "July", "August", "September", "October", "November", "December",
  ];
  let monthNames = $derived(isEn() ? monthNamesEn : monthNamesRu);
  let weekDays = $derived(
    isEn()
      ? store.appPrefs.date_time.start_of_week === "sun"
        ? ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
        : ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
      : store.appPrefs.date_time.start_of_week === "sun"
        ? ["Вс", "Пн", "Вт", "Ср", "Чт", "Пт", "Сб"]
        : ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"],
  );
  let selectedDayDate = $derived.by(() => {
    const [y, m, d] = selectedDayKey.split("-").map(Number);
    return new Date(y || anchor.getFullYear(), (m || 1) - 1, d || 1);
  });

  function dayKey(d: Date): string {
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  }

  function isoWeekNumber(d: Date): number {
    const tmp = new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()));
    tmp.setUTCDate(tmp.getUTCDate() + 4 - (tmp.getUTCDay() || 7));
    const yearStart = new Date(Date.UTC(tmp.getUTCFullYear(), 0, 1));
    return Math.ceil(((tmp.getTime() - yearStart.getTime()) / 86_400_000 + 1) / 7);
  }

  function startOfWeekCfg(d: Date): Date {
    const c = new Date(d.getFullYear(), d.getMonth(), d.getDate());
    if (store.appPrefs.date_time.start_of_week === "sun") {
      c.setDate(c.getDate() - c.getDay());
    } else {
      const dow = (c.getDay() + 6) % 7;
      c.setDate(c.getDate() - dow);
    }
    return c;
  }

  let gridDates = $derived.by(() => {
    if (mode === "day") {
      return [new Date(anchor.getFullYear(), anchor.getMonth(), anchor.getDate())];
    }
    if (mode === "timeline") {
      const start = new Date(anchor.getFullYear(), anchor.getMonth(), anchor.getDate());
      start.setDate(start.getDate() - 2);
      return Array.from({ length: 14 }, (_, i) => {
        const d = new Date(start);
        d.setDate(start.getDate() + i);
        return d;
      });
    }
    if (mode === "week") {
      const start = startOfWeekCfg(anchor);
      return Array.from({ length: 7 }, (_, i) => {
        const d = new Date(start);
        d.setDate(start.getDate() + i);
        return d;
      });
    }
    const first = new Date(anchor.getFullYear(), anchor.getMonth(), 1);
    const gridStart = startOfWeekCfg(first);
    return Array.from({ length: 42 }, (_, i) => {
      const d = new Date(gridStart);
      d.setDate(gridStart.getDate() + i);
      return d;
    });
  });

  async function loadRange(force = false) {
    if (gridDates.length === 0) return;
    const startMs = gridDates[0].getTime();
    const endDate = new Date(gridDates[gridDates.length - 1]);
    endDate.setDate(endDate.getDate() + 1);
    const endMs = endDate.getTime();
    const cacheKey = `${startMs}:${endMs}:${includeCompleted}`;
    const ver = store.dataVersion;
    const seq = ++reqSeq;

    const cached = rangeCache.get(cacheKey);
    if (cached) {
      setRangeCache(cacheKey, cached);
      calItems = cached.items;
      extEvents = cached.ext;
      if (!force && cached.version === ver) {
        return;
      }
    }

    const [items, ext] = await Promise.all([
      api.queryCalendarRange(startMs, endMs, includeCompleted),
      api.listExternalCalendarEvents(startMs, endMs),
    ]);
    if (seq !== reqSeq) return;
    calItems = items;
    extEvents = ext;
    setRangeCache(cacheKey, { items, ext, version: ver });
  }

  $effect(() => {
    if (!active) return;
    void mode;
    void anchor;
    void includeCompleted;
    void store.dataVersion;
    void loadRange();
  });

  let listColorMap = $derived.by(() => {
    const m = new Map<string, string | null>();
    for (const l of store.sidebar?.lists ?? []) {
      m.set(l.uid, l.color);
    }
    return m;
  });

  let itemsByDay = $derived.by(() => {
    const map = new Map<string, ItemSummaryDto[]>();
    for (const it of calItems) {
      if (!it.due_at) continue;
      const d = new Date(it.due_at);
      if (Number.isNaN(d.getTime())) continue;
      const k = dayKey(d);
      const arr = map.get(k) ?? [];
      arr.push(it);
      map.set(k, arr);
    }
    return map;
  });

  let extByDay = $derived.by(() => {
    const map = new Map<string, ExternalCalendarEventDto[]>();
    for (const ev of extEvents) {
      const d = new Date(ev.start_at);
      if (Number.isNaN(d.getTime())) continue;
      const k = dayKey(d);
      const arr = map.get(k) ?? [];
      arr.push(ev);
      map.set(k, arr);
    }
    return map;
  });

  let selectedDayTasks = $derived(itemsByDay.get(selectedDayKey) ?? []);
  let selectedDayExt = $derived(extByDay.get(selectedDayKey) ?? []);

  let timelineBars = $derived.by(() => {
    if (gridDates.length === 0) return [];
    const winStart = new Date(gridDates[0].getFullYear(), gridDates[0].getMonth(), gridDates[0].getDate()).getTime();
    const dayMs = 86_400_000;
    const totalDays = gridDates.length;
    return calItems
      .map((it) => {
        const endRef = it.due_at ? new Date(it.due_at) : null;
        if (!endRef || Number.isNaN(endRef.getTime())) return null;
        const startRef = it.start_at ? new Date(it.start_at) : endRef;
        const sDay = new Date(startRef.getFullYear(), startRef.getMonth(), startRef.getDate()).getTime();
        const eDay = new Date(endRef.getFullYear(), endRef.getMonth(), endRef.getDate()).getTime();
        const sIdx = Math.max(0, Math.floor((sDay - winStart) / dayMs));
        const eIdx = Math.min(totalDays - 1, Math.max(sIdx, Math.floor((eDay - winStart) / dayMs)));
        return {
          item: it,
          startCol: sIdx + 1,
          spanCols: Math.max(1, eIdx - sIdx + 1),
        };
      })
      .filter((x): x is NonNullable<typeof x> => Boolean(x));
  });

  function shiftPeriod(delta: number) {
    const d = new Date(anchor);
    if (mode === "month") {
      d.setDate(1);
      d.setMonth(d.getMonth() + delta);
    } else if (mode === "week" || mode === "timeline") d.setDate(d.getDate() + delta * 7);
    else d.setDate(d.getDate() + delta);
    anchor = d;
  }

  function createOnDay(k: string) {
    addingDayKey = k;
    addingTitle = "";
  }

  async function submitDayQuickAdd(d: Date, e: Event) {
    e.preventDefault();
    const title = addingTitle.trim();
    addingDayKey = null;
    addingTitle = "";
    if (!title) return;
    const dueIso = new Date(d.getFullYear(), d.getMonth(), d.getDate(), 0, 0, 0).toISOString();
    await store.quickAdd(title, { dueAt: dueIso, allDay: true, ignoreViewContext: true });
    await loadRange(true);
  }

  function pillTime(item: ItemSummaryDto): string {
    if (item.all_day || !item.due_at) return "";
    const d = new Date(item.due_at);
    if (Number.isNaN(d.getTime())) return "";
    if (d.getHours() === 0 && d.getMinutes() === 0) return "";
    return formatTimeByPrefs(d, store.appPrefs.date_time);
  }

  async function dropOnDay(d: Date) {
    if (!draggedUid) return;
    const uid = draggedUid;
    draggedUid = null;
    const existing = calItems.find((x) => x.uid === uid);
    let hours = 0;
    let mins = 0;
    let keepAllDay = true;
    if (existing && !existing.all_day && existing.due_at) {
      const prev = new Date(existing.due_at);
      if (!Number.isNaN(prev.getTime())) {
        hours = prev.getHours();
        mins = prev.getMinutes();
        keepAllDay = false;
      }
    }
    const dueIso = new Date(d.getFullYear(), d.getMonth(), d.getDate(), hours, mins, 0).toISOString();
    await api.setItemDue(uid, dueIso, keepAllDay);
    await store.refreshAfterMutation(uid);
    await loadRange(true);
  }

  function pillBg(item: ItemSummaryDto): string {
    const listCol = listColorMap.get(item.list_uid);
    if (listCol) return `${listCol}28`;
    if (item.priority === "high") return "color-mix(in srgb, var(--danger) 18%, transparent)";
    return "var(--accent-soft)";
  }

  function pillBorder(item: ItemSummaryDto): string {
    const listCol = listColorMap.get(item.list_uid);
    if (listCol) return listCol;
    if (item.priority === "high") return "var(--danger)";
    return "var(--accent)";
  }

  function fmtEventsCount(n: number): string {
    if (isEn()) return n === 1 ? "1 event" : `${n} events`;
    const m10 = n % 10;
    const m100 = n % 100;
    const word = m10 === 1 && m100 !== 11 ? "событие" : m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14) ? "события" : "событий";
    return `${n} ${word}`;
  }

  let todayKey = $derived(store.todayKey);
</script>

<section class="cal-shell">
  <header class="cal-head" class:with-wc={isTauriRuntime() && platform.caps.is_desktop && !standalone} data-tauri-drag-region>
    <div class="cal-nav" data-tauri-drag-region>
      <button
        type="button"
        class="mobile-menu-btn"
        onclick={() => (store.mobileDrawerOpen = !store.mobileDrawerOpen)}
        aria-label={t("openMenu")}
      >
        <Icon name="menu" size={20} />
      </button>
      <h2>{monthNames[anchor.getMonth()]} {anchor.getFullYear()}</h2>
      <div class="nav-btns">
        <button onclick={() => shiftPeriod(-1)} title={t("back")}><Icon name="chevron-left" size={14} /></button>
        <button onclick={() => { anchor = new Date(); selectedDayKey = store.todayKey; }}>{t("today")}</button>
        <button onclick={() => shiftPeriod(1)} title="→"><Icon name="chevron-right" size={14} /></button>
      </div>
    </div>

    <div class="cal-right">
      <label class="comp-toggle">
        <input type="checkbox" bind:checked={includeCompleted} />
        {t("completedToggle")}
      </label>
      {#if store.appPrefs.enabled_modules.ai_agent}
        <button
          type="button"
          class="cal-ai-btn"
          onclick={() => store.openAiPanel("calendar", null, isEn() ? "Calendar & Schedule" : "Календарь и расписание")}
          title={isEn() ? "Calendar AI assistant" : "AI-ассистент по календарю"}
        >
          <Icon name="sparkles" size={13} color="var(--accent)" />
          <span>AI</span>
        </button>
      {/if}
      <div class="mode-seg">
        <button class:active={mode === "month"} onclick={() => (mode = "month")}>{t("month")}</button>
        <button class:active={mode === "week"} onclick={() => (mode = "week")}>{t("weekShort")}</button>
        <button class:active={mode === "day"} onclick={() => (mode = "day")}>{t("day")}</button>
        <button class:active={mode === "timeline"} onclick={() => (mode = "timeline")}>{t("agenda")}</button>
      </div>
    </div>
  </header>

  {#if mode === "timeline"}
    <div class="tl-scroll">
      <div class="tl-header">
        {#each gridDates as td (dayKey(td))}
          {@const isToday = dayKey(td) === todayKey}
          <div class="tl-day-hd tabular" class:today={isToday}>
            <span>{td.toLocaleDateString(localeCode(), { weekday: "short" })}</span>
            <b>{td.getDate()}</b>
          </div>
        {/each}
      </div>
      <div class="tl-rows">
        {#each timelineBars as bar (bar.item.uid)}
          <div class="tl-lane">
            <button
              class="tl-bar"
              class:done={bar.item.status === "completed"}
              style="grid-column: {bar.startCol} / span {bar.spanCols}; background: {pillBg(bar.item)}; border-left: 3px solid {pillBorder(bar.item)};"
              onclick={() => openCalItem(bar.item)}
            >
              <span class="truncate">{bar.item.title}</span>
            </button>
          </div>
        {/each}
        {#if timelineBars.length === 0}
          <div class="tl-empty">{t("noEventsIn14Days")}</div>
        {/if}
      </div>
    </div>
    <div class="mobile-tl-agenda">
      {#each gridDates as td (dayKey(td))}
        {@const tk = dayKey(td)}
        {@const dayTasks = itemsByDay.get(tk) ?? []}
        {@const dayExt = extByDay.get(tk) ?? []}
        {#if dayTasks.length > 0 || dayExt.length > 0 || tk === todayKey}
          <div class="mtl-day" class:is-today={tk === todayKey}>
            <div class="mtl-day-hd">
              <span>{td.toLocaleDateString(localeCode(), { weekday: "short", day: "numeric", month: "short" })}</span>
              <button type="button" class="mag-add-btn" onclick={() => createOnDay(tk)} title={t("add")} aria-label={t("add")}>
                <Icon name="plus" size={14} />
              </button>
            </div>
            {#if addingDayKey === tk}
              <form class="cell-quick-form mag-quick-form" onsubmit={(e) => submitDayQuickAdd(td, e)}>
                <input
                  type="text"
                  bind:value={addingTitle}
                  placeholder={t("taskPlaceholder")}
                  autofocus
                  onblur={() => (addingDayKey = null)}
                  onkeydown={(e) => e.key === "Escape" && (addingDayKey = null)}
                />
              </form>
            {/if}
            {#each dayExt as ev (ev.id)}
              <div class="mag-row" style="border-left-color: {ev.color || 'var(--accent)'}">
                <div class="mag-title truncate">{ev.title}</div>
                {#if ev.location}<div class="mag-sub truncate">{ev.location}</div>{/if}
              </div>
            {/each}
            {#each dayTasks as it (it.uid)}
              {@const tm = pillTime(it)}
              <button type="button" class="mag-row" class:done={it.status === "completed"} style="border-left-color: {pillBorder(it)}" onclick={() => openCalItem(it)}>
                <div class="mag-title truncate">{it.title}</div>
                <div class="mag-sub tabular">{tm || it.list_name || t("tasks")}</div>
              </button>
            {/each}
            {#if dayTasks.length === 0 && dayExt.length === 0}
              <div class="mtl-empty-day">{t("noEventsToday")}</div>
            {/if}
          </div>
        {/if}
      {/each}
    </div>
  {:else}
    {#if mode === "month" || mode === "week"}
      <div class="dow-row">
        {#each weekDays as wd}
          <div class="dow-cell">{wd}</div>
        {/each}
      </div>
    {/if}

    <div class="cal-grid" class:week-grid={mode === "week"} class:day-grid={mode === "day"} bind:clientHeight={calGridHeight} ontouchstart={onCalTouchStart} ontouchend={onCalTouchEnd}>
      {#each gridDates as d, idx (dayKey(d))}
        {@const k = dayKey(d)}
        {@const dayList = itemsByDay.get(k) ?? []}
        {@const dayExt = extByDay.get(k) ?? []}
        {@const isToday = k === todayKey}
        {@const isSelected = k === selectedDayKey}
        {@const otherMonth = mode === "month" && d.getMonth() !== anchor.getMonth()}
        {@const showW = store.appPrefs.date_time.show_week_numbers && (mode === "day" || idx % 7 === 0)}
        {@const monthRowH = Math.max(116, Math.floor(calGridHeight / 6))}
        {@const monthAvailH = Math.max(46, monthRowH - 38)}
        {@const extShown = mode === "month" ? dayExt.slice(0, 1) : dayExt.slice(0, 6)}
        {@const maxTaskSlots = mode === "month" ? Math.max(1, Math.floor((monthAvailH - (extShown.length > 0 ? 21 : 0)) / 23)) : dayList.length}
        {@const hasOverflow = mode === "month" && dayList.length > maxTaskSlots}
        {@const visibleTaskCount = hasOverflow ? Math.max(1, maxTaskSlots - 1) : dayList.length}
        <div
          class="day-cell"
          class:other-month={otherMonth}
          class:is-today={isToday}
          class:is-selected={isSelected}
          role="region"
          onclick={() => (selectedDayKey = k)}
          ondragover={(e) => e.preventDefault()}
          ondrop={() => dropOnDay(d)}
        >
          <div class="cell-head">
            <div class="cell-head-l">
              <span class="day-num tabular" class:today-badge={isToday}>{d.getDate()}</span>
              {#if store.appPrefs.date_time.extra_calendar === "lunar"}
                <span class="lunar-lbl" title="Lunar">{getLunarDayLabel(d)}</span>
              {/if}
              {#if showW}
                <span class="week-num tabular">W{isoWeekNumber(d)}</span>
              {/if}
            </div>
            <button class="cell-add" onclick={(e) => { e.stopPropagation(); createOnDay(k); }} title={t("add")}>
              <Icon name="plus" size={13} />
            </button>
          </div>
          {#if dayList.length > 0 || dayExt.length > 0}
            <div class="mobile-day-dots" aria-hidden="true">
              {#each [...dayExt.slice(0, 2).map((e) => e.color || "var(--accent)"), ...dayList.slice(0, 4).map((x) => pillBorder(x))].slice(0, 4) as dotCol}
                <span class="m-dot" style="background: {dotCol};"></span>
              {/each}
            </div>
          {/if}

          {#if addingDayKey === k}
            <form class="cell-quick-form" onsubmit={(e) => submitDayQuickAdd(d, e)}>
              <input
                type="text"
                bind:value={addingTitle}
                placeholder={t("taskPlaceholder")}
                autofocus
                onblur={() => (addingDayKey = null)}
                onkeydown={(e) => e.key === "Escape" && (addingDayKey = null)}
              />
            </form>
          {/if}

          <div class="cell-items">
            {#each extShown as ev (ev.id)}
              <div class="ext-pill" style="border-left: 2.5px solid {ev.color || 'var(--accent)'}" title={ev.location || ev.provider}>
                <span class="truncate">{ev.title}</span>
              </div>
            {/each}
            {#each (mode === "month" ? dayList.slice(0, visibleTaskCount) : dayList) as it (it.uid)}
              {@const tm = pillTime(it)}
              <div
                class="cal-pill"
                class:done={it.status === "completed"}
                style="background: {pillBg(it)}; border-left: 2.5px solid {pillBorder(it)};"
                draggable={platform.caps.is_desktop}
                role="button"
                tabindex="0"
                ondragstart={() => (draggedUid = it.uid)}
                onclick={() => openCalItem(it)}
                onkeydown={(e) => e.key === "Enter" && openCalItem(it)}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  store.contextMenu = { x: e.clientX, y: e.clientY, item: it };
                }}
              >
                <button
                  class="cal-chk"
                  onclick={async (e) => {
                    e.stopPropagation();
                    await store.toggleComplete(it.uid);
                    await loadRange(true);
                  }}
                  title={isEn() ? "Mark complete" : "Отметить"}
                >
                  {#if it.status === "completed"}<Icon name="check" size={9} strokeWidth={2.5} />{/if}
                </button>
                <span class="truncate cal-t">{it.title}</span>
                {#if tm}
                  <span class="cal-tm tabular">{tm}</span>
                {/if}
              </div>
            {/each}

            {#if hasOverflow}
              <button
                type="button"
                class="more-link tabular"
                data-popover-id={`cal-overflow-${k}`}
                onclick={() => (overflowDay = overflowDay === k ? null : k)}
              >
                +{dayList.length - visibleTaskCount} {t("moreShort")}
              </button>
            {/if}
          </div>

          {#if overflowDay === k}
            <div
              class="overflow-pop hairline-panel"
              class:pop-up={mode === "month" && idx >= 28}
              use:popoverScope={{
                id: `cal-overflow-${k}`,
                open: overflowDay === k,
                close: () => (overflowDay = null),
              }}
            >
              <div class="ov-head">
                <span>{formatDateByPrefs(d, store.appPrefs.date_time, false)}</span>
                <button onclick={() => (overflowDay = null)}><Icon name="close" size={13} /></button>
              </div>
              {#each dayList as it (it.uid)}
                <button class="cal-pill" class:done={it.status === "completed"} onclick={() => openCalItem(it)}>
                  <span class="truncate cal-t">{it.title}</span>
                </button>
              {/each}
            </div>
          {/if}
        </div>
      {/each}
    </div>

    <div class="mobile-agenda-sheet">
      <div class="mag-head">
        <strong>{selectedDayDate.toLocaleDateString(localeCode(), { weekday: "short", day: "numeric", month: "long" })}</strong>
        <div class="mag-head-right">
          <span class="mag-cnt tabular">{fmtEventsCount(selectedDayTasks.length + selectedDayExt.length)}</span>
          <button type="button" class="mag-add-btn" onclick={() => createOnDay(selectedDayKey)} title={t("add")} aria-label={t("add")}>
            <Icon name="plus" size={15} />
          </button>
        </div>
      </div>
      {#if addingDayKey === selectedDayKey}
        <form class="cell-quick-form mag-quick-form" onsubmit={(e) => submitDayQuickAdd(selectedDayDate, e)}>
          <input
            type="text"
            bind:value={addingTitle}
            placeholder={t("taskPlaceholder")}
            autofocus
            onblur={() => (addingDayKey = null)}
            onkeydown={(e) => e.key === "Escape" && (addingDayKey = null)}
          />
        </form>
      {/if}
      {#if selectedDayExt.length === 0 && selectedDayTasks.length === 0}
        <div class="mag-empty">{t("noEventsToday")}</div>
      {:else}
        <div class="mag-list">
          {#each selectedDayExt as ev (ev.id)}
            <div class="mag-row" style="border-left-color: {ev.color || 'var(--accent)'}">
              <div class="mag-title truncate">{ev.title}</div>
              {#if ev.location}<div class="mag-sub truncate">{ev.location}</div>{/if}
            </div>
          {/each}
          {#each selectedDayTasks as it (it.uid)}
            {@const tm = pillTime(it)}
            <button type="button" class="mag-row" class:done={it.status === "completed"} style="border-left-color: {pillBorder(it)}" onclick={() => openCalItem(it)}>
              <div class="mag-title truncate">{it.title}</div>
              <div class="mag-sub tabular">{tm || it.list_name || t("tasks")}</div>
            </button>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
</section>

<style>
  .mobile-menu-btn,
  .mobile-day-dots,
  .mobile-agenda-sheet,
  .mobile-tl-agenda {
    display: none;
  }
  :global(html.is-mobile-ui) .tl-scroll {
    display: none;
  }
  :global(html.is-mobile-ui) .mobile-tl-agenda {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 10px 12px 18px;
    gap: 10px;
  }
  :global(html.is-mobile-ui) .mtl-day {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    border-radius: 14px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
  }
  :global(html.is-mobile-ui) .mtl-day.is-today {
    border-color: var(--accent-border);
  }
  :global(html.is-mobile-ui) .mtl-day-hd {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 13px;
    font-weight: 600;
    color: var(--ink-primary);
  }
  :global(html.is-mobile-ui) .mtl-empty-day {
    font-size: 12px;
    color: var(--ink-muted);
    padding: 4px 0;
  }
  :global(html.is-mobile-ui) .mag-head-right {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  :global(html.is-mobile-ui) .mag-add-btn {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
  }
  :global(html.is-mobile-ui) .mag-quick-form input {
    padding: 8px 10px;
    font-size: 14px;
    border-radius: 8px;
  }
  :global(html.is-mobile-ui) .mobile-menu-btn {
    display: inline-flex;
    min-width: 40px;
    min-height: 40px;
    align-items: center;
    justify-content: center;
  }
  :global(html.is-mobile-ui) .cal-head {
    padding: 8px 10px;
    gap: 8px;
  }
  :global(html.is-mobile-ui) .cal-nav {
    width: 100%;
    justify-content: space-between;
    gap: 6px;
  }
  :global(html.is-mobile-ui) .cal-nav h2 {
    font-size: var(--fs-title-mobile);
    flex: 1;
  }
  :global(html.is-mobile-ui) .cal-right {
    width: 100%;
    justify-content: space-between;
    gap: 6px;
  }
  :global(html.is-mobile-ui) .comp-toggle {
    display: none;
  }
  :global(html.is-mobile-ui) .mode-seg {
    flex: 1;
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    background: var(--bg-elevated);
    border-radius: 999px;
    padding: 3px;
  }
  :global(html.is-mobile-ui) .mode-seg button {
    padding: 6px 4px;
    font-size: 12px;
    text-align: center;
    border-radius: 999px;
  }
  :global(html.is-mobile-ui) .mode-seg button.active {
    background: var(--accent-soft);
    color: var(--accent-text);
    border: 1px solid var(--accent-border);
    font-weight: 600;
    box-shadow: none;
  }
  :global(html.is-mobile-ui) .cal-grid {
    flex: 0 0 auto;
    grid-template-rows: repeat(6, 48px);
    grid-auto-rows: 48px;
  }
  :global(html.is-mobile-ui) .cal-grid.week-grid {
    grid-template-rows: 52px;
    grid-auto-rows: 52px;
  }
  :global(html.is-mobile-ui) .cal-grid.day-grid {
    grid-template-rows: auto;
    grid-auto-rows: auto;
  }
  :global(html.is-mobile-ui) .day-cell {
    padding: 4px 2px;
    align-items: center;
    gap: 2px;
    border-right: none;
    cursor: pointer;
  }
  :global(html.is-mobile-ui) .day-cell.is-selected {
    background: var(--accent-soft);
    border-radius: 10px;
  }
  :global(html.is-mobile-ui) .day-cell.is-today .day-num,
  :global(html.is-mobile-ui) .day-cell.is-selected .day-num {
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    box-shadow: none;
  }
  :global(html.is-mobile-ui) .day-cell .cell-items,
  :global(html.is-mobile-ui) .day-cell .cell-add,
  :global(html.is-mobile-ui) .day-cell .lunar-lbl {
    display: none !important;
  }
  :global(html.is-mobile-ui) .mobile-day-dots {
    display: flex;
    gap: 3px;
    justify-content: center;
    min-height: 5px;
  }
  :global(html.is-mobile-ui) .m-dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
  }
  :global(html.is-mobile-ui) .mobile-agenda-sheet {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    margin: 8px 10px 10px;
    padding: 14px;
    border-radius: 18px;
    background: var(--bg-elevated);
    border: 1px solid rgba(255, 255, 255, 0.08);
    gap: 10px;
    overflow-y: auto;
  }
  :global(html.is-mobile-ui) .mag-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 14px;
  }
  :global(html.is-mobile-ui) .mag-cnt {
    font-size: 12px;
    color: var(--ink-muted);
  }
  :global(html.is-mobile-ui) .mag-empty {
    color: var(--ink-muted);
    font-size: 13px;
    padding: 18px 0;
    text-align: center;
  }
  :global(html.is-mobile-ui) .mag-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  :global(html.is-mobile-ui) .mag-row {
    width: 100%;
    text-align: left;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    border-left: 3px solid var(--accent);
    min-height: 48px;
  }
  :global(html.is-mobile-ui) .mag-row.done {
    opacity: 0.5;
    text-decoration: line-through;
  }
  :global(html.is-mobile-ui) .mag-title {
    font-size: 13.5px;
    font-weight: 500;
    color: var(--ink-primary);
  }
  :global(html.is-mobile-ui) .mag-sub {
    font-size: 11.5px;
    color: var(--ink-muted);
  }
  .cal-shell {
    flex: 1;
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--bg-canvas);
    overflow: hidden;
  }
  .cal-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 12px 18px;
    border-bottom: 1px solid var(--border-subtle);
    gap: 12px;
    flex-wrap: wrap;
  }
  .cal-head.with-wc {
    padding-right: 128px;
  }
  .cell-head-l {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .week-num {
    font-size: 10px;
    color: var(--accent-text);
    background: var(--accent-soft);
    padding: 0 5px;
    border-radius: 4px;
    font-weight: 600;
  }
  .lunar-lbl {
    font-size: 10px;
    color: var(--ink-muted);
    white-space: nowrap;
  }
  .ext-pill {
    height: 18px;
    padding: 0 5px;
    border-radius: 4px;
    font-size: 10.5px;
    background: var(--accent-soft);
    color: var(--ink-primary);
    display: flex;
    align-items: center;
  }
  .tl-scroll {
    flex: 1;
    display: flex;
    flex-direction: column;
    overflow: auto;
  }
  .tl-header {
    display: grid;
    grid-template-columns: repeat(14, minmax(66px, 1fr));
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-void);
    position: sticky;
    top: 0;
    z-index: 5;
  }
  .tl-day-hd {
    padding: 6px 4px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    font-size: 10.5px;
    color: var(--ink-muted);
    border-right: 1px solid var(--border-subtle);
  }
  .tl-day-hd.today {
    color: var(--accent-text);
    background: var(--accent-soft);
  }
  .tl-rows {
    padding: 8px 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .tl-lane {
    display: grid;
    grid-template-columns: repeat(14, minmax(66px, 1fr));
    padding: 0 2px;
  }
  .tl-bar {
    height: 26px;
    padding: 0 8px;
    border-radius: 6px;
    font-size: 11.5px;
    color: var(--ink-primary);
    display: flex;
    align-items: center;
    text-align: left;
    min-width: 0;
  }
  .tl-bar.done {
    opacity: 0.45;
    text-decoration: line-through;
  }
  .tl-empty {
    margin: 40px auto;
    color: var(--ink-muted);
    font-size: 13px;
  }
  .cal-nav {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .cal-nav h2 {
    margin: 0;
    font-size: var(--fs-title);
    font-weight: 700;
  }
  .nav-btns {
    display: flex;
    gap: 4px;
  }
  .nav-btns button {
    padding: 4px 10px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    font-size: 12.5px;
    color: var(--ink-secondary);
  }
  .nav-btns button:hover {
    color: var(--ink-primary);
    border-color: var(--accent-border);
  }
  .cal-right {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .cal-ai-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 10px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--ink-primary);
    font-size: 12px;
    font-weight: 500;
  }
  .cal-ai-btn:hover {
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .comp-toggle {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .mode-seg {
    display: flex;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 2px;
  }
  .mode-seg button {
    padding: 4px 11px;
    border-radius: 6px;
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .mode-seg button.active {
    background: var(--accent-soft);
    color: var(--accent-text);
    border: 1px solid var(--accent-border);
    font-weight: 600;
  }
  .dow-row {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-void);
  }
  .dow-cell {
    padding: 6px 10px;
    font-size: 11px;
    font-weight: 600;
    color: var(--ink-muted);
    text-transform: uppercase;
  }
  .cal-grid {
    flex: 1;
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    grid-template-rows: repeat(6, minmax(116px, 1fr));
    grid-auto-rows: minmax(116px, 1fr);
    overflow-y: auto;
  }
  .cal-grid.week-grid {
    grid-template-rows: none;
    grid-auto-rows: 1fr;
  }
  .cal-grid.day-grid {
    grid-template-columns: 1fr;
    grid-template-rows: none;
    grid-auto-rows: 1fr;
  }
  .day-cell {
    border-right: 1px solid var(--border-subtle);
    border-bottom: 1px solid var(--border-subtle);
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    position: relative;
    min-width: 0;
    min-height: 0;
  }
  .day-cell.other-month {
    opacity: 0.45;
  }
  .day-cell.is-today {
    background: var(--accent-soft);
  }
  .cell-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .day-num {
    font-size: 12px;
    font-weight: 600;
    color: var(--ink-secondary);
    width: 22px;
    height: 22px;
    display: grid;
    place-items: center;
    border-radius: 50%;
  }
  .day-num.today-badge {
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
  }
  .cell-add {
    width: 20px;
    height: 20px;
    border-radius: 5px;
    color: var(--ink-muted);
    opacity: 0;
    display: grid;
    place-items: center;
  }
  .cell-quick-form input {
    width: 100%;
    background: var(--bg-void);
    border: 1px solid var(--accent-border);
    border-radius: 5px;
    padding: 3px 6px;
    font-size: 11px;
    outline: none;
  }
  .day-cell:hover .cell-add {
    opacity: 1;
    background: var(--bg-interactive);
  }
  .cell-items {
    flex: 1;
    min-height: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .cal-pill {
    width: 100%;
    height: 20px;
    text-align: left;
    padding: 0 5px;
    border-radius: 4px;
    font-size: 11px;
    color: var(--ink-primary);
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    cursor: pointer;
  }
  .cal-chk {
    width: 12px;
    height: 12px;
    border-radius: 3px;
    border: 1.4px solid var(--ink-secondary);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }
  .cal-t {
    flex: 1;
    min-width: 0;
  }
  .cal-tm {
    font-size: 10px;
    color: var(--ink-muted);
    flex-shrink: 0;
  }
  .cal-pill.done {
    opacity: 0.5;
    text-decoration: line-through;
  }
  .truncate {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .more-link {
    font-size: 10.5px;
    color: var(--accent-text);
    text-align: left;
    padding: 0 4px;
    height: 17px;
    line-height: 17px;
    flex-shrink: 0;
  }
  .overflow-pop {
    position: absolute;
    top: 28px;
    left: 4px;
    right: 4px;
    z-index: 40;
    background: var(--bg-overlay);
    border-radius: 8px;
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 240px;
    overflow-y: auto;
  }
  .overflow-pop.pop-up {
    top: auto;
    bottom: 28px;
  }
  .ov-head {
    display: flex;
    justify-content: space-between;
    font-size: 11.5px;
    font-weight: 600;
    margin-bottom: 2px;
  }
</style>
