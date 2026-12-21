import { execFileSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const cliExe =
  process.env.TICKLITE_CLI ||
  path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../target/release/ticklite-cli.exe");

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
