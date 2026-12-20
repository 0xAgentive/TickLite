<script lang="ts">
  import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
  import {
    api,
    isTauriRuntime,
    type StatisticsBundleDto,
    type StatsBreakdownRow,
    type StatsHeatmapCell,
    type StatsReportDto,
  } from "../api";
  import { localIsoDate } from "../dateFormat";
  import { isEn, localeCode, t } from "../i18n.svelte";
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
  let period = $state<PeriodKey>("month");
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
      const [b, reps] = await Promise.all([
        api.getStatisticsBundle(
          period,
          period === "custom" ? customFrom : null,
          period === "custom" ? customTo : null,
          excludeAnomalies,
        ),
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
    const _cf = period === "custom" ? customFrom : "";
    const _ct = period === "custom" ? customTo : "";
    const _ex = excludeAnomalies;
    void _v;
    void _p;
    void _cf;
    void _ct;
    void _ex;
    void loadStats();
  });

  function fmtHm(mins: number): string {
    const h = Math.floor(mins / 60);
    const m = mins % 60;
    const hs = isEn() ? "h" : "ч";
    const ms = isEn() ? "m" : "м";
    return h > 0 ? `${h}${hs} ${m}${ms}` : `${m}${ms}`;
  }

  function deltaBadge(cur: number, prev: number, suffix = ""): { text: string; positive: boolean; neutral: boolean } {
    const diff = cur - prev;
    if (diff === 0) return { text: `0${suffix}`, positive: false, neutral: true };
    const sign = diff > 0 ? "+" : "";
    return { text: `${sign}${diff}${suffix}`, positive: diff > 0, neutral: false };
  }

  async function copyMarkdown() {
    try {
      const md = await api.exportStatisticsMarkdown(
        period,
        period === "custom" ? customFrom : null,
        period === "custom" ? customTo : null,
        null,
        excludeAnomalies,
      );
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
      const p = await saveDialog({
        defaultPath: `ticklite-stats-${period}-${localIsoDate()}.md`,
        filters: [{ name: "Markdown", extensions: ["md"] }],
      });
      if (!p) return;
      await api.exportStatisticsMarkdown(
        period,
        period === "custom" ? customFrom : null,
        period === "custom" ? customTo : null,
        p,
        excludeAnomalies,
      );
      store.showToast(isEn() ? `Report saved: ${p}` : `Отчёт сохранён: ${p}`);
    } catch (e) {
      store.showToast(isEn() ? `MD export error: ${e}` : `Ошибка экспорта MD: ${e}`);
    }
  }

  async function saveAndSyncReport() {
    savingReport = true;
    try {
      const saved = await api.saveAndSyncStatisticsReport(
        period,
        period === "custom" ? customFrom : null,
        period === "custom" ? customTo : null,
        subTab,
        null,
        excludeAnomalies,
      );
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
    const palette = ["#9A7CE0", "#38BDF8", "#22C55E", "#F59E0B", "#FF4D6D", "#A855F7", "#14B8A6", "#64748B"];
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
          class="mobile-menu-btn"
          onclick={() => (store.mobileDrawerOpen = !store.mobileDrawerOpen)}
          aria-label={t("openMenu")}
        >
          <Icon name="menu" size={20} />
        </button>
        <Icon name="bar-chart" size={18} color="var(--accent)" />
        <h1>{t("statsTitle")}</h1>
        {#if bundle}
          <span class="range-chip tabular">{bundle.from_date} — {bundle.to_date}</span>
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
          <button class:active={period === opt.key} onclick={() => (period = opt.key)}>{opt.label}</button>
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
            onclick={() => store.openAiPanel("statistics", null, isEn() ? "Productivity analytics" : "Аналитика продуктивности")}
            title={isEn() ? "AI productivity analysis" : "AI-анализ продуктивности"}
          >
            <Icon name="sparkles" size={13} color="var(--accent)" /> <span>AI</span>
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

      {#if subTab === "overview"}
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
          <div class="kpi-card">
            <div class="kpi-lbl">{t("completionRate")}</div>
            <div class="kpi-val tabular">{b.overview.period_completion_rate_pct.toFixed(1)}%</div>
            <div class="kpi-sub tabular">
              {t("today")}: {b.overview.today_completed}
            </div>
          </div>
          <div class="kpi-card">
            <div class="kpi-lbl">{t("focusTimePomo")}</div>
            <div class="kpi-val tabular">{fmtHm(b.overview.period_focus_minutes)}</div>
            <div class="kpi-sub tabular">
              {b.overview.period_pomo_count} {t("pomoCountSuffix")} · <span class="delta" class:pos={focusD.positive}>{focusD.text}</span>
            </div>
          </div>
          <div class="kpi-card accent-card">
            <div class="kpi-lbl">{t("achievementScore")}</div>
            <div class="kpi-val tabular">{b.overview.achievement_score.toLocaleString(localeCode())}</div>
            <div class="kpi-sub tabular">
              {b.overview.total_completed_all_time.toLocaleString(localeCode())} · {b.overview.days_active}{isEn() ? "d" : " дн"}
            </div>
          </div>
        </div>

        <div class="alltime-strip">
          <div class="at-item"><span class="at-k">{t("totalTasksDb")}</span><strong class="tabular">{b.overview.total_items_all_time.toLocaleString(localeCode())}</strong></div>
          <div class="at-item"><span class="at-k">{t("listsCount")}</span><strong class="tabular">{b.overview.lists_count}</strong></div>
          <div class="at-item"><span class="at-k">{t("totalPomoAll")}</span><strong class="tabular">{b.overview.total_pomo_all_time.toLocaleString(localeCode())}</strong></div>
          <div class="at-item"><span class="at-k">{t("allTimeFocus")}</span><strong class="tabular">{fmtHm(b.overview.total_focus_minutes_all_time)}</strong></div>
          <div class="at-item"><span class="at-k">{t("activeHabitsStat")}</span><strong class="tabular">{b.habits.active_count} ({b.habits.overall_rate_pct.toFixed(1)}%)</strong></div>
        </div>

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
          <div class="kpi-card">
            <div class="kpi-lbl">{isEn() ? "Overall completion" : "Общее выполнение"}</div>
            <div class="kpi-val tabular">{b.habits.overall_rate_pct.toFixed(1)}%</div>
          </div>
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
                  <span class="ht-pct tabular">{h.completion_rate_pct.toFixed(0)}%</span>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
    {/if}
  </div>
</section>

<style>
  .mobile-menu-btn {
    display: none;
  }
  :global(html.is-mobile-ui) .mobile-menu-btn {
    display: inline-flex;
    min-width: 40px;
    min-height: 40px;
    align-items: center;
    justify-content: center;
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
</style>
