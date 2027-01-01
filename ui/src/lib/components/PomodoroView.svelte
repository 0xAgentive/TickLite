<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { api, isTauriRuntime, type FocusLogEntryDto, type ItemSummaryDto, type JediTimerSnapshotDto, type PendingPomodoroSummaryDto, type SearchResultItem } from "../api";
  import { formatDateByPrefs, formatDurationHM, formatTimeByPrefs, localDateTimeInput } from "../dateFormat";
  import { popoverScope } from "../popover.svelte";
  import { pinkNoise } from "../pinkNoise.svelte";
  import { isEn, localeCode, t } from "../i18n.svelte";
  import { RELAX_STEPS_EN, RELAX_STEPS_RU } from "../jedi";
  import { platform } from "../platform.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";
  import MediaControlCard from "./MediaControlCard.svelte";

  interface Props {
    active?: boolean;
  }

  let { active = true }: Props = $props();

  let menuOpen = $state(false);
  let pickerOpen = $state(false);
  let pickerQuery = $state("");
  let allOpenPickerTasks = $state<ItemSummaryDto[]>([]);
  let ftsPickerTasks = $state<SearchResultItem[]>([]);
  let pickerLoading = $state(false);
  let pickerFtsTimer: ReturnType<typeof setTimeout> | undefined;
  let pickerFtsSeq = 0;

  async function loadAllOpenPickerTasks() {
    pickerLoading = true;
    try {
      const rows = await api.querySmartView({ kind: "all_open" }, 500, 0, { includeCompleted: false });
      allOpenPickerTasks = rows.filter((it) => it.status === "open" && it.kind !== "note");
    } catch {
      // ignore — fallback to store.items
    } finally {
      pickerLoading = false;
    }
  }

  $effect(() => {
    const q = pickerQuery.trim();
    const isOpen = pickerOpen;
    const seq = ++pickerFtsSeq;
    clearTimeout(pickerFtsTimer);
    if (!isOpen || q.length < 2) {
      ftsPickerTasks = [];
      return;
    }
    pickerFtsTimer = setTimeout(async () => {
      try {
        if (seq !== pickerFtsSeq || !pickerOpen) return;
        const res = await api.searchFts(q, false, 40);
        if (seq !== pickerFtsSeq || !pickerOpen) return;
        ftsPickerTasks = (res.items ?? []).filter((it) => it.status === "open" && it.kind !== "note");
      } catch {
        if (seq === pickerFtsSeq) ftsPickerTasks = [];
      }
    }, 180);
    return () => {
      clearTimeout(pickerFtsTimer);
    };
  });
  let statsOpen = $state(false);
  let addModalOpen = $state(false);
  let noiseSaveTimer: ReturnType<typeof setTimeout> | undefined;

  function readLsBool(key: string, fallback: boolean): boolean {
    try {
      const v = typeof localStorage !== "undefined" ? localStorage.getItem(key) : null;
      if (v === "1") return true;
      if (v === "0") return false;
    } catch {
      // ignore storage errors
    }
    return fallback;
  }

  function readLsNum(key: string, fallback: number, min: number, max: number): number {
    try {
      const raw = typeof localStorage !== "undefined" ? localStorage.getItem(key) : null;
      const n = raw ? Number(raw) : NaN;
      if (Number.isFinite(n)) return Math.min(max, Math.max(min, n));
    } catch {
      // ignore storage errors
    }
    return fallback;
  }

  let rightCollapsed = $state(readLsBool("ticklite.pomo.rightCollapsed", false));
  let rightPaneWidth = $state(readLsNum("ticklite.pomo.rightWidth", 340, 240, 560));
  let resizingSplit = $state(false);
  let splitStartX = 0;
  let splitStartW = 340;
  let splitRootEl: HTMLElement | undefined = $state();

  function toggleRightCollapsed() {
    rightCollapsed = !rightCollapsed;
    try {
      localStorage.setItem("ticklite.pomo.rightCollapsed", rightCollapsed ? "1" : "0");
    } catch {
      // ignore
    }
  }

  function startSplitResize(e: PointerEvent) {
    e.preventDefault();
    resizingSplit = true;
    splitStartX = e.clientX;
    splitStartW = rightPaneWidth;
    (e.currentTarget as HTMLElement | null)?.setPointerCapture?.(e.pointerId);
  }

  function onSplitMove(e: PointerEvent) {
    if (!resizingSplit) return;
    const dx = splitStartX - e.clientX;
    const maxW = Math.max(280, Math.min(560, (splitRootEl?.clientWidth ?? 900) - 280));
    rightPaneWidth = Math.round(Math.min(maxW, Math.max(240, splitStartW + dx)));
  }

  function onSplitUp() {
    if (!resizingSplit) return;
    resizingSplit = false;
    try {
      localStorage.setItem("ticklite.pomo.rightWidth", String(rightPaneWidth));
    } catch {
      // ignore
    }
  }

  let pickerTasks = $derived.by(() => {
    const q = pickerQuery.trim().toLowerCase();
    const byUid = new Map<string, { uid: string; title: string; list_uid: string; list_name?: string | null; due_at?: string | null }>();
    for (const src of [allOpenPickerTasks, store.items]) {
      for (const it of src) {
        if (it.status === "open" && it.kind !== "note" && !byUid.has(it.uid)) {
          byUid.set(it.uid, {
            uid: it.uid,
            title: it.title,
            list_uid: it.list_uid,
            list_name: it.list_name,
            due_at: it.due_at,
          });
        }
      }
    }
    for (const hit of ftsPickerTasks) {
      if (hit.status === "open" && hit.kind !== "note" && !byUid.has(hit.uid)) {
        byUid.set(hit.uid, {
          uid: hit.uid,
          title: hit.title,
          list_uid: hit.list_uid,
          list_name: hit.list_name,
          due_at: hit.due_at,
        });
      }
    }
    const base = Array.from(byUid.values());
    const filtered = q
      ? base.filter((it) => {
          const titleMatch = it.title.toLowerCase().includes(q);
          const listMatch = (it.list_name ?? "").toLowerCase().includes(q);
          const ftsHit = ftsPickerTasks.some((f) => f.uid === it.uid);
          return titleMatch || listMatch || ftsHit;
        })
      : base;
    return filtered.slice(0, 50);
  });

  function listColorFor(uid: string): string {
    return store.sidebar?.lists.find((l) => l.uid === uid)?.color || "var(--accent)";
  }

  async function togglePinkNoiseAuto() {
    if (!store.focus) return;
    const nextCfg = {
      ...store.focus.config,
      pink_noise_auto: !(store.focus.config.pink_noise_auto ?? false),
    };
    store.focus = await api.updateFocusConfig(nextCfg);
    await store.notifyMutated({ sync: true, invalidate: true, focus: true });
  }

  function handlePinkNoiseVolume(e: Event) {
    const val = Number((e.currentTarget as HTMLInputElement).value);
    pinkNoise.setVolume(val);
    if (!store.focus) return;
    const nextCfg = { ...store.focus.config, pink_noise_volume: val };
    clearTimeout(noiseSaveTimer);
    noiseSaveTimer = setTimeout(async () => {
      store.focus = await api.updateFocusConfig(nextCfg);
      await store.notifyMutated({ sync: true, invalidate: true, focus: true });
    }, 300);
  }
  let fullscreen = $state(false);
  let modeTab = $state<"pomo" | "stopwatch" | "reset">("pomo");
  let stopConfirmOpen = $state(false);
  let jediEnabled = $derived((store.appPrefs.jedi_mode ?? "off") !== "off");
  let pendingSummary = $state<PendingPomodoroSummaryDto | null>(null);
  let nextMeetingHint = $state<{ title: string; minsAway: number; recMins: 12 | 15 | 20 } | null>(null);
  let auxTimer = $state<JediTimerSnapshotDto | null>(null);
  let breathCount = $state(0);
  let relaxIdx = $state(0);
  let relaxAuto = $state(false);
  let relaxAutoHandle: ReturnType<typeof setInterval> | null = null;
  let subjRunning = $state(false);
  let subjStartedAt = $state(0);
  let subjResultSec = $state<number | null>(null);
  let unlistenJediTick: UnlistenFn | null = null;
  let unlistenJediDone: UnlistenFn | null = null;
  let unlistenPomoDone: UnlistenFn | null = null;
  let jediPomoDisposed = false;
  let relaxSteps = $derived(isEn() ? RELAX_STEPS_EN : RELAX_STEPS_RU);

  $effect(() => {
    const tgt = store.jediPomoTargetTab;
    if (tgt) {
      modeTab = tgt;
      store.jediPomoTargetTab = null;
    }
  });

  $effect(() => {
    if (relaxAuto && modeTab === "reset") {
      if (!relaxAutoHandle) {
        relaxAutoHandle = setInterval(() => {
          relaxIdx = (relaxIdx + 1) % relaxSteps.length;
        }, 30_000);
      }
    } else if (relaxAutoHandle) {
      clearInterval(relaxAutoHandle);
      relaxAutoHandle = null;
    }
  });

  async function refreshNextMeetingHint() {
    if (!jediEnabled) {
      nextMeetingHint = null;
      return;
    }
    try {
      const nowMs = Date.now();
      const endMs = nowMs + 45 * 60_000;
      const [items, ext] = await Promise.all([
        api.queryCalendarRange(nowMs, endMs, false),
        api.listExternalCalendarEvents(nowMs, endMs),
      ]);
      const candidates: Array<{ title: string; startMs: number }> = [];
      for (const it of items) {
        if (it.status !== "open" || it.kind === "note" || it.all_day) continue;
        const raw = it.start_at || it.due_at;
        if (!raw) continue;
        const ms = Date.parse(raw);
        if (!Number.isNaN(ms) && ms > nowMs && ms <= endMs) candidates.push({ title: it.title, startMs: ms });
      }
      for (const ev of ext) {
        if (ev.all_day || !ev.start_at) continue;
        const ms = Date.parse(ev.start_at);
        if (!Number.isNaN(ms) && ms > nowMs && ms <= endMs) candidates.push({ title: ev.title, startMs: ms });
      }
      candidates.sort((a, b) => a.startMs - b.startMs);
      const first = candidates[0];
      if (!first) {
        nextMeetingHint = null;
        return;
      }
      const minsAway = Math.round((first.startMs - nowMs) / 60_000);
      if (minsAway >= 12 && minsAway <= 30) {
        const recMins: 12 | 15 | 20 = minsAway >= 23 ? 20 : minsAway >= 17 ? 15 : 12;
        nextMeetingHint = { title: first.title, minsAway, recMins };
      } else {
        nextMeetingHint = null;
      }
    } catch {
      nextMeetingHint = null;
    }
  }

  async function hydrateJediPomoState() {
    if (!isTauriRuntime()) return;
    try {
      const [pSum, tSnap] = await Promise.all([
        api.getPendingPomodoroSummary(),
        api.getJediTimer(),
      ]);
      if (pSum && (pSum.kind === "pomo_focus" || pSum.kind === "brake_15m" || pSum.kind === "silence_2m" || pSum.kind === "silence_4m")) {
        pendingSummary = pSum;
      }
      if (tSnap && tSnap.running && (tSnap.kind === "brake_15m" || tSnap.kind === "silence_2m" || tSnap.kind === "silence_4m")) {
        auxTimer = tSnap;
      }
    } catch {
      // ignore
    }
  }

  let meetingHintInterval: ReturnType<typeof setInterval> | null = null;

  onMount(() => {
    void hydrateJediPomoState();
    void refreshNextMeetingHint();
    meetingHintInterval = setInterval(() => {
      if (active && jediEnabled) void refreshNextMeetingHint();
    }, 60_000);
    if (isTauriRuntime()) {
      void listen<JediTimerSnapshotDto>("jedi:timer_tick", (ev) => {
        const s = ev.payload;
        if (s && (s.kind === "brake_15m" || s.kind === "silence_2m" || s.kind === "silence_4m")) {
          auxTimer = s.running ? s : null;
        }
      }).then((fn) => {
        if (jediPomoDisposed) fn();
        else unlistenJediTick = fn;
      });
      void listen<PendingPomodoroSummaryDto>("jedi:timer_done", (ev) => {
        const s = ev.payload;
        if (s && (s.kind === "brake_15m" || s.kind === "silence_2m" || s.kind === "silence_4m")) {
          auxTimer = null;
          pendingSummary = s;
        }
      }).then((fn) => {
        if (jediPomoDisposed) fn();
        else unlistenJediDone = fn;
      });
      void listen<PendingPomodoroSummaryDto>("pomo:completed", () => {
        void api.getPendingPomodoroSummary().then((s) => {
          if (s) pendingSummary = s;
        }).catch(() => {});
      }).then((fn) => {
        if (jediPomoDisposed) fn();
        else unlistenPomoDone = fn;
      });
    }
  });

  onDestroy(() => {
    jediPomoDisposed = true;
    clearTimeout(pickerFtsTimer);
    if (meetingHintInterval) clearInterval(meetingHintInterval);
    if (relaxAutoHandle) clearInterval(relaxAutoHandle);
    unlistenJediTick?.();
    unlistenJediDone?.();
    unlistenPomoDone?.();
  });

  $effect(() => {
    if (active && jediEnabled) {
      void refreshNextMeetingHint();
      void hydrateJediPomoState();
    }
    if (active && store.focus?.config?.sync_across_devices && store.syncConfigured) {
      void store.runSyncNow(false);
    }
  });

  async function setPomoDurationMins(mins: number) {
    if (!store.focus) return;
    store.focus = await api.updateFocusConfig({ ...store.focus.config, pomo_minutes: mins });
  }

  async function dismissPendingSum() {
    pendingSummary = null;
    try {
      await api.dismissPendingPomodoroSummary();
    } catch {
      // ignore
    }
  }

  async function startAux(kind: "brake_15m" | "silence_2m" | "silence_4m" | "review_5m", secs: number, label: string) {
    breathCount = 0;
    try {
      auxTimer = await api.startJediTimer(kind, secs, null, label);
    } catch (err) {
      store.showToast(String(err));
    }
  }

  async function stopAux() {
    try {
      await api.stopJediTimer();
    } catch {
      // ignore
    }
    auxTimer = null;
  }

  async function toggleSubjMinute() {
    if (!subjRunning) {
      subjStartedAt = performance.now();
      subjRunning = true;
      subjResultSec = null;
      return;
    }
    const elapsed = Math.round(((performance.now() - subjStartedAt) / 1000) * 10) / 10;
    subjRunning = false;
    subjResultSec = elapsed;
    try {
      const cur = await api.getJediReflection(store.todayKey);
      await api.saveJediReflection({ ...cur, day_key: store.todayKey, subjective_minute_sec: elapsed });
      await store.refreshJediState();
    } catch (err) {
      console.warn("[jedi] save subjective_minute_sec failed:", err);
    }
  }

  $effect(() => {
    const fm = store.focus?.mode;
    if (!jediEnabled && modeTab === "reset") {
      modeTab = fm === "stopwatch" ? "stopwatch" : "pomo";
      return;
    }
    if (modeTab === "reset") return;
    if (fm === "stopwatch") modeTab = "stopwatch";
    else if (fm) modeTab = "pomo";
  });

  $effect(() => {
    if (!pickerOpen && !addModalOpen && !fullscreen && !menuOpen) return;
    return store.pushBackHandler(() => {
      if (pickerOpen) {
        pickerOpen = false;
        return true;
      }
      if (addModalOpen) {
        addModalOpen = false;
        return true;
      }
      if (menuOpen) {
        menuOpen = false;
        return true;
      }
      if (fullscreen) {
        fullscreen = false;
        return true;
      }
      return false;
    });
  });

  function openManualLogModal() {
    manualStart = localDateTimeInput(new Date(Date.now() - 25 * 60_000));
    manualEnd = localDateTimeInput(new Date());
    addModalOpen = true;
  }

  let manualTaskUid = $state<string | null>(null);
  let manualStart = $state(localDateTimeInput(new Date(Date.now() - 25 * 60_000)));
  let manualEnd = $state(localDateTimeInput(new Date()));

  function formatClock(secs: number): string {
    const m = Math.floor(secs / 60);
    const s = secs % 60;
    return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  }

  function formatHoursMins(totalMins: number): string {
    const h = Math.floor(totalMins / 60);
    const m = totalMins % 60;
    const hs = localeCode() === "en-US" ? "h" : "ч";
    const ms = localeCode() === "en-US" ? "m" : "м";
    return `${h}${hs} ${m}${ms}`;
  }

  async function act(action: string, uid?: string, title?: string, deltaSecs?: number) {
    store.focus = await api.focusAction(action, uid, title, deltaSecs);
    await store.notifyMutated({ sync: true, invalidate: true, focus: true });
  }

  let pendingModeSwitch = $state<"pomo" | "stopwatch" | null>(null);

  function switchMode(m: "pomo" | "stopwatch" | "reset") {
    if (m === "reset") {
      modeTab = m;
      return;
    }
    const f = store.focus;
    const isTargetStopwatch = m === "stopwatch";
    const currentlyStopwatch = f?.mode === "stopwatch";
    if (f && isTargetStopwatch !== currentlyStopwatch && (f.phase === "focus" || f.phase === "stopwatch") && f.elapsed_secs > 0) {
      pendingModeSwitch = m;
      stopConfirmOpen = true;
      return;
    }
    modeTab = m;
    if (m === "stopwatch" && store.focus?.mode !== "stopwatch") {
      void act("set_mode", undefined, "stopwatch");
    } else if (m === "pomo" && store.focus?.mode === "stopwatch") {
      void act("set_mode", undefined, "pomodoro");
    }
  }

  function requestStopSeries() {
    const f = store.focus;
    if (!f) return;
    pendingModeSwitch = null;
    if (f.elapsed_secs > 0) {
      stopConfirmOpen = true;
    } else {
      void act("stop_discard");
    }
  }

  let ringProgress = $derived.by(() => {
    const f = store.focus;
    if (!f || f.target_secs <= 0) return 0;
    return Math.min(1, Math.max(0, f.elapsed_secs / f.target_secs));
  });

  let groupedLog = $derived.by(() => {
    const map = new Map<string, FocusLogEntryDto[]>();
    for (const entry of store.focusLog) {
      const d = new Date(entry.started_at);
      const label = Number.isNaN(d.getTime())
        ? entry.started_at.slice(0, 10)
        : formatDateByPrefs(d, store.appPrefs.date_time, true);
      const arr = map.get(label) ?? [];
      arr.push(entry);
      map.set(label, arr);
    }
    return Array.from(map.entries());
  });

  function timeRange(st: string, en: string): string {
    const fmt = (s: string) => {
      const d = new Date(s);
      return Number.isNaN(d.getTime()) ? s.slice(11, 16) : formatTimeByPrefs(d, store.appPrefs.date_time);
    };
    return `${fmt(st)} - ${fmt(en)}`;
  }

  async function submitManualLog(e: Event) {
    e.preventDefault();
    const st = new Date(manualStart);
    const en = new Date(manualEnd);
    if (Number.isNaN(st.getTime()) || Number.isNaN(en.getTime()) || en <= st) {
      store.showToast(isEn() ? "Check start and end times" : "Проверьте время начала и окончания");
      return;
    }
    await api.addManualFocusRecord(manualTaskUid, st.toISOString(), en.toISOString(), "pomo");
    addModalOpen = false;
    await store.notifyMutated({ sync: true, invalidate: true, focus: true });
  }
