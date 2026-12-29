<script lang="ts">
  import { tick } from "svelte";
  import { api, type ItemSummaryDto, type NoteFolderDto } from "../api";
  import { isEn, t } from "../i18n.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    listUid: string;
    items: ItemSummaryDto[];
  }

  let { listUid, items }: Props = $props();

  let expandedFolders = $state<Record<string, boolean>>({});
  let dragKind = $state<"folder" | "note" | null>(null);
  let dragUid = $state<string | null>(null);
  let dropTargetUid = $state<string | null>(null);
  let dropRoot = $state(false);
  let creatingInParent = $state<string | null | undefined>(undefined); // undefined=closed, null=root
  let newFolderName = $state("");
  let newFolderInputEl = $state<HTMLInputElement | null>(null);
  let renamingUid = $state<string | null>(null);
  let renameDraft = $state("");
  let renameInputEl = $state<HTMLInputElement | null>(null);
  let folderMenu = $state<{ x: number; y: number; folder: NoteFolderDto } | null>(null);
  let moveSubOpen = $state(false);

  async function openCreateFolderInput(parentUid: string | null) {
    creatingInParent = parentUid;
    newFolderName = "";
    await tick();
    newFolderInputEl?.focus();
    newFolderInputEl?.scrollIntoView({ block: "nearest" });
  }

  async function openRenameFolderInput(folder: NoteFolderDto) {
    renamingUid = folder.uid;
    renameDraft = folder.name;
    await tick();
    renameInputEl?.focus();
    renameInputEl?.select();
  }

  let folders = $derived(
    (store.noteFolders ?? []).filter((f) => f.list_uid === listUid && !f.deleted_at),
  );

  $effect(() => {
    void store.refreshNoteFolders(listUid);
  });

  type TreeRow =
    | { kind: "folder"; folder: NoteFolderDto; depth: number; count: number }
    | { kind: "note"; item: ItemSummaryDto; depth: number };

  let treeRows = $derived.by<TreeRow[]>(() => {
    const byParent = new Map<string, NoteFolderDto[]>();
    for (const f of folders) {
      const k = f.parent_uid ?? "";
      const arr = byParent.get(k) ?? [];
      arr.push(f);
      byParent.set(k, arr);
    }
    for (const arr of byParent.values()) {
      arr.sort((a, b) => {
        const sa = Number(a.sort_order ?? 0);
        const sb = Number(b.sort_order ?? 0);
        if (sa !== sb) return sa - sb;
        return a.name.localeCompare(b.name);
      });
    }
    const itemsByFolder = new Map<string, ItemSummaryDto[]>();
    for (const it of items) {
      if (it.status === "trashed") continue;
      const k = it.folder_uid ?? "";
      const arr = itemsByFolder.get(k) ?? [];
      arr.push(it);
      itemsByFolder.set(k, arr);
    }
    const countCache = new Map<string, number>();
    function countRec(fuid: string): number {
      if (countCache.has(fuid)) return countCache.get(fuid)!;
      let total = (itemsByFolder.get(fuid) ?? []).length;
      for (const ch of byParent.get(fuid) ?? []) {
        total += countRec(ch.uid);
      }
      countCache.set(fuid, total);
      return total;
    }

    const out: TreeRow[] = [];
    function emit(parentKey: string, depth: number) {
      for (const f of byParent.get(parentKey) ?? []) {
        out.push({ kind: "folder", folder: f, depth, count: countRec(f.uid) });
        if (expandedFolders[f.uid]) {
          emit(f.uid, depth + 1);
        }
      }
      for (const it of itemsByFolder.get(parentKey) ?? []) {
        out.push({ kind: "note", item: it, depth });
      }
    }
    emit("", 0);
    return out;
  });

  function isFolderDescendant(candidateUid: string, ancestorUid: string): boolean {
    const byUid = new Map(folders.map((f) => [f.uid, f]));
    let cur: string | null | undefined = byUid.get(candidateUid)?.parent_uid;
    let guard = 0;
    while (cur && guard++ < 64) {
      if (cur === ancestorUid) return true;
      cur = byUid.get(cur)?.parent_uid;
    }
    return false;
  }

  function toggleAll(expand: boolean) {
    const next: Record<string, boolean> = {};
    if (expand) {
      for (const f of folders) next[f.uid] = true;
    }
    expandedFolders = next;
  }

  async function submitNewFolder(e: Event) {
    e.preventDefault();
    const name = newFolderName.trim();
    if (!name || creatingInParent === undefined) return;
    try {
      const created = await api.createNoteFolder(listUid, creatingInParent, name);
      if (creatingInParent) expandedFolders = { ...expandedFolders, [creatingInParent]: true };
      creatingInParent = undefined;
      newFolderName = "";
      await store.refreshNoteFolders(listUid);
      store.showToast(isEn() ? `Folder "${created.name}" created` : `Папка «${created.name}» создана`);
    } catch (err) {
      store.showToast(String(err));
    }
  }

  async function submitRename(uid: string) {
    const name = renameDraft.trim();
    renamingUid = null;
    if (!name) return;
    try {
      await api.renameNoteFolder(uid, name);
      await store.refreshNoteFolders(listUid);
    } catch (err) {
      store.showToast(String(err));
    }
  }

  async function createNoteIn(folderUid: string | null) {
    try {
      const created = await api.upsertItem({
        kind: "note",
        title: isEn() ? "Untitled note" : "Новая заметка",
        content: "",
        list_uid: listUid,
        tags: [],
      });
      if (folderUid) {
        await api.setItemFolder(created.uid, folderUid);
        expandedFolders = { ...expandedFolders, [folderUid]: true };
      }
      await store.refreshAfterMutation(created.uid);
    } catch (err) {
      store.showToast(String(err));
    }
  }

  async function moveFolderSafe(folderUid: string, targetParentUid: string | null) {
    folderMenu = null;
    moveSubOpen = false;
    try {
      await api.moveNoteFolder(folderUid, targetParentUid);
      if (targetParentUid) expandedFolders = { ...expandedFolders, [targetParentUid]: true };
      await store.refreshNoteFolders(listUid);
    } catch (err) {
      store.showToast(isEn() ? `Move folder failed: ${err}` : `Ошибка переноса папки: ${err}`);
    }
  }

  async function deleteFolder(folder: NoteFolderDto) {
    folderMenu = null;
    moveSubOpen = false;
    const msg = isEn()
      ? `Delete folder "${folder.name}"? Nested folders and notes will be moved up one level.`
      : `Удалить папку «${folder.name}»? Вложенные папки и заметки будут перенесены на уровень выше.`;
    if (typeof window !== "undefined" && !window.confirm(msg)) return;
    try {
      await api.deleteNoteFolder(folder.uid);
      await store.refreshNoteFolders(listUid);
      await store.refreshAfterMutation();
    } catch (err) {
      store.showToast(String(err));
    }
  }

  async function handleDropOnFolder(targetFolderUid: string | null) {
    const kind = dragKind;
    const uid = dragUid;
    dragKind = null;
    dragUid = null;
    dropTargetUid = null;
    dropRoot = false;
    if (!kind || !uid) return;
    try {
      if (kind === "note") {
        await api.setItemFolder(uid, targetFolderUid);
        await store.refreshAfterMutation(uid);
      } else if (kind === "folder") {
        if (targetFolderUid && (targetFolderUid === uid || isFolderDescendant(targetFolderUid, uid))) {
          store.showToast(isEn() ? "Cannot move folder into its descendant" : "Нельзя перенести папку в своего потомка");
          return;
        }
        await api.moveNoteFolder(uid, targetFolderUid);
        if (targetFolderUid) expandedFolders = { ...expandedFolders, [targetFolderUid]: true };
        await store.refreshNoteFolders(listUid);
      }
    } catch (err) {
      store.showToast(String(err));
    }
  }
