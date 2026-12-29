<script lang="ts">
  import { api, isTauriRuntime, type ExternalCalendarEventDto, type ItemSummaryDto } from "../api";
  import { formatDateByPrefs, formatTimeByPrefs, getLunarDayLabel } from "../dateFormat";
  import { popoverScope } from "../popover.svelte";
  import { isEn, localeCode, t } from "../i18n.svelte";
  import { platform } from "../platform.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    standalone?: boolean;
    active?: boolean;
  }

  let { standalone = false, active = true }: Props = $props();

  type CalMode = "month" | "week" | "day" | "timeline";
  let mode = $state<CalMode>("month");
  let anchor = $state(new Date());
  let includeCompleted = $state(true);
  let calItems = $state.raw<ItemSummaryDto[]>([]);
  let extEvents = $state.raw<ExternalCalendarEventDto[]>([]);
  let draggedUid = $state<string | null>(null);
  let overflowDay = $state<string | null>(null);
  let addingDayKey = $state<string | null>(null);
  let addingTitle = $state("");
  let calGridHeight = $state(680);
  let selectedDayKey = $state(store.todayKey);
  let calTouchStartX = 0;
  let calTouchStartY = 0;

  // BL-099: Desktop 24h time-blocking state
  const TB_MIN_HOUR_H = 28;
  const TB_MAX_HOUR_H = 120;
  const TB_LS_KEY = "ticklite_cal_hour_height";
  function readSavedHourHeight(): number {
    try {
      const fromPrefs = store.appPrefs.calendar_hour_height;
      if (typeof fromPrefs === "number" && fromPrefs >= TB_MIN_HOUR_H && fromPrefs <= TB_MAX_HOUR_H) {
        return Math.round(fromPrefs);
      }
      const raw = typeof localStorage !== "undefined" ? Number(localStorage.getItem(TB_LS_KEY)) : NaN;
      if (Number.isFinite(raw) && raw >= TB_MIN_HOUR_H && raw <= TB_MAX_HOUR_H) return Math.round(raw);
    } catch {
      // ignore storage errors
    }
    return 56;
  }
  let hourHeight = $state<number>(readSavedHourHeight());
  let allDayExpanded = $state(true);
  let nowMinutes = $state(new Date().getHours() * 60 + new Date().getMinutes());
  let tbScrollEl = $state<HTMLDivElement | null>(null);
  let tbColsEl = $state<HTMLDivElement | null>(null);
  let tbAllDayColsEl = $state<HTMLDivElement | null>(null);
  let lastAutoScrollMode = "";
  let zoomActive = $state(false);
  let zoomWheelTimer: ReturnType<typeof setTimeout> | null = null;
  let tbCreateDraft = $state<{ dayIdx: number; startMin: number; endMin: number; title: string } | null>(null);
  let tbGhost = $state<{
    type: "move" | "resize-start" | "resize-end" | "create";
    dayIdx: number;
    startMin: number;
    endMin: number;
    title: string;
    color: string;
  } | null>(null);
  let allDayDragOverIdx = $state<number | null>(null);
  let isDesktopUi = $state(
    typeof document !== "undefined" ? !document.documentElement.classList.contains("is-mobile-ui") : true,
  );

  $effect(() => {
    if (typeof document === "undefined") return;
    const sync = () => {
      isDesktopUi = !document.documentElement.classList.contains("is-mobile-ui");
    };
    sync();
    const obs = new MutationObserver(sync);
    obs.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
    return () => obs.disconnect();
  });

  $effect(() => {
    const p = store.appPrefs.calendar_hour_height;
    if (!zoomActive && typeof p === "number" && p >= TB_MIN_HOUR_H && p <= TB_MAX_HOUR_H) {
      hourHeight = Math.round(p);
    }
  });

  $effect(() => {
    const iv = setInterval(() => {
      const n = new Date();
      nowMinutes = n.getHours() * 60 + n.getMinutes();
    }, 30_000);
    return () => clearInterval(iv);
  });

  $effect(() => {
    if (!active || !isDesktopUi || (mode !== "week" && mode !== "day")) {
      lastAutoScrollMode = "";
      return;
    }
    if (tbScrollEl && lastAutoScrollMode !== mode) {
      lastAutoScrollMode = mode;
      const targetHour = Math.max(6, Math.min(18, Math.floor(nowMinutes / 60) - 2));
      tbScrollEl.scrollTop = Math.max(0, targetHour * hourHeight - 24);
    }
  });

  function persistHourHeight(nextH: number) {
    const clamped = Math.max(TB_MIN_HOUR_H, Math.min(TB_MAX_HOUR_H, Math.round(nextH)));
    hourHeight = clamped;
    try {
      localStorage.setItem(TB_LS_KEY, String(clamped));
    } catch {
      // ignore
    }
    void store.saveAppPrefs({ calendar_hour_height: clamped });
  }

  function startAxisZoomDrag(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    const startY = e.clientY;
    const startH = hourHeight;
    const sc = tbScrollEl;
    const anchorMin = sc ? ((sc.scrollTop + sc.clientHeight * 0.3) / startH) * 60 : 8 * 60;
    zoomActive = true;
    const onMove = (ev: PointerEvent) => {
      const dy = ev.clientY - startY;
      const next = Math.max(TB_MIN_HOUR_H, Math.min(TB_MAX_HOUR_H, Math.round(startH + dy * 0.35)));
      if (next !== hourHeight) {
        hourHeight = next;
        if (sc) {
          sc.scrollTop = Math.max(0, (anchorMin / 60) * next - sc.clientHeight * 0.3);
        }
      }
    };
    const onUp = () => {
      zoomActive = false;
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      persistHourHeight(hourHeight);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  }

  function onTbWheel(e: WheelEvent) {
    if (!e.ctrlKey) return;
    e.preventDefault();
    const sc = tbScrollEl;
    const oldH = hourHeight;
    const next = Math.max(TB_MIN_HOUR_H, Math.min(TB_MAX_HOUR_H, oldH + (e.deltaY < 0 ? 6 : -6)));
    if (next === oldH) return;
    const anchorMin = sc ? ((sc.scrollTop + e.offsetY) / oldH) * 60 : 8 * 60;
    hourHeight = next;
    if (sc) {
      sc.scrollTop = Math.max(0, (anchorMin / 60) * next - e.offsetY);
    }
    if (zoomWheelTimer) clearTimeout(zoomWheelTimer);
    zoomWheelTimer = setTimeout(() => persistHourHeight(hourHeight), 300);
  }

  function snap15(mins: number): number {
    return Math.max(0, Math.min(1440, Math.round(mins / 15) * 15));
  }

  function fmtMinHm(mins: number): string {
    const clamped = Math.max(0, Math.min(1440, Math.round(mins)));
    const h = clamped === 1440 ? 24 : Math.floor(clamped / 60);
    const m = clamped === 1440 ? 0 : clamped % 60;
    return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}`;
  }

  function dateWithMinutesIso(d: Date, mins: number): string {
    const clamped = Math.max(0, Math.min(1439, Math.round(mins)));
    return new Date(d.getFullYear(), d.getMonth(), d.getDate(), Math.floor(clamped / 60), clamped % 60, 0).toISOString();
  }

  function isItemAllDayForGrid(it: ItemSummaryDto): boolean {
    if (it.all_day) return true;
    if (!it.due_at) return true;
    const d = new Date(it.due_at);
    if (Number.isNaN(d.getTime())) return true;
    if (d.getHours() === 0 && d.getMinutes() === 0) {
      if (!it.start_at) return true;
      const s = new Date(it.start_at);
      if (Number.isNaN(s.getTime()) || (s.getHours() === 0 && s.getMinutes() === 0)) return true;
    }
    return false;
  }

  interface TbTimedBlock {
    key: string;
    isExt: boolean;
    item?: ItemSummaryDto;
    ext?: ExternalCalendarEventDto;
    title: string;
    startMin: number;
    endMin: number;
    lane: number;
    laneCount: number;
    bg: string;
    border: string;
    done: boolean;
  }

  function computeDayTimedBlocks(d: Date, items: ItemSummaryDto[], exts: ExternalCalendarEventDto[]): TbTimedBlock[] {
    const dayStartMs = new Date(d.getFullYear(), d.getMonth(), d.getDate(), 0, 0, 0).getTime();
    const raw: Omit<TbTimedBlock, "lane" | "laneCount">[] = [];
    for (const it of items) {
      if (isItemAllDayForGrid(it) || !it.due_at) continue;
      const due = new Date(it.due_at);
      if (Number.isNaN(due.getTime())) continue;
      const endMinRaw = Math.round((due.getTime() - dayStartMs) / 60_000);
      let startMinRaw = endMinRaw - 60;
      if (it.start_at) {
        const s = new Date(it.start_at);
        if (!Number.isNaN(s.getTime()) && s.getTime() < due.getTime()) {
          startMinRaw = Math.round((s.getTime() - dayStartMs) / 60_000);
        }
      }
      const startMin = Math.max(0, Math.min(1410, startMinRaw));
      const endMin = Math.max(startMin + 30, Math.min(1440, endMinRaw));
      raw.push({
        key: `t-${it.uid}`,
        isExt: false,
        item: it,
        title: it.title,
        startMin,
        endMin,
        bg: pillBg(it),
        border: pillBorder(it),
        done: it.status === "completed",
      });
    }
    for (const ev of exts) {
      if (ev.all_day) continue;
      const s = new Date(ev.start_at);
      const e = ev.end_at ? new Date(ev.end_at) : new Date(s.getTime() + 3_600_000);
      if (Number.isNaN(s.getTime())) continue;
      const startMin = Math.max(0, Math.min(1410, Math.round((s.getTime() - dayStartMs) / 60_000)));
      const endMin = Math.max(startMin + 30, Math.min(1440, Math.round((e.getTime() - dayStartMs) / 60_000)));
      raw.push({
        key: `e-${ev.id}`,
        isExt: true,
        ext: ev,
        title: ev.title,
        startMin,
        endMin,
        bg: ev.color ? `${ev.color}28` : "var(--accent-soft)",
        border: ev.color || "var(--chart-cyan, #00d2ff)",
        done: false,
      });
    }
    raw.sort((a, b) => a.startMin - b.startMin || b.endMin - a.endMin);
    const out: TbTimedBlock[] = [];
    let cluster: Omit<TbTimedBlock, "lane" | "laneCount">[] = [];
    let clusterEnd = -1;
    const flushCluster = () => {
      if (cluster.length === 0) return;
      const laneEnds: number[] = [];
      const placed = cluster.map((blk) => {
        let lane = laneEnds.findIndex((le) => le <= blk.startMin);
        if (lane === -1) {
          lane = laneEnds.length;
          laneEnds.push(blk.endMin);
        } else {
          laneEnds[lane] = blk.endMin;
        }
        return { ...blk, lane };
      });
      const laneCount = Math.max(1, laneEnds.length);
      for (const p of placed) out.push({ ...p, laneCount });
      cluster = [];
      clusterEnd = -1;
    };
    for (const blk of raw) {
      if (cluster.length > 0 && blk.startMin >= clusterEnd) flushCluster();
      cluster.push(blk);
      clusterEnd = Math.max(clusterEnd, blk.endMin);
    }
    flushCluster();
    return out;
  }

  async function persistItemSchedule(
    uid: string,
    startIso: string | null,
    dueIso: string,
    allDay: boolean,
  ) {
    try {
      const base = await api.getItemDetail(uid);
      if (!base) {
        await api.setItemDue(uid, dueIso, allDay);
      } else {
        await api.upsertItem({
          uid: base.uid,
          kind: base.kind,
          title: base.title,
          desc: base.desc,
          content: base.content ?? "",
          list_uid: base.list_uid,
          section_uid: base.section_uid,
          parent_uid: base.parent_uid,
          priority: base.priority,
          pinned: base.pinned,
          tags: base.tags,
          start_at: startIso,
          due_at: dueIso,
          all_day: allDay,
          timezone: base.timezone,
          repeat_rrule: base.repeat_rrule,
          reminders: base.reminders ?? [],
        });
      }
      store.invalidateCache();
      await store.refreshAfterMutation(uid);
      store.scheduleAutoSync();
      await loadRange(true);
    } catch (err) {
      store.showToast(isEn() ? `Schedule update failed: ${err}` : `Ошибка обновления времени: ${err}`);
      await loadRange(true);
    }
  }

  function pointerToDayIdx(clientX: number, fallbackIdx: number): number {
    if (!tbColsEl) return fallbackIdx;
    const rect = tbColsEl.getBoundingClientRect();
    if (rect.width <= 0 || gridDates.length === 0) return fallbackIdx;
    const frac = (clientX - rect.left) / rect.width;
    return Math.max(0, Math.min(gridDates.length - 1, Math.floor(frac * gridDates.length)));
  }

  function startBlockPointer(
    e: PointerEvent,
    type: "move" | "resize-start" | "resize-end",
    blk: TbTimedBlock,
    dayIdx: number,
  ) {
    if (e.button !== 0 || blk.isExt || !blk.item) return;
    e.stopPropagation();
    e.preventDefault();
    const item = blk.item;
    const origStart = blk.startMin;
    const origEnd = blk.endMin;
    const dur = Math.max(15, origEnd - origStart);
    const startX = e.clientX;
    const startY = e.clientY;
    let moved = false;
    let overAllDay = false;
    let curDayIdx = dayIdx;
    let curStart = origStart;
    let curEnd = origEnd;

    const onMove = (ev: PointerEvent) => {
      const dx = ev.clientX - startX;
      const dy = ev.clientY - startY;
      if (!moved && Math.abs(dx) < 4 && Math.abs(dy) < 4) return;
      moved = true;
      const deltaMin = Math.round(((dy / hourHeight) * 60) / 15) * 15;
      if (type === "move") {
        curDayIdx = pointerToDayIdx(ev.clientX, dayIdx);
        const adRect = tbAllDayColsEl?.getBoundingClientRect();
        overAllDay = Boolean(
          adRect &&
          ev.clientY >= adRect.top - 8 &&
          ev.clientY <= adRect.bottom + 8 &&
          ev.clientX >= adRect.left &&
          ev.clientX <= adRect.right,
        );
        if (overAllDay) {
          allDayDragOverIdx = curDayIdx;
          tbGhost = null;
          return;
        }
        allDayDragOverIdx = null;
        curStart = Math.max(0, Math.min(1440 - dur, snap15(origStart + deltaMin)));
        curEnd = Math.min(1440, curStart + dur);
      } else if (type === "resize-start") {
        curStart = Math.max(0, Math.min(origEnd - 15, snap15(origStart + deltaMin)));
        curEnd = origEnd;
      } else {
        curStart = origStart;
        curEnd = Math.max(origStart + 15, Math.min(1440, snap15(origEnd + deltaMin)));
      }
      tbGhost = {
        type,
        dayIdx: curDayIdx,
        startMin: curStart,
        endMin: curEnd,
        title: item.title,
        color: blk.border,
      };
    };

    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      const dropToAllDay = overAllDay ? allDayDragOverIdx : null;
      allDayDragOverIdx = null;
      tbGhost = null;
      if (!moved) {
        if (type === "move") openCalItem(item);
        return;
      }
      const targetDate = gridDates[dropToAllDay ?? curDayIdx];
      if (!targetDate) return;
      if (dropToAllDay !== null) {
        const dueIso = new Date(targetDate.getFullYear(), targetDate.getMonth(), targetDate.getDate(), 0, 0, 0).toISOString();
        void persistItemSchedule(item.uid, null, dueIso, true);
        return;
      }
      const sIso = dateWithMinutesIso(targetDate, curStart);
      const eIso = dateWithMinutesIso(targetDate, Math.min(1439, curEnd));
      void persistItemSchedule(item.uid, sIso, eIso, false);
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  }

  function startSlotCreatePointer(e: PointerEvent, dayIdx: number) {
    if (e.button !== 0 || tbCreateDraft) return;
    const colEl = e.currentTarget as HTMLElement;
    const rect = colEl.getBoundingClientRect();
    const anchorMin = Math.max(0, Math.min(1425, Math.floor((((e.clientY - rect.top) / hourHeight) * 60) / 15) * 15));
    const startY = e.clientY;
    let curStart = anchorMin;
    let curEnd = Math.min(1440, anchorMin + 60);

    const onMove = (ev: PointerEvent) => {
      if (Math.abs(ev.clientY - startY) < 6) return;
      const endMin = Math.max(0, Math.min(1440, Math.round((((ev.clientY - rect.top) / hourHeight) * 60) / 15) * 15));
      curStart = Math.min(anchorMin, endMin);
      curEnd = Math.max(curStart + 15, Math.max(anchorMin + 15, endMin));
      tbGhost = {
        type: "create",
        dayIdx,
        startMin: curStart,
        endMin: curEnd,
        title: isEn() ? "New task" : "Новая задача",
        color: "var(--accent-solid)",
      };
    };

    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      tbGhost = null;
      tbCreateDraft = { dayIdx, startMin: curStart, endMin: Math.max(curStart + 30, curEnd), title: "" };
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  }

  async function submitTbCreate(e: Event) {
    e.preventDefault();
    const draft = tbCreateDraft;
    tbCreateDraft = null;
    if (!draft || !draft.title.trim()) return;
    const targetDate = gridDates[draft.dayIdx];
    if (!targetDate) return;
    const startIso = dateWithMinutesIso(targetDate, draft.startMin);
    const dueIso = dateWithMinutesIso(targetDate, Math.min(1439, draft.endMin));
    const created = await store.quickAdd(draft.title.trim(), { dueAt: dueIso, allDay: false, ignoreViewContext: true });
    if (created && created.uid) {
      await persistItemSchedule(created.uid, startIso, dueIso, false);
    } else {
      await loadRange(true);
    }
  }

  function dropOnTimedColumn(e: DragEvent, dayIdx: number) {
    if (!draggedUid) return;
    const uid = draggedUid;
    draggedUid = null;
    const targetDate = gridDates[dayIdx];
    if (!targetDate) return;
    const colEl = e.currentTarget as HTMLElement;
    const rect = colEl.getBoundingClientRect();
    const dropMin = Math.max(0, Math.min(1380, Math.floor((((e.clientY - rect.top) / hourHeight) * 60) / 15) * 15));
    const startIso = dateWithMinutesIso(targetDate, dropMin);
    const dueIso = dateWithMinutesIso(targetDate, Math.min(1439, dropMin + 60));
    void persistItemSchedule(uid, startIso, dueIso, false);
  }

  function dropOnAllDayColumn(dayIdx: number) {
    allDayDragOverIdx = null;
    if (!draggedUid) return;
    const uid = draggedUid;
    draggedUid = null;
    const targetDate = gridDates[dayIdx];
    if (!targetDate) return;
    const dueIso = new Date(targetDate.getFullYear(), targetDate.getMonth(), targetDate.getDate(), 0, 0, 0).toISOString();
    void persistItemSchedule(uid, null, dueIso, true);
  }

  const TB_HOURS = Array.from({ length: 24 }, (_, i) => i);

  const MAX_RANGE_CACHE = 16;
  const rangeCache = new Map<
    string,
    { items: ItemSummaryDto[]; ext: ExternalCalendarEventDto[]; version: number }
  >();
  let reqSeq = 0;

  function setRangeCache(
    key: string,
    val: { items: ItemSummaryDto[]; ext: ExternalCalendarEventDto[]; version: number },
  ) {
    if (rangeCache.has(key)) rangeCache.delete(key);
    rangeCache.set(key, val);
    while (rangeCache.size > MAX_RANGE_CACHE) {
      const oldest = rangeCache.keys().next().value;
      if (oldest === undefined) break;
      rangeCache.delete(oldest);
    }
  }

  $effect(() => {
    const mobileSel =
      typeof document !== "undefined" &&
      document.documentElement.classList.contains("is-mobile-ui") &&
      selectedDayKey !== store.todayKey;
    if (!overflowDay && !addingDayKey && !mobileSel) return;
    return store.pushBackHandler(() => {
      if (overflowDay) {
        overflowDay = null;
        return true;
      }
      if (addingDayKey) {
        addingDayKey = null;
        return true;
      }
      if (
        document.documentElement.classList.contains("is-mobile-ui") &&
        selectedDayKey !== store.todayKey
      ) {
        selectedDayKey = store.todayKey;
        return true;
      }
      return false;
    });
  });

  function onCalTouchStart(e: TouchEvent) {
    if (e.touches.length !== 1) return;
    calTouchStartX = e.touches[0].clientX;
    calTouchStartY = e.touches[0].clientY;
  }

  function onCalTouchEnd(e: TouchEvent) {
    if (e.changedTouches.length !== 1) return;
    const dx = e.changedTouches[0].clientX - calTouchStartX;
    const dy = Math.abs(e.changedTouches[0].clientY - calTouchStartY);
    if (dy < 44 && Math.abs(dx) > 64) {
      shiftPeriod(dx < 0 ? 1 : -1);
    }
  }

  function openCalItem(item: ItemSummaryDto) {
    if (document.documentElement.classList.contains("is-mobile-ui") || !platform.caps.multi_window) {
      void store.openDetailOverlay(item.uid);
    } else {
      void api.openPopoutWindow("item", item.uid, item.title, false);
    }
  }

  const monthNamesRu = [
    "Январь", "Февраль", "Март", "Апрель", "Май", "Июнь",
    "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь",
  ];
  const monthNamesEn = [
    "January", "February", "March", "April", "May", "June",
    "July", "August", "September", "October", "November", "December",
  ];
  let monthNames = $derived(isEn() ? monthNamesEn : monthNamesRu);
  let weekDays = $derived(
    isEn()
      ? store.appPrefs.date_time.start_of_week === "sun"
        ? ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
        : ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
      : store.appPrefs.date_time.start_of_week === "sun"
        ? ["Вс", "Пн", "Вт", "Ср", "Чт", "Пт", "Сб"]
        : ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"],
  );
  let selectedDayDate = $derived.by(() => {
    const [y, m, d] = selectedDayKey.split("-").map(Number);
    return new Date(y || anchor.getFullYear(), (m || 1) - 1, d || 1);
  });

  function dayKey(d: Date): string {
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  }

  function isoWeekNumber(d: Date): number {
    const tmp = new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()));
    tmp.setUTCDate(tmp.getUTCDate() + 4 - (tmp.getUTCDay() || 7));
    const yearStart = new Date(Date.UTC(tmp.getUTCFullYear(), 0, 1));
    return Math.ceil(((tmp.getTime() - yearStart.getTime()) / 86_400_000 + 1) / 7);
  }

  function startOfWeekCfg(d: Date): Date {
    const c = new Date(d.getFullYear(), d.getMonth(), d.getDate());
    if (store.appPrefs.date_time.start_of_week === "sun") {
      c.setDate(c.getDate() - c.getDay());
    } else {
      const dow = (c.getDay() + 6) % 7;
      c.setDate(c.getDate() - dow);
    }
    return c;
  }

  let gridDates = $derived.by(() => {
    if (mode === "day") {
      return [new Date(anchor.getFullYear(), anchor.getMonth(), anchor.getDate())];
    }
    if (mode === "timeline") {
      const start = new Date(anchor.getFullYear(), anchor.getMonth(), anchor.getDate());
      start.setDate(start.getDate() - 2);
      return Array.from({ length: 14 }, (_, i) => {
        const d = new Date(start);
        d.setDate(start.getDate() + i);
        return d;
      });
    }
    if (mode === "week") {
      const start = startOfWeekCfg(anchor);
      return Array.from({ length: 7 }, (_, i) => {
        const d = new Date(start);
        d.setDate(start.getDate() + i);
        return d;
      });
    }
    const first = new Date(anchor.getFullYear(), anchor.getMonth(), 1);
    const gridStart = startOfWeekCfg(first);
    return Array.from({ length: 42 }, (_, i) => {
      const d = new Date(gridStart);
      d.setDate(gridStart.getDate() + i);
      return d;
    });
  });

  async function loadRange(force = false) {
    if (gridDates.length === 0) return;
    const startMs = gridDates[0].getTime();
    const endDate = new Date(gridDates[gridDates.length - 1]);
    endDate.setDate(endDate.getDate() + 1);
    const endMs = endDate.getTime();
    const cacheKey = `${startMs}:${endMs}:${includeCompleted}`;
    const ver = store.dataVersion;
    const seq = ++reqSeq;

    const cached = rangeCache.get(cacheKey);
    if (cached) {
      setRangeCache(cacheKey, cached);
      calItems = cached.items;
      extEvents = cached.ext;
      if (!force && cached.version === ver) {
        return;
      }
    }

    const [items, ext] = await Promise.all([
      api.queryCalendarRange(startMs, endMs, includeCompleted),
      api.listExternalCalendarEvents(startMs, endMs),
    ]);
    if (seq !== reqSeq) return;
    calItems = items;
    extEvents = ext;
    setRangeCache(cacheKey, { items, ext, version: ver });
  }

  $effect(() => {
    if (!active) return;
    void mode;
    void anchor;
    void includeCompleted;
    void store.dataVersion;
    void loadRange();
  });

  let listColorMap = $derived.by(() => {
    const m = new Map<string, string | null>();
    for (const l of store.sidebar?.lists ?? []) {
      m.set(l.uid, l.color);
    }
    return m;
  });

  let meetingsOnly = $derived((store.appPrefs.jedi_mode ?? "off") !== "off" && Boolean(store.appPrefs.jedi_calendar_meetings_only));
  let visibleCalItems = $derived(meetingsOnly ? calItems.filter((it) => !it.all_day) : calItems);

  let itemsByDay = $derived.by(() => {
    const map = new Map<string, ItemSummaryDto[]>();
    for (const it of visibleCalItems) {
      if (!it.due_at) continue;
      const d = new Date(it.due_at);
      if (Number.isNaN(d.getTime())) continue;
      const k = dayKey(d);
      const arr = map.get(k) ?? [];
      arr.push(it);
      map.set(k, arr);
    }
    return map;
  });

  let extByDay = $derived.by(() => {
    const map = new Map<string, ExternalCalendarEventDto[]>();
    for (const ev of extEvents) {
      const d = new Date(ev.start_at);
      if (Number.isNaN(d.getTime())) continue;
      const k = dayKey(d);
      const arr = map.get(k) ?? [];
      arr.push(ev);
      map.set(k, arr);
    }
    return map;
  });

  let selectedDayTasks = $derived(itemsByDay.get(selectedDayKey) ?? []);
  let selectedDayExt = $derived(extByDay.get(selectedDayKey) ?? []);

  let timelineBars = $derived.by(() => {
    if (gridDates.length === 0) return [];
    const winStart = new Date(gridDates[0].getFullYear(), gridDates[0].getMonth(), gridDates[0].getDate()).getTime();
    const dayMs = 86_400_000;
    const totalDays = gridDates.length;
    return visibleCalItems
      .map((it) => {
        const endRef = it.due_at ? new Date(it.due_at) : null;
        if (!endRef || Number.isNaN(endRef.getTime())) return null;
        const startRef = it.start_at ? new Date(it.start_at) : endRef;
        const sDay = new Date(startRef.getFullYear(), startRef.getMonth(), startRef.getDate()).getTime();
        const eDay = new Date(endRef.getFullYear(), endRef.getMonth(), endRef.getDate()).getTime();
        const sIdx = Math.max(0, Math.floor((sDay - winStart) / dayMs));
        const eIdx = Math.min(totalDays - 1, Math.max(sIdx, Math.floor((eDay - winStart) / dayMs)));
        return {
          item: it,
          startCol: sIdx + 1,
          spanCols: Math.max(1, eIdx - sIdx + 1),
        };
      })
      .filter((x): x is NonNullable<typeof x> => Boolean(x));
  });

  function shiftPeriod(delta: number) {
    const d = new Date(anchor);
    if (mode === "month") {
      d.setDate(1);
      d.setMonth(d.getMonth() + delta);
    } else if (mode === "week" || mode === "timeline") d.setDate(d.getDate() + delta * 7);
    else d.setDate(d.getDate() + delta);
    anchor = d;
  }

  function createOnDay(k: string) {
    addingDayKey = k;
    addingTitle = "";
  }

  async function submitDayQuickAdd(d: Date, e: Event) {
    e.preventDefault();
    const title = addingTitle.trim();
    addingDayKey = null;
    addingTitle = "";
    if (!title) return;
    const dueIso = new Date(d.getFullYear(), d.getMonth(), d.getDate(), 0, 0, 0).toISOString();
    await store.quickAdd(title, { dueAt: dueIso, allDay: true, ignoreViewContext: true });
    await loadRange(true);
  }

  function pillTime(item: ItemSummaryDto): string {
    if (item.all_day || !item.due_at) return "";
    const d = new Date(item.due_at);
    if (Number.isNaN(d.getTime())) return "";
    if (d.getHours() === 0 && d.getMinutes() === 0) return "";
    return formatTimeByPrefs(d, store.appPrefs.date_time);
  }

  async function dropOnDay(d: Date) {
    if (!draggedUid) return;
    const uid = draggedUid;
    draggedUid = null;
    const existing = calItems.find((x) => x.uid === uid);
    let hours = 0;
    let mins = 0;
    let keepAllDay = true;
    if (existing && !existing.all_day && existing.due_at) {
      const prev = new Date(existing.due_at);
      if (!Number.isNaN(prev.getTime())) {
        hours = prev.getHours();
        mins = prev.getMinutes();
        keepAllDay = false;
      }
    }
    const dueIso = new Date(d.getFullYear(), d.getMonth(), d.getDate(), hours, mins, 0).toISOString();
    await api.setItemDue(uid, dueIso, keepAllDay);
    await store.refreshAfterMutation(uid);
    store.scheduleAutoSync();
    await loadRange(true);
  }

  function pillBg(item: ItemSummaryDto): string {
    const listCol = listColorMap.get(item.list_uid);
    if (listCol) return `${listCol}28`;
    if (item.priority === "high") return "color-mix(in srgb, var(--danger) 18%, transparent)";
    return "var(--accent-soft)";
  }

  function pillBorder(item: ItemSummaryDto): string {
    const listCol = listColorMap.get(item.list_uid);
    if (listCol) return listCol;
    if (item.priority === "high") return "var(--danger)";
    return "var(--accent)";
  }

  function fmtEventsCount(n: number): string {
    if (isEn()) return n === 1 ? "1 event" : `${n} events`;
    const m10 = n % 10;
    const m100 = n % 100;
    const word = m10 === 1 && m100 !== 11 ? "событие" : m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14) ? "события" : "событий";
    return `${n} ${word}`;
  }

  let todayKey = $derived(store.todayKey);
</script>

<section class="cal-shell">
  <header class="cal-head" class:with-wc={isTauriRuntime() && platform.caps.is_desktop && !standalone} data-tauri-drag-region>
    <div class="cal-nav" data-tauri-drag-region>
      <button
        type="button"
        class="mobile-menu-btn"
        onclick={() => (store.mobileDrawerOpen = !store.mobileDrawerOpen)}
        aria-label={t("openMenu")}
      >
        <Icon name="menu" size={20} />
      </button>
      <h2>{monthNames[anchor.getMonth()]} {anchor.getFullYear()}</h2>
      <div class="nav-btns">
        <button onclick={() => shiftPeriod(-1)} title={t("back")}><Icon name="chevron-left" size={14} /></button>
        <button onclick={() => { anchor = new Date(); selectedDayKey = store.todayKey; }}>{t("today")}</button>
        <button onclick={() => shiftPeriod(1)} title="→"><Icon name="chevron-right" size={14} /></button>
      </div>
    </div>

    <div class="cal-right">
      <label class="comp-toggle">
        <input type="checkbox" bind:checked={includeCompleted} />
        {t("completedToggle")}
      </label>
      {#if (store.appPrefs.jedi_mode ?? "off") !== "off"}
        <label class="comp-toggle" title={t("jediCalendarMeetingsOnly")}>
          <input
            type="checkbox"
            checked={meetingsOnly}
            onchange={(e) => void store.saveAppPrefs({ jedi_calendar_meetings_only: (e.currentTarget as HTMLInputElement).checked })}
          />
          {t("jediCalendarMeetingsOnly")}
        </label>
      {/if}
      {#if store.appPrefs.enabled_modules.ai_agent}
        <button
          type="button"
          class="cal-ai-btn"
          class:active={store.aiPanelOpen}
          aria-pressed={store.aiPanelOpen}
          onclick={() => {
            if (store.aiPanelOpen) {
              store.aiPanelOpen = false;
              return;
            }
            store.openAiPanel("calendar", null, isEn() ? "Calendar & Schedule" : "Календарь и расписание");
          }}
          title={isEn() ? "Calendar AI assistant" : "AI-ассистент по календарю"}
        >
          <Icon name="sparkles" size={13} color="var(--accent-text)" />
          <span>AI</span>
        </button>
      {/if}
      <div class="mode-seg">
        <button class:active={mode === "month"} onclick={() => (mode = "month")}>{t("month")}</button>
        <button class:active={mode === "week"} onclick={() => (mode = "week")}>{t("weekShort")}</button>
        <button class:active={mode === "day"} onclick={() => (mode = "day")}>{t("day")}</button>
        <button class:active={mode === "timeline"} onclick={() => (mode = "timeline")}>{t("agenda")}</button>
      </div>
    </div>
  </header>

  {#if mode === "timeline"}
    <div class="tl-scroll">
      <div class="tl-header">
        {#each gridDates as td (dayKey(td))}
          {@const isToday = dayKey(td) === todayKey}
          <div class="tl-day-hd tabular" class:today={isToday}>
            <span>{td.toLocaleDateString(localeCode(), { weekday: "short" })}</span>
            <b>{td.getDate()}</b>
          </div>
        {/each}
      </div>
      <div class="tl-rows">
        {#each timelineBars as bar (bar.item.uid)}
          <div class="tl-lane">
            <button
              class="tl-bar"
              class:done={bar.item.status === "completed"}
              style="grid-column: {bar.startCol} / span {bar.spanCols}; background: {pillBg(bar.item)}; border-left: 3px solid {pillBorder(bar.item)};"
              onclick={() => openCalItem(bar.item)}
            >
              <span class="truncate">{bar.item.title}</span>
            </button>
          </div>
        {/each}
        {#if timelineBars.length === 0}
          <div class="tl-empty">{t("noEventsIn14Days")}</div>
        {/if}
      </div>
    </div>
    <div class="mobile-tl-agenda">
      {#each gridDates as td (dayKey(td))}
        {@const tk = dayKey(td)}
        {@const dayTasks = itemsByDay.get(tk) ?? []}
        {@const dayExt = extByDay.get(tk) ?? []}
        {#if dayTasks.length > 0 || dayExt.length > 0 || tk === todayKey}
          <div class="mtl-day" class:is-today={tk === todayKey}>
            <div class="mtl-day-hd">
              <span>{td.toLocaleDateString(localeCode(), { weekday: "short", day: "numeric", month: "short" })}</span>
              <button type="button" class="mag-add-btn" onclick={() => createOnDay(tk)} title={t("add")} aria-label={t("add")}>
                <Icon name="plus" size={14} />
              </button>
            </div>
            {#if addingDayKey === tk}
              <form class="cell-quick-form mag-quick-form" onsubmit={(e) => submitDayQuickAdd(td, e)}>
                <input
                  type="text"
                  bind:value={addingTitle}
                  placeholder={t("taskPlaceholder")}
                  autofocus
                  onblur={() => (addingDayKey = null)}
                  onkeydown={(e) => e.key === "Escape" && (addingDayKey = null)}
                />
              </form>
            {/if}
            {#each dayExt as ev (ev.id)}
              <div class="mag-row" style="border-left-color: {ev.color || 'var(--accent)'}">
                <div class="mag-title truncate">{ev.title}</div>
                {#if ev.location}<div class="mag-sub truncate">{ev.location}</div>{/if}
              </div>
            {/each}
            {#each dayTasks as it (it.uid)}
              {@const tm = pillTime(it)}
              <button type="button" class="mag-row" class:done={it.status === "completed"} style="border-left-color: {pillBorder(it)}" onclick={() => openCalItem(it)}>
                <div class="mag-title truncate">{it.title}</div>
                <div class="mag-sub tabular">{tm || it.list_name || t("tasks")}</div>
              </button>
            {/each}
            {#if dayTasks.length === 0 && dayExt.length === 0}
              <div class="mtl-empty-day">{t("noEventsToday")}</div>
            {/if}
          </div>
        {/if}
      {/each}
    </div>
  {:else if isDesktopUi && (mode === "week" || mode === "day")}
    <div class="tb-shell">
      <div class="tb-header-row" style="--tb-cols: {gridDates.length};">
        <div class="tb-corner">
          <button
            type="button"
            class="tb-allday-toggle"
            onclick={() => (allDayExpanded = !allDayExpanded)}
            title={isEn() ? "Toggle all-day strip" : "Свернуть/развернуть «Весь день»"}
          >
            <span>{isEn() ? "All day" : "Весь день"}</span>
            <Icon name={allDayExpanded ? "chevron-up" : "chevron-down"} size={11} />
          </button>
          <span class="tb-zoom-badge tabular" title={isEn() ? "Drag left time axis (LMB) or Ctrl+Wheel to zoom" : "Тяните левую шкалу времени ЛКМ или Ctrl+Колесо для масштаба"}>{hourHeight}px</span>
        </div>
        <div class="tb-days-head">
          {#each gridDates as td (dayKey(td))}
            {@const tk = dayKey(td)}
            {@const isToday = tk === todayKey}
            <div class="tb-day-hd" class:is-today={isToday}>
              <span class="tb-dow">{td.toLocaleDateString(localeCode(), { weekday: "short" })}</span>
              <span class="day-num tabular" class:today-badge={isToday}>{td.getDate()}</span>
              {#if store.appPrefs.date_time.show_week_numbers}
                <span class="week-num tabular">W{isoWeekNumber(td)}</span>
              {/if}
            </div>
          {/each}
        </div>
      </div>

      {#if allDayExpanded}
        <div class="tb-allday-row" style="--tb-cols: {gridDates.length};">
          <div class="tb-allday-lbl">{isEn() ? "00–24h" : "Весь д."}</div>
          <div class="tb-allday-cols" bind:this={tbAllDayColsEl}>
            {#each gridDates as td, dIdx (dayKey(td))}
              {@const tk = dayKey(td)}
              {@const dayAllItems = (itemsByDay.get(tk) ?? []).filter((it) => isItemAllDayForGrid(it))}
              {@const dayAllExt = (extByDay.get(tk) ?? []).filter((ev) => ev.all_day)}
              <div
                class="tb-allday-col"
                class:drag-over={allDayDragOverIdx === dIdx}
                role="region"
                ondragover={(e) => { e.preventDefault(); allDayDragOverIdx = dIdx; }}
                ondragleave={() => { if (allDayDragOverIdx === dIdx) allDayDragOverIdx = null; }}
                ondrop={() => dropOnAllDayColumn(dIdx)}
              >
                {#each dayAllExt as ev (ev.id)}
                  <div class="ext-pill" style="border-left: 2.5px solid {ev.color || 'var(--chart-cyan, #00d2ff)'}">
                    <span class="truncate">{ev.title}</span>
                  </div>
                {/each}
                {#each dayAllItems as it (it.uid)}
                  <div
                    class="cal-pill tb-allday-pill"
                    class:done={it.status === "completed"}
                    style="background: {pillBg(it)}; border-left: 2.5px solid {pillBorder(it)};"
                    draggable="true"
                    role="button"
                    tabindex="0"
                    ondragstart={() => (draggedUid = it.uid)}
                    onclick={() => openCalItem(it)}
                    onkeydown={(e) => e.key === "Enter" && openCalItem(it)}
                    oncontextmenu={(e) => {
                      e.preventDefault();
                      store.contextMenu = { x: e.clientX, y: e.clientY, item: it };
                    }}
                  >
                    <span class="truncate cal-t">{it.title}</span>
                  </div>
                {/each}
                {#if addingDayKey === tk}
                  <form class="cell-quick-form" onsubmit={(e) => submitDayQuickAdd(td, e)}>
                    <input
                      type="text"
                      bind:value={addingTitle}
                      placeholder={t("taskPlaceholder")}
                      autofocus
                      onblur={() => (addingDayKey = null)}
                      onkeydown={(e) => e.key === "Escape" && (addingDayKey = null)}
                    />
                  </form>
                {:else}
                  <button type="button" class="tb-allday-add" onclick={() => createOnDay(tk)} title={t("add")}>+</button>
                {/if}
              </div>
            {/each}
          </div>
        </div>
      {/if}

      <div
        class="tb-scroll"
        bind:this={tbScrollEl}
        onwheel={onTbWheel}
      >
        <div class="tb-canvas" style="height: {24 * hourHeight}px; --tb-cols: {gridDates.length};">
          <div
            class="tb-axis"
            class:zooming={zoomActive}
            role="separator"
            aria-orientation="vertical"
            title={isEn() ? "Drag vertically with LMB to zoom hour height (28–120px)" : "Тяните вверх/вниз с зажатой ЛКМ для изменения масштаба (28–120px)"}
            onpointerdown={startAxisZoomDrag}
          >
            {#each TB_HOURS as hr (hr)}
              <div class="tb-axis-hr tabular" style="top: {hr * hourHeight}px; height: {hourHeight}px;">
                {#if hr > 0}<span>{String(hr).padStart(2, "0")}:00</span>{/if}
              </div>
            {/each}
          </div>

          <div class="tb-cols" bind:this={tbColsEl}>
            {#each gridDates as td, dIdx (dayKey(td))}
              {@const tk = dayKey(td)}
              {@const isToday = tk === todayKey}
              {@const blocks = computeDayTimedBlocks(td, itemsByDay.get(tk) ?? [], extByDay.get(tk) ?? [])}
              <div
                class="tb-col"
                class:is-today={isToday}
                role="region"
                onpointerdown={(e) => startSlotCreatePointer(e, dIdx)}
                ondragover={(e) => e.preventDefault()}
                ondrop={(e) => dropOnTimedColumn(e, dIdx)}
              >
                {#each TB_HOURS as hr (hr)}
                  <div class="tb-hour-line" style="top: {hr * hourHeight}px;"></div>
                  <div class="tb-half-line" style="top: {(hr + 0.5) * hourHeight}px;"></div>
                {/each}

                {#if isToday}
                  <div class="tb-now-line" style="top: {(nowMinutes / 60) * hourHeight}px;">
                    <span class="tb-now-dot"></span>
                  </div>
                {/if}

                {#each blocks as blk (blk.key)}
                  {@const topPx = (blk.startMin / 60) * hourHeight}
                  {@const heightPx = Math.max(22, ((blk.endMin - blk.startMin) / 60) * hourHeight - 2)}
                  {@const widthPct = 100 / blk.laneCount}
                  {@const leftPct = blk.lane * widthPct}
                  <div
                    class="tb-block"
                    class:is-ext={blk.isExt}
                    class:done={blk.done}
                    style="top: {topPx}px; height: {heightPx}px; left: calc({leftPct}% + 2px); width: calc({widthPct}% - 4px); background: {blk.bg}; border-left-color: {blk.border};"
                    role="button"
                    tabindex="0"
                    onpointerdown={(e) => startBlockPointer(e, "move", blk, dIdx)}
                    oncontextmenu={(e) => {
                      if (!blk.isExt && blk.item) {
                        e.preventDefault();
                        store.contextMenu = { x: e.clientX, y: e.clientY, item: blk.item };
                      }
                    }}
                    onkeydown={(e) => {
                      if (e.key === "Enter" && !blk.isExt && blk.item) openCalItem(blk.item);
                    }}
                  >
                    {#if !blk.isExt}
                      <div
                        class="tb-rh tb-rh-top"
                        role="presentation"
                        onpointerdown={(e) => startBlockPointer(e, "resize-start", blk, dIdx)}
                      ></div>
                    {/if}
                    <div class="tb-blk-body">
                      <div class="tb-blk-head">
                        {#if !blk.isExt && blk.item}
                          <button
                            type="button"
                            class="cal-chk"
                            onpointerdown={(e) => e.stopPropagation()}
                            onclick={async (e) => {
                              e.stopPropagation();
                              await store.toggleComplete(blk.item!.uid);
                              await loadRange(true);
                            }}
                            title={isEn() ? "Mark complete" : "Отметить"}
                          >
                            {#if blk.done}<Icon name="check" size={9} strokeWidth={2.5} />{/if}
                          </button>
                        {/if}
                        <span class="tb-blk-title truncate">{blk.title}</span>
                      </div>
                      {#if heightPx >= 36}
                        <div class="tb-blk-time tabular">{fmtMinHm(blk.startMin)}–{fmtMinHm(blk.endMin)}</div>
                      {/if}
                    </div>
                    {#if !blk.isExt}
                      <div
                        class="tb-rh tb-rh-bot"
                        role="presentation"
                        onpointerdown={(e) => startBlockPointer(e, "resize-end", blk, dIdx)}
                      ></div>
                    {/if}
                  </div>
                {/each}

                {#if tbGhost && tbGhost.dayIdx === dIdx}
                  <div
                    class="tb-ghost"
                    style="top: {(tbGhost.startMin / 60) * hourHeight}px; height: {Math.max(18, ((tbGhost.endMin - tbGhost.startMin) / 60) * hourHeight)}px; border-color: {tbGhost.color};"
                  >
                    <span class="truncate">{tbGhost.title}</span>
                    <span class="tabular">{fmtMinHm(tbGhost.startMin)}–{fmtMinHm(tbGhost.endMin)}</span>
                  </div>
                {/if}

                {#if tbCreateDraft && tbCreateDraft.dayIdx === dIdx}
                  <form
                    class="tb-create-pop"
                    style="top: {Math.min(24 * hourHeight - 76, (tbCreateDraft.startMin / 60) * hourHeight)}px;"
                    onpointerdown={(e) => e.stopPropagation()}
                    onsubmit={submitTbCreate}
                  >
                    <div class="tb-create-time tabular">{fmtMinHm(tbCreateDraft.startMin)}–{fmtMinHm(tbCreateDraft.endMin)}</div>
                    <input
                      type="text"
                      bind:value={tbCreateDraft.title}
                      placeholder={t("taskPlaceholder")}
                      autofocus
                      onkeydown={(e) => { if (e.key === "Escape") tbCreateDraft = null; }}
                    />
                    <div class="tb-create-btns">
                      <button type="button" onclick={() => (tbCreateDraft = null)}>{t("cancel")}</button>
                      <button type="submit" class="primary">{t("add")}</button>
                    </div>
                  </form>
                {/if}
              </div>
            {/each}
          </div>
        </div>
      </div>
    </div>
  {:else}
    {#if mode === "month" || mode === "week"}
      <div class="dow-row">
        {#each weekDays as wd}
          <div class="dow-cell">{wd}</div>
        {/each}
      </div>
    {/if}

    <div class="cal-grid" class:week-grid={mode === "week"} class:day-grid={mode === "day"} bind:clientHeight={calGridHeight} ontouchstart={onCalTouchStart} ontouchend={onCalTouchEnd}>
      {#each gridDates as d, idx (dayKey(d))}
        {@const k = dayKey(d)}
        {@const dayList = itemsByDay.get(k) ?? []}
        {@const dayExt = extByDay.get(k) ?? []}
        {@const isToday = k === todayKey}
        {@const isSelected = k === selectedDayKey}
        {@const otherMonth = mode === "month" && d.getMonth() !== anchor.getMonth()}
        {@const showW = store.appPrefs.date_time.show_week_numbers && (mode === "day" || idx % 7 === 0)}
        {@const monthRowH = Math.max(116, Math.floor(calGridHeight / 6))}
        {@const monthAvailH = Math.max(46, monthRowH - 38)}
        {@const extShown = mode === "month" ? dayExt.slice(0, 1) : dayExt.slice(0, 6)}
        {@const maxTaskSlots = mode === "month" ? Math.max(1, Math.floor((monthAvailH - (extShown.length > 0 ? 21 : 0)) / 23)) : dayList.length}
        {@const hasOverflow = mode === "month" && dayList.length > maxTaskSlots}
        {@const visibleTaskCount = hasOverflow ? Math.max(1, maxTaskSlots - 1) : dayList.length}
        <div
          class="day-cell"
          class:other-month={otherMonth}
          class:is-today={isToday}
          class:is-selected={isSelected}
          role="region"
          onclick={() => (selectedDayKey = k)}
          ondragover={(e) => e.preventDefault()}
          ondrop={() => dropOnDay(d)}
        >
          <div class="cell-head">
            <div class="cell-head-l">
              <span class="day-num tabular" class:today-badge={isToday}>{d.getDate()}</span>
              {#if store.appPrefs.date_time.extra_calendar === "lunar"}
                <span class="lunar-lbl" title="Lunar">{getLunarDayLabel(d)}</span>
              {/if}
              {#if showW}
                <span class="week-num tabular">W{isoWeekNumber(d)}</span>
              {/if}
            </div>
            <button class="cell-add" onclick={(e) => { e.stopPropagation(); createOnDay(k); }} title={t("add")}>
              <Icon name="plus" size={13} />
            </button>
          </div>
          {#if dayList.length > 0 || dayExt.length > 0}
            <div class="mobile-day-dots" aria-hidden="true">
              {#each [...dayExt.slice(0, 2).map((e) => e.color || "var(--accent)"), ...dayList.slice(0, 4).map((x) => pillBorder(x))].slice(0, 4) as dotCol}
                <span class="m-dot" style="background: {dotCol};"></span>
              {/each}
            </div>
          {/if}

          {#if addingDayKey === k}
            <form class="cell-quick-form" onsubmit={(e) => submitDayQuickAdd(d, e)}>
              <input
                type="text"
                bind:value={addingTitle}
                placeholder={t("taskPlaceholder")}
                autofocus
                onblur={() => (addingDayKey = null)}
                onkeydown={(e) => e.key === "Escape" && (addingDayKey = null)}
              />
            </form>
          {/if}

          <div class="cell-items">
            {#each extShown as ev (ev.id)}
              <div class="ext-pill" style="border-left: 2.5px solid {ev.color || 'var(--accent)'}" title={ev.location || ev.provider}>
                <span class="truncate">{ev.title}</span>
              </div>
            {/each}
            {#each (mode === "month" ? dayList.slice(0, visibleTaskCount) : dayList) as it (it.uid)}
              {@const tm = pillTime(it)}
              <div
                class="cal-pill"
                class:done={it.status === "completed"}
                style="background: {pillBg(it)}; border-left: 2.5px solid {pillBorder(it)};"
                draggable={platform.caps.is_desktop}
                role="button"
                tabindex="0"
                ondragstart={() => (draggedUid = it.uid)}
                onclick={() => openCalItem(it)}
                onkeydown={(e) => e.key === "Enter" && openCalItem(it)}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  store.contextMenu = { x: e.clientX, y: e.clientY, item: it };
                }}
              >
                <button
                  class="cal-chk"
                  onclick={async (e) => {
                    e.stopPropagation();
                    await store.toggleComplete(it.uid);
                    await loadRange(true);
                  }}
                  title={isEn() ? "Mark complete" : "Отметить"}
                >
                  {#if it.status === "completed"}<Icon name="check" size={9} strokeWidth={2.5} />{/if}
                </button>
                <span class="truncate cal-t">{it.title}</span>
                {#if tm}
                  <span class="cal-tm tabular">{tm}</span>
                {/if}
              </div>
            {/each}

            {#if hasOverflow}
              <button
                type="button"
                class="more-link tabular"
                data-popover-id={`cal-overflow-${k}`}
                onclick={() => (overflowDay = overflowDay === k ? null : k)}
              >
                +{dayList.length - visibleTaskCount} {t("moreShort")}
              </button>
            {/if}
          </div>

          {#if overflowDay === k}
            <div
              class="overflow-pop hairline-panel"
              class:pop-up={mode === "month" && idx >= 28}
              use:popoverScope={{
                id: `cal-overflow-${k}`,
                open: overflowDay === k,
                close: () => (overflowDay = null),
              }}
            >
              <div class="ov-head">
                <span>{formatDateByPrefs(d, store.appPrefs.date_time, false)}</span>
                <button onclick={() => (overflowDay = null)}><Icon name="close" size={13} /></button>
              </div>
              {#each dayList as it (it.uid)}
                <button class="cal-pill" class:done={it.status === "completed"} onclick={() => openCalItem(it)}>
                  <span class="truncate cal-t">{it.title}</span>
                </button>
              {/each}
            </div>
          {/if}
        </div>
      {/each}
    </div>

    <div class="mobile-agenda-sheet">
      <div class="mag-head">
        <strong>{selectedDayDate.toLocaleDateString(localeCode(), { weekday: "short", day: "numeric", month: "long" })}</strong>
        <div class="mag-head-right">
          <span class="mag-cnt tabular">{fmtEventsCount(selectedDayTasks.length + selectedDayExt.length)}</span>
          <button type="button" class="mag-add-btn" onclick={() => createOnDay(selectedDayKey)} title={t("add")} aria-label={t("add")}>
            <Icon name="plus" size={15} />
          </button>
        </div>
      </div>
      {#if addingDayKey === selectedDayKey}
        <form class="cell-quick-form mag-quick-form" onsubmit={(e) => submitDayQuickAdd(selectedDayDate, e)}>
          <input
            type="text"
            bind:value={addingTitle}
            placeholder={t("taskPlaceholder")}
            autofocus
            onblur={() => (addingDayKey = null)}
            onkeydown={(e) => e.key === "Escape" && (addingDayKey = null)}
          />
        </form>
      {/if}
      {#if selectedDayExt.length === 0 && selectedDayTasks.length === 0}
        <div class="mag-empty">{t("noEventsToday")}</div>
      {:else}
        <div class="mag-list">
          {#each selectedDayExt as ev (ev.id)}
            <div class="mag-row" style="border-left-color: {ev.color || 'var(--accent)'}">
              <div class="mag-title truncate">{ev.title}</div>
              {#if ev.location}<div class="mag-sub truncate">{ev.location}</div>{/if}
            </div>
          {/each}
          {#each selectedDayTasks as it (it.uid)}
            {@const tm = pillTime(it)}
            <button type="button" class="mag-row" class:done={it.status === "completed"} style="border-left-color: {pillBorder(it)}" onclick={() => openCalItem(it)}>
              <div class="mag-title truncate">{it.title}</div>
              <div class="mag-sub tabular">{tm || it.list_name || t("tasks")}</div>
            </button>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
</section>

<style>
  .mobile-menu-btn,
  .mobile-day-dots,
  .mobile-agenda-sheet,
  .mobile-tl-agenda {
    display: none;
  }
  :global(html.is-mobile-ui) .tl-scroll {
    display: none;
  }
  :global(html.is-mobile-ui) .mobile-tl-agenda {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 10px 12px 18px;
    gap: 10px;
  }
  :global(html.is-mobile-ui) .mtl-day {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    border-radius: 14px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
  }
  :global(html.is-mobile-ui) .mtl-day.is-today {
    border-color: var(--accent-border);
  }
  :global(html.is-mobile-ui) .mtl-day-hd {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 13px;
    font-weight: 600;
    color: var(--ink-primary);
  }
  :global(html.is-mobile-ui) .mtl-empty-day {
    font-size: 12px;
    color: var(--ink-muted);
    padding: 4px 0;
  }
  :global(html.is-mobile-ui) .mag-head-right {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  :global(html.is-mobile-ui) .mag-add-btn {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
  }
  :global(html.is-mobile-ui) .mag-quick-form input {
    padding: 8px 10px;
    font-size: 14px;
    border-radius: 8px;
  }
  :global(html.is-mobile-ui) .mobile-menu-btn {
    display: inline-flex;
    min-width: 40px;
    min-height: 40px;
    align-items: center;
    justify-content: center;
  }
  :global(html.is-mobile-ui) .cal-head {
    padding: 8px 10px;
    gap: 8px;
  }
  :global(html.is-mobile-ui) .cal-nav {
    width: 100%;
    justify-content: space-between;
    gap: 6px;
  }
  :global(html.is-mobile-ui) .cal-nav h2 {
    font-size: var(--fs-title-mobile);
    flex: 1;
  }
  :global(html.is-mobile-ui) .cal-right {
    width: 100%;
    justify-content: space-between;
    gap: 6px;
  }
  :global(html.is-mobile-ui) .comp-toggle {
    display: none;
  }
  :global(html.is-mobile-ui) .mode-seg {
    flex: 1;
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    background: var(--bg-elevated);
    border-radius: 999px;
    padding: 3px;
  }
  :global(html.is-mobile-ui) .mode-seg button {
    padding: 6px 4px;
    font-size: 12px;
    text-align: center;
    border-radius: 999px;
  }
  :global(html.is-mobile-ui) .mode-seg button.active {
    background: var(--accent-soft);
    color: var(--accent-text);
    border: 1px solid var(--accent-border);
    font-weight: 600;
    box-shadow: none;
  }
  :global(html.is-mobile-ui) .cal-grid {
    flex: 0 0 auto;
    grid-template-rows: repeat(6, 48px);
    grid-auto-rows: 48px;
  }
  :global(html.is-mobile-ui) .cal-grid.week-grid {
    grid-template-rows: 52px;
    grid-auto-rows: 52px;
  }
  :global(html.is-mobile-ui) .cal-grid.day-grid {
    grid-template-rows: auto;
    grid-auto-rows: auto;
  }
  :global(html.is-mobile-ui) .day-cell {
    padding: 4px 2px;
    align-items: center;
    gap: 2px;
    border-right: none;
    cursor: pointer;
  }
  :global(html.is-mobile-ui) .day-cell.is-selected {
    background: var(--accent-soft);
    border-radius: 10px;
  }
  :global(html.is-mobile-ui) .day-cell.is-today .day-num,
  :global(html.is-mobile-ui) .day-cell.is-selected .day-num {
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    box-shadow: none;
  }
  :global(html.is-mobile-ui) .day-cell .cell-items,
  :global(html.is-mobile-ui) .day-cell .cell-add,
  :global(html.is-mobile-ui) .day-cell .lunar-lbl {
    display: none !important;
  }
  :global(html.is-mobile-ui) .mobile-day-dots {
    display: flex;
    gap: 3px;
    justify-content: center;
    min-height: 5px;
  }
  :global(html.is-mobile-ui) .m-dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
  }
  :global(html.is-mobile-ui) .mobile-agenda-sheet {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    margin: 8px 10px 10px;
    padding: 14px;
    border-radius: 18px;
    background: var(--bg-elevated);
    border: 1px solid rgba(255, 255, 255, 0.08);
    gap: 10px;
    overflow-y: auto;
  }
  :global(html.is-mobile-ui) .mag-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 14px;
  }
  :global(html.is-mobile-ui) .mag-cnt {
    font-size: 12px;
    color: var(--ink-muted);
  }
  :global(html.is-mobile-ui) .mag-empty {
    color: var(--ink-muted);
    font-size: 13px;
    padding: 18px 0;
    text-align: center;
  }
  :global(html.is-mobile-ui) .mag-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  :global(html.is-mobile-ui) .mag-row {
    width: 100%;
    text-align: left;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    border-left: 3px solid var(--accent);
    min-height: 48px;
  }
  :global(html.is-mobile-ui) .mag-row.done {
    opacity: 0.5;
    text-decoration: line-through;
  }
  :global(html.is-mobile-ui) .mag-title {
    font-size: 13.5px;
    font-weight: 500;
    color: var(--ink-primary);
  }
  :global(html.is-mobile-ui) .mag-sub {
    font-size: 11.5px;
    color: var(--ink-muted);
  }
  .cal-shell {
    flex: 1;
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--bg-canvas);
    overflow: hidden;
  }
  .cal-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 12px 18px;
    border-bottom: 1px solid var(--border-subtle);
    gap: 12px;
    flex-wrap: wrap;
  }
  .cal-head.with-wc {
    padding-right: 128px;
  }
  .cell-head-l {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .week-num {
    font-size: 10px;
    color: var(--accent-text);
    background: var(--accent-soft);
    padding: 0 5px;
    border-radius: 4px;
    font-weight: 600;
  }
  .lunar-lbl {
    font-size: 10px;
    color: var(--ink-muted);
    white-space: nowrap;
  }
  .ext-pill {
    height: 18px;
    padding: 0 5px;
    border-radius: 4px;
    font-size: 10.5px;
    background: var(--accent-soft);
    color: var(--ink-primary);
    display: flex;
    align-items: center;
  }
  .tl-scroll {
    flex: 1;
    display: flex;
    flex-direction: column;
    overflow: auto;
  }
  .tl-header {
    display: grid;
    grid-template-columns: repeat(14, minmax(66px, 1fr));
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-void);
    position: sticky;
    top: 0;
    z-index: 5;
  }
  .tl-day-hd {
    padding: 6px 4px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    font-size: 10.5px;
    color: var(--ink-muted);
    border-right: 1px solid var(--border-subtle);
  }
  .tl-day-hd.today {
    color: var(--accent-text);
    background: var(--accent-soft);
  }
  .tl-rows {
    padding: 8px 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .tl-lane {
    display: grid;
    grid-template-columns: repeat(14, minmax(66px, 1fr));
    padding: 0 2px;
  }
  .tl-bar {
    height: 26px;
    padding: 0 8px;
    border-radius: 6px;
    font-size: 11.5px;
    color: var(--ink-primary);
    display: flex;
    align-items: center;
    text-align: left;
    min-width: 0;
  }
  .tl-bar.done {
    opacity: 0.45;
    text-decoration: line-through;
  }
  .tl-empty {
    margin: 40px auto;
    color: var(--ink-muted);
    font-size: 13px;
  }
  .cal-nav {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .cal-nav h2 {
    margin: 0;
    font-size: var(--fs-title);
    font-weight: 700;
  }
  .nav-btns {
    display: flex;
    gap: 4px;
  }
  .nav-btns button {
    padding: 4px 10px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    font-size: 12.5px;
    color: var(--ink-secondary);
  }
  .nav-btns button:hover {
    color: var(--ink-primary);
    border-color: var(--accent-border);
  }
  .cal-right {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .cal-ai-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 10px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--ink-primary);
    font-size: 12px;
    font-weight: 500;
  }
  .cal-ai-btn:hover {
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .comp-toggle {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .mode-seg {
    display: flex;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 2px;
  }
  .mode-seg button {
    padding: 4px 11px;
    border-radius: 6px;
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .mode-seg button.active {
    background: var(--accent-soft);
    color: var(--accent-text);
    border: 1px solid var(--accent-border);
    font-weight: 600;
  }
  .dow-row {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-void);
  }
  .dow-cell {
    padding: 6px 10px;
    font-size: 11px;
    font-weight: 600;
    color: var(--ink-muted);
    text-transform: uppercase;
  }
  .cal-grid {
    flex: 1;
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    grid-template-rows: repeat(6, minmax(116px, 1fr));
    grid-auto-rows: minmax(116px, 1fr);
    overflow-y: auto;
  }
  .cal-grid.week-grid {
    grid-template-rows: none;
    grid-auto-rows: 1fr;
  }
  .cal-grid.day-grid {
    grid-template-columns: 1fr;
    grid-template-rows: none;
    grid-auto-rows: 1fr;
  }
  .day-cell {
    border-right: 1px solid var(--border-subtle);
    border-bottom: 1px solid var(--border-subtle);
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    position: relative;
    min-width: 0;
    min-height: 0;
  }
  .day-cell.other-month {
    opacity: 0.45;
  }
  .day-cell.is-today {
    background: var(--accent-soft);
  }
  .cell-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .day-num {
    font-size: 12px;
    font-weight: 600;
    color: var(--ink-secondary);
    width: 22px;
    height: 22px;
    display: grid;
    place-items: center;
    border-radius: 50%;
  }
  .day-num.today-badge {
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
  }
  .cell-add {
    width: 20px;
    height: 20px;
    border-radius: 5px;
    color: var(--ink-muted);
    opacity: 0;
    display: grid;
    place-items: center;
  }
  .cell-quick-form input {
    width: 100%;
    background: var(--bg-void);
    border: 1px solid var(--accent-border);
    border-radius: 5px;
    padding: 3px 6px;
    font-size: 11px;
    outline: none;
  }
  .day-cell:hover .cell-add {
    opacity: 1;
    background: var(--bg-interactive);
  }
  .cell-items {
    flex: 1;
    min-height: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .cal-pill {
    width: 100%;
    height: 20px;
    text-align: left;
    padding: 0 5px;
    border-radius: 4px;
    font-size: 11px;
    color: var(--ink-primary);
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    cursor: pointer;
  }
  .cal-chk {
    width: 12px;
    height: 12px;
    border-radius: 3px;
    border: 1.4px solid var(--ink-secondary);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }
  .cal-t {
    flex: 1;
    min-width: 0;
  }
  .cal-tm {
    font-size: 10px;
    color: var(--ink-muted);
    flex-shrink: 0;
  }
  .cal-pill.done {
    opacity: 0.5;
    text-decoration: line-through;
  }
  .truncate {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .more-link {
    font-size: 10.5px;
    color: var(--accent-text);
    text-align: left;
    padding: 0 4px;
    height: 17px;
    line-height: 17px;
    flex-shrink: 0;
  }
  .overflow-pop {
    position: absolute;
    top: 28px;
    left: 4px;
    right: 4px;
    z-index: 40;
    background: var(--bg-overlay);
    border-radius: 8px;
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 240px;
    overflow-y: auto;
  }
  .overflow-pop.pop-up {
    top: auto;
    bottom: 28px;
  }
  .ov-head {
    display: flex;
    justify-content: space-between;
    font-size: 11.5px;
    font-weight: 600;
    margin-bottom: 2px;
  }

  /* BL-099: Desktop 24h time-blocking grid */
  .tb-shell {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bg-canvas);
  }
  .tb-header-row,
  .tb-allday-row {
    display: grid;
    grid-template-columns: 74px 1fr;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-void);
    flex-shrink: 0;
  }
  .tb-corner {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    padding: 4px 2px;
    border-right: 1px solid var(--border-subtle);
  }
  .tb-allday-toggle {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    font-size: 9.5px;
    color: var(--ink-muted);
    padding: 1px 3px;
    border-radius: 4px;
  }
  .tb-allday-toggle:hover {
    color: var(--ink-primary);
    background: var(--bg-interactive);
  }
  .tb-zoom-badge {
    font-size: 9.5px;
    color: var(--accent-text);
    opacity: 0.8;
  }
  .tb-days-head,
  .tb-allday-cols {
    display: grid;
    grid-template-columns: repeat(var(--tb-cols, 7), minmax(0, 1fr));
  }
  .tb-day-hd {
    padding: 6px 8px;
    border-right: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .tb-day-hd.is-today {
    background: var(--accent-soft);
  }
  .tb-dow {
    font-size: 11px;
    font-weight: 600;
    color: var(--ink-muted);
    text-transform: uppercase;
  }
  .tb-allday-lbl {
    font-size: 10px;
    color: var(--ink-muted);
    display: flex;
    align-items: center;
    justify-content: center;
    border-right: 1px solid var(--border-subtle);
    padding: 4px 2px;
  }
  .tb-allday-col {
    border-right: 1px solid var(--border-subtle);
    padding: 4px;
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-height: 30px;
    max-height: 110px;
    overflow-y: auto;
  }
  .tb-allday-col.drag-over {
    background: var(--accent-soft);
    outline: 1px dashed var(--accent-border);
    outline-offset: -1px;
  }
  .tb-allday-pill {
    cursor: grab;
  }
  .tb-allday-add {
    font-size: 11px;
    color: var(--ink-muted);
    text-align: left;
    padding: 0 4px;
    border-radius: 4px;
    opacity: 0;
  }
  .tb-allday-col:hover .tb-allday-add {
    opacity: 1;
    background: var(--bg-interactive);
  }
  .tb-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    position: relative;
  }
  .tb-canvas {
    display: grid;
    grid-template-columns: 74px 1fr;
    position: relative;
    width: 100%;
  }
  .tb-axis {
    position: relative;
    border-right: 1px solid var(--border-subtle);
    background: var(--bg-void);
    cursor: ns-resize;
    user-select: none;
    touch-action: none;
  }
  .tb-axis:hover,
  .tb-axis.zooming {
    background: var(--accent-soft);
  }
  .tb-axis-hr {
    position: absolute;
    left: 0;
    right: 0;
    padding-right: 6px;
    text-align: right;
    font-size: 10.5px;
    color: var(--ink-muted);
    transform: translateY(-7px);
    pointer-events: none;
  }
  .tb-cols {
    display: grid;
    grid-template-columns: repeat(var(--tb-cols, 7), minmax(0, 1fr));
    position: relative;
    height: 100%;
  }
  .tb-col {
    position: relative;
    border-right: 1px solid var(--border-subtle);
    height: 100%;
    min-width: 0;
    user-select: none;
  }
  .tb-col.is-today {
    background: color-mix(in srgb, var(--accent-soft) 35%, transparent);
  }
  .tb-hour-line {
    position: absolute;
    left: 0;
    right: 0;
    border-top: 1px solid var(--border-subtle);
    pointer-events: none;
  }
  .tb-half-line {
    position: absolute;
    left: 0;
    right: 0;
    border-top: 1px dashed color-mix(in srgb, var(--border-subtle) 55%, transparent);
    pointer-events: none;
  }
  .tb-now-line {
    position: absolute;
    left: 0;
    right: 0;
    border-top: 2px solid var(--danger);
    z-index: 6;
    pointer-events: none;
  }
  .tb-now-dot {
    position: absolute;
    left: -4px;
    top: -5px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--danger);
  }
  .tb-block {
    position: absolute;
    z-index: 4;
    border-radius: 6px;
    border: 1px solid color-mix(in srgb, var(--border-default) 70%, transparent);
    border-left: 3px solid var(--accent-solid);
    overflow: hidden;
    cursor: grab;
    display: flex;
    flex-direction: column;
    transition: box-shadow 0.12s ease;
  }
  .tb-block:hover {
    z-index: 8;
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.36);
  }
  .tb-block.is-ext {
    cursor: default;
    opacity: 0.9;
  }
  .tb-block.done {
    opacity: 0.48;
    text-decoration: line-through;
  }
  .tb-blk-body {
    padding: 3px 6px;
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }
  .tb-blk-head {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
  }
  .tb-blk-title {
    font-size: 11px;
    font-weight: 600;
    color: var(--ink-primary);
  }
  .tb-blk-time {
    font-size: 9.5px;
    color: var(--ink-secondary);
  }
  .tb-rh {
    position: absolute;
    left: 0;
    right: 0;
    height: 6px;
    cursor: ns-resize;
    z-index: 2;
  }
  .tb-rh-top { top: 0; }
  .tb-rh-bot { bottom: 0; }
  .tb-ghost {
    position: absolute;
    left: 2px;
    right: 2px;
    z-index: 12;
    border-radius: 6px;
    background: var(--accent-soft);
    border: 1.5px dashed var(--accent-border);
    padding: 3px 6px;
    display: flex;
    flex-direction: column;
    font-size: 10.5px;
    color: var(--accent-text);
    font-weight: 600;
    pointer-events: none;
  }
  .tb-create-pop {
    position: absolute;
    left: 4px;
    right: 4px;
    z-index: 20;
    background: var(--bg-overlay);
    border: 1px solid var(--accent-border);
    border-radius: 8px;
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 5px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.48);
  }
  .tb-create-time {
    font-size: 10.5px;
    color: var(--accent-text);
    font-weight: 600;
  }
  .tb-create-pop input {
    width: 100%;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 5px;
    padding: 4px 6px;
    font-size: 11.5px;
    color: var(--ink-primary);
    outline: none;
  }
  .tb-create-btns {
    display: flex;
    justify-content: flex-end;
    gap: 4px;
  }
  .tb-create-btns button {
    font-size: 10.5px;
    padding: 2px 7px;
    border-radius: 5px;
    color: var(--ink-secondary);
  }
  .tb-create-btns button.primary {
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    font-weight: 600;
  }
</style>
