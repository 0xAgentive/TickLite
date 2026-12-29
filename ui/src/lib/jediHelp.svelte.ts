export type JediHelpKey =
  | "must_today"
  | "can_week"
  | "later"
  | "hide_7d"
  | "green_goal"
  | "project"
  | "rhythm"
  | "tails";

export interface JediHelpEntry {
  title: string;
  what: string;
  why: string;
  how: string;
}

export const JEDI_HELP_ENTRIES: Record<JediHelpKey, { ru: JediHelpEntry; en: JediHelpEntry }> = {
  must_today: {
    ru: {
      title: "Главные на сегодня",
      what: "Короткий список из 1–3 основных дел, которые действительно важно сделать сегодня.",
      why: "Убирает ощущение бесконечного списка и помогает доводить ключевые шаги до конца.",
      how: "Перетаскивайте сюда задачи из «На этой неделе» или выбирайте их на утреннем старте.",
    },
    en: {
      title: "Focus Today",
      what: "A short list of 1–3 main priorities you genuinely want to finish today.",
      why: "Replaces the pressure of a huge list so you finish what matters without scattering focus.",
      how: "Drag items here from This Week or pick them during your Morning start.",
    },
  },
  can_week: {
    ru: {
      title: "На этой неделе",
      what: "Запас понятных задач на ближайшие 7 дней, которые не обязательно делать прямо сейчас.",
      why: "Позволяет спокойно видеть план недели и не забивать главный список на сегодня.",
      how: "Берите задачу отсюда в «Главные на сегодня», когда основные дела готовы или есть силы.",
    },
    en: {
      title: "This Week",
      what: "A calm queue of clear tasks for the next 7 days that do not have to happen right now.",
      why: "Keeps your weekly plan visible without crowding today's core priorities.",
      how: "Pull a task up to Focus Today once your main items are done or you have extra energy.",
    },
  },
  later: {
    ru: {
      title: "В позже",
      what: "Убирает задачу из списка на эту неделю без даты возврата в раздел «Позже».",
      why: "Разгружает фокус от дел, которые сейчас неактуальны, но терять их не хочется.",
      how: "Просматривайте раздел «Позже» раз в неделю и возвращайте только то, что стало нужным.",
    },
    en: {
      title: "Later",
      what: "Moves a task out of this week into the Later view with no return date.",
      why: "Clears noise from items that are not relevant right now without deleting them.",
      how: "Glance at Later during your weekly review and pull back only what matters next.",
    },
  },
  hide_7d: {
    ru: {
      title: "Скрыть на 7 дней",
      what: "Скрывает задачу прямо сейчас и автоматически возвращает её в «На этой неделе» через 7 дней.",
      why: "Не нужно держать в голове напоминание о том, что к задаче пора вернуться позже.",
      how: "Подходит для дел, по которым раньше следующей недели всё равно ничего не сделать.",
    },
    en: {
      title: "Hide for 7 days",
      what: "Hides the task right now and automatically brings it back to This Week in 7 days.",
      why: "Frees you from remembering when to revisit something that cannot move yet.",
      how: "Use it whenever there is nothing useful to do before next week.",
    },
  },
  green_goal: {
    ru: {
      title: "К цели",
      what: "Отметка для задач, которые напрямую продвигают ваши личные цели и желания.",
      why: "Помогает не тратить весь день на текучку и чужие срочные вопросы.",
      how: "Старайтесь начинать утро хотя бы с одной отмеченной задачи, даже небольшой.",
    },
    en: {
      title: "Toward goal",
      what: "A marker for tasks that directly move your personal goals or wishes forward.",
      why: "Keeps daily maintenance and urgent requests from crowding out what matters to you.",
      how: "Aim to start the morning with at least one marked task, even a small step.",
    },
  },
  project: {
    ru: {
      title: "Проект",
      what: "Помечает многошаговую цель как проект и показывает её в отдельном разделе «Проекты».",
      why: "В «Сегодня» остаются только конкретные ближайшие шаги, а не расплывчатые заголовки.",
      how: "Добавьте внутри проекта один простой шаг на эту неделю — он и попадёт в дневной план.",
    },
    en: {
      title: "Project",
      what: "Marks a multi-step goal as a project and moves it to the separate Projects view.",
      why: "Keeps Today limited to concrete next actions instead of vague broad headings.",
      how: "Add one simple step for this week inside the project so it surfaces in your daily plan.",
    },
  },
  rhythm: {
    ru: {
      title: "Ритм дня",
      what: "Три коротких сценария: утренний старт, вечернее закрытие и обзор недели (15 мин).",
      why: "Регулярная перезагрузка снижает фоновое напряжение и не даёт задачам копиться молча.",
      how: "Открывайте утром на выбор главных дел, вечером для выгрузки мыслей, а раз в неделю для обзора.",
    },
    en: {
      title: "Daily Rhythm",
      what: "Three short check-ins: Morning start, Evening close, and a 15-min Weekly review.",
      why: "Brief regular resets keep stress low and stop open tasks from piling up silently.",
      how: "Use Morning to pick priorities, Evening to clear your head, and Weekly to tidy the queue.",
    },
  },
  tails: {
    ru: {
      title: "Зависшие хвосты",
      what: "Задачи с уже прошедшим сроком, которые пока не закрыты и не перенесены.",
      why: "Честно подсвечивает старые обязательства, чтобы они не давили фоном.",
      how: "Разбирайте по одной: упростите первый шаг, перенесите дату или спокойно отмените.",
    },
    en: {
      title: "Stalled tails",
      what: "Open tasks whose due date has already passed without being finished or moved.",
      why: "Surfaces old commitments clearly so they stop sitting in the back of your mind.",
      how: "Process one by one: simplify the first step, reschedule, or drop guilt-free.",
    },
  },
};

