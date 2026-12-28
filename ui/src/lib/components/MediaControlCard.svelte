<script lang="ts">
  import { onDestroy } from "svelte";
  import {
    api,
    isTauriRuntime,
    type SystemMediaSessionDto,
    type SystemMediaSnapshotDto,
  } from "../api";
  import { isEn } from "../i18n.svelte";
  import { platform } from "../platform.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    active?: boolean;
  }

  let { active: isVisible = true }: Props = $props();

  let snapshot = $state<SystemMediaSnapshotDto>({ sessions: [] });
  let selectedAppId = $state<string | null>(null);
  let busy = $state(false);
  let seeking = $state(false);
  let seekDraft = $state(0);
  let snapshotReceivedAt = $state(Date.now());
  let clockNowMs = $state(Date.now());
  let pollTimer: ReturnType<typeof setInterval> | null = null;
  let tickTimer: ReturnType<typeof setInterval> | null = null;

  let sessions = $derived(snapshot.sessions ?? []);
  let activeIndex = $derived.by(() => {
    if (sessions.length === 0) return -1;
    if (selectedAppId) {
      const idx = sessions.findIndex((s) => s.app_id === selectedAppId);
      if (idx >= 0) return idx;
    }
    return 0;
  });
  let active: SystemMediaSessionDto | null = $derived(
    activeIndex >= 0 ? sessions[activeIndex] : null,
  );
  // BL-183: Primitive playing flag prevents reactive polling storm on every fresh snapshot object.
  let isMediaPlaying = $derived(active?.status === "playing");
  let mediaErrLogged = false;

  let autoPauseNoise = $derived(store.focus?.config?.pause_external_media_on_noise ?? false);
  let autoResumeBreak = $derived(store.focus?.config?.resume_external_media_on_break ?? false);

  function fmtTime(secs: number): string {
    const safe = Math.max(0, Math.floor(secs || 0));
    const m = Math.floor(safe / 60);
    const s = safe % 60;
    return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  }

  async function refresh() {
    if (!isTauriRuntime()) return;
    try {
      const snap = await api.getSystemMediaSnapshot();
      mediaErrLogged = false;
      if (snap && Array.isArray(snap.sessions)) {
        snapshot = snap;
        snapshotReceivedAt = Date.now();
        clockNowMs = snapshotReceivedAt;
        if (active && !seeking) {
          seekDraft = Math.round(active.position_secs || 0);
        }
      }
    } catch (err) {
      if (!mediaErrLogged) {
        mediaErrLogged = true;
        void api.logClientEvent("warn", "media_snapshot_poll", String(err));
      }
    }
  }

  async function sendMedia(action: "play" | "pause" | "toggle" | "next" | "previous" | "stop" | "seek", pos?: number) {
    if (!active || busy) return;
    busy = true;
    try {
      await api.controlSystemMedia(active.app_id, action, pos);
      setTimeout(() => void refresh(), 180);
    } finally {
      busy = false;
    }
  }

  function cycleSession(dir: -1 | 1) {
    if (sessions.length <= 1) return;
    const nextIdx = (activeIndex + dir + sessions.length) % sessions.length;
    selectedAppId = sessions[nextIdx].app_id;
  }

  async function toggleFocusMediaPref(field: "pause_external_media_on_noise" | "resume_external_media_on_break") {
    if (!store.focus) return;
    const nextCfg = {
      ...store.focus.config,
      [field]: !(store.focus.config[field] ?? false),
    };
    store.focus = await api.updateFocusConfig(nextCfg);
  }

  let docHidden = $state(typeof document !== "undefined" ? document.hidden : false);

  function stopTimers() {
    if (pollTimer) {
      clearInterval(pollTimer);
      pollTimer = null;
    }
    if (tickTimer) {
      clearInterval(tickTimer);
      tickTimer = null;
    }
  }

  function stopTickTimer() {
    if (tickTimer) {
      clearInterval(tickTimer);
      tickTimer = null;
    }
  }

  $effect(() => {
    if (typeof document === "undefined") return;
    const onVis = () => {
      docHidden = document.hidden;
    };
    document.addEventListener("visibilitychange", onVis);
    return () => document.removeEventListener("visibilitychange", onVis);
  });

  $effect(() => {
    if (!isVisible || docHidden) return;
    void refresh();
  });

  $effect(() => {
    const playingNow = isMediaPlaying;
    if (!isVisible || docHidden) {
      if (pollTimer) {
        clearInterval(pollTimer);
        pollTimer = null;
      }
      return;
    }
    if (pollTimer) clearInterval(pollTimer);
    const pollMs = playingNow ? 5000 : 12000;
    pollTimer = setInterval(() => {
      if (!document.hidden) void refresh();
    }, pollMs);
    return () => {
      if (pollTimer) {
        clearInterval(pollTimer);
        pollTimer = null;
      }
    };
  });

  $effect(() => {
    const playingNow = isMediaPlaying;
    if (!isVisible || docHidden || !playingNow || seeking) {
      stopTickTimer();
      return;
    }
    clockNowMs = Date.now();
    stopTickTimer();
    tickTimer = setInterval(() => {
      if (!document.hidden) clockNowMs = Date.now();
    }, 500);
    return () => stopTickTimer();
  });

  onDestroy(() => {
    stopTimers();
  });
