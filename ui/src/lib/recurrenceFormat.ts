export type RecurrenceFreq = "DAILY" | "WEEKLY" | "MONTHLY" | "YEARLY";

export interface ParsedRrule {
  freq: RecurrenceFreq;
  interval: number;
  byDay: string[]; // "MO", "TU", "WE", "TH", "FR", "SA", "SU" (or ordinal like "1MO", "-1FR")
  byMonthDay: number[]; // 1..31 or -1 for last day of month
  byMonth: number | null;
  until: string | null; // YYYYMMDD or ISO
  count: number | null;
  isErule: boolean;
  raw: string;
}

const WEEKDAY_ORDER = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"] as const;
const WEEKDAY_RU_SHORT: Record<string, string> = {
  MO: "Пн",
  TU: "Вт",
  WE: "Ср",
  TH: "Чт",
  FR: "Пт",
  SA: "Сб",
  SU: "Вс",
};
const WEEKDAY_EN_SHORT: Record<string, string> = {
  MO: "Mon",
  TU: "Tue",
  WE: "Wed",
  TH: "Thu",
  FR: "Fri",
  SA: "Sat",
  SU: "Sun",
};

function isEnLang(): boolean {
  return typeof document !== "undefined" && document.documentElement.dataset.lang === "en";
}
const WEEKDAY_JS: Record<string, number> = {
  SU: 0,
  MO: 1,
  TU: 2,
  WE: 3,
  TH: 4,
  FR: 5,
  SA: 6,
};

function pluralRu(n: number, one: string, few: string, many: string): string {
  const m10 = n % 10;
  const m100 = n % 100;
  if (m10 === 1 && m100 !== 11) return one;
  if (m10 >= 2 && m10 <= 4 && (m100 < 10 || m100 >= 20)) return few;
  return many;
}

export function parseRrule(raw: string | null | undefined): ParsedRrule | null {
  if (!raw || !raw.trim()) return null;
  const trimmed = raw.trim();
  if (trimmed.startsWith("ERULE:")) {
    return {
      freq: "DAILY",
      interval: 1,
      byDay: [],
      byMonthDay: [],
      byMonth: null,
      until: null,
      count: null,
      isErule: true,
      raw: trimmed,
    };
  }
  const body = trimmed.startsWith("RRULE:") ? trimmed.slice(6) : trimmed;
  let freq: RecurrenceFreq | null = null;
  let interval = 1;
  const byDay: string[] = [];
  const byMonthDay: number[] = [];
  let byMonth: number | null = null;
  let until: string | null = null;
  let count: number | null = null;

  for (const part of body.split(";")) {
    const eq = part.indexOf("=");
    if (eq <= 0) continue;
    const k = part.slice(0, eq).trim().toUpperCase();
    const v = part.slice(eq + 1).trim();
    if (k === "FREQ") {
      const f = v.toUpperCase();
      if (f === "DAILY" || f === "WEEKLY" || f === "MONTHLY" || f === "YEARLY") {
        freq = f;
      }
    } else if (k === "INTERVAL") {
      const n = parseInt(v, 10);
      if (Number.isFinite(n) && n >= 1) interval = n;
    } else if (k === "BYDAY") {
      for (const tok of v.split(",")) {
        const clean = tok.trim().toUpperCase();
        if (clean && !byDay.includes(clean)) byDay.push(clean);
      }
    } else if (k === "BYMONTHDAY") {
      for (const tok of v.split(",")) {
        const n = parseInt(tok.trim(), 10);
        if (Number.isFinite(n) && n !== 0 && n >= -31 && n <= 31 && !byMonthDay.includes(n)) {
          byMonthDay.push(n);
        }
      }
      byMonthDay.sort((a, b) => {
        if (a < 0 && b > 0) return 1;
        if (a > 0 && b < 0) return -1;
        return a - b;
      });
    } else if (k === "BYMONTH") {
      const m = parseInt(v, 10);
      if (Number.isFinite(m) && m >= 1 && m <= 12) byMonth = m;
    } else if (k === "UNTIL") {
      until = v;
    } else if (k === "COUNT") {
      const c = parseInt(v, 10);
      if (Number.isFinite(c) && c >= 1) count = c;
    }
  }

  if (!freq) return null;
  return { freq, interval, byDay, byMonthDay, byMonth, until, count, isErule: false, raw: trimmed };
}

