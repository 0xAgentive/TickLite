<script lang="ts">
  import { tick, untrack } from "svelte";
  import { api, type ItemSummaryDto, type SearchHistoryEntryDto, type SearchResultItem, type SmartView } from "../api";
  import { formatDateByPrefs, formatDueBadgeText } from "../dateFormat";
  import { isEn, localeCode, t } from "../i18n.svelte";
  import { platform } from "../platform.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  function readShowDetailsPref(): boolean {
    try {
      const v = typeof localStorage !== "undefined" ? localStorage.getItem("ticklite.search.showDetails") : null;
      if (v === "0") return false;
      if (v === "1") return true;
    } catch {
      // ignore storage errors
    }
    return true;
  }

  let query = $state("");
  let includeCompleted = $state(true);
  let filterPrio = $state("");
  let filterList = $state("");
  let filterDate = $state("");
  let filterHasAtt = $state(false);
  let showDetails = $state(readShowDetailsPref());
  let results = $state.raw<SearchResultItem[]>([]);
  let history = $state.raw<SearchHistoryEntryDto[]>([]);
  let elapsedMs = $state(0);
  let searchLoading = $state(false);
  let searchError = $state<string | null>(null);
  let searchSeq = 0;
  let wasOpen = false;
  let resultsEl: HTMLDivElement | undefined = $state();
  let timer: ReturnType<typeof setTimeout> | undefined;

  let hasAdvFilter = $derived(
    Boolean(filterPrio || filterList || filterDate || filterHasAtt),
  );

  let smartFilters = $derived<{ label: string; view: SmartView; keywords: string }[]>([
    { label: t("today"), view: { kind: "today" }, keywords: "today сегодня" },
    { label: t("tomorrow"), view: { kind: "tomorrow" }, keywords: "tomorrow завтра" },
    { label: t("next7Short"), view: { kind: "next7_days" }, keywords: "неделя 7 дней week" },
    { label: t("inbox"), view: { kind: "inbox" }, keywords: "inbox входящие" },
    { label: t("notes"), view: { kind: "notes" }, keywords: "notes заметки" },
    { label: t("completed"), view: { kind: "completed" }, keywords: "completed выполнено" },
    { label: t("cancelled"), view: { kind: "cancelled" }, keywords: "cancelled отмена не буду" },
    { label: t("trash"), view: { kind: "trash" }, keywords: "trash корзина" },
  ]);

  function toggleShowDetails() {
    showDetails = !showDetails;
    try {
      localStorage.setItem("ticklite.search.showDetails", showDetails ? "1" : "0");
    } catch {
      // ignore storage errors
    }
  }

  function closePalette() {
    clearTimeout(timer);
    searchSeq += 1;
    searchLoading = false;
    store.commandPaletteOpen = false;
  }

  $effect(() => {
    const open = store.commandPaletteOpen;
    if (open && !wasOpen) {
      wasOpen = true;
      api.getSearchHistory(15).then((h) => (history = h)).catch((err) => {
        console.warn("[CommandPalette] getSearchHistory failed:", err);
      });
      if (store.searchSession.active) {
        query = store.searchSession.query;
        includeCompleted = store.searchSession.includeCompleted;
        filterPrio = store.searchSession.filterPrio;
        filterList = store.searchSession.filterList;
        filterDate = store.searchSession.filterDate;
        filterHasAtt = store.searchSession.filterHasAtt;
        results = store.searchSession.results;
        elapsedMs = store.searchSession.elapsedMs;
        searchError = null;
        searchLoading = false;
        const targetScroll = store.searchSession.scrollTop;
        void tick().then(() => {
          if (resultsEl) resultsEl.scrollTop = targetScroll;
        });
      }
    } else if (!open && wasOpen) {
      wasOpen = false;
      clearTimeout(timer);
      searchSeq += 1;
      searchLoading = false;
    }
  });

  let matchedLists = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return [];
    return (store.sidebar?.lists ?? []).filter((l) => l.name.toLowerCase().includes(q)).slice(0, 6);
  });

  let matchedTags = $derived.by(() => {
    const q = query.trim().toLowerCase().replace(/^#/, "");
    if (!q) return [];
    return (store.sidebar?.tags ?? []).filter((t) => t.label.toLowerCase().includes(q)).slice(0, 8);
  });

  let matchedFilters = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return [];
    return smartFilters.filter((f) => f.keywords.includes(q) || f.label.toLowerCase().includes(q));
  });

  async function executeSearch() {
    const seq = ++searchSeq;
    const qSnapshot = query;
    if (!qSnapshot.trim() && !hasAdvFilter) {
      results = [];
      searchLoading = false;
      searchError = null;
      return;
    }
    searchLoading = true;
    searchError = null;
    try {
      const res = hasAdvFilter
        ? await api.searchAdvanced({
            query: qSnapshot,
            include_completed: includeCompleted,
            list_uid: filterList || null,
            tag: null,
            priority: filterPrio || null,
            has_attachments: filterHasAtt,
            date_scope: filterDate || null,
            limit: 50,
          })
        : await api.searchFts(qSnapshot, includeCompleted, 45);
      // BL-155: Ignore stale out-of-order responses
      if (seq !== searchSeq || !store.commandPaletteOpen) return;
      results = res.items;
      elapsedMs = res.elapsed_ms;
      searchError = null;
    } catch (err) {
      if (seq !== searchSeq || !store.commandPaletteOpen) return;
      searchError = err instanceof Error ? err.message : String(err);
      results = [];
    } finally {
      if (seq === searchSeq) {
        searchLoading = false;
      }
    }
  }

  function onInput() {
    clearTimeout(timer);
    searchSeq += 1;
    searchError = null;
    if (!query.trim() && !hasAdvFilter) {
      results = [];
      searchLoading = false;
      return;
    }
    searchLoading = true;
    timer = setTimeout(() => {
      void executeSearch();
    }, 80);
  }

  function resetFilters() {
    filterPrio = "";
    filterList = "";
    filterDate = "";
    filterHasAtt = false;
    includeCompleted = true;
    onInput();
  }

  function statusLabel(st: string): string {
    if (st === "completed") return isEn() ? "Completed" : "Выполнена";
    if (st === "cancelled") return isEn() ? "Cancelled" : "Отменена";
    if (st === "trashed") return isEn() ? "Trash" : "Корзина";
    return isEn() ? "Open" : "Открыта";
  }

  function formatHitDate(r: SearchResultItem): { text: string; overdue: boolean; label: string } | null {
    if (r.status === "completed" && r.completed_at) {
      const d = new Date(r.completed_at);
      if (!Number.isNaN(d.getTime())) {
        return {
          text: formatDateByPrefs(d, store.appPrefs.date_time, true),
          overdue: false,
          label: isEn() ? "Done" : "Вып.",
        };
      }
    }
    if (r.due_at) {
      const b = formatDueBadgeText(r.due_at, Boolean(r.all_day), store.appPrefs.date_time, r.status);
      if (b.text) return { ...b, label: "" };
    }
    if (r.created_at) {
      const d = new Date(r.created_at);
      if (!Number.isNaN(d.getTime())) {
        return {
          text: formatDateByPrefs(d, store.appPrefs.date_time, true),
          overdue: false,
          label: isEn() ? "Created" : "Созд.",
        };
      }
    }
    return null;
  }

  function splitSnippet(raw: string): Array<{ text: string; mark: boolean }> {
    if (!raw) return [];
    const out: Array<{ text: string; mark: boolean }> = [];
    const re = /\[([^\]]+)\]/g;
    let last = 0;
    let m: RegExpExecArray | null;
    while ((m = re.exec(raw)) !== null) {
      if (m.index > last) out.push({ text: raw.slice(last, m.index), mark: false });
      out.push({ text: m[1], mark: true });
      last = m.index + m[0].length;
    }
    if (last < raw.length) out.push({ text: raw.slice(last), mark: false });
    return out;
  }

  function prioDotColor(p: string): string {
    if (p === "high") return "var(--danger)";
    if (p === "medium") return "var(--warn)";
    if (p === "low") return "var(--info)";
    return "transparent";
  }

  let lastObservedDataVer = $state(store.dataVersion);
  $effect(() => {
    const ver = store.dataVersion;
    if (ver === lastObservedDataVer) return;
    lastObservedDataVer = ver;
    untrack(() => {
      if (store.commandPaletteOpen && (query.trim() || hasAdvFilter)) {
        void executeSearch();
      }
    });
  });

  function toSummaryItem(r: SearchResultItem): ItemSummaryDto {
    return {
      uid: r.uid,
      kind: r.kind,
      status: r.status,
      title: r.title,
      list_uid: r.list_uid,
      list_name: r.list_name,
      section_uid: null,
      section_name: null,
      parent_uid: r.parent_uid ?? null,
      priority: r.priority || "none",
      pinned: Boolean(r.pinned),
      tags: r.tags ?? [],
      start_at: null,
      due_at: r.due_at,
      all_day: Boolean(r.all_day),
      timezone: null,
      repeat_rrule: null,
      checklist_total: r.checklist_total ?? 0,
      checklist_done: r.checklist_done ?? 0,
      subtask_total: r.subtask_total ?? 0,
      subtask_done: r.subtask_done ?? 0,
      attachment_count: r.attachment_count ?? 0,
      focus_sessions: 0,
      sort_order: null,
      created_at: r.created_at ?? null,
      completed_at: r.completed_at ?? null,
    };
  }

  async function saveHistoryNow() {
    if (query.trim().length >= 2) {
      await api.addSearchHistory(query.trim());
    }
  }

  async function pickItem(uid: string) {
    await saveHistoryNow();
    const prevVisited = store.searchSession.active && store.searchSession.query === query
      ? store.searchSession.visitedUids
      : [];
    const nextVisited = prevVisited.includes(uid) ? prevVisited : [...prevVisited, uid];
    store.saveSearchSession({
      active: Boolean(query.trim() || hasAdvFilter),
      query,
      includeCompleted,
      filterPrio,
      filterList,
      filterDate,
      filterHasAtt,
      results,
      elapsedMs,
      scrollTop: resultsEl?.scrollTop ?? 0,
      visitedUids: nextVisited,
      lastPickedUid: uid,
    });
    closePalette();
    store.activeTab = "tasks";
    if (document.documentElement.classList.contains("is-mobile-ui")) {
      await store.openDetailOverlay(uid);
    } else {
      await store.selectItem(uid);
    }
  }

  async function pickView(view: SmartView) {
    await saveHistoryNow();
    closePalette();
    store.activeTab = "tasks";
    await store.loadView(view);
  }

  function applyHistory(q: string) {
    query = q;
    onInput();
  }

  let jediCmdItems = $derived.by(() => {
    const enabled = (store.appPrefs.jedi_mode ?? "off") !== "off";
    if (!enabled) return [];
    const list: Array<{ id: string; label: string; icon: string; run: () => void | Promise<void> }> = [
      { id: "crowbar", label: `🔨 ${t("jediCrowbarBtn")}`, icon: "zap", run: () => { store.jediCrowbarOpen = true; } },
      { id: "digest", label: `🍽️ ${t("jediDigestBtn")}`, icon: "inbox", run: () => { store.jediInboxDigestOpen = true; } },
      { id: "subj_min", label: `⏱️ ${t("jediSubjMinTab")}`, icon: "clock", run: () => { store.activeTab = "pomodoro"; store.jediPomoTargetTab = "subj_min"; } },
      { id: "brake", label: `🛑 ${t("jediBrakeTab")}`, icon: "pause", run: () => { store.activeTab = "pomodoro"; store.jediPomoTargetTab = "brake"; } },
      {
        id: "no_list_day",
        label: t("jediNoListDay"),
        icon: "sparkles",
        run: async () => {
          const cur = await api.getJediReflection(store.todayKey);
          await api.saveJediReflection({ ...cur, day_key: store.todayKey, no_list_day: !cur.no_list_day });
          await store.refreshJediState();
        },
      },
      {
        id: "vacation",
        label: t("jediVacationMode"),
        icon: "sun",
        run: async () => {
          await store.saveAppPrefs({ jedi_vacation_mode: !store.appPrefs.jedi_vacation_mode });
          await store.refreshJediState();
          await store.refreshAfterMutation(store.selectedUid, false, true);
        },
      },
      { id: "prune10", label: `✂️ ${t("jediPrune10Btn")}`, icon: "bar-chart", run: () => { store.activeTab = "statistics"; store.jediStatsOpenPrune = true; } },
    ];
    if (platform.caps.is_desktop) {
      list.push(
        { id: "review2", label: `🧭 ${t("jediReview2Windows")}`, icon: "layers", run: async () => { await api.applyJediReview2Windows(); } },
        {
          id: "tunnel",
          label: `🍅 ${t("jediFocusTunnel")}`,
          icon: "pomodoro",
          run: async () => {
            const next = !store.jediFocusTunnelActive;
            store.jediFocusTunnelActive = await api.toggleJediFocusTunnel(next);
          },
        },
      );
    }
    return list;
  });

  async function clearHist() {
    await api.clearSearchHistory();
    history = [];
  }
