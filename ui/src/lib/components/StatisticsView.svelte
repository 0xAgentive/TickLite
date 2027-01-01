<script lang="ts">
  import { untrack } from "svelte";
  import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
  import {
    api,
    isTauriRuntime,
    type GmailMailDaysDto,
    type JediDailyReflectionDto,
    type StatisticsBundleDto,
    type StatsBreakdownRow,
    type StatsHeatmapCell,
    type StatsReportDto,
  } from "../api";
  import { formatDurationHM, localIsoDate } from "../dateFormat";
  import { isEn, localeCode, t } from "../i18n.svelte";
  import { FATIGUE_GUIDE_EN, FATIGUE_GUIDE_RU, isAiConfigured } from "../jedi";
  import { platform } from "../platform.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    active?: boolean;
  }

  let { active = true }: Props = $props();

  type StatsTab = "overview" | "tasks" | "focus" | "habits";
  type PeriodKey = "day" | "week" | "month" | "year" | "all" | "custom";

  let subTab = $state<StatsTab>("overview");
  let jediEnabled = $derived((store.appPrefs.jedi_mode ?? "off") !== "off");
  let hideAchieveScore = $derived(jediEnabled && store.appPrefs.jedi_hide_achievement_score !== false);
  let period = $state<PeriodKey>((store.appPrefs.jedi_mode ?? "off") !== "off" ? "week" : "month");
  let lastJediModeStats = (store.appPrefs.jedi_mode ?? "off");

  $effect(() => {
    const curMode = store.appPrefs.jedi_mode ?? "off";
    if (curMode !== lastJediModeStats) {
      if (lastJediModeStats === "off" && curMode !== "off") {
        period = "week";
      }
      lastJediModeStats = curMode;
    }
  });
  let fatigueModalOpen = $state(false);
  let pruneModalOpen = $state(false);
  let gmailMailDays = $state.raw<GmailMailDaysDto | null>(null);
  let recentReflections = $state.raw<JediDailyReflectionDto[]>([]);
  let gmailLoading = $state(false);
  let gmailError = $state<string | null>(null);
  let wasStatsActive = false;
  let aiReadyStats = $derived(
    isAiConfigured(store.appPrefs, platform.caps.is_desktop, store.syncConfigured),
  );
  let lowFreshDays = $derived(
    recentReflections.filter((r) => r.morning_freshness !== null && r.morning_freshness <= 4).length,
  );

  async function loadRecentReflections() {
    if (!jediEnabled) return;
    try {
      recentReflections = await api.listJediReflections(14);
    } catch (err) {
      console.warn("[jedi] listJediReflections failed:", err);
    }
  }

  async function loadGmailMailDays(force = false) {
    if (!jediEnabled || gmailLoading) return;
    gmailLoading = true;
    gmailError = null;
    try {
      gmailMailDays = await api.getJediGmailMailDays(force);
    } catch (err) {
      gmailError = String(err);
      console.warn("[jedi] getJediGmailMailDays failed:", err);
    } finally {
      gmailLoading = false;
    }
  }

  $effect(() => {
    if (store.jediStatsOpenPrune) {
      pruneModalOpen = true;
      store.jediStatsOpenPrune = false;
    }
  });

  $effect(() => {
    const isNowActive = active;
    const isJedi = jediEnabled;
    if (isNowActive && isJedi && !wasStatsActive) {
      untrack(() => {
        void loadRecentReflections();
        const cur = gmailMailDays;
        const stale = !cur || !cur.fetched_at_ms || Date.now() - cur.fetched_at_ms >= 30 * 60_000;
        if (stale && !gmailLoading) {
          void loadGmailMailDays(false);
        }
      });
    }
    wasStatsActive = isNowActive;
  });
  let customFrom = $state(localIsoDate(new Date(Date.now() - 29 * 86400_000)));
  let customTo = $state(localIsoDate());
  let loading = $state(false);
  let bundle = $state.raw<StatisticsBundleDto | null>(null);
  let savedReports = $state.raw<StatsReportDto[]>([]);
  let reportsOpen = $state(false);
  let selectedReport = $state<StatsReportDto | null>(null);
  let savingReport = $state(false);
  let hourlyMode = $state<"focus" | "tasks">("focus");
  let hoveredTrendIdx = $state<number | null>(null);
  let hoveredHourIdx = $state<number | null>(null);
  let hoveredHeatCell = $state<StatsHeatmapCell | null>(null);
  let excludeAnomalies = $state(true);
  let dayDate = $state(localIsoDate());
  let dayChartMode = $state<"both" | "focus" | "tasks">("both");
  let dayTimelineFilter = $state<"all" | "sessions" | "completed" | "planned">("all");
  let hoveredDayHour = $state<number | null>(null);
  let allDayPlannedOpen = $state(false);

  function shiftIsoDate(iso: string, deltaDays: number): string {
    const [y, m, d] = iso.split("-").map(Number);
    const dt = new Date(y || new Date().getFullYear(), (m || 1) - 1, (d || 1) + deltaDays);
    return localIsoDate(dt);
  }

  function effectiveRange(): { p: PeriodKey; from: string | null; to: string | null } {
    if (period === "day") {
      return dayDate === localIsoDate()
        ? { p: "day", from: null, to: null }
        : { p: "custom", from: dayDate, to: dayDate };
    }
    if (period === "custom") {
      return { p: "custom", from: customFrom, to: customTo };
    }
    return { p: period, from: null, to: null };
  }

  function formatDayHeading(iso: string): string {
    const [y, m, d] = iso.split("-").map(Number);
    const dt = new Date(y || 2026, (m || 1) - 1, d || 1);
    const s = dt.toLocaleDateString(localeCode(), { weekday: "long", day: "numeric", month: "long", year: "numeric" });
    return s.length > 0 ? s[0].toUpperCase() + s.slice(1) : s;
  }

  function openTaskFromStats(uid: string | null | undefined) {
    if (!uid) return;
    store.activeTab = "tasks";
    if (document.documentElement.classList.contains("is-mobile-ui")) {
      void store.openDetailOverlay(uid);
    } else {
      void store.selectItem(uid);
    }
  }

  let periodOpts = $derived<{ key: PeriodKey; label: string }[]>([
    { key: "day", label: t("periodDay") },
    { key: "week", label: t("periodWeek") },
    { key: "month", label: t("periodMonth") },
    { key: "year", label: t("periodYear") },
    { key: "all", label: t("periodAll") },
    { key: "custom", label: t("periodCustom") },
  ]);

  async function loadStats() {
    loading = true;
    try {
      const r = effectiveRange();
      const [b, reps] = await Promise.all([
        api.getStatisticsBundle(r.p, r.from, r.to, excludeAnomalies),
        api.listStatisticsReports(30),
      ]);
      bundle = b;
      savedReports = reps;
    } catch (e) {
      store.showToast(isEn() ? `Failed to load statistics: ${e}` : `Ошибка загрузки статистики: ${e}`);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    if (!active) return;
    const _v = store.dataVersion;
    const _p = period;
    const _dd = period === "day" ? dayDate : "";
    const _cf = period === "custom" ? customFrom : "";
    const _ct = period === "custom" ? customTo : "";
    const _ex = excludeAnomalies;
    void _v;
    void _p;
    void _dd;
    void _cf;
    void _ct;
    void _ex;
    void loadStats();
  });

  function fmtHm(mins: number): string {
    return formatDurationHM(mins, isEn());
  }

  function deltaBadge(cur: number, prev: number, suffix = ""): { text: string; positive: boolean; neutral: boolean } {
    const diff = cur - prev;
    if (diff === 0) return { text: `0${suffix}`, positive: false, neutral: true };
    const sign = diff > 0 ? "+" : "";
    return { text: `${sign}${diff}${suffix}`, positive: diff > 0, neutral: false };
  }

  async function copyMarkdown() {
    try {
      const r = effectiveRange();
      const md = await api.exportStatisticsMarkdown(r.p, r.from, r.to, null, excludeAnomalies);
      await navigator.clipboard?.writeText(md);
      store.showToast(isEn() ? "Markdown report copied to clipboard" : "Markdown-отчёт скопирован в буфер");
    } catch (e) {
      store.showToast(isEn() ? `Failed to copy MD: ${e}` : `Ошибка копирования MD: ${e}`);
    }
  }

  async function saveMarkdownFile() {
    try {
      if (!isTauriRuntime()) {
        await copyMarkdown();
        return;
      }
      const r = effectiveRange();
      const p = await saveDialog({
        defaultPath: `ticklite-stats-${period}-${dayDate}.md`,
        filters: [{ name: "Markdown", extensions: ["md"] }],
      });
      if (!p) return;
      await api.exportStatisticsMarkdown(r.p, r.from, r.to, p, excludeAnomalies);
      store.showToast(isEn() ? `Report saved: ${p}` : `Отчёт сохранён: ${p}`);
    } catch (e) {
      store.showToast(isEn() ? `MD export error: ${e}` : `Ошибка экспорта MD: ${e}`);
    }
  }

  async function saveAndSyncReport() {
    savingReport = true;
    try {
      const r = effectiveRange();
      const saved = await api.saveAndSyncStatisticsReport(r.p, r.from, r.to, subTab, null, excludeAnomalies);
      savedReports = [saved, ...savedReports.filter((r) => r.id !== saved.id)];
      store.showToast(isEn() ? "Report saved and synced" : "Отчёт сохранён и отправлен в sync");
    } catch (e) {
      store.showToast(isEn() ? `Failed to save report: ${e}` : `Ошибка сохранения отчёта: ${e}`);
    } finally {
      savingReport = false;
    }
  }

  async function importFocusJsonFile() {
    if (!isTauriRuntime()) {
      const sum = await api.importFocusHistoryFile("preview.json");
      store.showToast(
        isEn()
          ? `Imported ${sum.imported} sessions (${sum.total_minutes_imported}m)`
          : `Импортировано ${sum.imported} сессий (${sum.total_minutes_imported}м)`,
      );
      return;
    }
    const picked = await openDialog({
      multiple: false,
      filters: [{ name: "JSON", extensions: ["json"] }],
    });
    if (typeof picked !== "string" || !picked) return;
    try {
      const sum = await api.importFocusHistoryFile(picked);
      await Promise.all([store.refreshFocus(), loadStats()]);
      store.showToast(
        isEn()
          ? `Import complete: +${sum.imported} sessions (${sum.total_minutes_imported}m), skipped duplicates: ${sum.skipped_duplicates}`
          : `Импорт завершён: +${sum.imported} сессий (${sum.total_minutes_imported}м), дублей пропущено: ${sum.skipped_duplicates}`,
      );
    } catch (e) {
      store.showToast(isEn() ? `Focus import error: ${e}` : `Ошибка импорта фокуса: ${e}`);
    }
  }

  function buildDonutArcs(rows: StatsBreakdownRow[]) {
    const palette = ["var(--accent-text)", "#38BDF8", "#22C55E", "#F59E0B", "#FF4D6D", "var(--chart-l4)", "#14B8A6", "#64748B"];
    const top = rows.slice(0, 7);
    const total = top.reduce((s, r) => s + r.value, 0) || 1;
    let offset = 0;
    const circ = 2 * Math.PI * 38;
    return top.map((r, i) => {
      const frac = r.value / total;
      const len = frac * circ;
      const dashOffset = -offset;
      offset += len;
      return {
        row: r,
        color: r.color || palette[i % palette.length],
        dashArray: `${len} ${circ}`,
        dashOffset,
      };
    });
  }

  let heatColumns = $derived.by(() => {
    const cells = bundle?.focus.yearly_heatmap ?? [];
    const cols: StatsHeatmapCell[][] = [];
    for (let i = 0; i < cells.length; i += 7) {
      cols.push(cells.slice(i, i + 7));
    }
    return cols;
  });

  function trendLinePoints(pts: { completed: number; focus_minutes: number }[], width: number, height: number) {
    if (pts.length === 0) return { taskPath: "", focusPath: "", maxT: 1, maxF: 1 };
    const maxT = Math.max(1, ...pts.map((p) => p.completed));
    const maxF = Math.max(1, ...pts.map((p) => p.focus_minutes));
    const step = pts.length > 1 ? width / (pts.length - 1) : width;
    const taskCoords = pts.map((p, i) => {
      const x = i * step;
      const y = height - (p.completed / maxT) * (height - 14) - 6;
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    });
    const focusCoords = pts.map((p, i) => {
      const x = i * step;
      const y = height - (p.focus_minutes / maxF) * (height - 14) - 6;
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    });
    return {
      taskPath: taskCoords.length > 1 ? `M ${taskCoords.join(" L ")}` : "",
      focusPath: focusCoords.length > 1 ? `M ${focusCoords.join(" L ")}` : "",
      maxT,
      maxF,
    };
  }
</script>