export function buildRrule(spec: {
  freq: RecurrenceFreq;
  interval: number;
  byDay?: string[];
  byMonthDay?: number[];
}): string {
  const iv = Math.max(1, Math.min(99, Math.round(spec.interval || 1)));
  const parts: string[] = [`FREQ=${spec.freq}`, `INTERVAL=${iv}`];
  if (spec.freq === "WEEKLY" && spec.byDay && spec.byDay.length > 0) {
    const ordered = [...spec.byDay].sort(
      (a, b) => WEEKDAY_ORDER.indexOf(a as (typeof WEEKDAY_ORDER)[number]) - WEEKDAY_ORDER.indexOf(b as (typeof WEEKDAY_ORDER)[number]),
    );
    parts.push(`BYDAY=${ordered.join(",")}`);
  }
  if (spec.freq === "MONTHLY" && spec.byMonthDay && spec.byMonthDay.length > 0) {
    const uniq = Array.from(new Set(spec.byMonthDay.filter((d) => d !== 0 && d >= -31 && d <= 31)));
    uniq.sort((a, b) => {
      if (a < 0 && b > 0) return 1;
      if (a > 0 && b < 0) return -1;
      return a - b;
    });
    if (uniq.length > 0) parts.push(`BYMONTHDAY=${uniq.join(",")}`);
  }
  return `RRULE:${parts.join(";")}`;
}

export function formatRruleHuman(raw: string | null | undefined): string {
  if (!raw || !raw.trim()) return "";
  const p = parseRrule(raw);
  if (!p) return raw;
  const en = isEnLang();
  if (p.isErule) return en ? "Custom dates" : "По выбранным датам";

  let text = "";
  if (p.freq === "DAILY") {
    text = en
      ? p.interval === 1
        ? "Daily"
        : `Every ${p.interval} days`
      : p.interval === 1
        ? "Ежедневно"
        : `Каждые ${p.interval} ${pluralRu(p.interval, "день", "дня", "дней")}`;
  } else if (p.freq === "WEEKLY") {
    const plainDays = p.byDay.map((d) => d.slice(-2));
    const isWeekdays =
      plainDays.length === 5 &&
      ["MO", "TU", "WE", "TH", "FR"].every((d) => plainDays.includes(d));
    const isWeekends =
      plainDays.length === 2 &&
      ["SA", "SU"].every((d) => plainDays.includes(d));

    if (p.interval === 1 && isWeekdays) {
      text = en ? "Weekdays" : "По будням";
    } else if (p.interval === 1 && isWeekends) {
      text = en ? "Weekends" : "По выходным";
    } else {
      const base = en
        ? p.interval === 1
          ? "Weekly"
          : `Every ${p.interval} weeks`
        : p.interval === 1
          ? "Еженедельно"
          : `Каждые ${p.interval} ${pluralRu(p.interval, "неделю", "недели", "недель")}`;
      if (plainDays.length > 0) {
        const sorted = [...plainDays].sort(
          (a, b) => WEEKDAY_ORDER.indexOf(a as (typeof WEEKDAY_ORDER)[number]) - WEEKDAY_ORDER.indexOf(b as (typeof WEEKDAY_ORDER)[number]),
        );
        const map = en ? WEEKDAY_EN_SHORT : WEEKDAY_RU_SHORT;
        text = `${base} (${sorted.map((d) => map[d] ?? d).join(", ")})`;
      } else {
        text = base;
      }
    }
  } else if (p.freq === "MONTHLY") {
    const base = en
      ? p.interval === 1
        ? "Monthly"
        : `Every ${p.interval} months`
      : p.interval === 1
        ? "Ежемесячно"
        : `Каждые ${p.interval} ${pluralRu(p.interval, "месяц", "месяца", "месяцев")}`;
    if (p.byMonthDay.length > 0) {
      const pos = p.byMonthDay.filter((d) => d > 0);
      const hasLast = p.byMonthDay.includes(-1);
      const parts: string[] = [];
      if (pos.length > 0) parts.push(en ? `day ${pos.join(", ")}` : `${pos.join(", ")} числа`);
      if (hasLast) parts.push(en ? "last day" : "в последний день");
      text = `${base}: ${parts.join(en ? " & " : " и ")}`;
    } else {
      text = base;
    }
  } else if (p.freq === "YEARLY") {
    text = en
      ? p.interval === 1
        ? "Yearly"
        : `Every ${p.interval} years`
      : p.interval === 1
        ? "Ежегодно"
        : `Каждые ${p.interval} ${pluralRu(p.interval, "год", "года", "лет")}`;
  }

  if (p.until) {
    const m = p.until.match(/^(\d{4})(\d{2})(\d{2})/);
    if (m) text += en ? ` · until ${m[3]}.${m[2]}.${m[1]}` : ` · до ${m[3]}.${m[2]}.${m[1]}`;
  }
  return text;
}

