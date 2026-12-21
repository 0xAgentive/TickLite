<script lang="ts">
  import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
  import {
    api,
    type AiModelsDiscoveryDto,
    type AiProviderKind,
    type ImportSummary,
    type RemoteAiWorkerStatusDto,
  } from "../api";
  import { isEn } from "../i18n.svelte";
  import { platform } from "../platform.svelte";
  import { renderQrSvg } from "../qrSvg";
  import { store } from "../store.svelte";
  import { THEME_PRESETS } from "../theme";
  import Icon from "./Icon.svelte";

  interface AndroidPermissionsStatus {
    canExactAlarm: boolean;
    ignoringBattery: boolean;
    canDrawOverlays: boolean;
    notificationsEnabled: boolean;
  }

  interface TickLiteAndroidBridge {
    testNotification?: () => boolean;
    setQuickBallEnabled?: (v: boolean) => string;
    isQuickBallRunning?: () => boolean;
    openNotificationChannelSettings?: () => void;
    getAndroidPermissionsStatus?: () => string;
    scanQrCode?: () => boolean;
  }

  const TOTAL_STEPS = 5;
  let step = $state(0);
  let wizBodyEl: HTMLDivElement | undefined = $state();

  // Sync / Connection (Step 1 on both Desktop & Mobile)
  let syncAuthTab = $state<"login" | "qr" | "token" | "local">("login");
  let syncUrlDraft = $state("");
  let syncUsernameDraft = $state("");
  let syncPasswordDraft = $state("");
  let syncTokenDraft = $state("");
  let syncAccountLabel = $state<string | null>(null);
  let syncBusy = $state(false);
  let syncErr = $state<string | null>(null);
  let syncOkMsg = $state<string | null>(null);
  let pairDraft = $state("");
  let qrSvg = $state("");
  let qrUri = $state("");
  let showMobileQr = $state(false);

  // Desktop Step 2: Migration & Data Import
  let detectedDbPath = $state("");
  let vaultNdjsonPath = $state("");
  let importBusy = $state(false);
  let importResult = $state<ImportSummary | null>(null);
  let vaultMsg = $state<string | null>(null);
  let importErr = $state<string | null>(null);
  let csvBusy = $state(false);
  let vaultBusy = $state(false);
  let snapshotBusy = $state(false);
  let snapshotMsg = $state<string | null>(null);

  // AI Step (Desktop Step 3 / Mobile Step 2)
  let aiDisc = $state<AiModelsDiscoveryDto | null>(null);
  let checkingCli = $state(false);
  let workerStatus = $state.raw<RemoteAiWorkerStatusDto | null>(null);
  let checkingWorker = $state(false);
  let apiTesting = $state(false);
  let apiTestMsg = $state<{ ok: boolean; text: string } | null>(null);
  let mcpMsg = $state<string | null>(null);
  let apiBaseDraft = $state("");
  let apiKeyDraft = $state("");
  let apiSaveTimer: ReturnType<typeof setTimeout> | undefined;

  // Mobile Step 3: Notifications & Android Comfort
  let notifResult = $state<string | null>(null);
  let androidPerms = $state.raw<AndroidPermissionsStatus | null>(null);
  let quickBallRunning = $state<boolean | null>(null);

  function getBridge(): TickLiteAndroidBridge | undefined {
    if (typeof window === "undefined") return undefined;
    return (window as unknown as { TickLiteAndroid?: TickLiteAndroidBridge }).TickLiteAndroid;
  }

  function refreshAndroidStatus() {
    if (!platform.caps.is_mobile) return;
    try {
      const br = getBridge();
      if (typeof br?.isQuickBallRunning === "function") {
        quickBallRunning = Boolean(br.isQuickBallRunning());
      }
      const raw = br?.getAndroidPermissionsStatus?.();
      if (raw) {
        const p = JSON.parse(raw) as Partial<AndroidPermissionsStatus>;
        androidPerms = {
          canExactAlarm: Boolean(p.canExactAlarm),
          ignoringBattery: Boolean(p.ignoringBattery),
          canDrawOverlays: Boolean(p.canDrawOverlays),
          notificationsEnabled: Boolean(p.notificationsEnabled),
        };
      }
    } catch {
      androidPerms = null;
    }
  }

  let initializedOpen = false;
  $effect(() => {
    if (store.onboardingOpen && !initializedOpen) {
      initializedOpen = true;
      step = 0;
      syncAuthTab = platform.caps.is_mobile ? "qr" : "login";
      importErr = null;
      vaultMsg = null;
      snapshotMsg = null;
      syncErr = null;
      syncOkMsg = null;
      mcpMsg = null;
      apiTestMsg = null;
      notifResult = null;
      apiBaseDraft = store.appPrefs.ai.api_base_url || "";
      apiKeyDraft = store.appPrefs.ai.api_key || "";
      void hydrateWizard();
    } else if (!store.onboardingOpen) {
      initializedOpen = false;
      clearTimeout(apiSaveTimer);
    }
  });

  // Reset scroll on every step transition
  $effect(() => {
    const _s = step;
    void _s;
    if (wizBodyEl) {
      wizBodyEl.scrollTop = 0;
    }
  });

  // Keep Android permission pills fresh when returning from system settings
  $effect(() => {
    if (!store.onboardingOpen || !platform.caps.is_mobile) return;
    refreshAndroidStatus();
    const onFocus = () => refreshAndroidStatus();
    const onVis = () => {
      if (document.visibilityState === "visible") refreshAndroidStatus();
    };
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVis);
    return () => {
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVis);
    };
  });

  // Listen for native Android camera QR scan result while wizard is open
  $effect(() => {
    if (!store.onboardingOpen) return;
    const w = window as unknown as { __tickliteOnQrScanned?: (raw: string) => void };
    const prev = w.__tickliteOnQrScanned;
    w.__tickliteOnQrScanned = (raw: string) => {
      const clean = (raw || "").trim();
      if (!clean) return;
      pairDraft = clean;
      syncAuthTab = "qr";
      void applyPairCode();
    };
    return () => {
      if (prev) w.__tickliteOnQrScanned = prev;
      else delete w.__tickliteOnQrScanned;
    };
  });

  function launchNativeQrScanner() {
    syncErr = null;
    const br = getBridge();
    if (typeof br?.scanQrCode === "function") {
      br.scanQrCode();
      return;
    }
    syncErr = isEn()
      ? "Camera QR scanner is available in the Android APK. Paste the pairing URI below."
      : "Сканер QR камерой доступен в Android APK. Вставьте URI привязки ниже.";
  }

  async function toggleMobileShareQr() {
    if (showMobileQr && qrSvg) {
      showMobileQr = false;
      return;
    }
    syncErr = null;
    try {
      const uri = await api.getSyncPairingUri();
      qrUri = uri;
      qrSvg = renderQrSvg(uri, 2);
      showMobileQr = true;
    } catch (e) {
      syncErr = String(e);
    }
  }

  // Back/Escape handler registered via store.pushBackHandler
  $effect(() => {
    if (!store.onboardingOpen) return;
    return store.pushBackHandler(() => handleWizardBack());
  });

  function handleWizardBack(): boolean {
    if (step > 0) {
      goToStep(step - 1);
      return true;
    }
    void skipWizard();
    return true;
  }

  async function flushAiDrafts() {
    clearTimeout(apiSaveTimer);
    const nextBase = apiBaseDraft.trim();
    const nextKey = apiKeyDraft.trim();
    if (
      nextBase !== (store.appPrefs.ai.api_base_url || "") ||
      nextKey !== (store.appPrefs.ai.api_key || "")
    ) {
      await store.saveAppPrefs({
        ai: {
          ...store.appPrefs.ai,
          api_base_url: nextBase,
          api_key: nextKey,
        },
      });
    }
  }

  function scheduleSaveAiDrafts() {
    clearTimeout(apiSaveTimer);
    apiSaveTimer = setTimeout(() => {
      void flushAiDrafts();
    }, 300);
  }

  function goToStep(next: number) {
    const clamped = Math.max(0, Math.min(TOTAL_STEPS - 1, next));
    if (clamped !== step) {
      void flushAiDrafts();
      step = clamped;
    }
  }

  async function loadDesktopQrIfConfigured(force = false) {
    if (!platform.caps.is_desktop) return;
    if (!force && !store.syncConfigured) return;
    try {
      const uri = await api.getSyncPairingUri();
      qrUri = uri;
      qrSvg = renderQrSvg(uri, 2);
    } catch {
      // pairing URI unavailable (e.g. missing token)
    }
  }

  async function hydrateWizard() {
    try {
      const cfg = await api.getSyncConfig();
      if (!syncUrlDraft && cfg.endpoint_url) syncUrlDraft = cfg.endpoint_url;
      if (cfg.account_username) syncAccountLabel = cfg.account_username;
      const hasReadySync = Boolean(cfg.endpoint_url && cfg.has_token);
      if (cfg.has_token) {
        try {
          const me = await api.getSyncAccountMe();
          if (me?.username) syncAccountLabel = me.username;
        } catch {
          // server may be older or offline
        }
      }
      if (platform.caps.is_desktop) {
        if (store.syncConfigured || hasReadySync) {
          await loadDesktopQrIfConfigured(true);
        }
        const found = await api.detectTicktickDesktopDb();
        if (found) detectedDbPath = found;
        aiDisc = await api.aiListModels(store.appPrefs.ai.provider_kind, apiBaseDraft, apiKeyDraft);
      } else {
        refreshAndroidStatus();
        workerStatus = await api.aiRemoteWorkerStatus().catch(() => null);
        if (store.appPrefs.ai.provider_kind !== "desktop_relay" && store.appPrefs.enabled_modules.ai_agent) {
          aiDisc = await api.aiListModels(store.appPrefs.ai.provider_kind, apiBaseDraft, apiKeyDraft).catch(() => null);
        }
      }
    } catch {
      // safe preview
    }
  }

  async function checkCli() {
    checkingCli = true;
    mcpMsg = null;
    try {
      await flushAiDrafts();
      aiDisc = await api.aiListModels(store.appPrefs.ai.provider_kind, apiBaseDraft.trim(), apiKeyDraft.trim());
    } catch (e) {
      mcpMsg = String(e);
    } finally {
      checkingCli = false;
    }
  }

  async function testHttpApi() {
    apiTesting = true;
    apiTestMsg = null;
    try {
      await flushAiDrafts();
      const provider = store.appPrefs.ai.provider_kind === "desktop_relay" || store.appPrefs.ai.provider_kind === "agy_cli" || store.appPrefs.ai.provider_kind === "claude_code"
        ? "openai_compat"
        : store.appPrefs.ai.provider_kind;
      const res = await api.aiListModels(provider, apiBaseDraft.trim(), apiKeyDraft.trim());
      aiDisc = res;
      if (res.warning) {
        apiTestMsg = { ok: false, text: res.warning };
      } else if (res.models?.length) {
        apiTestMsg = {
          ok: true,
          text: isEn()
            ? `Connected — ${res.models.length} models available`
            : `Подключено — доступно моделей: ${res.models.length}`,
        };
      } else {
        apiTestMsg = {
          ok: false,
          text: isEn() ? "No models returned — verify URL and API key" : "Список моделей пуст — проверьте URL и API-ключ",
        };
      }
    } catch (e) {
      apiTestMsg = { ok: false, text: String(e) };
    } finally {
      apiTesting = false;
    }
  }

  async function finishWizard() {
    await flushAiDrafts();
    await store.saveAppPrefs({ onboarding_completed: true });
    store.onboardingOpen = false;
    store.showToast(isEn() ? "Setup complete — welcome to TickLite!" : "Настройка завершена — добро пожаловать в TickLite!");
  }

  async function skipWizard() {
    await flushAiDrafts();
    await store.saveAppPrefs({ onboarding_completed: true });
    store.onboardingOpen = false;
    store.showToast(
      isEn()
        ? "You can finish setup anytime in Settings"
        : "Настройку можно завершить позже в Настройках",
    );
  }

  async function loginAccountAndSync(e?: Event) {
    e?.preventDefault();
    syncBusy = true;
    syncErr = null;
    syncOkMsg = null;
    try {
      const url = syncUrlDraft.trim();
      const user = syncUsernameDraft.trim();
      const pass = syncPasswordDraft;
      if (!url || !user || !pass) {
        syncErr = isEn() ? "Enter VPS URL, username, and password" : "Укажите URL VPS, логин и пароль";
        return;
      }
      const res = await api.loginSyncAccount(url, user, pass);
      syncAccountLabel = res.username;
      syncPasswordDraft = "";
      await store.refreshSyncStatus();
      await store.runSyncNow(false);
      if (store.lastSyncError) {
        syncErr = isEn()
          ? `Signed in as @${res.username}, but sync failed: ${store.lastSyncError}`
          : `Вход выполнен (@${res.username}), но синхронизация не удалась: ${store.lastSyncError}`;
        return;
      }
      syncOkMsg = isEn()
        ? `Signed in as @${res.username} and synced!`
        : `Выполнен вход как @${res.username}, синхронизация завершена!`;
      if (platform.caps.is_desktop) {
        await loadDesktopQrIfConfigured(true);
      } else {
        workerStatus = await api.aiRemoteWorkerStatus().catch(() => null);
      }
    } catch (err) {
      syncErr = String(err);
    } finally {
      syncBusy = false;
    }
  }

  async function saveAndTestSync(e?: Event) {
    e?.preventDefault();
    syncBusy = true;
    syncErr = null;
    syncOkMsg = null;
    try {
      const url = syncUrlDraft.trim();
      const tok = syncTokenDraft.trim();
      if (!url) {
        syncErr = isEn() ? "Enter VPS Sync URL" : "Укажите URL сервера синхронизации";
        return;
      }
      await api.saveSyncConfig(url, tok);
      await store.refreshSyncStatus();
      await store.runSyncNow(false);
      if (store.lastSyncError) {
        syncErr = isEn()
          ? `Saved, but sync failed: ${store.lastSyncError}`
          : `Сохранено, но синхронизация не удалась: ${store.lastSyncError}`;
        return;
      }
      syncOkMsg = isEn() ? "Connected & synced!" : "Подключено и синхронизировано!";
      if (platform.caps.is_desktop) {
        await loadDesktopQrIfConfigured(true);
      }
    } catch (err) {
      syncErr = String(err);
    } finally {
      syncBusy = false;
    }
  }

  async function applyPairCode(e?: Event) {
    e?.preventDefault();
    syncBusy = true;
    syncErr = null;
    syncOkMsg = null;
    try {
      const res = await store.applyPairingUri(pairDraft);
      if (!res.ok) {
        syncErr = res.error ?? (isEn() ? "Invalid pairing URI" : "Неверный URI привязки");
        return;
      }
      pairDraft = "";
      syncOkMsg = isEn() ? "Device paired and database synced!" : "Устройство привязано и база синхронизирована!";
      workerStatus = await api.aiRemoteWorkerStatus().catch(() => null);
    } finally {
      syncBusy = false;
    }
  }

  async function runDesktopDbImport() {
    importBusy = true;
    importErr = null;
    try {
      const res = await api.importTicktickDesktopDb(detectedDbPath.trim() || null);
      importResult = res;
      await store.reloadWorkspace();
    } catch (e) {
      importErr = String(e);
    } finally {
      importBusy = false;
    }
  }

  async function browseAndImportDb() {
    const picked = await openFileDialog({
      multiple: false,
      filters: [{ name: "SQLite DB", extensions: ["db"] }],
    });
    if (typeof picked === "string" && picked) {
      detectedDbPath = picked;
      await runDesktopDbImport();
    }
  }

  async function browseAndImportCsv() {
    const picked = await openFileDialog({
      multiple: false,
      filters: [{ name: "CSV", extensions: ["csv"] }],
    });
    if (typeof picked !== "string" || !picked) return;
    csvBusy = true;
    importErr = null;
    try {
      const res = await api.importTicktickCsv(picked, true);
      importResult = res;
      await store.reloadWorkspace();
    } catch (e) {
      importErr = String(e);
    } finally {
      csvBusy = false;
    }
  }

  async function browseAndImportVault() {
    const picked = await openFileDialog({
      multiple: false,
      filters: [{ name: "Portable Vault NDJSON", extensions: ["ndjson", "json"] }],
    });
    if (typeof picked !== "string" || !picked) return;
    vaultNdjsonPath = picked;
    await runVaultImport();
  }

  async function runVaultImport() {
    if (!vaultNdjsonPath.trim()) {
      importErr = isEn() ? "Select entities.ndjson file" : "Укажите путь к файлу entities.ndjson";
      return;
    }
    vaultBusy = true;
    vaultMsg = null;
    importErr = null;
    try {
      const res = await api.importPortableVault(vaultNdjsonPath.trim());
      vaultMsg = isEn()
        ? `Portable Vault imported: ${res.total_entities} entities (${res.elapsed_ms} ms)`
        : `Portable Vault импортирован: ${res.total_entities} сущностей (${res.elapsed_ms} ms)`;
      await store.reloadWorkspace();
    } catch (e) {
      importErr = String(e);
    } finally {
      vaultBusy = false;
    }
  }

  async function pushSnapshotNow() {
    snapshotBusy = true;
    snapshotMsg = null;
    importErr = null;
    try {
      const st = await api.pushFullSnapshot();
      snapshotMsg = isEn()
        ? `Uploaded snapshot: ${st.items} items, ${st.habits} habits (seq ${st.server_seq})`
        : `Снимок отправлен на VPS: ${st.items} задач, ${st.habits} привычек (seq ${st.server_seq})`;
    } catch (e) {
      importErr = String(e);
    } finally {
      snapshotBusy = false;
    }
  }

  async function checkPcWorker() {
    checkingWorker = true;
    try {
      workerStatus = await api.aiRemoteWorkerStatus();
    } catch {
      workerStatus = null;
    } finally {
      checkingWorker = false;
    }
  }

  async function selectAiMode(kind: AiProviderKind | "off") {
    apiTestMsg = null;
    if (kind === "off") {
      await store.saveAppPrefs({
        enabled_modules: { ...store.appPrefs.enabled_modules, ai_agent: false },
      });
      return;
    }
    await store.saveAppPrefs({
      enabled_modules: { ...store.appPrefs.enabled_modules, ai_agent: true },
      ai: { ...store.appPrefs.ai, provider_kind: kind },
    });
    if (platform.caps.is_desktop) {
      void checkCli();
    }
  }

  async function testNotif() {
    notifResult = null;
    try {
      const br = getBridge();
      if (!platform.caps.is_desktop && typeof br?.testNotification === "function") {
        const ok = br.testNotification();
        refreshAndroidStatus();
        notifResult = ok
          ? isEn() ? "Notification sent!" : "Тестовое уведомление отправлено!"
          : isEn() ? "Grant notification permission in Android settings" : "Выдайте разрешение на уведомления в настройках Android";
        return;
      }
      await api.testNotification(store.appPrefs.notifications.mode);
      notifResult = isEn() ? "Test notification sent!" : "Тестовое уведомление отправлено!";
    } catch (e) {
      notifResult = String(e);
    }
  }

  function toggleQuickBall(enabled: boolean) {
    try {
      const br = getBridge();
      if (typeof br?.setQuickBallEnabled === "function") {
        const res = br.setQuickBallEnabled(enabled);
        refreshAndroidStatus();
        if (res === "permission_required") {
          store.showToast(isEn() ? "Grant overlay permission, then enable again" : "Выдайте разрешение «Поверх других окон», затем включите снова");
          void store.saveAppPrefs({ mobile_quick_ball: false });
          return;
        }
      }
    } catch {
      // ignore outside Android
    }
    void store.saveAppPrefs({ mobile_quick_ball: enabled });
  }

  async function registerAgyMcp() {
    mcpMsg = null;
    try {
      mcpMsg = await api.aiRegisterMcp();
    } catch (e) {
      mcpMsg = String(e);
    }
  }

  async function registerClaudeMcp() {
    mcpMsg = null;
    try {
      mcpMsg = await api.aiRegisterClaudeMcp();
    } catch (e) {
      mcpMsg = String(e);
    }
  }

  async function copyPairUri() {
    if (!qrUri) return;
    await navigator.clipboard?.writeText(qrUri);
    store.showToast(isEn() ? "Pairing URI copied" : "URI привязки скопирован");
  }

  function aiProviderLabel(): string {
    const en = isEn();
    if (!store.appPrefs.enabled_modules.ai_agent) {
      return en ? "Off" : "Выключен";
    }
    switch (store.appPrefs.ai.provider_kind) {
      case "agy_cli": return "Antigravity CLI";
      case "claude_code": return "Claude Code CLI";
      case "desktop_relay": return en ? "PC Relay (VPS)" : "ПК-релей (VPS)";
      case "openai_compat": return "OpenAI HTTP API";
      case "anthropic": return "Anthropic Claude API";
      case "gemini": return "Google Gemini API";
      case "ollama": return "Ollama";
      case "custom_cli": return en ? "Custom CLI" : "Свой CLI";
      default: return en ? "Configured" : "Настроен";
    }
  }

  function stepTitle(idx: number): string {
    const en = isEn();
    if (idx === 0) return en ? "Language & Theme" : "Язык и тема";
    if (platform.caps.is_desktop) {
      switch (idx) {
        case 1: return en ? "Cloud Sync (Optional)" : "Облачная синхронизация";
        case 2: return en ? "Migration & Data Import" : "Миграция и импорт данных";
        case 3: return en ? "AI Assistant" : "AI-ассистент";
        default: return en ? "Ready to go" : "Всё готово";
      }
    }
    switch (idx) {
      case 1: return en ? "Connect to PC / VPS" : "Подключение к ПК / VPS";
      case 2: return en ? "AI Assistant" : "AI-ассистент";
      case 3: return en ? "Notifications & Comfort" : "Уведомления и комфорт";
      default: return en ? "Ready to go" : "Всё готово";
    }
  }

  let isAiHttpProvider = $derived(
    store.appPrefs.enabled_modules.ai_agent &&
      store.appPrefs.ai.provider_kind !== "desktop_relay" &&
      store.appPrefs.ai.provider_kind !== "agy_cli" &&
      store.appPrefs.ai.provider_kind !== "claude_code" &&
      store.appPrefs.ai.provider_kind !== "custom_cli",
  );
