<script lang="ts">
  import { api, type ItemSummaryDto, type SearchHistoryEntryDto, type SearchResultItem, type SmartView } from "../api";
  import { isEn, localeCode, t } from "../i18n.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  let query = $state("");
  let includeCompleted = $state(true);
  let filterPrio = $state("");
  let filterList = $state("");
  let filterDate = $state("");
  let filterHasAtt = $state(false);
  let results = $state.raw<SearchResultItem[]>([]);
  let history = $state.raw<SearchHistoryEntryDto[]>([]);
  let elapsedMs = $state(0);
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

  $effect(() => {
    if (store.commandPaletteOpen) {
      api.getSearchHistory(15).then((h) => (history = h));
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
    if (!query.trim() && !hasAdvFilter) {
      results = [];
      return;
    }
    const res = hasAdvFilter
      ? await api.searchAdvanced({
          query,
          include_completed: includeCompleted,
          list_uid: filterList || null,
          tag: null,
          priority: filterPrio || null,
          has_attachments: filterHasAtt,
          date_scope: filterDate || null,
          limit: 50,
        })
      : await api.searchFts(query, includeCompleted, 45);
    results = res.items;
    elapsedMs = res.elapsed_ms;
  }

  function onInput() {
    clearTimeout(timer);
    if (!query.trim() && !hasAdvFilter) {
      results = [];
      return;
    }
    timer = setTimeout(() => {
      void executeSearch();
    }, 80);
  }

  $effect(() => {
    const _ver = store.dataVersion;
    if (store.commandPaletteOpen && (query.trim() || hasAdvFilter)) {
      void executeSearch();
    }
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
      checklist_total: 0,
      checklist_done: 0,
      subtask_total: 0,
      subtask_done: 0,
      attachment_count: 0,
      focus_sessions: 0,
      sort_order: null,
      created_at: null,
      completed_at: null,
    };
  }

  async function saveHistoryNow() {
    if (query.trim().length >= 2) {
      await api.addSearchHistory(query.trim());
    }
  }

  async function pickItem(uid: string) {
    await saveHistoryNow();
    store.commandPaletteOpen = false;
    store.activeTab = "tasks";
    if (document.documentElement.classList.contains("is-mobile-ui")) {
      await store.openDetailOverlay(uid);
    } else {
      await store.selectItem(uid);
    }
  }

  async function pickView(view: SmartView) {
    await saveHistoryNow();
    store.commandPaletteOpen = false;
    store.activeTab = "tasks";
    await store.loadView(view);
  }

  function applyHistory(q: string) {
    query = q;
    onInput();
  }

  async function clearHist() {
    await api.clearSearchHistory();
    history = [];
  }
</script>

{#if store.commandPaletteOpen}
  <div class="backdrop" role="presentation" onclick={() => (store.commandPaletteOpen = false)}>
    <div
      class="palette hairline-panel"
      role="dialog"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.key === "Escape" && (store.commandPaletteOpen = false)}
    >
      <div class="search-head">
        <button class="mobile-back-btn" onclick={() => (store.commandPaletteOpen = false)} aria-label={t("back")}><Icon name="chevron-left" size={20} /></button>
        <span class="s-icon"><Icon name="search" size={16} /></span>
        <input
          type="text"
          bind:value={query}
          oninput={onInput}
          placeholder={t("searchPlaceholder")}
          autofocus
        />
        <label class="archive-chk">
          <input type="checkbox" bind:checked={includeCompleted} onchange={onInput} />
          {t("archived")}
        </label>
        {#if results.length > 0}
          <span class="lat tabular">{elapsedMs.toFixed(1)} ms</span>
        {/if}
        <button class="close-btn" onclick={() => (store.commandPaletteOpen = false)}><Icon name="close" size={15} /></button>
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
      </div>

      <div class="results">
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
            <div class="empty-hint">{isEn() ? "Type to run instant FTS5 search across tasks & notes" : "Введите запрос для мгновенного FTS5-поиска по 31 800+ записям"}</div>
          {/if}
        {:else}
          {#if matchedFilters.length > 0}
            <div class="grp-title">{t("filters")}</div>
            {#each matchedFilters as f}
              <button class="res-row" onclick={() => pickView(f.view)}>
                <span class="hist-left"><Icon name="layers" size={14} color="var(--accent)" /> {f.label}</span>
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

          {#if results.length > 0}
            <div class="grp-title">{t("tasksAndNotes")} ({results.length})</div>
            {#each results as r (r.uid)}
              <button
                class="res-row"
                onclick={() => pickItem(r.uid)}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  store.contextMenu = { x: e.clientX, y: e.clientY, item: toSummaryItem(r) };
                }}
              >
                <div class="res-title">{r.title}</div>
                <div class="res-meta">
                  <span>{r.list_name ?? r.list_uid}</span>
                  <span>· {r.status}</span>
                </div>
              </button>
            {/each}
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
  .res-meta {
    font-size: 11.5px;
    color: var(--ink-muted);
    flex-shrink: 0;
  }
</style>
