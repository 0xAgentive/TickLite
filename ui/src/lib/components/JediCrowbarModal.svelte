<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { api, isTauriRuntime, type JediTimerSnapshotDto } from "../api";
  import { isEn, t } from "../i18n.svelte";
  import { store } from "../store.svelte";

  const TOTAL_SEC = 90;
  let remaining = $state(TOTAL_SEC);
  let running = $state(false);
  let done = $state(false);
  let inputText = $state("");
  let captured = $state<string[]>([]);
  let busy = $state(false);
  let inputEl: HTMLInputElement | undefined = $state();
  let unlistenTick: UnlistenFn | null = null;
  let unlistenDone: UnlistenFn | null = null;
  let fallbackTimer: ReturnType<typeof setInterval> | null = null;
  let disposed = false;

  function resolveInboxUid(): string | undefined {
    const inbox = (store.sidebar?.lists ?? []).find(
      (l) => l.uid === "inbox" || l.uid.startsWith("inbox"),
    );
    return inbox?.uid ?? "inbox";
  }

  function clearFallback() {
    if (fallbackTimer) {
      clearInterval(fallbackTimer);
      fallbackTimer = null;
    }
  }

  function startFallbackCountdown() {
    clearFallback();
    fallbackTimer = setInterval(() => {
      remaining = Math.max(0, remaining - 1);
      if (remaining === 0) {
        running = false;
        done = true;
        clearFallback();
      }
    }, 1000);
  }

  async function startCrowbar() {
    done = false;
    remaining = TOTAL_SEC;
    running = true;
    clearFallback();
    if (isTauriRuntime()) {
      try {
        const snap = await api.startJediTimer("crowbar_90s", TOTAL_SEC, null, t("jediCrowbarBtn"));
        remaining = snap.remaining_secs;
        running = snap.running;
      } catch (err) {
        console.warn("[jedi] startJediTimer crowbar failed, using fallback:", err);
        startFallbackCountdown();
      }
    } else {
      startFallbackCountdown();
    }
    setTimeout(() => inputEl?.focus(), 30);
  }

  async function closeModal() {
    clearFallback();
    if (isTauriRuntime() && running) {
      running = false;
      try {
        await api.stopJediTimer();
      } catch {
        // ignore
      }
    }
    store.jediCrowbarOpen = false;
  }

  async function submitDump(e?: Event) {
    e?.preventDefault();
    const text = inputText.trim();
    if (!text || busy) return;
    busy = true;
    try {
      await api.quickAdd(text, {
        listUid: resolveInboxUid(),
        ignoreViewContext: true,
      });
      captured = [text, ...captured];
      inputText = "";
      await store.notifyMutated({ sync: true, invalidate: true, sidebar: true });
    } catch (err) {
      store.showToast(String(err));
    } finally {
      busy = false;
      setTimeout(() => inputEl?.focus(), 10);
    }
  }

  onMount(async () => {
    if (isTauriRuntime()) {
      const fnTick = await listen<JediTimerSnapshotDto>("jedi:timer_tick", (ev) => {
        if (ev.payload?.kind === "crowbar_90s") {
          remaining = ev.payload.remaining_secs;
          running = ev.payload.running;
        }
      });
      if (disposed) {
        fnTick();
        return;
      }
      unlistenTick = fnTick;
      const fnDone = await listen("jedi:timer_done", (ev) => {
        const p = ev.payload as { kind?: string } | null;
        if (p?.kind === "crowbar_90s") {
          remaining = 0;
          running = false;
          done = true;
        }
      });
      if (disposed) {
        fnDone();
        return;
      }
      unlistenDone = fnDone;
    }
    if (!disposed) {
      await startCrowbar();
    }
  });

  onDestroy(() => {
    disposed = true;
    clearFallback();
    if (isTauriRuntime() && running) {
      void api.stopJediTimer().catch(() => {});
    }
    unlistenTick?.();
    unlistenDone?.();
  });
</script>

<div
  class="jedi-modal-backdrop"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) void closeModal();
  }}
