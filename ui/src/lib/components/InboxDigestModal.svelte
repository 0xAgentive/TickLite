<script lang="ts">
  import { onMount } from "svelte";
  import { api, type ItemSummaryDto } from "../api";
  import { isEn, t } from "../i18n.svelte";
  import { ageDaysFromIso } from "../jedi";
  import { store } from "../store.svelte";

  type SpawnMode = "task" | "project" | "meeting" | "incubator" | "batch" | "note";

  let queue = $state<ItemSummaryDto[]>([]);
  let loading = $state(true);
  let busy = $state(false);
  let spawnedLog = $state<string[]>([]);
  let activeMode = $state<SpawnMode>("task");
  let inboxZeroSaved = $state(false);

  // Task / Project / Incubator / Batch / Note drafts
  let draftTitle = $state("");
  let draftBox = $state<"must_today" | "can_week" | "later">("can_week");
  let draftGreen = $state(false);
  let draftFirstStep = $state("");
  let draftNoteBody = $state("");

  // Meeting 4-field check
  let mtgWhen = $state("");
  let mtgWho = $state("");
  let mtgPlace = $state("");
  let mtgAgenda = $state("");

  let current = $derived(queue[0] ?? null);
  let currentAge = $derived(current ? ageDaysFromIso(current.created_at) : 0);

  function getInboxUid(): string {
    const inbox = (store.sidebar?.lists ?? []).find(
      (l) => l.uid === "inbox" || l.uid.startsWith("inbox"),
    );
    return inbox?.uid ?? "inbox";
  }

  function resetDrafts(item: ItemSummaryDto | null) {
    draftTitle = item?.title ?? "";
    draftFirstStep = "";
    draftNoteBody = "";
    draftGreen = false;
    draftBox = "can_week";
    mtgWhen = "";
    mtgWho = "";
    mtgPlace = "";
    mtgAgenda = "";
    spawnedLog = [];
  }

  async function loadInboxOldestFirst() {
    loading = true;
    try {
      const items = await api.querySmartView({ kind: "inbox" }, 300, 0, { includeCompleted: false });
      const openOnly = items
        .filter((i) => i.status === "open" && i.kind !== "note")
        .sort((a, b) => (a.created_at ?? "").localeCompare(b.created_at ?? ""));
      queue = openOnly;
      resetDrafts(openOnly[0] ?? null);
      if (openOnly.length === 0 && !inboxZeroSaved) {
        await markInboxZero();
      }
    } catch (err) {
      store.showToast(String(err));
    } finally {
      loading = false;
    }
  }

  async function markInboxZero() {
    inboxZeroSaved = true;
    try {
      const cur = await api.getJediReflection(store.todayKey);
      await api.saveJediReflection({ ...cur, day_key: store.todayKey, inbox_zero_reached: true });
      await store.refreshJediState();
    } catch (err) {
      console.warn("[jedi] save inbox_zero_reached failed:", err);
    }
  }

  async function ensureIncubatorListUid(): Promise<string> {
    const existing = (store.sidebar?.lists ?? []).find((l) => l.list_role === "incubator");
    if (existing) return existing.uid;
    const created = await api.createList(isEn() ? "Incubator" : "Инкубатор", "#8b5cf6", "task");
    await api.saveListFull({
      uid: created.uid,
      name: created.name,
      icon: created.icon ?? null,
      color: created.color ?? "#8b5cf6",
      kind: "task",
      view_mode: "list",
      folder_name: null,
      smart_list_visibility: "hide",
      list_role: "incubator",
      is_work_scope: false,
    });
    await store.refreshSidebar();
    return created.uid;
  }

  async function ensureBatchTaskUid(): Promise<string> {
    const allOpen = await api.querySmartView({ kind: "all_open" }, 400, 0, { includeCompleted: false });
    const match = allOpen.find((i) => {
      const lc = i.title.toLowerCase();
      return (
        i.status === "open" &&
        i.kind !== "note" &&
        (lc.includes("список мелких дел") || lc.includes("доза мелкой фигни") || lc.includes("jedi_batch") || lc.includes("small stuff batch"))
      );
    });
    if (match) return match.uid;
    const list = (store.sidebar?.lists ?? []).find((l) => l.kind !== "note" && !l.uid.startsWith("inbox"));
    const created = await api.quickAdd(isEn() ? "Small stuff batch (20 min)" : "Список мелких дел (20 мин)", {
      listUid: list?.uid ?? getInboxUid(),
      ignoreViewContext: true,
    });
    await api.setItemJediFlags({ uid: created.uid, jediBox: "can_week", repeatMode: "after_completion" });
    return created.uid;
  }

  async function spawnItem(overrideMode?: SpawnMode) {
    const mode = overrideMode ?? activeMode;
    if (!current || busy) return;
    const title = draftTitle.trim() || current.title;
    busy = true;
    try {
      if (mode === "task") {
        const list = (store.sidebar?.lists ?? []).find((l) => l.kind !== "note" && !l.uid.startsWith("inbox"));
        const created = await api.quickAdd(title, { listUid: list?.uid ?? getInboxUid(), ignoreViewContext: true });
        await api.setItemJediFlags({ uid: created.uid, jediBox: draftBox, isGreen: draftGreen });
        spawnedLog = [...spawnedLog, `+ Задача: ${title}`];
      } else if (mode === "project") {
        const list = (store.sidebar?.lists ?? []).find((l) => l.kind !== "note" && !l.uid.startsWith("inbox"));
        const proj = await api.quickAdd(title, { listUid: list?.uid ?? getInboxUid(), ignoreViewContext: true });
        await api.setItemJediFlags({ uid: proj.uid, isProject: true, jediBox: "later" });
        if (draftFirstStep.trim()) {
          const step = await api.quickAdd(draftFirstStep.trim(), { listUid: proj.list_uid, ignoreViewContext: true });
          await api.linkParentItem(step.uid, proj.uid);
          await api.setItemJediFlags({ uid: step.uid, jediBox: "can_week" });
        }
        spawnedLog = [...spawnedLog, `+ Проект: ${title}`];
      } else if (mode === "meeting") {
        const missing = !mtgWhen.trim() || !mtgWho.trim() || !mtgPlace.trim() || !mtgAgenda.trim();
        if (missing) {
          const clarifyTitle = isEn()
            ? `Clarify meeting: ${title} (when/who/where/agenda)`
            : `Уточнить встречу: ${title} (время/кто/где/цель)`;
          const list = (store.sidebar?.lists ?? []).find((l) => l.kind !== "note" && !l.uid.startsWith("inbox"));
          const clar = await api.quickAdd(clarifyTitle, { listUid: list?.uid ?? getInboxUid(), ignoreViewContext: true });
          await api.setItemJediFlags({ uid: clar.uid, jediBox: "can_week" });
          spawnedLog = [...spawnedLog, `+ Уточнение: ${clarifyTitle}`];
        } else {
          const dueIso = new Date(mtgWhen).toISOString();
          const list = (store.sidebar?.lists ?? []).find((l) => l.kind !== "note" && !l.uid.startsWith("inbox"));
          const mtg = await api.quickAdd(title, {
            listUid: list?.uid ?? getInboxUid(),
            dueAt: dueIso,
            allDay: false,
            ignoreViewContext: true,
          });
          await api.upsertItem({
            uid: mtg.uid,
            title,
            list_uid: mtg.list_uid,
            due_at: dueIso,
            all_day: false,
            content: `${isEn() ? "Participants" : "Участники"}: ${mtgWho}\n${isEn() ? "Place / Link" : "Место / ссылка"}: ${mtgPlace}\n${isEn() ? "Agenda" : "Цель / повестка"}: ${mtgAgenda}`,
          });
          spawnedLog = [...spawnedLog, `+ Встреча: ${title}`];
        }
      } else if (mode === "incubator") {
        const incUid = await ensureIncubatorListUid();
        const inc = await api.quickAdd(title, { listUid: incUid, ignoreViewContext: true });
        await api.setItemJediFlags({ uid: inc.uid, jediBox: "later" });
        spawnedLog = [...spawnedLog, `+ Инкубатор: ${title}`];
      } else if (mode === "batch") {
        const batchUid = await ensureBatchTaskUid();
        await api.addChecklistItem(batchUid, title);
        spawnedLog = [...spawnedLog, `+ Список мелких дел: ${title}`];
      } else if (mode === "note") {
        const noteList = (store.sidebar?.lists ?? []).find((l) => l.kind === "note");
        const note = await api.quickAdd(title, {
          listUid: noteList?.uid ?? getInboxUid(),
          kind: "note",
          ignoreViewContext: true,
        });
        if (draftNoteBody.trim()) {
          await api.upsertItem({ uid: note.uid, title, list_uid: note.list_uid, kind: "note", content: draftNoteBody.trim() });
        }
        spawnedLog = [...spawnedLog, `+ Заметка: ${title}`];
      }
      draftTitle = "";
      draftFirstStep = "";
      draftNoteBody = "";
      await store.notifyMutated({ sync: true, invalidate: true, sidebar: true });
    } catch (err) {
      store.showToast(String(err));
    } finally {
      busy = false;
    }
  }

  async function markDigested() {
    if (!current || busy) return;
    busy = true;
    try {
      await api.setItemStatus(current.uid, "completed");
      const next = queue.slice(1);
      queue = next;
      resetDrafts(next[0] ?? null);
      if (next.length === 0) {
        await markInboxZero();
      }
      await store.notifyMutated({ sync: true, invalidate: true, sidebar: true });
    } catch (err) {
      store.showToast(String(err));
    } finally {
      busy = false;
    }
  }

  function askAiForCurrent() {
    if (!current) return;
    store.aiContextScope = {
      scope: "item",
      scopeId: current.uid,
      label: current.title,
      initialPrompt: isEn()
        ? `Help digest this Inbox item into 1–3 concrete physical steps or a note: "${current.title}"`
        : `Помоги разобрать эту запись из Входящих в 1–3 конкретных шага или заметку: «${current.title}»`,
    };
    store.aiPanelOpen = true;
    store.aiOpenSeq += 1;
    store.jediInboxDigestOpen = false;
  }

  onMount(() => {
    void loadInboxOldestFirst();
  });
