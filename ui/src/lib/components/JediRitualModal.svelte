<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import {
    api,
    isTauriRuntime,
    type ExternalCalendarEventDto,
    type ItemSummaryDto,
    type JediTimerSnapshotDto,
  } from "../api";
  import { isEn, localeCode, t } from "../i18n.svelte";
  import { isAiConfigured, openOrCreateJoyMapNote } from "../jedi";
  import { platform } from "../platform.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  type RitualTab = "morning" | "evening" | "weekly";

  function defaultTabByClock(): RitualTab {
    const d = new Date();
    const wkDay = store.appPrefs.jedi_ritual_weekly_day ?? 0;
    if (d.getDay() === wkDay) return "weekly";
    const h = d.getHours();
    if (h >= 18) return "evening";
    return "morning";
  }

  let activeTab = $state<RitualTab>(store.jediRitualTab ?? defaultTabByClock());
  let weeklyStep = $state<number>(1);
  let busy = $state(false);
  let dumpDraft = $state("");
  let gratitudeDraft = $state(store.jediTodayReflection?.gratitude_yesterday ?? "");
  let selectedEnergy = $state<number | null>(store.jediTodayReflection?.morning_freshness ?? null);
  let selectedGreenUid = $state<string | null>(null);
  let focus15TargetUid = $state<string>("__planning__");
  let morningWeekOpen = $state(false);
  let morningInboxOpen = $state(false);
  let weekPoolItems = $state<ItemSummaryDto[]>([]);
  let keepSelection = $state<Record<string, boolean>>({});
  let mustItems = $state<ItemSummaryDto[]>([]);
  let inboxItems = $state<ItemSummaryDto[]>([]);
  let projectsItems = $state<ItemSummaryDto[]>([]);
  let parentTitleMap = $state<Map<string, string>>(new Map());
  let upcomingEvents = $state<Array<{ title: string; startAt: string; itemUid: string | null }>>([]);
  let timerSnap = $state<JediTimerSnapshotDto | null>(null);
  let reviewPausedSecs = $state<number | null>(null);
  let weeklyTimerDone = $state(false);
  let unlistenTick: UnlistenFn | null = null;
  let unlistenDone: UnlistenFn | null = null;
  let disposed = false;

  let limit = $derived(Math.max(1, store.appPrefs.jedi_must_today_limit ?? 3));
  let aiReady = $derived(isAiConfigured(store.appPrefs, platform.caps.is_desktop, store.syncConfigured));
  let effectiveLimit = $derived(selectedEnergy !== null && selectedEnergy <= 4 ? Math.min(2, limit) : limit);

  function fmtClock(sec: number): string {
    const safe = Math.max(0, Math.floor(sec));
    const m = Math.floor(safe / 60);
    const s = safe % 60;
    return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  }

  function filterAndSortMustToday(rows: ItemSummaryDto[]): ItemSummaryDto[] {
    const now = new Date();
    const startOfTodayMs = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
    const todayEndMs = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 23, 59, 59, 999).getTime();
    const hideParents = store.appPrefs.jedi_hide_parents_in_monkey_view !== false;
    const vac = Boolean(store.appPrefs.jedi_vacation_mode);
    const listMap = new Map(
      (store.sidebar?.lists ?? []).map((l) => [
        l.uid,
        { hidden: l.smart_list_visibility === "hide", isWork: Boolean(l.is_work_scope) },
      ]),
    );
    const out = rows.filter((i) => {
      if (i.status !== "open" || i.kind === "note") return false;
      if (i.list_uid === "inbox" || i.list_uid.startsWith("inbox")) return false;
      const lm = listMap.get(i.list_uid);
      if (lm?.hidden) return false;
      if (vac && lm?.isWork) return false;
      if (i.defer_until && i.defer_until > todayEndMs) return false;
      if (hideParents && (i.is_project || (i.subtask_active ?? Math.max(0, i.subtask_total - i.subtask_done)) > 0)) return false;
      if (i.jedi_box === "can_week" || i.jedi_box === "later") return false;
      if (i.jedi_box === "must_today") return true;
      if (i.due_at) {
        const ms = Date.parse(i.due_at);
        if (!Number.isNaN(ms)) {
          const d = new Date(ms);
          const dayMs = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
          return dayMs === startOfTodayMs;
        }
      }
      return false;
    });
    const prioRank = (p?: string | null) =>
      p === "high" ? 3 : p === "medium" ? 2 : p === "low" ? 1 : 0;
    out.sort((a, b) => {
      const gDiff = Number(Boolean(b.is_green)) - Number(Boolean(a.is_green));
      if (gDiff !== 0) return gDiff;
      const pDiff = Number(Boolean(b.pinned)) - Number(Boolean(a.pinned));
      if (pDiff !== 0) return pDiff;
      const sDiff = (Number(a.sort_order) || 0) - (Number(b.sort_order) || 0);
      if (sDiff !== 0) return sDiff;
      const rDiff = prioRank(b.priority) - prioRank(a.priority);
      if (rDiff !== 0) return rDiff;
      return (a.uid < b.uid ? -1 : a.uid > b.uid ? 1 : 0);
    });
    return out;
  }

  async function applyRitualTrimToWeek() {
    const toMove = mustItems.filter((it) => !keepSelection[it.uid]);
    if (toMove.length === 0) return;
    mustItems = mustItems.filter((it) => keepSelection[it.uid]);
    for (const it of toMove) {
      await api.moveItemJediBox(it.uid, "can_week");
    }
    await store.refreshAfterMutation(store.selectedUid, false, true);
    store.showToast(
      isEn()
        ? `Moved ${toMove.length} task(s) to This Week`
        : `Перенесено на эту неделю: ${toMove.length}`,
    );
  }

  async function hydrate() {
    busy = true;
    try {
      const nowMs = Date.now();
      const end14Ms = nowMs + 14 * 86_400_000;
      const [todayRows, inboxRows, projRows, calItems, extCal, ref, snap] = await Promise.all([
        api.querySmartView({ kind: "today" }, 200, 0).catch(() => [] as ItemSummaryDto[]),
        api.querySmartView({ kind: "inbox" }, 40, 0).catch(() => [] as ItemSummaryDto[]),
        api.querySmartView({ kind: "projects" }, 60, 0).catch(() => [] as ItemSummaryDto[]),
        api.queryCalendarRange(nowMs, end14Ms, false).catch(() => [] as ItemSummaryDto[]),
        api.listExternalCalendarEvents(nowMs, end14Ms).catch(() => [] as ExternalCalendarEventDto[]),
        api.getJediReflection(store.todayKey).catch(() => null),
        isTauriRuntime() ? api.getJediTimer().catch(() => null) : Promise.resolve(null),
      ]);
      const tMap = new Map<string, string>();
      for (const r of [...todayRows, ...inboxRows, ...projRows, ...calItems]) {
        tMap.set(r.uid, r.title);
      }
      parentTitleMap = tMap;
      mustItems = filterAndSortMustToday(todayRows);
      const mustSet = new Set(mustItems.map((x) => x.uid));
      const nowD = new Date();
      const startOfTodayMs = new Date(nowD.getFullYear(), nowD.getMonth(), nowD.getDate()).getTime();
      const todayEndMs = new Date(nowD.getFullYear(), nowD.getMonth(), nowD.getDate(), 23, 59, 59, 999).getTime();
      const hideParents = store.appPrefs.jedi_hide_parents_in_monkey_view !== false;
      const vac = Boolean(store.appPrefs.jedi_vacation_mode);
      const listMap = new Map(
        (store.sidebar?.lists ?? []).map((l) => [
          l.uid,
          { hidden: l.smart_list_visibility === "hide", isWork: Boolean(l.is_work_scope) },
        ]),
      );
      weekPoolItems = todayRows
        .filter((i) => {
          if (i.status !== "open" || i.kind === "note") return false;
          if (mustSet.has(i.uid) || i.jedi_box === "later") return false;
          if (i.list_uid === "inbox" || i.list_uid.startsWith("inbox")) return false;
          const lm = listMap.get(i.list_uid);
          if (lm?.hidden) return false;
          if (vac && lm?.isWork) return false;
          if (i.defer_until && i.defer_until > todayEndMs) return false;
          const activeSubs = i.subtask_active ?? Math.max(0, i.subtask_total - i.subtask_done);
          if (hideParents && (i.is_project || activeSubs > 0)) return false;
          if (i.due_at && i.jedi_box !== "can_week") {
            const ms = Date.parse(i.due_at);
            if (!Number.isNaN(ms)) {
              const d = new Date(ms);
              const dayMs = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
              if (dayMs < startOfTodayMs) return false;
            }
          }
          return true;
        })
        .slice(0, 20);
      const nextKeep: Record<string, boolean> = {};
      for (const it of mustItems.slice(0, effectiveLimit)) nextKeep[it.uid] = true;
      keepSelection = nextKeep;
      inboxItems = inboxRows
        .filter((i) => i.status === "open" && i.kind !== "note")
        .sort((a, b) => (a.created_at ?? "").localeCompare(b.created_at ?? ""));
      projectsItems = projRows.filter((i) => i.status === "open" && (!i.defer_until || i.defer_until <= nowMs));
      const evs: Array<{ title: string; startAt: string; itemUid: string | null }> = [];
      for (const it of calItems) {
        if (!it.all_day && (it.start_at || it.due_at)) {
          evs.push({ title: it.title, startAt: it.start_at ?? it.due_at!, itemUid: it.uid });
        }
      }
      for (const ex of extCal) {
        if (ex.start_at) evs.push({ title: ex.title, startAt: ex.start_at, itemUid: null });
      }
      evs.sort((a, b) => a.startAt.localeCompare(b.startAt));
      upcomingEvents = evs.slice(0, 8);
      if (ref) {
        store.jediTodayReflection = ref;
        selectedEnergy = ref.morning_freshness ?? selectedEnergy;
        if (!gratitudeDraft && ref.gratitude_yesterday) gratitudeDraft = ref.gratitude_yesterday;
      }
      if (snap && snap.running && (snap.kind === "review_15m" || snap.kind === "crowbar_90s")) {
        timerSnap = snap;
      }
      selectedGreenUid = mustItems.find((i) => i.is_green)?.uid ?? null;
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    void hydrate();
    if (isTauriRuntime()) {
      void listen<JediTimerSnapshotDto>("jedi:timer_tick", (ev) => {
        if (ev.payload?.kind === "review_15m" || ev.payload?.kind === "crowbar_90s") {
          timerSnap = ev.payload.running ? ev.payload : null;
        }
      }).then((fn) => {
        if (disposed) fn();
        else unlistenTick = fn;
      });
      void listen<{ kind: string }>("jedi:timer_done", (ev) => {
        if (ev.payload?.kind === "review_15m") {
          timerSnap = null;
          reviewPausedSecs = null;
          weeklyTimerDone = true;
        } else if (ev.payload?.kind === "crowbar_90s") {
          timerSnap = null;
        }
      }).then((fn) => {
        if (disposed) fn();
        else unlistenDone = fn;
      });
    }
    return store.pushBackHandler(() => {
      closeModal();
      return true;
    });
  });

  onDestroy(() => {
    disposed = true;
    if (timerSnap?.kind === "review_15m" && timerSnap.running) {
      reviewPausedSecs = timerSnap.remaining_secs;
      void api.stopJediTimer().catch(() => {});
    }
    unlistenTick?.();
    unlistenDone?.();
  });

  function closeModal() {
    if (timerSnap?.kind === "review_15m" && timerSnap.running) {
      reviewPausedSecs = timerSnap.remaining_secs;
      timerSnap = null;
      void api.stopJediTimer().catch(() => {});
    }
    store.jediRitualOpen = false;
    store.jediRitualTab = null;
  }

  async function saveEnergy(score: number) {
    selectedEnergy = score;
    try {
      const base = store.jediTodayReflection ?? {
        day_key: store.todayKey,
        gratitude_yesterday: "",
        morning_freshness: null,
        subjective_minute_sec: null,
        inbox_zero_reached: false,
        no_list_day: false,
        created_at: Date.now(),
        updated_at: Date.now(),
      };
      const saved = await api.saveJediReflection({ ...base, morning_freshness: score, updated_at: Date.now() });
      store.jediTodayReflection = saved;
    } catch (err) {
      store.showToast(String(err));
    }
  }

  async function saveGratitude() {
    try {
      const base = store.jediTodayReflection ?? {
        day_key: store.todayKey,
        gratitude_yesterday: "",
        morning_freshness: null,
        subjective_minute_sec: null,
        inbox_zero_reached: false,
        no_list_day: false,
        created_at: Date.now(),
        updated_at: Date.now(),
      };
      const saved = await api.saveJediReflection({
        ...base,
        gratitude_yesterday: gratitudeDraft.trim(),
        updated_at: Date.now(),
      });
      store.jediTodayReflection = saved;
      store.showToast(isEn() ? "Saved" : "Сохранено");
    } catch (err) {
      store.showToast(String(err));
    }
  }

  async function submitDump(e: Event) {
    e.preventDefault();
    const txt = dumpDraft.trim();
    if (!txt) return;
    dumpDraft = "";
    try {
      await api.quickAdd(txt, { ignoreViewContext: true });
      await hydrate();
      await store.refreshJediState();
      store.showToast(isEn() ? "Added to Inbox" : "Записано во Входящие");
    } catch (err) {
      store.showToast(String(err));
    }
  }

  async function startTimer(kind: "crowbar_90s" | "review_15m", customSecs?: number) {
    const secs = customSecs ?? (kind === "crowbar_90s" ? 90 : 900);
    const label = kind === "crowbar_90s" ? t("jediCrowbarBtn") : t("jediReview15m");
    try {
      weeklyTimerDone = false;
      if (kind === "review_15m") reviewPausedSecs = null;
      timerSnap = await api.startJediTimer(kind, secs, null, label);
    } catch (err) {
      store.showToast(String(err));
    }
  }

  async function pauseReviewTimer() {
    if (timerSnap?.kind === "review_15m") {
      reviewPausedSecs = Math.max(1, timerSnap.remaining_secs);
    }
    timerSnap = null;
    try {
      await api.stopJediTimer();
    } catch {
      // ignore
    }
  }

  async function resetReviewTimer() {
    reviewPausedSecs = null;
    weeklyTimerDone = false;
    timerSnap = null;
    try {
      await api.stopJediTimer();
    } catch {
      // ignore
    }
  }

  async function startFocus15() {
    const picked =
      focus15TargetUid === "__planning__"
        ? null
        : mustItems.find((i) => i.uid === focus15TargetUid) ?? null;
    const planLabel = isEn() ? "Morning Start / Planning" : "Утренний старт / Планирование";
    closeModal();
    store.activeTab = "pomodoro";
    if (picked) {
      store.focus = await api.focusAction("start_focus", picked.uid, picked.title, 15 * 60);
    } else {
      store.focus = await api.focusAction("start_focus", undefined, planLabel, 15 * 60);
    }
    await store.refreshFocus();
  }

  async function promoteToMustToday(it: ItemSummaryDto, fromInbox = false) {
    await api.moveItemJediBox(it.uid, "must_today");
    if (fromInbox) inboxItems = inboxItems.filter((x) => x.uid !== it.uid);
    weekPoolItems = weekPoolItems.filter((x) => x.uid !== it.uid);
    if (!mustItems.some((x) => x.uid === it.uid)) {
      mustItems = [...mustItems, { ...it, jedi_box: "must_today" }];
    }
    await store.refreshAfterMutation(it.uid, false, true);
    store.showToast(isEn() ? "Added to Focus Today" : "Добавлено в «Главные на сегодня»");
  }

  async function moveInboxToWeek(uid: string) {
    await api.moveItemJediBox(uid, "can_week");
    inboxItems = inboxItems.filter((x) => x.uid !== uid);
    await store.refreshAfterMutation(uid, false, true);
    store.showToast(isEn() ? "Moved from Inbox to This Week" : "Перенесено из Входящих в «На этой неделе»");
  }

  async function markWeeklyComplete() {
    try {
      localStorage.setItem("ticklite_jedi_last_weekly_ms", String(Date.now()));
    } catch {
      // ignore storage errors
    }
    await resetReviewTimer();
    store.showToast(isEn() ? "Weekly review completed" : "Обзор недели отмечен выполненным");
    closeModal();
  }

  async function spawnLeftoverWeeklyTask() {
    const created = await api.quickAdd(
      isEn() ? "Finish weekly review leftovers" : "Доразобрать остатки обзора недели",
      { ignoreViewContext: true },
    );
    if (created) {
      await api.moveItemJediBox(created.uid, "can_week");
      await store.refreshAfterMutation(created.uid);
      store.showToast(isEn() ? "Task added to This Week" : "Задача добавлена в «На этой неделе»");
    }
    weeklyTimerDone = false;
  }

  async function openWishlistOrJoy(kind: "wishlist" | "joy") {
    closeModal();
    if (kind === "joy") {
      const uid = await openOrCreateJoyMapNote(isEn());
      if (uid) {
        await store.refreshAfterMutation(uid);
        store.activeTab = "tasks";
        await store.selectItem(uid);
      }
      return;
    }
    const rows = await api.querySmartView({ kind: "notes" }, 200, 0);
    const hit = rows.find(
      (n) =>
        (n.tags ?? []).some((tg) => /хотелки|wishlist/i.test(tg)) ||
        /хотел|желан|wishlist/i.test(n.title),
    );
    if (hit) {
      store.activeTab = "tasks";
      await store.selectItem(hit.uid);
      return;
    }
    const created = await api.upsertItem({
      kind: "note",
      title: isEn() ? "Goals & Wishlist" : "Список целей и желаний",
      content: isEn()
        ? "> Sincere wishes without invented numbers.\n\n- "
        : "> Искренние желания, без выдуманных цифр.\n\n- ",
      list_uid: "inbox",
      tags: ["хотелки"],
    });
    await store.refreshAfterMutation(created.uid);
    store.activeTab = "tasks";
    await store.selectItem(created.uid);
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape") {
      e.preventDefault();
      closeModal();
    }
  }}
