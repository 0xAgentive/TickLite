<script lang="ts">
  import { open as openFileDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
  import {
    api,
    defaultAppPrefs,
    type AppPrefsDto,
    type CloudShareDto,
    type IntegrationConnectionDto,
    type IntegrationProvider,
    type ObsidianSyncPrefsDto,
    type ObsidianSyncReportDto,
    type SettingsImportReportDto,
    type SyncConfigDto,
    type VpsBlobQuotaDto,
  } from "../../api";
  import { isEn, localeCode, t } from "../../i18n.svelte";
  import { platform } from "../../platform.svelte";
  import { renderQrSvg } from "../../qrSvg";
  import { store } from "../../store.svelte";

  interface TickLiteAndroidBridge {
    shareTextContent?: (title: string, text: string) => void;
    scanQrCode?: () => boolean;
  }

  interface Props {
    highlightedSettingId: string | null;
    syncCfg: SyncConfigDto | null;
    syncEndpoint: string;
    syncAccountMe: { username: string; label: string; tenant_id: string } | null;
    vpsQuota: VpsBlobQuotaDto | null;
    cloudShares: CloudShareDto[];
    integrations: IntegrationConnectionDto[];
    ticktickDbPath: string;
    onSyncEndpointChange: (v: string) => void;
    onSyncConfigChanged: (cfg: SyncConfigDto | null) => void;
    onSyncAccountMeChange: (me: { username: string; label: string; tenant_id: string } | null) => void;
    onRefreshVpsExtras: () => Promise<void>;
    onRefreshIntegrations: () => Promise<void>;
    onReloadSettingsData: () => Promise<void>;
    onBusyMsg: (msg: string | null) => void;
    onBusyErr: (err: string | null) => void;
  }

  let {
    highlightedSettingId,
    syncCfg,
    syncEndpoint,
    syncAccountMe,
    vpsQuota,
    cloudShares,
    integrations,
    ticktickDbPath = $bindable(""),
    onSyncEndpointChange,
    onSyncConfigChanged,
    onSyncAccountMeChange,
    onRefreshVpsExtras,
    onRefreshIntegrations,
    onReloadSettingsData,
    onBusyMsg,
    onBusyErr,
  }: Props = $props();

  let syncToken = $state("");
  let syncUsername = $state("");
  let syncPassword = $state("");
  let syncLoggingIn = $state(false);
  let qrOpen = $state(false);
  let qrUri = $state("");
  let qrSvgMarkup = $state("");
  let pairInputOpen = $state(false);
  let pairInputDraft = $state("");
  let pairErr = $state<string | null>(null);

  let editProvider = $state<IntegrationProvider | null>(null);
  let intLabel = $state("");
  let intMode = $state<"ics" | "oauth">("ics");
  let intIcsUrl = $state("");
  let intClientId = $state("");
  let intClientSecret = $state("");
  let intSyncList = $state("");
  let intTagsStr = $state("");
  let intGmailLabel = $state("STARRED");

  let obsidianSyncing = $state(false);
  let obsidianSyncReport = $state<ObsidianSyncReportDto | null>(null);

  let csvImportPath = $state("");
  let csvMergePreserveRich = $state(true);
  let focusJsonPath = $state("");
  let lastImportHadData = $state(false);
  let pushingSnapshot = $state(false);

  let ndjsonPath = $state("");
  let exportNdjsonPath = $state("");
  let exportVaultDir = $state("");

  let includeSecretsExport = $state(false);
  let applySecretsImport = $state(false);
  let importBundleRaw = $state("");
  let importPreview = $state<SettingsImportReportDto | null>(null);
  let importReport = $state<SettingsImportReportDto | null>(null);

  let integrationDefs = $derived<{
    provider: IntegrationProvider;
    title: string;
    desc: string;
    supportsIcs: boolean;
    supportsOAuth: boolean;
  }[]>([
    {
      provider: "google_calendar",
      title: isEn() ? "Google Calendar" : "Google Календарь",
      desc: platform.caps.is_mobile
        ? (isEn() ? "Import events via private .ics URL or OAuth2 sign-in." : "Импорт событий по приватной .ics ссылке или через OAuth2.")
        : (isEn() ? "Import events via private .ics URL or OAuth2 PKCE (127.0.0.1 loopback)." : "Импорт событий по приватной .ics ссылке или через OAuth2 PKCE (127.0.0.1 loopback)."),
      supportsIcs: true,
      supportsOAuth: true,
    },
    {
      provider: "outlook_calendar",
      title: isEn() ? "Outlook Calendar" : "Календарь Outlook",
      desc: isEn()
        ? "Import Outlook events via .ics or directly via Microsoft Graph OAuth2 PKCE."
        : "Импорт событий Outlook по .ics или напрямую через Microsoft Graph OAuth2 PKCE.",
      supportsIcs: true,
      supportsOAuth: true,
    },
    {
      provider: "google_two_way",
      title: isEn() ? "Google Calendar (Two-Way)" : "Google Календарь (двусторонняя)",
      desc: isEn()
        ? "Two-way sync between a selected list and Google Calendar (ProjectBindCalendarModel)."
        : "Двусторонний обмен между выбранным списком и Google Calendar (ProjectBindCalendarModel).",
      supportsIcs: false,
      supportsOAuth: true,
    },
    {
      provider: "gmail",
      title: "Gmail",
      desc: isEn()
        ? "Import starred Gmail messages to Inbox or a selected list (gmail.readonly)."
        : "Импорт отмеченных писем Gmail во «Входящие» или выбранный список (gmail.readonly).",
      supportsIcs: false,
      supportsOAuth: true,
    },
  ]);

  function openIntegrationEditor(provider: IntegrationProvider) {
    const def = integrationDefs.find((d) => d.provider === provider)!;
    editProvider = provider;
    intLabel = def.title;
    intMode = def.supportsIcs ? "ics" : "oauth";
    intIcsUrl = "";
    intClientId = "";
    intClientSecret = "";
    intSyncList = "";
    intTagsStr = "";
    intGmailLabel = "STARRED";
  }

  async function submitIntegration(e: Event) {
    e.preventDefault();
    if (!editProvider) return;
    onBusyErr(null);
    try {
      await api.saveIntegrationConnection({
        provider: editProvider,
        account_label: intLabel.trim() || editProvider,
        mode: intMode,
        ics_url: intMode === "ics" ? intIcsUrl.trim() || null : null,
        client_id: intMode === "oauth" ? intClientId.trim() || null : null,
        client_secret: intMode === "oauth" ? intClientSecret.trim() || null : null,
        sync_list_uid: intSyncList || null,
        default_tags: intTagsStr.split(",").map((s) => s.trim()).filter(Boolean),
        gmail_label: editProvider === "gmail" ? intGmailLabel.trim() || null : null,
        enabled: true,
      });
      editProvider = null;
      await onRefreshIntegrations();
      onBusyMsg(isEn() ? "Integration connection saved" : "Подключение интеграции сохранено");
    } catch (err) {
      onBusyErr(`${err}`);
    }
  }

  async function oauthConnect(connId: string) {
    onBusyErr(null);
    onBusyMsg(
      platform.caps.is_mobile
        ? (isEn() ? "Browser opened for OAuth2 sign-in..." : "Открыт браузер для OAuth2 авторизации...")
        : (isEn()
            ? "Browser opened for OAuth2 sign-in (waiting for 127.0.0.1 callback)..."
            : "Открыт браузер для OAuth2 авторизации (ожидание 127.0.0.1 callback)..."),
    );
    try {
      await api.startIntegrationOAuth(connId);
      await onRefreshIntegrations();
      onBusyMsg(isEn() ? "OAuth2 sign-in completed successfully" : "OAuth2 авторизация успешно завершена");
    } catch (err) {
      onBusyMsg(null);
      onBusyErr(`${isEn() ? "OAuth2 error" : "Ошибка OAuth2"}: ${err}`);
    }
  }

  async function syncIntegration(connId: string) {
    onBusyErr(null);
    onBusyMsg(isEn() ? "Syncing integration..." : "Синхронизация интеграции...");
    try {
      const msg = await api.syncIntegrationNow(connId);
      onBusyMsg(msg);
      await Promise.all([onRefreshIntegrations(), store.refreshSidebar(), store.loadView(store.currentView)]);
    } catch (err) {
      onBusyMsg(null);
      onBusyErr(`${isEn() ? "Integration sync error" : "Ошибка синхронизации интеграции"}: ${err}`);
      await onRefreshIntegrations();
    }
  }

  async function toggleQrPairing() {
    if (qrOpen) {
      qrOpen = false;
      return;
    }
    onBusyErr(null);
    try {
      const uri = await api.getSyncPairingUri();
      qrUri = uri;
      qrSvgMarkup = renderQrSvg(uri, 2);
      qrOpen = true;
    } catch (e) {
      onBusyErr(String(e));
    }
  }

  async function submitPairingCode(e?: Event) {
    e?.preventDefault();
    pairErr = null;
    const res = await store.applyPairingUri(pairInputDraft);
    if (!res.ok) {
      pairErr = res.error ?? t("pairingInvalid");
      return;
    }
    pairInputDraft = "";
    pairInputOpen = false;
    const fresh = await api.getSyncConfig();
    onSyncConfigChanged(fresh);
    onSyncEndpointChange(fresh.endpoint_url || "");
    await onRefreshVpsExtras();
    onBusyMsg(t("pairingSuccess"));
  }

  $effect(() => {
    if (!pairInputOpen) return;
    const w = window as unknown as { __tickliteOnQrScanned?: (raw: string) => void };
    const prev = w.__tickliteOnQrScanned;
    w.__tickliteOnQrScanned = (raw: string) => {
      const clean = (raw || "").trim();
      if (!clean) return;
      pairInputDraft = clean;
      void submitPairingCode();
    };
    return () => {
      if (prev) w.__tickliteOnQrScanned = prev;
      else delete w.__tickliteOnQrScanned;
    };
  });

  function launchCameraQrFromSettings() {
    pairErr = null;
    const br = (window as unknown as { TickLiteAndroid?: TickLiteAndroidBridge }).TickLiteAndroid;
    if (typeof br?.scanQrCode === "function") {
      br.scanQrCode();
      return;
    }
    pairErr = isEn()
      ? "Camera QR scanner is available in the Android APK."
      : "Сканер QR камерой доступен в Android APK.";
  }

  async function loginSyncAccountNow(e?: Event) {
    e?.preventDefault();
    syncLoggingIn = true;
    onBusyErr(null);
    onBusyMsg(null);
    try {
      const url = syncEndpoint.trim();
      const user = syncUsername.trim();
      if (!url || !user || !syncPassword) {
        onBusyErr(isEn() ? "Enter VPS URL, username, and password" : "Укажите URL сервера, логин и пароль");
        return;
      }
      const res = await api.loginSyncAccount(url, user, syncPassword);
      syncPassword = "";
      onSyncAccountMeChange({ username: res.username, label: res.label, tenant_id: res.tenant_id });
      const fresh = await api.getSyncConfig();
      onSyncConfigChanged(fresh);
      await store.refreshSyncStatus();
      await store.runSyncNow(false);
      await onRefreshVpsExtras();
      if (store.lastSyncError) {
        onBusyErr(`${isEn() ? "Signed in, but sync failed" : "Вход выполнен, но синхронизация не удалась"}: ${store.lastSyncError}`);
      } else {
        onBusyMsg(isEn() ? `Signed in as @${res.username}` : `Выполнен вход в аккаунт @${res.username}`);
      }
    } catch (err) {
      onBusyErr(`${isEn() ? "Sign-in failed" : "Ошибка входа"}: ${err}`);
    } finally {
      syncLoggingIn = false;
    }
  }

  async function logoutSyncAccountNow() {
    onBusyErr(null);
    try {
      await api.logoutSyncAccount();
      onSyncAccountMeChange(null);
      syncToken = "";
      const fresh = await api.getSyncConfig();
      onSyncConfigChanged(fresh);
      await store.refreshSyncStatus();
      await onRefreshVpsExtras();
      onBusyMsg(isEn() ? "Signed out of VPS account" : "Вы вышли из аккаунта VPS");
    } catch (e) {
      onBusyErr(`${e}`);
    }
  }

  async function saveAndSync() {
    onBusyErr(null);
    onBusyMsg(isEn() ? "Saving config and running delta sync..." : "Сохранение конфига и дельта-синхронизация...");
    try {
      const saved = await api.saveSyncConfig(syncEndpoint, syncToken);
      onSyncConfigChanged(saved);
      syncToken = "";
      await store.refreshSyncStatus();
      const rep = await api.triggerSyncNow();
      onBusyMsg(
        isEn()
          ? `Sync OK: ↑${rep.pushed_ops} ↓${rep.applied_ops} (seq ${rep.server_seq})`
          : `Синхронизация OK: ↑${rep.pushed_ops} ↓${rep.applied_ops} (seq ${rep.server_seq})`,
      );
      onSyncConfigChanged(await api.getSyncConfig());
      await store.reloadWorkspace();
      store.notifyAndroidNativeState();
      await onRefreshVpsExtras();
    } catch (e) {
      onBusyMsg(null);
      onBusyErr(`${isEn() ? "Sync error" : "Ошибка синхронизации"}: ${e}`);
    }
  }

  async function pushSnapshot() {
    onBusyErr(null);
    onBusyMsg(isEn() ? "Uploading full snapshot to VPS..." : "Отправка полного слепка на VPS...");
    try {
      const saved = await api.saveSyncConfig(syncEndpoint, syncToken);
      onSyncConfigChanged(saved);
      syncToken = "";
      await store.refreshSyncStatus();
      const stats = await api.pushFullSnapshot();
      onBusyMsg(
        isEn()
          ? `Snapshot uploaded to VPS: ${stats.items} items, ${stats.tags} tags, ${(stats.compressed_bytes / 1024).toFixed(1)} KB (seq ${stats.server_seq})`
          : `Слепок загружен на VPS: ${stats.items} задач, ${stats.tags} меток, ${(stats.compressed_bytes / 1024).toFixed(1)} KB (seq ${stats.server_seq})`,
      );
      onSyncConfigChanged(await api.getSyncConfig());
    } catch (e) {
      onBusyMsg(null);
      onBusyErr(`${isEn() ? "Snapshot upload error" : "Ошибка загрузки слепка"}: ${e}`);
    }
  }

  async function pullSnapshot() {
    onBusyErr(null);
    onBusyMsg(isEn() ? "Downloading full snapshot from VPS..." : "Скачивание полного слепка с VPS...");
    try {
      const saved = await api.saveSyncConfig(syncEndpoint, syncToken);
      onSyncConfigChanged(saved);
      syncToken = "";
      await store.refreshSyncStatus();
      const stats = await api.pullFullSnapshot();
      if (!stats) {
        onBusyMsg(isEn() ? "No snapshot saved on the server yet" : "На сервере ещё нет сохранённого слепка");
        return;
      }
      onBusyMsg(
        isEn()
          ? `Snapshot applied: ${stats.items} items, ${stats.habits} habits (seq ${stats.server_seq})`
          : `Слепок применён: ${stats.items} задач, ${stats.habits} привычек (seq ${stats.server_seq})`,
      );
      onSyncConfigChanged(await api.getSyncConfig());
      await store.reloadWorkspace();
      store.notifyAndroidNativeState();
    } catch (e) {
      onBusyMsg(null);
      onBusyErr(`${isEn() ? "Snapshot download error" : "Ошибка скачивания слепка"}: ${e}`);
    }
  }

  async function updateObsidianPrefs(patch: Partial<ObsidianSyncPrefsDto>) {
    const base = store.appPrefs.obsidian ?? defaultAppPrefs().obsidian!;
    await store.saveAppPrefs({
      obsidian: { ...base, ...patch },
    });
  }

  async function browseObsidianVaultDir() {
    const picked = await openFileDialog({
      directory: true,
      multiple: false,
      title: isEn() ? "Select Obsidian Vault folder for TickLite" : "Выберите папку Obsidian Vault для TickLite",
    });
    if (typeof picked === "string" && picked) {
      await updateObsidianPrefs({ vault_dir: picked });
    }
  }

  async function browseDefaultMdDir() {
    const picked = await openFileDialog({
      directory: true,
      multiple: false,
      title: isEn() ? "Default folder for saving .md files" : "Папка по умолчанию для сохранения .md",
    });
    if (typeof picked === "string" && picked) {
      await updateObsidianPrefs({ default_md_export_dir: picked });
    }
  }

  async function runObsidianSyncNow() {
    obsidianSyncing = true;
    onBusyErr(null);
    try {
      const rep = await api.syncObsidianVaultNow();
      obsidianSyncReport = rep;
      await store.refreshAfterMutation(undefined, false, true);
      onBusyMsg(
        isEn()
          ? `Obsidian sync: →Vault ${rep.pushed}, ←from Obsidian ${rep.pulled + rep.created_from_obsidian}, moved ${rep.moved}, removed ${rep.removed}`
          : `Obsidian синк: →Vault ${rep.pushed}, ←из Obsidian ${rep.pulled + rep.created_from_obsidian}, перемещено ${rep.moved}, удалено ${rep.removed}`,
      );
    } catch (e) {
      onBusyErr(`${isEn() ? "Obsidian sync error" : "Ошибка синхронизации с Obsidian"}: ${e}`);
    } finally {
      obsidianSyncing = false;
    }
  }

  async function browseFocusJsonFile() {
    const picked = await openFileDialog({
      multiple: false,
      filters: [{ name: "Focus JSON", extensions: ["json"] }],
    });
    if (typeof picked === "string") focusJsonPath = picked;
  }

  async function runImportFocusJson() {
    if (!focusJsonPath.trim()) {
      onBusyErr(isEn() ? "Specify the path to the focus history JSON file" : "Укажите путь к JSON-файлу истории фокуса");
      return;
    }
    onBusyErr(null);
    onBusyMsg(isEn() ? "Importing Pomodoro history..." : "Импорт истории Помодоро...");
    try {
      const res = await api.importFocusHistoryFile(focusJsonPath.trim());
      await store.refreshFocus();
      onBusyMsg(
        isEn()
          ? `Focus history imported: +${res.imported} sessions (${res.total_minutes_imported} min), skipped duplicates: ${res.skipped_duplicates}`
          : `История фокуса импортирована: +${res.imported} сессий (${res.total_minutes_imported} мин), пропущено дублей: ${res.skipped_duplicates}`,
      );
    } catch (e) {
      onBusyMsg(null);
      onBusyErr(`${isEn() ? "Focus history import error" : "Ошибка импорта истории фокуса"}: ${e}`);
    }
  }

  async function browseCsvFile() {
    const picked = await openFileDialog({
      multiple: false,
      filters: [{ name: "TickTick Backup CSV", extensions: ["csv"] }],
    });
    if (typeof picked === "string") csvImportPath = picked;
  }

  async function browseTickTickDb() {
    const picked = await openFileDialog({
      multiple: false,
      filters: [{ name: "TickTick SQLite DB", extensions: ["db"] }],
    });
    if (typeof picked === "string") ticktickDbPath = picked;
  }

  async function runImportTickTickDb() {
    onBusyErr(null);
    onBusyMsg(
      isEn()
        ? "Importing all layers from local TickTick SQLite DB (TickTick.db)..."
        : "Импорт всех слоёв из TickTick Desktop (TickTick.db)...",
    );
    try {
      const res = await api.importTicktickDesktopDb(ticktickDbPath || null);
      const en = isEn();
      const extras = [
        res.habit_journal ? `${en ? "journal" : "дневник"}: ${res.habit_journal}` : "",
        res.focus_sessions ? `${en ? "focus" : "фокус"}: ${res.focus_sessions}` : "",
        res.task_templates ? `${en ? "templates" : "шаблоны"}: ${res.task_templates}` : "",
        res.custom_filters ? `${en ? "filters" : "фильтры"}: ${res.custom_filters}` : "",
      ].filter(Boolean).join(", ");
      onBusyMsg(
        en
          ? `TickTick.db imported: ${res.open_items} open, ${res.completed_items} archived, ${res.tags} tags, ${res.habits} habits${extras ? ` (${extras})` : ""} in ${res.elapsed_ms} ms`
          : `TickTick.db импортирован: ${res.open_items} открытых, ${res.completed_items} архивных, ${res.tags} меток, ${res.habits} привычек${extras ? ` (${extras})` : ""} за ${res.elapsed_ms} ms`,
      );
      lastImportHadData = true;
      await store.reloadWorkspace();
    } catch (e) {
      onBusyMsg(null);
      onBusyErr(`${isEn() ? "TickTick.db import error" : "Ошибка импорта TickTick.db"}: ${e}`);
    }
  }

  async function runPushSnapshotAfterImport() {
    pushingSnapshot = true;
    onBusyErr(null);
    try {
      const st = await api.pushFullSnapshot();
      onBusyMsg(
        isEn()
          ? `Full database uploaded to VPS: ${st.items} items, ${st.habits} habits, ${st.focus_sessions} sessions (seq ${st.server_seq}).`
          : `Полная база отправлена на VPS: ${st.items} задач, ${st.habits} привычек, ${st.focus_sessions} сессий (seq ${st.server_seq}).`,
      );
      lastImportHadData = false;
    } catch (e) {
      onBusyErr(`${isEn() ? "Failed to push snapshot to VPS" : "Ошибка отправки снимка на VPS"}: ${e}`);
    } finally {
      pushingSnapshot = false;
    }
  }

  async function runImportCsv() {
    if (!csvImportPath.trim()) {
      onBusyErr(isEn() ? "Specify the path to backup.csv" : "Укажите путь к файлу backup.csv");
      return;
    }
    onBusyErr(null);
    onBusyMsg(isEn() ? "Importing official backup.csv..." : "Импорт официального backup.csv...");
    try {
      const res = await api.importTicktickCsv(csvImportPath.trim(), csvMergePreserveRich);
      onBusyMsg(
        isEn()
          ? `CSV imported: +${res.open_items} open, +${res.completed_items} archived, skipped duplicates: ${res.skipped_duplicates ?? 0} (${res.elapsed_ms} ms)`
          : `CSV импортирован: +${res.open_items} откр., +${res.completed_items} вып./отм., пропущено дублей: ${res.skipped_duplicates ?? 0} (${res.elapsed_ms} ms)`,
      );
      await store.reloadWorkspace();
    } catch (e) {
      onBusyMsg(null);
      onBusyErr(`${isEn() ? "CSV import error" : "Ошибка импорта CSV"}: ${e}`);
    }
  }

  async function runImport() {
    onBusyErr(null);
    onBusyMsg(isEn() ? "Importing Portable Vault v2..." : "Импорт Portable Vault v2...");
    try {
      const res = await api.importPortableVault(ndjsonPath);
      onBusyMsg(
        isEn()
          ? `Imported ${res.total_entities} entities in ${res.elapsed_ms} ms`
          : `Импортировано ${res.total_entities} сущностей за ${res.elapsed_ms} ms`,
      );
      await store.reloadWorkspace();
    } catch (e) {
      onBusyMsg(null);
      onBusyErr(`${isEn() ? "Import error" : "Ошибка импорта"}: ${e}`);
    }
  }

  async function runExportNdjson() {
    onBusyErr(null);
    try {
      const cnt = await api.exportPortableNdjson(exportNdjsonPath);
      onBusyMsg(
        isEn()
          ? `Exported ${cnt} entities to ${exportNdjsonPath}`
          : `Экспортировано ${cnt} сущностей в ${exportNdjsonPath}`,
      );
    } catch (e) {
      onBusyErr(`${isEn() ? "NDJSON export error" : "Ошибка экспорта NDJSON"}: ${e}`);
    }
  }

  async function runExportVault() {
    onBusyErr(null);
    try {
      const cnt = await api.exportMarkdownVault(exportVaultDir);
      onBusyMsg(
        isEn()
          ? `Exported ${cnt} Markdown files to ${exportVaultDir}`
          : `Экспортировано ${cnt} Markdown-файлов в ${exportVaultDir}`,
      );
    } catch (e) {
      onBusyErr(`${isEn() ? "Vault export error" : "Ошибка экспорта Vault"}: ${e}`);
    }
  }

  async function exportSettingsFile() {
    onBusyErr(null);
    try {
      const bundle = await api.exportSettingsBundle(includeSecretsExport);
      const jsonText = JSON.stringify(bundle, null, 2);
      if (platform.caps.is_mobile) {
        let copied = false;
        try {
          await navigator.clipboard?.writeText(jsonText);
          copied = true;
        } catch {
          // clipboard may be blocked without gesture
        }
        const br = (window as unknown as { TickLiteAndroid?: TickLiteAndroidBridge }).TickLiteAndroid;
        let shared = false;
        if (typeof br?.shareTextContent === "function") {
          br.shareTextContent("ticklite-settings.json", jsonText);
          shared = true;
        }
        const msg = includeSecretsExport
          ? (isEn()
              ? (shared
                  ? "Settings JSON (with secrets) copied & opened for sharing"
                  : copied
                    ? "Settings JSON (with secrets) copied to clipboard"
                    : "Settings JSON prepared")
              : (shared
                  ? "JSON настроек (с секретами) скопирован и открыт для отправки"
                  : copied
                    ? "JSON настроек (с секретами) скопирован в буфер обмена"
                    : "JSON настроек подготовлен"))
          : (isEn()
              ? (shared
                  ? "Settings JSON copied & opened for sharing (secrets excluded)"
                  : copied
                    ? "Settings JSON copied to clipboard (secrets excluded)"
                    : "Settings JSON prepared (secrets excluded)")
              : (shared
                  ? "JSON настроек скопирован и открыт для отправки (без секретов)"
                  : copied
                    ? "JSON настроек скопирован в буфер обмена (без секретов)"
                    : "JSON настроек подготовлен (без секретов)"));
        store.showToast(msg);
        onBusyMsg(msg);
        return;
      }
      const blob = new Blob([jsonText], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `ticklite-settings-${new Date().toISOString().slice(0, 10)}.json`;
      document.body.appendChild(a);
      a.click();
      a.remove();
      URL.revokeObjectURL(url);
      onBusyMsg(
        includeSecretsExport
          ? (isEn() ? "Settings exported to JSON (including secrets — keep this file safe)" : "Настройки экспортированы в JSON (включая секреты — храните файл бережно)")
          : (isEn() ? "Settings exported to JSON (secrets and tokens excluded)" : "Настройки экспортированы в JSON (секреты и токены исключены)"),
      );
    } catch (e) {
      onBusyErr(`${isEn() ? "Settings export error" : "Ошибка экспорта настроек"}: ${e}`);
    }
  }

  async function handleSettingsFileSelect(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = "";
    if (!file) return;
    onBusyErr(null);
    importReport = null;
    try {
      const text = await file.text();
      importBundleRaw = text;
      importPreview = await api.previewSettingsBundle(text);
      applySecretsImport = false;
      onBusyMsg(
        isEn()
          ? `Settings file loaded (schema v${importPreview.schema_version}). Review the preview below and click "Apply import".`
          : `Файл настроек прочитан (схема v${importPreview.schema_version}). Проверьте предпросмотр ниже и нажмите «Применить импорт».`,
      );
    } catch (err) {
      importPreview = null;
      importBundleRaw = "";
      onBusyErr(`${isEn() ? "Invalid JSON settings file" : "Неверный файл настроек JSON"}: ${err}`);
    }
  }

  async function confirmImportSettings() {
    if (!importBundleRaw) return;
    onBusyErr(null);
    try {
      const rep = await api.importSettingsBundle(importBundleRaw, applySecretsImport);
      importReport = rep;
      importPreview = null;
      importBundleRaw = "";
      await store.reloadWorkspace();
      await onReloadSettingsData();
      onBusyMsg(
        isEn()
          ? `Settings import complete: ${rep.applied_sections.length} sections applied, ${rep.ignored_keys.length} keys ignored`
          : `Импорт настроек завершён: разделов ${rep.applied_sections.length}, игнорировано ключей: ${rep.ignored_keys.length}`,
      );
    } catch (e) {
      onBusyErr(`${isEn() ? "Settings import error" : "Ошибка импорта настроек"}: ${e}`);
    }
  }
</script>

<div class="st-subhead">{isEn() ? "External calendars & mail" : "Внешние календари и почта"}</div>
<div class="int-grid">
  {#each integrationDefs as def (def.provider)}
    {@const existing = integrations.filter((x) => x.provider === def.provider)}
    <div class="int-card">
      <div class="int-card-top">
        <div>
          <div class="card-title">{def.title}</div>
          <div class="st-note">{def.desc}</div>
        </div>
        <button type="button" class="btn sm primary" style="white-space:nowrap;flex-shrink:0" onclick={() => openIntegrationEditor(def.provider)}>
          {isEn() ? "+ Connect" : "+ Подключить"}
        </button>
      </div>
      {#each existing as conn (conn.id)}
        <div class="conn-row">
          <div class="conn-info">
            <b>{conn.account_label}</b>
            <span class="conn-badge tabular">
              {conn.mode.toUpperCase()}
              {#if conn.mode === "oauth"} · {conn.has_tokens ? "OAuth OK" : (isEn() ? "Sign-in required" : "Требуется вход")}{/if}
            </span>
            {#if conn.last_sync_at}
              <span class="st-note tabular">Sync: {new Date(conn.last_sync_at).toLocaleString(localeCode())}</span>
            {/if}
            {#if conn.last_error}
              <span class="conn-err">{conn.last_error}</span>
            {/if}
          </div>
          <div class="btn-row">
            {#if conn.mode === "oauth" && !conn.has_tokens}
              <button type="button" class="btn sm primary" onclick={() => void oauthConnect(conn.id)}>{isEn() ? "Sign in OAuth2" : "Войти OAuth2"}</button>
            {/if}
            <button type="button" class="btn sm" onclick={() => void syncIntegration(conn.id)}>{t("sync")}</button>
            <button
              type="button"
              class="btn sm danger"
              onclick={async () => {
                await api.deleteIntegrationConnection(conn.id);
                await onRefreshIntegrations();
              }}
            >
              {t("delete")}
            </button>
          </div>
        </div>
      {/each}
    </div>
  {/each}
</div>

{#if editProvider}
  {@const curDef = integrationDefs.find((d) => d.provider === editProvider)!}
  <form class="st-card" onsubmit={submitIntegration}>
    <div class="card-title">{isEn() ? "Configure:" : "Настройка:"} {curDef.title}</div>
    <div class="two-col">
      <label class="field">
        <span>{isEn() ? "Account name" : "Название аккаунта"}</span>
        <input type="text" bind:value={intLabel} required />
      </label>
      <label class="field">
        <span>{isEn() ? "Mode" : "Режим"}</span>
        <select class="st-select" bind:value={intMode}>
          {#if curDef.supportsIcs}<option value="ics">{isEn() ? ".ICS subscription (no OAuth keys)" : "Подписка .ICS (без OAuth ключей)"}</option>{/if}
          {#if curDef.supportsOAuth}<option value="oauth">OAuth2 PKCE (Desktop Client ID)</option>{/if}
        </select>
      </label>
    </div>
    {#if intMode === "ics"}
      <label class="field">
        <span>{isEn() ? "Secret .ics / webcal:// link" : "Секретная ссылка .ics / webcal://"}</span>
        <input type="text" bind:value={intIcsUrl} placeholder="https://calendar.google.com/calendar/ical/.../basic.ics" required />
      </label>
    {:else}
      <div class="two-col">
        <label class="field">
          <span>OAuth Client ID</span>
          <input type="text" bind:value={intClientId} required />
        </label>
        <label class="field">
          <span>{isEn() ? "Client Secret (optional for PKCE)" : "Client Secret (необязательно для PKCE)"}</span>
          <input type="password" bind:value={intClientSecret} />
        </label>
      </div>
    {/if}
    {#if editProvider === "google_two_way" || editProvider === "gmail"}
      <div class="two-col">
        <label class="field">
          <span>{isEn() ? "Target list" : "Целевой список"}</span>
          <select class="st-select" bind:value={intSyncList}>
            <option value="">{isEn() ? "Inbox (default)" : "Входящие (по умолчанию)"}</option>
            {#each store.sidebar?.lists ?? [] as lst (lst.uid)}
              <option value={lst.uid}>{lst.name}</option>
            {/each}
          </select>
        </label>
        <label class="field">
          <span>{isEn() ? "Default tags (comma-separated)" : "Метки по умолчанию (через запятую)"}</span>
          <input type="text" bind:value={intTagsStr} placeholder={isEn() ? "Calendar, Important" : "Календарь, Важное"} />
        </label>
      </div>
    {/if}
    {#if editProvider === "gmail"}
      <label class="field">
        <span>{isEn() ? "Gmail label (e.g. STARRED or INBOX)" : "Ярлык Gmail (например STARRED или INBOX)"}</span>
        <input type="text" bind:value={intGmailLabel} />
      </label>
    {/if}
    <div class="btn-row end">
      <button type="button" class="btn sm" onclick={() => (editProvider = null)}>{t("cancel")}</button>
      <button type="submit" class="btn sm primary">{t("save")}</button>
    </div>
  </form>
{/if}

<div class="st-card" data-setting-id="sync_vps" class:setting-pulse={highlightedSettingId === "sync_vps"}>
  <div class="vps-head-row">
    <div>
      <div class="card-title">{t("vpsSync")}</div>
      <div class="st-note">
        {isEn()
          ? "Each account has its own isolated database, attachments, shares, and AI relay queue on the VPS."
          : "У каждого аккаунта на VPS своя полностью изолированная база, вложения, публичные ссылки и очередь AI-релея."}
      </div>
    </div>
    <span class="vps-led-pill" class:ok={Boolean(syncCfg?.endpoint_url && syncCfg?.has_token)}>
      <span class="vps-led"></span>
      <span>
        {syncCfg?.endpoint_url && syncCfg?.has_token
          ? (syncAccountMe?.username ? `@${syncAccountMe.username}` : t("connected"))
          : t("notConfigured")}
      </span>
    </span>
  </div>
  {#if syncCfg}
    <div class="sync-meta tabular">
      {#if syncAccountMe?.username}
        <span>{isEn() ? "Account" : "Аккаунт"}: <b>@{syncAccountMe.username}</b> ({syncAccountMe.tenant_id}) · </span>
      {/if}
      ID: <code title={syncCfg.device_id}>{syncCfg.device_id.length > 14 ? `${syncCfg.device_id.slice(0, 8)}…${syncCfg.device_id.slice(-4)}` : syncCfg.device_id}</code> · {t("queue")}: <b>{syncCfg.pending_ops}</b> · seq: <b>{syncCfg.last_pulled_seq}</b>
    </div>
  {/if}

  {#if !syncCfg?.has_token}
    <form class="vps-login-form" onsubmit={loginSyncAccountNow}>
      <label class="field">
        <span>{t("serverUrl")}:</span>
        <input
          type="text"
          value={syncEndpoint}
          oninput={(e) => onSyncEndpointChange((e.currentTarget as HTMLInputElement).value)}
          placeholder="https://sync.example.com"
        />
      </label>
      <div class="two-col">
        <label class="field">
          <span>{isEn() ? "Account username" : "Логин аккаунта"}</span>
          <input type="text" bind:value={syncUsername} placeholder="owner" autocomplete="username" />
        </label>
        <label class="field">
          <span>{isEn() ? "Password" : "Пароль"}</span>
          <input type="password" bind:value={syncPassword} placeholder="••••••••" autocomplete="current-password" />
        </label>
      </div>
      <div class="btn-row">
        <button type="submit" class="btn primary" disabled={syncLoggingIn}>
          {syncLoggingIn ? "..." : (isEn() ? "Sign in & Sync" : "Войти и синхронизировать")}
        </button>
        <button type="button" class="btn" onclick={() => { pairInputOpen = !pairInputOpen; qrOpen = false; }}>
          {t("pairViaQr")}
        </button>
      </div>
    </form>
  {:else}
    <label class="field">
      <span>{t("serverUrl")}:</span>
      <input
        type="text"
        value={syncEndpoint}
        oninput={(e) => onSyncEndpointChange((e.currentTarget as HTMLInputElement).value)}
        placeholder="https://sync.example.com"
      />
    </label>
    <div class="btn-row">
      <button type="button" class="btn primary" onclick={() => void saveAndSync()}>{t("syncNow")}</button>
      <button type="button" class="btn" onclick={() => { pairInputOpen = !pairInputOpen; qrOpen = false; }}>
        {t("pairViaQr")}
      </button>
      <button type="button" class="btn" onclick={() => void toggleQrPairing()}>
        {qrOpen ? t("hideQrPairing") : t("showQrPairing")}
      </button>
      {#if platform.caps.is_desktop}
        <button type="button" class="btn" onclick={() => void pushSnapshot()}>{t("pushSnapshot")}</button>
      {/if}
      <button type="button" class="btn" onclick={() => void pullSnapshot()}>{t("pullSnapshot")}</button>
      <button type="button" class="btn danger" onclick={() => void logoutSyncAccountNow()}>
        {isEn() ? "Sign out" : "Выйти"}
      </button>
    </div>
  {/if}

  <div class="st-row">
    <span class="st-row-lbl">{t("autoSync")}</span>
    <input
      type="checkbox"
      class="p5-switch"
      checked={store.appPrefs.auto_sync}
      onchange={(e) => store.saveAppPrefs({ auto_sync: (e.currentTarget as HTMLInputElement).checked })}
    />
  </div>
  <div class="st-row" data-setting-id="sync_interval">
    <span class="st-row-lbl">{isEn() ? "Sync interval" : "Интервал синхронизации"}</span>
    <select
      class="st-select"
      value={store.appPrefs.sync_interval_mode ?? "on_change"}
      onchange={(e) =>
        store.saveAppPrefs({
          sync_interval_mode: (e.currentTarget as HTMLSelectElement).value as AppPrefsDto["sync_interval_mode"],
        })}
    >
      <option value="on_change">{isEn() ? "On change (45s)" : "При изменениях (45с)"}</option>
      <option value="1m">{isEn() ? "Every 1 min" : "Каждую 1 мин"}</option>
      <option value="5m">{isEn() ? "Every 5 min" : "Каждые 5 мин"}</option>
      <option value="15m">{isEn() ? "Every 15 min" : "Каждые 15 мин"}</option>
      <option value="30m">{isEn() ? "Every 30 min" : "Каждые 30 мин"}</option>
      <option value="manual_only">{isEn() ? "Manual only" : "Только вручную"}</option>
    </select>
  </div>
  {#if platform.caps.is_mobile}
    <div class="st-note">{t("quickDozeHint")}</div>
  {/if}

  <details class="st-advanced">
    <summary>{isEn() ? "Advanced: manual Bearer token / switch account" : "Дополнительно: ручной Bearer-токен / смена аккаунта"}</summary>
    <div class="st-adv-body">
      <label class="field">
        <span>
          {t("deviceToken")}:
          {#if syncCfg?.has_token}
            <b style="color:var(--ok);margin-left:6px">✓ {t("tokenSaved")}</b>
          {:else}
            <b style="color:var(--warn);margin-left:6px">⚠ {t("tokenMissing")}</b>
          {/if}
        </span>
        <input
          type="password"
          bind:value={syncToken}
          placeholder={syncCfg?.has_token ? "••••••••" : t("deviceToken")}
        />
      </label>
      <div class="btn-row">
        <button type="button" class="btn sm" onclick={() => void saveAndSync()}>{isEn() ? "Save token & sync" : "Сохранить токен и синхронизировать"}</button>
      </div>
    </div>
  </details>
  {#if qrOpen && qrSvgMarkup}
    <div class="qr-pair-box">
      <div class="qr-svg-wrap">{@html qrSvgMarkup}</div>
      <div class="qr-meta">
        <div class="st-note">{t("pairingWarning")}</div>
        <button
          type="button"
          class="btn sm primary"
          onclick={async () => {
            await navigator.clipboard?.writeText(qrUri);
            store.showToast(t("copied"));
          }}
        >
          {t("copyPairingUri")}
        </button>
      </div>
    </div>
  {/if}
  {#if pairInputOpen}
    <form class="pair-input-box" onsubmit={submitPairingCode}>
      {#if platform.caps.is_mobile}
        <div class="btn-row">
          <button type="button" class="btn primary" onclick={launchCameraQrFromSettings}>
            {isEn() ? "Scan QR with camera" : "Сканировать QR камерой"}
          </button>
        </div>
      {/if}
      <input
        type="text"
        bind:value={pairInputDraft}
        placeholder={t("pastePairingCode")}
      />
      {#if pairErr}
        <div class="conn-err">{pairErr}</div>
      {/if}
      <div class="btn-row">
        <button type="submit" class="btn primary">{t("pairApply")}</button>
        <button type="button" class="btn" onclick={() => { pairInputOpen = false; pairErr = null; }}>{t("cancel")}</button>
      </div>
    </form>
  {/if}

  {#if vpsQuota}
    {@const usedMb = (vpsQuota.used_bytes ?? 0) / (1024 * 1024)}
    {@const quotaMb = (vpsQuota.quota_bytes ?? 0) / (1024 * 1024)}
    {@const pct = vpsQuota.quota_bytes > 0 ? Math.min(100, Math.round((vpsQuota.used_bytes / vpsQuota.quota_bytes) * 100)) : 0}
    <div class="quota-box">
      <div class="quota-head tabular">
        <span>{isEn() ? "VPS cloud attachment quota (≤300 KB/image):" : "Квота облачных вложений VPS (≤300 КБ/скриншот):"}</span>
        <b>{usedMb.toFixed(1)} / {quotaMb.toFixed(0)} {isEn() ? "MB" : "МБ"} ({vpsQuota.blob_count} {isEn() ? "files" : "файл."})</b>
      </div>
      <div class="quota-bar"><div class="quota-fill" style="width:{pct}%"></div></div>
    </div>
  {/if}

  {#if cloudShares.length > 0}
    <div class="shares-box">
      <div class="st-note">{isEn() ? "Active cloud MD links" : "Активные облачные MD-ссылки"} ({cloudShares.length}):</div>
      {#each cloudShares as sh (sh.token)}
        <div class="share-row">
          <span class="share-title truncate" title={sh.url}>{sh.title || sh.item_uid}</span>
          <div class="btn-row">
            <button
              type="button"
              class="btn sm"
              onclick={async () => {
                await navigator.clipboard?.writeText(sh.url);
                store.showToast(isEn() ? "Link copied" : "Ссылка скопирована");
              }}
            >
              {t("copy")}
            </button>
            <button
              type="button"
              class="btn sm danger"
              onclick={async () => {
                await api.revokeCloudShare(sh.token);
                await onRefreshVpsExtras();
                store.showToast(isEn() ? "Cloud link revoked" : "Облачная ссылка отозвана");
              }}
            >
              {isEn() ? "Revoke" : "Отозвать"}
            </button>
          </div>
        </div>
      {/each}
    </div>
  {/if}
</div>

{#if platform.caps.local_obsidian_fs}
  <div class="st-card">
    <div class="card-title">{isEn() ? "Two-way Obsidian Vault sync & .md folder" : "Двусторонняя синхронизация с Obsidian Vault и папка .md"}</div>
    <div class="st-note">
      {#if isEn()}
        Saves tasks and notes into Obsidian Vault subfolders (by list and <code>/notes</code>). With two-way sync enabled, edits to <code>.md</code> files in Obsidian automatically update TickLite (SHA-256 loop protection).
      {:else}
        Сохраняет задачи и заметки в структуру подпапок Obsidian Vault (по спискам и <code>/notes</code>). При включённой двусторонней синхронизации правки `.md` в Obsidian автоматически обновляют задачи в TickLite (защита от циклов через SHA-256).
      {/if}
    </div>
    <label class="field">
      <span>{isEn() ? "Obsidian Vault folder:" : "Папка Obsidian Vault:"}</span>
      <div class="st-ctrl">
        <input
          type="text"
          style="flex:1"
          value={store.appPrefs.obsidian?.vault_dir ?? ""}
          placeholder={isEn() ? "Select a folder in your Obsidian Vault..." : "Выберите папку в вашем Obsidian Vault..."}
          onchange={(e) => void updateObsidianPrefs({ vault_dir: (e.currentTarget as HTMLInputElement).value.trim() })}
        />
        <button type="button" class="btn sm" onclick={() => void browseObsidianVaultDir()}>{isEn() ? "Browse folder..." : "Обзор папки..."}</button>
        {#if store.appPrefs.obsidian?.vault_dir}
          <button type="button" class="btn sm" onclick={() => void updateObsidianPrefs({ vault_dir: "" })}>{t("reset")}</button>
        {/if}
      </div>
    </label>
    <label class="st-check">
      <input
        type="checkbox"
        class="p5-switch sm"
        checked={store.appPrefs.obsidian?.bidirectional_enabled ?? true}
        onchange={(e) => void updateObsidianPrefs({ bidirectional_enabled: (e.currentTarget as HTMLInputElement).checked })}
      />
      <span>{isEn() ? "Two-way sync (edits in Obsidian .md update TickLite)" : "Двусторонняя синхронизация (правки из Obsidian .md обновляют TickLite)"}</span>
    </label>
    <label class="st-check">
      <input
        type="checkbox"
        class="p5-switch sm"
        checked={store.appPrefs.obsidian?.auto_sync_enabled ?? false}
        onchange={(e) => void updateObsidianPrefs({ auto_sync_enabled: (e.currentTarget as HTMLInputElement).checked })}
      />
      <span>{isEn() ? "Background Obsidian auto-sync (every 6 sec while TickLite is open)" : "Фоновая автосинхронизация с Obsidian (каждые 6 сек при открытом TickLite)"}</span>
    </label>
    <label class="st-check">
      <input
        type="checkbox"
        class="p5-switch sm"
        checked={store.appPrefs.obsidian?.include_completed ?? false}
        onchange={(e) => void updateObsidianPrefs({ include_completed: (e.currentTarget as HTMLInputElement).checked })}
      />
      <span>{isEn() ? "Include completed and cancelled tasks when exporting to Vault" : "Включать выполненные и отменённые задачи при выгрузке в Vault"}</span>
    </label>
    <div class="btn-row">
      <button
        type="button"
        class="btn primary"
        disabled={obsidianSyncing || !store.appPrefs.obsidian?.vault_dir}
        onclick={() => void runObsidianSyncNow()}
      >
        {obsidianSyncing ? t("syncing") : (isEn() ? "Sync with Obsidian now" : "Синхронизировать с Obsidian сейчас")}
      </button>
      {#if obsidianSyncReport}
        <span class="st-note tabular">
          →Vault: {obsidianSyncReport.pushed} · ←Obsidian: {obsidianSyncReport.pulled + obsidianSyncReport.created_from_obsidian} · {isEn() ? "unchanged" : "без изменений"}: {obsidianSyncReport.unchanged}
        </span>
      {/if}
    </div>

    <label class="field" style="margin-top:4px">
      <span>{isEn() ? "Default folder for \"Save as Markdown (.md)...\" (empty = folder picker):" : "Папка по умолчанию для «Сохранить в Markdown (.md)...» (если пусто — диалог выбора):"}</span>
      <div class="st-ctrl">
        <input
          type="text"
          style="flex:1"
          value={store.appPrefs.obsidian?.default_md_export_dir ?? ""}
          placeholder={isEn() ? "e.g. D:\\Notes\\TickLite" : "Например: D:\\Notes\\TickLite"}
          onchange={(e) => void updateObsidianPrefs({ default_md_export_dir: (e.currentTarget as HTMLInputElement).value.trim() })}
        />
        <button type="button" class="btn sm" onclick={() => void browseDefaultMdDir()}>{isEn() ? "Browse..." : "Обзор..."}</button>
        {#if store.appPrefs.obsidian?.default_md_export_dir}
          <button type="button" class="btn sm" onclick={() => void updateObsidianPrefs({ default_md_export_dir: "" })}>{t("reset")}</button>
        {/if}
      </div>
    </label>
  </div>
{/if}

<div class="st-card">
  <div class="card-title">{isEn() ? "Migrate from TickTick (no scripts)" : "Миграция из TickTick (без скриптов)"}</div>
  <div class="st-note">
    {#if platform.caps.is_desktop}
      {#if isEn()}
        <b>Option A — TickTick Desktop DB (recommended):</b> imports all layers directly from local SQLite <code>TickTick.db</code> (lists & colors, tag hierarchy, pins, attachments, habits, and Pomodoro history).<br />
        <b>Option B — Official CSV (backup.csv):</b> works for web/other OS exports, though CSV does not store colors, habits, nested tags, trash, or Pomodoro logs.
      {:else}
        <b>Вариант A — база TickTick Desktop (рекомендуется):</b> переносит все слои данных напрямую из локальной SQLite-базы <code>TickTick.db</code> (списки и их цвета, иерархия меток, закрепления, вложения, привычки и история Помодоро).<br />
        <b>Вариант B (альтернатива) — официальный CSV (backup.csv):</b> подходит для экспорта из веб-версии/другой ОС, но сам формат TickTick CSV не хранит цвета, привычки, вложенные метки, корзину и Помодоро.
      {/if}
    {:else}
      {#if isEn()}
        Import tasks from TickTick official <code>backup.csv</code> or Pomodoro history JSON. Full database migration works automatically via VPS Sync.
      {:else}
        Импортируйте задачи из официального <code>backup.csv</code> TickTick или JSON-истории Помодоро. Полный перенос базы выполняется автоматически через VPS Синхронизацию.
      {/if}
    {/if}
  </div>
  {#if platform.caps.is_desktop}
    <label class="field">
      <span>{isEn() ? "Option A · TickTick Desktop DB (TickTick.db):" : "Вариант A · База TickTick Desktop (TickTick.db):"}</span>
      <div class="st-ctrl">
        <input type="text" style="flex:1" bind:value={ticktickDbPath} placeholder={isEn() ? "Auto-detect %APPDATA%\\Tick_Tick\\TickTick.db" : "Автоопределение %APPDATA%\\Tick_Tick\\TickTick.db"} />
        <button type="button" class="btn sm" onclick={() => void browseTickTickDb()}>{isEn() ? "Browse..." : "Обзор..."}</button>
        <button type="button" class="btn sm primary" onclick={() => void runImportTickTickDb()}>{isEn() ? "Import TickTick.db" : "Импорт из TickTick.db"}</button>
      </div>
    </label>
    {#if lastImportHadData && store.syncConfigured}
      <div class="btn-row" style="margin-top:6px;">
        <button type="button" class="btn sm primary" disabled={pushingSnapshot} onclick={() => void runPushSnapshotAfterImport()}>
          {pushingSnapshot
            ? isEn() ? "Uploading snapshot..." : "Отправка базы..."
            : isEn() ? "Push full DB snapshot to VPS" : "Отправить полную базу на VPS (Push Snapshot)"}
        </button>
      </div>
    {/if}
  {/if}
  <label class="field">
    <span>{isEn() ? "Option B · Official backup.csv:" : "Вариант B · Официальный файл backup.csv:"}</span>
    <div class="st-ctrl file-import-ctrl">
      <input type="text" style="flex:1" bind:value={csvImportPath} placeholder={isEn() ? "Choose backup.csv..." : "Выберите файл backup.csv..."} />
      <div class="file-import-btns">
        <button type="button" class="btn sm" onclick={() => void browseCsvFile()}>{isEn() ? "Browse..." : "Обзор..."}</button>
        <button type="button" class="btn sm" onclick={() => void runImportCsv()}>{isEn() ? "Import CSV" : "Импорт CSV"}</button>
      </div>
    </div>
  </label>
  <label class="st-check">
    <input type="checkbox" class="p5-switch sm" bind:checked={csvMergePreserveRich} />
    <span>{isEn() ? "Safe merge (skip existing items without overwriting colors, tags, and Pomodoro)" : "Безопасное слияние (пропускать уже существующие задачи, не затирая цвета, метки и Помодоро)"}</span>
  </label>
  <label class="field">
    <span>{isEn() ? "Pomodoro / Focus history (.json array of sessions):" : "История Помодоро / фокуса (.json массив сессий):"}</span>
    <div class="st-ctrl file-import-ctrl">
      <input type="text" style="flex:1" bind:value={focusJsonPath} placeholder={isEn() ? "Choose focus_history.json..." : "Выберите файл focus_history.json..."} />
      <div class="file-import-btns">
        <button type="button" class="btn sm" onclick={() => void browseFocusJsonFile()}>{isEn() ? "Browse..." : "Обзор..."}</button>
        <button type="button" class="btn sm" onclick={() => void runImportFocusJson()}>{isEn() ? "Import focus" : "Импорт фокуса"}</button>
      </div>
    </div>
  </label>
</div>

{#if platform.caps.is_desktop}
  <div class="st-card">
    <div class="card-title">{isEn() ? "Full TickLite Backup & Restore (.tlbackup)" : "Полный бэкап и восстановление TickLite (.tlbackup)"}</div>
    <div class="st-note">
      {isEn()
        ? "Single SHA-256 verified archive containing a consistent SQLite database snapshot (tasks, notes, checklists, habits, journal, focus logs, templates, filters, window groups, settings) plus all local attachment files."
        : "Единый архив с проверкой SHA-256: согласованный снимок SQLite-базы (задачи, заметки, чек-листы, привычки, дневник, история фокуса, шаблоны, фильтры, группы окон, настройки) и все локальные файлы вложений."}
    </div>
    <div class="btn-row">
      <button
        type="button"
        class="btn primary"
        onclick={async () => {
          try {
            const target = await saveDialog({
              defaultPath: `ticklite-backup-${new Date().toISOString().slice(0, 10)}.tlbackup`,
              filters: [{ name: "TickLite Full Backup", extensions: ["tlbackup"] }],
            });
            if (!target) return;
            const sum = await api.exportFullBackup(target);
            store.showToast(
              isEn()
                ? `Backup saved (${Math.max(1, Math.round(sum.archive_bytes / 1024))} KB, ${sum.blob_count} files)`
                : `Бэкап сохранён (${Math.max(1, Math.round(sum.archive_bytes / 1024))} КБ, файлов: ${sum.blob_count})`,
            );
          } catch (e) {
            store.showToast(isEn() ? `Backup failed: ${e}` : `Ошибка бэкапа: ${e}`);
          }
        }}
      >
        {isEn() ? "Create Full Backup (.tlbackup)" : "Создать полный бэкап (.tlbackup)"}
      </button>
      <button
        type="button"
        class="btn"
        onclick={async () => {
          try {
            const picked = await openFileDialog({
              multiple: false,
              filters: [{ name: "TickLite Full Backup", extensions: ["tlbackup"] }],
            });
            if (typeof picked !== "string" || !picked) return;
            const confirmed = window.confirm(
              isEn()
                ? "Restore full backup over current workspace? Current local data will be replaced after SHA-256 & integrity verification."
                : "Восстановить полный бэкап поверх текущего пространства? Текущие локальные данные будут заменены после проверки SHA-256 и целостности.",
            );
            if (!confirmed) return;
            const sum = await api.restoreFullBackup(picked);
            await store.reloadWorkspace();
            store.showToast(
              isEn()
                ? `Restored (${sum.blob_count} files)`
                : `Восстановлено (файлов: ${sum.blob_count})`,
            );
          } catch (e) {
            store.showToast(isEn() ? `Restore failed: ${e}` : `Ошибка восстановления: ${e}`);
          }
        }}
      >
        {isEn() ? "Restore Full Backup" : "Восстановить из .tlbackup"}
      </button>
    </div>
  </div>

  <div class="st-card">
    <div class="card-title">{isEn() ? "Portable Vault v2 (NDJSON / Markdown)" : "Портативный экспорт (Portable Vault v2 · NDJSON / Markdown)"}</div>
    <div class="st-note">
      {isEn()
        ? "Open text export/import for lists, sections, tags, tasks, notes, checklists, habits, and check-ins. Excludes binary attachment files, focus session logs, habit journal, templates, filters, window groups, and local settings — use Full Backup (.tlbackup) above for complete recovery."
        : "Открытый текстовый экспорт/импорт списков, секций, меток, задач, заметок, чек-листов, привычек и отметок. Не включает бинарные файлы вложений, журнал фокуса, дневник привычек, шаблоны, фильтры, группы окон и локальные настройки — для полного восстановления используйте .tlbackup выше."}
    </div>
    <label class="field">
      <span>{isEn() ? "Path to entities.ndjson (import / export):" : "Путь к файлу entities.ndjson (импорт / экспорт):"}</span>
      <input type="text" bind:value={ndjsonPath} placeholder={isEn() ? "e.g. D:\\Backups\\TickLite\\entities.ndjson" : "Например: D:\\Backups\\TickLite\\entities.ndjson"} />
    </label>
    <div class="two-col">
      <label class="field">
        <span>{isEn() ? "NDJSON export file:" : "Файл экспорта NDJSON:"}</span>
        <input type="text" bind:value={exportNdjsonPath} placeholder="D:\Backups\TickLite\export_entities.ndjson" />
      </label>
      <label class="field">
        <span>{isEn() ? "Markdown export folder:" : "Папка экспорта Markdown:"}</span>
        <input type="text" bind:value={exportVaultDir} placeholder="D:\Backups\TickLite\markdown_vault" />
      </label>
    </div>
    <div class="btn-row">
      <button type="button" class="btn primary" onclick={() => void runImport()}>{isEn() ? "Import Vault" : "Импортировать Vault"}</button>
      <button type="button" class="btn" onclick={() => void runExportNdjson()}>{isEn() ? "Export NDJSON" : "Экспорт NDJSON"}</button>
      <button type="button" class="btn" onclick={() => void runExportVault()}>{isEn() ? "Export Markdown (.md)" : "Экспорт Markdown (.md)"}</button>
    </div>
  </div>
{/if}

<div class="st-card">
  <div class="card-title">{isEn() ? "Export & import TickLite settings (.json)" : "Экспорт и импорт настроек TickLite (.json)"}</div>
  <div class="st-note">
    {#if isEn()}
      {platform.caps.is_mobile
        ? "Save and transfer theme, date format, sidebar & detail sections, date presets, filters, and templates between devices."
        : "Save and transfer theme, date format, sidebar & detail sections, date presets, filters, templates, and window groups between devices."}
      By default Telegram, Sync, and MCP tokens are <b>excluded</b>.
    {:else}
      {platform.caps.is_mobile
        ? "Сохраняйте и переносите тему, формат дат, секции боковой панели и карточки, пресеты дат, фильтры и шаблоны между устройствами."
        : "Сохраняйте и переносите тему, формат дат, секции боковой панели и карточки, пресеты дат, фильтры, шаблоны и группы окон между ПК."}
      По умолчанию токены Telegram, Sync и MCP <b>не включаются</b>.
    {/if}
  </div>
  <label class="st-check">
    <input type="checkbox" class="p5-switch sm" bind:checked={includeSecretsExport} />
    <span>{isEn() ? "Include secrets (Telegram Bot Token, VPS Sync Token, MCP Bearer Token) — makes file sensitive" : "Включить секреты (Telegram Bot Token, VPS Sync Token, MCP Bearer Token) — файл станет чувствительным"}</span>
  </label>
  <div class="btn-row">
    <button type="button" class="btn primary" onclick={() => void exportSettingsFile()}>{isEn() ? "Export settings (.json)" : "Экспорт настроек (.json)"}</button>
    <label class="btn file-pick-btn">
      <span>{isEn() ? "Import settings from .json..." : "Импорт настроек из .json..."}</span>
      <input type="file" accept=".json,application/json" style="display:none" onchange={handleSettingsFileSelect} />
    </label>
  </div>

  {#if importPreview}
    <div class="import-preview-box">
      <div class="st-row-lbl">{isEn() ? "Import preview (schema" : "Предпросмотр импорта (схема"} v{importPreview.schema_version}{importPreview.app_version ? ` · v${importPreview.app_version}` : ""})</div>
      <div class="st-note">{isEn() ? "Sections to apply:" : "Разделы к применению:"} {importPreview.applied_sections.join(", ") || (isEn() ? "none" : "нет")}</div>
      {#if importPreview.ignored_sections.length > 0 || importPreview.ignored_keys.length > 0}
        <div class="st-note">
          {isEn() ? "Ignored/deprecated keys" : "Игнорированные/устаревшие ключи"} ({importPreview.ignored_sections.length + importPreview.ignored_keys.length}):
          {[...importPreview.ignored_sections, ...importPreview.ignored_keys].slice(0, 12).join(", ")}
        </div>
      {/if}
      {#if importPreview.secrets_detected}
        <label class="st-check" style="color: var(--warn)">
          <input type="checkbox" class="p5-switch sm" bind:checked={applySecretsImport} />
          <span>{isEn() ? "Tokens/secrets detected in file. Overwrite current secrets (not recommended for untrusted files)?" : "В файле обнаружены токены/секреты. Применить их поверх текущих секретов (не рекомендуется для чужих файлов)?"}</span>
        </label>
      {/if}
      <div class="btn-row">
        <button type="button" class="btn primary" onclick={() => void confirmImportSettings()}>{isEn() ? "Apply import" : "Применить импорт"}</button>
        <button type="button" class="btn" onclick={() => { importPreview = null; importBundleRaw = ""; }}>{t("cancel")}</button>
      </div>
    </div>
  {/if}

  {#if importReport}
    <div class="st-note">
      {isEn()
        ? `Applied: ${importReport.applied_sections.join(", ")} · Secrets applied: ${importReport.secrets_applied ? "yes" : "no"}.`
        : `Применено: ${importReport.applied_sections.join(", ")} · Секреты применены: ${importReport.secrets_applied ? "да" : "нет"}.`}
    </div>
  {/if}
</div>

<style>
  .vps-login-form {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .int-grid {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .int-card {
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .int-card-top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
  }
  .conn-row {
    border-top: 1px solid var(--border-subtle);
    padding-top: 8px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }
  .conn-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: var(--fs-sm);
  }
  .conn-badge {
    font-size: 10.5px;
    color: var(--accent-text);
  }
  .vps-head-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }
  .sync-meta {
    font-size: var(--fs-sm);
    color: var(--ink-secondary);
  }
  .qr-pair-box {
    display: flex;
    align-items: center;
    gap: 14px;
    flex-wrap: wrap;
    padding: 12px;
    border-radius: 10px;
    background: var(--bg-void);
    border: 1px solid var(--accent-border);
  }
  .qr-svg-wrap {
    width: 156px;
    height: 156px;
    border-radius: 8px;
    overflow: hidden;
    flex-shrink: 0;
    background: #fff;
  }
  .qr-svg-wrap :global(svg) {
    width: 100%;
    height: 100%;
    display: block;
  }
  .qr-meta {
    flex: 1;
    min-width: 180px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    align-items: flex-start;
  }
  .quota-box {
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .quota-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: var(--fs-xs);
    color: var(--ink-secondary);
    gap: 8px;
    flex-wrap: wrap;
  }
  .quota-bar {
    height: 6px;
    border-radius: 99px;
    background: var(--bg-elevated);
    overflow: hidden;
  }
  .quota-fill {
    height: 100%;
    border-radius: 99px;
    background: var(--btn-primary-bg);
    border-right: 1px solid var(--btn-primary-border);
    transition: width 0.25s ease;
  }
  .shares-box {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding-top: 4px;
  }
  .share-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 7px;
    padding: 6px 8px;
    font-size: var(--fs-sm);
  }
  .share-title {
    min-width: 0;
    flex: 1;
    color: var(--ink-primary);
  }
  .file-import-btns {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }
  :global(html.is-mobile-ui) .file-import-ctrl {
    flex-direction: column;
    align-items: stretch;
    gap: 6px;
    width: 100%;
  }
  :global(html.is-mobile-ui) .file-import-ctrl input {
    width: 100%;
    flex: none !important;
  }
  :global(html.is-mobile-ui) .file-import-btns {
    display: flex;
    width: 100%;
  }
  :global(html.is-mobile-ui) .file-import-btns .btn {
    flex: 1;
    justify-content: center;
  }
  .file-pick-btn {
    cursor: pointer;
    display: inline-flex;
    align-items: center;
  }
  .import-preview-box {
    background: var(--bg-void);
    border: 1px solid var(--accent-border);
    border-radius: 8px;
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
</style>
