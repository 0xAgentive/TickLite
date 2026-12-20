// Independent JavaScript reference oracle for recurrence evaluation (RFC 5545 + TickTick ERULE)
// Used by differential recurrence verification harness against compiled Rust ticklite-cli.

function parseTimezoneOffsetMinutes(tz, dateObj) {
  const formatter = new Intl.DateTimeFormat("en-US", {
    timeZone: tz || "UTC",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  });
  const parts = Object.fromEntries(
    formatter.formatToParts(dateObj).map((p) => [p.type, p.value]),
  );
  let hour = Number(parts.hour);
  if (hour === 24) hour = 0;
  return {
    year: Number(parts.year),
    month: Number(parts.month),
    day: Number(parts.day),
    hour,
    minute: Number(parts.minute),
    second: Number(parts.second),
  };
}

function localCivilToUtcIso(year, month, day, hour, minute, second, tz) {
  // Iterative fixed-point conversion from civil YMD HMS in IANA tz to UTC instant
  let guess = Date.UTC(year, month - 1, day, hour, minute, second);
  for (let i = 0; i < 3; i += 1) {
    const obs = parseTimezoneOffsetMinutes(tz, new Date(guess));
    const obsUtc = Date.UTC(obs.year, obs.month - 1, obs.day, obs.hour, obs.minute, obs.second);
    const targetUtc = Date.UTC(year, month - 1, day, hour, minute, second);
    const diff = targetUtc - obsUtc;
    if (diff === 0) break;
    guess += diff;
  }
  const iso = new Date(guess).toISOString();
  // Match chrono's +00:00 formatting without fractional zeros
  return iso.replace(/\.\d{3}Z$/, "+00:00").replace(/Z$/, "+00:00");
}

function daysInMonth(year, month) {
  return new Date(Date.UTC(year, month, 0)).getUTCDate();
}

function parseYmd(s) {
  const m = String(s || "").match(/(\d{4})(\d{2})(\d{2})/);
  if (!m) return null;
  const y = Number(m[1]);
  const mo = Number(m[2]);
  const d = Number(m[3]);
  if (mo < 1 || mo > 12 || d < 1 || d > 31) return null;
  return { y, m: mo, d };
}

function ymdCompare(a, b) {
  if (a.y !== b.y) return a.y - b.y;
  if (a.m !== b.m) return a.m - b.m;
  return a.d - b.d;
}

function addDaysYmd(ymd, delta) {
  const dt = new Date(Date.UTC(ymd.y, ymd.m - 1, ymd.d + delta));
  return { y: dt.getUTCFullYear(), m: dt.getUTCMonth() + 1, d: dt.getUTCDate() };
}

function weekdayCode(ymd) {
  const codes = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"];
  const dt = new Date(Date.UTC(ymd.y, ymd.m - 1, ymd.d));
  return codes[dt.getUTCDay()];
}

function pad2(n) {
  return String(n).padStart(2, "0");
}

function formatYmd(ymd) {
  return `${String(ymd.y).padStart(4, "0")}-${pad2(ymd.m)}-${pad2(ymd.d)}`;
}

