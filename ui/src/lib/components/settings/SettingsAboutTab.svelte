<script lang="ts">
  import { api } from "../../api";
  import { isEn, t } from "../../i18n.svelte";
  import { platform } from "../../platform.svelte";
  import { store } from "../../store.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    highlightedSettingId: string | null;
    diagLines: string[];
    diagPath: string;
    onRefreshDiag: () => Promise<void>;
  }

  let { highlightedSettingId, diagLines, diagPath, onRefreshDiag }: Props = $props();

  function parseDiagRow(line: string): {
    ts: string;
    level: string;
    source: string;
    event: string;
    message: string;
    raw: string;
  } {
    try {
      const obj = JSON.parse(line);
      return {
        ts: String(obj.ts ?? "").slice(11, 19),
        level: String(obj.level ?? "info"),
        source: String(obj.source ?? ""),
        event: String(obj.event ?? ""),
        message: String(obj.message ?? line),
        raw: line,
      };
    } catch {
      return { ts: "", level: "info", source: "", event: "", message: line, raw: line };
    }
  }
</script>

<div class="st-card" data-setting-id="diag_about" class:setting-pulse={highlightedSettingId === "diag_about"}>
  <div class="card-title">{platform.caps.is_desktop ? "TickLite Desktop v0.2.1" : "TickLite Mobile v0.2.1 (Android)"}</div>
  <div class="about-copy">
    {isEn()
      ? "Local-first tasks, notes, habits, calendar, and Pomodoro focus built on Rust + SQLite FTS5 + Svelte 5."
      : "Локально-первый органайзер задач, заметок, привычек, календаря и Помодоро-фокуса на Rust + SQLite FTS5 + Svelte 5."}
  </div>
  <div class="about-meta tabular">
    <div>{isEn() ? "Sync backend: ticklite-sync-server (multi-account, Snapshot gzip + OpLog + Blobs SHA-256 + AI Relay)" : "Бэкенд синхронизации: ticklite-sync-server (мультиаккаунт, Snapshot gzip + OpLog + Blobs SHA-256 + AI Relay)"}</div>
    <div>{platform.caps.is_desktop ? (isEn() ? "Storage: SQLite WAL + Portable Vault v2 NDJSON/Markdown" : "Хранилище: SQLite WAL + Portable Vault v2 NDJSON/Markdown") : (isEn() ? "Storage: SQLite + FTS5 + Android Keystore" : "Хранилище: SQLite + FTS5 + Android Keystore")}</div>
  </div>
  <div class="btn-row" style="margin-top:8px;">
    <button
      type="button"
      class="btn sm primary"
      onclick={() => {
        store.settingsModalOpen = false;
        store.onboardingOpen = true;
      }}
    >
      <Icon name="sparkles" size={14} />
      <span>{isEn() ? "Open Setup Wizard" : "Мастер настройки"}</span>
    </button>
  </div>
</div>

<div class="st-card">
  <div class="diag-top">
    <div>
      <div class="card-title">{t("diagnosticsTitle")}</div>
      <div class="st-note tabular">{diagPath}</div>
    </div>
    <div class="btn-row">
      <button type="button" class="btn sm" onclick={() => void onRefreshDiag()}>{t("refreshLog")}</button>
      <button
        type="button"
        class="btn sm"
        onclick={async () => {
          await navigator.clipboard?.writeText(diagLines.join("\n"));
          store.showToast(isEn() ? "Diagnostic log copied" : "Диагностический лог скопирован");
        }}
      >
        {t("copyLog")}
      </button>
      <button
        type="button"
        class="btn sm danger"
        onclick={async () => {
          await api.clearDiagLog();
          await onRefreshDiag();
        }}
      >
        {t("clearLog")}
      </button>
    </div>
  </div>

  <div class="diag-box">
    {#if diagLines.length === 0}
      <div class="st-note">{isEn() ? "No entries yet" : "Записей пока нет"}</div>
    {:else}
      {#each diagLines.slice().reverse() as line}
        {@const parsed = parseDiagRow(line)}
        <div class="diag-line" class:err={parsed.level === "error"} class:warn={parsed.level === "warn"}>
          <span class="dl-ts tabular">{parsed.ts}</span>
          <span class="dl-lvl">{parsed.level.toUpperCase()}</span>
          <span class="dl-src">{parsed.source}:{parsed.event}</span>
          <span class="dl-msg">{parsed.message}</span>
        </div>
      {/each}
    {/if}
  </div>
</div>

<style>
  .about-copy {
    font-size: var(--fs-base);
    color: var(--ink-secondary);
  }
  .about-meta {
    font-size: var(--fs-sm);
    color: var(--ink-muted);
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .diag-top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }
  .diag-box {
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 8px;
    max-height: 240px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
  }
  .diag-line {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 8px;
    align-items: baseline;
    padding: 4px 6px;
    border-radius: 4px;
    min-width: 0;
  }
  .diag-line.err {
    background: rgba(255, 77, 109, 0.14);
    color: var(--danger);
  }
  .diag-line.warn {
    color: var(--warn);
  }
  .dl-ts {
    color: var(--ink-muted);
    flex-shrink: 0;
  }
  .dl-lvl {
    font-weight: 700;
    flex-shrink: 0;
  }
  .dl-src {
    color: var(--accent-text);
    flex-shrink: 0;
    max-width: 100%;
    overflow-wrap: anywhere;
  }
  .dl-msg {
    flex: 1 1 100%;
    min-width: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    word-break: break-word;
  }
  .diag-top .st-note {
    overflow-wrap: anywhere;
    word-break: break-word;
  }
  :global(html.is-mobile-ui) .diag-line,
  :global(html.is-mobile-ui) .about-meta,
  :global(html.is-mobile-ui) .about-copy {
    overflow-wrap: anywhere;
    word-break: break-word;
  }
</style>