</script>

<svelte:window
  onkeydown={(e) => {
    if (store.onboardingOpen && e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      handleWizardBack();
    }
  }}
/>

{#if store.onboardingOpen}
  <div class="wiz-backdrop" role="dialog" aria-modal="true" aria-label={isEn() ? "TickLite Setup Wizard" : "Мастер настройки TickLite"}>
    <div class="wiz-card hairline-panel">
      <header class="wiz-head">
        <div class="wiz-head-left">
          <span class="wiz-logo">
            <Icon name="check" size={18} strokeWidth={2.8} color="var(--btn-primary-fg)" />
          </span>
          <div>
            <h2>{stepTitle(step)}</h2>
            <div class="wiz-step-meta tabular">
              {isEn() ? `Step ${step + 1} of ${TOTAL_STEPS}` : `Шаг ${step + 1} из ${TOTAL_STEPS}`}
            </div>
          </div>
        </div>
        <button type="button" class="wiz-skip" onclick={() => void skipWizard()}>
          {isEn() ? "Skip" : "Пропустить"}
        </button>
      </header>

      <div class="wiz-progress" role="tablist" aria-label={isEn() ? "Setup steps" : "Шаги настройки"}>
        {#each Array.from({ length: TOTAL_STEPS }) as _, i}
          <button
            type="button"
            role="tab"
            aria-selected={i === step}
            aria-label={`${i + 1}. ${stepTitle(i)}`}
            title={stepTitle(i)}
            class="wiz-dot"
            class:done={i < step}
            class:active={i === step}
            onclick={() => goToStep(i)}
          ></button>
        {/each}
      </div>

      <div class="wiz-body" bind:this={wizBodyEl}>
        {#if step === 0}
          <div class="wiz-entry-lang" role="group" aria-label="Language / Язык">
            <span class="wiz-entry-lang-lbl">Language / Язык</span>
            <div class="wiz-lang-cards">
              <button
                type="button"
                class="wiz-lang-card"
                class:active={store.appPrefs.language === "ru"}
                onclick={() => void store.saveAppPrefs({ language: "ru" })}
              >
                <span class="wiz-lang-code">RU</span>
                <strong>Русский</strong>
              </button>
              <button
                type="button"
                class="wiz-lang-card"
                class:active={store.appPrefs.language === "en"}
                onclick={() => void store.saveAppPrefs({ language: "en" })}
              >
                <span class="wiz-lang-code">EN</span>
                <strong>English</strong>
              </button>
            </div>
          </div>

          <p class="wiz-lead">
            {isEn()
              ? "Fast, private, local-first tasks, notes, calendar, habits, and Pomodoro — synced across your PC and phone."
              : "Быстрый и приватный local-first органайзер задач, заметок, календаря, привычек и Помодоро с синхронизацией ПК ↔ телефон."}
          </p>

          <div class="wiz-section">
            <div class="wiz-lbl">{isEn() ? "Color theme" : "Цветовая тема"}</div>
            <div class="wiz-theme-grid">
              {#each THEME_PRESETS as p (p.id)}
                <button
                  type="button"
                  class="wiz-theme-card"
                  class:active={store.appPrefs.theme === p.id}
                  onclick={() => void store.saveAppPrefs({ theme: p.id, custom_accent: null, custom_background: null, custom_foreground: null })}
                >
                  <div class="wiz-swatches">
                    {#each p.swatches as sw}
                      <span style="background:{sw}"></span>
                    {/each}
                  </div>
                  <strong>{p.name}</strong>
                  <span class="wiz-muted">{p.id === "plum" ? (isEn() ? "Soft plum charcoal" : "Мягкий сливовый") : (isEn() ? "Deep OLED neon" : "Глубокий чёрный неон")}</span>
                </button>
              {/each}
            </div>
          </div>

        {:else if step === 1}
          <p class="wiz-lead">
            {platform.caps.is_desktop
              ? (isEn()
                  ? "Sign in to your VPS account for multi-device sync, pair your phone via QR, or continue purely local-first."
                  : "Войдите в аккаунт VPS для синхронизации между устройствами, привяжите телефон по QR или работайте локально.")
              : (isEn()
                  ? "Connect to your PC / VPS via QR pairing URI, sign in with username & password, or start local-first offline."
                  : "Подключитесь к ПК / VPS по QR-коду (URI), войдите по логину и паролю или начните полностью локально.")}
          </p>
          <div class="wiz-box">
            {#if store.syncConfigured}
              <div class="wiz-row">
                <span>{isEn() ? "Connected account" : "Активный аккаунт"}</span>
                <span class="wiz-badge ok">
                  {syncAccountLabel ? `@${syncAccountLabel}` : (isEn() ? "Paired" : "Привязано")}
                </span>
              </div>
            {/if}
            <div class="wiz-pill-row">
              {#if !platform.caps.is_desktop}
                <button type="button" class="wiz-pill sm" class:active={syncAuthTab === "qr"} onclick={() => (syncAuthTab = "qr")}>
                  QR / URI
                </button>
              {/if}
              <button type="button" class="wiz-pill sm" class:active={syncAuthTab === "login"} onclick={() => (syncAuthTab = "login")}>
                {isEn() ? "Sign in" : "Вход по логину"}
              </button>
              {#if platform.caps.is_desktop}
                <button type="button" class="wiz-pill sm" class:active={syncAuthTab === "qr"} onclick={() => { syncAuthTab = "qr"; void loadDesktopQrIfConfigured(); }}>
                  {isEn() ? "Phone QR" : "QR для телефона"}
                </button>
              {/if}
              <button type="button" class="wiz-pill sm" class:active={syncAuthTab === "token"} onclick={() => (syncAuthTab = "token")}>
                {isEn() ? "Token" : "Токен"}
              </button>
              <button type="button" class="wiz-pill sm" class:active={syncAuthTab === "local"} onclick={() => (syncAuthTab = "local")}>
                {isEn() ? "Local-First" : "Локально"}
              </button>
            </div>

            {#if syncAuthTab === "login"}
              <form class="wiz-form" onsubmit={loginAccountAndSync}>
                <label class="wiz-field">
                  <span>VPS Sync URL</span>
                  <input type="text" class="wiz-input" bind:value={syncUrlDraft} placeholder="https://ticklite.example.com" />
                </label>
                <label class="wiz-field">
                  <span>{isEn() ? "Username" : "Логин"}</span>
                  <input type="text" class="wiz-input" bind:value={syncUsernameDraft} placeholder="owner" autocomplete="username" />
                </label>
                <label class="wiz-field">
                  <span>{isEn() ? "Password" : "Пароль"}</span>
                  <input type="password" class="wiz-input" bind:value={syncPasswordDraft} placeholder="••••••••" autocomplete="current-password" />
                </label>
                <div class="wiz-btn-row">
                  <button type="submit" class="wiz-btn primary" disabled={syncBusy}>
                    {syncBusy ? "..." : (isEn() ? "Sign in & Sync" : "Войти и синхронизировать")}
                  </button>
                </div>
              </form>
            {:else if syncAuthTab === "qr"}
              {#if platform.caps.is_desktop}
                {#if qrSvg}
                  <div class="wiz-qr-wrap">
                    <div class="wiz-qr-box">{@html qrSvg}</div>
                    <div class="wiz-muted">{isEn() ? "Scan or copy URI on your phone" : "Отсканируйте или вставьте URI на телефоне"}</div>
                  </div>
                  <div class="wiz-btn-row">
                    <button type="button" class="wiz-btn" onclick={() => void copyPairUri()}>
                      {isEn() ? "Copy pairing URI" : "Копировать URI привязки"}
                    </button>
                  </div>
                {:else}
                  <div class="wiz-muted">
                    {isEn()
                      ? "Sign in first to generate a pairing QR code for your phone."
                      : "Сначала войдите в аккаунт или сохраните токен — после этого появится QR для привязки телефона."}
                  </div>
                {/if}
              {:else}
                <div class="wiz-form">
                  <div class="wiz-btn-row">
                    <button type="button" class="wiz-btn primary" disabled={syncBusy} onclick={launchNativeQrScanner}>
                      <Icon name="camera" size={14} />
                      <span>{isEn() ? "Scan QR with camera" : "Сканировать QR камерой"}</span>
                    </button>
                    {#if store.syncConfigured}
                      <button type="button" class="wiz-btn" onclick={() => void toggleMobileShareQr()}>
                        {showMobileQr
                          ? (isEn() ? "Hide QR" : "Скрыть QR")
                          : (isEn() ? "Show QR for another device" : "Показать QR для другого устройства")}
                      </button>
                    {/if}
                  </div>
                  {#if showMobileQr && qrSvg}
                    <div class="wiz-qr-wrap">
                      <div class="wiz-qr-box">{@html qrSvg}</div>
                      <div class="wiz-muted">{isEn() ? "Scan this code from your other device" : "Отсканируйте этот код на другом устройстве"}</div>
                    </div>
                  {/if}
                  <form class="wiz-form" onsubmit={applyPairCode}>
                    <div class="wiz-muted">{isEn() ? "Or paste the pairing URI manually:" : "Или вставьте URI привязки вручную:"}</div>
                    <input type="text" class="wiz-input" bind:value={pairDraft} placeholder="ticklite://pair?e=...&t=..." />
                    <div class="wiz-btn-row">
                      <button type="submit" class="wiz-btn" disabled={syncBusy || !pairDraft.trim()}>
                        {syncBusy ? "..." : (isEn() ? "Pair & Pull Database" : "Привязать и загрузить базу")}
                      </button>
                    </div>
                  </form>
                </div>
              {/if}
            {:else if syncAuthTab === "token"}
              <form class="wiz-form" onsubmit={saveAndTestSync}>
                <label class="wiz-field">
                  <span>VPS Sync URL</span>
                  <input type="text" class="wiz-input" bind:value={syncUrlDraft} placeholder="https://ticklite.example.com" />
                </label>
                <label class="wiz-field">
                  <span>Bearer Token</span>
                  <input type="password" class="wiz-input" bind:value={syncTokenDraft} placeholder={store.syncHasToken ? (isEn() ? "Saved (leave empty to keep)" : "Сохранён (оставьте пустым)") : "token..."} />
                </label>
                <div class="wiz-btn-row">
                  <button type="submit" class="wiz-btn primary" disabled={syncBusy}>
                    {syncBusy ? "..." : (isEn() ? "Save & Sync" : "Сохранить и проверить")}
                  </button>
                  {#if store.syncConfigured}
                    <button type="button" class="wiz-btn" disabled={store.syncing} onclick={() => void store.runSyncNow(true)}>
                      {isEn() ? "Sync now" : "Синхронизировать"}
                    </button>
                  {/if}
                </div>
              </form>
            {:else}
              <div class="wiz-local-box">
                <span class="wiz-badge ok">{isEn() ? "Local-First Ready" : "Локальный режим активен"}</span>
                <div class="wiz-muted">
                  {isEn()
                    ? "All tasks, notes, habits, and Pomodoro logs stay privately on this device. You can connect a VPS server anytime in Settings → Integrations."
                    : "Все задачи, заметки, привычки и Помодоро хранятся локально на этом устройстве. VPS можно подключить позже в Настройках → Интеграции."}
                </div>
              </div>
            {/if}

            {#if syncOkMsg}<div class="wiz-ok">{syncOkMsg}</div>{/if}
            {#if syncErr}
              <div class="wiz-err">
                <span>{syncErr}</span>
                {#if store.syncConfigured}
                  <button type="button" class="wiz-btn sm" disabled={syncBusy} onclick={() => void store.runSyncNow(true)}>
                    {isEn() ? "Retry" : "Повторить"}
                  </button>
                {/if}
              </div>
            {/if}
          </div>

        {:else if step === 2 && platform.caps.is_desktop}
          <p class="wiz-lead">
            {isEn()
              ? "Migrate from TickTick Desktop, import backup.csv or Portable Vault, or start clean."
              : "Перенесите базу из TickTick Desktop, импортируйте backup.csv / Portable Vault или начните с чистого листа."}
          </p>
          <div class="wiz-box">
            <div class="wiz-box-title">{isEn() ? "TickTick Desktop (TickTick.db) / CSV" : "TickTick Desktop (TickTick.db) / CSV"}</div>
            <div class="wiz-muted">
              {isEn()
                ? "Imports lists, colors, folders, tag hierarchy, tasks, checklists, attachments, habits, Pomodoro logs, and templates."
                : "Переносит списки, цвета, папки, метки, задачи, чек-листы, вложения, привычки, Помодоро и шаблоны."}
            </div>
            <input
              type="text"
              class="wiz-input"
              bind:value={detectedDbPath}
              placeholder="%APPDATA%\Tick_Tick\TickTick.db"
            />
            <div class="wiz-btn-row">
              <button type="button" class="wiz-btn primary" disabled={importBusy} onclick={() => void runDesktopDbImport()}>
                {importBusy ? (isEn() ? "Importing..." : "Импорт...") : (isEn() ? "Import TickTick.db" : "Импортировать TickTick.db")}
              </button>
              <button type="button" class="wiz-btn" disabled={importBusy} onclick={() => void browseAndImportDb()}>
                {isEn() ? "Choose file..." : "Выбрать файл..."}
              </button>
              <button type="button" class="wiz-btn" disabled={csvBusy} onclick={() => void browseAndImportCsv()}>
                {csvBusy ? "..." : "backup.csv"}
              </button>
            </div>
          </div>

          <div class="wiz-box">
            <div class="wiz-box-title">{isEn() ? "Portable Vault (.ndjson)" : "Portable Vault (.ndjson)"}</div>
            <div class="wiz-btn-row">
              <input
                type="text"
                class="wiz-input"
                style="flex:1;min-width:180px"
                bind:value={vaultNdjsonPath}
                placeholder="entities.ndjson"
              />
              <button type="button" class="wiz-btn" disabled={vaultBusy} onclick={() => void browseAndImportVault()}>
                {vaultBusy ? "..." : (isEn() ? "Browse Vault..." : "Выбрать Vault...")}
              </button>
            </div>
            {#if store.syncConfigured}
              <button type="button" class="wiz-btn primary" disabled={snapshotBusy} onclick={() => void pushSnapshotNow()}>
                {snapshotBusy ? (isEn() ? "Uploading..." : "Отправка...") : (isEn() ? "Push snapshot to VPS" : "Отправить снимок на VPS")}
              </button>
            {/if}
            {#if importResult}
              <div class="wiz-ok tabular">
                {isEn() ? "Imported" : "Импортировано"}: {importResult.lists} {isEn() ? "lists" : "списков"}, {importResult.tags} {isEn() ? "tags" : "меток"}, {importResult.open_items} {isEn() ? "open" : "откр."}, {importResult.completed_items} {isEn() ? "archived" : "архив"}, {importResult.habits} {isEn() ? "habits" : "привычек"} ({importResult.elapsed_ms} ms).
              </div>
            {/if}
            {#if vaultMsg}<div class="wiz-ok">{vaultMsg}</div>{/if}
            {#if snapshotMsg}<div class="wiz-ok">{snapshotMsg}</div>{/if}
            {#if importErr}<div class="wiz-err">{importErr}</div>{/if}
          </div>

        {:else if (step === 3 && platform.caps.is_desktop) || (step === 2 && !platform.caps.is_desktop)}
          <p class="wiz-lead">
            {isEn()
              ? "Proposal-First AI previews every edit as a reversible diff before changing tasks or habits."
              : "Proposal-First AI показывает каждую правку как обратимый Diff до изменения задач или привычек."}
          </p>
          <div class="wiz-box">
            <div class="wiz-pill-row">
              {#if platform.caps.is_desktop}
                <button type="button" class="wiz-pill sm" class:active={store.appPrefs.enabled_modules.ai_agent && store.appPrefs.ai.provider_kind === "agy_cli"} onclick={() => void selectAiMode("agy_cli")}>
                  Antigravity CLI
                </button>
                <button type="button" class="wiz-pill sm" class:active={store.appPrefs.enabled_modules.ai_agent && store.appPrefs.ai.provider_kind === "claude_code"} onclick={() => void selectAiMode("claude_code")}>
                  Claude Code
                </button>
                <button type="button" class="wiz-pill sm" class:active={isAiHttpProvider} onclick={() => void selectAiMode("openai_compat")}>
                  HTTP API
                </button>
                <button type="button" class="wiz-pill sm" class:active={!store.appPrefs.enabled_modules.ai_agent} onclick={() => void selectAiMode("off")}>
                  {isEn() ? "Off" : "Выкл."}
                </button>
              {:else}
                <button type="button" class="wiz-pill sm" class:active={store.appPrefs.enabled_modules.ai_agent && store.appPrefs.ai.provider_kind === "desktop_relay"} onclick={() => void selectAiMode("desktop_relay")}>
                  {isEn() ? "PC Relay (VPS)" : "ПК-релей (VPS)"}
                </button>
                <button type="button" class="wiz-pill sm" class:active={isAiHttpProvider} onclick={() => void selectAiMode("openai_compat")}>
                  HTTP API (24/7)
                </button>
                <button type="button" class="wiz-pill sm" class:active={!store.appPrefs.enabled_modules.ai_agent} onclick={() => void selectAiMode("off")}>
                  {isEn() ? "Off" : "Выкл."}
                </button>
              {/if}
            </div>

            {#if !store.appPrefs.enabled_modules.ai_agent}
              <div class="wiz-muted">
                {isEn()
                  ? "AI panel is disabled. You can enable it anytime in Settings → AI / Modules."
                  : "Панель ИИ отключена. Включить можно в любой момент в Настройках → Модули / AI."}
              </div>
            {:else if platform.caps.is_desktop && !isAiHttpProvider}
              <div class="wiz-row">
                <span>Antigravity CLI (agy)</span>
                <span class="wiz-badge" class:ok={Boolean(aiDisc?.agy_detected)}>
                  {aiDisc?.agy_detected ? (isEn() ? "Detected" : "Найден") : (isEn() ? "Not found" : "Не найден")}
                </span>
              </div>
              <div class="wiz-row">
                <span>Claude Code CLI</span>
                <span class="wiz-badge" class:ok={Boolean(aiDisc?.claude_detected)}>
                  {aiDisc?.claude_detected ? (isEn() ? "Detected" : "Найден") : (isEn() ? "Optional" : "Опционально")}
                </span>
              </div>
              <label class="wiz-toggle">
                <span>
                  <strong>{isEn() ? "Remote AI Relay for phone" : "Удалённый AI-релей для телефона"}</strong>
                  <small>{isEn() ? "Keep PC awake and running to serve mobile CLI requests." : "Держит ПК готовым принимать CLI-запросы с телефона."}</small>
                </span>
                <input
                  type="checkbox"
                  checked={store.appPrefs.ai.remote_relay_enabled !== false}
                  onchange={(e) => void store.saveAppPrefs({ ai: { ...store.appPrefs.ai, remote_relay_enabled: (e.currentTarget as HTMLInputElement).checked } })}
                />
              </label>
              <div class="wiz-btn-row">
                <button type="button" class="wiz-btn" disabled={checkingCli} onclick={() => void checkCli()}>
                  {#if checkingCli}<span class="wiz-spin" aria-hidden="true"></span>{/if}
                  <span>{checkingCli ? (isEn() ? "Checking..." : "Проверка...") : (isEn() ? "Check CLI" : "Проверить CLI")}</span>
                </button>
                {#if aiDisc?.agy_detected}
                  <button type="button" class="wiz-btn" onclick={() => void registerAgyMcp()}>
                    {isEn() ? "Register MCP (agy)" : "Подключить MCP к agy"}
                  </button>
                {/if}
                {#if aiDisc?.claude_detected}
                  <button type="button" class="wiz-btn" onclick={() => void registerClaudeMcp()}>
                    {isEn() ? "Register MCP (Claude)" : "Подключить MCP к Claude"}
                  </button>
                {/if}
              </div>
              {#if mcpMsg}<div class="wiz-muted">{mcpMsg}</div>{/if}
            {:else if !platform.caps.is_desktop && store.appPrefs.ai.provider_kind === "desktop_relay"}
              <div class="wiz-row">
                <span>{isEn() ? "PC Relay via VPS" : "ПК-релей через VPS"}</span>
                <span class="wiz-badge" class:ok={Boolean(workerStatus?.online)}>
                  {workerStatus?.online ? `● ${workerStatus.device_name || "PC"}` : (isEn() ? "PC offline" : "ПК оффлайн")}
                </span>
              </div>
              <div class="wiz-muted">
                {isEn()
                  ? "Runs CLI on your paired PC while it is awake on the same VPS account. Switch to HTTP API for 24/7 offline access."
                  : "Запускает CLI на вашем ПК, пока он включён в том же аккаунте VPS. Для работы 24/7 без ПК выберите HTTP API."}
              </div>
              <div class="wiz-btn-row">
                <button type="button" class="wiz-btn" disabled={checkingWorker} onclick={() => void checkPcWorker()}>
                  {#if checkingWorker}<span class="wiz-spin" aria-hidden="true"></span>{/if}
                  <span>{checkingWorker ? (isEn() ? "Checking..." : "Проверка...") : (isEn() ? "Check PC" : "Проверить ПК")}</span>
                </button>
              </div>
            {:else}
              <label class="wiz-field">
                <span>{isEn() ? "API Provider" : "Провайдер API"}</span>
                <select
                  class="wiz-input"
                  value={store.appPrefs.ai.provider_kind}
                  onchange={(e) => void store.saveAppPrefs({ ai: { ...store.appPrefs.ai, provider_kind: (e.currentTarget as HTMLSelectElement).value as AiProviderKind } })}
                >
                  <option value="openai_compat">OpenAI / Compatible API</option>
                  <option value="anthropic">Anthropic Claude API</option>
                  <option value="gemini">Google Gemini API</option>
                  <option value="ollama">Ollama (HTTP)</option>
                </select>
              </label>
              <label class="wiz-field">
                <span>API Base URL</span>
                <input
                  type="text"
                  class="wiz-input"
                  bind:value={apiBaseDraft}
                  placeholder="https://api.openai.com/v1"
                  oninput={scheduleSaveAiDrafts}
                />
              </label>
              <label class="wiz-field">
                <span>API Key</span>
                <input
                  type="password"
                  class="wiz-input"
                  bind:value={apiKeyDraft}
                  placeholder="sk-..."
                  oninput={scheduleSaveAiDrafts}
                />
              </label>
              <label class="wiz-field">
                <span>{isEn() ? "Model" : "Модель"}</span>
                <select
                  class="wiz-input"
                  value={store.appPrefs.ai.model_id}
                  onchange={(e) => void store.saveAppPrefs({ ai: { ...store.appPrefs.ai, model_id: (e.currentTarget as HTMLSelectElement).value } })}
                >
                  {#if aiDisc?.models?.length}
                    {#each aiDisc.models as m (m.id)}
                      <option value={m.id}>{m.label}</option>
                    {/each}
                  {:else}
                    <option value={store.appPrefs.ai.model_id || "gpt-4o-mini"}>{store.appPrefs.ai.model_id || "gpt-4o-mini"}</option>
                  {/if}
                </select>
              </label>
              <div class="wiz-btn-row">
                <button type="button" class="wiz-btn primary" disabled={apiTesting} onclick={() => void testHttpApi()}>
                  {#if apiTesting}<span class="wiz-spin" aria-hidden="true"></span>{/if}
                  <span>{apiTesting ? (isEn() ? "Testing..." : "Проверка...") : (isEn() ? "Test & Load Models" : "Проверить и загрузить модели")}</span>
                </button>
              </div>
              {#if apiTestMsg}
                <div class={apiTestMsg.ok ? "wiz-ok" : "wiz-err"}>{apiTestMsg.text}</div>
              {/if}
            {/if}
          </div>

        {:else if step === 3 && !platform.caps.is_desktop}
          <div class="wiz-box">
            <div class="wiz-row">
              <span>{isEn() ? "Notifications" : "Уведомления и напоминания"}</span>
              <button type="button" class="wiz-btn" onclick={() => void testNotif()}>
                {isEn() ? "Send test" : "Тест"}
              </button>
            </div>
            <div class="wiz-perm-row">
              <span class="wiz-badge" class:ok={androidPerms?.notificationsEnabled} class:warn={androidPerms !== null && !androidPerms.notificationsEnabled}>
                {isEn() ? "Notifications" : "Уведомления"}: {androidPerms === null ? "—" : (androidPerms.notificationsEnabled ? (isEn() ? "ON" : "ВКЛ") : (isEn() ? "OFF" : "ВЫКЛ"))}
              </span>
              <span class="wiz-badge" class:ok={androidPerms?.canExactAlarm} class:warn={androidPerms !== null && !androidPerms.canExactAlarm}>
                {isEn() ? "Exact alarms" : "Точные будильники"}: {androidPerms === null ? "—" : (androidPerms.canExactAlarm ? "OK" : (isEn() ? "Check" : "Проверить"))}
              </span>
              <span class="wiz-badge" class:ok={androidPerms?.ignoringBattery} class:warn={androidPerms !== null && !androidPerms.ignoringBattery}>
                {isEn() ? "Battery" : "Батарея"}: {androidPerms === null ? "—" : (androidPerms.ignoringBattery ? (isEn() ? "Unrestricted" : "Свободно") : (isEn() ? "Restricted" : "Ограничено"))}
              </span>
            </div>
            <div class="wiz-btn-row">
              <button type="button" class="wiz-btn" onclick={() => getBridge()?.openNotificationChannelSettings?.()}>
                <Icon name="bell" size={14} />
                <span>{isEn() ? "Notification channel sound" : "Звук канала уведомлений"}</span>
              </button>
            </div>
            {#if notifResult}<div class="wiz-muted">{notifResult}</div>{/if}
          </div>

          <div class="wiz-box">
            <label class="wiz-toggle">
              <span>
                <strong>
                  {isEn() ? "Quick Ball (overlay +)" : "Быстрый мяч (+ поверх окон)"}
                  {#if quickBallRunning !== null}
                    <em class="wiz-inline-state"> · {quickBallRunning ? (isEn() ? "active" : "активен") : (isEn() ? "stopped" : "выкл")}</em>
                  {/if}
                </strong>
                <small>{isEn() ? "Floating shortcut over other apps." : "Плавающая кнопка добавления поверх приложений."}</small>
              </span>
              <input type="checkbox" checked={Boolean(store.appPrefs.mobile_quick_ball)} onchange={(e) => toggleQuickBall((e.currentTarget as HTMLInputElement).checked)} />
            </label>
            <label class="wiz-toggle">
              <span>
                <strong>{isEn() ? "Bottom nav labels" : "Подписи в нижней панели"}</strong>
                <small>{isEn() ? "Disable for clean enlarged icons." : "Отключите для крупных иконок без текста."}</small>
              </span>
              <input
                type="checkbox"
                checked={store.appPrefs.mobile_bottom_nav_labels !== false}
                onchange={(e) => void store.saveAppPrefs({ mobile_bottom_nav_labels: (e.currentTarget as HTMLInputElement).checked })}
              />
            </label>
            <label class="wiz-toggle">
              <span>
                <strong>{isEn() ? "Text selection action" : "Меню выделения текста"}</strong>
                <small>{isEn() ? "Add tasks directly from selected text." : "Создавать задачи из выделенного текста Android."}</small>
              </span>
              <input type="checkbox" checked={store.appPrefs.mobile_process_text !== false} onchange={(e) => void store.saveAppPrefs({ mobile_process_text: (e.currentTarget as HTMLInputElement).checked })} />
            </label>
          </div>

        {:else}
          <div class="wiz-box">
            <div class="wiz-box-title">{isEn() ? "Readiness checklist" : "Чек-лист готовности"}</div>
            <div class="wiz-summary-row">
              <span>✓ {isEn() ? "Language & theme" : "Язык и тема"}</span>
              <span class="wiz-sum-right">
                <strong>{store.appPrefs.language.toUpperCase()} · {store.appPrefs.theme === "plum" ? "Plum" : "Antigravity Neon"}</strong>
                <button type="button" class="wiz-jump" onclick={() => goToStep(0)}>{isEn() ? "Edit" : "Изм."}</button>
              </span>
            </div>
            <div class="wiz-summary-row">
              <span>
                <span class="wiz-dot-ok" aria-hidden="true">●</span>
                {isEn() ? "Storage & Sync" : "Хранилище и синк"}
              </span>
              <span class="wiz-sum-right">
                <strong>
                  {store.syncConfigured
                    ? (syncAccountLabel ? `@${syncAccountLabel}` : (isEn() ? "VPS Connected" : "VPS подключён"))
                    : (isEn() ? "Local-First" : "Локальный режим")}
                </strong>
                <button type="button" class="wiz-jump" onclick={() => goToStep(1)}>{isEn() ? "Configure" : "Настр."}</button>
              </span>
            </div>
            {#if platform.caps.is_desktop}
              <div class="wiz-summary-row">
                <span>{(store.sidebar?.all_open ?? 0) > 0 || importResult ? "✓" : "—"} {isEn() ? "Tasks & habits" : "Задачи и привычки"}</span>
                <span class="wiz-sum-right">
                  <strong class="tabular">{store.sidebar?.all_open ?? 0} / {store.habits.length}</strong>
                  <button type="button" class="wiz-jump" onclick={() => goToStep(2)}>{isEn() ? "Import" : "Импорт"}</button>
                </span>
              </div>
              <div class="wiz-summary-row">
                <span>{store.appPrefs.enabled_modules.ai_agent ? "✓" : "—"} {isEn() ? "AI Assistant" : "AI-ассистент"}</span>
                <span class="wiz-sum-right">
                  <strong>{aiProviderLabel()}</strong>
                  <button type="button" class="wiz-jump" onclick={() => goToStep(3)}>{isEn() ? "Configure" : "Настр."}</button>
                </span>
              </div>
            {:else}
              <div class="wiz-summary-row">
                <span>{store.appPrefs.enabled_modules.ai_agent ? "✓" : "—"} {isEn() ? "AI Assistant" : "AI-ассистент"}</span>
                <span class="wiz-sum-right">
                  <strong>{aiProviderLabel()}</strong>
                  <button type="button" class="wiz-jump" onclick={() => goToStep(2)}>{isEn() ? "Configure" : "Настр."}</button>
                </span>
              </div>
              <div class="wiz-summary-row">
                <span>{notifResult || androidPerms?.notificationsEnabled ? "✓" : "—"} {isEn() ? "Notifications" : "Уведомления"}</span>
                <span class="wiz-sum-right">
                  <strong>{notifResult ? (isEn() ? "Tested" : "Проверено") : (androidPerms?.notificationsEnabled ? (isEn() ? "Enabled" : "Включены") : (isEn() ? "Check" : "Проверить"))}</strong>
                  <button type="button" class="wiz-jump" onclick={() => goToStep(3)}>{isEn() ? "Open" : "Откр."}</button>
                </span>
              </div>
            {/if}
          </div>
          <p class="wiz-muted" style="text-align:center;">
            {isEn()
              ? "You can reopen this Setup Wizard anytime from Settings → About."
              : "Вы всегда можете снова открыть этот мастер в Настройках → О приложении."}
          </p>
        {/if}
      </div>

      <footer class="wiz-foot">
        <button type="button" class="wiz-btn" disabled={step === 0} onclick={() => goToStep(step - 1)}>
          {isEn() ? "Back" : "Назад"}
        </button>
        {#if step < TOTAL_STEPS - 1}
          <button type="button" class="wiz-btn primary" onclick={() => goToStep(step + 1)}>
            {isEn() ? "Continue" : "Далее"}
          </button>
        {:else}
          <button type="button" class="wiz-btn primary" onclick={() => void finishWizard()}>
            {isEn() ? "Get Started" : "Начать работу"}
          </button>
        {/if}
      </footer>
    </div>
  </div>
{/if}

<style>
  .wiz-backdrop {
    position: fixed;
    inset: 0;
    z-index: 110;
    background: rgba(4, 4, 6, 0.84);
    backdrop-filter: blur(12px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 16px;
  }
  .wiz-card {
    width: min(680px, 96vw);
    max-height: min(90vh, 760px);
    background: var(--bg-modal);
    border: 1px solid var(--accent-border);
    border-radius: 18px;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    box-shadow: 0 28px 72px rgba(0, 0, 0, 0.72);
  }
  .wiz-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 16px 20px 10px;
  }
  .wiz-head-left {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }
  .wiz-logo {
    width: 34px;
    height: 34px;
    border-radius: 10px;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }
  .wiz-head h2 {
    margin: 0;
    font-size: var(--fs-title);
    font-weight: 700;
    color: var(--ink-primary);
  }
  .wiz-step-meta {
    font-size: var(--fs-xs);
    color: var(--ink-muted);
  }
  .wiz-skip {
    font-size: var(--fs-sm);
    color: var(--ink-secondary);
    padding: 6px 10px;
    border-radius: 8px;
    flex-shrink: 0;
  }
  .wiz-skip:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .wiz-progress {
    display: flex;
    gap: 6px;
    padding: 0 20px 14px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .wiz-dot {
    flex: 1;
    height: 6px;
    padding: 0;
    border-radius: 99px;
    background: var(--bg-interactive);
    cursor: pointer;
    transition: background 0.14s ease, border-color 0.14s ease;
  }
  .wiz-dot:hover {
    background: var(--accent-soft);
  }
  .wiz-dot.done {
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
  }
  .wiz-dot.active {
    background: var(--accent-text);
  }
  .wiz-body {
    flex: 1;
    overflow-y: auto;
    padding: 18px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .wiz-entry-lang {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
    border-radius: 12px;
    background: var(--bg-void);
    border: 1px solid var(--accent-border);
  }
  .wiz-entry-lang-lbl {
    font-size: var(--fs-xs);
    font-weight: 700;
    letter-spacing: 0.45px;
    text-transform: uppercase;
    color: var(--accent-text);
  }
  .wiz-lang-cards {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }
  .wiz-lang-card {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    min-height: 44px;
    padding: 8px 12px;
    border-radius: 10px;
    border: 1px solid var(--border-default);
    background: var(--bg-elevated);
    color: var(--ink-secondary);
    cursor: pointer;
    transition: border-color 0.14s ease, background 0.14s ease, color 0.14s ease;
  }
  .wiz-lang-card:hover {
    color: var(--ink-primary);
    border-color: var(--accent-border);
  }
  .wiz-lang-card.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .wiz-lang-code {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    font-weight: 700;
    padding: 2px 6px;
    border-radius: 5px;
    background: var(--bg-void);
    color: var(--accent-text);
    border: 1px solid var(--border-subtle);
  }
  .wiz-lang-card.active .wiz-lang-code {
    background: var(--btn-primary-bg);
    color: var(--btn-primary-fg);
    border-color: var(--btn-primary-border);
  }
  .wiz-lead {
    margin: 0;
    font-size: var(--fs-base);
    color: var(--ink-secondary);
    line-height: 1.5;
  }
  .wiz-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .wiz-lbl {
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--ink-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .wiz-pill-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }
  .wiz-pill {
    min-height: 38px;
    padding: 6px 16px;
    border-radius: 999px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    color: var(--ink-secondary);
    font-size: var(--fs-base);
    font-weight: 600;
  }
  .wiz-pill.sm {
    min-height: 34px;
    padding: 4px 12px;
    font-size: var(--fs-sm);
  }
  .wiz-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .wiz-theme-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
  }
  .wiz-theme-card {
    padding: 12px;
    border-radius: 12px;
    background: var(--bg-elevated);
    border: 1.5px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
    text-align: left;
  }
  .wiz-theme-card.active {
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .wiz-swatches {
    display: flex;
    gap: 4px;
  }
  .wiz-swatches span {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    border: 1px solid rgba(255, 255, 255, 0.16);
  }
  .wiz-box {
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 14px;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .wiz-form {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .wiz-local-box {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
  }
  .wiz-box-title {
    font-size: var(--fs-md);
    font-weight: 700;
    color: var(--ink-primary);
  }
  .wiz-field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: var(--fs-sm);
    color: var(--ink-secondary);
  }
  .wiz-input {
    width: 100%;
    box-sizing: border-box;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 9px;
    padding: 9px 11px;
    font-size: var(--fs-base);
    color: var(--ink-primary);
  }
  .wiz-btn-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }
  .wiz-btn {
    min-height: 38px;
    padding: 7px 14px;
    border-radius: 9px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-default);
    color: var(--ink-primary);
    font-size: var(--fs-sm);
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
  }
  .wiz-btn.sm {
    min-height: 30px;
    padding: 4px 10px;
    font-size: var(--fs-xs);
  }
  .wiz-btn.primary {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
    color: var(--btn-primary-fg);
  }
  .wiz-btn.primary:hover:not(:disabled) {
    background: var(--btn-primary-hover);
  }
  .wiz-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
  .wiz-spin {
    width: 13px;
    height: 13px;
    border: 2px solid rgba(255, 255, 255, 0.25);
    border-top-color: currentColor;
    border-radius: 50%;
    animation: wizSpin 0.7s linear infinite;
  }
  @keyframes wizSpin {
    to { transform: rotate(360deg); }
  }
  .wiz-row,
  .wiz-summary-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    font-size: var(--fs-base);
  }
  .wiz-summary-row {
    padding: 6px 0;
    border-bottom: 1px solid var(--border-subtle);
  }
  .wiz-summary-row:last-child {
    border-bottom: none;
  }
  .wiz-dot-ok {
    color: var(--ok);
    margin-right: 4px;
  }
  .wiz-perm-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .wiz-badge {
    font-size: var(--fs-xs);
    padding: 3px 9px;
    border-radius: 99px;
    background: var(--bg-interactive);
    color: var(--ink-secondary);
  }
  .wiz-badge.ok {
    background: rgba(34, 197, 94, 0.16);
    color: var(--ok);
  }
  .wiz-badge.warn {
    background: rgba(229, 169, 76, 0.16);
    color: var(--warn);
  }
  .wiz-toggle {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: var(--fs-base);
  }
  .wiz-toggle span {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .wiz-toggle small {
    color: var(--ink-muted);
    font-size: var(--fs-xs);
  }
  .wiz-inline-state {
    font-style: normal;
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--ink-muted);
  }
  .wiz-toggle input[type="checkbox"] {
    width: 18px;
    height: 18px;
    accent-color: var(--btn-primary-bg);
    flex-shrink: 0;
  }
  .wiz-muted {
    font-size: var(--fs-sm);
    color: var(--ink-muted);
    line-height: 1.45;
  }
  .wiz-ok {
    font-size: var(--fs-sm);
    color: var(--ok);
  }
  .wiz-err {
    font-size: var(--fs-sm);
    color: var(--danger);
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .wiz-qr-wrap {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 8px;
  }
  .wiz-qr-box {
    width: 168px;
    height: 168px;
    background: #ffffff;
    padding: 8px;
    border-radius: 10px;
    line-height: 0;
    box-sizing: border-box;
    flex-shrink: 0;
  }
  .wiz-qr-box :global(svg) {
    width: 100%;
    height: 100%;
    display: block;
  }
  .wiz-sum-right {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  .wiz-jump {
    font-size: var(--fs-xs);
    padding: 2px 8px;
    border-radius: 99px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
  }
  .wiz-foot {
    display: flex;
    justify-content: space-between;
    gap: 10px;
    padding: 14px 20px calc(16px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-void);
  }
  :global(html.is-mobile-ui) .wiz-backdrop {
    padding: 0;
  }
  :global(html.is-mobile-ui) .wiz-card {
    width: 100%;
    height: 100%;
    max-height: 100%;
    border-radius: 0;
    border: none;
    padding-top: var(--mobile-safe-top, env(safe-area-inset-top, 0px));
  }
  :global(html.is-mobile-ui) .wiz-head h2 {
    font-size: var(--fs-title-mobile);
  }
  :global(html.is-mobile-ui) .wiz-btn,
  :global(html.is-mobile-ui) .wiz-pill {
    min-height: 44px;
  }
  :global(html.is-mobile-ui) .wiz-theme-grid {
    grid-template-columns: 1fr;
  }
</style>
