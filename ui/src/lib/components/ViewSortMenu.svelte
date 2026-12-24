<script lang="ts">
  import { store } from "../store.svelte";
  import { isEn } from "../i18n.svelte";
  import { popoverScope, viewportClamp } from "../popover.svelte";
  import type { ViewPrefsDto } from "../api";
  import Icon from "./Icon.svelte";

  interface Props {
    open: boolean;
    onClose: () => void;
    hasGroups?: boolean;
    allGroupsCollapsed?: boolean;
    onToggleAllGroups?: () => void;
    hasSubtasks?: boolean;
    allSubtasksCollapsed?: boolean;
    onToggleAllSubtasks?: () => void;
  }

  let {
    open,
    onClose,
    hasGroups = false,
    allGroupsCollapsed = false,
    onToggleAllGroups,
    hasSubtasks = false,
    allSubtasksCollapsed = false,
    onToggleAllSubtasks,
  }: Props = $props();

  let groupOptions = $derived<{ id: ViewPrefsDto["group_by"]; label: string }[]>([
    { id: "none", label: isEn() ? "None" : "Нет" },
    { id: "list", label: isEn() ? "List" : "Список" },
    { id: "date", label: isEn() ? "Date" : "Дата" },
    { id: "priority", label: isEn() ? "Priority" : "Приоритет" },
    { id: "tag", label: isEn() ? "Tag" : "Метка" },
    { id: "section", label: isEn() ? "Section" : "Секция" },
  ]);

  let sortOptions = $derived<{ id: ViewPrefsDto["sort_by"]; label: string }[]>([
    { id: "default", label: isEn() ? "Default (manual)" : "По умолчанию (ручной)" },
    { id: "date", label: isEn() ? "Date" : "Дата" },
    { id: "priority", label: isEn() ? "Priority" : "Приоритет" },
    { id: "title", label: isEn() ? "Title" : "Заголовок" },
    { id: "tag", label: isEn() ? "Tag" : "Метка" },
    { id: "created_at", label: isEn() ? "Created date" : "Дата создания" },
  ]);

  function setGroup(g: ViewPrefsDto["group_by"]) {
    store.saveViewPrefs({ group_by: g });
  }

  function setSort(s: ViewPrefsDto["sort_by"]) {
    if (store.viewPrefs.sort_by === s) {
      store.saveViewPrefs({ sort_dir: store.viewPrefs.sort_dir === "asc" ? "desc" : "asc" });
    } else {
      store.saveViewPrefs({ sort_by: s, sort_dir: s === "priority" || s === "created_at" ? "desc" : "asc" });
    }
  }

  function toggleSortSubtasks(checked: boolean) {
    store.saveViewPrefs({ sort_subtasks: checked });
  }

  function resetOrder() {
    store.saveViewPrefs({
      sort_by: "default",
      sort_dir: "asc",
      sort_subtasks: false,
      group_by: store.currentView.kind === "today" ? "list" : "none",
    });
    onClose();
  }
</script>