</script>

{#if store.commandPaletteOpen}
  <div class="backdrop" role="presentation" onclick={closePalette}>
    <div
      class="palette hairline-panel"
      role="dialog"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.key === "Escape" && closePalette()}
    >
      <div class="search-head">
        <button class="mobile-back-btn" onclick={closePalette} aria-label={t("back")}><Icon name="chevron-left" size={20} /></button>
        <span class="s-icon"><Icon name="search" size={16} /></span>
        <input
          type="text"
          bind:value={query}
          oninput={onInput}
          placeholder={t("searchPlaceholder")}
          autofocus
        />
        {#if query}
          <button
            type="button"
            class="close-btn"
            onclick={() => {
              query = "";
              store.clearSearchSession();
              onInput();
            }}
            aria-label={isEn() ? "Clear query" : "Очистить запрос"}
          >
            <Icon name="x-circle" size={14} />
          </button>
        {/if}
        <label class="archive-chk">
          <input type="checkbox" bind:checked={includeCompleted} onchange={onInput} />
          {t("archived")}
        </label>
        {#if results.length > 0 && !searchLoading}
          <span class="lat tabular">{elapsedMs.toFixed(1)} ms</span>
        {/if}
        <button class="close-btn" onclick={closePalette} aria-label={t("close")}><Icon name="close" size={15} /></button>
      </div>

      <div class="adv-bar">
        <select bind:value={filterPrio} onchange={onInput}>
          <option value="">{isEn() ? "Priority: Any" : "Приоритет: Любой"}</option>
          <option value="high">{t("priorityHigh")}</option>
          <option value="medium">{t("priorityMedium")}</option>
          <option value="low">{t("priorityLow")}</option>
        </select>
        <select bind:value={filterList} onchange={onInput}>
          <option value="">{isEn() ? "List: All" : "Список: Все"}</option>
          {#each store.sidebar?.lists ?? [] as lst (lst.uid)}
            <option value={lst.uid}>{lst.name}</option>
          {/each}
        </select>
        <select bind:value={filterDate} onchange={onInput}>
          <option value="">{isEn() ? "Date: Any" : "Дата: Любая"}</option>
          <option value="today">{t("today")}</option>
          <option value="next7">{t("next7Short")}</option>
          <option value="nodate">{t("noDate")}</option>
        </select>
        <label class="adv-chk">
          <input type="checkbox" bind:checked={filterHasAtt} onchange={onInput} />
          {isEn() ? "Has files" : "С влож."}
        </label>
        <button
          type="button"
          class="details-toggle-btn"
          class:active={showDetails}
          aria-pressed={showDetails}
          onclick={toggleShowDetails}
          title={isEn() ? "Toggle result details" : "Показать или скрыть детали результатов"}
        >
          <Icon name="list" size={12} />
          <span>{isEn() ? "Details" : "Детали"}</span>
        </button>
      </div>

      <div class="results" bind:this={resultsEl}>
        {#if !query.trim() && !hasAdvFilter}
          <div class="grp-title">{isEn() ? "Quick commands" : "Быстрые команды"}</div>
          <div style="display:flex;flex-wrap:wrap;gap:6px;padding:4px 10px 10px;">
            <button
              type="button"
              class="row"
              style="width:auto;padding:5px 10px;border-radius:8px;border:1px solid var(--accent-border);background:var(--accent-soft);font-size:12px;gap:6px;"
              onclick={() => {
                store.commandPaletteOpen = false;
                store.openAiPanel("all", null, t("allOpen"));
              }}
            >
              <Icon name="sparkles" size={13} />
              <span>{t("aiAgent")}</span>
            </button>
            {#if store.selectedDetail}
              <button
                type="button"
                class="row"
                style="width:auto;padding:5px 10px;border-radius:8px;border:1px solid rgba(255,255,255,0.12);background:rgba(255,255,255,0.04);font-size:12px;gap:6px;"
                onclick={() => {
                  const d = store.selectedDetail;
                  if (!d) return;
                  store.commandPaletteOpen = false;
                  store.openAiPanel("task", d.uid, d.title, isEn() ? "Break down this task into a checklist." : "Разбей задачу на пошаговый чек-лист.");
                }}
              >
                <Icon name="sparkles" size={13} />
                <span>{isEn() ? "AI: Break down task" : "AI: Разбить текущую задачу"}</span>
              </button>
            {/if}
            <button
              type="button"
              class="row"
              style="width:auto;padding:5px 10px;border-radius:8px;border:1px solid rgba(255,255,255,0.12);background:rgba(255,255,255,0.04);font-size:12px;gap:6px;"
              onclick={() => {
                store.commandPaletteOpen = false;
                store.openAiPanel("inbox", null, t("inbox"), isEn() ? "Triage Inbox without deleting tasks." : "Разбери Входящие без удаления задач.");
              }}
            >
              <Icon name="sparkles" size={13} />
              <span>{isEn() ? "AI: Triage Inbox" : "AI: Триаж Входящих"}</span>
            </button>
            {#if store.hasAppLockPin}
              <button
                type="button"
                class="row"
                style="width:auto;padding:5px 10px;border-radius:8px;border:1px solid rgba(255,255,255,0.12);background:rgba(255,255,255,0.04);font-size:12px;gap:6px;"
                onclick={() => {
                  store.commandPaletteOpen = false;
                  store.appLocked = true;
                }}
              >
                <Icon name="lock" size={13} />
                <span>{isEn() ? "Lock (Ctrl+Alt+L)" : "Заблокировать (Ctrl+Alt+L)"}</span>
              </button>
            {/if}
            {#each jediCmdItems as jc (jc.id)}
              <button
                type="button"
                class="row"
                style="width:auto;padding:5px 10px;border-radius:8px;border:1px solid rgba(255,255,255,0.12);background:rgba(255,255,255,0.04);font-size:12px;gap:6px;"
                onclick={() => {
                  store.commandPaletteOpen = false;
                  void jc.run();
                }}
              >
                <span>{jc.label}</span>
              </button>
            {/each}
          </div>
          {#if history.length > 0}
            {#each history as h (h.id)}
              <button class="res-row" onclick={() => applyHistory(h.query)}>
                <span class="hist-left">
                  <span class="s-mini"><Icon name="search" size={13} /></span>
                  <span>{h.query}</span>
                </span>
                <span class="res-meta tabular">{new Date(h.used_at).toLocaleDateString(localeCode())}</span>
              </button>
            {/each}
            <button class="clear-hist" onclick={clearHist}>{isEn() ? "Clear history" : "Очистить историю"}</button>
          {:else}
            <div class="empty-hint">{isEn() ? "Type to search across all tasks & notes" : "Введите запрос для мгновенного поиска по всем задачам и заметкам"}</div>
          {/if}
        {:else}
          {#if matchedFilters.length > 0}
            <div class="grp-title">{t("filters")}</div>
            {#each matchedFilters as f}
              <button class="res-row" onclick={() => pickView(f.view)}>
                <span class="hist-left"><Icon name="layers" size={14} color="var(--accent-text)" /> {f.label}</span>
                <span class="res-meta">{isEn() ? "Filter" : "Фильтр"}</span>
              </button>
            {/each}
          {/if}

          {#if matchedLists.length > 0}
            <div class="grp-title">{t("lists")}</div>
            {#each matchedLists as l (l.uid)}
              <button class="res-row" onclick={() => pickView({ kind: "list", uid: l.uid })}>
                <span class="hist-left"><Icon name="folder" size={14} /> {l.name}</span>
                <span class="res-meta tabular">{l.open_count}</span>
              </button>
            {/each}
          {/if}

          {#if matchedTags.length > 0}
            <div class="grp-title">{t("tags")}</div>
            {#each matchedTags as t (t.uid)}
              <button class="res-row" onclick={() => pickView({ kind: "tag", uid: t.uid })}>
                <span style="color: {t.color || 'var(--accent)'}">#{t.label}</span>
                <span class="res-meta tabular">{t.open_count}</span>
              </button>
            {/each}
          {/if}

          {#if searchLoading}
            <div class="search-state" role="status" aria-live="polite">
              {isEn() ? "Searching…" : "Поиск…"}
            </div>
          {:else if searchError}
            <div class="search-state error" role="alert">
              <span>{isEn() ? `Search failed: ${searchError}` : `Ошибка поиска: ${searchError}`}</span>
              <button type="button" class="state-btn" onclick={() => void executeSearch()}>
                {isEn() ? "Retry" : "Повторить"}
              </button>
            </div>
          {:else if results.length > 0}
            <div class="grp-title">{t("tasksAndNotes")} ({results.length})</div>
            {#each results as r (r.uid)}
              {@const hitDate = formatHitDate(r)}
              {@const isVisited = store.searchSession.visitedUids.includes(r.uid)}
              {@const isLastPicked = store.searchSession.lastPickedUid === r.uid}
              <button
                class="res-row"
                class:detailed={showDetails}
                class:visited={isVisited}
                class:last-picked={isLastPicked}
                onclick={() => pickItem(r.uid)}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  store.contextMenu = { x: e.clientX, y: e.clientY, item: toSummaryItem(r) };
                }}
              >
                <div class="res-main">
                  <div class="res-top-line">
                    {#if r.priority && r.priority !== "none"}
                      <span class="prio-dot" style="background: {prioDotColor(r.priority)}"></span>
                    {/if}
                    <span class="res-title" class:done={r.status === "completed"}>{r.title}</span>
                    {#if isVisited}
                      <span class="visited-pill" title={isEn() ? "Viewed" : "Просмотрено"}>
                        <Icon name="check" size={10} />
                      </span>
                    {/if}
                  </div>
                  {#if showDetails}
                    {#if r.snippet && r.snippet.trim()}
                      <div class="res-snippet">
                        {#each splitSnippet(r.snippet) as part}
                          {#if part.mark}
                            <mark>{part.text}</mark>
                          {:else}
                            {part.text}
                          {/if}
                        {/each}
                      </div>
                    {/if}
                    <div class="res-badges tabular">
                      <span class="r-status" class:completed={r.status === "completed"} class:cancelled={r.status === "cancelled"}>
                        {statusLabel(r.status)}
                      </span>
                      <span class="r-list">{r.list_name ?? r.list_uid}</span>
                      {#if hitDate}
                        <span class="r-date" class:overdue={hitDate.overdue}>
                          {hitDate.label ? `${hitDate.label} ` : ""}{hitDate.text}
                        </span>
                      {/if}
                      {#if (r.checklist_total ?? 0) > 0}
                        <span class="r-cnt"><Icon name="check-square" size={10} /> {r.checklist_done ?? 0}/{r.checklist_total}</span>
                      {/if}
                      {#if (r.subtask_total ?? 0) > 0}
                        <span class="r-cnt"><Icon name="subtask" size={10} /> {r.subtask_done ?? 0}/{r.subtask_total}</span>
                      {/if}
                      {#if (r.attachment_count ?? 0) > 0}
                        <span class="r-cnt"><Icon name="paperclip" size={10} /> {r.attachment_count}</span>
                      {/if}
                      {#each (r.tags ?? []).slice(0, 3) as tg}
                        <span class="r-tag">#{tg}</span>
                      {/each}
                    </div>
                  {/if}
                </div>
                {#if !showDetails}
                  <div class="res-meta tabular">
                    <span>{r.list_name ?? r.list_uid}</span>
                    <span>· {statusLabel(r.status)}</span>
                    {#if hitDate}
                      <span>· {hitDate.text}</span>
                    {/if}
                  </div>
                {/if}
              </button>
            {/each}
          {:else if matchedFilters.length === 0 && matchedLists.length === 0 && matchedTags.length === 0}
            <div class="search-state empty">
              <span>{isEn() ? "Nothing found" : "Ничего не найдено"}</span>
              {#if hasAdvFilter || !includeCompleted}
                <button type="button" class="state-btn" onclick={resetFilters}>
                  {isEn() ? "Reset filters" : "Сбросить фильтры"}
                </button>
              {/if}
            </div>
          {/if}
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(4, 4, 5, 0.78);
    display: flex;
    justify-content: center;
    padding-top: 72px;
    z-index: 65;
  }
  .palette {
    width: 640px;
    max-width: 92vw;
    max-height: 74vh;
    background: var(--bg-elevated);
    border-radius: 14px;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .search-head {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 16px;
    border-bottom: 1.5px solid var(--accent);
    background: var(--bg-void);
  }
  .s-icon {
    color: var(--ink-muted);
    font-size: 15px;
  }
  .search-head input[type="text"] {
    flex: 1;
    background: transparent;
    border: none;
    outline: none;
    font-size: 14px;
    color: var(--ink-primary);
  }
  .archive-chk {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .lat {
    font-size: 11px;
    color: var(--ok);
    font-family: var(--font-mono);
  }
  .close-btn {
    color: var(--ink-muted);
    padding: 2px 6px;
  }
  .adv-bar {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 7px 12px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    flex-wrap: wrap;
  }
  .adv-bar select {
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 6px;
    padding: 3px 7px;
    font-size: 11.5px;
    color: var(--ink-secondary);
    max-width: 190px;
  }
  :global(html.is-mobile-ui) .adv-bar {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
    padding: 8px 12px;
  }
  :global(html.is-mobile-ui) .adv-bar select {
    width: 100%;
    max-width: none;
    min-width: 0;
    padding: 6px 8px;
    font-size: 13px !important;
  }
  :global(html.is-mobile-ui) .adv-chk {
    margin-left: 0;
    font-size: 12.5px;
  }
  .adv-chk {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    color: var(--ink-secondary);
    margin-left: auto;
  }
  .results {
    overflow-y: auto;
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .grp-title {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.45px;
    color: var(--ink-muted);
    padding: 6px 10px 2px;
  }
  .res-row {
    width: 100%;
    text-align: left;
    padding: 8px 10px;
    border-radius: 8px;
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    color: var(--ink-primary);
  }
  .res-row:hover {
    background: var(--bg-interactive);
  }
  .hist-left {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .s-mini {
    color: var(--ink-muted);
    font-size: 13px;
  }
  .clear-hist {
    margin-top: 6px;
    padding: 8px;
    text-align: center;
    color: var(--ink-muted);
    font-size: 12.5px;
    border-radius: 8px;
  }
  .clear-hist:hover {
    color: var(--danger);
    background: var(--bg-interactive);
  }
  .empty-hint {
    padding: 28px;
    text-align: center;
    color: var(--ink-muted);
    font-size: 13px;
  }
  .res-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mobile-back-btn {
    display: none;
  }
  :global(html.is-mobile-ui) .backdrop {
    padding-top: 0;
  }
  :global(html.is-mobile-ui) .palette {
    width: 100%;
    max-width: 100%;
    height: 100%;
    max-height: 100%;
    border-radius: 0;
    padding-top: var(--mobile-safe-top, env(safe-area-inset-top, 0px));
    padding-bottom: var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px));
  }
  :global(html.is-mobile-ui) .mobile-back-btn {
    display: inline-flex;
    min-width: 40px;
    min-height: 40px;
    align-items: center;
    justify-content: center;
  }
  :global(html.is-mobile-ui) .s-icon,
  :global(html.is-mobile-ui) .close-btn {
    display: none;
  }
  :global(html.is-mobile-ui) .res-row {
    min-height: 48px;
  }
  .details-toggle-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 8px;
    border-radius: 6px;
    border: 1px solid var(--border-default);
    background: var(--bg-void);
    color: var(--ink-secondary);
    font-size: 11.5px;
  }
  .details-toggle-btn.active {
    border-color: var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .search-state {
    padding: 24px 16px;
    text-align: center;
    color: var(--ink-muted);
    font-size: 13px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
  }
  .search-state.error {
    color: var(--danger);
  }
  .state-btn {
    padding: 6px 12px;
    border-radius: 8px;
    border: 1px solid var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-text);
    font-size: 12px;
    font-weight: 600;
  }
  .res-row.detailed {
    align-items: flex-start;
    padding: 9px 10px;
  }
  .res-row.last-picked {
    border: 1px solid var(--accent-border);
    background: var(--accent-soft);
  }
  .res-row.visited:not(.last-picked) {
    opacity: 0.82;
  }
  .res-main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .res-top-line {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .prio-dot {
    width: 7px;
    height: 7px;
    border-radius: 99px;
    flex-shrink: 0;
  }
  .res-title.done {
    color: var(--ink-muted);
    text-decoration: line-through;
  }
  .visited-pill {
    display: inline-grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--ok);
    flex-shrink: 0;
  }
  .res-snippet {
    font-size: 12px;
    color: var(--ink-secondary);
    line-height: 1.35;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .res-snippet mark {
    background: rgba(154, 124, 224, 0.28);
    color: var(--ink-primary);
    border-radius: 3px;
    padding: 0 2px;
  }
  .res-badges {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
    font-size: 11px;
    color: var(--ink-muted);
  }
  .r-status {
    padding: 1px 6px;
    border-radius: 5px;
    background: rgba(255, 255, 255, 0.06);
    color: var(--ink-secondary);
  }
  .r-status.completed {
    color: var(--ok);
    background: rgba(34, 197, 94, 0.12);
  }
  .r-status.cancelled {
    color: var(--warn);
  }
  .r-list {
    color: var(--ink-secondary);
  }
  .r-date {
    color: var(--info);
  }
  .r-date.overdue {
    color: var(--danger);
  }
  .r-cnt {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .r-tag {
    color: var(--accent-text);
  }
  .res-meta {
    font-size: 11.5px;
    color: var(--ink-muted);
    flex-shrink: 0;
  }
</style>
