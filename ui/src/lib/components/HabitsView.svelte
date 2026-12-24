<script lang="ts">
  import { save as saveDialog } from "@tauri-apps/plugin-dialog";
  import {
    api,
    isTauriRuntime,
    type HabitMonthDetailDto,
    type HabitViewDto,
  } from "../api";
  import { localDateStamp } from "../dateFormat";
  import { isEn, t } from "../i18n.svelte";
  import { platform } from "../platform.svelte";
  import { store } from "../store.svelte";
  import { triggerHaptic } from "../haptics";
  import HabitQuickModals from "./HabitQuickModals.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    active?: boolean;
  }

  let { active = true }: Props = $props();

  let selectedUid = $state<string | null>(null);
  let mobileDetailOpen = $state(false);
  let showArchived = $state(false);
  let collapsedSections = $state<Record<string, boolean>>({});

  let calYear = $state(new Date().getFullYear());
  let calMonth = $state(new Date().getMonth() + 1);
  let monthDetail = $state.raw<HabitMonthDetailDto | null>(null);
  let loadingDetail = $state(false);

  // Journal draft state
  let journalMood = $state<string>("good");
  let journalNote = $state("");
  let journalStamp = $state(Number(store.todayKey.replace(/-/g, "")) || localDateStamp());
  let savingJournal = $state(false);

  $effect(() => {
    const s = Number(store.todayKey.replace(/-/g, ""));
    if (Number.isFinite(s) && s > 0) {
      journalStamp = s;
    }
  });

  $effect(() => {
    if (!mobileDetailOpen) return;
    return store.pushBackHandler(() => {
      mobileDetailOpen = false;
      return true;
    });
  });

  // Create/Edit Habit Modal state (shared HabitQuickModals)
  let modalOpen = $state(false);
  let editingHabit = $state<HabitViewDto | null>(null);

  let moodChoices = $derived([
    { key: "great", emoji: "🔥", label: isEn() ? "Great" : "Супер" },
    { key: "good", emoji: "😊", label: isEn() ? "Good" : "Хорошо" },
    { key: "neutral", emoji: "😐", label: isEn() ? "Okay" : "Норм" },
    { key: "tired", emoji: "😴", label: isEn() ? "Tired" : "Устал" },
    { key: "hard", emoji: "😣", label: isEn() ? "Hard" : "Тяжело" },
  ]);
  const monthNamesRu = [
    "Январь", "Февраль", "Март", "Апрель", "Май", "Июнь",
    "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь",
  ];
  const monthNamesEn = [
    "January", "February", "March", "April", "May", "June",
    "July", "August", "September", "October", "November", "December",
  ];
  let monthNames = $derived(isEn() ? monthNamesEn : monthNamesRu);
  let calWds = $derived(isEn() ? ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] : ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"]);

  let visibleHabits = $derived(
    showArchived ? store.habits : store.habits.filter((h) => h.status === "active"),
  );

  let sections = $derived.by(() => {
    const map = new Map<string, HabitViewDto[]>();
    for (const h of visibleHabits) {
      const k = h.section_name ?? t("habitOther");
      const arr = map.get(k) ?? [];
      arr.push(h);
      map.set(k, arr);
    }
    return Array.from(map.entries());
  });

  $effect(() => {
    if (!selectedUid && visibleHabits.length > 0) {
      selectedUid = visibleHabits[0].uid;
    } else if (selectedUid && !visibleHabits.some((h) => h.uid === selectedUid)) {
      selectedUid = visibleHabits[0]?.uid ?? null;
    }
  });

  let selectedHabit = $derived(
    visibleHabits.find((h) => h.uid === selectedUid) ?? null,
  );

  async function loadMonthDetail() {
    if (!selectedUid) {
      monthDetail = null;
      return;
    }
    loadingDetail = true;
    try {
      monthDetail = await api.getHabitMonthDetail(selectedUid, calYear, calMonth);
    } catch {
      monthDetail = null;
    } finally {
      loadingDetail = false;
    }
  }

  $effect(() => {
    if (!active) return;
    const _uid = selectedUid;
    const _y = calYear;
    const _m = calMonth;
    const _cnt = store.habits;
    void _uid;
    void _y;
    void _m;
    void _cnt;
    void loadMonthDetail();
  });

  let leadingBlankDays = $derived.by(() => {
    const jsDay = new Date(calYear, calMonth - 1, 1).getDay(); // 0 Sun..6 Sat
    return (jsDay + 6) % 7; // Monday=0 .. Sunday=6
  });

  function shiftMonth(delta: number) {
    let m = calMonth + delta;
    let y = calYear;
    if (m < 1) {
      m = 12;
      y -= 1;
    } else if (m > 12) {
      m = 1;
      y += 1;
    }
    calYear = y;
    calMonth = m;
  }

  function weekdayLabel(isoDate: string): string {
    const d = new Date(isoDate + "T00:00:00");
    return (isEn() ? ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"] : ["Вс", "Пн", "Вт", "Ср", "Чт", "Пт", "Сб"])[d.getDay()];
  }

  function dayNum(isoDate: string): string {
    return String(Number(isoDate.slice(8, 10)));
  }

  async function toggleDay(uid: string, stamp: number) {
    store.habits = await api.toggleHabitDate(uid, stamp);
    await store.notifyMutated({ sync: true, invalidate: true, habits: true });
    await loadMonthDetail();
  }

  function openCreateModal() {
    editingHabit = null;
    modalOpen = true;
  }

  function openEditModal(h: HabitViewDto) {
    editingHabit = h;
    modalOpen = true;
  }

  async function saveJournal(e: Event) {
    e.preventDefault();
    if (!selectedHabit || !journalNote.trim()) return;
    savingJournal = true;
    try {
      await api.upsertHabitJournal(selectedHabit.uid, journalStamp, journalMood, journalNote.trim());
      journalNote = "";
      await loadMonthDetail();
      store.showToast(isEn() ? "Habit journal entry added" : "Запись в журнал привычки добавлена");
    } finally {
      savingJournal = false;
    }
  }

  async function exportHabitMd(copyOnly = false) {
    if (!selectedHabit) return;
    try {
      if (copyOnly || !isTauriRuntime()) {
        const md = await api.exportHabitMarkdown(selectedHabit.uid, calYear, calMonth);
        await navigator.clipboard?.writeText(md);
        store.showToast(isEn() ? "Habit Markdown copied" : "Markdown привычки скопирован");
      } else {
        const safe = selectedHabit.name.replace(/[\\/:*?"<>|]+/g, "_").slice(0, 40) || "habit";
        const p = await saveDialog({
          defaultPath: `${safe}-${calYear}-${String(calMonth).padStart(2, "0")}.md`,
          filters: [{ name: "Markdown", extensions: ["md"] }],
        });
        if (!p) return;
        await api.exportHabitMarkdown(selectedHabit.uid, calYear, calMonth, p);
        store.showToast(isEn() ? `Saved: ${p}` : `Сохранено: ${p}`);
      }
    } catch (err) {
      store.showToast(isEn() ? `Export error: ${err}` : `Ошибка экспорта: ${err}`);
    }
  }

  const HABIT_FALLBACK_COLORS = ["var(--accent)", "var(--chart-cyan)", "var(--ok)", "var(--warn)", "var(--danger)"];
  const HABIT_FALLBACK_ICONS = ["⚡", "🎯", "🧘", "🏃", "💧", "📚", "🔥", "✨"];

  function habitColor(h: HabitViewDto, idx: number): string {
    if (h.color && h.color.trim()) return h.color.trim();
    return HABIT_FALLBACK_COLORS[idx % HABIT_FALLBACK_COLORS.length];
  }

  function habitIcon(h: HabitViewDto, idx: number): string {
    const raw = (h.icon ?? "").trim();
    if (raw && raw !== "✨") return raw;
    const nm = h.name.toLowerCase();
    if (nm.includes("присед") || nm.includes("спорт") || nm.includes("пробеж")) return "🏃";
    if (nm.includes("stress") || nm.includes("дыш") || nm.includes("breathe") || nm.includes("медит")) return "🧘";
    if (nm.includes("встал") || nm.includes("сон") || nm.includes("sleep")) return "⏰";
    if (nm.includes("задач") || nm.includes("task")) return "✅";
    if (nm.includes("вод") || nm.includes("water")) return "💧";
    if (nm.includes("чтен") || nm.includes("книг") || nm.includes("study")) return "📚";
    return HABIT_FALLBACK_ICONS[idx % HABIT_FALLBACK_ICONS.length];
  }

  function fmtHabitUnit(u?: string | null): string {
    const raw = (u ?? "").trim();
    if (!raw) return "";
    if (/^(count|итог)$/i.test(raw)) return isEn() ? "times" : "раз";
    return raw;
  }

  let todayStamp = $derived(Number(store.todayKey.replace(/-/g, "")));

  $effect(() => {
    if (!active) return;
    const tStamp = todayStamp;
    if (!Number.isFinite(tStamp) || tStamp <= 0) return;
    const sample = store.habits[0]?.last_7_days;
    if (sample && sample.length > 0 && sample[sample.length - 1].stamp !== tStamp) {
      void store.refreshHabits();
    }
  });
</script>

<section class="habits-shell">
  <div class="habits-left">
    <header class="habits-head" class:pad-wc={isTauriRuntime() && platform.caps.is_desktop} data-tauri-drag-region>
      <div class="head-title">
        <button
          type="button"
          class="mobile-menu-btn"
          onclick={() => (store.mobileDrawerOpen = !store.mobileDrawerOpen)}
          aria-label={t("openMenu")}
        >
          <Icon name="menu" size={20} />
        </button>
        <h2>{t("habits")}</h2>
        <button class="arch-btn" onclick={() => (showArchived = !showArchived)}>
          {showArchived ? t("active") : t("all")}
        </button>
      </div>
      <div class="head-actions" role="presentation" onclick={(e) => e.stopPropagation()}>
        {#if store.appPrefs.enabled_modules.ai_agent}
          <button
            class="h-icon"
            onclick={() => store.openAiPanel("habits", null, t("habits"))}
            title={t("aiAgent")}
          >
            <Icon name="sparkles" size={15} color="var(--accent-text)" />
          </button>
        {/if}
        <button class="add-habit-btn" onclick={openCreateModal} title={t("createHabit")}>
          <Icon name="plus" size={14} /> <span>{t("createHabit")}</span>
        </button>
        <button class="h-icon" onclick={() => store.refreshHabits()} title={isEn() ? "Refresh" : "Обновить"}>
          <Icon name="refresh" size={15} />
        </button>
      </div>
    </header>

    <div class="habits-list">
      {#if visibleHabits.length === 0}
        <div class="empty-h">{t("noHabitsEmpty")}</div>
      {:else}
        {#each sections as [secName, list]}
          <div class="h-section">
            <button
              class="h-sec-btn"
              onclick={() => (collapsedSections = { ...collapsedSections, [secName]: !collapsedSections[secName] })}
            >
              <Icon name={collapsedSections[secName] ? "chevron-right" : "chevron-down"} size={12} />
              <span>{secName}</span>
              <span class="h-cnt tabular">{list.length}</span>
            </button>

            {#if !collapsedSections[secName]}
              {#each list as h, hIdx (h.uid)}
                {@const hCol = habitColor(h, hIdx)}
                {@const hIco = habitIcon(h, hIdx)}
                <div
                  class="habit-card"
                  class:selected={selectedUid === h.uid}
                  class:archived={h.status === "archived"}
                  role="button"
                  tabindex="0"
                  onclick={() => {
                    selectedUid = h.uid;
                    if (document.documentElement.classList.contains("is-mobile-ui")) mobileDetailOpen = true;
                  }}
                  onkeydown={(e) => {
                    if (e.key === "Enter") {
                      selectedUid = h.uid;
                      if (document.documentElement.classList.contains("is-mobile-ui")) mobileDetailOpen = true;
                    }
                  }}
                >
                  <button
                    class="h-check-ring"
                    class:done={h.checked_today}
                    style="border-color: {hCol}; {h.checked_today ? `background: ${hCol};` : ''}"
                    onclick={async (e) => {
                      e.stopPropagation();
                      const wasDone = h.checked_today;
                      store.habits = await api.toggleHabitToday(h.uid);
                      if (!wasDone) {
                        store.playDoneSound();
                        triggerHaptic("complete");
                      }
                      await store.notifyMutated({ sync: true, invalidate: true, habits: true });
                    }}
                    title={isEn() ? "Check in today" : "Отметить сегодня"}
                  >
                    {#if h.checked_today}
                      <svg class="tl-chk-svg" viewBox="0 0 16 16" aria-hidden="true">
                        <path d="M3.2 8.4L6.4 11.6L12.8 4.8" />
                      </svg>
                    {:else}
                      <span class="h-emoji-sm">{hIco}</span>
                    {/if}
                  </button>

                  <div class="h-main">
                    <div class="h-name">{h.name}</div>
                    <div class="h-sub tabular">
                      {h.total_checkins} {t("daysShort")} · {t("goalShort")} {h.goal} {fmtHabitUnit(h.unit)}
                      {#if h.current_streak > 0} · 🔥 {h.current_streak}{/if}
                    </div>
                  </div>

                  <div class="h-week" role="presentation" onclick={(e) => e.stopPropagation()}>
                    {#each h.last_7_days as day (day.stamp)}
                      <button
                        class="day-col"
                        class:done={day.done}
                        class:today={day.stamp === todayStamp}
                        style={day.done ? `--hcolor: ${hCol}` : ""}
                        onclick={() => void toggleDay(h.uid, day.stamp)}
                        title="{day.date}: {day.done ? (isEn() ? 'Completed' : 'Выполнено') : (isEn() ? 'Check in' : 'Отметить')}"
                      >
                        <span class="dw">{weekdayLabel(day.date)}</span>
                        <span class="dd tabular">{dayNum(day.date)}</span>
                      </button>
                    {/each}
                  </div>
                </div>
              {/each}
            {/if}
          </div>
        {/each}
      {/if}
    </div>
  </div>

  <aside class="habits-detail" class:mobile-open={mobileDetailOpen}>
    {#if selectedHabit}
      {@const h = selectedHabit}
      {@const md = monthDetail}
      {@const selIdx = Math.max(0, visibleHabits.findIndex((x) => x.uid === h.uid))}
      {@const accentCol = habitColor(h, selIdx)}
      <div class="hd-top">
        <div class="hd-title-wrap">
          <button type="button" class="mobile-back-btn" onclick={() => (mobileDetailOpen = false)} aria-label={t("back")}>
            <Icon name="chevron-left" size={20} />
          </button>
          <div class="hd-title-row">
            <span class="hd-emoji">{habitIcon(h, selIdx)}</span>
            <div>
              <h3>{h.name}</h3>
              <div class="hd-sub tabular">
                {h.section_name ?? t("habitSingular")} · {t("goalShort")} {h.goal} {fmtHabitUnit(h.unit)}
                {#if h.encouragement} · «{h.encouragement}»{/if}
              </div>
            </div>
          </div>
        </div>
        <div class="hd-actions">
          <button
            type="button"
            class="hd-btn today-chk-btn"
            class:done={h.checked_today}
            onclick={async () => {
              const wasDone = h.checked_today;
              store.habits = await api.toggleHabitToday(h.uid);
              if (!wasDone) store.playDoneSound();
              await store.notifyMutated({ sync: true, invalidate: true, habits: true });
              await loadMonthDetail();
            }}
            title={isEn() ? "Check in today" : "Отметить сегодня"}
          >
            <Icon name={h.checked_today ? "check" : "plus"} size={13} />
            <span>{t("today")}</span>
          </button>
          <button type="button" class="hd-btn" onclick={() => openEditModal(h)} title={isEn() ? "Edit habit" : "Редактировать привычку"}>
            <Icon name="edit" size={14} />
          </button>
          <button type="button" class="hd-btn" onclick={() => void exportHabitMd(true)} title={isEn() ? "Copy Markdown" : "Копировать Markdown"}>
            <Icon name="copy" size={14} />
          </button>
          <button type="button" class="hd-btn" onclick={() => void exportHabitMd(false)} title={isEn() ? "Save .md" : "Сохранить .md"}>
            <Icon name="download" size={14} />
          </button>
          <button
            type="button"
            class="hd-btn"
            onclick={async () => {
              await api.archiveHabit(h.uid, h.status !== "archived");
              await store.notifyMutated({ sync: true, invalidate: true, habits: true });
              store.showToast(
                h.status === "archived"
                  ? (isEn() ? "Habit restored" : "Привычка восстановлена")
                  : (isEn() ? "Habit archived" : "Привычка перенесена в архив"),
              );
            }}
            title={h.status === "archived" ? (isEn() ? "Restore from archive" : "Восстановить из архива") : (isEn() ? "Archive" : "В архив")}
          >
            <Icon name="archive" size={14} />
          </button>
          <button
            type="button"
            class="hd-btn danger"
            onclick={async () => {
              await api.deleteHabit(h.uid);
              selectedUid = null;
              await store.notifyMutated({ sync: true, invalidate: true, habits: true });
              store.showToast(isEn() ? "Habit deleted" : "Привычка удалена");
            }}
            title={isEn() ? "Delete habit" : "Удалить привычку"}
          >
            <Icon name="trash" size={14} />
          </button>
        </div>
      </div>

      <!-- 6 KPI cards (2x3 grid) -->
      <div class="kpi-six">
        <div class="k-card">
          <span class="k-lbl">{t("monthlyCheckins")}</span>
          <strong class="k-val tabular">{md?.monthly_checkins ?? 0}</strong>
        </div>
        <div class="k-card">
          <span class="k-lbl">{t("totalCheckins")}</span>
          <strong class="k-val tabular">{h.total_checkins}</strong>
        </div>
        <div class="k-card">
          <span class="k-lbl">{t("monthlyRate")}</span>
          <strong class="k-val tabular" style="color: {accentCol};">{(md?.monthly_rate_pct ?? 0).toFixed(1)}%</strong>
        </div>
        <div class="k-card">
          <span class="k-lbl">{t("currentStreak")}</span>
          <strong class="k-val tabular">{h.current_streak}</strong>
        </div>
        <div class="k-card">
          <span class="k-lbl">{t("bestStreak")}</span>
          <strong class="k-val tabular">{md?.best_streak ?? h.current_streak}</strong>
        </div>
        <div class="k-card">
          <span class="k-lbl">{t("goalShort")}</span>
          <strong class="k-val tabular">{Math.round(md?.monthly_volume ?? 0)} / {Math.round(md?.total_volume ?? 0)}</strong>
        </div>
      </div>

      <!-- Interactive Monthly Calendar -->
      <div class="sub-card">
        <div class="sc-head">
          <strong>{monthNames[calMonth - 1]} {calYear}</strong>
          <div class="cal-nav">
            <button type="button" onclick={() => shiftMonth(-1)}><Icon name="chevron-left" size={14} /></button>
            <button
              type="button"
              class="cal-today-btn"
              onclick={() => {
                const n = new Date();
                calYear = n.getFullYear();
                calMonth = n.getMonth() + 1;
              }}
            >
              {t("today")}
            </button>
            <button type="button" onclick={() => shiftMonth(1)}><Icon name="chevron-right" size={14} /></button>
          </div>
        </div>
        <div class="cal-wds">
          {#each calWds as wd}<span>{wd}</span>{/each}
        </div>
        <div class="cal-grid">
          {#each Array.from({ length: leadingBlankDays }) as _}
            <span class="cal-blank"></span>
          {/each}
          {#each md?.days ?? [] as day (day.stamp)}
            <button
              type="button"
              class="cal-day tabular"
              class:done={day.done}
              class:today={day.stamp === todayStamp}
              style={day.done ? `background: ${accentCol}; border-color: ${accentCol}; color: #fff;` : ""}
              onclick={() => void toggleDay(h.uid, day.stamp)}
              title="{day.date}: {day.done ? (isEn() ? 'Completed' : 'Выполнено') : (isEn() ? 'Check in' : 'Отметить')}"
            >
              {day.day}
            </button>
          {/each}
        </div>
      </div>

      <!-- Monthly Daily Chart -->
      {#if md && md.days.length > 0}
        <div class="sub-card">
          <div class="sc-head">
            <strong>{t("monthlyChart")}</strong>
            <span class="sc-hint tabular">{t("goalShort")}: {h.goal} {fmtHabitUnit(h.unit)}</span>
          </div>
          <div class="m-chart">
            {#each md.days as d (d.stamp)}
              {@const pct = Math.min(100, d.goal > 0 ? Math.round((d.value / d.goal) * 100) : (d.done ? 100 : 0))}
              <div class="mc-col" title="{d.date}: {d.value}/{d.goal}">
                <div class="mc-bar-wrap">
                  <div class="mc-bar" style="height: {Math.max(4, pct)}%; background: {d.done ? accentCol : 'var(--bg-interactive)'};"></div>
                </div>
              </div>
            {/each}
          </div>
        </div>
      {/if}

      <!-- Monthly Journal -->
      <div class="sub-card">
        <div class="sc-head">
          <strong>{t("habitJournal")}</strong>
          {#if loadingDetail}<span class="sc-hint">...</span>{/if}
        </div>
        <form class="j-form" onsubmit={saveJournal}>
          <div class="mood-row">
            {#each moodChoices as mc (mc.key)}
              <button
                type="button"
                class="mood-btn"
                class:active={journalMood === mc.key}
                onclick={() => (journalMood = mc.key)}
                title={mc.label}
              >
                <span>{mc.emoji}</span>
              </button>
            {/each}
          </div>
          <div class="j-inp-row">
            <input type="text" bind:value={journalNote} placeholder={t("journalPlaceholder")} />
            <button type="submit" class="j-save-btn" disabled={savingJournal || !journalNote.trim()}>
              {t("save")}
            </button>
          </div>
        </form>
        {#if md && md.journal.length > 0}
          <div class="j-list">
            {#each md.journal as j (j.uid)}
              <div class="j-row">
                <span class="j-stamp tabular">{String(j.stamp).replace(/^(\d{4})(\d{2})(\d{2})$/, "$3.$2")}</span>
                <span class="j-mood">{moodChoices.find((m) => m.key === j.mood)?.emoji ?? "✨"}</span>
                <span class="j-note">{j.note}</span>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    {:else}
      <div class="empty-d">{t("noHabitsEmpty")}</div>
    {/if}
  </aside>
</section>

<HabitQuickModals
  bind:editorOpen={modalOpen}
  {editingHabit}
  onSaved={async (saved) => {
    selectedUid = saved.uid;
    await loadMonthDetail();
  }}
/>

<style>
  .habits-shell {
    flex: 1;
    display: flex;
    height: 100%;
    background: var(--bg-canvas);
    overflow: hidden;
  }
  .habits-left {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    border-right: 1px solid var(--border-subtle);
    overflow: hidden;
  }
  .habits-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 18px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .habits-head.pad-wc { padding-right: 120px; }
  .head-title {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .head-title h2 { margin: 0; font-size: var(--fs-title); }
  .head-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .add-habit-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 12px;
    border-radius: 8px;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    font-size: 12px;
    font-weight: 600;
  }
  .add-habit-btn:hover {
    background: var(--btn-primary-hover);
  }
  .arch-btn {
    font-size: 12px;
    padding: 3px 10px;
    border-radius: 99px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
  }
  .h-icon {
    width: 30px;
    height: 30px;
    border-radius: 7px;
    color: var(--ink-secondary);
    display: grid;
    place-items: center;
  }
  .h-icon:hover { background: var(--bg-interactive); }
  .habits-list {
    flex: 1;
    overflow-y: auto;
    padding: 12px 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .h-section { display: flex; flex-direction: column; gap: 6px; }
  .h-sec-btn {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 12px;
    font-weight: 600;
    color: var(--ink-muted);
    padding: 4px 4px;
    text-align: left;
  }
  .h-cnt { margin-left: 4px; font-weight: 500; }
  .habit-card {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 14px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    cursor: pointer;
  }
  .habit-card:hover { background: var(--bg-interactive); }
  .habit-card.selected { border-color: var(--accent-border); background: var(--accent-soft); }
  .habit-card.archived { opacity: 0.55; }
  .h-check-ring {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    border: 2px solid var(--accent);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }
  .h-emoji-sm { font-size: 14px; line-height: 1; }
  .h-main { flex: 1; min-width: 0; }
  .h-name {
    font-size: 13.5px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .h-sub { font-size: 11.5px; color: var(--ink-muted); margin-top: 2px; }
  .h-week { display: flex; gap: 4px; flex-shrink: 0; }
  .day-col {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    padding: 3px 5px;
    border-radius: 6px;
    color: var(--ink-muted);
  }
  .day-col:hover { background: var(--bg-overlay); }
  .dw { font-size: 10px; }
  .dd {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    font-size: 11px;
    background: var(--bg-void);
    color: var(--ink-secondary);
  }
  .day-col.today .dw {
    color: var(--accent-text);
    font-weight: 700;
  }
  .day-col.today .dd {
    border: 1.5px solid var(--accent-border);
    color: var(--accent-text);
    font-weight: 700;
  }
  .day-col.done .dd {
    background: var(--hcolor, var(--accent));
    border-color: var(--hcolor, var(--accent));
    color: #fff;
    font-weight: 700;
  }
  .today-chk-btn {
    width: auto !important;
    padding: 0 9px;
    gap: 4px;
    font-size: 11.5px;
    font-weight: 600;
  }
  .today-chk-btn.done {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }
  .habits-detail {
    width: 410px;
    flex-shrink: 0;
    padding: 18px;
    background: var(--bg-elevated);
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .hd-top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
  }
  .hd-title-row { display: flex; align-items: center; gap: 10px; }
  .hd-emoji { font-size: 24px; line-height: 1; }
  .hd-top h3 { margin: 0; font-size: 16px; }
  .hd-sub { font-size: 11.5px; color: var(--ink-muted); margin-top: 2px; }
  .hd-actions { display: flex; gap: 4px; flex-shrink: 0; }
  .hd-btn {
    width: 28px;
    height: 28px;
    border-radius: 7px;
    color: var(--ink-secondary);
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    display: grid;
    place-items: center;
  }
  .hd-btn:hover { color: var(--ink-primary); border-color: var(--accent-border); }
  .hd-btn.danger:hover { color: var(--danger); border-color: var(--danger); }
  .kpi-six {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 8px;
  }
  .k-card {
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    padding: 9px 11px;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .k-lbl { font-size: 11px; color: var(--ink-muted); }
  .k-val { font-size: 17px; font-weight: 700; }
  .sub-card {
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    padding: 11px 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .sc-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12.5px;
  }
  .sc-hint { font-size: 11px; color: var(--ink-muted); }
  .cal-nav { display: flex; align-items: center; gap: 4px; }
  .cal-nav button {
    padding: 3px 6px;
    border-radius: 5px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
    font-size: 11px;
  }
  .cal-wds, .cal-grid {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 4px;
    text-align: center;
  }
  .cal-wds span { font-size: 10.5px; color: var(--ink-muted); }
  .cal-day {
    height: 28px;
    border-radius: 7px;
    font-size: 11.5px;
    background: var(--bg-elevated);
    border: 1px solid transparent;
    color: var(--ink-secondary);
  }
  .cal-day.today { border-color: var(--accent-border); color: var(--accent-text); }
  .m-chart {
    display: flex;
    gap: 2px;
    height: 54px;
    align-items: flex-end;
  }
  .mc-col { flex: 1; height: 100%; display: flex; align-items: flex-end; }
  .mc-bar-wrap {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: flex-end;
    background: var(--bg-elevated);
    border-radius: 2px;
    overflow: hidden;
  }
  .mc-bar { width: 100%; border-radius: 2px 2px 0 0; }
  .j-form { display: flex; flex-direction: column; gap: 6px; }
  .mood-row { display: flex; gap: 5px; }
  .mood-btn {
    padding: 3px 8px;
    border-radius: 99px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    font-size: 13px;
  }
  .mood-btn.active { border-color: var(--accent-border); background: var(--accent-soft); }
  .j-inp-row { display: flex; gap: 6px; }
  .j-inp-row input {
    flex: 1;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    border-radius: 7px;
    padding: 5px 8px;
    font-size: 12px;
  }
  .j-save-btn {
    padding: 5px 11px;
    border-radius: 7px;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    font-size: 12px;
    font-weight: 600;
  }
  .j-save-btn:hover:not(:disabled) {
    background: var(--btn-primary-hover);
  }
  .j-list { display: flex; flex-direction: column; gap: 5px; max-height: 120px; overflow-y: auto; }
  .j-row {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 12px;
    padding: 4px 6px;
    border-radius: 6px;
    background: var(--bg-elevated);
  }
  .j-stamp { font-size: 11px; color: var(--ink-muted); }
  .empty-h, .empty-d {
    margin: auto;
    color: var(--ink-muted);
    padding: 30px;
    text-align: center;
  }
  .mobile-menu-btn,
  .mobile-back-btn {
    display: none;
  }
  :global(html.is-mobile-ui) .mobile-menu-btn,
  :global(html.is-mobile-ui) .mobile-back-btn {
    display: inline-flex;
    min-width: 40px;
    min-height: 40px;
    align-items: center;
    justify-content: center;
  }
  :global(html.is-mobile-ui) .habits-head {
    padding: 8px 10px;
  }
  :global(html.is-mobile-ui) .head-title h2 {
    font-size: var(--fs-title-mobile);
  }
  :global(html.is-mobile-ui) .habits-left {
    border-right: none;
    padding-bottom: calc(88px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
  }
  :global(html.is-mobile-ui) .add-habit-btn {
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    box-shadow: none;
    border-radius: 999px;
    padding: 6px 14px;
    min-height: 36px;
  }
  :global(html.is-mobile-ui) .habit-card {
    flex-wrap: wrap;
    padding: 12px 14px;
    background: var(--bg-elevated);
    border-color: rgba(255, 255, 255, 0.08);
    border-radius: 14px;
  }
  :global(html.is-mobile-ui) .h-check-ring {
    width: 38px;
    height: 38px;
  }
  :global(html.is-mobile-ui) .h-week {
    width: 100%;
    justify-content: space-between;
    padding-top: 8px;
    border-top: 1px solid rgba(255, 255, 255, 0.06);
  }
  :global(html.is-mobile-ui) .day-col.done .dd {
    box-shadow: none;
  }
  :global(html.is-mobile-ui) .habits-detail {
    display: none;
  }
  :global(html.is-mobile-ui) .habits-detail.mobile-open {
    display: flex;
    position: fixed;
    inset: 0;
    width: 100%;
    height: 100%;
    z-index: 75;
    background: var(--bg-canvas);
    padding: calc(12px + var(--mobile-safe-top, env(safe-area-inset-top, 0px))) 14px calc(20px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
  }
  :global(html.is-mobile-ui) .hd-title-wrap {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  @media (max-width: 900px) {
    .habits-shell { flex-direction: column; overflow-y: auto; }
    .habits-detail { width: 100%; border-top: 1px solid var(--border-subtle); }
  }
</style>