{#if open}
  <div class="mob-menu-scrim" role="presentation" onclick={onClose}></div>
  <div
    class="menu-pop hairline-panel"
    role="menu"
    use:popoverScope={{ id: "view-sort-menu", open, close: onClose }}
    use:viewportClamp
  >
    <div class="pop-section">
      <div class="pop-title">
        <span>{isEn() ? "Group by" : "Группировать по"}</span>
        <div class="fold-pills">
          {#if store.viewPrefs.group_by !== "none" && hasGroups && onToggleAllGroups}
            <button type="button" class="dir-pill" onclick={() => onToggleAllGroups?.()}>
              <Icon name={allGroupsCollapsed ? "expand-all" : "collapse-all"} size={11} />
              {allGroupsCollapsed
                ? isEn() ? "Expand groups" : "Раскрыть группы"
                : isEn() ? "Collapse groups" : "Свернуть группы"}
            </button>
          {/if}
        </div>
      </div>
      {#if hasSubtasks && onToggleAllSubtasks}
        <button type="button" class="sub-fold-bar" onclick={() => onToggleAllSubtasks?.()}>
          <Icon name="subtask" size={12} />
          <span>
            {allSubtasksCollapsed
              ? isEn() ? "Expand all subtasks" : "Развернуть все подзадачи"
              : isEn() ? "Collapse all subtasks" : "Свернуть все подзадачи"}
          </span>
        </button>
      {/if}
      <div class="chip-grid">
        {#each groupOptions as g}
          <button
            class="opt-btn"
            class:active={store.viewPrefs.group_by === g.id}
            onclick={() => setGroup(g.id)}
          >
            {g.label}
          </button>
        {/each}
      </div>
    </div>

    <div class="pop-sep"></div>

    <div class="pop-section">
      <div class="pop-title">
        {isEn() ? "Sort by" : "Сортировать по"}
        <button
          type="button"
          class="dir-pill"
          onclick={() => store.saveViewPrefs({ sort_dir: store.viewPrefs.sort_dir === "asc" ? "desc" : "asc" })}
        >
          <Icon name={store.viewPrefs.sort_dir === "asc" ? "arrow-up" : "arrow-down"} size={11} />
          {store.viewPrefs.sort_dir === "asc"
            ? isEn() ? "Asc" : "По возр."
            : isEn() ? "Desc" : "По убыв."}
        </button>
      </div>
      <label class="sub-sort-check" for="sort-subtasks-toggle">
        <input
          id="sort-subtasks-toggle"
          type="checkbox"
          checked={Boolean(store.viewPrefs.sort_subtasks)}
          onchange={(e) => toggleSortSubtasks((e.currentTarget as HTMLInputElement).checked)}
        />
        <span>{isEn() ? "Sort subtasks too" : "Для подзадач тоже"}</span>
      </label>
      {#each sortOptions as s}
        <button
          class="menu-row"
          class:active={store.viewPrefs.sort_by === s.id}
          onclick={() => setSort(s.id)}
        >
          <span>{s.label}</span>
          {#if store.viewPrefs.sort_by === s.id}
            <span class="check-dot"><Icon name="check" size={13} /></span>
          {/if}
        </button>
      {/each}
    </div>

    <div class="pop-sep"></div>

    <button class="reset-btn" onclick={resetOrder}>
      {isEn() ? "Reset to default order" : "Вернуть порядок по умолчанию"}
    </button>
  </div>
{/if}

<style>
  .mob-menu-scrim {
    display: none;
  }
  :global(html.is-mobile-ui) .mob-menu-scrim {
    display: block;
    position: fixed;
    inset: 0;
    z-index: 44;
    background: rgba(0, 0, 0, 0.56);
    backdrop-filter: blur(2px);
  }
  .menu-pop {
    position: absolute;
    top: 38px;
    right: 42px;
    width: min(268px, calc(100vw - 16px));
    box-sizing: border-box;
    border-radius: 10px;
    padding: 8px;
    z-index: 45;
    background: var(--bg-overlay);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .pop-section {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .pop-title {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.4px;
    color: var(--ink-muted);
    padding: 2px 6px;
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .sub-sort-check {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 8px;
    border-radius: 6px;
    font-size: 12px;
    color: var(--ink-secondary);
    cursor: pointer;
    user-select: none;
  }
  .sub-sort-check:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .sub-sort-check input[type="checkbox"] {
    width: 14px;
    height: 14px;
    accent-color: var(--accent-solid);
    cursor: pointer;
    margin: 0;
  }
  .dir-pill {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    cursor: pointer;
    font-size: 10.5px;
    text-transform: none;
    color: var(--accent-text);
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    padding: 1px 6px;
    border-radius: 99px;
  }
  .fold-pills {
    display: inline-flex;
    gap: 4px;
  }
  .sub-fold-bar {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 5px 8px;
    border-radius: 6px;
    font-size: 11.5px;
    color: var(--accent-text);
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    margin-bottom: 2px;
  }
  .sub-fold-bar:hover {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
    color: var(--btn-primary-fg);
  }
  .chip-grid {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 4px;
  }
  .opt-btn {
    padding: 5px 8px;
    border-radius: 6px;
    font-size: 12px;
    color: var(--ink-secondary);
    background: var(--bg-interactive);
    border: 1px solid transparent;
    text-align: left;
  }
  .opt-btn:hover {
    color: var(--ink-primary);
    border-color: var(--border-default);
  }
  .opt-btn.active {
    background: var(--accent-soft);
    color: var(--accent-text);
    border-color: var(--accent-border);
  }
  .menu-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 8px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--ink-secondary);
    text-align: left;
  }
  .menu-row:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .menu-row.active {
    color: var(--ink-primary);
    font-weight: 500;
  }
  .check-dot {
    color: var(--accent-text);
    font-weight: 700;
  }
  .pop-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 2px 0;
  }
  .reset-btn {
    padding: 6px 8px;
    border-radius: 6px;
    font-size: 12px;
    color: var(--ink-muted);
    text-align: center;
  }
  .reset-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
</style>
