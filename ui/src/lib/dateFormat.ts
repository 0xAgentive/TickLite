import type { DateTimePrefsDto } from "./api";

export function parseSafeDate(iso: string | null | undefined): Date | null {
  if (!iso) return null;
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? null : d;
}

function pad2(n: number): string {
  return String(n).padStart(2, "0");
}

export function localIsoDate(d: Date = new Date()): string {
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`;
}

export function localDateStamp(d: Date = new Date()): number {
  return d.getFullYear() * 10000 + (d.getMonth() + 1) * 100 + d.getDate();
}

export function localDateTimeInput(d: Date = new Date()): string {
  return `${localIsoDate(d)}T${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
}

function activeLang(lang?: "ru" | "en"): "ru" | "en" {
  if (lang === "en" || lang === "ru") return lang;
  return typeof document !== "undefined" && document.documentElement.dataset.lang === "en" ? "en" : "ru";
}

export function formatDateByPrefs(
  d: Date,
  prefs?: Partial<DateTimePrefsDto> | null,
  short = false,
  lang?: "ru" | "en",
): string {
  const fmt = prefs?.date_format ?? "dd.mm.yyyy";
  const dd = pad2(d.getDate());
  const mm = pad2(d.getMonth() + 1);
  const yyyy = d.getFullYear();
  const loc = activeLang(lang) === "en" ? "en-US" : "ru-RU";

  if (short && fmt === "system") {
    return d.toLocaleDateString(loc, { day: "2-digit", month: "short" });
  }
  switch (fmt) {
    case "dd/mm/yyyy":
      return short ? `${dd}/${mm}` : `${dd}/${mm}/${yyyy}`;
    case "mm/dd/yyyy":
      return short ? `${mm}/${dd}` : `${mm}/${dd}/${yyyy}`;
    case "yyyy-mm-dd":
      return short ? `${mm}-${dd}` : `${yyyy}-${mm}-${dd}`;
    case "system":
      return d.toLocaleDateString(undefined, short ? { day: "2-digit", month: "2-digit" } : undefined);
    case "dd.mm.yyyy":
    default:
      return short ? `${dd}.${mm}` : `${dd}.${mm}.${yyyy}`;
  }
}

export function formatTimeByPrefs(
  d: Date,
  prefs?: Partial<DateTimePrefsDto> | null,
  lang?: "ru" | "en",
): string {
  const tf = prefs?.time_format ?? "system";
  if (tf === "24h") {
    return `${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
  }
  const loc = activeLang(lang) === "en" ? "en-US" : "ru-RU";
  return d.toLocaleTimeString(loc, {
    hour: "2-digit",
    minute: "2-digit",
    hour12: tf === "12h" ? true : undefined,
  });
}

export function formatDateTimeByPrefs(
  isoOrDate: string | Date | null | undefined,
  allDay: boolean,
  prefs?: Partial<DateTimePrefsDto> | null,
  shortDate = false,
): string {
  const d = isoOrDate instanceof Date ? isoOrDate : parseSafeDate(isoOrDate);
  if (!d) return "";
  const datePart = formatDateByPrefs(d, prefs, shortDate);
  if (allDay) return datePart;
  return `${datePart} ${formatTimeByPrefs(d, prefs)}`;
}

export function isImplicitMidnight(d: Date): boolean {
  return d.getHours() === 0 && d.getMinutes() === 0;
}

export function isTaskOverdue(
  iso: string | null | undefined,
  allDay?: boolean,
  status?: string | null,
  now: Date = new Date(),
): boolean {
  if (status && status !== "open") return false;
  const d = parseSafeDate(iso);
  if (!d) return false;
  const startToday = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const effectiveAllDay = Boolean(allDay) || isImplicitMidnight(d);
  const targetDayStart = new Date(d.getFullYear(), d.getMonth(), d.getDate());
  return effectiveAllDay ? targetDayStart < startToday : d < now;
}

export function formatDurationHM(totalMinutes: number, en: boolean): string {
  const mins = Math.max(0, Math.round(Number.isFinite(totalMinutes) ? totalMinutes : 0));
  const h = Math.floor(mins / 60);
  const m = mins % 60;
  const hs = en ? "h" : "ч";
  const ms = en ? "m" : "м";
  if (h === 0) return `${m}${ms}`;
  if (m === 0) return `${h}${hs}`;
  return `${h}${hs} ${m}${ms}`;
}

export function formatDueBadgeText(
  iso: string | null | undefined,
  allDay: boolean,
  prefs?: Partial<DateTimePrefsDto> | null,
  status?: string | null,
): { text: string; overdue: boolean } {
  const d = parseSafeDate(iso);
  if (!d) return { text: "", overdue: false };
  const now = new Date();
  const startToday = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const effectiveAllDay = allDay || isImplicitMidnight(d);
  const targetDayStart = new Date(d.getFullYear(), d.getMonth(), d.getDate());
  const overdue = isTaskOverdue(iso, allDay, status, now);
  const baseText = formatDateTimeByPrefs(d, effectiveAllDay, prefs, true);
  if (overdue) {
    const days = Math.max(0, Math.round((startToday.getTime() - targetDayStart.getTime()) / 86_400_000));
    const unit = activeLang() === "en" ? "d" : "д";
    return { text: days > 0 ? `${baseText}, ${days}${unit}` : baseText, overdue: true };
  }
  return { text: baseText, overdue: false };
}

const lunarFormatter =
  typeof Intl !== "undefined"
    ? new Intl.DateTimeFormat("en-u-ca-chinese", { day: "numeric", month: "numeric" })
    : null;

/**
 * Returns a compact Chinese lunar calendar label (`Лун. D/M`) for a Gregorian date
 * when `extra_calendar === "lunar"` is enabled in Date & Time settings.
 */
export function getLunarDayLabel(d: Date): string {
  if (!lunarFormatter) return "";
  try {
    const parts = lunarFormatter.formatToParts(d);
    const day = parts.find((p) => p.type === "day")?.value ?? "";
    const month = parts.find((p) => p.type === "month")?.value ?? "";
    if (!day) return "";
    const pfx = activeLang() === "en" ? "Lun." : "Лун.";
    return month ? `${pfx} ${day}/${month}` : `${pfx} ${day}`;
  } catch {
    return "";
  }
}