>
  <div class="jedi-crowbar-card" role="dialog" aria-modal="true" aria-label={t("jediCrowbarBtn")}>
    <div class="jc-head">
      <div>
        <div class="jc-title">🧠 {t("jediCrowbarBtn")}</div>
        <div class="jc-sub">
          {isEn()
            ? "Rewind the day backward: dump anything floating in memory into Inbox."
            : "Промотай день задом наперёд: скинь всё, что «царапает» голову, во Входящие."}
        </div>
      </div>
      <div class="jc-timer tabular" class:done>{String(Math.floor(remaining / 60)).padStart(2, "0")}:{String(remaining % 60).padStart(2, "0")}</div>
    </div>

    <form class="jc-form" onsubmit={(e) => void submitDump(e)}>
      <input
        bind:this={inputEl}
        bind:value={inputText}
        type="text"
        class="jc-input"
        placeholder={isEn() ? "Type thought & press Enter..." : "Напиши мысль и нажми Enter…"}
        onkeydown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            void closeModal();
          }
        }}
      />
      <button type="submit" class="btn primary sm" disabled={busy || !inputText.trim()}>
        {t("add")}
      </button>
    </form>

    {#if done}
      <div class="jc-done-banner">
        {isEn()
          ? `Time is up. Captured: ${captured.length}. Everything is safely in Inbox.`
          : `90 секунд вышли. Записано: ${captured.length}. Всё безопасно лежит во Входящих.`}
      </div>
    {/if}

    {#if captured.length > 0}
      <div class="jc-list">
        {#each captured as item, idx (`${idx}-${item}`)}
          <div class="jc-row">✓ {item}</div>
        {/each}
      </div>
    {/if}

    <div class="jc-foot">
      <button type="button" class="btn sm" onclick={() => void startCrowbar()}>
        {isEn() ? "Restart 90s" : "Ещё 90 сек"}
      </button>
      <button type="button" class="btn sm primary" onclick={() => void closeModal()}>
        {t("done")}
      </button>
    </div>
  </div>
</div>

<style>
  .jedi-modal-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(8, 8, 14, 0.62);
    backdrop-filter: blur(4px);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 1200;
    padding: 16px;
  }
  .jedi-crowbar-card {
    width: min(520px, 100%);
    background: var(--bg-elevated, var(--bg-surface));
    border: 1px solid var(--accent-border, var(--border-default));
    border-radius: 14px;
    padding: 18px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    box-shadow: 0 20px 50px rgba(0, 0, 0, 0.45);
  }
  .jc-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }
  .jc-title {
    font-size: var(--fs-md, 16px);
    font-weight: 700;
    color: var(--ink-primary);
  }
  .jc-sub {
    font-size: var(--fs-xs, 12px);
    color: var(--ink-muted);
    margin-top: 2px;
  }
  .jc-timer {
    font-size: 24px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
    min-width: 82px;
    text-align: center;
    color: var(--accent-text);
    background: var(--accent-soft, rgba(154, 124, 224, 0.14));
    border: 1px solid var(--accent-border, var(--border-default));
    border-radius: 10px;
    padding: 4px 12px;
    flex-shrink: 0;
  }
  .jc-timer.done {
    color: var(--ok, #22c55e);
    border-color: rgba(34, 197, 94, 0.45);
  }
  .jc-form {
    display: flex;
    gap: 8px;
  }
  .jc-input {
    flex: 1;
    min-width: 0;
    padding: 9px 12px;
    border-radius: 8px;
    border: 1px solid var(--border-default);
    background: var(--bg-void, var(--bg-surface));
    color: var(--ink-primary);
    font-size: var(--fs-sm, 13px);
  }
  .jc-done-banner {
    font-size: var(--fs-xs, 12px);
    color: var(--ok, #22c55e);
    background: rgba(34, 197, 94, 0.1);
    border: 1px solid rgba(34, 197, 94, 0.35);
    border-radius: 8px;
    padding: 8px 10px;
  }
  .jc-list {
    max-height: 180px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px 8px;
    background: var(--bg-void, rgba(0, 0, 0, 0.2));
    border-radius: 8px;
    border: 1px solid var(--border-default);
  }
  .jc-row {
    font-size: var(--fs-xs, 12px);
    color: var(--ink-secondary);
  }
  .jc-foot {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  .btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 6px 12px;
    border-radius: 8px;
    border: 1px solid var(--border-default);
    background: var(--bg-interactive);
    color: var(--ink-primary);
    font-size: var(--fs-sm, 13px);
    font-weight: 500;
    cursor: pointer;
    transition: background 0.14s ease, border-color 0.14s ease;
  }
  .btn:hover:not(:disabled) {
    background: var(--bg-hover);
    border-color: var(--border-strong, var(--accent-border));
  }
  .btn:disabled {
    opacity: 0.48;
    cursor: not-allowed;
  }
  .btn.sm {
    padding: 5px 10px;
    font-size: var(--fs-xs, 12px);
  }
  .btn.primary {
    background: var(--btn-primary-bg, var(--accent-soft));
    border-color: var(--btn-primary-border, var(--accent-border));
    color: var(--btn-primary-fg, #fff);
  }
  .btn.primary:hover:not(:disabled) {
    filter: brightness(1.08);
  }
</style>
