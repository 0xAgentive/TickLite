<script lang="ts">
  import { onMount } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { api, isTauriRuntime } from "../../api";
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

  let appVersion = $state(
    typeof __APP_VERSION__ !== "undefined" ? __APP_VERSION__ : "0.6.0",
  );

  onMount(async () => {
    if (isTauriRuntime()) {
      try {
        appVersion = await getVersion();
      } catch (err) {
        console.warn("[about] failed to read app version:", err);
      }
    } else if (store.appUpdateInfo?.current_version) {
      appVersion = store.appUpdateInfo.current_version;
    }
  });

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
  <div class="card-title">{platform.caps.is_desktop ? `TickLite Desktop v${appVersion}` : `TickLite Mobile v${appVersion} (Android)`}</div>
  <div class="about-copy">
    {isEn()
      ? "Local-first tasks, notes, habits, calendar, and Pomodoro focus built on Rust + SQLite FTS5 + Svelte 5."
      : "Локально-первый органайзер задач, заметок, привычек, календаря и Помодоро-фокуса на Rust + SQLite FTS5 + Svelte 5."}
  </div>
  <div class="about-meta tabular">
    <div>{isEn() ? "Sync backend: ticklite-sync-server (multi-account, Snapshot gzip + OpLog + Blobs SHA-256 + AI Relay)" : "Бэкенд синхронизации: ticklite-sync-server (мультиаккаунт, Snapshot gzip + OpLog + Blobs SHA-256 + AI Relay)"}</div>
    <div>{platform.caps.is_desktop ? (isEn() ? "Storage: SQLite WAL + Portable Vault v2 NDJSON/Markdown" : "Хранилище: SQLite WAL + Portable Vault v2 NDJSON/Markdown") : (isEn() ? "Storage: SQLite + FTS5 + Android Keystore" : "Хранилище: SQLite + FTS5 + Android Keystore")}</div>
  </div>
  <div class="btn-row" style="margin-top:8px;flex-wrap:wrap;">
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

<!-- Seamless In-App Updates (BL-131) -->
<div class="st-card" data-setting-id="app_updates">
  <div class="card-title">{isEn() ? "App Updates (GitHub Releases)" : "Обновления приложения (GitHub Releases)"}</div>
  <div class="st-note">
    {isEn()
      ? "Updates verify SHA-256 checksums, checkpoint & back up your SQLite database before installing, and preserve all data and settings."
      : "Обновления проверяют SHA-256, делают чекпоинт и резервную копию базы SQLite перед установкой и полностью сохраняют все данные и настройки."}
  </div>
  <div class="st-row" style="padding:6px 0;">
    <span class="st-row-lbl">{isEn() ? "Check for updates automatically on startup" : "Автоматически проверять обновления при запуске"}</span>
    <input
      type="checkbox"
      class="p5-switch"
      checked={store.appPrefs.auto_check_updates !== false}
      onchange={(e) => store.saveAppPrefs({ auto_check_updates: (e.currentTarget as HTMLInputElement).checked })}
    />
  </div>
  <div class="btn-row" style="flex-wrap:wrap;gap:8px;margin-top:4px;">
    <button type="button" class="btn sm" onclick={() => void store.checkForUpdates(false)}>
      <Icon name="refresh" size={14} />
      <span>{isEn() ? "Check for updates" : "Проверить обновления"}</span>
    </button>
    {#if store.appUpdateInfo?.update_available}
      <button
        type="button"
        class="btn sm primary"
        disabled={store.appUpdateBusy}
        onclick={() => void store.installPendingUpdate()}
      >
        <Icon name="download" size={14} />
        <span>
          {store.appUpdateBusy
            ? (isEn() ? "Downloading..." : "Загрузка...")
            : (isEn() ? `Download & Install v${store.appUpdateInfo.latest_version}` : `Скачать и установить v${store.appUpdateInfo.latest_version}`)}
        </span>
      </button>
    {/if}
  </div>
  {#if store.appUpdateInfo}
    <div class="upd-box">
      <div class="upd-head tabular">
        <strong>
          {store.appUpdateInfo.update_available
            ? (isEn() ? `New version available: v${store.appUpdateInfo.latest_version}` : `Доступна новая версия: v${store.appUpdateInfo.latest_version}`)
            : (isEn() ? `Up to date (v${store.appUpdateInfo.current_version})` : `Установлена актуальная версия (v${store.appUpdateInfo.current_version})`)}
        </strong>
        {#if store.appUpdateInfo.asset_size_bytes > 0}
          <span class="st-note">{(store.appUpdateInfo.asset_size_bytes / (1024 * 1024)).toFixed(1)} MB</span>
        {/if}
      </div>
      {#if store.appUpdateInfo.update_available && store.appUpdateInfo.release_notes}
        <pre class="upd-notes">{store.appUpdateInfo.release_notes.slice(0, 700)}</pre>
      {/if}
      {#if store.appUpdateBusy && store.appUpdateProgress}
        <div class="upd-bar-wrap">
          <div class="upd-bar-fill" style="width: {Math.min(100, Math.round((store.appUpdateProgress.percent ?? 0)))}%"></div>
        </div>
        <div class="st-note tabular">{store.appUpdateProgress.stage} · {Math.round(store.appUpdateProgress.percent ?? 0)}%</div>
      {/if}
    </div>
  {/if}
</div>

<!-- Isolated Demo Mode (BL-109) -->
<div class="st-card" data-setting-id="demo_mode">
  <div class="card-title">{isEn() ? "Demo Mode (Portfolio Showcase)" : "Демо-режим (изолированное портфолио)"}</div>
  <div class="st-note">
    {isEn()
      ? "Switches to a completely isolated synthetic database (ticklite-demo.db) with zero personal data. While active, VPS sync and Remote AI Relay are hard-disabled."
      : "Переключает приложение на полностью изолированную синтетическую базу (ticklite-demo.db) без личных данных. Синхронизация с VPS и удалённый AI-релей жёстко отключены."}
  </div>
  <div class="btn-row" style="flex-wrap:wrap;gap:8px;margin-top:6px;">
    <button
      type="button"
      class="btn sm"
      class:primary={!store.demoModeActive}
      onclick={() => void store.toggleDemoMode(!store.demoModeActive)}
    >
      <Icon name="sparkles" size={14} />
      <span>
        {store.demoModeActive
          ? (isEn() ? "Exit Demo Mode (return to personal data)" : "Выйти из демо-режима (к личным данным)")
          : (isEn() ? "Enter Demo Mode" : "Включить демо-режим")}
      </span>
    </button>
    {#if store.demoModeActive}
      <button type="button" class="btn sm danger" onclick={() => void store.resetDemoData()}>
        <Icon name="refresh" size={14} />
        <span>{isEn() ? "Reset Demo Data" : "Сбросить демо-данные"}</span>
      </button>
    {/if}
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
  .upd-box {
    margin-top: 8px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .upd-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: var(--fs-sm);
  }
  .upd-notes {
    margin: 0;
    max-height: 140px;
    overflow-y: auto;
    font-family: var(--font-mono);
    font-size: 11px;
    white-space: pre-wrap;
    color: var(--ink-secondary);
  }
  .upd-bar-wrap {
    height: 6px;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.08);
    overflow: hidden;
  }
  .upd-bar-fill {
    height: 100%;
    background: var(--accent-solid, var(--accent));
    transition: width 0.2s ease;
  }
</style>
