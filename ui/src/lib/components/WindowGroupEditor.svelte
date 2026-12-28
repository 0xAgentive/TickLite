<script lang="ts">
  import { onMount, untrack } from "svelte";
  import {
    api,
    type DesktopWindowInfoDto,
    type WindowGroupDto,
    type WindowGroupMemberDto,
  } from "../api";
  import { isEn } from "../i18n.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    groupId?: string | null;
    mode?: "modal" | "popout";
    onclose?: () => void;
    onsaved?: (group: WindowGroupDto) => void;
    ondeleted?: (id: string) => void;
  }

  let {
    groupId = null,
    mode = "modal",
    onclose,
    onsaved,
    ondeleted,
  }: Props = $props();

  interface SelectableRow {
    key: string;
    checked: boolean;
    pinned: boolean;
    offline: boolean;
    minimized: boolean;
    live: DesktopWindowInfoDto | null;
    existing: WindowGroupMemberDto | null;
    labelText: string;
    exeText: string;
  }

  let activeGroupId = $state<string | null>(groupId);
  let loading = $state(true);
  let saving = $state(false);
  let deleting = $state(false);
  let errorMsg = $state<string | null>(null);
  let groupName = $state(isEn() ? "Focus Workspace" : "Фокус-пространство");
  let groupHotkey = $state("Ctrl+Alt+`");
  let groupSortOrder = $state(0);
  let createdAt = $state(new Date().toISOString());
  let includeExternal = $state(true);
  let searchQuery = $state("");
  let rows = $state<SelectableRow[]>([]);
  let initialSnapshot = $state("");
  let initialSelectedKeys = $state<Set<string>>(new Set());
  let pendingSwitchTarget = $state<string | "__new__" | null>(null);

  function computeDraftSig(): string {
    const sel = rows
      .filter((r) => r.checked)
      .map((r) => `${r.key}:${r.pinned ? 1 : 0}`)
      .sort()
      .join("|");
    return `${groupName.trim()}::${groupHotkey.trim()}::${sel}`;
  }

  let isDirty = $derived(initialSnapshot !== "" && computeDraftSig() !== initialSnapshot);

  let lastPropGroupId: string | null = groupId;
  $effect(() => {
    const incoming = groupId;
    if (incoming === lastPropGroupId) return;
    lastPropGroupId = incoming;
    const dirtyNow = untrack(() => isDirty);
    if (!dirtyNow) {
      activeGroupId = incoming;
      pendingSwitchTarget = null;
      void loadData(false);
    }
  });

  function tickliteKey(targetKind: string | null | undefined, targetId: string | null | undefined, label?: string | null): string {
    return `tl:${targetKind ?? ""}:${targetId ?? label ?? ""}`;
  }

  function matchExistingMember(
    w: DesktopWindowInfoDto,
    members: WindowGroupMemberDto[],
    usedIndices: Set<number>,
  ): { idx: number; member: WindowGroupMemberDto } | null {
    for (let i = 0; i < members.length; i++) {
      if (usedIndices.has(i)) continue;
      const m = members[i];
      if (w.kind === "ticklite" && m.kind === "ticklite") {
        if ((m.target_kind ?? "") === (w.target_kind ?? "") && (m.target_id ?? "") === (w.target_id ?? w.label ?? "")) {
          return { idx: i, member: m };
        }
      } else if (w.kind === "external" && m.kind === "external") {
        if (m.hwnd != null && m.hwnd === w.hwnd) {
          return { idx: i, member: m };
        }
      }
    }
    for (let i = 0; i < members.length; i++) {
      if (usedIndices.has(i)) continue;
      const m = members[i];
      if (w.kind === "external" && m.kind === "external") {
        const sameExe =
          (m.exe_name && w.exe_name && m.exe_name.toLowerCase() === w.exe_name.toLowerCase()) ||
          (m.exe_path && w.exe_path && m.exe_path.toLowerCase() === w.exe_path.toLowerCase());
        if (sameExe && m.title && w.title && m.title === w.title) {
          return { idx: i, member: m };
        }
      }
    }
    return null;
  }

  function buildRowsFromData(
    desktopWindows: DesktopWindowInfoDto[],
    existingMembers: WindowGroupMemberDto[],
    prevRows?: SelectableRow[],
  ): SelectableRow[] {
    const prevByKey = new Map<string, SelectableRow>();
    if (prevRows) {
      for (const r of prevRows) prevByKey.set(r.key, r);
    }

    const usedExisting = new Set<number>();
    const nextRows: SelectableRow[] = [];

    for (const w of desktopWindows) {
      if (w.title.includes("Настройка группы окон") || w.title.includes("Window Group Settings")) continue;
      const matched = matchExistingMember(w, existingMembers, usedExisting);
      if (matched) usedExisting.add(matched.idx);

      const key =
        w.kind === "ticklite"
          ? tickliteKey(w.target_kind, w.target_id, w.label)
          : `ext:${w.hwnd}`;
      const prev = prevByKey.get(key);

      nextRows.push({
        key,
        checked: prev ? prev.checked : matched !== null || (!activeGroupId && w.kind === "ticklite"),
        pinned: prev ? prev.pinned : matched ? matched.member.always_on_top : w.always_on_top,
        offline: false,
        minimized: Boolean(w.is_minimized),
        live: w,
        existing: matched ? matched.member : null,
        labelText: w.title || w.exe_name || (isEn() ? "Window" : "Окно"),
        exeText: w.kind === "ticklite" ? "TickLite" : w.exe_name || "external",
      });
    }

    for (let i = 0; i < existingMembers.length; i++) {
      if (usedExisting.has(i)) continue;
      const m = existingMembers[i];
      const key =
        m.kind === "ticklite"
          ? tickliteKey(m.target_kind, m.target_id)
          : `offline:${i}:${m.exe_name ?? ""}:${m.title}`;
      const prev = prevByKey.get(key);
      nextRows.push({
        key,
        checked: prev ? prev.checked : true,
        pinned: prev ? prev.pinned : m.always_on_top,
        offline: true,
        minimized: Boolean(m.is_minimized),
        live: null,
        existing: m,
        labelText: m.title || m.exe_name || m.target_id || (isEn() ? "Window" : "Окно"),
        exeText: m.kind === "ticklite" ? "TickLite" : m.exe_name || "external",
      });
    }

    return nextRows;
  }

  let currentGroupMembers = $state<WindowGroupMemberDto[]>([]);

  export async function loadData(preserveDraftSelections = false) {
    loading = true;
    errorMsg = null;
    try {
      const [groups, desktopWindows] = await Promise.all([
        api.listWindowGroups(),
        api.listDesktopWindows(),
      ]);
      store.windowGroups = groups;

      if (!preserveDraftSelections) {
        if (activeGroupId) {
          const found = groups.find((g) => g.id === activeGroupId);
          if (found) {
            groupName = found.name;
            groupHotkey = found.hotkey;
            groupSortOrder = found.sort_order;
            createdAt = found.created_at;
            currentGroupMembers = found.windows ?? [];
          } else {
            errorMsg = isEn() ? "Group not found." : "Группа не найдена.";
            currentGroupMembers = [];
          }
        } else {
          groupName = isEn() ? `Group ${groups.length + 1}` : `Группа ${groups.length + 1}`;
          groupHotkey = groups.length === 0 ? "Ctrl+Alt+`" : `Alt+${Math.min(groups.length + 1, 9)}`;
          groupSortOrder = groups.length;
          createdAt = new Date().toISOString();
          currentGroupMembers = [];
        }
      }

      const built = buildRowsFromData(
        desktopWindows,
        currentGroupMembers,
        preserveDraftSelections ? rows : undefined,
      );
      rows = built;
      // BL-175: Snapshot initial selection so rows partition cleanly (selected on top)
      // WITHOUT jumping mid-click while user toggles checkboxes or refreshes PC windows!
      if (!preserveDraftSelections) {
        initialSelectedKeys = new Set(built.filter((r) => r.checked).map((r) => r.key));
        const sel = built
          .filter((r) => r.checked)
          .map((r) => `${r.key}:${r.pinned ? 1 : 0}`)
          .sort()
          .join("|");
        initialSnapshot = `${groupName.trim()}::${groupHotkey.trim()}::${sel}`;
      }
    } catch (e) {
      errorMsg = e instanceof Error ? e.message : String(e);
    } finally {
      loading = false;
    }
  }

  function requestSwitchGroup(targetId: string | "__new__") {
    const normalized = targetId === "__new__" ? null : targetId;
    if (normalized === activeGroupId) return;
    if (isDirty) {
      pendingSwitchTarget = targetId;
      return;
    }
    activeGroupId = normalized;
    pendingSwitchTarget = null;
    void loadData(false);
  }

  async function confirmSwitch(saveFirst: boolean) {
    const tgt = pendingSwitchTarget;
    if (!tgt) return;
    if (saveFirst) {
      const ok = await handleSave(true);
      if (!ok) return;
    }
    activeGroupId = tgt === "__new__" ? null : tgt;
    pendingSwitchTarget = null;
    await loadData(false);
  }

  async function reorderSwitcherGroup(gid: string, dir: -1 | 1) {
    const ids = store.windowGroups.map((g) => g.id);
    const idx = ids.indexOf(gid);
    if (idx < 0) return;
    const swap = idx + dir;
    if (swap < 0 || swap >= ids.length) return;
    [ids[idx], ids[swap]] = [ids[swap], ids[idx]];
    try {
      store.windowGroups = await api.reorderWindowGroups(ids);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      errorMsg = msg;
      void api.logClientEvent("error", "wge_reorder_group", msg);
    }
  }

  const filteredRows = $derived.by(() => {
    const q = searchQuery.trim().toLowerCase();
    return rows.filter((r) => {
      if (!includeExternal && (r.live ? r.live.kind !== "ticklite" : r.existing?.kind !== "ticklite")) {
        return false;
      }
      if (!q) return true;
      return (
        r.labelText.toLowerCase().includes(q) ||
        r.exeText.toLowerCase().includes(q) ||
        (r.live?.explorer_path ?? r.existing?.explorer_path ?? "").toLowerCase().includes(q)
      );
    });
  });

  const inGroupRows = $derived(filteredRows.filter((r) => initialSelectedKeys.has(r.key)));
  const availableRows = $derived(filteredRows.filter((r) => !initialSelectedKeys.has(r.key)));
  const visibleRows = $derived([...inGroupRows, ...availableRows]);

  const selectedCount = $derived(rows.filter((r) => r.checked).length);

  function toggleRow(key: string) {
    rows = rows.map((r) => (r.key === key ? { ...r, checked: !r.checked } : r));
  }

  function toggleRowPinned(key: string) {
    rows = rows.map((r) => (r.key === key ? { ...r, pinned: !r.pinned } : r));
  }

  function memberFromRow(r: SelectableRow): WindowGroupMemberDto | null {
    if (r.live) {
      const w = r.live;
      return {
        kind: w.kind,
        target_kind: w.target_kind,
        target_id: w.target_id ?? w.label,
        title: w.title,
        hwnd: w.hwnd,
        exe_name: w.exe_name,
        exe_path: w.exe_path,
        class_name: w.class_name,
        explorer_path: w.explorer_path ?? r.existing?.explorer_path ?? null,
        x: w.x,
        y: w.y,
        width: w.width,
        height: w.height,
        maximized: w.maximized,
        is_minimized: Boolean(w.is_minimized),
        always_on_top: r.pinned,
      };
    }
    if (r.existing) {
      return {
        ...r.existing,
        always_on_top: r.pinned,
      };
    }
    return null;
  }

  async function handleSave(keepOpen = false): Promise<boolean> {
    if (saving) return false;
    const trimmed = groupName.trim();
    if (!trimmed) {
      errorMsg = isEn() ? "Enter a group name." : "Введите название группы.";
      return false;
    }
    saving = true;
    errorMsg = null;
    try {
      const members = rows
        .filter((r) => r.checked)
        .map(memberFromRow)
        .filter((m): m is WindowGroupMemberDto => m !== null);

      const now = new Date().toISOString();
      const id =
        activeGroupId ||
        (typeof crypto !== "undefined" && crypto.randomUUID
          ? crypto.randomUUID()
          : `wg-${Date.now()}`);

      const dto: WindowGroupDto = {
        id,
        name: trimmed,
        hotkey: groupHotkey.trim(),
        sort_order: groupSortOrder,
        windows: members,
        created_at: createdAt,
        updated_at: now,
      };

      const saved = await api.saveWindowGroup(dto);
      await store.refreshWindowGroups();
      activeGroupId = saved.id;
      initialSelectedKeys = new Set(rows.filter((r) => r.checked).map((r) => r.key));
      initialSnapshot = computeDraftSig();
      onsaved?.(saved);
      if (!keepOpen) onclose?.();
      return true;
    } catch (e) {
      errorMsg = e instanceof Error ? e.message : String(e);
      return false;
    } finally {
      saving = false;
    }
  }

  async function handleDelete() {
    if (!activeGroupId || deleting) return;
    deleting = true;
    errorMsg = null;
    try {
      const delId = activeGroupId;
      await api.deleteWindowGroup(delId);
      await store.refreshWindowGroups();
      ondeleted?.(delId);
      onclose?.();
    } catch (e) {
      errorMsg = e instanceof Error ? e.message : String(e);
    } finally {
      deleting = false;
    }
  }

  onMount(() => {
    void loadData(false);
  });
