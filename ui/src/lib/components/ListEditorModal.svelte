<script lang="ts">
  import { api, type ListDto } from "../api";
  import { isEn, t } from "../i18n.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    open: boolean;
    editingList: ListDto | null;
    existingFolders: string[];
    onClose: () => void;
    onSaved?: (list: ListDto) => void;
  }

  let { open, editingList, existingFolders, onClose, onSaved }: Props = $props();

  let name = $state("");
  let icon = $state("📋");
  let color = $state("#9A7CE0");
  let viewMode = $state<"list" | "kanban" | "timeline">("list");
  let folderName = $state("");
  let listKind = $state<"task" | "note">("task");
  let listRole = $state<"standard" | "incubator" | "waiting" | "people_agenda">("standard");
  let isWorkScope = $state(false);
  let showInSmartList = $state(true);
  let saving = $state(false);
  let errorMsg = $state<string | null>(null);

  const emojiChoices = ["📋", "💵", "🖥", "🧘‍♂️", "📝", "🚀", "🧠", "⚡", "🎯", "📚", "🏋️", "🏠", "🧪", "🛠", "🎨", "🌿"];
  const colorSwatches = [
    "#9A7CE0",
    "#3B82F6",
    "#22C55E",
    "#F59E0B",
    "#EF4444",
    "#14B8A6",
    "#EC4899",
    "#8B5CF6",
    "#64748B",
  ];

  $effect(() => {
    if (!open) return;
    return store.pushBackHandler(() => {
      onClose();
      return true;
    });
  });

  $effect(() => {
    if (open) {
      errorMsg = null;
      if (editingList) {
        name = editingList.name;
        icon = editingList.icon || (editingList.kind === "note" ? "📝" : "📋");
        color = editingList.color || "#9A7CE0";
        viewMode = (editingList.view_mode as "list" | "kanban" | "timeline") || "list";
        folderName = editingList.folder_name || "";
        listKind = editingList.kind === "note" ? "note" : "task";
        const r = editingList.list_role;
        listRole = r === "incubator" || r === "waiting" || r === "people_agenda" ? r : "standard";
        isWorkScope = Boolean(editingList.is_work_scope);
        showInSmartList = editingList.smart_list_visibility !== "hide";
      } else {
        name = "";
        icon = "📋";
        color = "#9A7CE0";
        viewMode = "list";
        folderName = "";
        listKind = "task";
        listRole = "standard";
        isWorkScope = false;
        showInSmartList = true;
      }
    }
  });

  function selectListRole(next: "standard" | "incubator" | "waiting" | "people_agenda") {
    listRole = next;
    if (next === "incubator" || next === "people_agenda") {
      showInSmartList = false;
    }
  }

  async function handleSubmit(e: Event) {
    e.preventDefault();
    const clean = name.trim();
    if (!clean) {
      errorMsg = isEn() ? "Enter a list name" : "Введите название списка";
      return;
    }
    saving = true;
    errorMsg = null;
    try {
      const saved = await api.saveListFull({
        uid: editingList?.uid ?? null,
        name: clean,
        icon: icon.trim() || null,
        color,
        kind: listKind,
        view_mode: viewMode,
        folder_name: folderName.trim() || null,
        smart_list_visibility: showInSmartList ? "all" : "hide",
        list_role: listRole,
        is_work_scope: isWorkScope,
      });
      await store.notifyMutated({ sync: true, invalidate: true, sidebar: true });
      onSaved?.(saved);
      onClose();
      store.showToast(
        editingList
          ? (isEn() ? `List "${saved.name}" updated` : `Список «${saved.name}» обновлён`)
          : (isEn() ? `List "${saved.name}" created` : `Список «${saved.name}» создан`),
      );
    } catch (err) {
      errorMsg = err instanceof Error ? err.message : String(err);
    } finally {
      saving = false;
    }
  }
</script>

