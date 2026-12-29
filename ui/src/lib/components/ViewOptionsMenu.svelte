<script lang="ts">
  import { save } from "@tauri-apps/plugin-dialog";
  import { api, isTauriRuntime } from "../api";
  import { isEn } from "../i18n.svelte";
  import { popoverScope, viewportClamp } from "../popover.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    open: boolean;
    onClose: () => void;
    jediTodayActive?: boolean;
    jediNoListDay?: boolean;
    jediVacationMode?: boolean;
    onToggleNoListDay?: () => void;
    onToggleVacationMode?: () => void;
  }

  let {
    open,
    onClose,
    jediTodayActive = false,
    jediNoListDay = false,
    jediVacationMode = false,
    onToggleNoListDay,
    onToggleVacationMode,
  }: Props = $props();

  async function saveListMarkdown() {
    const title = store.viewTitle();
    try {
      if (isTauriRuntime()) {
        const safeName = title.replace(/[\\/:*?"<>|]+/g, "_").trim() || "ticklite_list";
        const path = await save({
          defaultPath: `${safeName}.md`,
          filters: [{ name: "Markdown", extensions: ["md"] }],
        });
        if (!path) return;
        await api.exportViewMarkdown(store.currentView, title, path);
        store.showToast(isEn() ? `Exported to ${path}` : `Экспортировано в ${path}`);
      } else {
        const md = await api.exportViewMarkdown(store.currentView, title);
        await navigator.clipboard?.writeText(md);
        store.showToast(isEn() ? "Markdown copied (preview)" : "Markdown скопирован (превью)");
      }
    } catch (e) {
      store.showToast(isEn() ? `MD export error: ${e}` : `Ошибка экспорта MD: ${e}`);
    }
    onClose();
  }

  async function copyListMarkdown() {
    const title = store.viewTitle();
    try {
      const md = await api.exportViewMarkdown(store.currentView, title);
      await navigator.clipboard.writeText(md);
      store.showToast(isEn() ? "List copied as Markdown (.md)" : "Список скопирован в Markdown (.md)");
    } catch (e) {
      store.showToast(isEn() ? `MD copy error: ${e}` : `Ошибка копирования MD: ${e}`);
    }
    onClose();
  }
</script>

{#if open}
  <div class="mob-menu-scrim" role="presentation" onclick={onClose}></div>
  <div
    class="opts-pop hairline-panel"
    role="menu"
    use:popoverScope={{ id: "view-options-menu", open, close: onClose }}
    use:viewportClamp
  >
    <div class="pop-title">{isEn() ? "View" : "Вид"}</div>
    <div class="mode-seg">
      <button
        class="seg-btn"
        class:active={store.viewPrefs.view_mode === "list"}
        onclick={() => store.saveViewPrefs({ view_mode: "list" })}
      >
        <Icon name="layout-list" size={13} /> {isEn() ? "List" : "Список"}
      </button>
      <button
        class="seg-btn"
        class:active={store.viewPrefs.view_mode === "kanban"}
        onclick={() => store.saveViewPrefs({ view_mode: "kanban" })}
      >
        <Icon name="layout-kanban" size={13} /> {isEn() ? "Kanban" : "Канбан"}
      </button>
    </div>

    <div class="pop-sep"></div>

    <button class="menu-row" onclick={() => store.saveViewPrefs({ show_completed: !store.viewPrefs.show_completed })}>
      <span>{isEn() ? "Show completed" : "Показать выполненные"}</span>
      <span class="chk-ind" class:on={store.viewPrefs.show_completed}>
        {#if store.viewPrefs.show_completed}<Icon name="check" size={11} strokeWidth={2.5} />{/if}
      </span>
    </button>

    <button class="menu-row" onclick={() => store.saveViewPrefs({ show_details: !store.viewPrefs.show_details })}>
      <span>{isEn() ? "Show details" : "Показать детали"}</span>
      <span class="chk-ind" class:on={store.viewPrefs.show_details}>
        {#if store.viewPrefs.show_details}<Icon name="check" size={11} strokeWidth={2.5} />{/if}
      </span>
    </button>

    <button class="menu-row" onclick={() => store.saveViewPrefs({ show_subtasks: !store.viewPrefs.show_subtasks })}>
      <span>{isEn() ? "Show subtasks" : "Показать подзадачи"}</span>
      <span class="chk-ind" class:on={store.viewPrefs.show_subtasks}>
        {#if store.viewPrefs.show_subtasks}<Icon name="check" size={11} strokeWidth={2.5} />{/if}
      </span>
    </button>

    <button
      class="menu-row"
      onclick={() => {
        store.mobileSelectMode = true;
        store.mobileSelectAllSeq += 1;
        onClose();
      }}
    >
      <span class="row-ico"><Icon name="check-square" size={14} /> {isEn() ? "Select all tasks" : "Выделить все задачи"}</span>
    </button>

    <div class="pop-sep"></div>

    {#if jediTodayActive && (onToggleNoListDay || onToggleVacationMode)}
      <div class="pop-title">{isEn() ? "Daily rhythm" : "Режим дня"}</div>
      {#if onToggleNoListDay}
        <button
          class="menu-row"
          onclick={() => {
            onToggleNoListDay();
            onClose();
          }}
        >
          <span>🌿 {isEn() ? "No-List Day (rest)" : "День без списка (отдых)"}</span>
          <span class="chk-ind" class:on={jediNoListDay}>
            {#if jediNoListDay}<Icon name="check" size={11} strokeWidth={2.5} />{/if}
          </span>
        </button>
      {/if}
      {#if onToggleVacationMode}
        <button
          class="menu-row"
          onclick={() => {
            onToggleVacationMode();
            onClose();
          }}
        >
          <span>🏖️ {isEn() ? "Vacation mode" : "Режим отпуска"}</span>
          <span class="chk-ind" class:on={jediVacationMode}>
            {#if jediVacationMode}<Icon name="check" size={11} strokeWidth={2.5} />{/if}
          </span>
        </button>
      {/if}
      <div class="pop-sep"></div>
    {/if}

    <div class="pop-title">{isEn() ? "Export to Markdown (.md)" : "Экспорт в Markdown (.md)"}</div>
    <button class="menu-row accent-row" onclick={saveListMarkdown}>
      <span class="row-ico"><Icon name="download" size={14} /> {isEn() ? "Save list as .md..." : "Сохранить список в .md..."}</span>
    </button>
    <button class="menu-row" onclick={copyListMarkdown}>
      <span class="row-ico"><Icon name="copy" size={14} /> {isEn() ? "Copy list as Markdown" : "Копировать список как Markdown"}</span>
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
  .opts-pop {
    position: absolute;
    top: 38px;
    right: 12px;
    width: min(248px, calc(100vw - 16px));
    box-sizing: border-box;
    border-radius: 10px;
    padding: 8px;
    z-index: 45;
    background: var(--bg-overlay);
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
  }
  .mode-seg {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 4px;
    background: var(--bg-void);
    padding: 3px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
  }
  .seg-btn {
    padding: 5px 8px;
    border-radius: 6px;
    font-size: 12px;
    color: var(--ink-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
  }
  .row-ico {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }
  .seg-btn.active {
    background: var(--accent-soft);
    color: var(--accent-text);
    border: 1px solid var(--accent-border);
  }
  .pop-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px 0;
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
  .accent-row {
    color: var(--ink-primary);
  }
  .chk-ind {
    width: 16px;
    height: 16px;
    border-radius: 4px;
    border: 1px solid var(--border-default);
    display: grid;
    place-items: center;
    font-size: 11px;
  }
  .chk-ind.on {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
    color: var(--btn-primary-fg);
  }
</style>