</script>

<div class="wge-root" class:is-popout={mode === "popout"}>
  {#if store.windowGroups.length > 0 || activeGroupId === null}
    <div class="wge-switcher" role="tablist" aria-label={isEn() ? "Window groups" : "Группы окон"}>
      {#each store.windowGroups as grp, idx (grp.id)}
        <div class="wge-tab-wrap" class:active={activeGroupId === grp.id}>
          <button
            type="button"
            role="tab"
            aria-selected={activeGroupId === grp.id}
            class="wge-tab"
            class:active={activeGroupId === grp.id}
            onclick={() => requestSwitchGroup(grp.id)}
          >
            <span class="wge-tab-name">{grp.name}</span>
            <span class="wge-tab-cnt tabular">{grp.windows.length}</span>
            {#if grp.hotkey}<span class="wge-tab-hk">{grp.hotkey}</span>{/if}
          </button>
          {#if activeGroupId === grp.id && store.windowGroups.length > 1}
            <button type="button" class="wge-tab-mv" disabled={idx <= 0} onclick={() => void reorderSwitcherGroup(grp.id, -1)} title={isEn() ? "Move left" : "Сдвинуть выше"}>‹</button>
            <button type="button" class="wge-tab-mv" disabled={idx >= store.windowGroups.length - 1} onclick={() => void reorderSwitcherGroup(grp.id, 1)} title={isEn() ? "Move right" : "Сдвинуть ниже"}>›</button>
          {/if}
        </div>
      {/each}
      <button
        type="button"
        class="wge-tab wge-tab-new"
        class:active={activeGroupId === null}
        onclick={() => requestSwitchGroup("__new__")}
      >
        + {isEn() ? "New group" : "Новая группа"}
      </button>
    </div>
  {/if}

  {#if pendingSwitchTarget !== null}
    <div class="wge-dirty-banner" role="alert">
      <span>{isEn() ? "You have unsaved changes in this group." : "В текущей группе есть несохранённые изменения."}</span>
      <div class="wge-dirty-acts">
        <button type="button" class="wge-btn primary sm" onclick={() => void confirmSwitch(true)}>{isEn() ? "Save & switch" : "Сохранить и перейти"}</button>
        <button type="button" class="wge-btn ghost sm" onclick={() => void confirmSwitch(false)}>{isEn() ? "Discard" : "Не сохранять"}</button>
        <button type="button" class="wge-btn ghost sm" onclick={() => (pendingSwitchTarget = null)}>{isEn() ? "Cancel" : "Отмена"}</button>
      </div>
    </div>
  {/if}

  {#if errorMsg}
    <div class="wge-err">{errorMsg}</div>
  {/if}

  <div class="wge-fields">
    <label class="wge-field">
      <span>{isEn() ? "Group name" : "Название группы"}</span>
      <input type="text" bind:value={groupName} placeholder={isEn() ? "e.g. Work / Focus" : "Например, Работа / Фокус"} />
    </label>
    <label class="wge-field">
      <span>{isEn() ? "Hotkey (global)" : "Хоткей (глобальный)"}</span>
      <input type="text" bind:value={groupHotkey} placeholder="Alt+1, Ctrl+Alt+2, Alt+`" />
    </label>
  </div>

  <div class="wge-toolbar">
    <button
      type="button"
      class="wge-chip"
      class:active={!includeExternal}
      onclick={() => (includeExternal = !includeExternal)}
    >
      {includeExternal ? (isEn() ? "All windows" : "Все окна") : (isEn() ? "TickLite only" : "Только TickLite")}
    </button>
    <button
      type="button"
      class="wge-chip"
      disabled={loading}
      onclick={() => void loadData(true)}
    >
      <Icon name="refresh" size={12} />
      <span>{loading ? (isEn() ? "Refreshing..." : "Обновление...") : (isEn() ? "Refresh PC windows" : "Обновить окна ПК")}</span>
    </button>
    <label class="wge-ext-check">
      <input type="checkbox" bind:checked={includeExternal} />
      <span>{isEn() ? "Show external windows" : "Показывать сторонние окна"}</span>
    </label>
    <input
      type="search"
      class="wge-search"
      bind:value={searchQuery}
      placeholder={isEn() ? "Filter windows..." : "Поиск окна..."}
    />
    <span class="wge-counter">{isEn() ? `Selected: ${selectedCount}` : `Выбрано: ${selectedCount}`}</span>
  </div>

  {#snippet renderRow(row: SelectableRow)}
    <div
      class="wge-row"
      class:selected={row.checked}
      class:offline={row.offline}
      onclick={() => toggleRow(row.key)}
      role="checkbox"
      aria-checked={row.checked}
      tabindex="0"
      onkeydown={(e) => {
        if (e.key === " " || e.key === "Enter") {
          e.preventDefault();
          toggleRow(row.key);
        }
      }}
    >
      <input
        type="checkbox"
        checked={row.checked}
        onclick={(e) => e.stopPropagation()}
        onchange={() => toggleRow(row.key)}
      />
      <span class="wge-exe" class:is-tl={row.exeText === "TickLite"}>{row.exeText}</span>
      <div class="wge-main-col">
        <span class="wge-title" title={row.labelText}>{row.labelText}</span>
        {#if (row.live?.explorer_path ?? row.existing?.explorer_path)}
          <span class="wge-subpath" title={row.live?.explorer_path ?? row.existing?.explorer_path ?? ""}>
            📁 {row.live?.explorer_path ?? row.existing?.explorer_path}
          </span>
        {/if}
      </div>
      {#if row.offline}
        <span class="wge-badge offline" title={isEn() ? "App is not currently running; position saved in group" : "Приложение сейчас не запущено; позиция сохранена в группе"}>{isEn() ? "offline" : "оффлайн"}</span>
      {:else if row.minimized}
        <span class="wge-badge minimized" title={isEn() ? "Window is minimized; will restore to saved position" : "Окно свёрнуто; при восстановлении откроется на сохранённой позиции"}>{isEn() ? "minimized" : "свёрнуто"}</span>
      {/if}
      <button
        type="button"
        class="wge-pin"
        class:pinned={row.pinned}
        title={row.pinned ? (isEn() ? "Pinned on top of all windows" : "Закреплено поверх всех окон") : (isEn() ? "Pin on top when showing group" : "Закрепить поверх всех окон при показе группы")}
        onclick={(e) => {
          e.stopPropagation();
          toggleRowPinned(row.key);
        }}
      >
        <Icon name="pin" size={12} />
      </button>
    </div>
  {/snippet}

  <div class="wge-list">
    {#if loading && rows.length === 0}
      <div class="wge-empty">{isEn() ? "Loading open windows..." : "Загрузка открытых окон..."}</div>
    {:else if visibleRows.length === 0}
      <div class="wge-empty">{isEn() ? "No windows available to select." : "Нет доступных окон для выбора."}</div>
    {:else}
      {#if inGroupRows.length > 0}
        <div class="wge-sec-hdr">{isEn() ? `In group (${inGroupRows.length})` : `В группе (${inGroupRows.length})`}</div>
        {#each inGroupRows as row (row.key)}
          {@render renderRow(row)}
        {/each}
      {/if}
      {#if availableRows.length > 0}
        <div class="wge-sec-hdr">{isEn() ? `Available windows (${availableRows.length})` : `Доступные окна (${availableRows.length})`}</div>
        {#each availableRows as row (row.key)}
          {@render renderRow(row)}
        {/each}
      {/if}
    {/if}
  </div>

  <div class="wge-footer">
    {#if activeGroupId}
      <button
        type="button"
        class="wge-btn danger"
        disabled={deleting || saving}
        onclick={() => void handleDelete()}
      >
        {deleting ? (isEn() ? "Deleting..." : "Удаление...") : (isEn() ? "Delete" : "Удалить")}
      </button>
    {:else}
      <span></span>
    {/if}
    <div class="wge-footer-right">
      {#if onclose}
        <button type="button" class="wge-btn ghost" onclick={() => onclose?.()}>
          {isEn() ? "Cancel" : "Отмена"}
        </button>
      {/if}
      <button
        type="button"
        class="wge-btn primary"
        disabled={saving || loading}
        onclick={() => void handleSave()}
      >
        {saving ? (isEn() ? "Saving..." : "Сохранение...") : (isEn() ? "Save group" : "Сохранить группу")}
      </button>
    </div>
  </div>
</div>

<style>
  .wge-root {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-height: 0;
    min-width: 0;
    width: 100%;
    overflow: hidden;
    flex: 1;
    box-sizing: border-box;
    color: var(--ink-primary);
  }
  .wge-root.is-popout {
    padding: 12px 14px 14px;
    height: 100%;
    box-sizing: border-box;
  }
  .wge-err {
    padding: 8px 10px;
    border-radius: 7px;
    background: color-mix(in srgb, var(--danger) 14%, transparent);
    border: 1px solid color-mix(in srgb, var(--danger) 36%, transparent);
    color: var(--danger);
    font-size: 12px;
  }
  .wge-fields {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
    min-width: 0;
  }
  .wge-field {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 11px;
    color: var(--ink-muted);
    min-width: 0;
  }
  .wge-field input {
    width: 100%;
    min-width: 0;
    box-sizing: border-box;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 7px;
    padding: 7px 10px;
    color: var(--ink-primary);
    font-size: 12.5px;
    outline: none;
  }
  @media (max-width: 560px) {
    .wge-fields {
      grid-template-columns: minmax(0, 1fr);
      gap: 6px;
    }
    .wge-root.is-popout {
      gap: 8px;
      padding: 8px 12px 10px;
    }
    .wge-field input {
      padding: 5px 8px;
    }
  }
  .wge-field input:focus {
    border-color: var(--accent-border);
  }
  .wge-toolbar {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .wge-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 10px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-interactive);
    color: var(--ink-secondary);
    font-size: 11.5px;
    cursor: pointer;
  }
  .wge-chip:hover {
    color: var(--ink-primary);
    border-color: var(--accent-border);
  }
  .wge-chip.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }
  .wge-ext-check {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    color: var(--ink-secondary);
    cursor: pointer;
    user-select: none;
  }
  .wge-ext-check input {
    accent-color: var(--accent-solid);
  }
  .wge-counter {
    margin-left: auto;
    font-size: 11px;
    color: var(--ink-muted);
    font-variant-numeric: tabular-nums;
  }
  .wge-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    overflow-y: auto;
    min-height: 72px;
    max-height: 360px;
    flex: 1;
    padding-right: 2px;
  }
  .wge-root.is-popout .wge-list {
    max-height: none;
  }
  .wge-empty {
    padding: 28px 12px;
    text-align: center;
    color: var(--ink-muted);
    font-size: 12.5px;
  }
  .wge-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 10px;
    min-width: 0;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    cursor: pointer;
    user-select: none;
    transition: border-color 0.12s, background 0.12s;
  }
  .wge-row:hover {
    border-color: var(--accent-border);
    background: var(--bg-interactive);
  }
  .wge-row.selected {
    background: var(--accent-soft);
    border-color: var(--accent-border);
  }
  .wge-row.offline {
    opacity: 0.85;
  }
  .wge-row input[type="checkbox"] {
    accent-color: var(--accent-solid);
    flex-shrink: 0;
    cursor: pointer;
  }
  .wge-exe {
    font-size: 10.5px;
    padding: 2px 6px;
    border-radius: 4px;
    background: var(--bg-interactive);
    color: var(--ink-secondary);
    border: 1px solid var(--border-subtle);
    flex-shrink: 0;
    max-width: 110px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .wge-exe.is-tl {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }
  .wge-main-col {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .wge-title {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12.5px;
    color: var(--ink-primary);
  }
  .wge-subpath {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 10.5px;
    color: var(--ink-muted);
    font-family: var(--font-mono);
  }
  .wge-badge {
    font-size: 10px;
    padding: 1px 6px;
    border-radius: 4px;
    flex-shrink: 0;
    border: 1px solid var(--border-subtle);
  }
  .wge-badge.offline {
    color: var(--ink-muted);
    background: var(--bg-void);
  }
  .wge-badge.minimized {
    color: var(--accent-text);
    background: var(--accent-soft);
    border-color: var(--accent-border);
  }
  .wge-pin {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    border-radius: 5px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--ink-muted);
    cursor: pointer;
    flex-shrink: 0;
  }
  .wge-pin:hover {
    color: var(--ink-primary);
    background: var(--bg-interactive);
  }
  .wge-pin.pinned {
    color: var(--accent-text);
    background: var(--accent-soft);
    border-color: var(--accent-border);
  }
  .wge-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    padding-top: 4px;
    min-width: 0;
  }
  .wge-footer-right {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    margin-left: auto;
  }
  .wge-btn {
    height: 32px;
    padding: 0 14px;
    border-radius: 7px;
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
    border: 1px solid var(--border-subtle);
  }
  .wge-btn.ghost {
    background: var(--bg-interactive);
    color: var(--ink-secondary);
  }
  .wge-btn.ghost:hover {
    color: var(--ink-primary);
  }
  .wge-btn.primary {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
    color: var(--btn-primary-fg);
  }
  .wge-btn.primary:hover {
    background: var(--btn-primary-hover);
  }
  .wge-btn.danger {
    background: color-mix(in srgb, var(--danger) 14%, transparent);
    border-color: color-mix(in srgb, var(--danger) 34%, transparent);
    color: var(--danger);
  }
  .wge-btn:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .wge-btn.sm {
    height: 26px;
    padding: 0 9px;
    font-size: 11.5px;
  }
  .wge-switcher {
    display: flex;
    align-items: center;
    gap: 5px;
    overflow-x: auto;
    padding-bottom: 4px;
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }
  .wge-tab-wrap {
    display: inline-flex;
    align-items: center;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    flex-shrink: 0;
  }
  .wge-tab-wrap.active {
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .wge-tab {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 8px;
    font-size: 11.5px;
    color: var(--ink-secondary);
    white-space: nowrap;
  }
  .wge-tab.active {
    color: var(--ink-primary);
    font-weight: 600;
  }
  .wge-tab-new {
    border: 1px dashed var(--border-default);
    border-radius: 7px;
    flex-shrink: 0;
  }
  .wge-tab-new.active {
    border-style: solid;
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .wge-tab-cnt {
    font-size: 10px;
    color: var(--ink-muted);
    background: var(--bg-canvas);
    padding: 0 4px;
    border-radius: 4px;
  }
  .wge-tab-hk {
    font-size: 9.5px;
    color: var(--ink-muted);
    border: 1px solid var(--border-subtle);
    padding: 0 4px;
    border-radius: 3px;
  }
  .wge-tab-mv {
    width: 18px;
    height: 22px;
    color: var(--ink-muted);
    font-size: 12px;
  }
  .wge-tab-mv:hover:not(:disabled) {
    color: var(--ink-primary);
  }
  .wge-tab-mv:disabled {
    opacity: 0.3;
  }
  .wge-dirty-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    padding: 7px 10px;
    border-radius: 8px;
    background: color-mix(in srgb, var(--warn) 14%, var(--bg-elevated));
    border: 1px solid color-mix(in srgb, var(--warn) 38%, transparent);
    font-size: 12px;
  }
  .wge-dirty-acts {
    display: inline-flex;
    gap: 6px;
  }
  .wge-search {
    min-width: 120px;
    flex: 1;
    max-width: 220px;
    height: 26px;
    padding: 0 8px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-void);
    color: var(--ink-primary);
    font-size: 11.5px;
  }
  .wge-sec-hdr {
    font-size: 10.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.35px;
    color: var(--ink-muted);
    padding: 4px 2px 1px;
  }
</style>
