import { api, isTauriRuntime } from "./api";

let initialized = false;
let sendingClientLog = false;
let origConsoleError: ((...args: unknown[]) => void) | null = null;
let origConsoleWarn: ((...args: unknown[]) => void) | null = null;

function safeForwardLog(level: "error" | "warn", event: string, message: string, detail: Record<string, unknown>) {
  if (sendingClientLog) return;
  sendingClientLog = true;
  try {
    api
      .logClientEvent(level, event, message, detail)
      .catch(() => {})
      .finally(() => {
        sendingClientLog = false;
      });
  } catch {
    sendingClientLog = false;
  }
}

function formatArgs(args: unknown[]): string {
  return args
    .map((a) => {
      if (a instanceof Error) return `${a.name}: ${a.message}${a.stack ? `\n${a.stack}` : ""}`;
      if (typeof a === "string") return a;
      try {
        return JSON.stringify(a);
      } catch {
        return String(a);
      }
    })
    .join(" ");
}

export function initDiagHandlers() {
  if (initialized || typeof window === "undefined") return;
  initialized = true;

  window.addEventListener("error", (ev) => {
    const msg = ev.message || "Uncaught window error";
    api
      .logClientEvent("error", "window_error", msg, {
        filename: ev.filename,
        lineno: ev.lineno,
        colno: ev.colno,
        stack: ev.error instanceof Error ? ev.error.stack : undefined,
        href: window.location.href,
      })
      .catch(() => {});
  });

  window.addEventListener("unhandledrejection", (ev) => {
    const reason = ev.reason;
    const msg = reason instanceof Error ? reason.message : String(reason ?? "Unhandled rejection");
    api
      .logClientEvent("error", "unhandled_rejection", msg, {
        stack: reason instanceof Error ? reason.stack : undefined,
        href: window.location.href,
      })
      .catch(() => {});
  });

  origConsoleError = console.error.bind(console);
  console.error = (...args: unknown[]) => {
    origConsoleError?.(...args);
    const msg = formatArgs(args);
    if (msg && !msg.includes("log_client_event")) {
      safeForwardLog("error", "console_error", msg, {
        href: window.location.href,
      });
    }
  };

  origConsoleWarn = console.warn.bind(console);
  console.warn = (...args: unknown[]) => {
    origConsoleWarn?.(...args);
    const msg = formatArgs(args);
    if (
      msg &&
      !msg.includes("log_client_event") &&
      !msg.includes("postMessage interface instead") &&
      !msg.includes("IPC custom protocol failed") &&
      /tauri|svelte|invoke|window|permission|maximize|ipc|uncaught|failed/i.test(msg)
    ) {
      safeForwardLog("warn", "console_warn", msg, {
        href: window.location.href,
      });
    }
  };
}

export function reportUiMounted(meta: Record<string, unknown>) {
  if (typeof window === "undefined") return;
  api
    .logClientEvent("info", "ui_mounted", "Frontend mounted cleanly", {
      href: window.location.href,
      origin: window.location.origin,
      tauri: isTauriRuntime(),
      ...meta,
    })
    .catch(() => {});
}
