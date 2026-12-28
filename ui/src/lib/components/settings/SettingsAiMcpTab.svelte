<script lang="ts">
  import {
    api,
    sortAiModels,
    type AiModelsDiscoveryDto,
    type AiPrefsDto,
    type AiProviderKind,
    type McpPrefsDto,
    type McpStatusDto,
    type RemoteAiWorkerStatusDto,
    type RuntimePathsDto,
  } from "../../api";
  import { isEn, t } from "../../i18n.svelte";
  import { JEDI_MCP_HOOK_MARKDOWN } from "../../jedi";
  import { platform } from "../../platform.svelte";
  import { store } from "../../store.svelte";

  interface Props {
    highlightedSettingId: string | null;
    effectiveAiProvider: AiProviderKind;
    aiDiscovery: AiModelsDiscoveryDto | null;
    aiDiscoverLoading: boolean;
    remoteWorkerStatus: RemoteAiWorkerStatusDto | null;
    checkingRemoteWorker: boolean;
    mcpStatus: McpStatusDto | null;
    runtimePaths: RuntimePathsDto | null;
    onDiscoverModels: () => Promise<void>;
    onCheckRemoteWorker: () => Promise<void>;
    onRefreshMcpInfo: () => Promise<void>;
  }

  let {
    highlightedSettingId,
    effectiveAiProvider,
    aiDiscovery,
    aiDiscoverLoading,
    remoteWorkerStatus,
    checkingRemoteWorker,
    mcpStatus,
    runtimePaths,
    onDiscoverModels,
    onCheckRemoteWorker,
    onRefreshMcpInfo,
  }: Props = $props();

  let aiApiKeyVisible = $state(false);
  let aiMcpRegMsg = $state<string | null>(null);
  let mcpTokenVisible = $state(false);

  async function updateAiPrefs(patch: Partial<AiPrefsDto>) {
    await store.saveAppPrefs({
      ai: { ...store.appPrefs.ai, ...patch },
    });
  }

  async function updateMcpPrefs(patch: Partial<McpPrefsDto>) {
    await store.saveAppPrefs({
      mcp: { ...store.appPrefs.mcp, ...patch },
    });
    await onRefreshMcpInfo();
  }

  async function registerMcpInAgy() {
    aiMcpRegMsg = null;
    try {
      aiMcpRegMsg = await api.aiRegisterMcp();
    } catch (e) {
      aiMcpRegMsg = `${isEn() ? "Error" : "Ошибка"}: ${e}`;
    }
  }

  async function registerMcpInClaude() {
    aiMcpRegMsg = null;
    try {
      aiMcpRegMsg = await api.aiRegisterClaudeMcp();
    } catch (e) {
      aiMcpRegMsg = `${isEn() ? "Error" : "Ошибка"}: ${e}`;
    }
  }

  function generateRandomBearerToken(): string {
    const bytes = new Uint8Array(24);
    crypto.getRandomValues(bytes);
    return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  }

  function buildMcpStdioConfigJson(): string {
    const exe = runtimePaths?.cli_exe_path || "ticklite-cli.exe";
    const db = runtimePaths?.db_path || "%LOCALAPPDATA%\\app.ticklite.client\\ticklite.db";
    const args = ["mcp-stdio", "--db", db];
    if (store.appPrefs.mcp.allow_write) args.push("--allow-write");
    return JSON.stringify(
      {
        mcpServers: {
          ticklite: {
            command: exe,
            args,
          },
        },
      },
      null,
      2,
    );
  }

  function buildMcpHttpConfigJson(): string {
    const url = mcpStatus?.endpoint_url || `http://127.0.0.1:${store.appPrefs.mcp.port}/mcp`;
    const headers: Record<string, string> = {};
    if (store.appPrefs.mcp.bearer_token) {
      headers.Authorization = `Bearer ${store.appPrefs.mcp.bearer_token}`;
    }
    return JSON.stringify(
      {
        mcpServers: {
          ticklite_http: {
            url,
            ...(Object.keys(headers).length ? { headers } : {}),
          },
        },
      },
      null,
      2,
    );
  }
</script>