/>

<div
  class="jrm-backdrop"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) closeModal();
  }}
>
  <div class="jrm-card hairline-panel" role="dialog" aria-modal="true" aria-label={t("jediRhythmBtn")}>
    <header class="jrm-head">
      <div class="jrm-seg">
        <button type="button" class:active={activeTab === "morning"} onclick={() => (activeTab = "morning")}>
          <Icon name="sun" size={13} />
          <span>{isEn() ? "Morning" : "Утро"}</span>
        </button>
        <button type="button" class:active={activeTab === "evening"} onclick={() => (activeTab = "evening")}>
          <Icon name="moon" size={13} />
          <span>{isEn() ? "Evening" : "Вечер"}</span>
        </button>
        <button type="button" class:active={activeTab === "weekly"} onclick={() => (activeTab = "weekly")}>
          <Icon name="calendar" size={13} />
          <span>{isEn() ? "Week (15m)" : "Неделя (15м)"}</span>
        </button>
      </div>
      <div class="jrm-head-acts">
        <button
          type="button"
          class="jrm-rem-btn"
          title={isEn() ? "Daily Rhythm notification settings" : "Настроить уведомления о «Ритме дня»"}
          aria-label={isEn() ? "Reminders" : "Напоминания"}
          onclick={() => {
            closeModal();
            store.settingsSection = "more";
            store.settingsDirectOpen = true;
            store.settingsModalOpen = true;
            let attempts = 0;
            const tryScroll = () => {
              const el = document.querySelector('[data-setting-id="jedi_rituals"]');
              if (el) {
                el.scrollIntoView({ behavior: "smooth", block: "center" });
              } else if (++attempts < 12) {
                setTimeout(tryScroll, 100);
              }
            };
            setTimeout(tryScroll, 80);
          }}
        >
          <Icon name="settings" size={13} />
          <span class="jrm-rem-lbl">{isEn() ? "Reminders" : "Напоминания"}</span>
        </button>
        <button type="button" class="jrm-x" onclick={closeModal} aria-label={t("close")}>
          <Icon name="close" size={16} />
        </button>
      </div>
    </header>

    <div class="jrm-body">
      {#if activeTab === "morning"}
        <section class="jrm-sec">
          <div class="jrm-sec-head">
            <h4>{isEn() ? "1. How did you wake up?" : "1. Как проснулись?"}</h4>
            <button
              type="button"
              class="jrm-mini"
              title={isEn() ? "14-day Energy & Rhythm history is tracked in Statistics → Overview" : "История энергии за 14 дней сохраняется в Статистике → Обзор"}
              onclick={() => {
                closeModal();
                store.activeTab = "statistics";
              }}
            >
              {isEn() ? "Energy in Statistics →" : "В Статистике →"}
            </button>
          </div>
          <div class="jrm-energy-row">
            <button type="button" class="jrm-chip" class:active={selectedEnergy !== null && selectedEnergy <= 4} onclick={() => void saveEnergy(3)}>
              <span class="jrm-dot tired"></span>
              <span>{isEn() ? "Tired" : "Устал"}</span>
            </button>
            <button type="button" class="jrm-chip" class:active={selectedEnergy !== null && selectedEnergy >= 5 && selectedEnergy <= 7} onclick={() => void saveEnergy(6)}>
              <span class="jrm-dot ok"></span>
              <span>{isEn() ? "Okay" : "Норм"}</span>
            </button>
            <button type="button" class="jrm-chip" class:active={selectedEnergy !== null && selectedEnergy >= 8} onclick={() => void saveEnergy(9)}>
              <span class="jrm-dot fresh"></span>
              <span>{isEn() ? "Fresh" : "Свежий"}</span>
            </button>
          </div>
          {#if selectedEnergy !== null && selectedEnergy <= 4}
            <div class="jrm-calm-note">
              {isEn()
                ? "Low energy is okay. Keep just 1–2 simple tasks today — no guilt."
                : "Если устали — это нормально. Оставьте всего 1–2 простых дела на сегодня без чувства вины."}
            </div>
          {/if}
        </section>

        <section class="jrm-sec">
          <div class="jrm-sec-head">
            <h4>{isEn() ? `2. Focus Today (${mustItems.length} · rec. up to ${effectiveLimit})` : `2. Главные на сегодня (${mustItems.length} · рек. до ${effectiveLimit})`}</h4>
            {#if mustItems.length > effectiveLimit}
              <button type="button" class="jrm-mini" onclick={() => void applyRitualTrimToWeek()}>
                {isEn() ? "Move unchecked → Week" : "Остальные → На неделю"}
              </button>
            {/if}
          </div>
          {#if mustItems.length > effectiveLimit}
            <div class="jrm-muted">
              {isEn()
                ? `Check up to ${effectiveLimit} tasks to keep for today. The "Goal" pill marks 1 meaningful morning task separately.`
                : `Отметьте галочками до ${effectiveLimit} дел на сегодня. Кнопка «К цели» отдельно помечает 1 важное дело на утро.`}
            </div>
          {/if}
          <div class="jrm-list">
            {#each mustItems.slice(0, 12) as it (it.uid)}
              {@const pTitle = it.parent_uid ? parentTitleMap.get(it.parent_uid) : null}
              <div class="jrm-row">
                {#if mustItems.length > effectiveLimit}
                  <input
                    type="checkbox"
                    checked={Boolean(keepSelection[it.uid])}
                    aria-label={isEn() ? "Keep for today" : "Оставить на сегодня"}
                    onchange={(e) => {
                      keepSelection = { ...keepSelection, [it.uid]: (e.currentTarget as HTMLInputElement).checked };
                    }}
                  />
                {/if}
                <div class="jrm-row-text">
                  <span class="truncate jrm-row-title">{it.title}</span>
                  {#if pTitle}<span class="jrm-parent truncate">← {pTitle}</span>{/if}
                </div>
                <button
                  type="button"
                  class="jrm-mini"
                  class:goal-on={Boolean(it.is_green)}
                  onclick={async () => {
                    const nextGreen = !it.is_green;
                    mustItems = mustItems
                      .map((x) => (x.uid === it.uid ? { ...x, is_green: nextGreen } : x))
                      .sort((a, b) => Number(Boolean(b.is_green)) - Number(Boolean(a.is_green)));
                    selectedGreenUid = nextGreen ? it.uid : null;
                    await api.setItemJediFlags({ uid: it.uid, isGreen: nextGreen });
                    await store.refreshAfterMutation(it.uid, false, true);
                  }}
                  title={t("jediGreenHint")}
                ><span class="jrm-green-dot" class:on={Boolean(it.is_green)}></span><span>{isEn() ? "Goal" : "К цели"}</span></button>
                <button
                  type="button"
                  class="jrm-mini"
                  title={isEn() ? "Move to This Week" : "Перенести в «На этой неделе»"}
                  onclick={async () => {
                    mustItems = mustItems.filter((x) => x.uid !== it.uid);
                    await api.moveItemJediBox(it.uid, "can_week");
                    await store.refreshAfterMutation(it.uid, false, true);
                  }}
                >{isEn() ? "To week" : "На неделю"}</button>
              </div>
            {:else}
              <div class="jrm-muted">{t("emptyTasks")}</div>
            {/each}
          </div>
          {#if inboxItems.length > 0 || weekPoolItems.length > 0}
            <div style="display:flex;flex-wrap:wrap;gap:6px;margin-top:8px;">
              {#if inboxItems.length > 0}
                <button type="button" class="jrm-mini" onclick={() => (morningInboxOpen = !morningInboxOpen)}>
                  {morningInboxOpen ? "▾" : "▸"} {isEn() ? `Inbox (${inboxItems.length})` : `Входящие (${inboxItems.length})`}
                </button>
              {/if}
              {#if weekPoolItems.length > 0}
                <button type="button" class="jrm-mini" onclick={() => (morningWeekOpen = !morningWeekOpen)}>
                  {morningWeekOpen ? "▾" : "▸"} {isEn() ? `This Week (${weekPoolItems.length})` : `На этой неделе (${weekPoolItems.length})`}
                </button>
              {/if}
            </div>
            {#if morningInboxOpen && inboxItems.length > 0}
              <div class="jrm-list" style="margin-top:6px;">
                {#each inboxItems.slice(0, 6) as ib (ib.uid)}
                  <div class="jrm-row wrap-acts">
                    <span class="truncate jrm-row-title">{ib.title}</span>
                    <div class="jrm-row-btns">
                      <button type="button" class="jrm-mini" onclick={() => void promoteToMustToday(ib, true)}>{isEn() ? "+ Today" : "+ Сегодня"}</button>
                      <button type="button" class="jrm-mini" onclick={() => void moveInboxToWeek(ib.uid)}>{isEn() ? "Week" : "Неделя"}</button>
                      <button
                        type="button"
                        class="jrm-mini"
                        onclick={async () => {
                          await api.moveItemJediBox(ib.uid, "later");
                          inboxItems = inboxItems.filter((x) => x.uid !== ib.uid);
                          await store.refreshAfterMutation(ib.uid, false, true);
                        }}
                      >{isEn() ? "Later" : "Позже"}</button>
                    </div>
                  </div>
                {/each}
              </div>
            {/if}
            {#if morningWeekOpen && weekPoolItems.length > 0}
              <div class="jrm-list" style="margin-top:6px;">
                {#each weekPoolItems.slice(0, 8) as wk (wk.uid)}
                  <div class="jrm-row wrap-acts">
                    <span class="truncate jrm-row-title">{wk.title}</span>
                    <button type="button" class="jrm-mini" onclick={() => void promoteToMustToday(wk, false)}>
                      {isEn() ? "+ To Must Today" : "+ В главные"}
                    </button>
                  </div>
                {/each}
              </div>
            {/if}
          {/if}
        </section>

        <section class="jrm-sec" style="padding-top:4px;">
          <label class="jrm-muted" style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
            <span>{isEn() ? "15m target:" : "Цель на 15 мин:"}</span>
            <select
              bind:value={focus15TargetUid}
              style="flex:1;min-width:170px;height:28px;border-radius:7px;border:1px solid var(--border-default);background:var(--bg-void);color:var(--ink-primary);font-size:12px;padding:0 8px;"
            >
              <option value="__planning__">{isEn() ? "Morning Start / Planning" : "Утренний старт / Планирование"}</option>
              {#each mustItems as mi (mi.uid)}
                <option value={mi.uid}>{mi.is_green ? "● " : ""}{mi.title}</option>
              {/each}
            </select>
          </label>
        </section>

        <div class="jrm-cta-row">
          <button type="button" class="jrm-btn pri" onclick={() => void startFocus15()}>
            <Icon name="pomodoro" size={14} />
            <span>
              {#if focus15TargetUid === "__planning__"}
                {isEn() ? "Start 15m · Planning" : "Начать 15 мин · Планирование"}
              {:else}
                {@const tObj = mustItems.find((i) => i.uid === focus15TargetUid)}
                {isEn() ? `Start 15m · ${tObj?.title?.slice(0, 22) ?? "Task"}` : `15 мин · ${tObj?.title?.slice(0, 22) ?? "Задача"}`}
              {/if}
            </span>
          </button>
          <button type="button" class="jrm-btn" onclick={closeModal}>{t("done")}</button>
        </div>
      {:else if activeTab === "evening"}
        <section class="jrm-sec">
          <div class="jrm-sec-head">
            <h4>{isEn() ? "1. Empty your mind (90s)" : "1. Выгрузка мыслей во Входящие (90с)"}</h4>
            {#if timerSnap?.kind === "crowbar_90s"}
              <span class="jrm-clock tabular">{fmtClock(timerSnap.remaining_secs)}</span>
            {:else}
              <button type="button" class="jrm-mini" onclick={() => void startTimer("crowbar_90s")}>
                {isEn() ? "Start 90s" : "Старт 90с"}
              </button>
            {/if}
          </div>
          <form class="jrm-inline-form" onsubmit={(e) => void submitDump(e)}>
            <input type="text" bind:value={dumpDraft} placeholder={isEn() ? "Drop a thought (Enter)…" : "Записать мысль (Enter)…"} />
            <button type="submit" class="jrm-btn pri">{t("add")}</button>
          </form>
        </section>

        <section class="jrm-sec">
          <h4>{isEn() ? "2. Quick triage of remaining Focus Today" : "2. Остатки «Главных на сегодня»"}</h4>
          <div class="jrm-list">
            {#each mustItems.slice(0, 8) as it (it.uid)}
              {@const pTitle = it.parent_uid ? parentTitleMap.get(it.parent_uid) : null}
              <div class="jrm-row wrap-acts">
                <div class="jrm-row-text">
                  <span class="truncate jrm-row-title">{it.title}</span>
                  {#if pTitle}<span class="jrm-parent truncate">← {pTitle}</span>{/if}
                </div>
                <div class="jrm-row-btns">
                  <button type="button" class="jrm-mini" title={isEn() ? "Mark done" : "Отметить выполненной"} onclick={async () => { await store.toggleComplete(it.uid); await hydrate(); }}>
                    {isEn() ? "Done" : "Выполнено"}
                  </button>
                  <button
                    type="button"
                    class="jrm-mini"
                    title={isEn() ? "Move to This Week" : "Перенести в «На этой неделе»"}
                    onclick={async () => {
                      mustItems = mustItems.filter((x) => x.uid !== it.uid);
                      await api.moveItemJediBox(it.uid, "can_week");
                      await store.refreshAfterMutation(it.uid, false, true);
                    }}
                  >{isEn() ? "To week" : "На неделю"}</button>
                  <button
                    type="button"
                    class="jrm-mini"
                    title={isEn() ? "Defer for 7 days into Later" : "Отложить на 7 дней в «Позже»"}
                    onclick={async () => {
                      mustItems = mustItems.filter((x) => x.uid !== it.uid);
                      await api.moveItemJediBox(it.uid, "later", Date.now() + 7 * 86_400_000);
                      await store.refreshAfterMutation(it.uid, false, true);
                      store.showToast(isEn() ? "Moved to Later (+7 days)" : "Отложено в «Позже» (+7 дней)");
                    }}
                  >{isEn() ? "Later (1w)" : "Отложить на 1 нед"}</button>
                  <button
                    type="button"
                    class="jrm-mini"
                    title={isEn() ? "Cancel without deleting (Won't Do)" : "Отменить без удаления («Не буду»)"}
                    onclick={async () => {
                      await api.setItemStatus(it.uid, "cancelled");
                      await hydrate();
                      await store.refreshAfterMutation(it.uid);
                    }}
                  >{isEn() ? "Cancel" : "Отменить"}</button>
                </div>
              </div>
            {:else}
              <div class="jrm-muted">✓ {isEn() ? "All clear for today!" : "На сегодня всё чисто!"}</div>
            {/each}
          </div>
        </section>

        <section class="jrm-sec">
          <h4>{t("jediDoneTodayPraise").replace("{n}", String(store.jediMetrics?.completed_today_count ?? 0))}</h4>
          <div class="jrm-done-wrap">
            {#each (store.jediMetrics?.completed_today_items ?? []).slice(0, 6) as d (d.uid)}
              <span class="jrm-done-pill truncate">✓ {d.title}</span>
            {:else}
              <span class="jrm-muted">{isEn() ? "Rest matters too." : "Отдых тоже важен."}</span>
            {/each}
          </div>
          <div class="jrm-inline-form" style="margin-top:8px;">
            <input type="text" bind:value={gratitudeDraft} placeholder={t("jediGratitudePlaceholder")} />
            <button type="button" class="jrm-btn" onclick={() => void saveGratitude()}>{t("save")}</button>
          </div>
        </section>
      {:else}
        <div class="jrm-weekly-bar">
          <div class="jrm-step-pills">
            {#each [1, 2, 3, 4, 5, 6] as s (s)}
              <button type="button" class="jrm-step-p" class:active={weeklyStep === s} onclick={() => (weeklyStep = s)}>{s}</button>
            {/each}
          </div>
          <div class="jrm-timer-ctrl">
            <span class="jrm-clock tabular">
              {timerSnap?.kind === "review_15m"
                ? fmtClock(timerSnap.remaining_secs)
                : reviewPausedSecs !== null
                  ? fmtClock(reviewPausedSecs)
                  : "15:00"}
            </span>
            {#if timerSnap?.kind === "review_15m"}
              <button type="button" class="jrm-mini" onclick={() => void pauseReviewTimer()}>
                {isEn() ? "Pause" : "Пауза"}
              </button>
            {:else}
              <button
                type="button"
                class="jrm-mini"
                onclick={() => void startTimer("review_15m", reviewPausedSecs ?? 900)}
              >
                {reviewPausedSecs !== null ? (isEn() ? "Resume" : "Продолжить") : (isEn() ? "Start" : "Старт")}
              </button>
            {/if}
            {#if timerSnap?.kind === "review_15m" || reviewPausedSecs !== null}
              <button type="button" class="jrm-mini" onclick={() => void resetReviewTimer()}>
                {isEn() ? "Reset" : "Сброс"}
              </button>
            {/if}
          </div>
        </div>

        {#if weeklyTimerDone}
          <div class="jrm-calm-note" style="display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap;">
            <span>{isEn() ? "15 min is up! Stop calmly and schedule any leftovers." : "15 минут вышли! Остановитесь спокойно и перенесите остатки."}</span>
            <button type="button" class="jrm-btn pri" onclick={() => void spawnLeftoverWeeklyTask()}>
              {isEn() ? "+ Task for leftovers" : "+ Задача на остатки"}
            </button>
          </div>
        {/if}

        <section class="jrm-sec">
          {#if weeklyStep === 1}
            <h4>{isEn() ? `1. Oldest Inbox items (${inboxItems.length})` : `1. Старейшие Входящие (${inboxItems.length})`}</h4>
            <div class="jrm-muted">
              {isEn()
                ? "Sorted oldest-first so nothing sits forgotten. Move real tasks into This Week or mark already finished."
                : "Показаны самые старые записи сверху: перенесите нужное в «На этой неделе» (уйдёт из Входящих) или отметьте выполненным."}
            </div>
            <div class="jrm-list">
              {#each inboxItems.slice(0, 6) as it (it.uid)}
                <div class="jrm-row wrap-acts">
                  <span class="truncate jrm-row-title">{it.title}</span>
                  <div class="jrm-row-btns">
                    <button
                      type="button"
                      class="jrm-mini"
                      title={isEn() ? "Move out of Inbox into This Week" : "Вывести из Входящих в «На этой неделе»"}
                      onclick={() => void moveInboxToWeek(it.uid)}
                    >{isEn() ? "To week" : "На неделю"}</button>
                    <button
                      type="button"
                      class="jrm-mini"
                      title={isEn() ? "Mark done" : "Отметить выполненной"}
                      onclick={async () => { await store.toggleComplete(it.uid); await hydrate(); }}
                    >{isEn() ? "Done" : "Выполнено"}</button>
                  </div>
                </div>
              {:else}
                <div class="jrm-muted">✨ {isEn() ? "Inbox is empty." : "Входящие пусты."}</div>
              {/each}
            </div>
          {:else if weeklyStep === 2}
            <h4>{isEn() ? `2. Active projects (${projectsItems.length})` : `2. Активные проекты (${projectsItems.length})`}</h4>
            <div class="jrm-muted">
              {isEn()
                ? "Active non-paused projects. Open to add 1 simple weekly step, or pause for 2 weeks to keep focus light."
                : "Активные проекты без паузы: откройте, чтобы добавить 1 простой шаг на неделю, или поставьте на паузу на 2 недели."}
            </div>
            <div class="jrm-list">
              {#each projectsItems.slice(0, 8) as p (p.uid)}
                {@const pParent = p.parent_uid ? parentTitleMap.get(p.parent_uid) : null}
                <div class="jrm-row wrap-acts">
                  <div class="jrm-row-text">
                    <span class="truncate jrm-row-title">{p.title}</span>
                    {#if pParent}<span class="jrm-parent truncate">← {pParent}</span>{/if}
                  </div>
                  <div class="jrm-row-btns">
                    <button type="button" class="jrm-mini" onclick={() => { closeModal(); store.activeTab = "tasks"; void store.selectItem(p.uid); }}>
                      {isEn() ? "Open" : "Открыть"}
                    </button>
                    <button
                      type="button"
                      class="jrm-mini"
                      title={isEn() ? "Pause project for 2 weeks" : "Отложить проект на паузу на 2 недели"}
                      onclick={async () => {
                        await api.setItemJediFlags({ uid: p.uid, deferUntilMs: Date.now() + 14 * 86_400_000 });
                        await hydrate();
                        await store.refreshAfterMutation(p.uid);
                        store.showToast(isEn() ? "Project paused for 2 weeks" : "Проект отложен на 2 нед");
                      }}
                    >{isEn() ? "Pause 2 weeks" : "Отложить на 2 нед"}</button>
                  </div>
                </div>
              {:else}
                <div class="jrm-muted">{t("emptyTasks")}</div>
              {/each}
            </div>
          {:else if weeklyStep === 3}
            <h4>{isEn() ? "3. Calendar: next 14 days" : "3. Календарь на 14 дней вперёд"}</h4>
            <div class="jrm-muted">
              {isEn()
                ? "Timed meetings and hard commitments for the next 2 weeks. Click any entry to open."
                : "Встречи и задачи с точным временем на ближайшие 2 недели. Нажмите на строку, чтобы открыть."}
            </div>
            <div class="jrm-list">
              {#each upcomingEvents as ev (ev.startAt + ev.title)}
                <button
                  type="button"
                  class="jrm-row jrm-row-click"
                  onclick={() => {
                    closeModal();
                    if (ev.itemUid) {
                      store.activeTab = "tasks";
                      void store.selectItem(ev.itemUid);
                    } else {
                      store.activeTab = "calendar";
                    }
                  }}
                >
                  <span class="jrm-clock tabular">{new Date(ev.startAt).toLocaleDateString(localeCode(), { day: "2-digit", month: "2-digit" })}</span>
                  <span class="truncate jrm-row-title">{ev.title}</span>
                  <Icon name="chevron-right" size={12} color="var(--ink-muted)" />
                </button>
              {:else}
                <div class="jrm-muted">{isEn() ? "No timed events ahead." : "Ближайших встреч со временем нет."}</div>
              {/each}
            </div>
          {:else if weeklyStep === 4}
            <h4>{isEn() ? "4. Three oldest backlog items" : "4. 3 самые старые задачи из «Позже» / «Хвостов»"}</h4>
            <div class="jrm-muted">
              {isEn()
                ? "Oldest open items still sitting in your list. Decide gently: pull to This Week, defer 2 weeks, or cancel."
                : "Самые старые невыполненные дела. Спокойно решите: вернуть на неделю, отложить на 2 недели или отменить без удаления."}
            </div>
            <div class="jrm-list">
              {#each (store.jediMetrics?.oldest_prune_candidates ?? []).slice(0, 3) as cand (cand.uid)}
                {@const candParent = cand.parent_uid ? parentTitleMap.get(cand.parent_uid) : null}
                <div class="jrm-row wrap-acts">
                  <div class="jrm-row-text">
                    <span class="truncate jrm-row-title">{cand.title}</span>
                    <span class="jrm-parent truncate">
                      {cand.age_days}{isEn() ? "d old" : " дн."}{candParent ? ` · ← ${candParent}` : ""}
                    </span>
                  </div>
                  <div class="jrm-row-btns">
                    <button
                      type="button"
                      class="jrm-mini"
                      title={isEn() ? "Pull into This Week" : "Вернуть в «На этой неделе»"}
                      onclick={async () => {
                        await api.moveItemJediBox(cand.uid, "can_week");
                        await store.refreshAfterMutation(cand.uid, false, true);
                        store.showToast(isEn() ? "Moved to This Week" : "Перенесено в «На этой неделе»");
                      }}
                    >{isEn() ? "To week" : "На неделю"}</button>
                    <button
                      type="button"
                      class="jrm-mini"
                      title={isEn() ? "Defer for 2 weeks in Later" : "Отложить на 2 недели в «Позже»"}
                      onclick={async () => {
                        await api.moveItemJediBox(cand.uid, "later", Date.now() + 14 * 86_400_000);
                        await store.refreshAfterMutation(cand.uid, false, true);
                        store.showToast(isEn() ? "Deferred 2 weeks in Later" : "Отложено на 2 нед в «Позже»");
                      }}
                    >{isEn() ? "Defer 2 weeks" : "Отложить на 2 нед"}</button>
                    <button
                      type="button"
                      class="jrm-mini"
                      title={isEn() ? "Cancel without deleting (Won't Do)" : "Отменить без удаления («Не буду»)"}
                      onclick={async () => {
                        await api.setItemStatus(cand.uid, "cancelled");
                        await store.refreshAfterMutation(cand.uid);
                      }}
                    >{isEn() ? "Cancel" : "Отменить"}</button>
                  </div>
                </div>
              {:else}
                <div class="jrm-muted">{t("emptyTasks")}</div>
              {/each}
            </div>
          {:else if weeklyStep === 5}
            <h4>{isEn() ? "5. Check goals & simple joys" : "5. Проверка «🟢 К цели» и карты радости"}</h4>
            <p class="jrm-muted">
              {isEn()
                ? "Do you have at least 1–2 meaningful goal tasks and something pleasant planned for yourself?"
                : "Есть ли на этой неделе 1–2 задачи «🟢 К цели» и хотя бы одна простая радость для себя?"}
            </p>
            <div class="jrm-cta-row">
              <button type="button" class="jrm-btn" onclick={() => void openWishlistOrJoy("wishlist")}>
                🟢 {isEn() ? "Open goals & wishlist" : "Открыть список желаний"}
              </button>
              <button type="button" class="jrm-btn" onclick={() => void openWishlistOrJoy("joy")}>
                {t("jediJoyMapBtn")}
              </button>
            </div>
          {:else}
            {@const nd = store.jediMetrics?.net_delta_7d}
            <h4>{isEn() ? "6. Weekly summary" : "6. Итоги недели"}</h4>
            <div class="jrm-muted">
              {isEn()
                ? "Compare tasks added vs closed over the last 7 days to keep your load realistic."
                : "Сравнение добавленных и закрытых задач за последние 7 дней помогает не копить перегруз."}
            </div>
            {#if nd}
              <div class="jrm-summary-grid">
                <div class="jrm-stat"><span>{isEn() ? "Added (7d)" : "Добавлено (7д)"}</span><strong class="tabular">{nd.created_7d}</strong></div>
                <div class="jrm-stat"><span>{isEn() ? "Closed (7d)" : "Закрыто (7д)"}</span><strong class="tabular">{nd.completed_7d + nd.cancelled_7d}</strong></div>
                <div class="jrm-stat"><span>{isEn() ? "Balance" : "Баланс"}</span><strong class="tabular">{nd.net_delta > 0 ? `+${nd.net_delta}` : nd.net_delta}</strong></div>
              </div>
            {/if}
            <div class="jrm-cta-row">
              <button type="button" class="jrm-btn pri" onclick={() => void markWeeklyComplete()}>
                {isEn() ? "Complete weekly review" : "Завершить обзор недели"}
              </button>
              {#if aiReady}
                <button
                  type="button"
                  class="jrm-btn"
                  onclick={() => {
                    closeModal();
                    store.openAiPanel(
                      "statistics",
                      null,
                      isEn() ? "Weekly summary" : "Итоги недели",
                      isEn()
                        ? "Review my weekly balance (inflow vs outflow over 7 days) and backlog age. Give 2–3 calm, practical suggestions for next week."
                        : "Разбери итоги недели: баланс притока и оттока за 7 дней и возраст задач. Дай 2–3 спокойные практичные рекомендации на следующую неделю.",
                      false,
                    );
                  }}
                >{t("jediWithAiBtn")}</button>
              {/if}
            </div>
          {/if}
        </section>

        <div class="jrm-cta-row" style="justify-content:space-between;">
          <button type="button" class="jrm-btn" disabled={weeklyStep <= 1} onclick={() => (weeklyStep = Math.max(1, weeklyStep - 1))}>{t("back")}</button>
          {#if weeklyStep < 6}
            <button type="button" class="jrm-btn pri" onclick={() => (weeklyStep = Math.min(6, weeklyStep + 1))}>
              {isEn() ? "Next step →" : "Следующий шаг →"}
            </button>
          {/if}
        </div>
      {/if}
    </div>
  </div>
</div>

<style>
  .jrm-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(6, 6, 12, 0.72);
    backdrop-filter: blur(4px);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 1380;
    padding: 12px;
  }
  .jrm-card {
    width: min(640px, 100%);
    max-height: 90dvh;
    background: var(--bg-overlay);
    border: 1px solid var(--border-default);
    border-radius: 14px;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    overflow: hidden;
  }
  .jrm-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .jrm-head-acts {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }
  .jrm-seg {
    display: inline-flex;
    flex-wrap: wrap;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 99px;
    padding: 3px;
    gap: 2px;
    min-width: 0;
  }
  .jrm-seg button {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 11px;
    border-radius: 99px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--ink-secondary);
    font-size: 12px;
    cursor: pointer;
    white-space: nowrap;
  }
  .jrm-seg button:hover {
    color: var(--ink-primary);
  }
  .jrm-seg button.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
    font-weight: 600;
  }
  .jrm-rem-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 9px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    color: var(--ink-secondary);
    font-size: 11.5px;
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    flex-shrink: 0;
  }
  .jrm-rem-btn:hover {
    background: var(--bg-interactive);
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .jrm-x {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    color: var(--ink-muted);
    flex-shrink: 0;
  }
  .jrm-x:hover { background: var(--bg-interactive); color: var(--ink-primary); }
  .jrm-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .jrm-sec {
    padding: 12px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .jrm-sec h4 { margin: 0; font-size: 13px; font-weight: 600; color: var(--ink-primary); }
  .jrm-sec-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .jrm-muted { font-size: 12px; color: var(--ink-muted); line-height: 1.4; }
  .jrm-energy-row { display: inline-flex; flex-wrap: wrap; gap: 6px; }
  .jrm-chip {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 6px 14px;
    border-radius: 8px;
    border: 1px solid var(--border-default);
    background: transparent;
    color: var(--ink-secondary);
    font-size: 12.5px;
    cursor: pointer;
  }
  .jrm-chip:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .jrm-chip.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
    font-weight: 600;
  }
  .jrm-dot {
    width: 8px;
    height: 8px;
    border-radius: 999px;
    flex-shrink: 0;
  }
  .jrm-dot.tired { background: var(--warn); }
  .jrm-dot.ok { background: var(--info); }
  .jrm-dot.fresh { background: var(--ok); }
  .jrm-green-dot {
    width: 9px;
    height: 9px;
    border-radius: 999px;
    border: 1.5px solid var(--ink-muted);
    background: transparent;
    flex-shrink: 0;
  }
  .jrm-green-dot.on {
    background: #22c55e;
    border-color: #22c55e;
  }
  .jrm-calm-note {
    padding: 8px 10px;
    border-radius: 8px;
    background: rgba(34, 197, 94, 0.1);
    border: 1px solid rgba(34, 197, 94, 0.3);
    font-size: 12px;
    color: var(--ink-primary);
  }
  .jrm-list { display: flex; flex-direction: column; gap: 2px; max-height: 36dvh; overflow-y: auto; }
  .jrm-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
    padding: 7px 8px;
    border-radius: 8px;
    background: transparent;
    border: 1px solid transparent;
    border-bottom-color: var(--border-subtle);
    font-size: 12.5px;
    color: var(--ink-primary);
  }
  .jrm-row:hover { background: var(--bg-interactive); }
  .jrm-row:last-child { border-bottom-color: transparent; }
  .jrm-row.wrap-acts { flex-wrap: wrap; justify-content: space-between; }
  .jrm-row-click { width: 100%; text-align: left; cursor: pointer; }
  .jrm-row-click:hover { border-color: var(--accent-border); }
  .jrm-row-text { flex: 1; min-width: 150px; display: flex; flex-direction: column; gap: 1px; }
  .jrm-row-title { flex: 1; min-width: 0; color: var(--ink-primary); }
  .jrm-parent { font-size: 11px; color: var(--ink-muted); }
  .jrm-row-btns { display: inline-flex; flex-wrap: wrap; gap: 4px; flex-shrink: 0; }
  .jrm-mini {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 9px;
    border-radius: 6px;
    font-size: 11px;
    background: transparent;
    border: 1px solid var(--border-default);
    color: var(--ink-secondary);
    white-space: nowrap;
    cursor: pointer;
  }
  .jrm-mini:hover { background: var(--bg-interactive); border-color: var(--accent-border); color: var(--ink-primary); }
  .jrm-mini.goal-on { border-color: rgba(34, 197, 94, 0.5); background: rgba(34, 197, 94, 0.14); color: #22c55e; font-weight: 600; }
  .jrm-inline-form { display: flex; gap: 6px; flex-wrap: wrap; }
  .jrm-inline-form input {
    flex: 1;
    min-width: 180px;
    height: 32px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--border-default);
    background: var(--bg-canvas);
    color: var(--ink-primary);
    font-size: 12.5px;
  }
  .jrm-done-wrap { display: flex; flex-wrap: wrap; gap: 5px; }
  .jrm-done-pill {
    max-width: 100%;
    padding: 3px 8px;
    border-radius: 999px;
    background: rgba(34, 197, 94, 0.12);
    border: 1px solid rgba(34, 197, 94, 0.3);
    font-size: 11.5px;
    color: #22c55e;
  }
  .jrm-weekly-bar { display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-wrap: wrap; }
  .jrm-timer-ctrl { display: inline-flex; align-items: center; gap: 6px; }
  .jrm-step-pills { display: flex; gap: 4px; }
  .jrm-step-p {
    width: 26px;
    height: 24px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--ink-muted);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }
  .jrm-step-p.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }
  .jrm-clock {
    font-size: 12px;
    font-weight: 600;
    color: var(--accent-text);
    white-space: nowrap;
  }
  .jrm-summary-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 8px;
  }
  .jrm-stat {
    padding: 8px;
    border-radius: 8px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 11px;
    color: var(--ink-muted);
  }
  .jrm-stat strong { font-size: 16px; color: var(--ink-primary); }
  .jrm-cta-row { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
  .jrm-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 7px 14px;
    border-radius: 8px;
    border: 1px solid var(--border-default);
    background: var(--bg-interactive);
    color: var(--ink-primary);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
  }
  .jrm-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .jrm-btn.pri {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
    color: var(--btn-primary-fg);
    font-weight: 600;
  }
  @media (max-width: 560px) {
    .jrm-card {
      padding: 12px;
      gap: 10px;
    }
    .jrm-head {
      gap: 6px;
    }
    .jrm-seg {
      flex: 1 1 auto;
      flex-wrap: nowrap;
      overflow-x: auto;
      padding: 2px;
      gap: 1px;
    }
    .jrm-seg button {
      padding: 4px 7px;
      font-size: 11px;
      gap: 3px;
      flex: 0 0 auto;
    }
    .jrm-rem-btn {
      padding: 0 7px;
      font-size: 11px;
    }
    .jrm-row {
      flex-wrap: wrap;
      gap: 6px;
    }
    .jrm-row-text {
      flex: 1 1 calc(100% - 28px);
      min-width: 0;
    }
    .jrm-row-btns {
      flex: 1 0 100%;
      justify-content: flex-start;
    }
  }
  :global(html.is-mobile-ui) .jrm-seg {
    flex: 1 1 auto;
    flex-wrap: nowrap;
    overflow-x: auto;
    padding: 2px;
  }
  :global(html.is-mobile-ui) .jrm-seg button {
    padding: 4px 7px;
    font-size: 11px;
    gap: 3px;
    flex: 0 0 auto;
  }
  :global(html.is-mobile-ui) .jrm-row {
    flex-wrap: wrap;
    gap: 6px;
  }
  :global(html.is-mobile-ui) .jrm-row-text {
    flex: 1 1 calc(100% - 28px);
    min-width: 0;
  }
  :global(html.is-mobile-ui) .jrm-row-btns {
    flex: 1 0 100%;
    justify-content: flex-start;
  }
</style>
