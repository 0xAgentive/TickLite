<script lang="ts">
  import { api, type AppPrefsDto, type SyncConfigDto } from "../../api";
  import { isEn, t } from "../../i18n.svelte";
  import { store } from "../../store.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    syncCfg: SyncConfigDto | null;
    onSelectTheme: (id: AppPrefsDto["theme"]) => void;
    onUpdateModules: (patch: Partial<AppPrefsDto["enabled_modules"]>) => void;
    onSyncConfigChanged: (cfg: SyncConfigDto) => void;
    onBusyMsg: (msg: string | null) => void;
  }

  let {
    syncCfg,
    onSelectTheme,
    onUpdateModules,
    onSyncConfigChanged,
    onBusyMsg,
  }: Props = $props();

  let pairInputOpen = $state(false);
  let pairInputDraft = $state("");
  let pairErr = $state<string | null>(null);
  let pairingBusy = $state(false);

  async function submitPairingCode(e?: Event) {
    e?.preventDefault();
    pairErr = null;
    pairingBusy = true;
    try {
      const res = await store.applyPairingUri(pairInputDraft);
      if (!res.ok) {
        pairErr = res.error ?? t("pairingInvalid");
        return;
      }
      pairInputDraft = "";
      pairInputOpen = false;
      const fresh = await api.getSyncConfig();
      onSyncConfigChanged(fresh);
      onBusyMsg(t("pairingSuccess"));
    } finally {
      pairingBusy = false;
    }
  }
</script>

<div class="mobile-p5-dash">
  <div class="p5-card">
    <div class="p5-card-top">
      <span class="p5-title">{isEn() ? "Color Theme" : "Цветовая тема"}</span>
      <button
        type="button"
        class="p5-link"
        onclick={() => onSelectTheme(store.appPrefs.theme === "obsidian-neon" ? "plum" : "obsidian-neon")}
      >
        {store.appPrefs.theme === "obsidian-neon" ? "Antigravity Neon" : "Plum"} →
      </button>
    </div>
    <div class="p5-swatches">
      <button
        type="button"
        class="p5-swatch"
        class:active={store.appPrefs.theme === "obsidian-neon"}
        style="background:#070708;"
        aria-label="Antigravity Neon"
        onclick={() => onSelectTheme("obsidian-neon")}
      ></button>
      <button
        type="button"
        class="p5-swatch"
        class:active={store.appPrefs.theme === "plum"}
        style="background:#211e29;"
        aria-label="Plum"
        onclick={() => onSelectTheme("plum")}
      ></button>
      <span class="p5-swatch active-dot" style="background:var(--accent);box-shadow:var(--accent-glow-sm);"></span>
      <span class="p5-swatch" style="background:var(--ink-primary);"></span>
    </div>
    <div class="p5-desc">
      {#if store.appPrefs.theme === "plum"}
        {isEn()
          ? "Warm dark plum #1B191C canvas, soft #E5E5EA ink, and lavender #9B7ED9 accent."
          : "Тёплый сливово-графитовый фон #1B191C, текст #E5E5EA и мягкий лавандовый акцент #9B7ED9."}
      {:else}
        {isEn()
          ? "OLED #070708 canvas, pure #FFFFFF text, and #8A04ED neon violet accent."
          : "Глубокий чёрный #070708, текст #FFFFFF и акцент #8A04ED."}
      {/if}
    </div>
  </div>

  <div class="p5-card">
    <div class="p5-card-top">
      <span class="p5-title">{isEn() ? "VPS Sync" : "VPS Синхронизация"}</span>
      <span class="vps-led-pill" class:ok={store.syncConfigured && !store.lastSyncError}>
        <span class="vps-led"></span>
        {#if store.syncing}
          {isEn() ? "Syncing..." : "Синхронизация..."}
        {:else if store.lastSyncError}
          {isEn() ? "Error" : "Ошибка"}
        {:else if store.syncConfigured}
          {isEn() ? `Connected · Queue: ${store.pendingSyncOps}` : `Подключено · Очередь: ${store.pendingSyncOps}`}
        {:else}
          {isEn() ? "Not paired" : "Не привязано"}
        {/if}
      </span>
    </div>
    <div class="p5-host">
      {isEn() ? "Server" : "Сервер"}: {syncCfg?.endpoint_url || (isEn() ? "not configured" : "не задан")}
      {#if syncCfg?.last_pulled_seq}
        · seq {syncCfg.last_pulled_seq}
      {/if}
    </div>
    {#if store.lastSyncError}
      <div class="conn-err">{store.lastSyncError}</div>
    {/if}
    <button
      type="button"
      class="p5-btn-primary"
      disabled={store.syncing || !store.syncConfigured}
      onclick={() => void store.runSyncNow(true)}
    >
      <Icon name="refresh" size={15} />
      <span>{isEn() ? "Sync now" : "Синхронизировать сейчас"}</span>
    </button>
    <button
      type="button"
      class="p5-btn-outline"
      onclick={() => (pairInputOpen = !pairInputOpen)}
    >
      <Icon name="link" size={14} />
      <span>{isEn() ? "Pair via QR / URI" : "Привязать по QR-коду / URI"}</span>
    </button>
    {#if pairInputOpen}
      <form class="pair-input-box" onsubmit={submitPairingCode}>
        <input
          type="text"
          bind:value={pairInputDraft}
          placeholder="ticklite://pair?e=...&t=..."
        />
        {#if pairErr}<div class="conn-err">{pairErr}</div>{/if}
        <button type="submit" class="p5-btn-primary" disabled={pairingBusy || !pairInputDraft.trim()}>
          {pairingBusy ? "..." : (isEn() ? "Apply & sync" : "Применить и синхронизировать")}
        </button>
      </form>
    {/if}
  </div>

  <div class="p5-card">
    <div class="p5-card-top">
      <span class="p5-title">{isEn() ? "System settings" : "Настройки системы"}</span>
    </div>
    <div class="p5-toggle-row">
      <span>{isEn() ? "Auto-sync" : "Автосинхронизация"}</span>
      <input
        type="checkbox"
        class="p5-switch"
        checked={store.appPrefs.auto_sync}
        onchange={(e) => store.saveAppPrefs({ auto_sync: (e.currentTarget as HTMLInputElement).checked })}
      />
    </div>
    <div class="p5-toggle-row" style="border-bottom:none;">
      <span>{isEn() ? "AI Agent (PC Relay / API)" : "AI-агент (ПК-релей / API)"}</span>
      <input
        type="checkbox"
        class="p5-switch"
        checked={store.appPrefs.enabled_modules.ai_agent}
        onchange={(e) => onUpdateModules({ ai_agent: (e.currentTarget as HTMLInputElement).checked })}
      />
    </div>
    <button
      type="button"
      class="p5-btn-outline"
      style="margin-top:4px;"
      onclick={() => {
        store.settingsModalOpen = false;
        store.onboardingOpen = true;
      }}
    >
      <Icon name="sparkles" size={14} />
      <span>{isEn() ? "Setup Wizard" : "Мастер настройки"}</span>
    </button>
  </div>
</div>

<style>
  .mobile-p5-dash {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
</style>
