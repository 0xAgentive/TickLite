<script lang="ts">
  import { onMount } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { api, isTauriRuntime } from "../api";
  import { isEn } from "../i18n.svelte";
  import { platform } from "../platform.svelte";
  import Icon from "./Icon.svelte";

  let maximized = $state(false);
  let showControls = $derived(isTauriRuntime() && platform.caps.is_desktop);
  let currentLabel = "main";

  async function refreshMaxState() {
    try {
      maximized = await api.isWindowMaximized(currentLabel);
    } catch {
      try {
        maximized = await getCurrentWindow().isMaximized();
      } catch (err) {
        void api.logClientEvent("error", "window_controls_state", String(err), { label: currentLabel });
      }
    }
  }

  onMount(() => {
    if (!isTauriRuntime() || !platform.caps.is_desktop) return;
    const win = getCurrentWindow();
    currentLabel = win.label || "main";
    void refreshMaxState();
    const unlistenPromise = win.onResized(() => {
      void refreshMaxState();
    });
    return () => {
      unlistenPromise.then((u) => u()).catch(() => {});
    };
  });

  async function minimize(e: MouseEvent) {
    e.stopPropagation();
    try {
      await api.windowControlAction(currentLabel, "minimize");
    } catch (err) {
      void api.logClientEvent("error", "window_controls_minimize", String(err), { label: currentLabel });
      try {
        await getCurrentWindow().minimize();
      } catch (err2) {
        void api.logClientEvent("error", "window_controls_minimize_fb", String(err2), { label: currentLabel });
      }
    }
  }

  async function toggleMax(e: MouseEvent) {
    e.stopPropagation();
    try {
      maximized = await api.windowControlAction(currentLabel, "toggle_maximize");
    } catch (err) {
      void api.logClientEvent("error", "window_controls_maximize", String(err), { label: currentLabel });
      try {
        const win = getCurrentWindow();
        await win.toggleMaximize();
        maximized = await win.isMaximized();
      } catch (err2) {
        void api.logClientEvent("error", "window_controls_maximize_fb", String(err2), { label: currentLabel });
      }
    }
  }

  async function closeWin(e: MouseEvent) {
    e.stopPropagation();
    try {
      await api.windowControlAction(currentLabel, "close");
    } catch (err) {
      void api.logClientEvent("error", "window_controls_close", String(err), { label: currentLabel });
      try {
        await getCurrentWindow().close();
      } catch (err2) {
        void api.logClientEvent("error", "window_controls_close_fb", String(err2), { label: currentLabel });
      }
    }
  }
</script>

{#if showControls}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    class="win-controls"
    role="group"
    aria-label={isEn() ? "Window controls" : "Управление окном"}
    onmousedown={(e) => e.stopPropagation()}
  >
    <button type="button" class="wc-btn" onmousedown={(e) => e.stopPropagation()} onclick={minimize} title={isEn() ? "Minimize" : "Свернуть"}>
      <svg width="10" height="10" viewBox="0 0 10 10" stroke="currentColor" stroke-width="1.3">
        <line x1="1" y1="5" x2="9" y2="5" />
      </svg>
    </button>
    <button
      type="button"
      class="wc-btn"
      onmousedown={(e) => e.stopPropagation()}
      onclick={toggleMax}
      title={maximized ? (isEn() ? "Restore" : "Восстановить") : (isEn() ? "Maximize" : "Развернуть")}
    >
      {#if maximized}
        <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1.2">
          <rect x="1.5" y="3" width="5.5" height="5.5" rx="0.5" />
          <path d="M3 3V1.5h5.5V7H7" />
        </svg>
      {:else}
        <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1.2">
          <rect x="1.5" y="1.5" width="7" height="7" rx="0.7" />
        </svg>
      {/if}
    </button>
    <button type="button" class="wc-btn close" onmousedown={(e) => e.stopPropagation()} onclick={closeWin} title={isEn() ? "Close to tray" : "Закрыть в трей"}>
      <Icon name="close" size={12} />
    </button>
  </div>
{/if}

<style>
  .win-controls {
    position: fixed;
    top: 0;
    right: 0;
    height: 32px;
    display: flex;
    align-items: stretch;
    z-index: 120;
    pointer-events: auto;
    -webkit-app-region: no-drag;
  }
  .wc-btn {
    width: 38px;
    height: 32px;
    display: grid;
    place-items: center;
    color: var(--ink-secondary);
    cursor: pointer;
    -webkit-app-region: no-drag;
    transition: background 0.1s, color 0.1s;
  }
  .wc-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .wc-btn.close:hover {
    background: var(--danger);
    color: #fff;
  }
</style>
