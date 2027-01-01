<script lang="ts">
  import { tick } from "svelte";
  import { save } from "@tauri-apps/plugin-dialog";
  import { api, isTauriRuntime, type DatePresetDto } from "../api";
  import { clampFixedMenu } from "../popover.svelte";
  import { store } from "../store.svelte";
  import { togglePinnedQuickAction } from "../quickActions";
  import { formatRruleHuman } from "../recurrenceFormat";
  import { isEn, t } from "../i18n.svelte";
  import { platform } from "../platform.svelte";
  import RecurrencePicker from "./RecurrencePicker.svelte";
  import DateTimePicker from "./DateTimePicker.svelte";
  import Icon from "./Icon.svelte";

  let menuEl: HTMLDivElement | undefined = $state();
  let subMode = $state<"main" | "move" | "tags" | "parent" | "focus" | "customDate" | "repeat" | "due" | "priority" | "fairy">("main");
  let fairyDateInput = $state("");
  let newSubtaskTitle = $state("");
  let addingSubtask = $state(false);
  let parentSearch = $state("");
  let extraParentCands = $state.raw<import("../api").ItemSummaryDto[]>([]);
  let clampedPos = $state({ x: 8, y: 8 });

  $effect(() => {
    if (subMode === "parent" && store.contextMenu && store.items.length === 0 && extraParentCands.length === 0) {
      void api.querySmartView({ kind: "all_open" }, 80, 0).then((rows) => {
        extraParentCands = rows;
      });
    }
  });

  function refreshTargetUid(fallbackUid: string): string {
    const cm = store.contextMenu as ({ refreshUid?: string | null } | null);
    return cm?.refreshUid ?? fallbackUid;
  }

  let isBulk = $derived((store.contextMenu?.bulkUids?.length ?? 0) > 1);
  let activeUids = $derived.by(() => {
    const cm = store.contextMenu;
    if (!cm) return [];
    return cm.bulkUids && cm.bulkUids.length > 1 ? cm.bulkUids : [cm.item.uid];
  });

  $effect(() => {
    const cm = store.contextMenu;
    if (!cm) {
      subMode = "main";
      addingSubtask = false;
      return;
    }
    if (cm.initialSub === "subtask") {
      const target = cm.item;
      store.contextMenu = null;
      store.startSubtaskQuickAdd(target.uid, target.title);
      return;
    } else if (cm.initialSub) {
      subMode = cm.initialSub;
      addingSubtask = false;
    } else {
      subMode = "main";
      addingSubtask = false;
    }
  });

  function isPinnedAction(id: string): boolean {
    return (store.appPrefs.pinned_quick_actions ?? []).includes(id);
  }

  $effect(() => {
    const cm = store.contextMenu;
    void subMode;
    void addingSubtask;
    if (!cm) return;
    clampedPos = clampFixedMenu(menuEl, cm.x, cm.y, 8);
    void tick().then(() => {
      if (!store.contextMenu || !menuEl) return;
      clampedPos = clampFixedMenu(menuEl, cm.x, cm.y, 8);
      menuEl.focus();
    });
  });

  function close() {
    store.contextMenu = null;
    subMode = "main";
    addingSubtask = false;
    newSubtaskTitle = "";
  }

  async function applyPresetDate(preset: DatePresetDto) {
    const cm = store.contextMenu;
    if (!cm) return;
    const now = new Date();
    let target: Date;
    let allDay = true;
    if (preset.kind === "minute_offset") {
      target = new Date(now.getTime() + (preset.offset_minutes ?? 120) * 60_000);
      allDay = false;
    } else if (preset.kind === "day_time") {
      target = new Date(now);
      target.setDate(target.getDate() + (preset.offset_days ?? 0));
      target.setHours(preset.hour ?? 19, preset.minute ?? 0, 0, 0);
      allDay = false;
    } else {
      target = new Date(now);
      target.setDate(target.getDate() + (preset.offset_days ?? 0));
      target.setHours(0, 0, 0, 0);
      allDay = true;
    }
    const iso = target.toISOString();
    const uids = [...activeUids];
    const refUid = refreshTargetUid(uids[0]);
    close();
    if (uids.length > 1) {
      await api.bulkUpdateItems({ uids, action: "set_due", due_at: iso, all_day: allDay });
      await store.refreshAfterMutation();
    } else {
      await api.setItemDue(uids[0], iso, allDay);
      await store.refreshAfterMutation(refUid);
    }
  }

  async function clearDate() {
    const cm = store.contextMenu;
    if (!cm) return;
    const uids = [...activeUids];
    const refUid = refreshTargetUid(uids[0]);
    close();
    if (uids.length > 1) {
      await api.bulkUpdateItems({ uids, action: "set_due", due_at: null, all_day: false });
      await store.refreshAfterMutation();
    } else {
      await api.setItemDue(uids[0], null, false);
      await store.refreshAfterMutation(refUid);
    }
  }

  async function applyCustomDateIso(iso: string | null, allDay: boolean) {
    const cm = store.contextMenu;
    if (!cm) return;
    const uids = [...activeUids];
    const refUid = refreshTargetUid(uids[0]);
    close();
    if (uids.length > 1) {
      await api.bulkUpdateItems({ uids, action: "set_due", due_at: iso, all_day: allDay });
      await store.refreshAfterMutation();
    } else {
      await api.setItemDue(uids[0], iso, allDay);
      await store.refreshAfterMutation(refUid);
    }
  }

  async function setPriority(prio: string) {
    const cm = store.contextMenu;
    if (!cm) return;
    const uids = [...activeUids];
    const refUid = refreshTargetUid(uids[0]);
    close();
    if (uids.length > 1) {
      await api.bulkUpdateItems({ uids, action: "set_priority", priority: prio });
      await store.refreshAfterMutation();
    } else {
      const det = await api.getItemDetail(uids[0]);
      if (det) {
        await api.upsertItem({ ...det, priority: prio });
        await store.refreshAfterMutation(refUid);
      }
    }
  }

  async function submitSubtask(e: Event) {
    e.preventDefault();
    const cm = store.contextMenu;
    if (!cm || !newSubtaskTitle.trim()) return;
    await api.createSubtask(cm.item.uid, newSubtaskTitle.trim());
    await store.refreshAfterMutation(cm.item.uid);
    close();
  }

  async function toggleTagOnItem(tagLabel: string) {
    const cm = store.contextMenu;
    if (!cm) return;
    if (isBulk) {
      const uids = [...activeUids];
      await api.bulkUpdateItems({ uids, action: "add_tag", tag: tagLabel });
      await store.refreshAfterMutation();
      store.showToast(isEn() ? `Tag #${tagLabel} added (${uids.length})` : `Метка #${tagLabel} добавлена (${uids.length})`);
      close();
      return;
    }
    const cur = cm.item.tags ?? [];
    const exists = cur.some((t) => t.toLowerCase() === tagLabel.toLowerCase());
    const next = exists
      ? cur.filter((t) => t.toLowerCase() !== tagLabel.toLowerCase())
      : [...cur, tagLabel];
    await api.setItemTags(cm.item.uid, next);
    await store.refreshAfterMutation(refreshTargetUid(cm.item.uid));
    cm.item = { ...cm.item, tags: next };
  }

  async function exportMd() {
    const cm = store.contextMenu;
    if (!cm) return;
    try {
      if (isTauriRuntime()) {
        const safe = cm.item.title.replace(/[\\/:*?"<>|]+/g, "_").slice(0, 48) || "task";
        const path = await save({
          defaultPath: `${safe}.md`,
          filters: [{ name: "Markdown", extensions: ["md"] }],
        });
        if (!path) return;
        await api.exportItemMarkdown(cm.item.uid, path);
        store.showToast(isEn() ? `Saved: ${path}` : `Сохранено: ${path}`);
      } else {
        const md = await api.exportItemMarkdown(cm.item.uid);
        await navigator.clipboard?.writeText(md);
        store.showToast(isEn() ? "Task Markdown copied" : "Markdown задачи скопирован");
      }
    } catch (e) {
      store.showToast(isEn() ? `Export error: ${e}` : `Ошибка экспорта: ${e}`);
    }
    close();
  }
</script>

<svelte:window onkeydown={(e) => store.contextMenu && e.key === "Escape" && close()} />

{#if store.contextMenu}
  {@const item = store.contextMenu.item}
  <div class="ctx-backdrop" role="presentation" onclick={close}>
    <div
      class="ctx-menu hairline-panel"
      bind:this={menuEl}
      style="left: {clampedPos.x}px; top: {clampedPos.y}px;"
      role="menu"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.key === "Escape" && close()}
    >
      <div class="ctx-sheet-handle" aria-hidden="true"></div>
      {#if isBulk}
        <div class="bulk-badge">{isEn() ? `Selected tasks: ${activeUids.length}` : `Выбрано задач: ${activeUids.length}`}</div>
      {/if}
      {#if subMode === "main"}
        <div class="bar-label">
          <span>{t("dueDate")}</span>
          <div class="bar-right">
            <span class="pin-quota tabular" title={isEn() ? "Quick actions on task row" : "Быстрые действия на строке задачи"}>
              {(store.appPrefs.pinned_quick_actions ?? []).length}/5
            </span>
            <button
              class="cfg-link"
              onclick={() => {
                close();
                store.settingsSection = "dates";
                store.settingsModalOpen = true;
              }}
              title={t("settings")}
            >
              {t("settings")}
            </button>
          </div>
        </div>
        <div class="icon-strip">
          {#each store.datePresets.filter((p) => p.enabled) as preset (preset.id)}
            {@const pinId = preset.id === "today" ? "due_today" : preset.id === "tonight" ? "due_tonight" : preset.id === "tomorrow" ? "due_tomorrow" : preset.id === "next_week" ? "due_next_week" : "due_custom_time"}
            <div class="strip-cell">
              <button class="strip-btn" onclick={() => applyPresetDate(preset)} title={preset.label}>
                {#if preset.id === "today"}<Icon name="sun" size={14} />
                {:else if preset.id === "tonight"}<Icon name="moon" size={14} />
                {:else if preset.id === "tomorrow"}<Icon name="sunrise" size={14} />
                {:else if preset.id === "next_week"}<span class="strip-txt">+7</span>
                {:else}<Icon name="clock" size={14} />
                {/if}
              </button>
              <button
                type="button"
                class="strip-pin-dot"
                class:pinned={isPinnedAction(pinId)}
                onclick={(e) => { e.stopPropagation(); togglePinnedQuickAction(pinId); }}
                title={isEn() ? `Pin "${preset.label}" to row` : `Закрепить «${preset.label}»`}
                aria-label={preset.label}
              >●</button>
            </div>
          {/each}
          <div class="strip-cell">
            <button class="strip-btn" onclick={() => (subMode = "customDate")} title={isEn() ? "Pick date and time" : "Выбрать дату и время"}>
              <Icon name="calendar" size={14} />
            </button>
            <button
              type="button"
              class="strip-pin-dot"
              class:pinned={isPinnedAction("due_pick_date")}
              onclick={(e) => { e.stopPropagation(); togglePinnedQuickAction("due_pick_date"); }}
              title={isEn() ? 'Pin "Pick date" to row' : "Закрепить «Выбор даты»"}
            >●</button>
          </div>
          <div class="strip-cell">
            <button class="strip-btn" onclick={clearDate} title={isEn() ? "Clear date" : "Убрать дату"}>
              <Icon name="ban" size={14} />
            </button>
            <button
              type="button"
              class="strip-pin-dot"
              class:pinned={isPinnedAction("due_clear")}
              onclick={(e) => { e.stopPropagation(); togglePinnedQuickAction("due_clear"); }}
              title={isEn() ? 'Pin "Clear date" to row' : "Закрепить «Сбросить дату»"}
            >●</button>
          </div>
        </div>

        <div class="bar-label">
          <span>{t("priority")}</span>
          <button
            class="strip-pin-mini"
            class:pinned={isPinnedAction("priority_high")}
            onclick={() => togglePinnedQuickAction("priority_high")}
            title={isEn() ? "Pin high priority to task row (×1.5)" : "Закрепить высокий приоритет на строку задачи (×1.5)"}
          >
            <Icon name="paperclip" size={12} />
          </button>
        </div>
        <div class="icon-strip">
          <button class="strip-btn flag-high" class:active={item.priority === "high"} onclick={() => setPriority("high")} title={isEn() ? "High" : "Высокий"}>
            <Icon name="flag" size={14} filled={item.priority === "high"} />
          </button>
          <button class="strip-btn flag-med" class:active={item.priority === "medium"} onclick={() => setPriority("medium")} title={isEn() ? "Medium" : "Средний"}>
            <Icon name="flag" size={14} filled={item.priority === "medium"} />
          </button>
          <button class="strip-btn flag-low" class:active={item.priority === "low"} onclick={() => setPriority("low")} title={isEn() ? "Low" : "Низкий"}>
            <Icon name="flag" size={14} filled={item.priority === "low"} />
          </button>
          <button class="strip-btn" class:active={item.priority === "none"} onclick={() => setPriority("none")} title={isEn() ? "None" : "Нет"}>
            <Icon name="flag" size={14} />
          </button>
          <button
            class="strip-btn"
            class:active={isPinnedAction("due_today")}
            onclick={() => togglePinnedQuickAction("due_today")}
            title={isEn() ? 'Pin "Today" button to quick actions' : "Закрепить кнопку «На сегодня» в быстрые действия"}
          >
            <Icon name="paperclip" size={13} />
          </button>
        </div>

        {#if !isBulk && item.kind !== "note"}
          <div class="sep"></div>
          {#if (store.appPrefs.jedi_mode ?? "off") !== "off"}
            <div class="bar-label"><span>{t("jediEdition")}</span></div>
            <div class="jedi-box-strip">
              <button
                type="button"
                class="strip-btn jedi-box-btn"
                class:active={item.jedi_box === "must_today"}
                onclick={async () => {
                  const uid = item.uid;
                  const ref = refreshTargetUid(uid);
                  close();
                  try {
                    await api.moveItemJediBox(uid, "must_today");
                    await store.refreshAfterMutation(ref);
                  } catch (err) {
                    console.warn("[jedi] ctx move must_today failed:", err);
                    store.showToast(String(err));
                  }
                }}
              >{t("jediToMust")}</button>
              <button
                type="button"
                class="strip-btn jedi-box-btn"
                class:active={item.jedi_box === "can_week"}
                onclick={async () => {
                  const uid = item.uid;
                  const ref = refreshTargetUid(uid);
                  close();
                  try {
                    await api.moveItemJediBox(uid, "can_week");
                    await store.refreshAfterMutation(ref);
                  } catch (err) {
                    console.warn("[jedi] ctx move can_week failed:", err);
                    store.showToast(String(err));
                  }
                }}
              >{t("jediToWeek")}</button>
              <button
                type="button"
                class="strip-btn jedi-box-btn"
                class:active={item.jedi_box === "later"}
                onclick={async () => {
                  const uid = item.uid;
                  const ref = refreshTargetUid(uid);
                  close();
                  try {
                    await api.moveItemJediBox(uid, "later");
                    await store.refreshAfterMutation(ref);
                  } catch (err) {
                    console.warn("[jedi] ctx move later failed:", err);
                    store.showToast(String(err));
                  }
                }}
              >{t("jediToLater")}</button>
            </div>
            <div class="ctx-item-wrap">
              <button
                type="button"
                class="ctx-row"
                onclick={async () => {
                  const uid = item.uid;
                  const ref = refreshTargetUid(uid);
                  const isDeferred = Boolean(item.defer_until && item.defer_until > Date.now());
                  close();
                  try {
                    if (isDeferred) {
                      await api.setItemJediFlags({ uid, clearDeferUntil: true });
                      store.showToast(isEn() ? "Returned from hidden" : "Возвращено из скрытых");
                    } else {
                      await api.moveItemJediBox(uid, "later", Date.now() + 7 * 86_400_000);
                      store.showToast(isEn() ? "Hidden for 7 days" : "Скрыто на 7 дней");
                    }
                    await store.refreshAfterMutation(ref);
                  } catch (err) {
                    store.showToast(String(err));
                  }
                }}
              >
                <span class="ctx-left">
                  <span class="ctx-ico-slot"><Icon name="clock" size={14} color={item.defer_until && item.defer_until > Date.now() ? "var(--accent-text)" : "currentColor"} /></span>
                  <span>{item.defer_until && item.defer_until > Date.now() ? (isEn() ? "Return from hidden" : "Вернуть из скрытых") : (isEn() ? "Hide 7d" : "Скрыть 7д")}</span>
                </span>
              </button>
              <span class="pin-action-spacer" aria-hidden="true"></span>
            </div>
            <div class="ctx-item-wrap">
              <button
                type="button"
                class="ctx-row"
                onclick={() => {
                  const d = new Date(Date.now() + 7 * 86_400_000);
                  fairyDateInput = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
                  subMode = "fairy";
                }}
              >
                <span class="ctx-left">
                  <span class="ctx-ico-slot"><Icon name="calendar" size={14} /></span>
                  <span>{t("jediFairyHideUntil")}</span>
                </span>
                <Icon name="chevron-right" size={13} color="var(--ink-muted)" />
              </button>
              <span class="pin-action-spacer" aria-hidden="true"></span>
            </div>
          {/if}
          <div class="ctx-item-wrap">
            <button
              type="button"
              class="ctx-row"
              onclick={async () => {
                const uid = item.uid;
                const nextGreen = !item.is_green;
                const ref = refreshTargetUid(uid);
                close();
                try {
                  await api.setItemJediFlags({ uid, isGreen: nextGreen });
                  await store.refreshAfterMutation(ref);
                } catch (err) {
                  console.warn("[jedi] ctx isGreen failed:", err);
                  store.showToast(String(err));
                }
              }}
            >
              <span class="ctx-left">
                <span class="ctx-ico-slot"><span class="ctx-green-dot" class:on={Boolean(item.is_green)}></span></span>
                <span>{t("jediGreenToggle").replace(/^🟢\s*/, "")}</span>
              </span>
              {#if item.is_green}<span class="acc"><Icon name="check" size={13} /></span>{/if}
            </button>
            <span class="pin-action-spacer" aria-hidden="true"></span>
          </div>
          {#if (store.appPrefs.jedi_mode ?? "off") !== "off"}
            <div class="ctx-item-wrap">
              <button
                type="button"
                class="ctx-row"
                onclick={async () => {
                  const uid = item.uid;
                  const nextProj = !item.is_project;
                  const ref = refreshTargetUid(uid);
                  close();
                  try {
                    await api.setItemJediFlags({ uid, isProject: nextProj });
                    await store.refreshAfterMutation(ref);
                  } catch (err) {
                    store.showToast(String(err));
                  }
                }}
              >
                <span class="ctx-left">
                  <span class="ctx-ico-slot"><Icon name="folder" size={14} color={item.is_project ? "var(--accent-text)" : "currentColor"} /></span>
                  <span>{isEn() ? "Project" : "Проект"}</span>
                </span>
                {#if item.is_project}<span class="acc"><Icon name="check" size={13} /></span>{/if}
              </button>
              <span class="pin-action-spacer" aria-hidden="true"></span>
            </div>
            <div class="ctx-item-wrap">
              <button
                type="button"
                class="ctx-row"
                onclick={() => {
                  const target = item;
                  close();
                  store.jediRadishRequest = target;
                }}
              >
                <span class="ctx-left">
                  <span class="ctx-ico-slot"><Icon name="sparkles" size={14} color="var(--accent-text)" /></span>
                  <span>{isEn() ? "Simplify step" : "Упростить шаг"}</span>
                </span>
              </button>
              <span class="pin-action-spacer" aria-hidden="true"></span>
            </div>
            <div class="ctx-item-wrap">
              <button
                type="button"
                class="ctx-row"
                onclick={async () => {
                  const uid = item.uid;
                  const ref = refreshTargetUid(uid);
                  close();
                  try {
                    const res = await api.createWaitingFollowupTask(uid);
                    await store.refreshAfterMutation(ref);
                    if (res) {
                      store.showToast(isEn() ? "Follow-up added to Waiting-For" : "Контроль добавлен в «Долги»");
                    }
                  } catch (err) {
                    console.warn("[jedi] ctx followup failed:", err);
                    store.showToast(String(err));
                  }
                }}
              >
                <span class="ctx-left">
                  <span class="ctx-ico-slot"><Icon name="users" size={14} /></span>
                  <span class="truncate">{t("jediCreateWaitingFollowup")}</span>
                </span>
              </button>
              <span class="pin-action-spacer" aria-hidden="true"></span>
            </div>
          {/if}
        {/if}

        <div class="sep"></div>

        {#if !isBulk}
          <div class="ctx-item-wrap">
            <button
              class="ctx-row"
              onclick={() => {
                const target = item;
                close();
                store.startSubtaskQuickAdd(target.uid, target.title);
              }}
            >
              <span class="ctx-left"><Icon name="subtask" size={14} /><span>{isEn() ? "Add subtask" : "Добавить подзадачу"}</span></span>
            </button>
            <button class="pin-action-btn" class:pinned={isPinnedAction("add_subtask")} onclick={() => togglePinnedQuickAction("add_subtask")} title={isEn() ? "Pin to quick actions" : "Закрепить в быстрых действиях"}>
              <Icon name="paperclip" size={12} />
            </button>
          </div>

          <div class="ctx-item-wrap">
            <button class="ctx-row" onclick={() => (subMode = "parent")}>
              <span class="ctx-left"><Icon name="link" size={14} /><span>{isEn() ? "Link parent task" : "Связать родительскую задачу"}</span></span>
              <Icon name="chevron-right" size={13} color="var(--ink-muted)" />
            </button>
            <button class="pin-action-btn" class:pinned={isPinnedAction("link_parent")} onclick={() => togglePinnedQuickAction("link_parent")} title={isEn() ? "Pin to quick actions" : "Закрепить в быстрых действиях"}>
              <Icon name="paperclip" size={12} />
            </button>
          </div>

          <div class="ctx-item-wrap">
            <button class="ctx-row" onclick={async () => { const ref = refreshTargetUid(item.uid); await api.toggleItemPin(item.uid); await store.refreshAfterMutation(ref); close(); }}>
              <span class="ctx-left"><Icon name="pin" size={14} /><span>{item.pinned ? t("unpin") : t("pin")}</span></span>
            </button>
            <button class="pin-action-btn" class:pinned={isPinnedAction("pin")} onclick={() => togglePinnedQuickAction("pin")} title={isEn() ? "Pin to quick actions" : "Закрепить в быстрых действиях"}>
              <Icon name="paperclip" size={12} />
            </button>
          </div>
        {:else}
          <div class="ctx-item-wrap">
            <button class="ctx-row" onclick={async () => { const uids = [...activeUids]; close(); await api.bulkUpdateItems({ uids, action: "complete" }); await store.refreshAfterMutation(); }}>
              <span class="ctx-left"><Icon name="check" size={14} /><span>{isEn() ? `Complete selected (${activeUids.length})` : `Завершить выбранные (${activeUids.length})`}</span></span>
            </button>
          </div>
        {/if}

        <div class="ctx-item-wrap">
          <button
            class="ctx-row"
            onclick={async () => {
              const uids = [...activeUids];
              const act = item.status === "cancelled" ? "reopen" : "cancel";
              close();
              if (uids.length > 1) {
                await api.bulkUpdateItems({ uids, action: act });
                await store.refreshAfterMutation();
              } else {
                const ref = refreshTargetUid(uids[0]);
                await api.setItemStatus(uids[0], item.status === "cancelled" ? "open" : "cancelled");
                await store.refreshAfterMutation(ref);
              }
            }}
          >
            <span class="ctx-left"><Icon name="ban" size={14} /><span>{item.status === "cancelled" ? (isEn() ? "Reopen" : "Вернуть в открытые") : (isEn() ? "Won't do" : "Не буду делать")}</span></span>
          </button>
          <button class="pin-action-btn" class:pinned={isPinnedAction("cancel")} onclick={() => togglePinnedQuickAction("cancel")} title={isEn() ? "Pin to quick actions" : "Закрепить в быстрых действиях"}>
            <Icon name="paperclip" size={12} />
          </button>
        </div>

        <div class="ctx-item-wrap">
          <button class="ctx-row" onclick={() => (subMode = "move")}>
            <span class="ctx-left"><Icon name="folder" size={14} /><span>{t("moveToList")}</span></span>
            <Icon name="chevron-right" size={13} color="var(--ink-muted)" />
          </button>
          <button class="pin-action-btn" class:pinned={isPinnedAction("move")} onclick={() => togglePinnedQuickAction("move")} title={isEn() ? "Pin to quick actions" : "Закрепить в быстрых действиях"}>
            <Icon name="paperclip" size={12} />
          </button>
        </div>

        <div class="ctx-item-wrap">
          <button class="ctx-row" onclick={() => (subMode = "tags")}>
            <span class="ctx-left"><Icon name="tag" size={14} /><span>{t("tags")}</span></span>
            <Icon name="chevron-right" size={13} color="var(--ink-muted)" />
          </button>
          <button class="pin-action-btn" class:pinned={isPinnedAction("tags")} onclick={() => togglePinnedQuickAction("tags")} title={isEn() ? "Pin to quick actions" : "Закрепить в быстрых действиях"}>
            <Icon name="paperclip" size={12} />
          </button>
        </div>

        {#if !isBulk}
          <div class="ctx-item-wrap">
            <button class="ctx-row" onclick={() => (subMode = "repeat")}>
              <span class="ctx-left">
                <Icon name="repeat" size={14} color={item.repeat_rrule ? "var(--accent)" : "currentColor"} />
                <span class="truncate">{item.repeat_rrule ? (isEn() ? `Repeat: ${formatRruleHuman(item.repeat_rrule)}` : `Повтор: ${formatRruleHuman(item.repeat_rrule)}`) : (isEn() ? "Repeat" : "Повтор")}</span>
              </span>
              <Icon name="chevron-right" size={13} color="var(--ink-muted)" />
            </button>
          </div>

          <div class="ctx-item-wrap">
            <button
              class="ctx-row"
              onclick={async () => {
                const target = item;
                close();
                store.focus = await api.focusAction("start_focus", target.uid, target.title);
                store.activeTab = "pomodoro";
              }}
            >
              <span class="ctx-left"><Icon name="pomodoro" size={14} /><span>{isEn() ? "Focus" : "Сфокусируйся"}</span></span>
            </button>
            <button class="pin-action-btn" class:pinned={isPinnedAction("focus")} onclick={() => togglePinnedQuickAction("focus")} title={isEn() ? "Pin to quick actions" : "Закрепить в быстрых действиях"}>
              <Icon name="paperclip" size={12} />
            </button>
          </div>

          {#if platform.caps.multi_window}
          <div class="ctx-item-wrap">
            <button
              class="ctx-row"
              onclick={async () => {
                const uid = item.uid;
                const title = item.title;
                close();
                try {
                  await api.openPopoutWindow("item", uid, title, false);
                } catch (err) {
                  store.showToast(String(err));
                }
              }}
            >
              <span class="ctx-left"><Icon name="external-link" size={14} /><span>{isEn() ? "Open in separate window" : "Открыть в отдельном окне"}</span></span>
            </button>
            <button class="pin-action-btn" class:pinned={isPinnedAction("popout")} onclick={() => togglePinnedQuickAction("popout")} title={isEn() ? "Pin to quick actions" : "Закрепить в быстрых действиях"}>
              <Icon name="paperclip" size={12} />
            </button>
          </div>
          {/if}

          <div class="sep"></div>

          <div class="ctx-item-wrap">
            <button class="ctx-row" onclick={async () => { const dup = await api.duplicateItem(item.uid); const ref = refreshTargetUid(dup?.uid ?? item.uid); await store.refreshAfterMutation(ref); close(); }}>
              <span class="ctx-left"><Icon name="copy" size={14} /><span>{t("duplicate")}</span></span>
            </button>
            <button class="pin-action-btn" class:pinned={isPinnedAction("duplicate")} onclick={() => togglePinnedQuickAction("duplicate")} title={isEn() ? "Pin to quick actions" : "Закрепить в быстрых действиях"}>
              <Icon name="paperclip" size={12} />
            </button>
          </div>

          <div class="ctx-item-wrap">
            <button
              class="ctx-row"
              onclick={async () => {
                await api.createTemplateFromItem(item.uid);
                await store.refreshTemplates();
                store.showToast(isEn() ? `Template "${item.title}" saved` : `Шаблон «${item.title}» сохранён`);
                close();
              }}
            >
              <span class="ctx-left"><Icon name="file-text" size={14} /><span>{isEn() ? "Save as template" : "Сохранить как шаблон"}</span></span>
            </button>
          </div>

          <div class="ctx-item-wrap">
            <button class="ctx-row" onclick={async () => { await navigator.clipboard?.writeText(`ticklite://item/${item.uid}`); store.showToast(isEn() ? "Link copied" : "Ссылка скопирована"); close(); }}>
              <span class="ctx-left"><Icon name="link" size={14} /><span>{isEn() ? "Copy link" : "Копировать ссылку"}</span></span>
            </button>
            <button class="pin-action-btn" class:pinned={isPinnedAction("copy_link")} onclick={() => togglePinnedQuickAction("copy_link")} title={isEn() ? "Pin to quick actions" : "Закрепить в быстрых действиях"}>
              <Icon name="paperclip" size={12} />
            </button>
          </div>

          <div class="ctx-item-wrap">
            <button class="ctx-row" onclick={async () => { const nextKind = item.kind === "note" ? "task" : "note"; const ref = refreshTargetUid(item.uid); await api.convertItemKind(item.uid, nextKind); await store.refreshAfterMutation(ref); close(); }}>
              <span class="ctx-left"><Icon name="note" size={14} /><span>{item.kind === "note" ? (isEn() ? "Convert to task" : "Преобразовать в задачу") : (isEn() ? "Convert to note" : "Преобразовать в заметку")}</span></span>
            </button>
            <button class="pin-action-btn" class:pinned={isPinnedAction("convert_kind")} onclick={() => togglePinnedQuickAction("convert_kind")} title={isEn() ? "Pin to quick actions" : "Закрепить в быстрых действиях"}>
              <Icon name="paperclip" size={12} />
            </button>
          </div>

          <div class="ctx-item-wrap">
            <button class="ctx-row" onclick={exportMd}>
              <span class="ctx-left"><Icon name="download" size={14} /><span>{isEn() ? "Export to Markdown (.md)" : "Экспорт в Markdown (.md)"}</span></span>
            </button>
            <button class="pin-action-btn" class:pinned={isPinnedAction("export_md")} onclick={() => togglePinnedQuickAction("export_md")} title={isEn() ? "Pin to quick actions" : "Закрепить в быстрых действиях"}>
              <Icon name="paperclip" size={12} />
            </button>
          </div>
          <div class="ctx-item-wrap">
            <button
              class="ctx-row"
              onclick={async () => {
                const targetUid = item.uid;
                close();
                const det = await api.getItemDetail(targetUid);
                if (det) store.openPdfExport(det);
              }}
            >
              <span class="ctx-left"><Icon name="file-text" size={14} /><span>{t("exportPdf")}</span></span>
            </button>
            <button class="pin-action-btn" class:pinned={isPinnedAction("export_pdf")} onclick={() => togglePinnedQuickAction("export_pdf")} title={isEn() ? "Pin to quick actions" : "Закрепить в быстрых действиях"}>
              <Icon name="paperclip" size={12} />
            </button>
          </div>
        {/if}

        <div class="sep"></div>

        <div class="ctx-item-wrap">
          <button
            class="ctx-row danger"
            onclick={async () => {
              const uids = [...activeUids];
              close();
              if (uids.length > 1) {
                await api.bulkUpdateItems({ uids, action: "trash" });
                await store.refreshAfterMutation();
                store.showToast(isEn() ? `Deleted tasks: ${uids.length}` : `Удалено задач: ${uids.length}`);
              } else {
                const ref = store.contextMenu ? (store.contextMenu as { refreshUid?: string | null }).refreshUid : null;
                await store.moveToTrash(uids[0]);
                if (ref && ref !== uids[0]) {
                  await store.refreshAfterMutation(ref);
                }
              }
            }}
          >
            <span class="ctx-left"><Icon name="trash" size={14} /><span>{isBulk ? `${t("delete")} (${activeUids.length})` : t("deleteToTrash")}</span></span>
          </button>
          <button class="pin-action-btn" class:pinned={isPinnedAction("delete")} onclick={() => togglePinnedQuickAction("delete")} title={isEn() ? "Pin to quick actions" : "Закрепить в быстрых действиях"}>
            <Icon name="paperclip" size={12} />
          </button>
        </div>

      {:else if subMode === "move"}
        <button class="back-btn" onclick={() => (subMode = "main")}>
          <Icon name="chevron-left" size={14} /> {isEn() ? "Back · Move to" : "Назад · Переместить в"}
        </button>
        <div class="sub-scroll">
          {#each store.sidebar?.lists ?? [] as lst (lst.uid)}
            <button
              class="ctx-row"
              class:active={!isBulk && lst.uid === item.list_uid}
              onclick={async () => {
                const uids = [...activeUids];
                close();
                if (uids.length > 1) {
                  await api.bulkUpdateItems({ uids, action: "move_list", list_uid: lst.uid });
                  await store.refreshAfterMutation();
                } else {
                  const ref = refreshTargetUid(uids[0]);
                  await api.moveItemToList(uids[0], lst.uid);
                  await store.refreshAfterMutation(ref);
                }
              }}
            >
              <span>{lst.name}</span>
              {#if !isBulk && lst.uid === item.list_uid}<span class="acc"><Icon name="check" size={13} /></span>{/if}
            </button>
          {/each}
        </div>

      {:else if subMode === "tags"}
        <button class="back-btn" onclick={() => (subMode = "main")}>
          <Icon name="chevron-left" size={14} /> {isEn() ? "Back · Tags" : "Назад · Метки"}
        </button>
        <div class="sub-scroll">
          {#each store.sidebar?.tags ?? [] as tg (tg.uid)}
            {@const active = (item.tags ?? []).some((t) => t.toLowerCase() === tg.label.toLowerCase() || t.toLowerCase() === tg.uid)}
            <button class="ctx-row" onclick={() => toggleTagOnItem(tg.label)}>
              <span>#{tg.label}</span>
              {#if active}<span class="acc"><Icon name="check" size={13} /></span>{/if}
            </button>
          {/each}
        </div>

      {:else if subMode === "repeat"}
        <button class="back-btn" onclick={() => (subMode = "main")}>
          <Icon name="chevron-left" size={14} /> {isEn() ? "Back · Repeat" : "Назад · Повтор"}
        </button>
        <div style="display:flex;justify-content:center;padding:2px 0">
          <RecurrencePicker
            value={item.repeat_rrule}
            baseDate={item.due_at}
            repeatMode={item.repeat_mode}
            onApply={async (nextRrule, nextMode) => {
              const det = await api.getItemDetail(item.uid);
              close();
              if (det) {
                const ref = refreshTargetUid(item.uid);
                await api.upsertItem({ ...det, repeat_rrule: nextRrule });
                if (nextRrule && nextMode) {
                  await api.setItemJediFlags({ uid: item.uid, repeatMode: nextMode });
                }
                await store.refreshAfterMutation(ref);
                store.showToast(
                  nextRrule
                    ? (isEn() ? `Repeat: ${formatRruleHuman(nextRrule)}` : `Повтор: ${formatRruleHuman(nextRrule)}`)
                    : (isEn() ? "Repeat disabled" : "Повторение отключено"),
                );
              }
            }}
            onClose={() => close()}
          />
        </div>

      {:else if subMode === "focus"}
        <button class="back-btn" onclick={() => (subMode = "main")}>
          <Icon name="chevron-left" size={14} /> {isEn() ? "Back · Focus" : "Назад · Фокус"}
        </button>
        <button class="ctx-row" onclick={async () => { store.focus = await api.focusAction("start_focus", item.uid, item.title); store.activeTab = "pomodoro"; close(); }}>
          <span class="ctx-left"><Icon name="pomodoro" size={14} /><span>{isEn() ? "Start Pomodoro" : "Запустить Помодоро"}</span></span>
        </button>
        <button class="ctx-row" onclick={async () => { store.focus = await api.focusAction("start_stopwatch", item.uid, item.title); store.activeTab = "pomodoro"; close(); }}>
          <span class="ctx-left"><Icon name="clock" size={14} /><span>{isEn() ? "Start Stopwatch" : "Запустить Секундомер"}</span></span>
        </button>

      {:else if subMode === "due" || subMode === "customDate"}
        <div class="dtp-embed-wrap">
          <DateTimePicker
            value={item.due_at ?? null}
            allDay={Boolean(item.all_day)}
            lang={store.appPrefs.language}
            showTime={true}
            showPresets={true}
            onApply={(iso, isAllDay) => void applyCustomDateIso(iso, isAllDay)}
            onCancel={() => (subMode = "main")}
          />
        </div>

      {:else if subMode === "priority"}
        <button class="back-btn" onclick={() => (subMode = "main")}>
          <Icon name="chevron-left" size={14} /> {t("priority")}
        </button>
        <div class="sub-scroll">
          <button type="button" class="ctx-row flag-high" onclick={() => setPriority("high")}>
            <span class="ctx-left"><Icon name="flag" size={16} filled={true} /><span>{t("priorityHigh")}</span></span>
            {#if item.priority === "high"}<span class="acc"><Icon name="check" size={15} /></span>{/if}
          </button>
          <button type="button" class="ctx-row flag-med" onclick={() => setPriority("medium")}>
            <span class="ctx-left"><Icon name="flag" size={16} filled={true} /><span>{t("priorityMedium")}</span></span>
            {#if item.priority === "medium"}<span class="acc"><Icon name="check" size={15} /></span>{/if}
          </button>
          <button type="button" class="ctx-row flag-low" onclick={() => setPriority("low")}>
            <span class="ctx-left"><Icon name="flag" size={16} filled={true} /><span>{t("priorityLow")}</span></span>
            {#if item.priority === "low"}<span class="acc"><Icon name="check" size={15} /></span>{/if}
          </button>
          <button type="button" class="ctx-row" onclick={() => setPriority("none")}>
            <span class="ctx-left"><Icon name="flag" size={16} /><span>{t("priorityNone")}</span></span>
            {#if item.priority === "none"}<span class="acc"><Icon name="check" size={15} /></span>{/if}
          </button>
        </div>

      {:else if subMode === "fairy"}
        <button class="back-btn" onclick={() => (subMode = "main")}>
          <Icon name="chevron-left" size={14} /> {t("jediFairyHideUntil")}
        </button>
        <div class="custom-date-box">
          <div class="btn-pair">
            {#each [3, 7, 14] as d (d)}
              <button
                type="button"
                class="mini-cancel"
                onclick={async () => {
                  const uid = item.uid;
                  const ref = refreshTargetUid(uid);
                  close();
                  try {
                    await api.moveItemJediBox(uid, "later", Date.now() + d * 86_400_000);
                    await store.refreshAfterMutation(ref);
                  } catch (err) {
                    console.warn("[jedi] ctx fairy preset failed:", err);
                    store.showToast(String(err));
                  }
                }}
              >+{d}{isEn() ? "d" : "д"}</button>
            {/each}
          </div>
          <input type="date" bind:value={fairyDateInput} />
          <div class="btn-pair">
            <button type="button" class="mini-cancel" onclick={() => (subMode = "main")}>{t("cancel")}</button>
            <button
              type="button"
              class="mini-ok"
              onclick={async () => {
                if (!fairyDateInput) return;
                const ms = new Date(`${fairyDateInput}T09:00:00`).getTime();
                if (Number.isNaN(ms)) return;
                const uid = item.uid;
                const ref = refreshTargetUid(uid);
                close();
                try {
                  await api.moveItemJediBox(uid, "later", ms);
                  await store.refreshAfterMutation(ref);
                } catch (err) {
                  console.warn("[jedi] ctx fairy date failed:", err);
                  store.showToast(String(err));
                }
              }}
            >{t("apply")}</button>
          </div>
        </div>

      {:else if subMode === "parent"}
        {@const pool = store.items.length > 0 ? store.items : extraParentCands}
        <button class="back-btn" onclick={() => (subMode = "main")}>
          <Icon name="chevron-left" size={14} /> {isEn() ? "Back · Parent" : "Назад · Родитель"}
        </button>
        <input class="parent-q" type="text" bind:value={parentSearch} placeholder={isEn() ? "Filter list tasks..." : "Фильтр задач списка..."} />
        <div class="sub-scroll">
          {#if item.parent_uid}
            <button class="ctx-row danger" onclick={async () => { const ref = refreshTargetUid(item.uid); await api.linkParentItem(item.uid, null); await store.refreshAfterMutation(ref); close(); }}>
              <span>{isEn() ? "Unlink from parent" : "Отвязать от родителя"}</span>
            </button>
          {/if}
          {#each pool.filter((x) => x.uid !== item.uid && x.title.toLowerCase().includes(parentSearch.toLowerCase())).slice(0, 20) as cand (cand.uid)}
            <button class="ctx-row" onclick={async () => { const ref = refreshTargetUid(item.uid); await api.linkParentItem(item.uid, cand.uid); await store.refreshAfterMutation(ref); close(); }}>
              <span class="truncate">{cand.title}</span>
            </button>
          {/each}
        </div>
      {/if}
    </div>
  </div>
{/if}

<style>
  .ctx-backdrop {
    position: fixed;
    inset: 0;
    z-index: 85;
  }
  .ctx-menu {
    position: fixed;
    width: min(288px, calc(100vw - 16px));
    max-width: calc(100vw - 16px);
    box-sizing: border-box;
    background: var(--bg-overlay);
    border-radius: 12px;
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: calc(100vh - 16px);
    overflow-y: auto;
  }
  .bulk-badge {
    font-size: 11px;
    font-weight: 700;
    color: var(--accent-text);
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    border-radius: 6px;
    padding: 4px 8px;
    margin-bottom: 4px;
    text-align: center;
  }
  .bar-label {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-size: 10.5px;
    color: var(--ink-muted);
    padding: 2px 6px;
  }
  .bar-right {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  .pin-quota {
    font-size: 10px;
    color: var(--ink-muted);
    background: var(--bg-interactive);
    padding: 0 5px;
    border-radius: 4px;
  }
  .strip-txt {
    font-size: 11px;
    font-weight: 700;
  }
  .strip-pin-mini {
    color: var(--ink-muted);
    padding: 2px;
    border-radius: 4px;
    opacity: 0.5;
  }
  .strip-pin-mini:hover,
  .strip-pin-mini.pinned {
    opacity: 1;
    color: var(--accent-text);
  }
  .cfg-link {
    font-size: 10.5px;
    color: var(--accent-text);
  }
  .ctx-item-wrap {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .ctx-item-wrap .ctx-row {
    flex: 1;
    min-width: 0;
  }
  .pin-action-btn {
    width: 24px;
    height: 26px;
    border-radius: 5px;
    display: grid;
    place-items: center;
    color: var(--ink-muted);
    opacity: 0.35;
    flex-shrink: 0;
  }
  .ctx-item-wrap:hover .pin-action-btn,
  .pin-action-btn.pinned {
    opacity: 1;
  }
  .pin-action-btn.pinned {
    color: var(--accent-text);
    background: var(--accent-soft);
  }
  .pin-action-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .ctx-left {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .ctx-ico-slot {
    width: 14px;
    height: 14px;
    display: inline-grid;
    place-items: center;
    flex-shrink: 0;
  }
  .pin-action-spacer {
    width: 24px;
    height: 26px;
    flex-shrink: 0;
  }
  .ctx-green-dot {
    width: 11px;
    height: 11px;
    border-radius: 999px;
    border: 1.5px solid var(--ink-muted);
    background: transparent;
    flex-shrink: 0;
  }
  .ctx-green-dot.on {
    background: #22c55e;
    border-color: #22c55e;
    box-shadow: 0 0 6px rgba(34, 197, 94, 0.45);
  }
  .icon-strip {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 4px;
    padding: 2px 4px 4px;
  }
  .jedi-box-strip {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 4px;
    padding: 2px 4px 4px;
  }
  .jedi-box-btn {
    font-size: 11px;
    padding: 0 4px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .strip-cell {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 1px;
  }
  .strip-cell .strip-btn {
    width: 100%;
  }
  .strip-pin-dot {
    font-size: 7px;
    line-height: 1;
    height: 10px;
    width: 100%;
    color: var(--ink-muted);
    opacity: 0.25;
    border-radius: 3px;
    display: grid;
    place-items: center;
  }
  .strip-cell:hover .strip-pin-dot,
  .strip-pin-dot.pinned {
    opacity: 1;
  }
  .strip-pin-dot.pinned {
    color: var(--accent-text);
  }
  .dtp-embed-wrap {
    display: flex;
    justify-content: center;
  }
  .strip-btn {
    height: 28px;
    border-radius: 6px;
    background: var(--bg-interactive);
    font-size: 13px;
    display: grid;
    place-items: center;
    color: var(--ink-secondary);
    border: 1px solid transparent;
  }
  .strip-btn:hover {
    background: rgba(255, 255, 255, 0.08);
    color: var(--ink-primary);
  }
  .strip-btn.active {
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .flag-high { color: var(--danger); }
  .flag-med { color: var(--warn); }
  .flag-low { color: var(--info); }
  .sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 3px 0;
  }
  .ctx-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 8px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--ink-secondary);
    text-align: left;
    gap: 8px;
  }
  .ctx-row:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .ctx-row.danger:hover {
    color: var(--danger);
    background: rgba(255, 77, 109, 0.12);
  }
  .acc { color: var(--accent-text); font-weight: 700; }
  .back-btn {
    display: flex;
    align-items: center;
    gap: 6px;
    text-align: left;
    padding: 6px 8px;
    font-size: 12px;
    font-weight: 600;
    color: var(--accent-text);
    border-bottom: 1px solid var(--border-subtle);
    margin-bottom: 4px;
  }
  .sub-scroll {
    max-height: 280px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .sub-form {
    display: flex;
    gap: 4px;
    padding: 4px;
  }
  .sub-form input,
  .parent-q,
  .custom-date-box input {
    flex: 1;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 6px;
    padding: 5px 8px;
    font-size: 12px;
  }
  .mini-ok {
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    border-radius: 6px;
    padding: 4px 10px;
    font-size: 12px;
    font-weight: 600;
  }
  .mini-ok:hover {
    background: var(--btn-primary-hover);
  }
  .mini-cancel {
    background: var(--bg-interactive);
    color: var(--ink-secondary);
    border-radius: 6px;
    padding: 4px 10px;
    font-size: 12px;
  }
  .ctx-sheet-handle {
    display: none;
  }
  :global(html.is-mobile-ui) .ctx-sheet-handle {
    display: block;
    width: 38px;
    height: 4px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.24);
    margin: 0 auto 8px;
    flex-shrink: 0;
  }
  :global(html.is-mobile-ui) .ctx-backdrop {
    background: rgba(4, 4, 6, 0.68);
  }
  :global(html.is-mobile-ui) .ctx-menu {
    left: 0 !important;
    right: 0 !important;
    top: auto !important;
    bottom: 0 !important;
    width: 100% !important;
    max-width: 100% !important;
    max-height: 82vh;
    border-radius: 18px 18px 0 0;
    padding: 12px 14px calc(18px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
    background: var(--bg-elevated);
    border-left: none;
    border-right: none;
    border-bottom: none;
  }
  :global(html.is-mobile-ui) .ctx-row {
    min-height: 44px;
    font-size: 14.5px;
    padding: 8px 10px;
  }
  :global(html.is-mobile-ui) .strip-btn {
    min-height: 42px;
  }
  :global(html.is-mobile-ui) .pin-action-btn,
  :global(html.is-mobile-ui) .strip-pin-mini,
  :global(html.is-mobile-ui) .pin-quota {
    display: none !important;
  }
  :global(html.is-mobile-ui) .back-btn {
    min-height: 44px;
    font-size: 14px;
  }
  .custom-date-box {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 6px;
  }
  .btn-pair {
    display: flex;
    gap: 6px;
  }
  .truncate {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