<div class="st-card" data-setting-id="mcp_ai" class:setting-pulse={highlightedSettingId === "mcp_ai"}>
  <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap">
    <div style="min-width:0;flex:1 1 200px">
      <div class="card-title">
        {platform.caps.local_cli_ai
          ? (isEn() ? "TickLite AI Agent (CLI / HTTP API / Ollama)" : "AI-агент TickLite (CLI / API / Ollama)")
          : (isEn() ? "AI Agent (PC Relay / HTTP API)" : "AI-агент TickLite (ПК-релей / HTTP API)")}
      </div>
      <div class="st-note">
        {#if platform.caps.local_cli_ai}
          {aiDiscovery?.agy_detected
            ? (isEn() ? `agy CLI detected (${aiDiscovery.agy_path ?? "PATH"})` : `agy CLI обнаружен (${aiDiscovery.agy_path ?? "PATH"})`)
            : (isEn() ? "agy CLI not found" : "agy CLI не найден")}
          {" · "}
          {aiDiscovery?.claude_detected
            ? (isEn() ? `Claude Code detected (${aiDiscovery.claude_path ?? "PATH"})` : `Claude Code обнаружен (${aiDiscovery.claude_path ?? "PATH"})`)
            : (isEn() ? "Claude Code not found (opt.)" : "Claude Code не найден (опц.)")}
        {:else}
          {isEn()
            ? "Run CLI on your paired PC via VPS Relay, or call OpenAI / Anthropic / Gemini / Ollama directly."
            : "Запускайте CLI на вашем ПК через VPS-релей или напрямую вызывайте OpenAI / Anthropic / Gemini / Ollama."}
          {#if remoteWorkerStatus?.online}
            <span style="color:var(--ok);font-weight:600;">
              {" · "}● {remoteWorkerStatus.device_name || "PC"} ({remoteWorkerStatus.provider_kind || "CLI"})
            </span>
          {:else}
            <span style="color:var(--warn);">
              {" · "}○ {isEn() ? "PC offline" : "ПК оффлайн"}
            </span>
          {/if}
        {/if}
      </div>
    </div>
    <div class="btn-row">
      <button type="button" class="btn sm" onclick={() => void onDiscoverModels()} disabled={aiDiscoverLoading}>
        {aiDiscoverLoading ? (isEn() ? "Searching..." : "Поиск...") : (isEn() ? "Refresh models" : "Обновить модели")}
      </button>
      {#if !platform.caps.local_cli_ai}
        <button type="button" class="btn sm" onclick={() => void onCheckRemoteWorker()} disabled={checkingRemoteWorker}>
          {checkingRemoteWorker ? "..." : isEn() ? "Check PC" : "Проверить ПК"}
        </button>
      {/if}
      {#if platform.caps.local_cli_ai}
        <button type="button" class="btn sm primary" onclick={() => void registerMcpInAgy()}>
          {isEn() ? "Connect MCP to agy" : "Подключить MCP к agy"}
        </button>
        <button type="button" class="btn sm" onclick={() => void registerMcpInClaude()}>
          {isEn() ? "Connect MCP to Claude Code" : "Подключить MCP к Claude Code"}
        </button>
      {/if}
    </div>
  </div>
  {#if aiMcpRegMsg}
    <div class="st-note">{aiMcpRegMsg}</div>
  {/if}
  {#if aiDiscovery?.warning}
    <div class="st-note" style="color:var(--warn)">{aiDiscovery.warning}</div>
  {/if}

  <div class="two-col">
    <label class="field">
      <span>{isEn() ? "AI Provider" : "Провайдер AI"}</span>
      <select
        class="st-select"
        value={effectiveAiProvider}
        onchange={async (e) => {
          await updateAiPrefs({ provider_kind: (e.currentTarget as HTMLSelectElement).value as AiProviderKind });
          void onDiscoverModels();
        }}
      >
        {#if platform.caps.local_cli_ai}
          <option value="agy_cli">{isEn() ? "Antigravity CLI (agy · local subscription)" : "Antigravity CLI (agy · локальная подписка)"}</option>
          <option value="claude_code">{isEn() ? "Claude Code CLI (claude · local subscription)" : "Claude Code CLI (claude · локальная подписка)"}</option>
        {:else}
          <option value="desktop_relay">{isEn() ? "PC Agent via VPS Relay (Desktop CLI)" : "ПК-агент через VPS-релей (CLI на ПК)"}</option>
        {/if}
        <option value="openai_compat">OpenAI / OpenAI-compatible HTTP API</option>
        <option value="anthropic">Anthropic Claude Messages API</option>
        <option value="gemini">Google Gemini API</option>
        {#if platform.caps.local_cli_ai}
          <option value="ollama">{isEn() ? "Local Ollama (127.0.0.1:11434)" : "Локальная модель Ollama (127.0.0.1:11434)"}</option>
          <option value="custom_cli">{isEn() ? "Custom CLI agent" : "Собственный CLI-агент"}</option>
        {:else}
          <option value="ollama">{isEn() ? "Remote Ollama server (HTTP)" : "Удалённый сервер Ollama (HTTP)"}</option>
        {/if}
      </select>
    </label>

    <label class="field">
      <span>{isEn() ? "Reasoning Effort" : "Уровень размышления (Reasoning Effort)"}</span>
      <select
        class="st-select"
        value={store.appPrefs.ai.effort}
        onchange={(e) => void updateAiPrefs({ effort: (e.currentTarget as HTMLSelectElement).value as AiPrefsDto["effort"] })}
      >
        <option value="low">{isEn() ? "Low (fast)" : "Low (быстро)"}</option>
        <option value="medium">{isEn() ? "Medium (balanced)" : "Medium (сбалансированно)"}</option>
        <option value="high">{isEn() ? "High (deep analysis)" : "High (глубокий анализ)"}</option>
        <option value="xhigh">xHigh</option>
        <option value="max">Max</option>
      </select>
    </label>
  </div>

  <div class="two-col">
    <label class="field">
      <span>{isEn() ? "Model (from list)" : "Модель (из списка)"}</span>
      <select
        class="st-select ai-model-select"
        value={store.appPrefs.ai.model_id}
        onchange={(e) => void updateAiPrefs({ model_id: (e.currentTarget as HTMLSelectElement).value })}
      >
        {#if aiDiscovery?.models?.length}
          {#each sortAiModels(aiDiscovery.models) as m (m.id)}
            <option value={m.id}>{m.label} ({m.id})</option>
          {/each}
        {:else}
          <option value={store.appPrefs.ai.model_id}>{store.appPrefs.ai.model_id}</option>
        {/if}
      </select>
    </label>
    <label class="field">
      <span>{isEn() ? "Or manual model ID" : "Или ID модели вручную"}</span>
      <input
        type="text"
        value={store.appPrefs.ai.model_id}
        placeholder={platform.caps.local_cli_ai ? "gemini-4-neon-high" : "gpt-4o-mini"}
        onchange={(e) => void updateAiPrefs({ model_id: (e.currentTarget as HTMLInputElement).value.trim() })}
      />
    </label>
  </div>

  {#if effectiveAiProvider !== "agy_cli" && effectiveAiProvider !== "claude_code" && effectiveAiProvider !== "custom_cli" && effectiveAiProvider !== "desktop_relay"}
    <div class="two-col">
      <label class="field">
        <span>API Base URL</span>
        <input
          type="text"
          value={store.appPrefs.ai.api_base_url}
          placeholder={effectiveAiProvider === "ollama" ? "https://ollama.example.com" : "https://api.openai.com/v1"}
          onchange={(e) => void updateAiPrefs({ api_base_url: (e.currentTarget as HTMLInputElement).value.trim() })}
        />
      </label>
      <label class="field">
        <span>API Key</span>
        <div class="st-ctrl">
          <input
            type={aiApiKeyVisible ? "text" : "password"}
            style="flex:1"
            value={store.appPrefs.ai.api_key}
            placeholder={isEn() ? "sk-... (excluded from settings export)" : "sk-... (не попадает в экспорт настроек)"}
            onchange={(e) => void updateAiPrefs({ api_key: (e.currentTarget as HTMLInputElement).value.trim() })}
          />
          <button type="button" class="btn sm" onclick={() => (aiApiKeyVisible = !aiApiKeyVisible)}>
            {aiApiKeyVisible ? (isEn() ? "Hide" : "Скрыть") : (isEn() ? "Show" : "Показать")}
          </button>
        </div>
      </label>
    </div>
  {:else if platform.caps.local_cli_ai && store.appPrefs.ai.provider_kind === "custom_cli"}
    <div class="two-col">
      <label class="field">
        <span>{isEn() ? "CLI executable path" : "Путь к исполняемому файлу CLI"}</span>
        <input
          type="text"
          value={store.appPrefs.ai.custom_cli_path}
          placeholder="C:\Tools\my-agent.exe"
          onchange={(e) => void updateAiPrefs({ custom_cli_path: (e.currentTarget as HTMLInputElement).value.trim() })}
        />
      </label>
      <label class="field">
        <span>{isEn() ? "Launch arguments (optional)" : "Аргументы запуска (опционально)"}</span>
        <input
          type="text"
          value={store.appPrefs.ai.custom_cli_args}
          placeholder="--json"
          onchange={(e) => void updateAiPrefs({ custom_cli_args: (e.currentTarget as HTMLInputElement).value.trim() })}
        />
      </label>
    </div>
  {/if}

  <div class="st-group">
    <div class="st-row">
      <div>
        <div class="st-row-lbl">{isEn() ? "AI Shield (Protected tasks)" : "Защищённый контур (AI Shield)"}</div>
        <div class="st-note">
          {isEn()
            ? "Hide and block edits for tasks, lists, and tags marked with AI Shield."
            : "Не передавать ИИ-агенту и блокировать изменения в списках, метках и задачах с пометкой AI Shield."}
        </div>
      </div>
      <input
        type="checkbox"
        class="p5-switch"
        checked={store.appPrefs.ai.exclude_protected}
        onchange={(e) => void updateAiPrefs({ exclude_protected: (e.currentTarget as HTMLInputElement).checked })}
      />
    </div>
    <div class="st-row">
      <div>
        <div class="st-row-lbl">{isEn() ? "Show reasoning & progress log" : "Показывать рассуждения и лог прогресса"}</div>
        <div class="st-note">
          {isEn()
            ? "Display live model steps and reasoning text inside the AI Assistant."
            : "Отображать шаги выполнения и блок рассуждений внутри AI-ассистента."}
        </div>
      </div>
      <input
        type="checkbox"
        class="p5-switch"
        checked={store.appPrefs.ai.show_reasoning !== false}
        onchange={(e) => void updateAiPrefs({ show_reasoning: (e.currentTarget as HTMLInputElement).checked })}
      />
    </div>
    <div class="st-row">
      <div>
        <div class="st-row-lbl">{isEn() ? "Recent AI requests kept in History" : "Лимит истории AI-запросов"}</div>
        <div class="st-note">
          {isEn()
            ? "Maximum number of pending and processed proposals saved locally (5–200)."
            : "Сколько последних неотработанных и отработанных запросов хранить локально (5–200)."}
        </div>
      </div>
      <input
        type="number"
        min="5"
        max="200"
        style="width:76px;text-align:center;"
        value={store.appPrefs.ai.history_limit ?? 20}
        onchange={(e) => {
          const v = Math.min(200, Math.max(5, Number((e.currentTarget as HTMLInputElement).value) || 20));
          void updateAiPrefs({ history_limit: v });
        }}
      />
    </div>
    {#if platform.caps.local_cli_ai}
      <div class="st-row">
        <div>
          <div class="st-row-lbl">{isEn() ? "Remote AI Relay for mobile" : "Удалённый AI-релей для мобильного"}</div>
          <div class="st-note">
            {isEn()
              ? "Accept and execute phone CLI requests on this PC via the VPS queue."
              : "Принимать и выполнять CLI-запросы с телефона на этом ПК через VPS-очередь."}
          </div>
        </div>
        <input
          type="checkbox"
          class="p5-switch"
          checked={store.appPrefs.ai.remote_relay_enabled !== false}
          onchange={(e) => void updateAiPrefs({ remote_relay_enabled: (e.currentTarget as HTMLInputElement).checked })}
        />
      </div>
      <div class="st-row">
        <div>
          <div class="st-row-lbl">{isEn() ? "Isolated CLI mode (--sandbox)" : "Изолированный режим CLI (--sandbox)"}</div>
          <div class="st-note">
            {isEn()
              ? "Prevents the CLI agent from modifying files outside TickLite Proposal-First."
              : "Запрещает агенту изменять файлы вне контракта Proposal-First в TickLite."}
          </div>
        </div>
        <input
          type="checkbox"
          class="p5-switch"
          checked={store.appPrefs.ai.sandbox_mode}
          onchange={(e) => void updateAiPrefs({ sandbox_mode: (e.currentTarget as HTMLInputElement).checked })}
        />
      </div>
    {/if}
  </div>

  {#if platform.caps.local_cli_ai}
    <label class="field" style="margin-top:6px;">
      <span>{isEn() ? "Optional HTTP/SOCKS proxy for AI CLI (PC only)" : "Опциональный HTTP/SOCKS-прокси для AI CLI (только ПК)"}</span>
      <input
        type="text"
        value={store.appPrefs.ai.cli_proxy_url ?? ""}
        placeholder="http://127.0.0.1:8080"
        onchange={(e) => void updateAiPrefs({ cli_proxy_url: (e.currentTarget as HTMLInputElement).value.trim() || null })}
      />
      <div class="st-note">
        {isEn()
          ? "Leave empty to use system routing (e.g., sing-box). Applied to agy / claude processes as HTTP_PROXY/HTTPS_PROXY/ALL_PROXY; never logged."
          : "Оставьте пустым для системной маршрутизации (например, sing-box). Передаётся в процессы agy / claude как HTTP_PROXY/HTTPS_PROXY/ALL_PROXY; не логируется."}
      </div>
    </label>
  {/if}

  <label class="field" style="margin-top:8px;">
    <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;">
      <span>{isEn() ? "Custom system prompt (role, method, tone · optional)" : "Пользовательский системный промпт (роль, методика, тон · по умолчанию пусто)"}</span>
      {#if (store.appPrefs.ai.custom_system_prompt ?? "").trim()}
        <button
          type="button"
          class="btn sm"
          onclick={() => void updateAiPrefs({ custom_system_prompt: "" })}
        >
          {isEn() ? "Clear" : "Очистить"}
        </button>
      {/if}
    </div>
    <textarea
      rows="4"
      class="ai-custom-sys-prompt"
      value={store.appPrefs.ai.custom_system_prompt ?? ""}
      placeholder={isEn()
        ? "e.g. Keep titles as crisp first physical steps, avoid overloading Today, split complex items into tiny verifiable actions."
        : "Например: «Формулируй заголовки как понятные первые шаги, береги фокус, не перегружай сегодняшний день, дроби сложные дела на мелкие действия»."}
      onchange={(e) => void updateAiPrefs({ custom_system_prompt: (e.currentTarget as HTMLTextAreaElement).value })}
    ></textarea>
  </label>
</div>

<div class="st-card">
  <div class="card-title">{isEn() ? "Remote AI CLI Relay — requirements" : "Удалённый AI-релей с телефона — как это работает"}</div>
  <div class="st-note">
    {isEn()
      ? "Phone CLI Relay runs on your PC: keep the PC powered on (awake), the desktop app running, both devices signed in to the same VPS account, and Remote AI Relay enabled with an authenticated CLI (agy / claude). For 24/7 offline-PC access, switch the phone provider to HTTP API."
      : "Запуск CLI с телефона выполняется вашим ПК: ПК должен быть включён (не в сне), настольное приложение запущено, оба устройства — в одном аккаунте VPS, и включён «Удалённый AI-релей» с авторизованным CLI. Если ПК часто выключен, используйте резервный HTTP API."}
  </div>
</div>

{#if platform.caps.local_mcp_server}
  <details class="st-advanced st-card-adv">
    <summary>{isEn() ? "Advanced: Local MCP Server & JSON Configs (Antigravity, Claude, Cursor)" : "Дополнительно: локальный MCP-сервер и JSON-конфиги (Antigravity, Claude, Cursor)"}</summary>
    <div class="st-adv-body">
      <div class="st-card">
        <div class="card-title">{isEn() ? "Local MCP Server" : "Локальный MCP-сервер"}</div>
        <div class="st-note">
          {#if isEn()}
            Connect AI directly to your tasks, calendar, habits, and Pomodoro with no cloud relay.
            Runs on SQLite WAL alongside the running TickLite app.
          {:else}
            Подключение ИИ напрямую к вашим задачам, календарю, привычкам и Помодоро без облачных прослоек.
            Работает поверх SQLite WAL одновременно с запущенным TickLite.
          {/if}
        </div>

        <div class="st-group">
          <div class="st-row">
            <div>
              <div class="st-row-lbl">{isEn() ? "Enable local HTTP MCP (127.0.0.1)" : "Включить локальный HTTP MCP (127.0.0.1)"}</div>
              <div class="st-note">
                {isEn() ? "Status:" : "Статус:"} {mcpStatus?.running ? (isEn() ? `Active (${mcpStatus.endpoint_url})` : `Активен (${mcpStatus.endpoint_url})`) : (isEn() ? "Disabled (CLI stdio always works without HTTP)" : "Выключен (CLI stdio работает всегда без HTTP)")}
                {#if mcpStatus?.last_error} · <span class="conn-err">{mcpStatus.last_error}</span>{/if}
              </div>
            </div>
            <input
              type="checkbox"
              class="p5-switch"
              checked={store.appPrefs.mcp.enabled}
              onchange={(e) => void updateMcpPrefs({ enabled: (e.currentTarget as HTMLInputElement).checked })}
            />
          </div>
          <div class="st-row">
            <span class="st-row-lbl">{isEn() ? "HTTP MCP port" : "Порт HTTP MCP"}</span>
            <input
              class="st-num"
              type="number"
              min="1024"
              max="65535"
              value={store.appPrefs.mcp.port}
              onchange={(e) => void updateMcpPrefs({ port: Math.max(1024, Math.min(65535, Number((e.currentTarget as HTMLInputElement).value) || 3842)) })}
            />
          </div>
          <div class="st-row">
            <div>
              <div class="st-row-lbl">{isEn() ? "Write mode (Read + Write)" : "Режим записи (Read + Write)"}</div>
              <div class="st-note">{isEn() ? "Read-Only by default. Enable only if you allow AI to create and edit tasks." : "По умолчанию Read-Only. Включайте только если разрешаете ИИ создавать и изменять задачи."}</div>
            </div>
            <input
              type="checkbox"
              class="p5-switch"
              checked={store.appPrefs.mcp.allow_write}
              onchange={(e) => void updateMcpPrefs({ allow_write: (e.currentTarget as HTMLInputElement).checked })}
            />
          </div>
          <div class="st-row">
            <span class="st-row-lbl">{isEn() ? "Bearer token for HTTP MCP" : "Bearer-токен для HTTP MCP"}</span>
            <div class="st-ctrl">
              <input
                type={mcpTokenVisible ? "text" : "password"}
                style="flex:1;min-width:0;max-width:190px"
                value={store.appPrefs.mcp.bearer_token}
                placeholder={isEn() ? "Not set (localhost only)" : "Не задан (только localhost)"}
                onchange={(e) => void updateMcpPrefs({ bearer_token: (e.currentTarget as HTMLInputElement).value.trim() })}
              />
              <button type="button" class="btn sm" onclick={() => (mcpTokenVisible = !mcpTokenVisible)}>
                {mcpTokenVisible ? (isEn() ? "Hide" : "Скрыть") : (isEn() ? "Show" : "Показать")}
              </button>
              <button type="button" class="btn sm" onclick={() => void updateMcpPrefs({ bearer_token: generateRandomBearerToken() })}>
                {isEn() ? "Generate" : "Сгенерировать"}
              </button>
            </div>
          </div>
        </div>
      </div>

      <div class="st-card">
        <div class="card-title">{isEn() ? "Ready-to-use connection configs (MCP JSON)" : "Готовые конфиги подключения (MCP JSON)"}</div>
        <div class="st-subhead">{isEn() ? "1. CLI stdio (recommended for local agents — works even when GUI is closed)" : "1. CLI stdio (рекомендуется для локальных агентов — работает даже при закрытом GUI)"}</div>
        <pre class="mcp-pre">{buildMcpStdioConfigJson()}</pre>
        <div class="btn-row">
          <button
            type="button"
            class="btn sm primary"
            onclick={async () => {
              await navigator.clipboard?.writeText(buildMcpStdioConfigJson());
              store.showToast(isEn() ? "CLI stdio config copied" : "Конфиг CLI stdio скопирован");
            }}
          >
            {isEn() ? "Copy stdio JSON" : "Копировать stdio JSON"}
          </button>
        </div>

        <div class="st-subhead" style="margin-top:8px">2. Streamable HTTP (127.0.0.1)</div>
        <pre class="mcp-pre">{buildMcpHttpConfigJson()}</pre>
        <div class="btn-row">
          <button
            type="button"
            class="btn sm"
            onclick={async () => {
              await navigator.clipboard?.writeText(buildMcpHttpConfigJson());
              store.showToast(isEn() ? "HTTP MCP config copied" : "Конфиг HTTP MCP скопирован");
            }}
          >
            {isEn() ? "Copy HTTP JSON" : "Копировать HTTP JSON"}
          </button>
          <button
            type="button"
            class="btn sm"
            onclick={async () => {
              await navigator.clipboard?.writeText(JEDI_MCP_HOOK_MARKDOWN);
              store.showToast(isEn() ? "Jedi Anchor Hook copied" : "Джедайский Хук скопирован");
            }}
          >
            {t("jediCopyMcpHook")}
          </button>
        </div>
      </div>
    </div>
  </details>
{/if}

<style>
  .ai-custom-sys-prompt {
    resize: vertical;
  }
  .mcp-pre {
    margin: 0;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 8px 10px;
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    color: var(--ink-secondary);
    overflow-x: auto;
    white-space: pre-wrap;
    word-break: break-all;
  }
  .ai-model-select {
    width: 100%;
    min-width: 0;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
