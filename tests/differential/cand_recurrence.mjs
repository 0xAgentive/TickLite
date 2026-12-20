import { execFileSync } from "node:child_process";

const cliExe = "C:\\Ticktick\\TickLite\\target\\release\\ticklite-cli.exe";

export function evalRecurrence(input) {
  if (!input || typeof input !== "object" || typeof input.rule !== "string" || typeof input.current_rfc3339 !== "string") {
    return { ok: false };
  }
  try {
    const stdout = execFileSync(cliExe, ["eval-recurrence"], {
      input: JSON.stringify(input),
      encoding: "utf8",
      windowsHide: true,
    });
    return JSON.parse(stdout.trim());
  } catch {
    return { ok: false };
  }
}