class JediHelpState {
  openKey = $state<JediHelpKey | null>(null);
  anchorRect = $state<DOMRect | null>(null);
  anchorEl = $state<HTMLElement | null>(null);
  pinned = $state(false);

  private openTimer: ReturnType<typeof setTimeout> | undefined;
  private closeTimer: ReturnType<typeof setTimeout> | undefined;

  private clearTimers() {
    if (this.openTimer) {
      clearTimeout(this.openTimer);
      this.openTimer = undefined;
    }
    if (this.closeTimer) {
      clearTimeout(this.closeTimer);
      this.closeTimer = undefined;
    }
  }

  private canHover(): boolean {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") return false;
    return window.matchMedia("(hover: hover) and (pointer: fine)").matches;
  }

  scheduleHoverOpen(key: JediHelpKey, el: HTMLElement) {
    if (!this.canHover()) return;
    if (this.closeTimer) {
      clearTimeout(this.closeTimer);
      this.closeTimer = undefined;
    }
    if (this.pinned && this.openKey !== key) return;
    if (this.openKey !== null) {
      if (this.openTimer) {
        clearTimeout(this.openTimer);
        this.openTimer = undefined;
      }
      this.anchorRect = el.getBoundingClientRect();
      this.anchorEl = el;
      this.openKey = key;
      return;
    }
    if (this.openTimer) clearTimeout(this.openTimer);
    this.openTimer = setTimeout(() => {
      this.openTimer = undefined;
      this.anchorRect = el.getBoundingClientRect();
      this.anchorEl = el;
      this.openKey = key;
      this.pinned = false;
    }, 180);
  }

  scheduleHoverClose() {
    if (this.openTimer) {
      clearTimeout(this.openTimer);
      this.openTimer = undefined;
    }
    if (this.pinned) return;
    if (this.closeTimer) clearTimeout(this.closeTimer);
    this.closeTimer = setTimeout(() => {
      this.closeTimer = undefined;
      if (!this.pinned) {
        this.openKey = null;
        this.anchorRect = null;
        this.anchorEl = null;
      }
    }, 150);
  }

  cancelClose() {
    if (this.closeTimer) {
      clearTimeout(this.closeTimer);
      this.closeTimer = undefined;
    }
  }

  togglePinned(key: JediHelpKey, el: HTMLElement) {
    this.clearTimers();
    if (this.openKey === key && this.pinned) {
      this.openKey = null;
      this.anchorRect = null;
      this.anchorEl = null;
      this.pinned = false;
      return;
    }
    this.anchorRect = el.getBoundingClientRect();
    this.anchorEl = el;
    this.openKey = key;
    this.pinned = true;
  }

  close() {
    this.clearTimers();
    this.openKey = null;
    this.anchorRect = null;
    this.anchorEl = null;
    this.pinned = false;
  }
}

export const jediHelp = new JediHelpState();

export type JediHelpActionParam =
  | JediHelpKey
  | { key: JediHelpKey; contextMenu?: boolean };

export function jediHelpAction(node: HTMLElement, param: JediHelpActionParam) {
  let key: JediHelpKey = typeof param === "string" ? param : param.key;
  let allowContext = typeof param === "string" ? true : param.contextMenu !== false;

  if (node.hasAttribute("title")) {
    node.removeAttribute("title");
  }

  const onEnter = () => jediHelp.scheduleHoverOpen(key, node);
  const onLeave = () => jediHelp.scheduleHoverClose();
  const onFocusIn = () => {
    try {
      if (node.matches(":focus-visible")) {
        jediHelp.scheduleHoverOpen(key, node);
      }
    } catch (err) {
      console.debug("[jediHelp] :focus-visible check failed:", err);
    }
  };
  const onFocusOut = () => jediHelp.scheduleHoverClose();
  const onContext = (e: MouseEvent) => {
    if (!allowContext) return;
    e.preventDefault();
    e.stopPropagation();
    jediHelp.togglePinned(key, node);
  };

  node.addEventListener("mouseenter", onEnter);
  node.addEventListener("mouseleave", onLeave);
  node.addEventListener("focusin", onFocusIn);
  node.addEventListener("focusout", onFocusOut);
  node.addEventListener("contextmenu", onContext);

  return {
    update(nextParam: JediHelpActionParam) {
      key = typeof nextParam === "string" ? nextParam : nextParam.key;
      allowContext = typeof nextParam === "string" ? true : nextParam.contextMenu !== false;
      if (node.hasAttribute("title")) {
        node.removeAttribute("title");
      }
    },
    destroy() {
      node.removeEventListener("mouseenter", onEnter);
      node.removeEventListener("mouseleave", onLeave);
      node.removeEventListener("focusin", onFocusIn);
      node.removeEventListener("focusout", onFocusOut);
      node.removeEventListener("contextmenu", onContext);
    },
  };
}