function daysInMonth(year: number, monthIdx0: number): number {
  return new Date(year, monthIdx0 + 1, 0).getDate();
}

export function previewNextDates(
  rrule: string | null | undefined,
  baseDateIso?: string | null,
  count = 3,
): string[] {
  const p = parseRrule(rrule);
  if (!p || p.isErule) return [];

  let cur = baseDateIso ? new Date(baseDateIso) : new Date();
  if (Number.isNaN(cur.getTime())) cur = new Date();
  const curDay = new Date(cur.getFullYear(), cur.getMonth(), cur.getDate());
  const results: string[] = [];
  const wk = isEnLang()
    ? ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
    : ["Вс", "Пн", "Вт", "Ср", "Чт", "Пт", "Сб"];
  const fmt = (d: Date) =>
    `${String(d.getDate()).padStart(2, "0")}.${String(d.getMonth() + 1).padStart(2, "0")}.${d.getFullYear()} (${wk[d.getDay()]})`;

  let probe = new Date(curDay);
  for (let i = 0; i < count; i++) {
    let next: Date | null = null;
    if (p.freq === "DAILY") {
      next = new Date(probe.getFullYear(), probe.getMonth(), probe.getDate() + p.interval);
    } else if (p.freq === "WEEKLY") {
      const targetDays = p.byDay.map((d) => WEEKDAY_JS[d.slice(-2)]).filter((v) => v !== undefined);
      if (targetDays.length === 0) {
        next = new Date(probe.getFullYear(), probe.getMonth(), probe.getDate() + 7 * p.interval);
      } else {
        const cursor = new Date(probe.getFullYear(), probe.getMonth(), probe.getDate() + 1);
        for (let step = 0; step < 7 * (p.interval + 2); step++) {
          if (cursor.getDay() === 1 && step > 0 && p.interval > 1) {
            cursor.setDate(cursor.getDate() + 7 * (p.interval - 1));
          }
          if (targetDays.includes(cursor.getDay())) {
            next = new Date(cursor);
            break;
          }
          cursor.setDate(cursor.getDate() + 1);
        }
      }
    } else if (p.freq === "MONTHLY") {
      const resolveMonth = (y: number, m0: number): number[] => {
        const maxD = daysInMonth(y, m0);
        const days = p.byMonthDay
          .map((d) => (d > 0 ? Math.min(d, maxD) : Math.max(1, maxD + 1 + d)))
          .filter((d) => d >= 1 && d <= maxD);
        return Array.from(new Set(days)).sort((a, b) => a - b);
      };
      if (p.byMonthDay.length > 0) {
        const curList = resolveMonth(probe.getFullYear(), probe.getMonth());
        const sameMonth = curList.find((d) => d > probe.getDate());
        if (sameMonth !== undefined) {
          next = new Date(probe.getFullYear(), probe.getMonth(), sameMonth);
        } else {
          const nm = probe.getMonth() + p.interval;
          const target = new Date(probe.getFullYear(), nm, 1);
          const nextList = resolveMonth(target.getFullYear(), target.getMonth());
          if (nextList.length > 0) {
            next = new Date(target.getFullYear(), target.getMonth(), nextList[0]);
          }
        }
      } else {
        const targetMonth = probe.getMonth() + p.interval;
        const targetBase = new Date(probe.getFullYear(), targetMonth, 1);
        const maxD = daysInMonth(targetBase.getFullYear(), targetBase.getMonth());
        next = new Date(targetBase.getFullYear(), targetBase.getMonth(), Math.min(probe.getDate(), maxD));
      }
    } else if (p.freq === "YEARLY") {
      const y = probe.getFullYear() + p.interval;
      const m0 = p.byMonth ? p.byMonth - 1 : probe.getMonth();
      const maxD = daysInMonth(y, m0);
      const d = p.byMonthDay[0] ? Math.min(p.byMonthDay[0], maxD) : Math.min(probe.getDate(), maxD);
      next = new Date(y, m0, Math.max(1, d));
    }

    if (!next) break;
    results.push(fmt(next));
    probe = next;
  }
  return results;
}