</script>

{#if platform.caps.system_media_control}
<div class="media-card">
  <div class="media-head">
    <div class="media-source">
      <Icon name="headphones" size={13} color="var(--accent-text)" />
      <span class="src-name">{active ? active.app_label : (isEn() ? "System media" : "Системное медиа")}</span>
      {#if active?.status === "playing"}
        <span class="live-dot" title={isEn() ? "Playing" : "Воспроизводится"}></span>
      {/if}
    </div>
    <div class="media-switch">
      {#if sessions.length > 1}
        <button class="sw-btn" onclick={() => cycleSession(-1)} title={isEn() ? "Previous player" : "Предыдущий плеер"}>
          <Icon name="chevron-left" size={13} />
        </button>
        <span class="sw-cnt tabular">{activeIndex + 1}/{sessions.length}</span>
        <button class="sw-btn" onclick={() => cycleSession(1)} title={isEn() ? "Next player" : "Следующий плеер"}>
          <Icon name="chevron-right" size={13} />
        </button>
      {:else}
        <button class="sw-btn" onclick={() => void refresh()} title={isEn() ? "Refresh media sessions" : "Обновить медиа-сессии"}>
          <Icon name="refresh" size={12} />
        </button>
      {/if}
    </div>
  </div>

  {#if active}
    <div class="media-body">
      <div class="media-meta">
        <div class="m-title" title={active.title || (isEn() ? "Untitled" : "Без названия")}>{active.title || (isEn() ? "Untitled" : "Без названия")}</div>
        {#if active.artist}
          <div class="m-artist" title={active.artist}>{active.artist}</div>
        {/if}
        {#if active.album}
          <div class="m-album" title={active.album}>{active.album}</div>
        {/if}
      </div>
      {#if active.thumbnail_data_url}
        <img class="m-cover" src={active.thumbnail_data_url} alt={active.title || (isEn() ? "Cover art" : "Обложка")} />
      {:else}
        <div class="m-cover placeholder">
          <Icon name="headphones" size={20} color="var(--ink-muted)" />
        </div>
      {/if}
    </div>

    {#if active.duration_secs > 1}
      {@const maxDur = Math.max(1, Math.round(active.duration_secs))}
      {@const liveDelta = active.status === "playing" ? Math.max(0, (clockNowMs - snapshotReceivedAt) / 1000) * (active.playback_rate || 1) : 0}
      {@const livePos = Math.min(maxDur, Math.max(0, (active.position_secs || 0) + liveDelta))}
      {@const curPos = seeking ? seekDraft : Math.round(livePos)}
      <div class="media-timeline">
        <span class="t-lbl tabular">{fmtTime(curPos)}</span>
        <input
          type="range"
          min="0"
          max={maxDur}
          value={curPos}
          disabled={!active.can_seek}
          onmousedown={() => {
            seekDraft = Math.round(livePos);
            seeking = true;
          }}
          oninput={(e) => (seekDraft = Number((e.currentTarget as HTMLInputElement).value))}
          onchange={(e) => {
            const v = Number((e.currentTarget as HTMLInputElement).value);
            seeking = false;
            // Optimistic position update so slider does not snap back before next SMTC poll
            snapshot = {
              sessions: snapshot.sessions.map((s) =>
                s.app_id === active.app_id ? { ...s, position_secs: v } : s,
              ),
            };
            snapshotReceivedAt = Date.now();
            clockNowMs = snapshotReceivedAt;
            void sendMedia("seek", v);
          }}
        />
        <span class="t-lbl tabular">{fmtTime(maxDur)}</span>
      </div>
    {/if}

    <div class="media-controls">
      <button
        class="mc-btn"
        disabled={!active.can_previous || busy}
        onclick={() => void sendMedia("previous")}
        title={isEn() ? "Previous track" : "Предыдущий трек"}
      >
        <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor">
          <rect x="4" y="5" width="2.5" height="14" rx="1" />
          <polygon points="19,5 8.5,12 19,19" />
        </svg>
      </button>

      <button
        class="mc-btn play"
        disabled={(active.status === "playing" ? !active.can_pause : !active.can_play) || busy}
        onclick={() => void sendMedia("toggle")}
        title={active.status === "playing" ? (isEn() ? "Pause" : "Пауза") : (isEn() ? "Play" : "Воспроизвести")}
      >
        <Icon name={active.status === "playing" ? "pause" : "play"} size={16} />
      </button>

      <button
        class="mc-btn"
        disabled={!active.can_next || busy}
        onclick={() => void sendMedia("next")}
        title={isEn() ? "Next track" : "Следующий трек"}
      >
        <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor">
          <polygon points="5,5 15.5,12 5,19" />
          <rect x="17.5" y="5" width="2.5" height="14" rx="1" />
        </svg>
      </button>
    </div>
  {:else}
    <div class="media-empty">
      {isEn()
        ? "No active Windows media player (Yandex Music, Spotify, Chrome…)"
        : "Нет активного плеера Windows (Яндекс Музыка, Spotify, Chrome…)"}
    </div>
  {/if}

  <div class="media-prefs">
    <button
      type="button"
      class="mp-chip"
      class:on={autoPauseNoise}
      onclick={() => void toggleFocusMediaPref("pause_external_media_on_noise")}
      title={isEn() ? "Pause external music when pink noise is turned on" : "Ставить стороннюю музыку на паузу при включении розового шума"}
    >
      <span class="mp-dot"></span>
      <span>{isEn() ? "Pause on noise" : "Пауза при шуме"}</span>
    </button>
    <button
      type="button"
      class="mp-chip"
      class:on={autoResumeBreak}
      onclick={() => void toggleFocusMediaPref("resume_external_media_on_break")}
      title={isEn() ? "Resume paused music during breaks" : "Возобновлять поставленную на паузу музыку на перерыве"}
    >
      <span class="mp-dot"></span>
      <span>{isEn() ? "Resume on break" : "Возобн. на перерыве"}</span>
    </button>
  </div>
</div>
{/if}

<style>
  .media-card {
    width: 100%;
    max-width: 340px;
    margin-top: 12px;
    background: var(--bg-elevated, #121116);
    border: 1px solid var(--border-subtle, rgba(255, 255, 255, 0.08));
    border-radius: 12px;
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    box-sizing: border-box;
  }

  .media-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .media-source {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .src-name {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--ink-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .live-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--ok);
    box-shadow: none;
    flex-shrink: 0;
  }

  .media-switch {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .sw-btn {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    background: var(--bg-canvas, #070708);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
    display: grid;
    place-items: center;
  }

  .sw-btn:hover {
    color: var(--ink-primary);
    border-color: var(--accent-border);
  }

  .sw-cnt {
    font-size: 10.5px;
    color: var(--ink-muted);
    padding: 0 2px;
  }

  .media-body {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .media-meta {
    min-width: 0;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .m-title {
    font-size: 13px;
    font-weight: 700;
    color: var(--ink-primary, #ffffff);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .m-artist {
    font-size: 12px;
    color: var(--ink-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .m-album {
    font-size: 10.5px;
    color: var(--ink-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .m-cover {
    width: 46px;
    height: 46px;
    border-radius: 8px;
    object-fit: cover;
    flex-shrink: 0;
    border: 1px solid var(--border-subtle);
  }

  .m-cover.placeholder {
    background: var(--bg-canvas, #070708);
    display: grid;
    place-items: center;
  }

  .media-timeline {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .media-timeline input[type="range"] {
    flex: 1;
    accent-color: var(--accent-solid);
    height: 4px;
    cursor: pointer;
  }

  .media-timeline input[type="range"]:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .t-lbl {
    font-size: 10.5px;
    color: var(--ink-muted);
  }

  .media-controls {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 14px;
  }

  .mc-btn {
    width: 32px;
    height: 32px;
    border-radius: 8px;
    color: var(--ink-secondary);
    display: grid;
    place-items: center;
    transition: background 0.15s, color 0.15s;
  }

  .mc-btn:hover:not(:disabled) {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }

  .mc-btn.play {
    width: 36px;
    height: 36px;
    border-radius: 50%;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
  }

  .mc-btn.play:hover:not(:disabled) {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
    color: var(--btn-primary-fg);
  }

  .mc-btn:disabled {
    opacity: 0.35;
    cursor: default;
  }

  .media-empty {
    font-size: 11.5px;
    color: var(--ink-muted);
    padding: 6px 2px;
    line-height: 1.35;
  }

  .media-prefs {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding-top: 4px;
    border-top: 1px solid var(--border-subtle);
  }

  .mp-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 8px;
    border-radius: 99px;
    font-size: 10.5px;
    color: var(--ink-muted);
    background: var(--bg-canvas, #070708);
    border: 1px solid var(--border-subtle);
    transition: border-color 0.15s, color 0.15s, background 0.15s;
  }

  .mp-chip.on {
    color: var(--accent-text);
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }

  .mp-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
  }
</style>