</script>

<svelte:window
  onpointermove={onSplitMove}
  onpointerup={onSplitUp}
  onpointercancel={onSplitUp}
  onkeydown={(e) => {
    if (!active) return;
    const tgt = e.target as HTMLElement | null;
    const isInput = tgt && (tgt.tagName === "INPUT" || tgt.tagName === "TEXTAREA" || tgt.isContentEditable);
    if (pendingSummary && e.key === "Escape") {
      void dismissPendingSum();
      return;
    }
    if (modeTab === "reset" && subjRunning && (e.code === "Space" || e.key === " ") && !isInput) {
      e.preventDefault();
      void toggleSubjMinute();
      return;
    }
    if (fullscreen || platform.caps.is_mobile) return;
    if ((e.ctrlKey || e.metaKey) && (e.key === "\\" || e.code === "Backslash")) {
      if (isInput) return;
      e.preventDefault();
      toggleRightCollapsed();
    }
  }}
/>

<section class="focus-split" class:fullscreen class:right-collapsed={rightCollapsed} class:resizing-split={resizingSplit} bind:this={splitRootEl}>
  {#if store.focus}
    {@const f = store.focus}
    <div class="left-timer" class:has-summary={Boolean(pendingSummary)}>
      <div class="left-top" class:pad-wc={(fullscreen || rightCollapsed) && isTauriRuntime() && platform.caps.is_desktop} data-tauri-drag-region>
        <button
          type="button"
          class="mobile-menu-btn"
          onclick={() => (store.mobileDrawerOpen = !store.mobileDrawerOpen)}
          aria-label={t("openMenu")}
        >
          <Icon name="menu" size={20} />
        </button>
        <div class="seg">
          <button class:active={modeTab === "pomo"} onclick={() => switchMode("pomo")}>{t("pomoShort")}</button>
          <button class:active={modeTab === "stopwatch"} onclick={() => switchMode("stopwatch")}>{t("stopwatch")}</button>
          {#if jediEnabled}
            <button class:active={modeTab === "reset"} onclick={() => switchMode("reset")}>{t("jediResetTab")}</button>
          {/if}
        </div>
        <div
          class="left-actions"
          role="presentation"
          use:popoverScope={{ id: "pomo-menu", open: menuOpen, close: () => (menuOpen = false) }}
          onclick={(e) => e.stopPropagation()}
        >
          <button
            class="icon-btn"
            class:active={store.aiPanelOpen}
            aria-pressed={store.aiPanelOpen}
            onclick={() => {
              if (store.aiPanelOpen) {
                store.aiPanelOpen = false;
                return;
              }
              store.openAiPanel("pomodoro", null, isEn() ? "Pomodoro & Focus" : "Pomodoro и фокус");
            }}
            title={isEn() ? "AI focus assistant" : "AI-ассистент по фокусу"}
          >
            <Icon name="sparkles" size={16} />
          </button>
          <button class="icon-btn" onclick={openManualLogModal} title={isEn() ? "Add focus record" : "Добавить запись фокуса"}>
            <Icon name="plus" size={16} />
          </button>
          <button class="icon-btn" onclick={() => (menuOpen = !menuOpen)} title={isEn() ? "Focus modes & settings" : "Режимы и настройки фокуса"}>
            <Icon name="more-horizontal" size={16} />
          </button>
          {#if menuOpen}
            <div class="focus-menu hairline-panel">
              <button onclick={() => { fullscreen = !fullscreen; menuOpen = false; }}>
                <Icon name={fullscreen ? "minimize" : "maximize"} size={14} />
                <span>{fullscreen ? (isEn() ? "Exit fullscreen" : "Выйти из полноэкранного режима") : (isEn() ? "Fullscreen mode" : "Полноэкранный режим")}</span>
              </button>
              {#if !platform.caps.is_mobile && platform.caps.multi_window}
              <button onclick={() => { menuOpen = false; api.openPopoutWindow("pomo-mini", "timer", isEn() ? "TickLite Mini Timer" : "TickLite Мини-таймер", true); }}>
                <Icon name="external-link" size={14} />
                <span>{isEn() ? "Mini timer (always on top)" : "Мини-режим (поверх окон)"}</span>
              </button>
              {/if}
              <button onclick={() => { menuOpen = false; store.activeTab = "statistics"; }}>
                <Icon name="bar-chart" size={14} />
                <span>{isEn() ? "Open Statistics & Reports" : "Открыть Статистику и отчёты"}</span>
              </button>
              <button onclick={() => { statsOpen = !statsOpen; menuOpen = false; }}>
                <Icon name="sliders" size={14} />
                <span>{isEn() ? "Today progress summary" : "Краткий прогресс дня"}</span>
              </button>
              <button onclick={() => { menuOpen = false; store.focusSettingsOpen = true; }}>
                <Icon name="settings" size={14} />
                <span>{isEn() ? "Focus settings" : "Настройки фокусировки внимания"}</span>
              </button>
            </div>
          {/if}
        </div>
      </div>

      {#if pendingSummary}
        <div class="jedi-pomo-sum-card">
          <div class="jps-head">
            <strong>{pendingSummary.kind === "pomo_focus" ? `🍅 ${t("jediPomoSummaryTitle")}` : `✓ ${pendingSummary.item_title || t("done")}`}</strong>
            <button type="button" class="jps-x" onclick={() => void dismissPendingSum()}>×</button>
          </div>
          {#if pendingSummary.kind === "pomo_focus"}
            <div class="jps-sub">{pendingSummary.item_title || t("freeFocus")} · {Math.round(pendingSummary.duration_secs / 60)}{t("focusMinutesShort")}</div>
            <div class="jps-btns">
              {#if pendingSummary.item_uid}
                <button
                  type="button"
                  class="sec-pill"
                  onclick={async () => {
                    if (pendingSummary?.item_uid) await store.toggleComplete(pendingSummary.item_uid);
                    await dismissPendingSum();
                  }}
                >✅ {isEn() ? "Done" : "Выполнена"}</button>
                <button
                  type="button"
                  class="sec-pill"
                  onclick={async () => {
                    const uid = pendingSummary?.item_uid;
                    await dismissPendingSum();
                    if (uid) {
                      store.activeTab = "tasks";
                      await store.selectItem(uid);
                    }
                  }}
                >➡️ {isEn() ? "Next step" : "Следующий шаг"}</button>
              {/if}
              <button
                type="button"
                class="sec-pill"
                onclick={async () => {
                  const uid = pendingSummary?.item_uid ?? undefined;
                  const title = pendingSummary?.item_title ?? undefined;
                  await dismissPendingSum();
                  await act("start_focus", uid, title);
                }}
              >🍅 {isEn() ? "Another pomo" : "Ещё помидор"}</button>
            </div>
          {/if}
        </div>
      {/if}

      {#if modeTab === "reset"}
        <div class="jedi-aux-pane">
          <div class="jedi-aux-card">
            <strong>⏱️ {isEn() ? "Tension Check (1 min)" : "Проверка напряжения (1 мин)"}</strong>
            <div style="font-size:12px;color:var(--ink-muted);line-height:1.4;">
              {isEn()
                ? "When to use: before trusting urgency or starting heavy work. Press Start, close your eyes, and stop when it feels like 60s."
                : "Когда использовать: перед тем как доверять ощущению «срочности». Нажмите «Старт», закройте глаза и нажмите «Стоп» по ощущению 60 секунд."}
            </div>
            <div class="jedi-aux-row">
              <button type="button" class="sec-pill" onclick={() => void toggleSubjMinute()}>
                {subjRunning ? (isEn() ? "Stop" : "Стоп") : t("start")}
              </button>
              {#if subjResultSec !== null}
                <span class="tabular" style="font-size:18px;font-weight:700;">{subjResultSec.toFixed(1)} {isEn() ? "s" : "с"}</span>
                <span style="font-size:11.5px;color:var(--ink-secondary);">
                  {#if subjResultSec < 50}
                    {isEn() ? "High tempo — try 2 min of silence first." : "Высокий темп — лучше начать с 2 мин тишины."}
                  {:else if subjResultSec < 60}
                    {isEn() ? "Slightly brisk, close to calm." : "Чуть быстрее спокойного темпа."}
                  {:else}
                    {isEn() ? "Calm, grounded pace." : "Спокойный, ровный темп."}
                  {/if}
                </span>
              {/if}
            </div>
          </div>

          <div class="jedi-aux-card silence-card">
            <strong>🧘 {isEn() ? "Short Silence (2 / 4 min)" : "Короткая тишина (2 / 4 мин)"}</strong>
            <div style="font-size:12px;color:var(--ink-muted);line-height:1.4;">
              {isEn()
                ? "When to use: mental noise or hopping between tabs. Sit quietly and count exhales."
                : "Когда использовать: шум в голове или метание между вкладками. Посидите спокойно, считая выдохи."}
            </div>
            <div class="jedi-aux-row">
              {#if auxTimer && (auxTimer.kind === "silence_2m" || auxTimer.kind === "silence_4m")}
                <span class="jedi-aux-clock tabular">{formatClock(auxTimer.remaining_secs)}</span>
                <button type="button" class="sec-pill" onclick={() => void stopAux()}>{t("cancel")}</button>
              {:else}
                <button type="button" class="sec-pill" onclick={() => void startAux("silence_2m", 120, isEn() ? "Short silence 2m" : "Короткая тишина 2м")}>2м</button>
                <button type="button" class="sec-pill" onclick={() => void startAux("silence_4m", 240, isEn() ? "Short silence 4m" : "Короткая тишина 4м")}>4м</button>
              {/if}
            </div>
          </div>

          <div class="jedi-aux-card">
            <div style="display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap;">
              <strong>🌬️ {isEn() ? "Release Fatigue (5 min + noise)" : "Снять усталость (5 мин + фоновый шум)"} ({relaxIdx + 1}/8)</strong>
              <label style="font-size:11px;display:inline-flex;align-items:center;gap:4px;color:var(--ink-secondary);">
                <input type="checkbox" bind:checked={relaxAuto} /> {isEn() ? "Auto 30s" : "Авто 30с"}
              </label>
            </div>
            <div style="font-size:12px;color:var(--ink-muted);line-height:1.4;">
              {isEn()
                ? "When to use: midday heaviness, tension in shoulders/jaw, or anxiety."
                : "Когда использовать: тяжесть днём, зажатость в плечах и челюсти или тревога."}
            </div>
            <p class="relax-step-txt">{relaxSteps[relaxIdx]}</p>
            <div class="jedi-aux-row">
              <button type="button" class="sec-pill" onclick={() => (relaxIdx = (relaxIdx - 1 + relaxSteps.length) % relaxSteps.length)}>←</button>
              <button type="button" class="sec-pill" onclick={() => (relaxIdx = (relaxIdx + 1) % relaxSteps.length)}>→</button>
              <button type="button" class="sec-pill" onclick={() => void pinkNoise.toggleManual(f.config.pink_noise_volume ?? 45)}>
                {pinkNoise.playing ? "⏸" : "▶"} {t("pinkNoise")}
              </button>
              {#if auxTimer && auxTimer.kind === "review_5m"}
                <span class="jedi-aux-clock tabular">{formatClock(auxTimer.remaining_secs)}</span>
                <button type="button" class="sec-pill" onclick={() => void stopAux()}>{t("cancel")}</button>
              {:else}
                <button type="button" class="sec-pill" onclick={() => void startAux("review_5m", 300, isEn() ? "Release fatigue 5m" : "Снять усталость 5м")}>5м {t("start")}</button>
              {/if}
            </div>
          </div>

          <div class="jedi-aux-card">
            <strong>🛑 {isEn() ? "Work with a Stop (15 min + 20 exhales)" : "Работа с остановкой (15 мин + 20 выдохов)"}</strong>
            <div style="font-size:12px;color:var(--ink-muted);line-height:1.4;">
              {isEn()
                ? "When to use: caught yourself rushing or polishing trivia. Stop hard at the bell and take 20 calm exhales."
                : "Когда использовать: поймали себя на суете или бесконечной шлифовке. По звонку остановитесь и сделайте 20 спокойных выдохов."}
            </div>
            <div class="jedi-aux-row">
              {#if auxTimer && auxTimer.kind === "brake_15m"}
                <span class="jedi-aux-clock tabular">{formatClock(auxTimer.remaining_secs)}</span>
                <button type="button" class="sec-pill" onclick={() => void stopAux()}>{t("cancel")}</button>
              {:else}
                <button type="button" class="sec-pill" onclick={() => void startAux("brake_15m", 900, isEn() ? "Work with stop 15m" : "Работа с остановкой 15м")}>15м {t("start")}</button>
              {/if}
              <button type="button" class="sec-pill tabular" onclick={() => (breathCount = Math.min(20, breathCount + 1))}>
                {isEn() ? "Exhales" : "Выдохов"}: {breathCount}/20
              </button>
              {#if breathCount > 0}
                <button type="button" class="sec-pill" onclick={() => (breathCount = 0)}>{t("reset")}</button>
              {/if}
            </div>
          </div>
        </div>
      {:else}
      <div
        class="picker-wrap"
        role="presentation"
        use:popoverScope={{ id: "pomo-picker", open: pickerOpen, close: () => (pickerOpen = false) }}
        onclick={(e) => e.stopPropagation()}
      >
        <button class="focus-target-btn" onclick={() => { pickerQuery = ""; ftsPickerTasks = []; pickerOpen = !pickerOpen; if (pickerOpen) void loadAllOpenPickerTasks(); }}>
          <span>{f.linked_item_title ? f.linked_item_title : t("pomodoro")}</span>
          <Icon name="chevron-right" size={14} />
        </button>
        {#if pickerOpen}
          <div class="task-picker-scrim" role="presentation" onclick={() => (pickerOpen = false)}></div>
          <div class="task-picker hairline-panel">
            <div class="tp-sheet-handle" aria-hidden="true"></div>
            <div class="tp-sheet-head">
              <strong>{t("selectTask")}</strong>
              <button type="button" class="tp-close" onclick={() => (pickerOpen = false)} aria-label={t("close")}>
                <Icon name="close" size={16} />
              </button>
            </div>
            <input
              type="text"
              class="tp-search"
              bind:value={pickerQuery}
              placeholder={t("searchPlaceholder")}
            />
            <div class="tp-list">
              <button
                type="button"
                class="tp-row tp-free"
                class:active-task={!f.linked_item_uid}
                onclick={() => { pickerOpen = false; act(f.phase === "idle" ? "reset" : "switch_task"); }}
              >
                <span class="tp-dot" style="background: var(--ink-muted)"></span>
                <span class="tp-main">
                  <span class="tp-title">{f.phase === "idle" ? t("freeFocus") : (localeCode() === "en-US" ? "Unlink task (keep timer)" : "Снять привязку (продолжить таймер)")}</span>
                </span>
                {#if !f.linked_item_uid}<Icon name="check" size={15} color="var(--accent-text)" />{/if}
              </button>
              {#each pickerTasks as it (it.uid)}
                <button
                  type="button"
                  class="tp-row"
                  class:active-task={f.linked_item_uid === it.uid}
                  onclick={() => {
                    pickerOpen = false;
                    act(f.phase === "idle" ? "start_focus" : "switch_task", it.uid, it.title);
                  }}
                >
                  <span class="tp-dot" style="background: {listColorFor(it.list_uid)}"></span>
                  <span class="tp-main">
                    <span class="tp-title">{it.title}</span>
                    {#if it.list_name || it.due_at}
                      <span class="tp-sub tabular">
                        {it.list_name ?? ""}{it.list_name && it.due_at ? " · " : ""}{it.due_at ? formatDateByPrefs(new Date(it.due_at), store.appPrefs.date_time, true) : ""}
                      </span>
                    {/if}
                  </span>
                  {#if f.linked_item_uid === it.uid}<Icon name="check" size={15} color="var(--accent-text)" />{/if}
                </button>
              {/each}
              {#if pickerLoading && pickerTasks.length === 0}
                <div class="tp-empty">{isEn() ? "Searching..." : "Поиск..."}</div>
              {:else if pickerTasks.length === 0}
                <div class="tp-empty">{t("noResults")}</div>
              {/if}
            </div>
          </div>
        {/if}
      </div>

      <div class="ring-wrap">
        <svg class="ring-svg" viewBox="0 0 220 220">
          <circle class="ring-bg" cx="110" cy="110" r="96" />
          <circle
            class="ring-fg"
            cx="110"
            cy="110"
            r="96"
            style="stroke-dashoffset: {(1 - ringProgress) * 603.18};"
          />
        </svg>
        <div class="ring-inner">
          <div class="clock-display tabular">
            {f.mode === "stopwatch" ? formatClock(f.elapsed_secs) : formatClock(f.remaining_secs)}
          </div>
          <div class="phase-sub">
            {#if f.phase === "short_break"}{t("shortBreak")}
            {:else if f.phase === "long_break"}{t("longBreak")}
            {:else if f.mode === "stopwatch"}{t("stopwatch")}
            {:else}{t("focusPhase")} · {f.config.pomo_minutes}{t("focusMinutesShort")}
            {/if}
          </div>
          {#if f.origin_device_name && f.phase !== "idle"}
            <div class="pomo-synced-pill">
              {t("syncedFromDevice").replace("{device}", f.origin_device_name)}
            </div>
          {/if}
        </div>
      </div>

      <div class="pomo-controls-stack">
        <div class="pomo-primary-row">
          <div class="pomo-slot-left">
            {#if f.mode === "pomodoro"}
              <button
                type="button"
                class="sec-pill delta-btn tabular"
                onclick={() => act("adjust_secs", undefined, undefined, -300)}
                title={isEn() ? "Subtract 5 minutes" : "Убавить 5 минут"}
              >
                {t("min5Minus")}
              </button>
            {/if}
          </div>
          <button type="button" class="start-btn" onclick={() => act("toggle_pause")}>
            {f.running ? t("pause") : t("start")}
          </button>
          <div class="pomo-slot-right">
            {#if f.mode === "pomodoro"}
              <button
                type="button"
                class="sec-pill delta-btn tabular"
                onclick={() => act("adjust_secs", undefined, undefined, 300)}
                title={isEn() ? "Add 5 minutes" : "Добавить 5 минут"}
              >
                {t("min5Plus")}
              </button>
            {/if}
          </div>
        </div>

        {#if (f.phase === "short_break" || f.phase === "long_break") || (f.mode === "stopwatch" && f.elapsed_secs > 0) || f.phase !== "idle"}
          <div class="pomo-secondary-row">
            {#if f.phase === "short_break" || f.phase === "long_break"}
              <button
                type="button"
                class="sec-icon-btn"
                onclick={() => act("skip_break")}
                title={t("skipBreak")}
                aria-label={t("skipBreak")}
              >
                <Icon name="skip-forward" size={15} />
              </button>
            {/if}
            {#if f.mode === "stopwatch" && f.elapsed_secs > 0}
              <button
                type="button"
                class="sec-icon-btn"
                onclick={() => act("finish_stopwatch")}
                title={t("finish")}
                aria-label={t("finish")}
              >
                <Icon name="check" size={15} />
              </button>
            {/if}
            {#if f.phase !== "idle" && f.mode === "pomodoro"}
              <button
                type="button"
                class="sec-icon-btn stop-series"
                onclick={requestStopSeries}
                title={t("stopCycle")}
                aria-label={t("stopCycle")}
              >
                <Icon name="square" size={14} />
              </button>
            {/if}
            {#if f.phase !== "idle"}
              <button
                type="button"
                class="sec-icon-btn"
                onclick={() => act("reset")}
                title={t("reset")}
                aria-label={t("reset")}
              >
                <Icon name="refresh" size={15} />
              </button>
            {/if}
          </div>
        {/if}
      </div>

      {#if jediEnabled && f.mode === "pomodoro" && f.phase === "idle"}
        <div class="jedi-dur-chips">
          {#each [12, 15, 20, 25] as m (m)}
            <button
              type="button"
              class="jdc-btn tabular"
              class:active={f.config.pomo_minutes === m}
              onclick={() => void setPomoDurationMins(m)}
            >{m}{t("focusMinutesShort")}</button>
          {/each}
          {#if nextMeetingHint}
            <button
              type="button"
              class="jdc-hint"
              onclick={async () => {
                const m = nextMeetingHint!.recMins;
                store.focus = await api.focusAction("start_focus", undefined, undefined, m * 60);
              }}
            >
              {isEn()
                ? `Meeting "${nextMeetingHint.title}" in ${nextMeetingHint.minsAway}m · Start [${nextMeetingHint.recMins}m]`
                : `Через ${nextMeetingHint.minsAway} мин встреча «${nextMeetingHint.title}» · Запустить [${nextMeetingHint.recMins}м]`}
            </button>
          {/if}
        </div>
      {/if}

      <div class="noise-capsule">
        <button
          type="button"
          class="noise-play-btn"
          class:active={pinkNoise.playing}
          onclick={() => void pinkNoise.toggleManual(f.config.pink_noise_volume ?? 45)}
          title={pinkNoise.playing
            ? (isEn() ? "Pause pink noise" : "Поставить розовый шум на паузу")
            : (isEn() ? "Play pink noise" : "Включить розовый шум")}
        >
          <Icon name={pinkNoise.playing ? "pause" : "headphones"} size={14} color={pinkNoise.playing ? "var(--accent-text)" : "currentColor"} />
          <span>{t("pinkNoise")}</span>
        </button>
        <button
          type="button"
          class="noise-auto-pill"
          class:active={Boolean(f.config.pink_noise_auto)}
          onclick={() => void togglePinkNoiseAuto()}
        >
          {t("auto")}
        </button>
        <div class="noise-vol-wrap" title="{isEn() ? 'Pink noise volume' : 'Громкость розового шума'}: {pinkNoise.volume}%">
          <Icon name={pinkNoise.volume === 0 ? "volume-x" : "volume-2"} size={13} color="var(--ink-muted)" />
          <input
            type="range"
            min="0"
            max="100"
            value={pinkNoise.volume}
            oninput={handlePinkNoiseVolume}
            aria-label={t("pinkNoise")}
          />
          <span class="noise-pct tabular">{pinkNoise.volume}%</span>
        </div>
      </div>

      {#if platform.caps.system_media_control}
        <MediaControlCard {active} />
      {/if}
      {/if}
      {#if !fullscreen && !platform.caps.is_mobile && rightCollapsed}
        <button
          type="button"
          class="expand-right-edge"
          onclick={toggleRightCollapsed}
          title={isEn() ? "Show overview & focus log (Ctrl+\\)" : "Показать обзор и запись концентрации (Ctrl+\\)"}
          aria-label={isEn() ? "Show right panel" : "Показать правую панель"}
        >
          <Icon name="chevrons-left" size={15} />
        </button>
      {/if}
    </div>

    {#if !fullscreen && !rightCollapsed}
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <div
        class="pomo-splitter"
        role="separator"
        aria-orientation="vertical"
        aria-label={isEn() ? "Resize overview panel" : "Изменить ширину панели обзора"}
        onpointerdown={startSplitResize}
      ></div>
      <div
        class="right-log"
        class:pad-wc={isTauriRuntime() && platform.caps.is_desktop}
        style={!platform.caps.is_mobile ? `width: ${rightPaneWidth}px;` : undefined}
      >
        <div class="right-head-row" data-tauri-drag-region>
          <span class="right-head">{t("overview")}</span>
          <div class="right-head-btns">
            <button type="button" class="open-stats-pill" onclick={() => (store.activeTab = "statistics")}>
              <Icon name="bar-chart" size={13} />
              <span>{t("statistics")}</span>
            </button>
            {#if !platform.caps.is_mobile}
              <button
                type="button"
                class="icon-btn collapse-right-btn"
                onclick={toggleRightCollapsed}
                title={isEn() ? "Hide overview & focus log (Ctrl+\\)" : "Скрыть обзор и запись концентрации (Ctrl+\\)"}
                aria-label={isEn() ? "Hide right panel" : "Скрыть правую панель"}
              >
                <Icon name="chevrons-right" size={16} />
              </button>
            {/if}
          </div>
        </div>
        <div class="overview-grid">
          <div class="ov-card">
            <div class="ov-lbl">{t("todayPomo")}</div>
            <div class="ov-val tabular">{f.today_sessions}</div>
          </div>
          <div class="ov-card">
            <div class="ov-lbl">{t("todayFocusTime")}</div>
            <div class="ov-val tabular">{formatDurationHM(f.today_minutes, isEn())}</div>
          </div>
          <div class="ov-card">
            <div class="ov-lbl">{t("totalPomo")}</div>
            <div class="ov-val tabular">{f.total_sessions_all_time.toLocaleString(localeCode())}</div>
          </div>
          <div class="ov-card">
            <div class="ov-lbl">{t("totalFocus")}</div>
            <div class="ov-val tabular">{formatHoursMins(f.total_minutes_all_time)}</div>
          </div>
        </div>

        {#if statsOpen}
          <div class="stats-banner">
            <span>
              {isEn()
                ? `Today's progress: ${f.today_sessions} / ${f.config.daily_goal} pomo · Avg session: ${f.total_sessions_all_time > 0 ? Math.round(f.total_minutes_all_time / f.total_sessions_all_time) : 25}${t("focusMinutesShort")}`
                : `Прогресс сегодня: ${f.today_sessions} / ${f.config.daily_goal} помо · Среднее за сессию: ${f.total_sessions_all_time > 0 ? Math.round(f.total_minutes_all_time / f.total_sessions_all_time) : 25}${t("focusMinutesShort")}`}
            </span>
          </div>
        {/if}

        <div class="log-header">
          <span>{t("focusLog")}</span>
          <button class="icon-btn" onclick={openManualLogModal} title={t("manualFocus")}>
            <Icon name="plus" size={16} />
          </button>
        </div>

        <div class="timeline-scroll">
          {#if groupedLog.length === 0}
            <div class="empty-log">{t("noFocusLogs")}</div>
          {:else}
            {#each groupedLog as [dayLabel, entries]}
              <div class="day-group">
                <div class="day-lbl">{dayLabel}</div>
                {#each entries as entry (entry.id)}
                  <div class="log-row">
                    <span class="log-dot"><Icon name="pomodoro" size={13} color="var(--accent-text)" /></span>
                    <div class="log-main">
                      <div class="log-time tabular">{timeRange(entry.started_at, entry.ended_at)}</div>
                      <div class="log-title">{entry.item_title ?? t("freeFocus")}</div>
                    </div>
                    <span class="log-dur tabular">{formatDurationHM(Math.max(1, Math.round(entry.duration_sec / 60)), isEn())}</span>
                    <button
                      class="log-del"
                      onclick={async () => { await api.deleteFocusRecord(entry.id); await store.notifyMutated({ sync: true, invalidate: true, focus: true }); }}
                      title={isEn() ? "Delete entry" : "Удалить запись"}
                    >
                      <Icon name="close" size={13} />
                    </button>
                  </div>
                {/each}
              </div>
            {/each}
          {/if}
        </div>
      </div>
    {/if}
  {/if}
</section>

{#if stopConfirmOpen && store.focus}
  {@const sf = store.focus}
  {@const targetSwitch = pendingModeSwitch}
  <div class="backdrop" role="presentation" onclick={() => { stopConfirmOpen = false; pendingModeSwitch = null; }}>
    <div
      class="add-modal mode-switch-modal hairline-panel"
      role="dialog"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        if (e.key === "Escape") {
          stopConfirmOpen = false;
          pendingModeSwitch = null;
        }
      }}
    >
      <h4>
        {#if targetSwitch}
          {isEn() ? "Save activity before switching mode?" : "Сохранить активность перед сменой режима?"}
        {:else}
          {isEn() ? "Save focus activity?" : "Сохранить активность?"}
        {/if}
      </h4>
      <p style="margin: 0; font-size: 13px; color: var(--ink-secondary); line-height: 1.45;">
        {sf.linked_item_title ? `${sf.linked_item_title} · ` : ""}<strong class="tabular">{formatClock(sf.elapsed_secs)}</strong>
        {#if sf.elapsed_secs < 60}
          <span style="display:block; margin-top:4px; font-size:11.5px; color:var(--ink-muted);">
            {isEn() ? "Short session (< 1 min)" : "Короткая сессия (< 1 мин)"}
          </span>
        {/if}
      </p>
      <div class="modal-acts" style="flex-wrap: wrap;">
        <button type="button" class="sec-pill" onclick={() => { stopConfirmOpen = false; pendingModeSwitch = null; }}>
          {targetSwitch ? (isEn() ? "Cancel" : "Отмена") : (isEn() ? "Continue" : "Продолжить")}
        </button>
        <button
          type="button"
          class="sec-pill"
          style="color: var(--danger); border-color: color-mix(in srgb, var(--danger) 40%, transparent);"
          onclick={() => {
            const nextM = pendingModeSwitch;
            stopConfirmOpen = false;
            pendingModeSwitch = null;
            if (nextM) {
              modeTab = nextM;
              void act("set_mode", undefined, nextM === "stopwatch" ? "stopwatch" : "pomodoro");
            } else {
              void act("stop_discard");
            }
          }}
        >
          {targetSwitch ? (isEn() ? "Discard & Switch" : "Не сохранять") : (isEn() ? "Discard" : "Не сохранять")}
        </button>
        <button
          type="button"
          class="start-btn sm"
          onclick={() => {
            const nextM = pendingModeSwitch;
            stopConfirmOpen = false;
            pendingModeSwitch = null;
            if (nextM) {
              modeTab = nextM;
              void act("set_mode_save", undefined, nextM === "stopwatch" ? "stopwatch" : "pomodoro");
            } else {
              void act("stop_save");
            }
          }}
        >
          {targetSwitch ? (isEn() ? "Save & Switch" : "Сохранить и переключить") : (isEn() ? "Save & Stop" : "Сохранить и стоп")}
        </button>
      </div>
    </div>
  </div>
{/if}

{#if addModalOpen}
  <div class="backdrop" role="presentation" onclick={() => (addModalOpen = false)}>
    <form class="add-modal hairline-panel" onclick={(e) => e.stopPropagation()} onsubmit={submitManualLog}>
      <h4>{isEn() ? "Add focus record" : "Добавить запись концентрации"}</h4>
      <label>
        <span>{isEn() ? "Task (optional):" : "Задача (необязательно):"}</span>
        <select bind:value={manualTaskUid}>
          <option value={null}>{isEn() ? "No task linked" : "Без привязки к задаче"}</option>
          {#each store.items.slice(0, 40) as it (it.uid)}
            <option value={it.uid}>{it.title}</option>
          {/each}
        </select>
      </label>
      <label>
        <span>{isEn() ? "Start:" : "Начало:"}</span>
        <input type="datetime-local" bind:value={manualStart} />
      </label>
      <label>
        <span>{isEn() ? "End:" : "Окончание:"}</span>
        <input type="datetime-local" bind:value={manualEnd} />
      </label>
      <div class="modal-acts">
        <button type="button" class="sec-pill" onclick={() => (addModalOpen = false)}>{isEn() ? "Cancel" : "Отмена"}</button>
        <button type="submit" class="start-btn sm">{isEn() ? "Save" : "Сохранить"}</button>
      </div>
    </form>
  </div>
{/if}

<style>
  .mobile-menu-btn {
    display: none;
    grid-column: 1;
    justify-self: start;
  }
  :global(html.is-mobile-ui) .mobile-menu-btn {
    display: inline-flex;
    min-width: 40px;
    min-height: 40px;
    align-items: center;
    justify-content: center;
  }
  :global(html.is-mobile-ui) .focus-split {
    flex-direction: column;
    overflow-y: auto;
    background: var(--bg-canvas);
  }
  :global(html.is-mobile-ui) .left-timer {
    border-right: none;
    padding: 10px 14px 18px;
    flex: none;
  }
  :global(html.is-mobile-ui) .seg {
    background: var(--bg-elevated);
    border-color: rgba(255, 255, 255, 0.08);
  }
  :global(html.is-mobile-ui) .seg button.active {
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
    box-shadow: none;
  }
  :global(html.is-mobile-ui) .focus-target-btn {
    background: var(--bg-elevated);
    border: 1px solid rgba(255, 255, 255, 0.10);
    border-radius: 999px;
    padding: 8px 16px;
    width: 100%;
    max-width: 340px;
    justify-content: space-between;
  }
  :global(html.is-mobile-ui) .ring-fg {
    stroke: var(--rail-ring-fill);
    stroke-width: 7;
    filter: none;
  }
  :global(html.is-mobile-ui) .ring-bg {
    stroke: var(--rail-ring-track);
    stroke-width: 7;
  }
  :global(html.is-mobile-ui) .noise-capsule {
    width: 100%;
    max-width: 340px;
    border-radius: 16px;
    padding: 10px 12px;
    gap: 8px 10px;
    justify-content: space-between;
  }
  :global(html.is-mobile-ui) .noise-vol-wrap {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  :global(html.is-mobile-ui) .noise-vol-wrap input[type="range"] {
    flex: 1;
    width: auto;
    min-width: 0;
  }
  :global(html.is-mobile-ui) .noise-pct {
    text-align: right;
    min-width: 36px;
    flex-shrink: 0;
  }
  :global(html.is-mobile-ui) .noise-auto-pill.active {
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
    box-shadow: none;
  }
  :global(html.is-mobile-ui) .right-log {
    width: 100%;
    min-width: 0;
    padding: 16px 14px 32px;
    background: var(--bg-elevated);
    border-top: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 20px 20px 0 0;
    overflow: visible;
  }
  :global(html.is-mobile-ui) .start-controls {
    flex-wrap: wrap;
    justify-content: center;
  }
  :global(html.is-mobile-ui) .start-btn {
    min-height: 48px;
    padding: 10px 36px;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    box-shadow: none;
  }
  .focus-split {
    flex: 1;
    display: flex;
    height: 100%;
    background: var(--bg-canvas);
    overflow: hidden;
  }
  .focus-split.fullscreen {
    position: fixed;
    inset: 0;
    z-index: 60;
  }
  .focus-split.resizing-split {
    user-select: none;
    cursor: col-resize;
  }
  .pomo-splitter {
    width: 6px;
    flex-shrink: 0;
    cursor: col-resize;
    position: relative;
    background: transparent;
    border-left: 1px solid var(--border-subtle);
    transition: background 0.14s ease, border-color 0.14s ease;
    touch-action: none;
  }
  .pomo-splitter:hover,
  .focus-split.resizing-split .pomo-splitter {
    border-left-color: var(--accent);
    background: rgba(var(--accent-rgb), 0.14);
  }
  .left-timer {
    flex: 1;
    min-width: 240px;
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-start;
    padding: clamp(8px, 1.8vh, 16px) clamp(10px, 2vw, 18px);
    position: relative;
    overflow-y: auto;
    overflow-x: hidden;
  }
  @media (min-width: 769px) {
    .left-timer {
      container-type: size;
    }
    .ring-wrap {
      width: clamp(180px, min(36cqh, 58cqw), 248px) !important;
      height: clamp(180px, min(36cqh, 58cqw), 248px) !important;
      margin: clamp(8px, 1.8cqh, 18px) 0 !important;
      flex-shrink: 0;
    }
    .clock-display {
      font-size: clamp(32px, 7.6cqh, 48px) !important;
      min-width: 0;
    }
    .picker-wrap {
      margin-top: clamp(4px, 1.2cqh, 14px) !important;
    }
    .noise-capsule {
      margin-top: clamp(6px, 1.2cqh, 12px) !important;
      padding: 5px 10px !important;
    }
    .left-timer.has-summary .ring-wrap {
      width: clamp(112px, min(24cqh, 44cqw), 160px) !important;
      height: clamp(112px, min(24cqh, 44cqw), 160px) !important;
      margin: 4px 0 !important;
    }
    .left-timer.has-summary .clock-display {
      font-size: clamp(22px, 5.5cqh, 32px) !important;
      min-width: 0;
    }
    .left-timer.has-summary .pomo-synced-pill {
      font-size: 8.5px;
      padding: 0 5px;
    }
    .left-timer.has-summary .picker-wrap {
      margin-top: 4px !important;
    }
    .left-timer.has-summary .pomo-controls-stack {
      gap: 6px;
    }
    .left-timer.has-summary .start-btn {
      padding: 7px 22px;
      font-size: 13px;
    }
    @container (max-height: 540px) {
      .ring-wrap {
        width: clamp(124px, min(26cqh, 46cqw), 168px) !important;
        height: clamp(124px, min(26cqh, 46cqw), 168px) !important;
        margin: 4px 0 !important;
      }
      .clock-display {
        font-size: clamp(24px, 5.8cqh, 34px) !important;
        min-width: 0;
      }
      .pomo-synced-pill {
        font-size: 8.5px;
        padding: 0 5px;
      }
      .picker-wrap {
        margin-top: 4px !important;
      }
      .pomo-controls-stack {
        gap: 6px;
      }
      .start-btn {
        padding: 7px 22px;
        font-size: 13px;
      }
    }
    @container (max-height: 460px) {
      .ring-wrap {
        width: clamp(92px, 21cqh, 130px) !important;
        height: clamp(92px, 21cqh, 130px) !important;
        margin: 2px 0 !important;
      }
      .clock-display {
        font-size: clamp(19px, 4.8cqh, 25px) !important;
        min-width: 0;
      }
    }
  }
  .expand-right-edge {
    position: absolute;
    right: 0;
    top: 50%;
    transform: translateY(-50%);
    width: 24px;
    height: 54px;
    border-radius: 10px 0 0 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    border-right: none;
    color: var(--ink-secondary);
    display: grid;
    place-items: center;
    z-index: 12;
    transition: background 0.14s, color 0.14s, border-color 0.14s;
  }
  .expand-right-edge:hover {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }
  .collapse-right-btn {
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
  }
  .left-top {
    width: 100%;
    min-width: 0;
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }
  .left-top.pad-wc,
  .right-log.pad-wc {
    padding-top: 28px;
  }
  .seg {
    grid-column: 2;
    justify-self: center;
    display: inline-flex;
    align-items: center;
    flex: 0 1 auto;
    min-width: 0;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 99px;
    padding: 3px;
  }
  .seg button {
    padding: 4px 12px;
    border-radius: 99px;
    font-size: 12px;
    color: var(--ink-secondary);
    white-space: nowrap;
  }
  .seg button.active {
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
    font-weight: 600;
  }
  .left-actions {
    grid-column: 3;
    justify-self: end;
    display: inline-flex;
    flex-shrink: 0;
    gap: 4px;
    position: relative;
  }
  @container (max-width: 490px) {
    .left-top {
      display: flex;
      justify-content: space-between;
      gap: 4px;
    }
    .seg {
      overflow-x: auto;
      scrollbar-width: none;
      max-width: 100%;
    }
    .seg::-webkit-scrollbar {
      display: none;
    }
    .seg button {
      padding: 4px 8px;
      font-size: 11.5px;
    }
    .icon-btn {
      width: 26px;
      height: 26px;
    }
  }
  @container (max-width: 390px) {
    .left-top {
      gap: 3px;
    }
    .seg {
      padding: 2px;
    }
    .seg button {
      padding: 4px 6px;
      font-size: 10.5px;
    }
    .left-actions {
      gap: 1px;
    }
    .icon-btn {
      width: 24px;
      height: 24px;
    }
  }
  :global(html.is-mobile-ui) .mobile-menu-btn {
    min-width: 34px;
    min-height: 34px;
  }
  :global(html.is-mobile-ui) .left-top {
    display: flex;
    justify-content: space-between;
    gap: 4px;
  }
  :global(html.is-mobile-ui) .left-actions {
    gap: 2px;
  }
  :global(html.is-mobile-ui) .seg {
    overflow-x: auto;
    scrollbar-width: none;
    max-width: 100%;
    padding: 2px;
  }
  :global(html.is-mobile-ui) .seg::-webkit-scrollbar {
    display: none;
  }
  :global(html.is-mobile-ui) .seg button {
    padding: 4px 7px;
    font-size: 11px;
  }
  .icon-btn {
    width: 28px;
    height: 28px;
    border-radius: 7px;
    color: var(--ink-secondary);
    font-size: 16px;
    display: grid;
    place-items: center;
  }
  .icon-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .focus-menu {
    position: absolute;
    top: 34px;
    right: 0;
    width: 260px;
    background: var(--bg-overlay);
    border-radius: 10px;
    padding: 6px;
    z-index: 40;
    display: flex;
    flex-direction: column;
  }
  .focus-menu button {
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
    padding: 8px 10px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--ink-secondary);
  }
  .focus-menu button:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .picker-wrap {
    margin-top: 28px;
    position: relative;
    max-width: 90%;
  }
  .focus-target-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--ink-secondary);
    font-size: 14px;
    padding: 4px 10px;
    border-radius: 8px;
    max-width: 340px;
  }
  .focus-target-btn span:first-child {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .focus-target-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .task-picker-scrim,
  .tp-sheet-handle,
  .tp-sheet-head {
    display: none;
  }
  .task-picker {
    position: absolute;
    top: 36px;
    left: 50%;
    transform: translateX(-50%);
    width: 320px;
    max-height: 320px;
    background: var(--bg-overlay);
    border-radius: 10px;
    padding: 6px;
    z-index: 40;
    display: flex;
    flex-direction: column;
    gap: 6px;
    overflow: hidden;
  }
  .tp-search {
    width: 100%;
    padding: 6px 9px;
    border-radius: 7px;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    font-size: 12.5px;
    color: var(--ink-primary);
    flex-shrink: 0;
  }
  .tp-list {
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-height: 0;
  }
  .tp-row {
    flex-shrink: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
    padding: 7px 9px;
    min-height: 32px;
    border-radius: 7px;
    font-size: 12.5px;
    color: var(--ink-secondary);
    width: 100%;
  }
  .tp-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
  }
  .tp-main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .tp-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: inherit;
  }
  .tp-sub {
    font-size: 11px;
    color: var(--ink-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tp-empty {
    padding: 16px;
    text-align: center;
    font-size: 12.5px;
    color: var(--ink-muted);
  }
  .tp-row:hover,
  .tp-row.active-task {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  :global(html.is-mobile-ui) .task-picker-scrim {
    display: block;
    position: fixed;
    inset: 0;
    background: rgba(4, 4, 6, 0.7);
    z-index: 84;
  }
  :global(html.is-mobile-ui) .task-picker {
    position: fixed;
    left: 0;
    right: 0;
    bottom: 0;
    top: auto;
    transform: none;
    width: 100%;
    max-width: 100%;
    max-height: 76dvh;
    border-radius: 20px 20px 0 0;
    padding: 8px 14px calc(18px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
    z-index: 85;
    border: 1px solid var(--border-strong);
    box-shadow: 0 -16px 46px rgba(0, 0, 0, 0.85);
    gap: 10px;
  }
  :global(html.is-mobile-ui) .tp-sheet-handle {
    display: block;
    width: 38px;
    height: 4px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.24);
    align-self: center;
    flex-shrink: 0;
  }
  :global(html.is-mobile-ui) .tp-sheet-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 15px;
    flex-shrink: 0;
  }
  :global(html.is-mobile-ui) .tp-close {
    width: 34px;
    height: 34px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    color: var(--ink-secondary);
  }
  :global(html.is-mobile-ui) .tp-search {
    padding: 10px 12px;
    font-size: 15px !important;
    border-radius: 10px;
  }
  :global(html.is-mobile-ui) .tp-row {
    min-height: 48px;
    padding: 9px 10px;
    font-size: 14px;
  }
  :global(html.is-mobile-ui) .tp-title {
    white-space: normal;
    line-height: 1.28;
  }
  .delta-btn {
    padding: 8px 11px !important;
    font-family: var(--font-mono);
    font-size: 12px !important;
  }
  .ring-wrap {
    position: relative;
    width: 240px;
    height: 240px;
    margin: 24px 0;
    display: grid;
    place-items: center;
  }
  .ring-svg {
    width: 100%;
    height: 100%;
    transform: rotate(-90deg);
    filter: drop-shadow(0 0 6px rgba(var(--accent-rgb), 0.16));
  }
  .ring-bg {
    fill: none;
    stroke: var(--rail-ring-track);
    stroke-width: 4.5;
  }
  .ring-fg {
    fill: none;
    stroke: var(--rail-ring-fill);
    stroke-width: 5;
    stroke-linecap: round;
    stroke-dasharray: 603.18;
  }
  .ring-inner {
    position: absolute;
    max-width: 84%;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
  }
  .clock-display {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    min-width: 0;
    text-align: center;
    font-size: 46px;
    font-weight: 700;
    color: var(--ink-primary);
  }
  .pomo-synced-pill {
    margin-top: 2px;
    font-size: 9px;
    line-height: 1.25;
    padding: 1px 6px;
    border-radius: 999px;
    max-width: 78%;
    overflow: hidden;
    text-overflow: ellipsis;
    border: 1px solid var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-text);
    white-space: nowrap;
    opacity: 0.85;
  }
  .phase-sub {
    font-size: 12px;
    color: var(--ink-muted);
  }
  .pomo-controls-stack {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    width: 100%;
    max-width: 360px;
  }
  .pomo-primary-row {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    gap: 10px;
    width: 100%;
  }
  .pomo-slot-left {
    display: flex;
    justify-content: flex-end;
    min-width: 0;
  }
  .pomo-slot-right {
    display: flex;
    justify-content: flex-start;
    min-width: 0;
  }
  .pomo-secondary-row {
    display: flex;
    align-items: center;
    justify-content: center;
    flex-wrap: wrap;
    gap: 8px;
  }
  .sec-icon-btn {
    width: 36px;
    height: 36px;
    border-radius: 99px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    color: var(--ink-secondary);
    transition: color 0.14s ease, border-color 0.14s ease, background 0.14s ease;
  }
  .sec-icon-btn:hover {
    color: var(--ink-primary);
    border-color: var(--accent-border);
    background: var(--bg-interactive);
  }
  .sec-icon-btn.stop-series:hover {
    color: var(--danger);
    border-color: rgba(255, 77, 109, 0.45);
  }
  .start-btn {
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    padding: 10px 28px;
    min-width: 112px;
    border-radius: 99px;
    font-weight: 700;
    font-size: 14px;
    white-space: nowrap;
  }
  .start-btn.sm {
    padding: 7px 16px;
    min-width: 0;
    border-radius: 8px;
  }
  .start-btn:hover {
    background: var(--btn-primary-hover);
  }
  .sec-pill {
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    border-radius: 99px;
    padding: 8px 12px;
    font-size: 12.5px;
    color: var(--ink-secondary);
    white-space: nowrap;
  }
  .toggle-right-btn.active {
    color: var(--accent-text);
    background: var(--accent-soft);
  }
  .right-head-btns {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .right-log {
    width: 340px;
    min-width: 240px;
    max-width: 65%;
    flex-shrink: 0;
    padding: 18px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    overflow: hidden;
  }
  .right-head {
    font-size: 15px;
    font-weight: 700;
  }
  .right-head-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .open-stats-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: 99px;
    font-size: 11.5px;
    color: var(--ink-secondary);
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
  }
  .open-stats-pill:hover {
    color: var(--ink-primary);
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .noise-capsule {
    margin-top: 18px;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
    padding: 7px 12px;
    border-radius: 99px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    max-width: 100%;
  }
  .noise-play-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: 99px;
    font-size: 12px;
    font-weight: 600;
    color: var(--ink-secondary);
    background: var(--bg-void);
    border: 1px solid var(--border-default);
  }
  .noise-play-btn.active {
    color: var(--accent-text);
    border-color: var(--accent-border);
    background: var(--accent-soft);
    box-shadow: none;
  }
  .noise-auto-pill {
    padding: 4px 9px;
    border-radius: 99px;
    font-size: 11.5px;
    color: var(--ink-muted);
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
  }
  .noise-auto-pill.active {
    color: var(--accent-text);
    background: var(--accent-soft);
    border-color: var(--accent-border);
    font-weight: 600;
  }
  .noise-vol-wrap {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .noise-vol-wrap input[type="range"] {
    width: 78px;
    accent-color: var(--accent-text);
    cursor: pointer;
  }
  .noise-pct {
    font-size: 11px;
    color: var(--ink-muted);
    min-width: 30px;
  }
  .overview-grid {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 10px;
  }
  .ov-card {
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    padding: 12px 14px;
  }
  .ov-lbl {
    font-size: 11.5px;
    color: var(--ink-muted);
  }
  .ov-val {
    font-size: 20px;
    font-weight: 700;
    margin-top: 4px;
  }
  .stats-banner {
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    border-radius: 8px;
    padding: 8px 12px;
    font-size: 12.5px;
  }
  .log-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 15px;
    font-weight: 700;
  }
  .timeline-scroll {
    flex: 1;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .day-group {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .day-lbl {
    font-size: 12px;
    color: var(--ink-muted);
    font-weight: 600;
  }
  .log-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 8px;
    border-radius: 8px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
  }
  .log-dot {
    font-size: 13px;
  }
  .log-main {
    flex: 1;
    min-width: 0;
  }
  .log-time {
    font-size: 11.5px;
    color: var(--ink-muted);
  }
  .log-title {
    font-size: 13px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .log-dur {
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .log-del {
    color: var(--ink-muted);
    font-size: 14px;
  }
  .empty-log {
    color: var(--ink-muted);
    padding: 20px 0;
    text-align: center;
  }
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(4, 4, 5, 0.78);
    display: grid;
    place-items: center;
    z-index: 85;
  }
  .add-modal {
    width: 400px;
    max-width: 92vw;
    background: var(--bg-elevated);
    border-radius: 14px;
    padding: 18px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .add-modal.mode-switch-modal {
    width: min(490px, calc(100vw - 24px));
  }
  .add-modal.mode-switch-modal .modal-acts button {
    white-space: nowrap;
  }
  .add-modal h4 { margin: 0 0 4px; }
  .add-modal label {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .add-modal select,
  .add-modal input {
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 7px;
    padding: 7px 10px;
  }
  .modal-acts {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 6px;
  }
  :global(html.is-mobile-ui) .pomo-splitter {
    display: none;
  }
  @media (max-width: 768px) {
    .focus-split {
      flex-direction: column;
      overflow-y: auto;
    }
    .pomo-splitter {
      display: none;
    }
    .left-timer {
      flex: 0 0 auto;
      overflow-y: visible;
      border-bottom: 1px solid var(--border-subtle);
      width: 100%;
    }
    .right-log {
      width: 100% !important;
      max-width: 100%;
      flex: 0 0 auto;
      overflow: visible;
    }
  }
  .jedi-pomo-sum-card {
    width: min(420px, 96%);
    margin: 6px auto 0;
    padding: 7px 10px;
    border-radius: 10px;
    border: 1px solid var(--accent-border);
    background: var(--accent-soft);
    display: flex;
    flex-direction: column;
    gap: 5px;
    flex-shrink: 0;
  }
  .jps-head { display: flex; justify-content: space-between; align-items: center; font-size: 13px; }
  .jps-x { background: transparent; border: none; color: var(--ink-muted); cursor: pointer; font-size: 16px; }
  .jps-sub { font-size: 12px; color: var(--ink-secondary); }
  .jps-btns { display: flex; flex-wrap: wrap; gap: 6px; }
  .jedi-dur-chips {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 6px;
    margin-top: 8px;
  }
  .jdc-btn {
    padding: 3px 10px;
    border-radius: 999px;
    border: 1px solid var(--border-default);
    background: var(--bg-interactive);
    color: var(--ink-secondary);
    font-size: 11.5px;
    cursor: pointer;
  }
  .jdc-btn.active {
    border-color: var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .jdc-hint {
    padding: 3px 10px;
    border-radius: 999px;
    border: 1px dashed var(--accent-border);
    background: transparent;
    color: var(--accent-text);
    font-size: 11px;
    cursor: pointer;
  }
  .jedi-aux-pane {
    width: min(480px, 94%);
    margin: 14px auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .jedi-aux-pane.center {
    align-items: center;
  }
  .jedi-aux-card {
    background: var(--bg-elevated, var(--bg-surface));
    border: 1px solid var(--border-default);
    border-radius: 12px;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .silence-card {
    background: var(--bg-void, #0d0d14);
  }
  .jedi-aux-row { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .jedi-aux-clock { font-size: 20px; font-weight: 700; color: var(--accent-text); font-variant-numeric: tabular-nums; min-width: 68px; text-align: center; display: inline-block; }
  .relax-step-txt { margin: 0; font-size: 14px; line-height: 1.5; color: var(--ink-primary); font-style: italic; }
  .subj-res-box {
    margin-top: 8px;
    padding: 10px;
    border-radius: 10px;
    background: var(--bg-void, rgba(0, 0, 0, 0.2));
    border: 1px solid var(--border-default);
  }
</style>