</script>

<svelte:window onclick={() => { folderMenu = null; moveSubOpen = false; }} />

<div class="nft-shell">
  <div class="nft-toolbar">
    <button type="button" class="nft-btn" onclick={() => void createNoteIn(null)} title={t("newNote")}>
      <Icon name="plus" size={12} /> <span>{t("newNote")}</span>
    </button>
    <button
      type="button"
      class="nft-btn"
      onclick={() => void openCreateFolderInput(null)}
      title={t("newFolder")}
    >
      <Icon name="folder" size={12} /> <span>{t("newFolder")}</span>
    </button>
    <button
      type="button"
      class="nft-btn"
      onclick={() => store.openNoteImport(listUid, null)}
      title={t("importNotes")}
    >
      <Icon name="download" size={12} /> <span>{t("importNotes")}</span>
    </button>
    {#if folders.length > 0}
      <button
        type="button"
        class="nft-btn icon-only"
        onclick={() => toggleAll(Object.keys(expandedFolders).length === 0)}
        title={isEn() ? "Collapse / Expand all" : "Свернуть / развернуть все"}
      >
        <Icon name={Object.keys(expandedFolders).length === 0 ? "chevron-down" : "chevron-right"} size={12} />
      </button>
    {/if}
  </div>

  {#if creatingInParent !== undefined}
    <form class="nft-create-row" onsubmit={(e) => void submitNewFolder(e)}>
      <input
        type="text"
        bind:this={newFolderInputEl}
        bind:value={newFolderName}
        placeholder={isEn() ? "Folder name..." : "Имя папки..."}
        onkeydown={(e) => e.key === "Escape" && (creatingInParent = undefined)}
      />
      <button type="submit" class="nft-btn primary">{t("create")}</button>
      <button type="button" class="nft-btn" onclick={() => (creatingInParent = undefined)}>×</button>
    </form>
  {/if}

  {#if dragUid}
    <div
      class="nft-root-drop"
      class:active={dropRoot}
      role="region"
      aria-label={isEn() ? "Root drop zone" : "Корень списка"}
      ondragover={(e) => {
        e.preventDefault();
        dropRoot = true;
      }}
      ondragleave={() => (dropRoot = false)}
      ondrop={(e) => {
        e.preventDefault();
        void handleDropOnFolder(null);
      }}
    >
      {isEn() ? "Drop here to move to root" : "Перетащите сюда → корень списка"}
    </div>
  {/if}

  <div class="nft-scroll">
    {#each treeRows as row (row.kind === "folder" ? `f:${row.folder.uid}` : `n:${row.item.uid}`)}
      {#if row.kind === "folder"}
        {@const f = row.folder}
        <div
          class="nft-row folder"
          class:drop-over={dropTargetUid === f.uid}
          style="padding-left: {8 + row.depth * 14}px;"
          draggable="true"
          role="button"
          tabindex="0"
          ondragstart={(e) => {
            dragKind = "folder";
            dragUid = f.uid;
            e.dataTransfer?.setData("text/plain", f.uid);
          }}
          ondragend={() => {
            dragKind = null;
            dragUid = null;
            dropTargetUid = null;
            dropRoot = false;
          }}
          ondragover={(e) => {
            if (dragUid && !(dragKind === "folder" && dragUid === f.uid)) {
              e.preventDefault();
              dropTargetUid = f.uid;
            }
          }}
          ondragleave={() => {
            if (dropTargetUid === f.uid) dropTargetUid = null;
          }}
          ondrop={(e) => {
            e.preventDefault();
            void handleDropOnFolder(f.uid);
          }}
          onclick={() => (expandedFolders = { ...expandedFolders, [f.uid]: !expandedFolders[f.uid] })}
          onkeydown={(e) => e.key === "Enter" && (expandedFolders = { ...expandedFolders, [f.uid]: !expandedFolders[f.uid] })}
          oncontextmenu={(e) => {
            e.preventDefault();
            e.stopPropagation();
            moveSubOpen = false;
            folderMenu = { x: e.clientX, y: e.clientY, folder: f };
          }}
        >
          <Icon name={expandedFolders[f.uid] ? "chevron-down" : "chevron-right"} size={12} color="var(--ink-muted)" />
          <Icon name="folder" size={13} color="var(--accent-text)" />
          {#if renamingUid === f.uid}
            <input
              type="text"
              class="nft-rename-inp"
              bind:this={renameInputEl}
              bind:value={renameDraft}
              onclick={(e) => e.stopPropagation()}
              onkeydown={(e) => {
                if (e.key === "Enter") void submitRename(f.uid);
                else if (e.key === "Escape") renamingUid = null;
              }}
              onblur={() => void submitRename(f.uid)}
            />
          {:else}
            <span class="nft-name clamp-2">{f.name}</span>
          {/if}
          <span class="nft-cnt tabular">{row.count}</span>
          <button
            type="button"
            class="nft-more-btn"
            aria-label={isEn() ? "Folder actions" : "Действия с папкой"}
            onclick={(e) => {
              e.stopPropagation();
              moveSubOpen = false;
              const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
              folderMenu = { x: rect.left, y: rect.bottom + 2, folder: f };
            }}
          >⋮</button>
        </div>
      {:else}
        {@const it = row.item}
        <div
          class="nft-row note"
          class:selected={store.selectedUid === it.uid}
          style="padding-left: {22 + row.depth * 14}px;"
          draggable="true"
          role="button"
          tabindex="0"
          ondragstart={(e) => {
            dragKind = "note";
            dragUid = it.uid;
            e.dataTransfer?.setData("text/plain", it.uid);
          }}
          ondragend={() => {
            dragKind = null;
            dragUid = null;
            dropTargetUid = null;
            dropRoot = false;
          }}
          onclick={() => store.selectItem(it.uid)}
          onkeydown={(e) => e.key === "Enter" && store.selectItem(it.uid)}
          oncontextmenu={(e) => {
            e.preventDefault();
            store.contextMenu = { x: e.clientX, y: e.clientY, item: it };
          }}
        >
          <Icon name="file-text" size={12} color="var(--ink-muted)" />
          <span class="nft-name clamp-2">{it.title}</span>
          {#if it.attachment_count > 0}
            <span class="nft-cnt tabular"><Icon name="paperclip" size={10} /></span>
          {/if}
        </div>
      {/if}
    {:else}
      <div class="nft-empty">{t("emptyTasks")}</div>
    {/each}
  </div>
</div>

{#if folderMenu}
  {@const mf = folderMenu.folder}
  {@const moveTargets = folders.filter((cand) => cand.uid !== mf.uid && cand.uid !== mf.parent_uid && !isFolderDescendant(cand.uid, mf.uid))}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="nft-ctx hairline-panel"
    style="left: {Math.min(folderMenu.x, window.innerWidth - 220)}px; top: {Math.min(folderMenu.y, window.innerHeight - (moveSubOpen ? 360 : 260))}px;"
    onclick={(e) => e.stopPropagation()}
  >
    <button type="button" onclick={() => { folderMenu = null; moveSubOpen = false; void createNoteIn(mf.uid); }}>{t("newNote")}</button>
    <button type="button" onclick={() => { folderMenu = null; moveSubOpen = false; void openCreateFolderInput(mf.uid); }}>{t("newFolder")}</button>
    <button type="button" onclick={() => { folderMenu = null; moveSubOpen = false; void openRenameFolderInput(mf); }}>{isEn() ? "Rename" : "Переименовать"}</button>
    <button type="button" class="nft-ctx-sub-trigger" onclick={() => (moveSubOpen = !moveSubOpen)}>
      <span>{isEn() ? "Move folder to…" : "Переместить папку в…"}</span>
      <span>{moveSubOpen ? "▾" : "▸"}</span>
    </button>
    {#if moveSubOpen}
      <div class="nft-ctx-sub">
        {#if mf.parent_uid}
          <button type="button" onclick={() => void moveFolderSafe(mf.uid, null)}>
            {isEn() ? "Root" : "Корень списка"}
          </button>
        {/if}
        {#each moveTargets as tgt (tgt.uid)}
          <button type="button" class="truncate" onclick={() => void moveFolderSafe(mf.uid, tgt.uid)}>
            {tgt.name}
          </button>
        {/each}
        {#if !mf.parent_uid && moveTargets.length === 0}
          <span class="nft-ctx-empty">{isEn() ? "No other folders" : "Нет других папок"}</span>
        {/if}
      </div>
    {/if}
    <button type="button" onclick={() => { folderMenu = null; moveSubOpen = false; store.openNoteImport(listUid, mf.uid); }}>{t("importNotes")}…</button>
    <button type="button" class="danger" onclick={() => { moveSubOpen = false; void deleteFolder(mf); }}>{t("delete")}</button>
  </div>
{/if}

<style>
  .nft-shell {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .nft-toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
    padding: 4px 12px 6px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .nft-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 8px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    color: var(--ink-secondary);
    font-size: 11px;
    cursor: pointer;
  }
  .nft-btn:hover {
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .nft-btn.primary {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
    color: var(--btn-primary-fg);
  }
  .nft-btn.icon-only {
    padding: 0 6px;
    margin-left: auto;
  }
  .nft-create-row {
    display: flex;
    gap: 5px;
    padding: 6px 12px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .nft-create-row input {
    flex: 1;
    min-width: 0;
    height: 24px;
    padding: 0 8px;
    border-radius: 6px;
    border: 1px solid var(--accent-border);
    background: var(--bg-void);
    color: var(--ink-primary);
    font-size: 12px;
  }
  .nft-root-drop {
    margin: 4px 12px;
    padding: 4px 8px;
    border-radius: 6px;
    border: 1px dashed var(--accent-border);
    font-size: 11px;
    color: var(--ink-muted);
    text-align: center;
  }
  .nft-root-drop.active {
    background: var(--accent-soft);
    color: var(--accent-text);
    border-style: solid;
  }
  .nft-scroll {
    flex: 1;
    overflow-y: auto;
    padding: 4px 6px 40px;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .nft-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    min-height: 28px;
    padding: 3px 8px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--ink-secondary);
    cursor: pointer;
    user-select: none;
  }
  .nft-row:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .nft-row.folder {
    font-weight: 600;
    color: var(--ink-primary);
  }
  .nft-row.drop-over {
    outline: 1.5px solid var(--accent);
    outline-offset: -1.5px;
    background: color-mix(in srgb, var(--accent) 16%, transparent);
  }
  .nft-row.selected {
    background: var(--accent-soft);
    color: var(--ink-primary);
  }
  .nft-name {
    flex: 1;
    min-width: 0;
  }
  .nft-name.clamp-2 {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: normal;
    overflow-wrap: anywhere;
    line-height: 1.3;
  }
  .nft-cnt {
    font-size: 11px;
    color: var(--ink-muted);
  }
  .nft-more-btn {
    width: 22px;
    height: 22px;
    border-radius: 5px;
    border: none;
    background: transparent;
    color: var(--ink-muted);
    font-size: 13px;
    line-height: 1;
    display: inline-grid;
    place-items: center;
    cursor: pointer;
    flex-shrink: 0;
  }
  .nft-more-btn:hover {
    background: var(--bg-elevated);
    color: var(--ink-primary);
  }
  .nft-ctx-sub-trigger {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .nft-ctx-sub {
    max-height: 140px;
    overflow-y: auto;
    margin: 2px 0 4px 8px;
    padding-left: 6px;
    border-left: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .nft-ctx-empty {
    padding: 4px 8px;
    font-size: 11px;
    color: var(--ink-muted);
  }
  .nft-rename-inp {
    flex: 1;
    min-width: 0;
    height: 22px;
    padding: 0 6px;
    border-radius: 4px;
    border: 1px solid var(--accent-border);
    background: var(--bg-void);
    color: var(--ink-primary);
    font-size: 12px;
  }
  .nft-empty {
    padding: 20px;
    text-align: center;
    font-size: 12px;
    color: var(--ink-muted);
  }
  .nft-ctx {
    position: fixed;
    z-index: 1200;
    min-width: 170px;
    padding: 4px;
    border-radius: 8px;
    background: var(--bg-overlay);
    border: 1px solid var(--border-default);
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .nft-ctx button {
    text-align: left;
    padding: 6px 10px;
    border-radius: 5px;
    font-size: 12px;
    color: var(--ink-primary);
    background: transparent;
    border: none;
    cursor: pointer;
  }
  .nft-ctx button:hover {
    background: var(--bg-interactive);
  }
  .nft-ctx button.danger {
    color: var(--danger);
  }
</style>
