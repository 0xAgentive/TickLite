<script lang="ts">
  import { onMount } from "svelte";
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

  let loading = $state(true);
  let saving = $state(false);
  let deleting = $state(false);
  let errorMsg = $state<string | null>(null);
  let groupName = $state(isEn() ? "Focus Workspace" : "Фокус-пространство");
  let groupHotkey = $state("Ctrl+Alt+`");
  let groupSortOrder = $state(0);
  let createdAt = $state(new Date().toISOString());
  let includeExternal = $state(true);
  let rows = $state<SelectableRow[]>([]);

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
        checked: prev ? prev.checked : matched !== null || (!groupId && w.kind === "ticklite"),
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
        if (groupId) {
          const found = groups.find((g) => g.id === groupId);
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

      rows = buildRowsFromData(
        desktopWindows,
        currentGroupMembers,
        preserveDraftSelections ? rows : undefined,
      );
    } catch (e) {
      errorMsg = e instanceof Error ? e.message : String(e);
    } finally {
      loading = false;
    }
  }

  const visibleRows = $derived(
    includeExternal
      ? rows
      : rows.filter((r) => (r.live ? r.live.kind === "ticklite" : r.existing?.kind === "ticklite")),
  );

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

  async function handleSave() {
    if (saving) return;
    const trimmed = groupName.trim();
    if (!trimmed) {
      errorMsg = isEn() ? "Enter a group name." : "Введите название группы.";
      return;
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
        groupId ||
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
      onsaved?.(saved);
      onclose?.();
    } catch (e) {
      errorMsg = e instanceof Error ? e.message : String(e);
    } finally {
      saving = false;
    }
  }

  async function handleDelete() {
    if (!groupId || deleting) return;
    deleting = true;
    errorMsg = null;
    try {
      await api.deleteWindowGroup(groupId);
      await store.refreshWindowGroups();
      ondeleted?.(groupId);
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
    <span class="wge-counter">{isEn() ? `Selected: ${selectedCount}` : `Выбрано: ${selectedCount}`}</span>
  </div>

  <div class="wge-list">
    {#if loading && rows.length === 0}
      <div class="wge-empty">{isEn() ? "Loading open windows..." : "Загрузка открытых окон..."}</div>
    {:else if visibleRows.length === 0}
      <div class="wge-empty">{isEn() ? "No windows available to select." : "Нет доступных окон для выбора."}</div>
    {:else}
      {#each visibleRows as row (row.key)}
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
      {/each}
    {/if}
  </div>

  <div class="wge-footer">
    {#if groupId}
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
</style>