{#if open}
  <div class="le-backdrop" role="presentation" onclick={onClose}>
    <div
      class="le-modal hairline-panel"
      role="dialog"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.key === "Escape" && onClose()}
    >
      <div class="le-head">
        <h3>{editingList ? (isEn() ? "Edit list" : "Редактировать список") : (isEn() ? "Add list" : "Добавить список")}</h3>
        <button type="button" class="le-close" onclick={onClose}><Icon name="close" size={16} /></button>
      </div>

      <form class="le-body" onsubmit={handleSubmit}>
        <div class="le-left">
          <div class="le-name-row">
            <div class="emoji-box">
              <input class="emoji-input" type="text" maxlength="4" bind:value={icon} title={isEn() ? "Icon / Emoji" : "Иконка / Emoji"} />
            </div>
            <input
              class="name-input"
              type="text"
              bind:value={name}
              placeholder={isEn() ? "List name..." : "Название списка..."}
              autofocus
              required
            />
          </div>

          <div class="emoji-strip">
            {#each emojiChoices as em}
              <button type="button" class:active={icon === em} onclick={() => (icon = em)}>{em}</button>
            {/each}
          </div>

          <div class="le-field">
            <span class="le-lbl">{isEn() ? "Color" : "Цвет"}</span>
            <div class="color-row">
              {#each colorSwatches as sw}
                <button
                  type="button"
                  class="swatch"
                  class:active={color.toLowerCase() === sw.toLowerCase()}
                  style="background: {sw};"
                  onclick={() => (color = sw)}
                  aria-label={isEn() ? `Color ${sw}` : `Цвет ${sw}`}
                ></button>
              {/each}
              <input class="color-native" type="color" bind:value={color} title={isEn() ? "Custom color" : "Свой цвет"} />
            </div>
          </div>

          <div class="le-field">
            <span class="le-lbl">{isEn() ? "View" : "Просмотр"}</span>
            <div class="view-seg">
              <button type="button" class:active={viewMode === "list"} onclick={() => (viewMode = "list")}>
                <Icon name="layout-list" size={13} /> {isEn() ? "List" : "Список"}
              </button>
              <button type="button" class:active={viewMode === "kanban"} onclick={() => (viewMode = "kanban")}>
                <Icon name="layout-kanban" size={13} /> {isEn() ? "Kanban" : "Канбан"}
              </button>
              <button type="button" class:active={viewMode === "timeline"} onclick={() => (viewMode = "timeline")}>
                <Icon name="calendar" size={13} /> {isEn() ? "Timeline" : "Таймлайн"}
              </button>
            </div>
          </div>

          <div class="le-field">
            <span class="le-lbl">{isEn() ? "Folder" : "Папка"}</span>
            <input
              class="le-input"
              type="text"
              list="ticklite-folder-list"
              bind:value={folderName}
              placeholder={isEn() ? "No folder (or type a name)..." : "Без папки (или введите название)..."}
            />
            <datalist id="ticklite-folder-list">
              {#each existingFolders as fld}
                <option value={fld}></option>
              {/each}
            </datalist>
          </div>

          <div class="le-field">
            <span class="le-lbl">{isEn() ? "List type" : "Тип списка"}</span>
            <div class="kind-seg">
              <button type="button" class:active={listKind === "task"} onclick={() => (listKind = "task")}>
                <Icon name="check-square" size={13} /> {isEn() ? "Task list" : "Список задач"}
              </button>
              <button type="button" class:active={listKind === "note"} onclick={() => (listKind = "note")}>
                <Icon name="note" size={13} /> {isEn() ? "Note list" : "Список примечаний"}
              </button>
            </div>
          </div>

          <label class="le-switch-row">
            <span>{isEn() ? "Show in smart lists (Today / 7 days / All)" : "Показать в умном списке (Сегодня / 7 дней / Все)"}</span>
            <input class="le-switch" type="checkbox" bind:checked={showInSmartList} />
          </label>

          {#if (store.appPrefs.jedi_mode ?? "off") !== "off" || listRole !== "standard" || isWorkScope}
            <div class="le-field">
              <span class="le-lbl">{t("jediListRole")}</span>
              <select
                class="le-input"
                value={listRole}
                onchange={(e) => selectListRole((e.currentTarget as HTMLSelectElement).value as "standard" | "incubator" | "waiting" | "people_agenda")}
              >
                <option value="standard">{t("jediRoleStandard")}</option>
                <option value="incubator">{t("jediRoleIncubator")}</option>
                <option value="waiting">{t("jediRoleWaiting")}</option>
                <option value="people_agenda">{t("jediRolePeople")}</option>
              </select>
            </div>
            <label class="le-switch-row">
              <span>{t("jediWorkScope")}</span>
              <input class="le-switch" type="checkbox" bind:checked={isWorkScope} />
            </label>
          {/if}

          {#if errorMsg}
            <div class="le-err">{errorMsg}</div>
          {/if}

          <div class="le-acts">
            <button type="button" class="btn-sec" onclick={onClose}>{isEn() ? "Close" : "Закрыть"}</button>
            <button type="submit" class="btn-pri" disabled={saving}>
              {saving ? (isEn() ? "Saving..." : "Сохранение...") : (isEn() ? "Save" : "Сохранить")}
            </button>
          </div>
        </div>

        <div class="le-right">
          <div class="prev-caption">{isEn() ? "Preview" : "Предпросмотр"}</div>
          <div class="prev-card">
            <div class="prev-sidebar">
              <div class="prev-nav-item active" style="border-left: 3px solid {color};">
                <span class="prev-ico">{icon || "📋"}</span>
                <span class="truncate">{name.trim() || (isEn() ? "New list" : "Новый список")}</span>
              </div>
              {#if folderName.trim()}
                <div class="prev-folder">📁 {folderName.trim()}</div>
              {/if}
            </div>
            <div class="prev-main">
              <div class="prev-hdr">
                <span class="prev-h-dot" style="background: {color};"></span>
                <strong class="truncate">{name.trim() || (isEn() ? "New list" : "Новый список")}</strong>
              </div>
              {#if listKind === "note"}
                <div class="prev-note-card">
                  <div class="pn-t">{isEn() ? "Project idea / Note" : "Идея проекта / Заметка"}</div>
                  <div class="pn-s">{isEn() ? "Only in Notes and search" : "Только в Заметках и поиске"}</div>
                </div>
              {:else}
                <div class="prev-task-row">
                  <span class="pt-box" style="border-color: {color};"></span>
                  <span>{isEn() ? "Key task" : "Ключевая задача"}</span>
                </div>
                <div class="prev-task-row">
                  <span class="pt-box" style="border-color: {color};"></span>
                  <span>{isEn() ? "Next step" : "Следующий шаг"}</span>
                </div>
              {/if}
              {#if !showInSmartList}
                <div class="prev-hidden-pill">{isEn() ? "Hidden from Today" : "Скрыт из «Сегодня»"}</div>
              {/if}
            </div>
          </div>
        </div>
      </form>
    </div>
  </div>
{/if}

<style>
  .le-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(4, 4, 6, 0.78);
    display: grid;
    place-items: center;
    z-index: 90;
  }
  .le-modal {
    width: 720px;
    max-width: 95vw;
    max-height: 88dvh;
    overflow-y: auto;
    background: var(--bg-elevated);
    border-radius: 16px;
    padding: 18px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .le-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  .le-head h3 {
    margin: 0;
    font-size: var(--fs-modal-title);
  }
  .le-close {
    color: var(--ink-muted);
    padding: 4px;
  }
  .le-body {
    display: grid;
    grid-template-columns: 1.35fr 1fr;
    gap: 18px;
  }
  .le-left {
    display: flex;
    flex-direction: column;
    gap: 11px;
  }
  .le-name-row {
    display: flex;
    gap: 8px;
  }
  .emoji-box {
    width: 42px;
    flex-shrink: 0;
  }
  .emoji-input {
    width: 100%;
    height: 36px;
    text-align: center;
    font-size: 18px;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 8px;
  }
  .name-input,
  .le-input {
    flex: 1;
    height: 36px;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 8px;
    padding: 0 10px;
    font-size: 13.5px;
    color: var(--ink-primary);
  }
  .emoji-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .emoji-strip button {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    font-size: 13px;
  }
  .emoji-strip button.active {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .le-field {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .le-lbl {
    font-size: 11.5px;
    color: var(--ink-muted);
    font-weight: 600;
  }
  .color-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 7px;
  }
  .swatch {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    border: 2px solid transparent;
  }
  .swatch.active {
    border-color: #ffffff;
    box-shadow: 0 0 0 2px var(--accent);
  }
  .color-native {
    width: 26px;
    height: 22px;
    border: none;
    background: transparent;
    padding: 0;
    cursor: pointer;
  }
  .view-seg,
  .kind-seg {
    display: flex;
    gap: 6px;
  }
  .view-seg button,
  .kind-seg button {
    flex: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 7px 8px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .view-seg button.active,
  .kind-seg button.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
    font-weight: 600;
  }
  .le-switch-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    font-size: 12.5px;
    color: var(--ink-secondary);
    cursor: pointer;
  }
  .le-switch {
    appearance: none;
    width: 36px;
    height: 19px;
    border-radius: 99px;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    position: relative;
    cursor: pointer;
    flex-shrink: 0;
  }
  .le-switch::after {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 13px;
    height: 13px;
    border-radius: 50%;
    background: #ffffff;
    transition: transform 0.14s;
  }
  .le-switch:checked {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
  }
  .le-switch:checked::after {
    transform: translateX(17px);
  }
  .le-err {
    font-size: 12px;
    color: var(--danger);
  }
  .le-acts {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }
  .btn-sec {
    padding: 7px 14px;
    border-radius: 8px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-default);
    font-size: 13px;
  }
  .btn-pri {
    padding: 7px 16px;
    border-radius: 8px;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    font-weight: 600;
    font-size: 13px;
  }
  .btn-pri:hover:not(:disabled) {
    background: var(--btn-primary-hover);
  }
  .le-right {
    display: flex;
    flex-direction: column;
    gap: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 12px;
    padding: 12px;
  }
  .prev-caption {
    font-size: 11px;
    text-transform: uppercase;
    color: var(--ink-muted);
    letter-spacing: 0.4px;
  }
  .prev-card {
    flex: 1;
    display: grid;
    grid-template-columns: 110px 1fr;
    gap: 8px;
    border-radius: 10px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    overflow: hidden;
    min-height: 220px;
  }
  .prev-sidebar {
    background: var(--bg-elevated);
    padding: 10px 6px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .prev-nav-item {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 5px 6px;
    border-radius: 6px;
    background: var(--accent-soft);
    font-size: 11.5px;
    color: #ffffff;
  }
  .prev-folder {
    font-size: 10.5px;
    color: var(--ink-muted);
    padding: 0 6px;
  }
  .prev-main {
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .prev-hdr {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
  }
  .prev-h-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
  }
  .prev-task-row {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 6px 8px;
    border-radius: 6px;
    background: var(--bg-elevated);
    font-size: 11.5px;
  }
  .pt-box {
    width: 12px;
    height: 12px;
    border-radius: 3px;
    border: 1.5px solid var(--accent-solid);
  }
  .prev-note-card {
    padding: 8px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border-left: 3px solid var(--info);
    font-size: 11.5px;
  }
  .pn-s {
    font-size: 10.5px;
    color: var(--ink-muted);
    margin-top: 3px;
  }
  .prev-hidden-pill {
    margin-top: auto;
    align-self: flex-start;
    font-size: 10px;
    padding: 2px 7px;
    border-radius: 99px;
    background: rgba(245, 158, 11, 0.14);
    color: var(--warn);
  }
  @media (max-width: 680px) {
    .le-body { grid-template-columns: 1fr; }
  }
</style>
