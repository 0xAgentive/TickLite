<script lang="ts">
  import { tick } from "svelte";
  import { api } from "../api";
  import { isEn } from "../i18n.svelte";
  import { store } from "../store.svelte";
  import { clampFixedMenu, popoverScope } from "../popover.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    open: boolean;
    mode: "list" | "tag";
    anchorX: number;
    anchorY: number;
    itemUid: string;
    currentListUid?: string;
    currentTags?: string[];
    onClose: () => void;
    onUpdated?: () => void;
  }

  let {
    open,
    mode,
    anchorX,
    anchorY,
    itemUid,
    currentListUid = "",
    currentTags = [],
    onClose,
    onUpdated,
  }: Props = $props();

  let filterText = $state("");
  let popEl: HTMLDivElement | undefined = $state();
  let posX = $state(0);
  let posY = $state(0);

  $effect(() => {
    if (!open) {
      filterText = "";
      return;
    }
    posX = anchorX;
    posY = anchorY;
    void tick().then(() => {
      if (!popEl) return;
      const clamped = clampFixedMenu(popEl, anchorX, anchorY, 8);
      posX = clamped.x;
      posY = clamped.y;
    });
  });

  let filteredLists = $derived.by(() => {
    const q = filterText.trim().toLowerCase();
    const lists = store.sidebar?.lists ?? [];
    return q ? lists.filter((l) => l.name.toLowerCase().includes(q)) : lists;
  });

  let filteredTags = $derived.by(() => {
    const q = filterText.trim().replace(/^#/, "").toLowerCase();
    const tags = store.sidebar?.tags ?? [];
    return q
      ? tags.filter((t) => t.label.toLowerCase().includes(q) || t.name.toLowerCase().includes(q))
      : tags;
  });

  let canCreateNew = $derived.by(() => {
    const raw = filterText.trim().replace(/^#/, "").trim();
    if (!raw) return false;
    if (mode === "list") {
      return !(store.sidebar?.lists ?? []).some((l) => l.name.toLowerCase() === raw.toLowerCase());
    }
    return !(store.sidebar?.tags ?? []).some(
      (t) => t.label.toLowerCase() === raw.toLowerCase() || t.uid === raw.toLowerCase(),
    );
  });

  async function pickList(listUid: string) {
    await api.moveItemToList(itemUid, listUid);
    await store.refreshAfterMutation(itemUid);
    onUpdated?.();
    onClose();
  }

  async function createAndAssignList() {
    const name = filterText.trim();
    if (!name) return;
    const created = await api.createList(name, "#9A7CE0", "task");
    await api.moveItemToList(itemUid, created.uid);
    await store.refreshAfterMutation(itemUid);
    onUpdated?.();
    onClose();
  }

  async function toggleTag(label: string) {
    const lower = label.toLowerCase();
    const exists = currentTags.some((t) => t.toLowerCase() === lower);
    const next = exists
      ? currentTags.filter((t) => t.toLowerCase() !== lower)
      : [...currentTags, label];
    await api.setItemTags(itemUid, next);
    await store.refreshAfterMutation(itemUid);
    onUpdated?.();
  }

  async function createAndAddTag() {
    const clean = filterText.trim().replace(/^#/, "").trim();
    if (!clean) return;
    const created = await api.createTag(clean, "#9A7CE0", null);
    const lower = created.label.toLowerCase();
    const next = currentTags.some((t) => t.toLowerCase() === lower)
      ? currentTags
      : [...currentTags, created.label];
    await api.setItemTags(itemUid, next);
    filterText = "";
    await store.refreshAfterMutation(itemUid);
    onUpdated?.();
  }
</script>

{#if open}
  <div
    class="inline-meta-pop hairline-panel"
    bind:this={popEl}
    style="left: {posX}px; top: {posY}px;"
    role="dialog"
    aria-label={mode === "list" ? (isEn() ? "Choose list" : "Выбор списка") : (isEn() ? "Choose tags" : "Выбор меток")}
    use:popoverScope={{ id: "inline-meta-picker", open, close: onClose }}
    onclick={(e) => e.stopPropagation()}
  >
    <div class="imp-head">
      <span>{mode === "list" ? (isEn() ? "Move to list" : "Переместить в список") : (isEn() ? "Task tags" : "Метки задачи")}</span>
      <button type="button" class="imp-x" onclick={onClose}><Icon name="close" size={12} /></button>
    </div>

    <input
      type="text"
      class="imp-search"
      bind:value={filterText}
      placeholder={mode === "list" ? (isEn() ? "Search or new list..." : "Поиск или новый список...") : (isEn() ? "Search or #new tag..." : "Поиск или #новая метка...")}
      autofocus
      onkeydown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          if (mode === "list") {
            if (filteredLists.length > 0) void pickList(filteredLists[0].uid);
            else if (canCreateNew) void createAndAssignList();
          } else if (canCreateNew) {
            void createAndAddTag();
          } else if (filteredTags.length > 0) {
            void toggleTag(filteredTags[0].label);
          }
        }
      }}
    />

    <div class="imp-list">
      {#if mode === "list"}
        {#each filteredLists as lst (lst.uid)}
          <button
            type="button"
            class="imp-row"
            class:selected={lst.uid === currentListUid}
            onclick={() => void pickList(lst.uid)}
          >
            <span class="dot" style="background: {lst.color || 'var(--ink-muted)'}"></span>
            <span class="truncate imp-lbl">{lst.name}</span>
            {#if lst.uid === currentListUid}
              <Icon name="check" size={13} color="var(--accent-text)" />
            {/if}
          </button>
        {/each}
        {#if canCreateNew}
          <button type="button" class="imp-create" onclick={() => void createAndAssignList()}>
            <Icon name="plus" size={13} />
            <span>{isEn() ? `+ Create list "${filterText.trim()}"` : `+ Создать список «${filterText.trim()}»`}</span>
          </button>
        {/if}
      {:else}
        {#each filteredTags as tg (tg.uid)}
          {@const active = currentTags.some((t) => t.toLowerCase() === tg.label.toLowerCase() || t.toLowerCase() === tg.uid)}
          <button
            type="button"
            class="imp-row"
            class:selected={active}
            onclick={() => void toggleTag(tg.label)}
          >
            <span class="dot" style="background: {tg.color || 'var(--accent)'}"></span>
            <span class="truncate imp-lbl">#{tg.label}</span>
            {#if active}
              <Icon name="check" size={13} color="var(--accent-text)" />
            {/if}
          </button>
        {/each}
        {#if canCreateNew}
          <button type="button" class="imp-create" onclick={() => void createAndAddTag()}>
            <Icon name="plus" size={13} />
            <span>{isEn() ? `+ Create #${filterText.trim().replace(/^#/, "")}` : `+ Создать #${filterText.trim().replace(/^#/, "")}`}</span>
          </button>
        {/if}
      {/if}
    </div>
  </div>
{/if}

<style>
  .inline-meta-pop {
    position: fixed;
    z-index: 95;
    width: min(256px, calc(100vw - 16px));
    max-height: calc(100dvh - 16px);
    box-sizing: border-box;
    background: var(--bg-overlay);
    border-radius: 10px;
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55);
  }
  .imp-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--ink-muted);
    padding: 0 2px;
  }
  .imp-x {
    color: var(--ink-muted);
    padding: 2px;
  }
  .imp-search {
    width: 100%;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 7px;
    padding: 6px 8px;
    font-size: 12.5px;
    color: var(--ink-primary);
    outline: none;
  }
  .imp-search:focus {
    border-color: var(--accent-border);
  }
  .imp-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: 240px;
    overflow-y: auto;
  }
  .imp-row,
  .imp-create {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 6px 8px;
    border-radius: 6px;
    font-size: 12.5px;
    text-align: left;
    color: var(--ink-secondary);
  }
  .imp-row:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .imp-row.selected {
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .imp-lbl {
    flex: 1;
    min-width: 0;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }
  .imp-create {
    margin-top: 2px;
    color: var(--accent-text);
    border-top: 1px solid var(--border-subtle);
    padding-top: 7px;
    font-weight: 600;
  }
  .imp-create:hover {
    background: var(--accent-soft);
  }
</style>
