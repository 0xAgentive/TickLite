#!/usr/bin/env node
import { readFileSync, writeFileSync } from "node:fs";

const ndjsonPath = process.argv[2];
const outPath = process.argv[3] || "./real_rrule_vectors.json";
if (!ndjsonPath) {
  console.error("Usage: node extract_real_vectors.mjs <entities.ndjson> [out.json]");
  process.exit(1);
}

const lines = readFileSync(ndjsonPath, "utf8").split(/\r?\n/);
const seenRules = new Set();
const vectors = [];

for (const line of lines) {
  if (!line.trim()) continue;
  const obj = JSON.parse(line);
  if (obj.entity_type !== "item") continue;
  const rule = obj.repeat_rrule;
  const cur = obj.due_at || obj.start_at;
  if (!rule || !cur) continue;
  const key = `${rule}|${obj.all_day ? 1 : 0}|${obj.timezone || ""}`;
  if (seenRules.has(key)) continue;
  seenRules.add(key);

  vectors.push({
    name: `real_${obj.uid}_${vectors.length}`,
    args: [
      {
        rule,
        current_rfc3339: cur,
        all_day: Boolean(obj.all_day),
        timezone: obj.timezone || "UTC",
      },
    ],
  });
}

// Add explicit edge cases (month-end clamping, leap year, MSK all-day shift, ERULE exhaustion)
vectors.push(
  {
    name: "edge_feb_29_nonleap",
    args: [
      {
        rule: "RRULE:FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=29",
        current_rfc3339: "2025-01-29T10:00:00+00:00",
        all_day: false,
        timezone: "UTC",
      },
    ],
  },
  {
    name: "edge_feb_29_leap",
    args: [
      {
        rule: "RRULE:FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=29",
        current_rfc3339: "2024-01-29T10:00:00+00:00",
        all_day: false,
        timezone: "UTC",
      },
    ],
  },
  {
    name: "edge_erule_exhausted",
    args: [
      {
        rule: "ERULE:NAME=CUSTOM;BYDATE=20240629,20240702",
        current_rfc3339: "2024-07-02T00:00:00+00:00",
        all_day: true,
        timezone: "UTC",
      },
    ],
  },
);

writeFileSync(outPath, JSON.stringify(vectors, null, 2), "utf8");
console.log(JSON.stringify({ extracted_unique_vectors: vectors.length, outPath }));
