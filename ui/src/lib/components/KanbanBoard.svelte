<script lang="ts">
  import { api, type ItemSummaryDto } from "../api";
  import { isEn, localeCode } from "../i18n.svelte";
  import { platform } from "../platform.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    items: ItemSummaryDto[];
    compactDrawerMode?: boolean;
    onOpenCompactDetail?: () => void;
  }

  let { items, compactDrawerMode = false, onOpenCompactDetail }: Props = $props();
  let draggedUid = $state<string | null>(null);

  function openCard(uid: string) {
    store.selectItem(uid);
    if (compactDrawerMode && onOpenCompactDetail) {
      onOpenCompactDetail();
    }
  }

  let columns = $derived.by(() => {
    const mode = store.viewPrefs.group_by === "priority" ? "priority" : "list";
    const map = new Map<string, { id: string; title: string; items: ItemSummaryDto[] }>();

    if (mode === "priority") {
      for (const p of [
        { id: "high", title: isEn() ? "High" : "Высокий" },
        { id: "medium", title: isEn() ? "Medium" : "Средний" },
        { id: "low", title: isEn() ? "Low" : "Низкий" },
        { id: "none", title: isEn() ? "No priority" : "Без приоритета" },
      ]) {
        map.set(p.id, { ...p, items: [] });
      }
      for (const it of items) {
        map.get(it.priority)?.items.push(it);
      }
    } else {
      for (const it of items) {
        const key = it.list_uid;
        const existing = map.get(key) ?? {
          id: key,
          title: it.list_name ?? (isEn() ? "List" : "Список"),
          items: [],
        };
        existing.items.push(it);
        map.set(key, existing);
      }
    }
    return Array.from(map.values());
  });

  async function onDropColumn(colId: string) {
    if (!draggedUid) return;
    const uid = draggedUid;
    draggedUid = null;
    if (store.viewPrefs.group_by === "priority") {
      const det = await api.getItemDetail(uid);
      if (det) {
        await api.upsertItem({ ...det, priority: colId });
        await store.refreshAfterMutation(uid);
      }
    } else {
      await api.moveItemToList(uid, colId);
      await store.refreshAfterMutation(uid);
    }
  }
</script>

<div class="kanban-scroll">
  {#each columns as col (col.id)}
    <div
      class="kanban-col hairline-panel"
      role="region"
      ondragover={(e) => e.preventDefault()}
      ondrop={() => onDropColumn(col.id)}
    >
      <div class="col-head">
        <span class="col-title">{col.title}</span>
        <span class="col-cnt tabular">{col.items.length}</span>
      </div>

      <div class="col-cards">
        {#each col.items as it (it.uid)}
          <div
            class="k-card"
            class:selected={store.selectedUid === it.uid}
            draggable={platform.caps.is_desktop}
            role="button"
            tabindex="0"
            ondragstart={() => (draggedUid = it.uid)}
            onclick={() => openCard(it.uid)}
            oncontextmenu={(e) => {
              e.preventDefault();
              store.contextMenu = { x: e.clientX, y: e.clientY, item: it };
            }}
            onkeydown={(e) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                openCard(it.uid);
              }
            }}
          >
            <div class="k-title">{it.title}</div>
            <div class="k-meta tabular">
              {#if it.due_at}
                <span class="k-due">{new Date(it.due_at).toLocaleDateString(localeCode(), { day: "2-digit", month: "short" })}</span>
              {/if}
              {#if it.subtask_total > 0}
                <span class="k-sub"><Icon name="subtask" size={11} /> {it.subtask_done}/{it.subtask_total}</span>
              {/if}
              {#each it.tags.slice(0, 2) as tg}
                <span class="k-tag">#{tg}</span>
              {/each}
            </div>
          </div>
        {/each}
      </div>
    </div>
  {/each}
</div>

<style>
  .kanban-scroll {
    flex: 1;
    display: flex;
    gap: 12px;
    padding: 12px 16px;
    overflow-x: auto;
    overflow-y: hidden;
    background: var(--bg-canvas);
  }
  .kanban-col {
    width: 280px;
    min-width: 260px;
    border-radius: 12px;
    display: flex;
    flex-direction: column;
    max-height: 100%;
    padding: 10px;
    gap: 8px;
  }
  .col-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 2px 4px;
  }
  .col-title {
    font-weight: 600;
    font-size: 13px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .col-cnt {
    font-size: 11px;
    color: var(--ink-muted);
    background: var(--bg-void);
    padding: 1px 7px;
    border-radius: 99px;
    border: 1px solid var(--border-subtle);
  }
  .col-cards {
    flex: 1;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .k-card {
    background: var(--bg-interactive);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 9px 10px;
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .k-card:hover {
    border-color: var(--border-default);
  }
  .k-card.selected {
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .k-title {
    font-size: 13px;
    line-height: 1.35;
  }
  .k-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 11px;
    color: var(--ink-muted);
  }
  .k-due {
    color: var(--info);
  }
  .k-sub {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .k-tag {
    color: var(--ink-secondary);
  }
</style>
