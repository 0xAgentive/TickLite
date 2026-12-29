import { api, type ItemSummaryDto } from "./api";
import { isEn } from "./i18n.svelte";
import { store } from "./store.svelte";

export interface QuickActionDef {
  id: string;
  readonly label: string;
  labelRu: string;
  labelEn: string;
  icon: string;
  color?: string;
}

function makeAction(id: string, labelRu: string, labelEn: string, icon: string, color?: string): QuickActionDef {
  return {
    id,
    labelRu,
    labelEn,
    get label() {
      return isEn() ? labelEn : labelRu;
    },
    icon,
    color,
  };
}

export const QUICK_ACTIONS: QuickActionDef[] = [
  makeAction("due_today", "На сегодня", "Due today", "sun"),
  makeAction("due_tonight", "Сегодня вечером", "Tonight (19:00)", "moon"),
  makeAction("due_tomorrow", "На завтра", "Due tomorrow", "sunrise"),
  makeAction("due_next_week", "Через неделю (+7д)", "Next week (+7d)", "calendar-plus"),
  makeAction("due_custom_time", "Дата и время", "Date & time", "clock"),
  makeAction("due_pick_date", "Выбрать дату", "Pick date", "calendar"),
  makeAction("due_clear", "Сбросить дату", "Clear date", "calendar-off"),
  makeAction("priority_high", "Высокий приоритет", "High priority", "flag", "var(--danger)"),
  makeAction("add_subtask", "Добавить подзадачу", "Add subtask", "subtask"),
  makeAction("link_parent", "Связать родительскую задачу", "Link parent task", "link"),
  makeAction("pin", "Закрепить / открепить", "Pin / Unpin", "pin"),
  makeAction("cancel", "Не буду делать", "Won't Do", "ban"),
  makeAction("move", "Переместить в", "Move to", "folder"),
  makeAction("tags", "Метки", "Tags", "tag"),
  makeAction("focus", "Сфокусируйся", "Focus", "pomodoro"),
  makeAction("duplicate", "Дублировать", "Duplicate", "copy"),
  makeAction("copy_link", "Копировать ссылку", "Copy link", "link"),
  makeAction("popout", "Открыть в отдельном окне", "Open in new window", "external-link"),
  makeAction("convert_kind", "Задача ↔ Заметка", "Task ↔ Note", "note"),
  makeAction("export_md", "Экспорт в Markdown (.md)", "Export Markdown (.md)", "download"),
  makeAction("export_pdf", "Экспортировать в PDF", "Export to PDF", "file-text"),
  makeAction("delete", "Удалить в корзину", "Move to Trash", "trash", "var(--danger)"),
];

export const QUICK_ACTION_MAP = new Map<string, QuickActionDef>(
  QUICK_ACTIONS.map((a) => [a.id, a]),
);

export function togglePinnedQuickAction(actionId: string) {
  const current = [...(store.appPrefs.pinned_quick_actions ?? [])];
  const idx = current.indexOf(actionId);
  if (idx >= 0) {
    current.splice(idx, 1);
    store.saveAppPrefs({ pinned_quick_actions: current });
    store.showToast(
      isEn()
        ? `Removed from quick actions (${current.length}/5)`
        : `Убрано из быстрых действий (${current.length}/5)`,
    );
    return;
  }
  if (current.length >= 5) {
    store.showToast(
      isEn()
        ? "Maximum 5 quick actions — unpin one first"
        : "Максимум 5 быстрых действий — открепите одно скрепкой",
    );
    return;
  }
  current.push(actionId);
  store.saveAppPrefs({ pinned_quick_actions: current });
  store.showToast(
    isEn()
      ? `Pinned to task row (${current.length}/5)`
      : `Закреплено на строке задачи (${current.length}/5)`,
  );
}

function localDayStartIso(offsetDays: number, hour?: number): string {
  const d = new Date();
  d.setDate(d.getDate() + offsetDays);
  if (typeof hour === "number") {
    d.setHours(hour, 0, 0, 0);
  } else {
    d.setHours(0, 0, 0, 0);
  }
  return d.toISOString();
}

export async function runQuickAction(actionId: string, item: ItemSummaryDto, e?: MouseEvent) {
  const x = e ? e.clientX : 320;
  const y = e ? e.clientY : 200;

  switch (actionId) {
    case "due_today":
      await api.setItemDue(item.uid, localDayStartIso(0), true);
      await store.refreshAfterMutation(item.uid);
      return;
    case "due_tonight":
      await api.setItemDue(item.uid, localDayStartIso(0, 19), false);
      await store.refreshAfterMutation(item.uid);
      return;
    case "due_tomorrow":
      await api.setItemDue(item.uid, localDayStartIso(1), true);
      await store.refreshAfterMutation(item.uid);
      return;
    case "due_next_week":
      await api.setItemDue(item.uid, localDayStartIso(7), true);
      await store.refreshAfterMutation(item.uid);
      return;
    case "due_custom_time":
    case "due_pick_date":
      store.contextMenu = { x, y, item, initialSub: "due" };
      return;
    case "due_clear":
      await api.setItemDue(item.uid, null, false);
      await store.refreshAfterMutation(item.uid);
      return;
    case "priority_high": {
      const det = await api.getItemDetail(item.uid);
      if (det) {
        const nextPrio = det.priority === "high" ? "none" : "high";
        await api.upsertItem({ ...det, priority: nextPrio });
        await store.refreshAfterMutation(item.uid);
      }
      return;
    }
    case "add_subtask":
      store.startSubtaskQuickAdd(item.uid, item.title);
      return;
    case "link_parent":
      store.contextMenu = { x, y, item, initialSub: "parent" };
      return;
    case "pin":
      await api.toggleItemPin(item.uid);
      await store.refreshAfterMutation(item.uid);
      return;
    case "cancel":
      await api.setItemStatus(item.uid, item.status === "cancelled" ? "open" : "cancelled");
      await store.refreshAfterMutation(item.uid);
      return;
    case "move":
      store.contextMenu = { x, y, item, initialSub: "move" };
      return;
    case "tags":
      store.contextMenu = { x, y, item, initialSub: "tags" };
      return;
    case "focus":
      store.focus = await api.focusAction("start_focus", item.uid, item.title);
      store.activeTab = "pomodoro";
      return;
    case "duplicate": {
      const dup = await api.duplicateItem(item.uid);
      await store.refreshAfterMutation(dup?.uid);
      return;
    }
    case "copy_link":
      await navigator.clipboard?.writeText(`ticklite://item/${item.uid}`);
      store.showToast(isEn() ? "Link copied" : "Ссылка скопирована");
      return;
    case "popout":
      await api.openPopoutWindow("item", item.uid, item.title, false);
      return;
    case "convert_kind":
      await api.convertItemKind(item.uid, item.kind === "note" ? "task" : "note");
      await store.refreshAfterMutation(item.uid);
      return;
    case "export_md": {
      const md = await api.exportItemMarkdown(item.uid);
      await navigator.clipboard?.writeText(md);
      store.showToast(isEn() ? "Task Markdown copied" : "Markdown задачи скопирован");
      return;
    }
    case "export_pdf": {
      const det = await api.getItemDetail(item.uid);
      if (det) store.openPdfExport(det);
      return;
    }
    case "delete":
      await store.moveToTrash(item.uid);
      return;
  }
}