</script>

<div
  class="jedi-modal-backdrop"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) store.jediInboxDigestOpen = false;
  }}
>
  <div class="jedi-digest-card" role="dialog" aria-modal="true" aria-label={t("jediDigestBtn")}>
    <div class="jd-head">
      <div>
        <div class="jd-title">📥 {t("jediDigestBtn")}</div>
        <div class="jd-sub">
          {queue.length > 0
            ? (isEn() ? `Oldest first · remaining: ${queue.length}` : `Сначала самые старые · осталось: ${queue.length}`)
            : (isEn() ? "Inbox is clear" : "Входящие разобраны")}
        </div>
      </div>
      <button type="button" class="btn sm" onclick={() => (store.jediInboxDigestOpen = false)}>
        {t("close")}
      </button>
    </div>

    {#if loading}
      <div class="jd-empty">{isEn() ? "Loading Inbox..." : "Загрузка Входящих…"}</div>
    {:else if !current}
      <div class="jd-zero">
        <div class="jd-zero-title">{t("jediInboxZeroBanner")}</div>
        <div class="jd-zero-sub">
          {isEn()
            ? "Marked in your Practice Diary for today."
            : "Зафиксировано в Дневнике практик на сегодня."}
        </div>
        <button type="button" class="btn primary sm" onclick={() => (store.jediInboxDigestOpen = false)}>
          {t("done")}
        </button>
      </div>
    {:else}
      <div class="jd-source">
        <div class="jd-source-meta">
          <span class="jd-age tabular">{currentAge} {isEn() ? "d old" : "дн."}</span>
          <button type="button" class="btn sm" onclick={askAiForCurrent}>✨ AI</button>
        </div>
        <div class="jd-source-title">{current.title}</div>
      </div>

      <div class="jd-modes">
        <button type="button" class="btn sm" class:primary={activeMode === "task"} onclick={() => (activeMode = "task")}>+ {isEn() ? "Task" : "Задача"}</button>
        <button type="button" class="btn sm" class:primary={activeMode === "project"} onclick={() => (activeMode = "project")}>+ {isEn() ? "Project" : "Проект"}</button>
        <button type="button" class="btn sm" class:primary={activeMode === "meeting"} onclick={() => (activeMode = "meeting")}>+ {isEn() ? "Meeting" : "Встреча"}</button>
        <button type="button" class="btn sm" class:primary={activeMode === "incubator"} onclick={() => (activeMode = "incubator")}>+ {t("jediToIncubator")}</button>
        <button type="button" class="btn sm" class:primary={activeMode === "batch"} onclick={() => (activeMode = "batch")}>+ {isEn() ? "Small batch" : "Мелкие дела"}</button>
        <button type="button" class="btn sm" class:primary={activeMode === "note"} onclick={() => (activeMode = "note")}>+ {isEn() ? "Note" : "Заметка"}</button>
      </div>

      <div class="jd-form">
        <input
          type="text"
          class="jd-input"
          bind:value={draftTitle}
          placeholder={isEn() ? "Title of derived item..." : "Название создаваемого элемента…"}
        />

        {#if activeMode === "task"}
          <div class="jd-inline">
            <select class="st-select" bind:value={draftBox}>
              <option value="must_today">{t("jediMustToday")}</option>
              <option value="can_week">{t("jediCanWeek")}</option>
              <option value="later">{t("jediLater")}</option>
            </select>
            <label class="jd-chk">
              <input type="checkbox" bind:checked={draftGreen} />
              <span>🟢 {isEn() ? "Green" : "Зелёная"}</span>
            </label>
          </div>
        {:else if activeMode === "project"}
          <input
            type="text"
            class="jd-input"
            bind:value={draftFirstStep}
            placeholder={isEn() ? "First physical step (optional)" : "Первый понятный шаг (необязательно)"}
          />
        {:else if activeMode === "meeting"}
          <div class="jd-mtg-grid">
            <input type="datetime-local" class="jd-input" bind:value={mtgWhen} />
            <input type="text" class="jd-input" bind:value={mtgWho} placeholder={isEn() ? "Participants" : "Участники"} />
            <input type="text" class="jd-input" bind:value={mtgPlace} placeholder={isEn() ? "Place / link" : "Место / ссылка"} />
            <input type="text" class="jd-input" bind:value={mtgAgenda} placeholder={isEn() ? "Goal / agenda" : "Цель / повестка"} />
          </div>
          {#if !mtgWhen || !mtgWho || !mtgPlace || !mtgAgenda}
            <div class="jd-hint">
              {isEn()
                ? "If any of the 4 fields is empty, clicking Create spawns a clarify-meeting task."
                : "Если заполнены не все 4 поля, кнопка создаст задачу-уточнение."}
            </div>
          {/if}
        {:else if activeMode === "note"}
          <textarea
            rows="3"
            class="jd-input"
            bind:value={draftNoteBody}
            placeholder={isEn() ? "Note text..." : "Текст заметки…"}
          ></textarea>
        {/if}

        <div class="jd-actions-row">
          <button type="button" class="btn sm" disabled={busy} onclick={() => void spawnItem()}>
            {activeMode === "meeting" && (!mtgWhen || !mtgWho || !mtgPlace || !mtgAgenda)
              ? (isEn() ? "Create clarify task" : "Создать задачу-уточнение")
              : (isEn() ? "Create & keep card" : "Создать (оставить карточку)")}
          </button>
        </div>
      </div>

      {#if spawnedLog.length > 0}
        <div class="jd-log">
          {#each spawnedLog as line, i (`${i}-${line}`)}
            <div class="jd-log-row">{line}</div>
          {/each}
        </div>
      {/if}

      <div class="jd-foot">
        <button type="button" class="btn sm" disabled={busy || queue.length <= 1} onclick={() => {
          const rotated = [...queue.slice(1), queue[0]];
          queue = rotated;
          resetDrafts(rotated[0] ?? null);
        }}>
          {isEn() ? "Skip" : "Позже"}
        </button>
        <button type="button" class="btn sm primary" disabled={busy} onclick={() => void markDigested()}>
          ✅ {isEn() ? "Processed (complete source)" : "Разобрано"}
        </button>
      </div>
    {/if}
  </div>
</div>

<style>
  .jedi-modal-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(8, 8, 14, 0.64);
    backdrop-filter: blur(4px);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 1200;
    padding: 16px;
  }
  .jedi-digest-card {
    width: min(620px, 100%);
    max-height: 88vh;
    overflow-y: auto;
    background: var(--bg-elevated, var(--bg-surface));
    border: 1px solid var(--accent-border, var(--border-default));
    border-radius: 14px;
    padding: 18px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    box-shadow: 0 20px 55px rgba(0, 0, 0, 0.5);
  }
  .jd-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 12px;
  }
  .jd-title { font-size: 16px; font-weight: 700; color: var(--ink-primary); }
  .jd-sub { font-size: var(--fs-xs, 12px); color: var(--ink-muted); }
  .jd-source {
    background: var(--bg-void, rgba(0, 0, 0, 0.25));
    border: 1px solid var(--border-default);
    border-left: 3px solid var(--accent-border, #9a7ce0);
    border-radius: 10px;
    padding: 10px 12px;
  }
  .jd-source-meta {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 4px;
  }
  .jd-age { font-size: 11px; color: var(--ink-muted); }
  .jd-source-title { font-size: 14px; font-weight: 600; color: var(--ink-primary); word-break: break-word; }
  .jd-modes { display: flex; flex-wrap: wrap; gap: 6px; }
  .jd-form { display: flex; flex-direction: column; gap: 8px; }
  .jd-input {
    width: 100%;
    padding: 8px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-default);
    background: var(--bg-void, var(--bg-surface));
    color: var(--ink-primary);
    font-size: var(--fs-sm, 13px);
  }
  .jd-inline { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
  .jd-chk { display: inline-flex; align-items: center; gap: 6px; font-size: var(--fs-xs, 12px); color: var(--ink-secondary); }
  .jd-mtg-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; }
  .jd-hint { font-size: 11px; color: var(--ink-muted); }
  .jd-actions-row { display: flex; justify-content: flex-start; }
  .jd-log {
    background: rgba(34, 197, 94, 0.08);
    border: 1px solid rgba(34, 197, 94, 0.3);
    border-radius: 8px;
    padding: 6px 10px;
    font-size: 12px;
    color: var(--ok, #22c55e);
  }
  .jd-log-row { line-height: 1.45; }
  .jd-foot { display: flex; justify-content: flex-end; gap: 8px; padding-top: 6px; border-top: 1px solid var(--border-default); }
  .jd-zero { text-align: center; padding: 24px 12px; display: flex; flex-direction: column; align-items: center; gap: 8px; }
  .jd-zero-title { font-size: 16px; font-weight: 700; color: var(--ok, #22c55e); }
  .jd-zero-sub { font-size: var(--fs-xs, 12px); color: var(--ink-muted); }
  .jd-empty { font-size: var(--fs-sm, 13px); color: var(--ink-muted); padding: 18px; text-align: center; }
  @media (max-width: 540px) {
    .jd-mtg-grid { grid-template-columns: 1fr; }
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
  .st-select {
    padding: 6px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-default);
    background: var(--bg-void, var(--bg-surface));
    color: var(--ink-primary);
    font-size: var(--fs-xs, 12px);
  }
</style>