<section class="stats-shell">
  <header class="stats-top" class:pad-wc={isTauriRuntime() && platform.caps.is_desktop} data-tauri-drag-region>
    <div class="title-block">
      <div class="title-row">
        <button
          type="button"
          class="mobile-back-btn"
          onclick={() => (store.activeTab = "tasks")}
          aria-label={t("back")}
          title={t("back")}
        >
          <Icon name="arrow-left" size={19} />
        </button>
        <button
          type="button"
          class="mobile-menu-btn"
          onclick={() => (store.mobileDrawerOpen = !store.mobileDrawerOpen)}
          aria-label={t("openMenu")}
        >
          <Icon name="menu" size={20} />
        </button>
        <Icon name="bar-chart" size={18} color="var(--accent-text)" />
        <h1>{t("statsTitle")}</h1>
        {#if bundle}
          <span class="range-chip tabular">
            {#if subTab === "overview" && (period === "day" || (period === "custom" && customFrom === customTo)) && bundle.day_detail}
              {bundle.day_detail.date}
            {:else}
              {bundle.from_date} — {bundle.to_date}
            {/if}
          </span>
        {/if}
      </div>
      <div class="sub-tabs" role="tablist">
        <button class:active={subTab === "overview"} onclick={() => (subTab = "overview")}>{t("overview")}</button>
        <button class:active={subTab === "tasks"} onclick={() => (subTab = "tasks")}>{t("tasks")}</button>
        <button class:active={subTab === "focus"} onclick={() => (subTab = "focus")}>{t("pomodoro")}</button>
        <button class:active={subTab === "habits"} onclick={() => (subTab = "habits")}>{t("habits")}</button>
      </div>
    </div>

    <div class="top-controls" role="presentation" onclick={(e) => e.stopPropagation()}>
      <div class="period-seg">
        {#each periodOpts as opt (opt.key)}
          <button
            class:active={period === opt.key}
            onclick={() => {
              if (opt.key === "day" && period !== "day") dayDate = localIsoDate();
              period = opt.key;
            }}
          >{opt.label}</button>
        {/each}
      </div>
      {#if period === "custom"}
        <div class="custom-dates">
          <input type="date" bind:value={customFrom} />
          <span>—</span>
          <input type="date" bind:value={customTo} />
        </div>
      {/if}
      <div class="export-btns">
        {#if store.appPrefs.enabled_modules.ai_agent}
          <button
            type="button"
            class="act-btn"
            class:active={store.aiPanelOpen}
            aria-pressed={store.aiPanelOpen}
            onclick={() => {
              if (store.aiPanelOpen) {
                store.aiPanelOpen = false;
                return;
              }
              store.openAiPanel("statistics", null, isEn() ? "Productivity analytics" : "Аналитика продуктивности");
            }}
            title={isEn() ? "AI productivity analysis" : "AI-анализ продуктивности"}
          >
            <Icon name="sparkles" size={13} color="var(--accent-text)" /> <span>AI</span>
          </button>
        {/if}
        <button type="button" class="act-btn" onclick={copyMarkdown} title={isEn() ? "Copy report as Markdown" : "Копировать отчёт в Markdown"}>
          <Icon name="copy" size={13} /> <span>MD</span>
        </button>
        <button type="button" class="act-btn" onclick={saveMarkdownFile} title={isEn() ? "Download .md file" : "Скачать файл .md"}>
          <Icon name="download" size={13} /> <span>.md</span>
        </button>
        <button
          type="button"
          class="act-btn neon"
          disabled={savingReport}
          onclick={saveAndSyncReport}
          title={isEn() ? "Save report snapshot to DB and sync to VPS" : "Сохранить снимок отчёта в БД и отправить на VPS"}
        >
          <Icon name="save" size={13} /> <span>{savingReport ? "..." : t("saveToServer")}</span>
        </button>
        <button
          type="button"
          class="act-btn"
          class:active={reportsOpen}
          onclick={() => (reportsOpen = !reportsOpen)}
          title={isEn() ? `Saved reports (${savedReports.length})` : `Сохранённые отчёты (${savedReports.length})`}
        >
          <Icon name="book-open" size={13} /> <span class="tabular">{savedReports.length}</span>
        </button>
      </div>
    </div>
  </header>

  {#if reportsOpen}
    <div class="reports-drawer hairline-panel">
      <div class="rd-head">
        <strong>{t("savedReports")} ({savedReports.length})</strong>
        <button type="button" onclick={() => (reportsOpen = false)}><Icon name="close" size={14} /></button>
      </div>
      {#if savedReports.length === 0}
        <div class="rd-empty">{t("noSavedReports")}</div>
      {:else}
        <div class="rd-list">
          {#each savedReports as rep (rep.id)}
            <div class="rd-item" class:selected={selectedReport?.id === rep.id}>
              <button type="button" class="rd-main" onclick={() => (selectedReport = selectedReport?.id === rep.id ? null : rep)}>
                <span class="rd-title">{rep.title}</span>
                <span class="rd-meta tabular">{rep.created_at.slice(0, 16).replace("T", " ")} · {rep.period_key}</span>
              </button>
              <button
                type="button"
                class="rd-copy"
                onclick={async () => {
                  await navigator.clipboard?.writeText(rep.markdown);
                  store.showToast(isEn() ? "Report Markdown copied" : "Markdown отчёта скопирован");
                }}
                title={isEn() ? "Copy Markdown" : "Копировать Markdown"}
              >
                <Icon name="copy" size={12} />
              </button>
            </div>
          {/each}
        </div>
        {#if selectedReport}
          <pre class="rd-md-preview">{selectedReport.markdown}</pre>
        {/if}
      {/if}
    </div>
  {/if}

  <div class="stats-scroll">
    {#if loading && !bundle}
      <div class="empty-msg">{t("calculatingStats")}</div>
    {:else if bundle}
      {@const b = bundle}

      {#if subTab === "overview" && (period === "day" || (period === "custom" && customFrom === customTo)) && b.day_detail}
        {@const dd = b.day_detail}
        {@const isTodayDay = dd.date === localIsoDate()}
        {@const totalDayTasks = Math.max(1, dd.completed_count + dd.planned_open_count)}
        {@const taskPct = Math.min(100, Math.round((dd.completed_count / totalDayTasks) * 100))}
        {@const goalPomo = Math.max(1, dd.daily_goal_pomo)}
        {@const pomoPct = Math.min(100, Math.round((dd.pomo_count / goalPomo) * 100))}
        {@const habitPct = dd.habits_total > 0 ? Math.min(100, Math.round((dd.habits_done / dd.habits_total) * 100)) : 0}
        {@const taskPrevD = deltaBadge(dd.completed_count, dd.prev_day_completed)}
        {@const focusPrevD = deltaBadge(dd.focus_minutes, dd.prev_day_focus_minutes, isEn() ? "m" : "м")}
        {@const maxDayFocus = Math.max(1, ...dd.hourly.map((h) => h.focus_minutes))}
        {@const maxDayTasks = Math.max(1, ...dd.hourly.map((h) => h.tasks_completed))}
        {@const taskLineCoords = dd.hourly.map((h, i) => `${((i + 0.5) * (680 / 24)).toFixed(1)},${(148 - (h.tasks_completed / maxDayTasks) * 124).toFixed(1)}`)}
        {@const dayEmpty = dd.completed_count === 0 && dd.focus_minutes === 0 && dd.habits_done === 0}
        {@const maxSparkFocus = Math.max(1, ...dd.last_7_days.map((p) => Math.max(p.focus_minutes, p.completed * 15)))}

        <div class="day-nav-bar">
          <div class="day-nav-left">
            <button
              type="button"
              class="dn-btn"
              onclick={() => {
                const next = shiftIsoDate(dd.date, -1);
                if (period === "custom") { customFrom = next; customTo = next; } else { dayDate = next; }
              }}
              title={isEn() ? "Previous day" : "Предыдущий день"}
              aria-label={isEn() ? "Previous day" : "Предыдущий день"}
            >
              <Icon name="chevron-left" size={15} />
            </button>
            <input
              type="date"
              class="dn-date-input tabular"
              value={dd.date}
              onchange={(e) => {
                const v = (e.currentTarget as HTMLInputElement).value;
                if (!v) return;
                if (period === "custom") { customFrom = v; customTo = v; } else { dayDate = v; }
              }}
            />
            <button
              type="button"
              class="dn-btn"
              onclick={() => {
                const next = shiftIsoDate(dd.date, 1);
                if (period === "custom") { customFrom = next; customTo = next; } else { dayDate = next; }
              }}
              title={isEn() ? "Next day" : "Следующий день"}
              aria-label={isEn() ? "Next day" : "Следующий день"}
            >
              <Icon name="chevron-right" size={15} />
            </button>
            {#if !isTodayDay}
              <button
                type="button"
                class="dn-today-btn"
                onclick={() => {
                  const today = localIsoDate();
                  if (period === "custom") { customFrom = today; customTo = today; } else { dayDate = today; }
                }}
              >
                {t("today")}
              </button>
            {/if}
            <span class="dn-readable">{formatDayHeading(dd.date)}</span>
          </div>
          <label
            class="anomaly-toggle"
            title={isEn() ? "Exclude historical outliers > 4 hours" : "Исключать выбросы длительностью > 4 часов"}
          >
            <input type="checkbox" bind:checked={excludeAnomalies} />
            <span>{isEn() ? "Hide anomalies (>4h)" : "Скрывать аномалии (>4ч)"}</span>
          </label>
        </div>

        <div class="kpi-grid four">
          <div class="kpi-card">
            <div class="kpi-lbl">{isEn() ? "Tasks completed (Plan vs Fact)" : "Задачи дня (План / Факт)"}</div>
            <div class="kpi-val tabular">
              {dd.completed_count}
              <span class="kpi-den">/ {dd.completed_count + dd.planned_open_count}</span>
            </div>
            <div class="kpi-prog"><div class="kpi-prog-fill" style="width: {taskPct}%;"></div></div>
            <div class="kpi-sub tabular">
              {isEn() ? `Left: ${dd.planned_open_count}` : `Осталось: ${dd.planned_open_count}`}
              {#if dd.overdue_count > 0}
                · <span class="delta neg">{isEn() ? `Overdue: ${dd.overdue_count}` : `Просрочено: ${dd.overdue_count}`}</span>
              {/if}
              · <span class="delta" class:pos={taskPrevD.positive} class:neg={!taskPrevD.positive && !taskPrevD.neutral}>{isEn() ? `vs yest ${taskPrevD.text}` : `к вчера ${taskPrevD.text}`}</span>
            </div>
            <div class="kpi-hint tabular">{isEn() ? `7d avg: ${dd.avg_7d_completed.toFixed(1)}` : `Средн. 7д: ${dd.avg_7d_completed.toFixed(1)}`}</div>
          </div>

          <div class="kpi-card">
            <div class="kpi-lbl">{isEn() ? `Focus & Pomo (goal ${dd.daily_goal_pomo})` : `Фокус и Помо (цель ${dd.daily_goal_pomo})`}</div>
            <div class="kpi-val tabular">{fmtHm(dd.focus_minutes)}</div>
            <div class="kpi-prog"><div class="kpi-prog-fill cyan" style="width: {pomoPct}%;"></div></div>
            <div class="kpi-sub tabular">
              {dd.pomo_count} / {dd.daily_goal_pomo} {t("pomoCountSuffix")} · <span class="delta" class:pos={focusPrevD.positive} class:neg={!focusPrevD.positive && !focusPrevD.neutral}>{focusPrevD.text}</span>
            </div>
            <div class="kpi-hint tabular">{isEn() ? `7d avg: ${fmtHm(Math.round(dd.avg_7d_focus_minutes))}` : `Средн. 7д: ${fmtHm(Math.round(dd.avg_7d_focus_minutes))}`}</div>
          </div>

          <div class="kpi-card">
            <div class="kpi-lbl">{isEn() ? "Habits completion" : "Привычки за день"}</div>
            <div class="kpi-val tabular">
              {dd.habits_done}
              <span class="kpi-den">/ {dd.habits_total}</span>
            </div>
            <div class="kpi-prog"><div class="kpi-prog-fill ok" style="width: {habitPct}%;"></div></div>
            <div class="kpi-sub tabular">{habitPct}% {isEn() ? "completed" : "выполнено"}</div>
          </div>

          <div class="kpi-card accent-card">
            <div class="kpi-lbl">{isEn() ? "Day productivity score" : "Индекс продуктивности дня"}</div>
            <div class="kpi-val tabular">{dd.day_score}</div>
            <div class="kpi-sub tabular">
              {#if dd.peak_hour !== null}
                {isEn() ? "Peak:" : "Пик:"} {String(dd.peak_hour).padStart(2, "0")}:00 · {fmtHm(dd.peak_hour_minutes)}
              {:else}
                {isEn() ? "No peak hour yet" : "Пиковый час не зафиксирован"}
              {/if}
            </div>
          </div>
        </div>

        {#if dayEmpty}
          <div class="day-empty-banner">
            <div class="deb-text">
              <strong>{isEn() ? "Quiet day so far" : "За этот день пока нет зафиксированной активности"}</strong>
              <span>{isEn() ? "Complete a task or run a Pomodoro session to populate your hourly chart and timeline." : "Закройте задачу или запустите Помодоро, чтобы заполнить почасовой график и таймлайн дня."}</span>
            </div>
            <div class="deb-actions">
              <button type="button" class="act-btn neon" onclick={() => { store.activeTab = "tasks"; }}>
                <Icon name="check" size={13} /> <span>{t("tasks")}</span>
              </button>
              <button type="button" class="act-btn" onclick={() => { store.activeTab = "pomodoro"; }}>
                <Icon name="pomodoro" size={13} /> <span>{t("pomodoro")}</span>
              </button>
            </div>
          </div>
        {/if}

        <div class="panel-card">
          <div class="panel-head">
            <h3>{isEn() ? "Hourly productivity (00:00–23:00)" : "Почасовая продуктивность дня (00:00–23:00)"}</h3>
            <div class="hdr-controls">
              <div class="legend">
                {#if dayChartMode !== "tasks"}
                  <span class="leg-item"><i style="background: var(--chart-l3);"></i> {isEn() ? "Focus (min)" : "Фокус (мин)"}</span>
                {/if}
                {#if dayChartMode !== "focus"}
                  <span class="leg-item"><i style="background: var(--chart-cyan, #00d2ff);"></i> {t("tasks")}</span>
                {/if}
              </div>
              <div class="seg-mini">
                <button class:active={dayChartMode === "both"} onclick={() => (dayChartMode = "both")}>{isEn() ? "All" : "Всё"}</button>
                <button class:active={dayChartMode === "focus"} onclick={() => (dayChartMode = "focus")}>{isEn() ? "Focus" : "Фокус"}</button>
                <button class:active={dayChartMode === "tasks"} onclick={() => (dayChartMode = "tasks")}>{t("tasks")}</button>
              </div>
            </div>
          </div>
          <div class="svg-wrap">
            <svg viewBox="0 0 712 182" class="day-hourly-svg">
              <text x="26" y="36" text-anchor="end" class="axis-txt tabular">{maxDayFocus}{isEn() ? "m" : "м"}</text>
              <text x="26" y="92" text-anchor="end" class="axis-txt tabular">{Math.round(maxDayFocus / 2)}{isEn() ? "m" : "м"}</text>
              <text x="26" y="152" text-anchor="end" class="axis-txt tabular">0</text>
              <g transform="translate(32,0)">
              <line x1="0" y1="32" x2="680" y2="32" class="grid-ln" />
              <line x1="0" y1="72" x2="680" y2="72" class="grid-ln" />
              <line x1="0" y1="112" x2="680" y2="112" class="grid-ln" />
              <line x1="0" y1="148" x2="680" y2="148" class="grid-ln" />
              {#each dd.hourly as h, idx (h.hour)}
                {@const cw = 680 / 24}
                {@const bx = idx * cw + 3}
                {@const bw = Math.max(10, cw - 6)}
                {@const isPeak = dd.peak_hour === h.hour && h.focus_minutes > 0}
                {@const barH = h.focus_minutes > 0 ? Math.max(6, Math.round((h.focus_minutes / maxDayFocus) * 118)) : 0}
                {#if dayChartMode !== "tasks" && barH > 0}
                  <rect
                    x={bx}
                    y={148 - barH}
                    width={bw}
                    height={barH}
                    rx="4"
                    fill={isPeak ? "var(--accent-solid)" : "var(--chart-l3)"}
                    opacity={hoveredDayHour === idx ? 1 : isPeak ? 0.98 : 0.84}
                  />
                  <text x={bx + bw / 2} y={Math.max(16, 143 - barH)} text-anchor="middle" class="bar-val-txt tabular">{h.focus_minutes}</text>
                {/if}
                {#if idx % 2 === 0 || idx === 23}
                  <text x={idx * cw + cw / 2} y="168" text-anchor="middle" class="axis-txt">{h.label}</text>
                {/if}
              {/each}
              {#if dayChartMode !== "focus" && dd.hourly.some((x) => x.tasks_completed > 0) && taskLineCoords.length > 1}
                <path d={`M ${taskLineCoords.join(" L ")}`} fill="none" stroke="var(--chart-cyan, #00d2ff)" stroke-width="2" stroke-opacity="0.92" />
              {/if}
              {#each dd.hourly as h, idx (h.hour)}
                {@const cw = 680 / 24}
                {@const cx = (idx + 0.5) * cw}
                {@const cy = 148 - (h.tasks_completed / maxDayTasks) * 118}
                {#if dayChartMode !== "focus" && h.tasks_completed > 0}
                  <circle cx={cx} cy={cy} r={hoveredDayHour === idx ? 5 : 3.5} fill="var(--chart-cyan, #00d2ff)" stroke="var(--bg-elevated)" stroke-width="1.5" />
                {/if}
                <rect
                  x={idx * cw}
                  y="0"
                  width={cw}
                  height="172"
                  fill="transparent"
                  role="presentation"
                  onmouseenter={() => (hoveredDayHour = idx)}
                  onmouseleave={() => (hoveredDayHour = null)}
                />
              {/each}
              </g>
            </svg>
            {#if hoveredDayHour !== null && dd.hourly[hoveredDayHour]}
              {@const hh = dd.hourly[hoveredDayHour]}
              <div class="chart-tooltip tabular">
                <strong>{hh.label}:00–{hh.label}:59</strong> · {isEn()
                  ? `Focus: ${hh.focus_minutes}m (${hh.pomo_count} pomo) · Tasks completed: ${hh.tasks_completed}`
                  : `Фокус: ${hh.focus_minutes}м (${hh.pomo_count} помо) · Завершено задач: ${hh.tasks_completed}`}
                {#if dd.peak_hour === hh.hour && hh.focus_minutes > 0}
                  · <span class="peak-tag">{isEn() ? "Peak hour" : "Пиковый час"}</span>
                {/if}
              </div>
            {/if}
          </div>
        </div>

        <div class="two-cols day-grid-main">
          <div class="panel-card">
            <div class="panel-head">
              <h3>{isEn() ? "Activity timeline" : "Таймлайн активности дня"}</h3>
              <div class="seg-mini">
                <button class:active={dayTimelineFilter === "all"} onclick={() => (dayTimelineFilter = "all")}>{isEn() ? "All" : "Всё"}</button>
                <button class:active={dayTimelineFilter === "sessions"} onclick={() => (dayTimelineFilter = "sessions")}>{isEn() ? `Focus (${dd.focus_sessions.length})` : `Сессии (${dd.focus_sessions.length})`}</button>
                <button class:active={dayTimelineFilter === "completed"} onclick={() => (dayTimelineFilter = "completed")}>{isEn() ? `Done (${dd.completed_tasks.length})` : `Готово (${dd.completed_tasks.length})`}</button>
                <button class:active={dayTimelineFilter === "planned"} onclick={() => (dayTimelineFilter = "planned")}>{isEn() ? `Left (${dd.planned_tasks.length})` : `План (${dd.planned_tasks.length})`}</button>
              </div>
            </div>
            {#if dd.planned_tasks.length > 0 && (dayTimelineFilter === "all" || dayTimelineFilter === "planned")}
              {@const untimedPlanned = dd.planned_tasks.filter((t) => !t.time_label || t.time_label === "00:00")}
              {#if untimedPlanned.length > 0}
                <div class="allday-strip">
                  <button type="button" class="allday-toggle-btn" onclick={() => (allDayPlannedOpen = !allDayPlannedOpen)}>
                    <Icon name={allDayPlannedOpen ? "chevron-down" : "chevron-right"} size={12} />
                    <span>{isEn() ? `All-day / Planned (${untimedPlanned.length})` : `Весь день / В плане (${untimedPlanned.length})`}</span>
                  </button>
                  {#if allDayPlannedOpen}
                    <div class="allday-list">
                      {#each untimedPlanned as tk (tk.uid)}
                        <button type="button" class="dtl-row planned clickable" onclick={() => openTaskFromStats(tk.uid)}>
                          <span class="dtl-dot prio-{tk.priority}"></span>
                          <span class="dtl-body">
                            <span class="dtl-title truncate">{tk.title}</span>
                            {#if tk.list_name}<span class="dtl-sub">{tk.list_name}</span>{/if}
                          </span>
                          <span class="dtl-tag">{isEn() ? "All day" : "Весь день"}</span>
                        </button>
                      {/each}
                    </div>
                  {/if}
                </div>
              {/if}
            {/if}
            <div class="day-tl-list">
              {#if (dayTimelineFilter === "all" || dayTimelineFilter === "sessions") && dd.focus_sessions.length > 0}
                {#each dd.focus_sessions as fs (fs.id)}
                  <button
                    type="button"
                    class="dtl-row session"
                    class:clickable={Boolean(fs.item_uid)}
                    style="border-left-color: {fs.list_color || 'var(--accent-border)'};"
                    onclick={() => openTaskFromStats(fs.item_uid)}
                  >
                    <span class="dtl-time tabular">{fs.start_label}–{fs.end_label}</span>
                    <span class="dtl-body">
                      <span class="dtl-title truncate">{fs.item_title || (isEn() ? "Free focus session" : "Свободная фокус-сессия")}</span>
                      {#if fs.list_name}<span class="dtl-sub">{fs.list_name}</span>{/if}
                    </span>
                    <span class="dtl-badge tabular">{fs.duration_min}{isEn() ? "m" : "м"}</span>
                  </button>
                {/each}
              {/if}
              {#if (dayTimelineFilter === "all" || dayTimelineFilter === "completed") && dd.completed_tasks.length > 0}
                {#each dd.completed_tasks as tk (tk.uid)}
                  <button type="button" class="dtl-row done clickable" onclick={() => openTaskFromStats(tk.uid)}>
                    <span class="dtl-dot done"><Icon name="check" size={10} strokeWidth={3} /></span>
                    <span class="dtl-body">
                      <span class="dtl-title truncate">{tk.title}</span>
                      <span class="dtl-sub tabular">{tk.time_label || ""}{tk.time_label && tk.list_name ? " · " : ""}{tk.list_name || ""}</span>
                    </span>
                    <span class="dtl-tag ok">{isEn() ? "Done" : "Готово"}</span>
                  </button>
                {/each}
              {/if}
              {#if (dayTimelineFilter === "all" || dayTimelineFilter === "planned") && dd.planned_tasks.filter((t) => t.time_label && t.time_label !== "00:00").length > 0}
                {#each dd.planned_tasks.filter((t) => t.time_label && t.time_label !== "00:00") as tk (tk.uid)}
                  <button type="button" class="dtl-row planned clickable" onclick={() => openTaskFromStats(tk.uid)}>
                    <span class="dtl-dot prio-{tk.priority}"></span>
                    <span class="dtl-body">
                      <span class="dtl-title truncate">{tk.title}</span>
                      <span class="dtl-sub tabular">{tk.time_label}{tk.list_name ? ` · ${tk.list_name}` : ""}</span>
                    </span>
                    <span class="dtl-tag">{isEn() ? "Open" : "В плане"}</span>
                  </button>
                {/each}
              {/if}
              {#if (dayTimelineFilter === "sessions" && dd.focus_sessions.length === 0)
                || (dayTimelineFilter === "completed" && dd.completed_tasks.length === 0)
                || (dayTimelineFilter === "planned" && dd.planned_tasks.length === 0)
                || (dayTimelineFilter === "all" && dd.focus_sessions.length === 0 && dd.completed_tasks.length === 0 && dd.planned_tasks.length === 0)}
                <div class="panel-empty">{isEn() ? "No entries for this filter" : "Нет записей для выбранного фильтра"}</div>
              {/if}
            </div>
          </div>

          <div class="day-side-stack">
            <div class="panel-card">
              <div class="panel-head"><h3>{isEn() ? "Day breakdowns" : "Распределение за день"}</h3></div>
              {#if dd.by_list_tasks.length > 0}
                {@const dayArcs = buildDonutArcs(dd.by_list_tasks)}
                <div class="donut-row">
                  <svg viewBox="0 0 100 100" class="donut-svg day-donut">
                    <circle cx="50" cy="50" r="38" fill="none" stroke="var(--bg-void)" stroke-width="12" />
                    {#each dayArcs as arc}
                      <circle
                        cx="50"
                        cy="50"
                        r="38"
                        fill="none"
                        stroke={arc.color}
                        stroke-width="12"
                        stroke-dasharray={arc.dashArray}
                        stroke-dashoffset={arc.dashOffset}
                        transform="rotate(-90 50 50)"
                      />
                    {/each}
                    <text x="50" y="54" text-anchor="middle" class="donut-center">{dd.completed_count}</text>
                  </svg>
                  <div class="bd-list">
                    {#each dayArcs as arc}
                      <div class="bd-row">
                        <span class="bd-dot" style="background: {arc.color};"></span>
                        <span class="bd-lbl truncate">{arc.row.label}</span>
                        <span class="bd-val tabular">{arc.row.value} ({arc.row.share_pct}%)</span>
                      </div>
                    {/each}
                  </div>
                </div>
              {:else}
                <div class="panel-empty compact">{isEn() ? "No completed tasks by list yet" : "Выполненных задач по спискам пока нет"}</div>
              {/if}
              {#if dd.by_list_focus.length > 0}
                <div class="day-sub-lbl">{isEn() ? "Focus by list" : "Фокус по спискам"}</div>
                <div class="bars-stack">
                  {#each dd.by_list_focus as r}
                    <div class="bar-item">
                      <span class="bi-lbl truncate">{r.label}</span>
                      <div class="bi-track"><div class="bi-fill" style="width: {r.share_pct}%; background: {r.color || 'var(--chart-l3)'};"></div></div>
                      <span class="bi-val tabular">{fmtHm(r.value)}</span>
                    </div>
                  {/each}
                </div>
              {/if}
              {#if dd.by_priority_tasks.length > 0}
                <div class="day-sub-lbl">{isEn() ? "Tasks by priority" : "По приоритету"}</div>
                <div class="bars-stack">
                  {#each dd.by_priority_tasks as pr}
                    <div class="bar-item">
                      <span class="bi-lbl">{pr.label}</span>
                      <div class="bi-track"><div class="bi-fill" style="width: {pr.share_pct}%; background: {pr.color || 'var(--chart-l3)'};"></div></div>
                      <span class="bi-val tabular">{pr.value}</span>
                    </div>
                  {/each}
                </div>
              {/if}
            </div>

            <div class="panel-card">
              <div class="panel-head">
                <h3>{isEn() ? "Habits status" : "Привычки дня"}</h3>
                <span class="range-chip tabular">{dd.habits_done}/{dd.habits_total}</span>
              </div>
              {#if dd.habits.length === 0}
                <div class="panel-empty compact">{isEn() ? "No habits tracked" : "Привычек пока нет"}</div>
              {:else}
                <div class="day-habits-list">
                  {#each dd.habits as h (h.uid)}
                    <div class="dh-row" class:done={h.done}>
                      <span class="dh-ico">{h.icon || "✨"}</span>
                      <span class="dh-name truncate">{h.name}</span>
                      <span class="dh-val tabular">{h.value}/{h.goal}{h.unit ? ` ${h.unit}` : ""}</span>
                      <span class="dh-streak tabular">🔥{h.current_streak}</span>
                      <span class="dh-check">{h.done ? "✓" : "○"}</span>
                    </div>
                  {/each}
                </div>
              {/if}
            </div>

            <div class="panel-card">
              <div class="panel-head">
                <h3>{isEn() ? "7-day context" : "Контекст последних 7 дней"}</h3>
                <span class="kpi-hint">{isEn() ? "Click bar to open day" : "Клик по дню для перехода"}</span>
              </div>
              <div class="spark7-grid">
                {#each dd.last_7_days as sp (sp.key)}
                  {@const isCur = sp.key === dd.date}
                  {@const scoreH = Math.max(sp.focus_minutes > 0 || sp.completed > 0 ? 14 : 4, Math.round((Math.max(sp.focus_minutes, sp.completed * 15) / maxSparkFocus) * 100))}
                  <button
                    type="button"
                    class="spark7-col"
                    class:active={isCur}
                    title={`${sp.key}: ${sp.completed} ${isEn() ? "tasks" : "зад."}, ${sp.focus_minutes}${isEn() ? "m" : "м"}`}
                    onclick={() => {
                      if (period === "custom") { customFrom = sp.key; customTo = sp.key; } else { dayDate = sp.key; }
                    }}
                  >
                    <div class="sp-bar-wrap">
                      <div class="sp-bar" style="height: {scoreH}%;"></div>
                    </div>
                    <span class="sp-num tabular">{sp.completed}</span>
                    <span class="sp-lbl tabular">{sp.label}</span>
                  </button>
                {/each}
              </div>
            </div>
          </div>
        </div>

      {:else if subTab === "overview"}
        {@const taskD = deltaBadge(b.overview.period_completed, b.overview.prev_period_completed)}
        {@const focusD = deltaBadge(b.overview.period_focus_minutes, b.overview.prev_period_focus_minutes, isEn() ? "m" : "м")}
        <div class="kpi-grid four">
          <div class="kpi-card">
            <div class="kpi-lbl">{t("completedTasks")}</div>
            <div class="kpi-val tabular">{b.overview.period_completed}</div>
            <div class="kpi-sub tabular">
              <span class="delta" class:pos={taskD.positive} class:neg={!taskD.positive && !taskD.neutral}>
                {taskD.text}
              </span>
            </div>
          </div>
          {#if !jediEnabled}
            <div class="kpi-card">
              <div class="kpi-lbl">{t("completionRate")}</div>
              <div class="kpi-val tabular">{b.overview.period_completion_rate_pct.toFixed(1)}%</div>
              <div class="kpi-sub tabular">
                {t("today")}: {b.overview.today_completed}
              </div>
            </div>
          {/if}
          <div class="kpi-card">
            <div class="kpi-lbl">{t("focusTimePomo")}</div>
            <div class="kpi-val tabular">{fmtHm(b.overview.period_focus_minutes)}</div>
            <div class="kpi-sub tabular">
              {b.overview.period_pomo_count} {t("pomoCountSuffix")} · <span class="delta" class:pos={focusD.positive}>{focusD.text}</span>
            </div>
          </div>
          {#if !hideAchieveScore}
            <div class="kpi-card accent-card">
              <div class="kpi-lbl">{t("achievementScore")}</div>
              <div class="kpi-val tabular">{b.overview.achievement_score.toLocaleString(localeCode())}</div>
              <div class="kpi-sub tabular">
                {b.overview.total_completed_all_time.toLocaleString(localeCode())} · {b.overview.days_active}{isEn() ? "d" : " дн"}
              </div>
            </div>
          {/if}
        </div>

        {#if jediEnabled && store.jediMetrics}
          {@const jm = store.jediMetrics}
          {@const nd = jm.net_delta_7d}
          {@const ap = jm.backlog_age_profile}
          {@const apMax = Math.max(1, ap.d0_3, ap.d4_7, ap.d8_30, ap.d30_plus)}
          {@const ndMax = Math.max(1, nd.created_7d, nd.completed_7d + nd.cancelled_7d)}
          <div class="jedi-stats-grid">
            <div class="panel-card">
              <div class="panel-head">
                <h3>{t("jediNetDeltaTitle")}</h3>
                <span class="kpi-hint tabular">{nd.net_delta > 0 ? `+${nd.net_delta}` : nd.net_delta}</span>
              </div>
              <div class="jedi-age-bars" role="img" aria-label={t("jediNetDeltaTitle")}>
                <div class="jedi-age-row wide-lbl">
                  <span class="jedi-age-lbl">{isEn() ? "In" : "Приток"}</span>
                  <div class="jedi-age-track">
                    <div class="jedi-age-fill" style="width:{nd.created_7d > 0 ? Math.max(4, Math.round((nd.created_7d / ndMax) * 100)) : 0}%;background:var(--warn);"></div>
                  </div>
                  <span class="jedi-age-val tabular">{nd.created_7d}</span>
                </div>
                <div class="jedi-age-row wide-lbl">
                  <span class="jedi-age-lbl">{isEn() ? "Out" : "Отток"}</span>
                  <div class="jedi-age-track">
                    <div class="jedi-age-fill" style="width:{nd.completed_7d + nd.cancelled_7d > 0 ? Math.max(4, Math.round(((nd.completed_7d + nd.cancelled_7d) / ndMax) * 100)) : 0}%;background:var(--ok);"></div>
                  </div>
                  <span class="jedi-age-val tabular">{nd.completed_7d + nd.cancelled_7d}</span>
                </div>
              </div>
            </div>

            <div class="panel-card">
              <div class="panel-head">
                <h3>{t("jediBacklogAgeTitle")}</h3>
                <button type="button" class="act-btn" onclick={() => (pruneModalOpen = true)}>{t("jediPrune10Btn")}</button>
              </div>
              <div class="jedi-td-row tabular">{t("jediTaskDays")}: <strong>{jm.task_days}</strong></div>
              <div class="jedi-age-bars" role="img" aria-label={t("jediBacklogAgeTitle")}>
                {#each [
                  { lbl: isEn() ? "0–3d" : "0–3д", val: ap.d0_3, col: "var(--ok)" },
                  { lbl: isEn() ? "4–7d" : "4–7д", val: ap.d4_7, col: "var(--accent)" },
                  { lbl: isEn() ? "8–30d" : "8–30д", val: ap.d8_30, col: "var(--warn)" },
                  { lbl: isEn() ? "30+d" : "30+д", val: ap.d30_plus, col: "var(--danger)" },
                ] as bar (bar.lbl)}
                  {@const pct = bar.val > 0 ? Math.max(4, Math.round((bar.val / apMax) * 100)) : 0}
                  <div class="jedi-age-row">
                    <span class="jedi-age-lbl tabular">{bar.lbl}</span>
                    <div class="jedi-age-track">
                      <div class="jedi-age-fill" style="width:{pct}%;background:{bar.col};"></div>
                    </div>
                    <span class="jedi-age-val tabular">{bar.val}</span>
                  </div>
                {/each}
              </div>
            </div>

            <div class="panel-card">
              <div class="panel-head">
                <h3>{t("jediInboxDaysTitle")}</h3>
                <span class="kpi-hint tabular">{t("jediTaguchiLabel")}: {jm.inbox_days.taguchi}</span>
              </div>
              <div class="jedi-kv-rows">
                <div class="jedi-kv-row">
                  <span>{isEn() ? "Items" : "Записей"}</span>
                  <strong class="tabular">{jm.inbox_days.count}</strong>
                </div>
                <div class="jedi-kv-row">
                  <span>{isEn() ? "Linear" : "Линейные"}</span>
                  <strong class="tabular">{jm.inbox_days.linear}</strong>
                </div>
                {#if jm.inbox_days.last_inbox_zero_day}
                  <div class="jedi-kv-row">
                    <span>{isEn() ? "Last Inbox Zero" : "Последний разбор в 0"}</span>
                    <strong class="tabular">{jm.inbox_days.last_inbox_zero_day.slice(5)}</strong>
                  </div>
                {/if}
              </div>
            </div>

            {#if gmailMailDays?.connected}
              <div class="panel-card">
                <div class="panel-head">
                  <h3>{t("jediGmailMailDaysTitle")}</h3>
                  <div style="display:flex;align-items:center;gap:6px;">
                    <span class="kpi-hint tabular">{t("jediTaguchiLabel")}: {gmailMailDays.taguchi_days}</span>
                    <button
                      type="button"
                      class="act-btn"
                      disabled={gmailLoading}
                      onclick={() => void loadGmailMailDays(true)}
                      title={isEn() ? "Refresh Gmail unread age" : "Обновить возраст Gmail"}
                    >
                      {gmailLoading ? "…" : "↻"}
                    </button>
                  </div>
                </div>
                <div class="jedi-kv-rows">
                  <div class="jedi-kv-row">
                    <span>{isEn() ? "Inbox" : "Писем"}</span>
                    <strong class="tabular">{gmailMailDays.count}{gmailMailDays.truncated ? "+" : ""}</strong>
                  </div>
                  <div class="jedi-kv-row">
                    <span>{isEn() ? "Linear" : "Линейные"}</span>
                    <strong class="tabular">{gmailMailDays.linear_days}</strong>
                  </div>
                </div>
                {#if gmailMailDays.error || gmailError}
                  <div style="font-size:10.5px;color:var(--warn);margin-top:2px;">{gmailMailDays.error || gmailError}</div>
                {/if}
              </div>
            {/if}
            {#if !gmailMailDays?.connected && gmailError}
              <div class="panel-card">
                <div class="panel-head">
                  <h3>{t("jediGmailMailDaysTitle")}</h3>
                  <button type="button" class="act-btn" disabled={gmailLoading} onclick={() => void loadGmailMailDays(true)}>↻</button>
                </div>
                <div style="font-size:11px;color:var(--warn);">{gmailError}</div>
              </div>
            {/if}
          </div>

          <div class="jedi-takeaway-box">
            <span class="jedi-takeaway-txt">
              {#if nd.net_delta > 2}
                {isEn()
                  ? `You added ${nd.net_delta} more tasks than you closed this week — trim 10% of the oldest items to lower pressure.`
                  : `За неделю пришло на ${nd.net_delta} задач больше, чем закрылось — проредите 10% самых старых, чтобы снять давление.`}
              {:else if ap.d30_plus >= 5}
                {isEn()
                  ? `${ap.d30_plus} items have been sitting for 30+ days — worth checking if you still want them.`
                  : `В списке ${ap.d30_plus} дел старше 30 дней — стоит спокойно решить, какие ещё нужны.`}
              {:else}
                {isEn()
                  ? "Healthy inflow/outflow balance this week — keep a calm pace."
                  : "Хороший баланс притока и закрытых дел за неделю — держите спокойный темп."}
              {/if}
            </span>
            <div style="display:flex;gap:6px;flex-wrap:wrap;">
              <button type="button" class="act-btn" onclick={() => (pruneModalOpen = true)}>
                {isEn() ? "Prune 10% oldest" : "Проредить 10% самых старых"}
              </button>
              {#if aiReadyStats}
                <button
                  type="button"
                  class="act-btn"
                  onclick={() =>
                    store.openAiPanel(
                      "statistics",
                      null,
                      t("statistics"),
                      isEn()
                        ? "Suggest a gentle 10% pruning plan for my oldest tasks (mark as Won't Do with a reason or move to Incubator, never delete) and summarize inflow/outflow balance."
                        : "Предложи бережное прореживание 10% самых старых задач (отметить как «Не буду» с причиной или перенести в Инкубатор, без удалений) и короткий вывод по балансу недели.",
                    )}
                >{t("jediWithAiBtn")}</button>
              {/if}
            </div>
          </div>

          {#if recentReflections.length > 0}
            {@const sortedEnergy = [...recentReflections].sort((a, b) => a.day_key.localeCompare(b.day_key)).slice(-14)}
            {@const tiredCnt = sortedEnergy.filter((r) => r.morning_freshness !== null && r.morning_freshness <= 4).length}
            {@const okCnt = sortedEnergy.filter((r) => r.morning_freshness !== null && r.morning_freshness >= 5 && r.morning_freshness <= 7).length}
            {@const freshCnt = sortedEnergy.filter((r) => r.morning_freshness !== null && r.morning_freshness >= 8).length}
            {@const trendByKey = new Map((b.overview.trends ?? []).map((tp) => [tp.key, tp]))}
            {@const freshDays = sortedEnergy.filter((r) => r.morning_freshness !== null && r.morning_freshness >= 8 && trendByKey.has(r.day_key)).map((r) => trendByKey.get(r.day_key)!)}
            {@const tiredDays = sortedEnergy.filter((r) => r.morning_freshness !== null && r.morning_freshness <= 4 && trendByKey.has(r.day_key)).map((r) => trendByKey.get(r.day_key)!)}
            {@const avgFreshDone = freshDays.length > 0 ? freshDays.reduce((s, d) => s + d.completed, 0) / freshDays.length : null}
            {@const avgFreshMin = freshDays.length > 0 ? freshDays.reduce((s, d) => s + d.focus_minutes, 0) / freshDays.length : null}
            {@const avgTiredDone = tiredDays.length > 0 ? tiredDays.reduce((s, d) => s + d.completed, 0) / tiredDays.length : null}
            {@const avgTiredMin = tiredDays.length > 0 ? tiredDays.reduce((s, d) => s + d.focus_minutes, 0) / tiredDays.length : null}
            <div class="panel-card" style="padding:12px 14px;">
              <div class="panel-head">
                <h3>{isEn() ? "Energy & Rhythm (14 days)" : "Энергия и ритм (14 дней)"}</h3>
                <span class="kpi-hint tabular">
                  {isEn()
                    ? `Fresh: ${freshCnt} · Okay: ${okCnt} · Tired: ${tiredCnt}`
                    : `Свежий: ${freshCnt} · Норм: ${okCnt} · Устал: ${tiredCnt}`}
                </span>
              </div>
              <div style="display:flex;gap:6px;flex-wrap:wrap;align-items:center;">
                {#each sortedEnergy as ref (ref.day_key)}
                  {@const score = ref.morning_freshness}
                  {@const lbl = score === null ? "—" : score <= 4 ? (isEn() ? "Tired" : "Устал") : score <= 7 ? (isEn() ? "Okay" : "Норм") : (isEn() ? "Fresh" : "Свежий")}
                  {@const col = score === null ? "var(--border-default)" : score <= 4 ? "var(--danger)" : score <= 7 ? "var(--warn)" : "var(--ok)"}
                  <span
                    class="tabular"
                    title={`${ref.day_key}: ${lbl}`}
                    style="display:inline-flex;align-items:center;gap:5px;padding:3px 8px;border-radius:999px;border:1px solid var(--border-subtle);background:var(--bg-void);font-size:11px;color:var(--ink-secondary);"
                  >
                    <span style="width:7px;height:7px;border-radius:50%;background:{col};display:inline-block;"></span>
                    <span>{ref.day_key.slice(5)}</span>
                    <span style="color:var(--ink-muted);">{lbl}</span>
                  </span>
                {/each}
              </div>
              {#if avgFreshDone !== null || avgTiredDone !== null}
                <div class="kpi-hint tabular" style="margin-top:8px;font-size:11px;color:var(--ink-secondary);">
                  {#if avgFreshDone !== null && avgFreshMin !== null}
                    {isEn()
                      ? `Fresh days avg: ${avgFreshDone.toFixed(1)} tasks · ${fmtHm(Math.round(avgFreshMin))}`
                      : `Свежие дни (среднее): ${avgFreshDone.toFixed(1)} задач · ${fmtHm(Math.round(avgFreshMin))}`}
                  {/if}
                  {#if avgFreshDone !== null && avgTiredDone !== null} · {/if}
                  {#if avgTiredDone !== null && avgTiredMin !== null}
                    {isEn()
                      ? `Tired days avg: ${avgTiredDone.toFixed(1)} tasks · ${fmtHm(Math.round(avgTiredMin))}`
                      : `Уставшие дни (среднее): ${avgTiredDone.toFixed(1)} задач · ${fmtHm(Math.round(avgTiredMin))}`}
                  {/if}
                </div>
              {/if}
            </div>
          {/if}

          {#if lowFreshDays >= 7}
            <div class="jedi-fatigue-alert" role="note">
              <span>
                {isEn()
                  ? `Low morning freshness (≤4/10) recorded on ${lowFreshDays} of the last 14 days. Consider lowering the load (No-List Day), prioritizing sleep, and checking in with a doctor (therapist/neurologist) if fatigue persists despite rest.`
                  : `Низкая утренняя свежесть (≤4/10) отмечена в ${lowFreshDays} из последних 14 записей. Берегите сон, снизьте нагрузку («День без списка»), а если усталость не проходит после отдыха — стоит проконсультироваться с врачом (терапевт/невролог).`}
              </span>
              <button type="button" class="act-btn" onclick={() => (fatigueModalOpen = true)}>
                {t("jediFatigueGuideLink")}
              </button>
            </div>
          {/if}

          <div class="jedi-noise-row">
            <span class="jedi-noise-note">{t("jediNoiseFootnote")}</span>
            <button type="button" class="act-btn" onclick={() => (fatigueModalOpen = true)}>
              {t("jediFatigueGuideLink")}
            </button>
          </div>
        {/if}

        <div class="alltime-strip">
          <div class="at-item"><span class="at-k">{t("totalTasksDb")}</span><strong class="tabular">{b.overview.total_items_all_time.toLocaleString(localeCode())}</strong></div>
          <div class="at-item"><span class="at-k">{t("listsCount")}</span><strong class="tabular">{b.overview.lists_count}</strong></div>
          <div class="at-item"><span class="at-k">{t("totalPomoAll")}</span><strong class="tabular">{b.overview.total_pomo_all_time.toLocaleString(localeCode())}</strong></div>
          <div class="at-item"><span class="at-k">{t("allTimeFocus")}</span><strong class="tabular">{fmtHm(b.overview.total_focus_minutes_all_time)}</strong></div>
          <div class="at-item"><span class="at-k">{t("activeHabitsStat")}</span><strong class="tabular">{jediEnabled ? b.habits.active_count : `${b.habits.active_count} (${b.habits.overall_rate_pct.toFixed(1)}%)`}</strong></div>
        </div>

        {#if period === "week" && b.week_detail}
          {@const wd = b.week_detail}
          {@const maxWkFocus = Math.max(1, ...wd.days.map((d) => Math.max(d.focus_minutes, d.completed * 15)))}
          <div class="panel-card">
            <div class="panel-head">
              <h3>{isEn() ? "Weekly Plan vs Fact (Mon–Sun)" : "Неделя: План / Факт (Пн–Вс)"}</h3>
              <span class="kpi-hint tabular">
                {isEn() ? "Best" : "Лучший"}: {wd.best_day_label ?? "—"} ({wd.best_day_completed})
                · {isEn() ? "vs prev week" : "к пред. неделе"}: {deltaBadge(b.overview.period_completed, wd.prev_week_completed).text}
              </span>
            </div>
            <div class="period-bars-grid">
              {#each wd.days as d (d.date)}
                {@const hPct = Math.max(d.completed > 0 || d.focus_minutes > 0 ? 12 : 4, Math.round((Math.max(d.focus_minutes, d.completed * 15) / maxWkFocus) * 100))}
                <button type="button" class="pbar-col" onclick={() => { dayDate = d.date; period = "day"; }}>
                  <div class="pbar-track"><div class="pbar-fill" style="height: {hPct}%;"></div></div>
                  <span class="pbar-val tabular">{d.completed}/{d.planned + d.completed}</span>
                  <span class="pbar-sub tabular">{fmtHm(d.focus_minutes)}</span>
                  <span class="pbar-lbl">{d.label}</span>
                </button>
              {/each}
            </div>
            {#if wd.habits_grid.length > 0}
              <div class="wk-habit-grid">
                {#each wd.habits_grid as hg (hg.uid)}
                  <div class="wh-row">
                    <span class="wh-name truncate">{hg.icon || "✨"} {hg.name}</span>
                    <div class="wh-dots">
                      {#each hg.days as done}
                        <span class="wh-dot" class:done style={done && hg.color ? `background:${hg.color}` : ""}></span>
                      {/each}
                    </div>
                    <span class="wh-cnt tabular">{hg.done_count}/7</span>
                  </div>
                {/each}
              </div>
            {/if}
          </div>
        {:else if period === "month" && b.month_detail}
          {@const md = b.month_detail}
          {@const maxMoComp = Math.max(1, ...md.weeks.map((w) => w.completed))}
          <div class="panel-card">
            <div class="panel-head">
              <h3>{isEn() ? "Monthly Weekly Rollups (W1–W5)" : "Месяц по неделям (W1–W5)"}</h3>
              <span class="kpi-hint tabular">
                {isEn() ? "Active days" : "Активных дней"}: {md.active_days}/{md.total_days}
                · {isEn() ? "vs prev month" : "к пред. мес."}: {deltaBadge(b.overview.period_completed, md.prev_month_completed).text}
              </span>
            </div>
            <div class="period-bars-grid">
              {#each md.weeks as wk (wk.label)}
                {@const hPct = Math.max(wk.completed > 0 ? 12 : 4, Math.round((wk.completed / maxMoComp) * 100))}
                <div class="pbar-col static">
                  <div class="pbar-track"><div class="pbar-fill cyan" style="height: {hPct}%;"></div></div>
                  <span class="pbar-val tabular">{wk.completed}</span>
                  <span class="pbar-sub tabular">{fmtHm(wk.focus_minutes)}</span>
                  <span class="pbar-lbl">{wk.label}</span>
                </div>
              {/each}
            </div>
          </div>
        {:else if period === "year" && b.year_detail}
          {@const yd = b.year_detail}
          {@const maxYrComp = Math.max(1, ...yd.months.map((m) => m.completed))}
          <div class="panel-card">
            <div class="panel-head">
              <h3>{isEn() ? "12-Month Trend & Milestones" : "Динамика по 12 месяцам и вехи года"}</h3>
              <span class="kpi-hint tabular">
                {isEn() ? "Best month" : "Лучший мес."}: {yd.best_month_label ?? "—"} ({yd.best_month_completed})
                · {isEn() ? "Best streak" : "Серия"}: {yd.best_streak_days}{isEn() ? "d" : "д"}
              </span>
            </div>
            <div class="period-bars-grid twelve">
              {#each yd.months as mo (mo.month_key)}
                {@const hPct = Math.max(mo.completed > 0 ? 10 : 3, Math.round((mo.completed / maxYrComp) * 100))}
                <div class="pbar-col static" title={`${mo.label}: ${mo.completed} · ${fmtHm(mo.focus_minutes)}`}>
                  <div class="pbar-track"><div class="pbar-fill" style="height: {hPct}%;"></div></div>
                  <span class="pbar-val tabular">{mo.completed}</span>
                  <span class="pbar-lbl">{mo.label}</span>
                </div>
              {/each}
            </div>
          </div>
        {/if}

        {@const tl = trendLinePoints(b.overview.trends, 680, 170)}
        <div class="panel-card">
          <div class="panel-head">
            <h3>{t("productivityTrend")}</h3>
            <div class="legend">
              <span class="leg-item"><i style="background: var(--accent);"></i> {t("tasks")}</span>
              <span class="leg-item"><i style="background: var(--chart-cyan, #00d2ff);"></i> {t("pomodoro")}</span>
            </div>
          </div>
          <div class="svg-wrap">
            <svg viewBox="0 0 680 195" class="trend-svg">
              <line x1="0" y1="45" x2="680" y2="45" class="grid-ln" />
              <line x1="0" y1="90" x2="680" y2="90" class="grid-ln" />
              <line x1="0" y1="135" x2="680" y2="135" class="grid-ln" />
              {#if tl.focusPath}
                <path d={tl.focusPath} fill="none" stroke="var(--chart-cyan, #00d2ff)" stroke-width="2" stroke-opacity="0.88" />
              {/if}
              {#if tl.taskPath}
                <path d={tl.taskPath} fill="none" stroke="var(--accent)" stroke-width="2.5" />
              {/if}
              {#each b.overview.trends as pt, idx}
                {@const x = b.overview.trends.length > 1 ? (idx * 680) / (b.overview.trends.length - 1) : 340}
                {@const yt = 170 - (pt.completed / tl.maxT) * 156 - 6}
                {@const yf = 170 - (pt.focus_minutes / tl.maxF) * 156 - 6}
                {@const stride = Math.max(1, Math.ceil(b.overview.trends.length / 6))}
                {@const showLbl = idx === 0 || idx === b.overview.trends.length - 1 || (idx % stride === 0 && b.overview.trends.length - 1 - idx >= Math.ceil(stride * 0.6))}
                <circle cx={x} cy={yt} r={hoveredTrendIdx === idx ? 5 : 3} fill="var(--accent)" />
                <circle cx={x} cy={yf} r={hoveredTrendIdx === idx ? 4.5 : 2.5} fill="var(--chart-cyan, #00d2ff)" />
                <rect
                  x={x - 12}
                  y="0"
                  width="24"
                  height="175"
                  fill="transparent"
                  role="presentation"
                  onmouseenter={() => (hoveredTrendIdx = idx)}
                  onmouseleave={() => (hoveredTrendIdx = null)}
                />
                {#if showLbl}
                  <text
                    x={x}
                    y="190"
                    text-anchor={idx === 0 ? "start" : idx === b.overview.trends.length - 1 ? "end" : "middle"}
                    class="axis-txt"
                  >{pt.label}</text>
                {/if}
              {/each}
            </svg>
            {#if hoveredTrendIdx !== null && b.overview.trends[hoveredTrendIdx]}
              {@const hp = b.overview.trends[hoveredTrendIdx]}
              <div class="chart-tooltip tabular">
                <strong>{hp.key}</strong> · {isEn() ? `Completed: ${hp.completed} · Created: ${hp.created} · Focus: ${hp.focus_minutes}m (${hp.pomo_count} pomo)` : `Выполнено: ${hp.completed} · Создано: ${hp.created} · Фокус: ${hp.focus_minutes}м (${hp.pomo_count} помо)`}
              </div>
            {/if}
          </div>
        </div>

      {:else if subTab === "tasks"}
        <div class="kpi-grid four">
          <div class="kpi-card">
            <div class="kpi-lbl">{isEn() ? "Completed" : "Завершено"}</div>
            <div class="kpi-val tabular">{b.tasks.completed}</div>
            <div class="kpi-sub tabular">{isEn() ? "Open now" : "Открыто сейчас"}: {b.tasks.open_total}</div>
          </div>
          <div class="kpi-card">
            <div class="kpi-lbl">{isEn() ? "On time / Overdue" : "Вовремя / Просрочено"}</div>
            <div class="kpi-val tabular">{b.tasks.on_time} / {b.tasks.overdue_completed}</div>
            <div class="kpi-sub tabular">{isEn() ? `No date: ${b.tasks.undated_completed} · Canc.: ${b.tasks.cancelled}` : `Без даты: ${b.tasks.undated_completed} · Отм.: ${b.tasks.cancelled}`}</div>
          </div>
          <div class="kpi-card">
            <div class="kpi-lbl">{isEn() ? "Lead Time (median)" : "Lead Time (медиана)"}</div>
            <div class="kpi-val tabular">{b.tasks.median_lead_hours.toFixed(1)} {isEn() ? "h" : "ч"}</div>
            <div class="kpi-sub">{isEn() ? "From creation to completion" : "От создания до завершения"}</div>
          </div>
          <div class="kpi-card">
            <div class="kpi-lbl">{isEn() ? "Overdue open" : "Просрочено открытых"}</div>
            <div class="kpi-val tabular" style="color: {b.tasks.current_overdue_open > 0 ? 'var(--danger)' : 'var(--ok)'};">
              {b.tasks.current_overdue_open}
            </div>
            <div class="kpi-sub">{isEn() ? "Need rescheduling" : "Требуют перепланирования"}</div>
          </div>
        </div>

        <div class="two-cols">
          <div class="panel-card">
            <div class="panel-head"><h3>{isEn() ? "By list" : "По спискам"}</h3></div>
            {#if b.tasks.by_list.length === 0}
              <div class="panel-empty">{isEn() ? "No completed tasks in the selected period" : "Нет завершённых задач за выбранный период"}</div>
            {:else}
              {@const arcs = buildDonutArcs(b.tasks.by_list)}
              <div class="donut-row">
                <svg viewBox="0 0 100 100" class="donut-svg">
                  <circle cx="50" cy="50" r="38" fill="none" stroke="var(--bg-void)" stroke-width="12" />
                  {#each arcs as arc}
                    <circle
                      cx="50"
                      cy="50"
                      r="38"
                      fill="none"
                      stroke={arc.color}
                      stroke-width="12"
                      stroke-dasharray={arc.dashArray}
                      stroke-dashoffset={arc.dashOffset}
                      transform="rotate(-90 50 50)"
                    />
                  {/each}
                  <text x="50" y="54" text-anchor="middle" class="donut-center">{b.tasks.completed}</text>
                </svg>
                <div class="bd-list">
                  {#each arcs as arc}
                    <div class="bd-row">
                      <span class="bd-dot" style="background: {arc.color};"></span>
                      <span class="bd-lbl truncate">{arc.row.label}</span>
                      <span class="bd-val tabular">{arc.row.value} ({arc.row.share_pct}%)</span>
                    </div>
                  {/each}
                </div>
              </div>
            {/if}
          </div>

          <div class="panel-card">
            <div class="panel-head"><h3>{isEn() ? "By priority & weekday" : "По приоритету и дням недели"}</h3></div>
            <div class="bars-stack">
              {#each b.tasks.by_priority as pr}
                <div class="bar-item">
                  <span class="bi-lbl">{pr.label}</span>
                  <div class="bi-track"><div class="bi-fill" style="width: {pr.share_pct}%; background: {pr.color || 'var(--accent)'};"></div></div>
                  <span class="bi-val tabular">{pr.value}</span>
                </div>
              {/each}
            </div>
            <div class="wd-bars">
              {#each b.tasks.by_weekday as wd}
                {@const maxW = Math.max(1, ...b.tasks.by_weekday.map((x) => x.value))}
                <div class="wd-col">
                  <div class="wd-bar-wrap">
                    <div class="wd-bar" style="height: {Math.round((wd.value / maxW) * 100)}%;" title="{wd.label}: {wd.value}"></div>
                  </div>
                  <span class="wd-num tabular">{wd.value}</span>
                  <span class="wd-lbl">{wd.label}</span>
                </div>
              {/each}
            </div>
          </div>
        </div>

        <div class="two-cols">
          <div class="panel-card">
            <div class="panel-head"><h3>{isEn() ? "Top tags" : "Топ меток"}</h3></div>
            {#if b.tasks.by_tag.length === 0}
              <div class="panel-empty">{isEn() ? "No tags on completed tasks in this period" : "Нет меток у выполненных задач за период"}</div>
            {:else}
              <div class="bars-stack">
                {#each b.tasks.by_tag as tg}
                  <div class="bar-item">
                    <span class="bi-lbl truncate">{tg.label}</span>
                    <div class="bi-track"><div class="bi-fill" style="width: {tg.share_pct}%; background: {tg.color || 'var(--accent)'};"></div></div>
                    <span class="bi-val tabular">{tg.value}</span>
                  </div>
                {/each}
              </div>
            {/if}
          </div>

          <div class="panel-card">
            <div class="panel-head"><h3>{isEn() ? "Most overdue tasks" : "Самые просроченные задачи"}</h3></div>
            {#if b.tasks.longest_overdue.length === 0}
              <div class="panel-empty">{isEn() ? "No overdue open tasks" : "Просроченных открытых задач нет"}</div>
            {:else}
              <div class="od-list">
                {#each b.tasks.longest_overdue as od (od.uid)}
                  <button
                    type="button"
                    class="od-row"
                    onclick={async () => {
                      store.activeTab = "tasks";
                      if (document.documentElement.classList.contains("is-mobile-ui")) {
                        await store.openDetailOverlay(od.uid);
                      } else {
                        await store.selectItem(od.uid);
                      }
                    }}
                  >
                    <span class="od-title truncate">{od.title}</span>
                    <span class="od-days tabular">-{od.days_overdue}{isEn() ? "d" : "д"}</span>
                  </button>
                {/each}
              </div>
            {/if}
          </div>
        </div>

      {:else if subTab === "focus"}
        {@const maxHourVal = Math.max(1, ...b.focus.hourly_profile.map((h) => (hourlyMode === "focus" ? h.focus_minutes : h.tasks_completed)))}
        <div class="kpi-grid four">
          <div class="kpi-card">
            <div class="kpi-lbl">{isEn() ? `Today (goal ${b.focus.daily_goal_pomo} pomo)` : `Сегодня (цель ${b.focus.daily_goal_pomo} помо)`}</div>
            <div class="kpi-val tabular">{b.focus.today_pomo} {isEn() ? "pomo" : "помо"}</div>
            <div class="kpi-sub tabular">{fmtHm(b.focus.today_minutes)}</div>
          </div>
          <div class="kpi-card">
            <div class="kpi-lbl">{isEn() ? "This period" : "За период"}</div>
            <div class="kpi-val tabular">{fmtHm(b.focus.period_minutes)}</div>
            <div class="kpi-sub tabular">{b.focus.period_pomo} {isEn() ? "pomo sessions" : "помо-сессий"}</div>
          </div>
          <div class="kpi-card">
            <div class="kpi-lbl">{isEn() ? "Daily average" : "Среднее в день"}</div>
            <div class="kpi-val tabular">{fmtHm(b.focus.avg_daily_minutes)}</div>
            <div class="kpi-sub">{isEn() ? "Deep concentration" : "Глубокая концентрация"}</div>
          </div>
          <div class="kpi-card">
            <div class="kpi-lbl">{isEn() ? "All-time total" : "Всего за всё время"}</div>
            <div class="kpi-val tabular">{b.overview.total_pomo_all_time.toLocaleString(localeCode())}</div>
            <div class="kpi-sub tabular">{fmtHm(b.overview.total_focus_minutes_all_time)}</div>
          </div>
        </div>

        <div class="panel-card">
          <div class="panel-head">
            <h3>{isEn() ? "Hourly productivity profile (24h)" : "Профиль продуктивности по часам (24ч)"}</h3>
            <div class="hdr-controls">
              <label
                class="anomaly-toggle"
                title={isEn() ? "Exclude historical outliers > 4 hours without modifying raw DB data" : "Исключать исторические выбросы длительностью > 4 часов без изменения сырых данных в БД"}
              >
                <input type="checkbox" bind:checked={excludeAnomalies} />
                <span>{isEn() ? "Hide anomalies (> 4h)" : "Скрывать аномалии (> 4ч)"}</span>
                {#if (b.focus.filtered_anomalies_count ?? 0) > 0}
                  <span class="anomaly-badge tabular" title={isEn() ? `Excluded sessions: ${b.focus.filtered_anomalies_count} (${fmtHm(b.focus.filtered_anomalies_minutes ?? 0)})` : `Исключено сессий: ${b.focus.filtered_anomalies_count} (${fmtHm(b.focus.filtered_anomalies_minutes ?? 0)})`}>
                    −{b.focus.filtered_anomalies_count}
                  </span>
                {/if}
              </label>
              <div class="seg-mini">
                <button class:active={hourlyMode === "focus"} onclick={() => (hourlyMode = "focus")}>{isEn() ? "Focus (min)" : "Фокус (мин)"}</button>
                <button class:active={hourlyMode === "tasks"} onclick={() => (hourlyMode = "tasks")}>{isEn() ? "Tasks" : "Задачи"}</button>
              </div>
              <button type="button" class="act-btn" onclick={importFocusJsonFile} title={isEn() ? "Import Pomodoro history JSON from TickTick" : "Импорт JSON истории помодоро из TickTick"}>
                <Icon name="download" size={12} /> <span>{isEn() ? "Import JSON history" : "Импорт истории JSON"}</span>
              </button>
            </div>
          </div>
          <div class="hourly-chart">
            {#each b.focus.hourly_profile as hb (hb.hour)}
              {@const v = hourlyMode === "focus" ? hb.focus_minutes : hb.tasks_completed}
              <div
                class="hr-col"
                role="presentation"
                onmouseenter={() => (hoveredHourIdx = hb.hour)}
                onmouseleave={() => (hoveredHourIdx = null)}
              >
                <div class="hr-bar-wrap">
                  <div
                    class="hr-bar"
                    class:tasks-bar={hourlyMode === "tasks"}
                    style="height: {Math.round((v / maxHourVal) * 100)}%;"
                  ></div>
                </div>
                <span class="hr-lbl tabular">{hb.hour % 3 === 0 ? hb.label : ""}</span>
              </div>
            {/each}
          </div>
          {#if hoveredHourIdx !== null && b.focus.hourly_profile[hoveredHourIdx]}
            {@const hh = b.focus.hourly_profile[hoveredHourIdx]}
            <div class="chart-tooltip tabular">
              <strong>{hh.label}:00–{hh.label}:59</strong> · {isEn() ? `Focus: ${hh.focus_minutes}m (${hh.pomo_count} pomo) · Tasks done: ${hh.tasks_completed}` : `Фокус: ${hh.focus_minutes}м (${hh.pomo_count} помо) · Закрыто задач: ${hh.tasks_completed}`}
            </div>
          {/if}
        </div>

        <div class="panel-card">
          <div class="panel-head">
            <h3>{isEn() ? "365-day activity" : "Активность за 365 дней"}</h3>
            {#if hoveredHeatCell}
              <span class="heat-hover tabular">
                {isEn()
                  ? `${hoveredHeatCell.date}: focus ${hoveredHeatCell.focus_minutes}m · tasks ${hoveredHeatCell.tasks_completed} · habits ${hoveredHeatCell.habits_done}`
                  : `${hoveredHeatCell.date}: фокуса ${hoveredHeatCell.focus_minutes}м · задач ${hoveredHeatCell.tasks_completed} · привычек ${hoveredHeatCell.habits_done}`}
              </span>
            {/if}
          </div>
          <div class="heatmap-scroll">
            <div class="heatmap-grid">
              {#each heatColumns as col}
                <div class="hm-col">
                  {#each col as cell (cell.date)}
                    <div
                      class="hm-cell lvl-{cell.level}"
                      role="presentation"
                      onmouseenter={() => (hoveredHeatCell = cell)}
                      title={isEn()
                        ? `${cell.date}: ${cell.focus_minutes}m focus, ${cell.tasks_completed} tasks`
                        : `${cell.date}: ${cell.focus_minutes}м фокуса, ${cell.tasks_completed} задач`}
                    ></div>
                  {/each}
                </div>
              {/each}
            </div>
          </div>
        </div>

        <div class="two-cols">
          <div class="panel-card">
            <div class="panel-head"><h3>{isEn() ? "Focus by list" : "Фокус по спискам"}</h3></div>
            {#if b.focus.by_list.length === 0}
              <div class="panel-empty">{isEn() ? "No detailed focus session logs in this period" : "Нет детальных логов фокус-сессий за период"}</div>
            {:else}
              <div class="bars-stack">
                {#each b.focus.by_list as r}
                  <div class="bar-item">
                    <span class="bi-lbl truncate">{r.label}</span>
                    <div class="bi-track"><div class="bi-fill" style="width: {r.share_pct}%; background: {r.color || 'var(--accent)'};"></div></div>
                    <span class="bi-val tabular">{fmtHm(r.value)}</span>
                  </div>
                {/each}
              </div>
            {/if}
          </div>

          <div class="panel-card">
            <div class="panel-head"><h3>{isEn() ? "Top tasks by focus" : "Топ задач по фокусу"}</h3></div>
            {#if b.focus.by_task.length === 0}
              <div class="panel-empty">{isEn() ? "Start a Pomodoro linked to a task or import history" : "Запустите Помодоро с привязкой к задаче или импортируйте историю"}</div>
            {:else}
              <div class="bars-stack">
                {#each b.focus.by_task as r}
                  <div class="bar-item">
                    <span class="bi-lbl truncate">{r.label}</span>
                    <div class="bi-track"><div class="bi-fill" style="width: {r.share_pct}%; background: var(--accent);"></div></div>
                    <span class="bi-val tabular">{fmtHm(r.value)}</span>
                  </div>
                {/each}
              </div>
            {/if}
          </div>
        </div>

      {:else if subTab === "habits"}
        <div class="kpi-grid three">
          <div class="kpi-card">
            <div class="kpi-lbl">{isEn() ? "Active habits" : "Активных привычек"}</div>
            <div class="kpi-val tabular">{b.habits.active_count}</div>
          </div>
          <div class="kpi-card">
            <div class="kpi-lbl">{isEn() ? "Check-ins this period" : "Чекинов за период"}</div>
            <div class="kpi-val tabular">{b.habits.period_total_checkins}</div>
          </div>
          {#if !jediEnabled}
            <div class="kpi-card">
              <div class="kpi-lbl">{isEn() ? "Overall completion" : "Общее выполнение"}</div>
              <div class="kpi-val tabular">{b.habits.overall_rate_pct.toFixed(1)}%</div>
            </div>
          {/if}
        </div>

        <div class="panel-card">
          <div class="panel-head"><h3>{isEn() ? "Habits summary" : "Сводка привычек"}</h3></div>
          {#if b.habits.habits.length === 0}
            <div class="panel-empty">{isEn() ? "No habits yet" : "Привычек пока нет"}</div>
          {:else}
            <div class="habit-table">
              {#each b.habits.habits as h (h.uid)}
                <div class="ht-row">
                  <span class="ht-icon">{h.icon || "✨"}</span>
                  <span class="ht-name truncate">{h.name}</span>
                  <span class="ht-badge tabular">{isEn() ? `Check-ins: ${h.period_checkins} / total ${h.total_checkins}` : `Чекинов: ${h.period_checkins} / всего ${h.total_checkins}`}</span>
                  <span class="ht-streak tabular">{isEn() ? `Streak: ${h.current_streak} (best ${h.best_streak})` : `Серия: ${h.current_streak} (макс ${h.best_streak})`}</span>
                  <div class="ht-bar"><div class="ht-fill" style="width: {h.completion_rate_pct}%; background: {h.color || 'var(--accent)'};"></div></div>
                  {#if !jediEnabled}<span class="ht-pct tabular">{h.completion_rate_pct.toFixed(0)}%</span>{/if}
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
    {/if}
  </div>
</section>

{#if fatigueModalOpen}
  <div class="jedi-modal-backdrop" role="presentation" onclick={() => (fatigueModalOpen = false)}>
    <div
      class="jedi-modal hairline-panel"
      role="dialog"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.key === "Escape" && (fatigueModalOpen = false)}
    >
      <div class="panel-head">
        <h3>{t("jediFatigueGuideLink")}</h3>
        <button type="button" class="act-btn" onclick={() => (fatigueModalOpen = false)}><Icon name="close" size={14} /></button>
      </div>
      <div class="jedi-guide-lines">
        {#each isEn() ? FATIGUE_GUIDE_EN : FATIGUE_GUIDE_RU as line}
          <p>{line}</p>
        {/each}
      </div>
    </div>
  </div>
{/if}

{#if pruneModalOpen}
  <div class="jedi-modal-backdrop" role="presentation" onclick={() => (pruneModalOpen = false)}>
    <div
      class="jedi-modal hairline-panel"
      role="dialog"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.key === "Escape" && (pruneModalOpen = false)}
    >
      <div class="panel-head">
        <h3>{t("jediPrune10Btn")}</h3>
        <button type="button" class="act-btn" onclick={() => (pruneModalOpen = false)}><Icon name="close" size={14} /></button>
      </div>
      <div class="jedi-prune-list">
        {#each store.jediMetrics?.oldest_prune_candidates ?? [] as cand (cand.uid)}
          <div class="jedi-prune-row">
            <div class="jedi-prune-info">
              <strong class="truncate">{cand.title}</strong>
              <span class="kpi-hint tabular">{cand.age_days}{isEn() ? "d" : "д"}{cand.list_name ? ` · ${cand.list_name}` : ""}</span>
            </div>
            <div class="jedi-prune-acts">
              <button
                type="button"
                class="act-btn"
                onclick={async () => {
                  try {
                    await api.moveItemJediBox(cand.uid, "later");
                    await store.refreshAfterMutation();
                  } catch (err) {
                    console.warn("[jedi] prune moveItemJediBox failed:", err);
                    store.showToast(String(err));
                  }
                }}
              >{t("jediToLater")}</button>
              <button
                type="button"
                class="act-btn"
                onclick={async () => {
                  try {
                    await api.setItemStatus(cand.uid, "cancelled");
                    await store.refreshAfterMutation();
                  } catch (err) {
                    console.warn("[jedi] prune setItemStatus failed:", err);
                    store.showToast(String(err));
                  }
                }}
              >{t("jediForgiveWontDo")}</button>
            </div>
          </div>
        {:else}
          <div class="panel-empty">{isEn() ? "No old open tasks to prune." : "Нет старых задач для прореживания."}</div>
        {/each}
      </div>
    </div>
  </div>
{/if}

<style>
  .jedi-stats-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px;
  }
  .jedi-mini-svg { width: 100%; height: 56px; display: block; }
  .jedi-td-row { font-size: 12px; color: var(--ink-secondary); margin-bottom: 6px; }
  .jedi-age-bars {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 2px;
  }
  .jedi-age-row {
    display: grid;
    grid-template-columns: 46px minmax(0, 1fr) auto;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
  }
  .jedi-age-row.wide-lbl {
    grid-template-columns: 56px minmax(0, 1fr) auto;
  }
  .jedi-age-lbl {
    color: var(--ink-secondary);
    white-space: nowrap;
  }
  .jedi-age-track {
    height: 8px;
    border-radius: 999px;
    background: var(--bg-void);
    overflow: hidden;
  }
  .jedi-age-fill {
    height: 100%;
    border-radius: 999px;
    min-width: 0;
  }
  .jedi-age-val {
    min-width: 28px;
    text-align: right;
    font-weight: 600;
    color: var(--ink-primary);
  }
  .jedi-kv-rows {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 2px;
  }
  .jedi-kv-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .jedi-kv-row strong {
    color: var(--ink-primary);
    font-weight: 600;
  }
  .jedi-noise-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 12px;
    border-radius: 9px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
  }
  .jedi-takeaway-box {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px 12px;
    padding: 9px 12px;
    margin-bottom: 8px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    font-size: 12.5px;
    color: var(--ink-primary);
  }
  .jedi-takeaway-txt {
    flex: 1;
    min-width: 220px;
    line-height: 1.4;
  }
  .jedi-fatigue-alert {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px 12px;
    padding: 9px 12px;
    margin-bottom: 8px;
    border-radius: 10px;
    background: color-mix(in srgb, var(--warn) 10%, var(--bg-elevated));
    border: 1px solid color-mix(in srgb, var(--warn) 38%, var(--border-subtle));
    font-size: 12.5px;
    color: var(--ink-primary);
    line-height: 1.4;
  }
  .jedi-noise-note { font-size: 11.5px; color: var(--ink-muted); }
  .jedi-modal-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(4, 4, 8, 0.72);
    display: grid;
    place-items: center;
    z-index: 240;
  }
  .jedi-modal {
    width: min(560px, 94vw);
    max-height: 82vh;
    overflow-y: auto;
    background: var(--bg-elevated);
    border-radius: 14px;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .jedi-guide-lines p { margin: 0 0 8px; font-size: 13px; line-height: 1.48; color: var(--ink-secondary); }
  .jedi-prune-list { display: flex; flex-direction: column; gap: 6px; }
  .jedi-prune-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
  }
  .jedi-prune-info { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .jedi-prune-acts { display: flex; gap: 6px; flex-shrink: 0; }
  @media (max-width: 900px) {
    .jedi-stats-grid { grid-template-columns: 1fr; }
  }
  .mobile-menu-btn,
  .mobile-back-btn {
    display: none;
  }
  :global(html.is-mobile-ui) .mobile-menu-btn,
  :global(html.is-mobile-ui) .mobile-back-btn {
    display: inline-flex;
    min-width: 38px;
    min-height: 38px;
    align-items: center;
    justify-content: center;
    border-radius: 8px;
    color: var(--ink-primary);
  }
  @media (max-width: 720px) {
    .mobile-back-btn {
      display: inline-flex;
      min-width: 36px;
      min-height: 36px;
      align-items: center;
      justify-content: center;
      border-radius: 8px;
      color: var(--ink-primary);
    }
  }
  :global(html.is-mobile-ui) .stats-top {
    padding: 8px 12px;
    gap: 8px;
  }
  :global(html.is-mobile-ui) .title-block {
    width: 100%;
  }
  :global(html.is-mobile-ui) .title-row {
    flex-wrap: wrap;
  }
  :global(html.is-mobile-ui) .title-row h1 {
    font-size: var(--fs-title-mobile);
  }
  :global(html.is-mobile-ui) .sub-tabs {
    width: 100%;
    overflow-x: auto;
    flex-wrap: nowrap;
    scrollbar-width: none;
    border-bottom: 1px solid rgba(255, 255, 255, 0.08);
    gap: 10px;
  }
  :global(html.is-mobile-ui) .sub-tabs button {
    border-radius: 0;
    border: none;
    border-bottom: 2px solid transparent;
    padding: 6px 4px 8px;
    background: transparent;
    white-space: nowrap;
    flex-shrink: 0;
  }
  :global(html.is-mobile-ui) .sub-tabs button.active {
    background: transparent;
    border: none;
    border-bottom: 2px solid var(--accent);
    color: var(--accent-text);
  }
  :global(html.is-mobile-ui) .period-seg button.active {
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
    box-shadow: none;
  }
  :global(html.is-mobile-ui) .axis-txt {
    font-size: 17px;
    fill: var(--ink-secondary);
  }
  :global(html.is-mobile-ui) .top-controls {
    width: 100%;
    flex-direction: column;
    align-items: stretch;
    gap: 6px;
  }
  :global(html.is-mobile-ui) .period-seg {
    width: 100%;
    overflow-x: auto;
    flex-wrap: nowrap;
    scrollbar-width: none;
  }
  :global(html.is-mobile-ui) .period-seg button {
    white-space: nowrap;
    flex-shrink: 0;
  }
  :global(html.is-mobile-ui) .export-btns {
    width: 100%;
    overflow-x: visible;
    flex-wrap: wrap;
    gap: 6px;
  }
  :global(html.is-mobile-ui) .act-btn {
    white-space: nowrap;
    flex-shrink: 0;
    padding: 5px 8px;
    font-size: 11.5px;
  }
  :global(html.is-mobile-ui) .kpi-grid.four,
  :global(html.is-mobile-ui) .kpi-grid.three {
    grid-template-columns: repeat(2, 1fr);
    gap: 8px;
  }
  :global(html.is-mobile-ui) .two-cols {
    grid-template-columns: 1fr;
  }
  :global(html.is-mobile-ui) .alltime-strip {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 8px;
  }
  :global(html.is-mobile-ui) .heatmap-scroll {
    overflow-x: auto;
    max-width: 100%;
  }
  .stats-shell {
    flex: 1;
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-canvas);
    overflow: hidden;
  }
  .stats-top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 20px 10px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .stats-top.pad-wc {
    padding-right: 128px;
  }
  .title-block {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .title-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .title-row h1 {
    margin: 0;
    font-size: var(--fs-title);
    font-weight: 700;
  }
  .range-chip {
    font-size: 11px;
    padding: 2px 8px;
    border-radius: 99px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--ink-muted);
  }
  .sub-tabs {
    display: flex;
    gap: 4px;
  }
  .sub-tabs button {
    padding: 5px 12px;
    border-radius: 8px;
    font-size: 12.5px;
    color: var(--ink-secondary);
    background: transparent;
  }
  .sub-tabs button:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .sub-tabs button.active {
    background: var(--accent-soft);
    color: var(--accent-text);
    border: 1px solid var(--accent-border);
    font-weight: 600;
  }
  .top-controls {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .period-seg {
    display: flex;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 99px;
    padding: 2px;
  }
  .period-seg button {
    padding: 4px 10px;
    border-radius: 99px;
    font-size: 11.5px;
    color: var(--ink-secondary);
  }
  .period-seg button.active {
    background: var(--accent-soft);
    color: var(--accent-text);
    border: 1px solid var(--accent-border);
    font-weight: 600;
  }
  .custom-dates {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
  }
  .custom-dates input {
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    border-radius: 6px;
    padding: 3px 6px;
    font-size: 11.5px;
  }
  .export-btns {
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .act-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 10px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .act-btn:hover,
  .act-btn.active {
    color: var(--ink-primary);
    border-color: var(--accent-border);
    background: var(--bg-interactive);
  }
  .act-btn.neon {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
    font-weight: 600;
  }
  .reports-drawer {
    margin: 10px 20px 0;
    padding: 12px 14px;
    border-radius: 12px;
    background: var(--bg-elevated);
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-height: 280px;
    overflow-y: auto;
  }
  .rd-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-size: 13px;
  }
  .rd-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .rd-item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border-radius: 7px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
  }
  .rd-item.selected {
    border-color: var(--accent);
  }
  .rd-main {
    flex: 1;
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    text-align: left;
    font-size: 12.5px;
  }
  .rd-meta {
    font-size: 11px;
    color: var(--ink-muted);
  }
  .rd-copy {
    color: var(--ink-muted);
    padding: 4px;
  }
  .rd-md-preview {
    margin: 0;
    padding: 10px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11.5px;
    max-height: 140px;
    overflow: auto;
    white-space: pre-wrap;
  }
  .stats-scroll {
    flex: 1;
    overflow-y: auto;
    padding: 16px 20px 28px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .kpi-grid {
    display: grid;
    gap: 10px;
  }
  .kpi-grid.four {
    grid-template-columns: repeat(auto-fit, minmax(190px, 1fr));
  }
  .kpi-grid.three {
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
  }
  .kpi-card {
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 12px;
    padding: 13px 15px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .kpi-card.accent-card {
    border-color: var(--accent-border);
    background: linear-gradient(135deg, var(--accent-soft), var(--bg-elevated));
  }
  .kpi-lbl {
    font-size: 11.5px;
    color: var(--ink-muted);
  }
  .kpi-val {
    font-size: 23px;
    font-weight: 700;
    color: var(--ink-primary);
  }
  .kpi-sub {
    font-size: 11.5px;
    color: var(--ink-secondary);
  }
  .delta.pos { color: var(--ok); }
  .delta.neg { color: var(--danger); }
  .alltime-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 12px;
    padding: 10px 16px;
  }
  .at-item {
    flex: 1 1 140px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .at-k {
    font-size: 11px;
    color: var(--ink-muted);
  }
  .panel-card {
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 12px;
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .panel-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .panel-head h3 {
    margin: 0;
    font-size: 14px;
    font-weight: 700;
  }
  .legend {
    display: flex;
    gap: 12px;
    font-size: 11.5px;
    color: var(--ink-secondary);
  }
  .leg-item {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .leg-item i {
    width: 10px;
    height: 3px;
    border-radius: 2px;
    display: inline-block;
  }
  .svg-wrap {
    width: 100%;
  }
  .trend-svg {
    width: 100%;
    height: 190px;
    display: block;
  }
  .grid-ln {
    stroke: var(--border-subtle);
    stroke-dasharray: 3 3;
  }
  .axis-txt {
    fill: var(--ink-muted);
    font-size: 10px;
    font-family: var(--font-mono);
  }
  .chart-tooltip {
    font-size: 12px;
    color: var(--ink-primary);
    background: var(--bg-void);
    border: 1px solid var(--accent-border);
    border-radius: 8px;
    padding: 6px 10px;
    margin-top: 4px;
  }
  .two-cols {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
    gap: 12px;
  }
  .donut-row {
    display: flex;
    align-items: center;
    gap: 16px;
  }
  .donut-svg {
    width: 120px;
    height: 120px;
    flex-shrink: 0;
  }
  .donut-center {
    fill: var(--ink-primary);
    font-size: 16px;
    font-weight: 700;
    font-family: var(--font-mono);
  }
  .bd-list {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .bd-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
  }
  .bd-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
  }
  .bd-lbl { flex: 1; min-width: 0; }
  .bd-val { font-size: 12px; color: var(--ink-secondary); }
  .bars-stack {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }
  .bar-item {
    display: grid;
    grid-template-columns: minmax(120px, 165px) 1fr auto;
    align-items: center;
    gap: 8px;
    font-size: 12px;
  }
  .bi-lbl { color: var(--ink-secondary); }
  .bi-track {
    height: 8px;
    background: var(--bg-void);
    border-radius: 99px;
    overflow: hidden;
  }
  .bi-fill {
    height: 100%;
    border-radius: 99px;
  }
  .bi-val { text-align: right; color: var(--ink-primary); white-space: nowrap; font-variant-numeric: tabular-nums; }
  .wd-bars {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 6px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }
  .wd-col {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
  }
  .wd-bar-wrap {
    height: 54px;
    width: 18px;
    display: flex;
    align-items: flex-end;
    background: var(--bg-void);
    border-radius: 4px;
    overflow: hidden;
  }
  .wd-bar {
    width: 100%;
    background: var(--chart-l3);
    border-radius: 4px 4px 0 0;
  }
  .wd-num { font-size: 10.5px; color: var(--ink-secondary); }
  .wd-lbl { font-size: 10.5px; color: var(--ink-muted); }
  .od-list {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .od-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    padding: 6px 9px;
    border-radius: 7px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    text-align: left;
    font-size: 12.5px;
  }
  .od-row:hover {
    border-color: var(--accent-border);
  }
  .od-days {
    color: var(--danger);
    font-weight: 700;
    font-size: 11.5px;
    flex-shrink: 0;
  }
  .anomaly-toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    color: var(--ink-secondary);
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 7px;
    padding: 3px 8px;
    cursor: pointer;
    user-select: none;
  }
  .anomaly-toggle input {
    accent-color: var(--accent-solid);
    cursor: pointer;
  }
  .anomaly-badge {
    font-size: 10.5px;
    padding: 0 5px;
    border-radius: 99px;
    background: var(--accent-soft);
    color: var(--accent-text);
    border: 1px solid var(--accent-border);
  }
  .hdr-controls {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .seg-mini {
    display: flex;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 7px;
    padding: 2px;
  }
  .seg-mini button {
    padding: 3px 9px;
    border-radius: 5px;
    font-size: 11.5px;
    color: var(--ink-muted);
  }
  .seg-mini button.active {
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
    font-weight: 600;
  }
  .hourly-chart {
    display: grid;
    grid-template-columns: repeat(24, 1fr);
    gap: 4px;
    height: 124px;
    align-items: end;
  }
  .hr-col {
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
  }
  .hr-bar-wrap {
    flex: 1;
    width: 100%;
    background: var(--bg-void);
    border-radius: 3px;
    display: flex;
    align-items: flex-end;
    overflow: hidden;
  }
  .hr-bar {
    width: 100%;
    background: var(--chart-l3);
    border-radius: 3px 3px 0 0;
    min-height: 2px;
  }
  .hr-bar.tasks-bar {
    background: var(--chart-cyan);
  }
  .hr-lbl {
    font-size: 10px;
    color: var(--ink-muted);
    height: 13px;
  }
  .heatmap-scroll {
    overflow-x: auto;
    padding-bottom: 4px;
  }
  .heatmap-grid {
    display: flex;
    gap: 3px;
  }
  .hm-col {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .hm-cell {
    width: 11px;
    height: 11px;
    border-radius: 2px;
    background: var(--bg-void);
    border: 1px solid rgba(255, 255, 255, 0.04);
  }
  .hm-cell.lvl-1 { background: var(--chart-l1); }
  .hm-cell.lvl-2 { background: var(--chart-l2); }
  .hm-cell.lvl-3 { background: var(--chart-l3); }
  .hm-cell.lvl-4 { background: var(--chart-l4); }
  .heat-hover {
    font-size: 11.5px;
    color: var(--accent-text);
  }
  .habit-table {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .ht-row {
    display: grid;
    grid-template-columns: 24px 1.4fr auto auto 100px 44px;
    align-items: center;
    gap: 10px;
    padding: 7px 10px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    font-size: 12.5px;
  }
  .ht-badge, .ht-streak {
    font-size: 11.5px;
    color: var(--ink-secondary);
  }
  .ht-bar {
    height: 7px;
    border-radius: 99px;
    background: var(--bg-interactive);
    overflow: hidden;
  }
  .ht-fill { height: 100%; border-radius: 99px; }
  .ht-pct { text-align: right; font-weight: 700; }
  :global(html.is-mobile-ui) .ht-row {
    grid-template-columns: 24px minmax(0, 1fr) auto;
    gap: 6px 8px;
  }
  :global(html.is-mobile-ui) .ht-badge,
  :global(html.is-mobile-ui) .ht-streak {
    grid-column: 1 / -1;
    font-size: 11px;
  }
  :global(html.is-mobile-ui) .ht-bar {
    grid-column: 1 / 3;
  }
  @media (max-width: 520px) {
    .ht-row {
      grid-template-columns: 24px minmax(0, 1fr) auto;
      gap: 6px 8px;
    }
    .ht-badge,
    .ht-streak {
      grid-column: 1 / -1;
      font-size: 11px;
    }
    .ht-bar {
      grid-column: 1 / 3;
    }
  }
  .panel-empty, .empty-msg, .rd-empty {
    color: var(--ink-muted);
    font-size: 12.5px;
    padding: 14px 0;
    text-align: center;
  }
  .panel-empty.compact {
    padding: 8px 0;
    font-size: 12px;
  }
  .day-nav-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 12px;
    padding: 9px 12px;
  }
  .day-nav-left {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 7px;
  }
  .dn-btn {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
    display: grid;
    place-items: center;
  }
  .dn-btn:hover {
    color: var(--ink-primary);
    border-color: var(--accent-border);
  }
  .dn-date-input {
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 8px;
    padding: 4px 8px;
    font-size: 12px;
    color: var(--ink-primary);
  }
  .dn-today-btn {
    padding: 4px 10px;
    border-radius: 8px;
    font-size: 12px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
    font-weight: 600;
  }
  .dn-readable {
    font-size: 12.5px;
    color: var(--ink-secondary);
    margin-left: 4px;
  }
  .kpi-den {
    font-size: 15px;
    font-weight: 500;
    color: var(--ink-muted);
  }
  .kpi-prog {
    height: 6px;
    border-radius: 99px;
    background: var(--bg-void);
    overflow: hidden;
    margin: 2px 0;
  }
  .kpi-prog-fill {
    height: 100%;
    border-radius: 99px;
    background: var(--accent-solid);
    transition: width 0.25s ease;
  }
  .kpi-prog-fill.cyan { background: var(--chart-cyan, #00d2ff); }
  .kpi-prog-fill.ok { background: var(--ok); }
  .kpi-hint {
    font-size: 11px;
    color: var(--ink-muted);
  }
  .day-empty-banner {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 12px 15px;
    border-radius: 12px;
    background: var(--bg-elevated);
    border: 1px dashed var(--accent-border);
  }
  .deb-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 12.5px;
    color: var(--ink-secondary);
  }
  .deb-text strong { color: var(--ink-primary); font-size: 13.5px; }
  .deb-actions { display: flex; gap: 8px; }
  .day-hourly-svg {
    width: 100%;
    height: 176px;
    display: block;
  }
  .peak-tag {
    color: var(--accent-text);
    font-weight: 600;
  }
  .day-grid-main {
    align-items: start;
  }
  .day-side-stack {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .day-tl-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 460px;
    overflow-y: auto;
  }
  .dtl-row {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 8px 10px;
    border-radius: 9px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-left: 3px solid var(--border-default);
    text-align: left;
    width: 100%;
    color: var(--ink-primary);
  }
  .dtl-row.clickable:hover {
    border-color: var(--accent-border);
    background: var(--bg-interactive);
  }
  .dtl-row.done .dtl-title {
    opacity: 0.72;
    text-decoration: line-through;
  }
  .dtl-time {
    font-size: 11px;
    color: var(--accent-text);
    white-space: nowrap;
    flex-shrink: 0;
  }
  .dtl-dot {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    border: 1.5px solid var(--ink-muted);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }
  .dtl-dot.done {
    background: var(--ok);
    border-color: var(--ok);
    color: #09120b;
  }
  .dtl-dot.prio-high { border-color: var(--danger); }
  .dtl-dot.prio-medium { border-color: var(--warn); }
  .dtl-dot.prio-low { border-color: var(--chart-cyan, #00d2ff); }
  .dtl-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .dtl-title { font-size: 12.5px; }
  .dtl-sub { font-size: 11px; color: var(--ink-muted); }
  .dtl-badge {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--accent-text);
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    padding: 2px 7px;
    border-radius: 99px;
    flex-shrink: 0;
  }
  .dtl-tag {
    font-size: 10.5px;
    padding: 2px 7px;
    border-radius: 99px;
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
    flex-shrink: 0;
  }
  .dtl-tag.ok {
    color: var(--ok);
    border-color: rgba(34, 197, 94, 0.35);
    background: rgba(34, 197, 94, 0.12);
  }
  .day-donut {
    width: 96px;
    height: 96px;
  }
  .day-sub-lbl {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--ink-muted);
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
  }
  .day-habits-list {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .dh-row {
    display: grid;
    grid-template-columns: 22px 1fr auto auto 18px;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    font-size: 12px;
  }
  .dh-row.done {
    border-color: rgba(34, 197, 94, 0.35);
  }
  .dh-val, .dh-streak { font-size: 11px; color: var(--ink-secondary); }
  .dh-check { font-weight: 700; color: var(--ink-muted); text-align: center; }
  .dh-row.done .dh-check { color: var(--ok); }
  .spark7-grid {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 6px;
  }
  .spark7-col {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    padding: 6px 3px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
  }
  .spark7-col:hover { border-color: var(--accent-border); }
  .spark7-col.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
  }
  .sp-bar-wrap {
    width: 16px;
    height: 46px;
    display: flex;
    align-items: flex-end;
    background: rgba(255, 255, 255, 0.03);
    border-radius: 4px;
    overflow: hidden;
  }
  .sp-bar {
    width: 100%;
    background: var(--chart-l3);
    border-radius: 4px 4px 0 0;
  }
  .spark7-col.active .sp-bar {
    background: var(--accent-solid);
  }
  .sp-num { font-size: 11px; color: var(--ink-primary); font-weight: 600; }
  .sp-lbl { font-size: 10px; color: var(--ink-muted); }
  :global(html.is-mobile-ui) .dn-readable {
    width: 100%;
    margin-left: 0;
    font-size: 12px;
  }
  :global(html.is-mobile-ui) .day-tl-list {
    max-height: 360px;
  }
  .allday-strip {
    margin-bottom: 8px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    padding: 4px 8px;
  }
  .allday-toggle-btn {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--ink-secondary);
    padding: 4px 0;
  }
  .allday-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-top: 6px;
    max-height: 220px;
    overflow-y: auto;
  }
  .bar-val-txt {
    font-size: 9.5px;
    fill: var(--ink-secondary);
    font-weight: 600;
  }
  .period-bars-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(56px, 1fr));
    gap: 8px;
    margin-top: 8px;
  }
  .period-bars-grid.twelve {
    grid-template-columns: repeat(12, minmax(0, 1fr));
    gap: 4px;
  }
  .pbar-col {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    background: transparent;
    border: none;
    color: inherit;
    cursor: pointer;
    padding: 4px 2px;
    border-radius: 6px;
  }
  .pbar-col.static { cursor: default; }
  .pbar-col:not(.static):hover { background: var(--bg-interactive); }
  .pbar-track {
    width: 100%;
    max-width: 34px;
    height: 76px;
    display: flex;
    align-items: flex-end;
    justify-content: center;
    background: rgba(255, 255, 255, 0.04);
    border-radius: 5px;
    overflow: hidden;
  }
  .pbar-fill {
    width: 100%;
    background: var(--accent-solid, var(--accent));
    border-radius: 5px 5px 0 0;
  }
  .pbar-fill.cyan {
    background: var(--chart-cyan, #00d2ff);
  }
  .pbar-val { font-size: 11px; font-weight: 600; }
  .pbar-sub { font-size: 10px; color: var(--ink-muted); }
  .pbar-lbl { font-size: 10.5px; color: var(--ink-secondary); }
  .wk-habit-grid {
    margin-top: 10px;
    display: flex;
    flex-direction: column;
    gap: 5px;
    border-top: 1px solid var(--border-subtle);
    padding-top: 8px;
  }
  .wh-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
  }
  .wh-name { flex: 1; min-width: 0; }
  .wh-dots { display: inline-flex; gap: 4px; }
  .wh-dot {
    width: 10px;
    height: 10px;
    border-radius: 3px;
    background: rgba(255, 255, 255, 0.08);
  }
  .wh-dot.done {
    background: var(--ok, #22c55e);
  }
  .wh-cnt { min-width: 28px; text-align: right; color: var(--ink-muted); font-size: 11px; }
</style>
