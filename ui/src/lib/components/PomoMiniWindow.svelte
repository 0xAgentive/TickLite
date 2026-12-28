<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { api, isTauriRuntime, type FocusSnapshot } from "../api";
  import { initDiagHandlers } from "../diag";
  import { t } from "../i18n.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  let unlistenTick: UnlistenFn | null = null;
  let unlistenItems: UnlistenFn | null = null;

  onMount(async () => {
    initDiagHandlers();
    store.applyTheme();
    await Promise.all([store.refreshAppPrefs(), store.refreshFocus()]);
    if (isTauriRuntime()) {
      unlistenTick = await listen<FocusSnapshot>("pomo:tick", (e) => {
        store.focus = e.payload;
      });
      unlistenItems = await listen<string>("items:changed", (e) => {
        if (e.payload === "prefs") {
          void store.refreshAppPrefs();
        }
      });
    }
  });

  onDestroy(() => {
    unlistenTick?.();
    unlistenItems?.();
  });

  function fmt(secs: number): string {
    const m = Math.floor(secs / 60);
    const s = secs % 60;
    return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  }
</script>

<div class="mini-wrap style-{store.focus?.config?.mini_style ?? 'orb'}">
  {#if store.focus}
    {@const f = store.focus}
    <div class="mini-left">
      <div class="mini-clock tabular">
        {f.mode === "stopwatch" ? fmt(f.elapsed_secs) : fmt(f.remaining_secs)}
      </div>
      <div class="mini-task">{f.linked_item_title ?? t("freeFocus")}</div>
      {#if (f.config.mini_style ?? "orb") === "bar" && f.target_secs > 0}
        <div class="mini-bar-track">
          <div class="mini-bar-fill" style="width: {Math.min(100, Math.round((f.elapsed_secs / f.target_secs) * 100))}%"></div>
        </div>
      {/if}
    </div>
    <div class="mini-btns">
      <button class="m-play" onclick={async () => (store.focus = await api.focusAction("toggle_pause"))}>
        <Icon name={f.running ? "pause" : "play"} size={14} />
      </button>
      <button class="m-reset" onclick={async () => (store.focus = await api.focusAction("reset"))}>
        <Icon name="refresh" size={14} />
      </button>
    </div>
  {/if}
</div>

<style>
  .mini-wrap {
    width: 100%;
    height: 100%;
    background: var(--bg-canvas);
    border: 1px solid var(--accent-border);
    padding: 10px 14px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .mini-left {
    min-width: 0;
  }
  .mini-clock {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    min-width: 88px;
    font-size: 28px;
    font-weight: 700;
    color: var(--ink-primary);
    line-height: 1.1;
  }
  .mini-task {
    font-size: 11px;
    color: var(--ink-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mini-btns {
    display: flex;
    gap: 6px;
  }
  .m-play {
    width: 34px;
    height: 34px;
    border-radius: 50%;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    display: grid;
    place-items: center;
  }
  .m-play:hover {
    background: var(--btn-primary-hover);
  }
  .m-reset {
    width: 28px;
    height: 34px;
    border-radius: 8px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    color: var(--ink-secondary);
    display: grid;
    place-items: center;
  }
  .mini-wrap.style-compact {
    padding: 6px 10px;
  }
  .mini-wrap.style-compact .mini-clock {
    font-size: 22px;
  }
  .mini-bar-track {
    margin-top: 4px;
    width: 100%;
    height: 4px;
    border-radius: 99px;
    background: var(--bg-elevated);
    overflow: hidden;
  }
  .mini-bar-fill {
    height: 100%;
    background: var(--rail-ring-fill);
    transition: width 0.3s linear;
  }
</style>