export function evalRecurrence(input) {
  if (!input || typeof input !== "object" || typeof input.rule !== "string" || typeof input.current_rfc3339 !== "string") {
    return { ok: false };
  }
  const dt = new Date(input.current_rfc3339);
  if (Number.isNaN(dt.getTime())) {
    return { ok: false };
  }
  let tz = input.timezone || "UTC";
  try {
    new Intl.DateTimeFormat("en-US", { timeZone: tz });
  } catch {
    tz = "UTC";
  }

  const local = parseTimezoneOffsetMinutes(tz, dt);
  const curYmd = { y: local.year, m: local.month, d: local.day };
  const hour = input.all_day ? 0 : local.hour;
  const minute = input.all_day ? 0 : local.minute;
  const second = input.all_day ? 0 : local.second;

  const trimmed = input.rule.trim();
  if (!trimmed) {
    return { next_rfc3339: null, civil_date: null };
  }

  if (trimmed.startsWith("ERULE:")) {
    const rest = trimmed.slice(6);
    const dates = [];
    for (const part of rest.split(";")) {
      if (part.startsWith("BYDATE=")) {
        for (const tok of part.slice(7).split(",")) {
          const parsed = parseYmd(tok);
          if (parsed) dates.push(parsed);
        }
      }
    }
    dates.sort(ymdCompare);
    const nextD = dates.find((d) => ymdCompare(d, curYmd) > 0);
    if (!nextD) return { next_rfc3339: null, civil_date: null };
    return {
      next_rfc3339: localCivilToUtcIso(nextD.y, nextD.m, nextD.d, hour, minute, second, tz),
      civil_date: formatYmd(nextD),
    };
  }

  const body = trimmed.startsWith("RRULE:") ? trimmed.slice(6) : trimmed;
  let freq = null;
  let interval = 1;
  let untilDate = null;
  let count = null;
  const byDays = [];
  let byMonth = null;
  let byMonthDay = null;

  for (const part of body.split(";")) {
    const eq = part.indexOf("=");
    if (eq === -1) continue;
    const k = part.slice(0, eq).trim().toUpperCase();
    const v = part.slice(eq + 1).trim();
    if (k === "FREQ") freq = v.toUpperCase();
    else if (k === "INTERVAL") {
      const n = Number.parseInt(v, 10);
      if (Number.isFinite(n) && n >= 1) interval = n;
    } else if (k === "UNTIL") {
      untilDate = parseYmd(v);
    } else if (k === "COUNT") {
      const n = Number.parseInt(v, 10);
      if (Number.isFinite(n)) count = n;
    } else if (k === "BYDAY") {
      for (const c of v.split(",")) {
        const u = c.trim().toUpperCase();
        if (["MO", "TU", "WE", "TH", "FR", "SA", "SU"].includes(u)) byDays.push(u);
      }
    } else if (k === "BYMONTH") {
      const n = Number.parseInt(v, 10);
      if (Number.isFinite(n)) byMonth = n;
    } else if (k === "BYMONTHDAY") {
      const n = Number.parseInt(v, 10);
      if (Number.isFinite(n)) byMonthDay = n;
    }
  }

  if (count === 1) {
    return { next_rfc3339: null, civil_date: null };
  }

  let nextYmd = null;
  if (freq === "DAILY") {
    nextYmd = addDaysYmd(curYmd, interval);
  } else if (freq === "WEEKLY") {
    if (byDays.length === 0) {
      nextYmd = addDaysYmd(curYmd, interval * 7);
    } else {
      let probe = addDaysYmd(curYmd, 1);
      const firstProbeKey = formatYmd(probe);
      for (let step = 0; step < 7 * (interval + 2); step += 1) {
        if (weekdayCode(probe) === "MO" && formatYmd(probe) !== firstProbeKey && interval > 1) {
          probe = addDaysYmd(probe, (interval - 1) * 7);
        }
        if (byDays.includes(weekdayCode(probe))) {
          nextYmd = probe;
          break;
        }
        probe = addDaysYmd(probe, 1);
      }
    }
  } else if (freq === "MONTHLY") {
    const totalMonths = curYmd.y * 12 + (curYmd.m - 1) + interval;
    const ty = Math.floor(totalMonths / 12);
    const tm = ((totalMonths % 12) + 12) % 12 + 1;
    const td = Math.min(byMonthDay ?? curYmd.d, daysInMonth(ty, tm));
    nextYmd = { y: ty, m: tm, d: td };
  } else if (freq === "YEARLY") {
    const ty = curYmd.y + interval;
    const tm = byMonth ?? curYmd.m;
    const td = Math.min(byMonthDay ?? curYmd.d, daysInMonth(ty, tm));
    nextYmd = { y: ty, m: tm, d: td };
  }

  if (!nextYmd) {
    return { next_rfc3339: null, civil_date: null };
  }
  if (untilDate && ymdCompare(nextYmd, untilDate) > 0) {
    return { next_rfc3339: null, civil_date: null };
  }

  return {
    next_rfc3339: localCivilToUtcIso(nextYmd.y, nextYmd.m, nextYmd.d, hour, minute, second, tz),
    civil_date: formatYmd(nextYmd),
  };
}
