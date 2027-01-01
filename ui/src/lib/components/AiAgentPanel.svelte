<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import {
    api,
    isTauriRuntime,
    sortAiModels,
    type AiModelDto,
    type AiPrefsDto,
    type AiProposalResponseDto,
    type AiRunRecordDto,
    type AiSkillDto,
    type RemoteAiWorkerStatusDto,
  } from "../api";
  import { isEn, t } from "../i18n.svelte";
  import { openParsedTarget } from "../linkParser";
  import { renderMarkdownReadHtml } from "../markdownRender";
  import { platform } from "../platform.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    overlayMode?: boolean;
    replaceDetailMode?: boolean;
    centeredMode?: boolean;
    onSwitchToDetail?: () => void;
  }

  let { overlayMode = false, replaceDetailMode = false, centeredMode = false, onSwitchToDetail }: Props = $props();

  let tab = $state<"assist" | "audit">("assist");
  let historyBucket = $state<"all" | "pending" | "processed">("all");
  let composerExpanded = $state(false);
  let elapsedSec = $state(0);
  let promptText = $state("");
  let selectedScope = $state(store.aiContextScope.scope || "all");
  let selectedModel = $state(store.appPrefs.ai.model_id || "gemini-4-neon-high");
  let selectedEffort = $state<"low" | "medium" | "high" | "xhigh" | "max">(
    store.appPrefs.ai.effort || "medium",
  );
  let availableModels = $state<AiModelDto[]>([]);
  let agyDetected = $state(true);
  let agyPath = $state<string | null>(null);
  let claudeDetected = $state(false);
  let claudePath = $state<string | null>(null);
  let discoveryWarn = $state<string | null>(null);

  let running = $state(false);
  let activeRunId = $state<string | null>(null);
  let progressLog = $state<string[]>([]);
  let errorMsg = $state<string | null>(null);
  let proposal = $state<AiProposalResponseDto | null>(null);
  let lastProposalRef = $state<{ summary: string; opsSummary: string } | null>(null);
  let refineDraft = $state("");
  let refineOpen = $state(false);
  let selectedOps = $state<Record<number, boolean>>({});
  let expandedDiffDetails = $state<Record<number, boolean>>({});
  let expandedAuditRuns = $state<Record<string, boolean>>({});
  let applying = $state(false);
  let runsHistory = $state<AiRunRecordDto[]>([]);
  let showReasoning = $derived(store.appPrefs.ai.show_reasoning !== false);
  // BL-196: Custom AI skills/scenarios CRUD per scope
  let skillEditorOpen = $state(false);
  let editingSkillId = $state<string | null>(null);
  let skillNameDraft = $state("");
  let skillScopeDraft = $state("today");
  let skillPromptDraft = $state("");
  let customSkills = $derived<AiSkillDto[]>(
    [...(store.appPrefs.ai.custom_skills ?? [])].sort((a, b) => (a.sort_order ?? 0) - (b.sort_order ?? 0)),
  );
  let scopedCustomSkills = $derived(
    customSkills.filter((sk) => sk.scope === "all" || sk.scope === selectedScope),
  );
  // BL-205: Batch 3-variant selection per task UID
  let batchVariantPick = $state<Record<string, number>>({});
  let batchKeepOrig = $state<Record<string, boolean>>({});
  let batchCustomTitle = $state<Record<string, string>>({});

  function openNewSkillEditor() {
    editingSkillId = null;
    skillNameDraft = "";
    skillScopeDraft = selectedScope || "today";
    skillPromptDraft = "";
    skillEditorOpen = true;
  }

  function openEditSkill(sk: AiSkillDto) {
    editingSkillId = sk.id;
    skillNameDraft = sk.name;
    skillScopeDraft = sk.scope || "all";
    skillPromptDraft = sk.prompt;
    skillEditorOpen = true;
  }

  async function saveCustomSkill() {
    const nm = skillNameDraft.trim();
    const pr = skillPromptDraft.trim();
    if (!nm || !pr) return;
    const cur = [...customSkills];
    if (editingSkillId) {
      const idx = cur.findIndex((s) => s.id === editingSkillId);
      if (idx >= 0) {
        cur[idx] = { ...cur[idx], name: nm, scope: skillScopeDraft, prompt: pr };
      }
    } else {
      cur.push({
        id: `sk_${Date.now()}_${Math.random().toString(16).slice(2, 6)}`,
        name: nm,
        scope: skillScopeDraft,
        prompt: pr,
        icon: "sparkles",
        sort_order: cur.length > 0 ? Math.max(...cur.map((x) => x.sort_order ?? 0)) + 10 : 10,
      });
    }
    await persistAiPatch({ custom_skills: cur });
    skillEditorOpen = false;
    store.showToast(isEn() ? "Scenario saved" : "Сценарий сохранён");
  }

  async function deleteCustomSkill(id: string) {
    await persistAiPatch({ custom_skills: customSkills.filter((s) => s.id !== id) });
  }

  async function moveCustomSkill(id: string, dir: -1 | 1) {
    const cur = [...customSkills];
    const idx = cur.findIndex((s) => s.id === id);
    const swap = idx + dir;
    if (idx < 0 || swap < 0 || swap >= cur.length) return;
    [cur[idx], cur[swap]] = [cur[swap], cur[idx]];
    const normalized = cur.map((s, i) => ({ ...s, sort_order: (i + 1) * 10 }));
    await persistAiPatch({ custom_skills: normalized });
  }
  // BL-101 post-apply feedback card
  let lastAppliedSummary = $state<{
    runId: string;
    appliedCount: number;
    blockedCount: number;
    firstUid: string | null;
    summary: string;
    changes: Array<{ uid: string | null; title: string; delta: string }>;
  } | null>(null);
  // BL-104 shield modal + multi-select follow-ups refine
  let shieldModalOpen = $state(false);
  let shieldDisableConfirm = $state(false);
  let selectedFollowUps = $state<string[]>([]);
  let pendingApplyWarn = $state(false);
  // BL-106 mobile sheet swipe-down handle
  let sheetStartY = 0;
  let sheetOffset = $state(0);
  function onAiHandleTouchStart(e: TouchEvent) {
    if (!platform.caps.is_mobile || e.touches.length !== 1) return;
    sheetStartY = e.touches[0].clientY;
    sheetOffset = 0;
  }
  function onAiHandleTouchMove(e: TouchEvent) {
    if (!platform.caps.is_mobile || e.touches.length !== 1) return;
    const dy = e.touches[0].clientY - sheetStartY;
    sheetOffset = dy > 0 ? Math.min(220, dy) : 0;
  }
  function onAiHandleTouchEnd() {
    if (!platform.caps.is_mobile) return;
    if (sheetOffset > 70) {
      sheetOffset = 0;
      store.aiPanelOpen = false;
      return;
    }
    sheetOffset = 0;
  }
  function toggleFollowUp(fu: string) {
    if (selectedFollowUps.includes(fu)) {
      selectedFollowUps = selectedFollowUps.filter((x) => x !== fu);
    } else {
      selectedFollowUps = [...selectedFollowUps, fu];
    }
    refineOpen = true;
  }
  let isGeoError = $derived(
    Boolean(errorMsg && /GEO_HINT|User location is not supported|FAILED_PRECONDITION.*location/i.test(errorMsg)),
  );
  let sortedRunsHistory = $derived(
    [...runsHistory].sort((a, b) => (Date.parse(b.created_at) || 0) - (Date.parse(a.created_at) || 0)),
  );
  let pendingRuns = $derived(sortedRunsHistory.filter((r) => r.status === "proposed"));
  let processedRuns = $derived(sortedRunsHistory.filter((r) => r.status !== "proposed"));
  let visibleRuns = $derived(
    historyBucket === "all"
      ? sortedRunsHistory
      : historyBucket === "pending"
        ? pendingRuns
        : processedRuns,
  );
  let restoredScopeSkip: string | null = null;

  let providerLabels = $derived<Record<string, string>>({
    agy_cli: "AGY CLI",
    claude_code: "Claude Code",
    desktop_relay: isEn() ? "PC Relay" : "ПК-релей",
    openai_compat: "OpenAI",
    anthropic: "Claude API",
    gemini: "Gemini",
    ollama: "Ollama",
    custom_cli: "Custom CLI",
  });

  let remoteWorkerStatus = $state.raw<RemoteAiWorkerStatusDto | null>(null);
  let checkingWorker = $state(false);

  let effectiveProviderKind = $derived.by(() => {
    const k = store.appPrefs.ai.provider_kind;
    if (!platform.caps.is_desktop) {
      if (k === "desktop_relay") return "desktop_relay";
      if (k === "agy_cli" || k === "claude_code" || k === "custom_cli") {
        return store.syncConfigured ? "desktop_relay" : "openai_compat";
      }
    }
    return k;
  });
  let isRelayMode = $derived(effectiveProviderKind === "desktop_relay");
  let mobileHttpConfigured = $derived(
    effectiveProviderKind === "ollama" || Boolean((store.appPrefs.ai.api_key ?? "").trim()),
  );
  let providerReady = $derived(
    platform.caps.is_desktop
      ? agyDetected || effectiveProviderKind !== "agy_cli"
      : isRelayMode
        ? Boolean(remoteWorkerStatus?.online)
        : mobileHttpConfigured,
  );
  let providerLabel = $derived(
    isRelayMode && remoteWorkerStatus?.online
      ? `${isEn() ? "PC" : "ПК"}: ${remoteWorkerStatus.device_name || "Desktop"}`
      : providerLabels[effectiveProviderKind] ?? effectiveProviderKind,
  );
  let advisoryHtml = $derived(
    proposal?.diff.advisory_markdown
      ? renderMarkdownReadHtml(proposal.diff.advisory_markdown)
      : "",
  );
  let hasAdvisory = $derived(
    Boolean(
      (proposal?.diff.advisory_markdown ?? "").trim() ||
        (proposal?.diff.insights?.length ?? 0) > 0 ||
        (proposal?.diff.follow_ups?.length ?? 0) > 0,
    ),
  );
  let modelHasEffort = $derived(/-(none|low|medium|high|xhigh|max)$/i.test(selectedModel.trim()));
  let hasCustomSysPrompt = $derived(Boolean((store.appPrefs.ai.custom_system_prompt ?? "").trim()));

  // Live reactive scope ID — never gets stuck on a previous collapsed/switched task!
  let effectiveScopeId = $derived.by((): string | null => {
    if (selectedScope === "selected") {
      return store.aiSelectedUids.slice(0, 15).join(",") || null;
    }
    if (selectedScope === "task") {
      return store.selectedDetail?.uid ?? (store.aiContextScope.scope === "task" ? store.aiContextScope.scopeId : null);
    }
    if (selectedScope === "list") return store.currentView.kind === "list" ? store.currentView.uid : null;
    if (selectedScope === "tag") return store.currentView.kind === "tag" ? store.currentView.uid : null;
    return null;
  });

  // Compact client-side token estimate for prompt + active scope context + schema
  let estContextTokens = $derived.by(() => {
    const baseSchemaPrompt = 420 + Math.ceil((store.appPrefs.ai.custom_system_prompt ?? "").length / 3.2);
    if (selectedScope === "task" && store.selectedDetail) {
      const det = store.selectedDetail;
      const chkLen = det.checklist.reduce((acc, c) => acc + c.title.length + 4, 0);
      const bodyLen = (det.content?.length ?? 0) + det.title.length + chkLen;
      return baseSchemaPrompt + Math.ceil(bodyLen / 3.2) + 90;
    }
    const itemCount = Math.min(store.items.length, 50);
    return baseSchemaPrompt + itemCount * 24 + 120;
  });

  // BL-141: Buffered smooth thinking text (throttled ~140ms, zero flickering 2-char token bursts)
  let rawReasoningBuf = "";
  let bufferedReasoningText = $state("");
  let reasoningFlushTimer: ReturnType<typeof setTimeout> | undefined;
  let thinkingStage = $derived.by(() => {
    const en = isEn();
    if (elapsedSec < 4) return en ? "Analyzing context…" : "Анализирую контекст…";
    if (elapsedSec < 12) return en ? "Planning steps…" : "Продумываю план…";
    if (elapsedSec < 25) return en ? "Preparing structured diff…" : "Готовлю правки…";
    return en ? "Refining recommendations…" : "Уточняю рекомендации…";
  });

  function pushReasoningChunk(line: string) {
    if (!line) return;
    const isShortFragment = line.length <= 6 && !line.includes("\n");
    if (isShortFragment && rawReasoningBuf.length > 0 && !rawReasoningBuf.endsWith("\n")) {
      rawReasoningBuf += line;
    } else {
      rawReasoningBuf = rawReasoningBuf ? `${rawReasoningBuf}\n${line}` : line;
    }
    if (rawReasoningBuf.length > 8000) {
      rawReasoningBuf = rawReasoningBuf.slice(-8000);
    }
    if (!reasoningFlushTimer) {
      reasoningFlushTimer = setTimeout(() => {
        reasoningFlushTimer = undefined;
        bufferedReasoningText = rawReasoningBuf;
      }, 140);
    }
  }

  // BL-142: Human-readable localized action labels & no-op filtering (zero raw English snake_case codes in RU UI)
  function formatOpLabel(op: { op: string; after?: string; changed_fields?: string[] }): string {
    const en = isEn();
    const k = (op.op || "").toLowerCase();
    const mapRu: Record<string, string> = {
      create_task: "Создать задачу",
      create_subtask: "Добавить подзадачу",
      update_task: "Обновить задачу",
      move_task: "Перенести в список",
      set_priority: "Приоритет",
      pin_task: "Закрепить задачу",
      set_schedule: "Расписание",
      batch_reschedule: "Перенести задачи",
      add_tag: "Добавить метку",
      remove_tag: "Убрать метку",
      split_checklist: "Разбить чек-лист",
      set_checklist: "Обновить чек-лист",
      complete_task: "Завершить",
      reopen_task: "Вернуть в работу",
      cancel_task: "Отменить (не буду)",
      create_list: "Создать список",
      create_section: "Создать секцию",
      create_tag: "Создать метку",
      pin_tag: "Закрепить метку",
      create_habit: "Создать привычку",
      update_habit: "Обновить привычку",
      checkin_habit: "Отметить привычку",
      update_focus_config: "Настройки фокуса",
      create_filter: "Создать фильтр",
      create_template: "Создать шаблон",
    };
    const mapEn: Record<string, string> = {
      create_task: "Create task",
      create_subtask: "Add subtask",
      update_task: "Update task",
      move_task: "Move to list",
      set_priority: "Priority",
      pin_task: "Pin task",
      set_schedule: "Schedule",
      batch_reschedule: "Reschedule",
      add_tag: "Add tag",
      remove_tag: "Remove tag",
      split_checklist: "Split checklist",
      set_checklist: "Update checklist",
      complete_task: "Complete",
      reopen_task: "Reopen",
      cancel_task: "Won't do",
      create_list: "Create list",
      create_section: "Create section",
      create_tag: "Create tag",
      pin_tag: "Pin tag",
      create_habit: "Create habit",
      update_habit: "Update habit",
      checkin_habit: "Check in habit",
      update_focus_config: "Focus config",
      create_filter: "Create filter",
      create_template: "Create template",
    };
    return (en ? mapEn : mapRu)[k] ?? op.op.replace(/_/g, " ");
  }

  function scrubRawKeys(text: string): string {
    return text
      .replace(/\bcan_week\b/gi, isEn() ? "This Week" : "На этой неделе")
      .replace(/\bmust_today\b/gi, isEn() ? "Focus Today" : "Главные на сегодня")
      .replace(/\bis_green\b/gi, isEn() ? "Goal marker" : "К цели")
      .replace(/\bjedi_box\b/gi, isEn() ? "section" : "раздел")
      .replace(/\bupdate_task\b/gi, isEn() ? "update" : "обновление")
      .replace(/\bcancel_task\b/gi, isEn() ? "cancel" : "отмена");
  }

  function formatOpChipText(op: { op: string; before: string; after: string }): string {
    const lbl = formatOpLabel(op);
    const k = (op.op || "").toLowerCase();
    const afterClean = scrubRawKeys((op.after || "").trim());
    if (k === "pin_task") {
      return afterClean.toLowerCase().includes("false")
        ? (isEn() ? "Unpin" : "Открепить")
        : (isEn() ? "Pin" : "Закрепить");
    }
    if (k === "set_priority") {
      const m = afterClean.match(/(high|medium|low|none)/i);
      const pv = m ? m[1].toLowerCase() : "";
      if (isEn()) return pv ? `Priority: ${pv}` : lbl;
      const pru: Record<string, string> = { high: "Высокий", medium: "Средний", low: "Низкий", none: "Нет" };
      return pv ? `Приоритет: ${pru[pv] ?? pv}` : lbl;
    }
    if (!afterClean || afterClean === k) return lbl;
    if (k === "update_task") {
      return afterClean.replace(/^Приоритет:\s*/i, "Приоритет: ").replace(/^Закреп:\s*/i, "Закреп: ");
    }
    return `${lbl}: ${afterClean.replace(/^Приоритет:\s*/i, "").replace(/^Закреп:\s*/i, "")}`;
  }

  function isNoOpDiff(op: { allowed: boolean; op: string; before: string; after: string }): boolean {
    if (!op.allowed) return false;
    const b = (op.before || "").trim().toLowerCase();
    const a = (op.after || "").trim().toLowerCase();
    if (b && a && b === a) return true;
    if (b === "без изменений" && (a === op.op.trim().toLowerCase() || a === "без изменений" || !a)) return true;
    return false;
  }

  let effectiveDiffOps = $derived.by(() => {
    if (!proposal) return [];
    return proposal.diff.ops.filter((op) => !isNoOpDiff(op));
  });

  // BL-142: Parse advisory_markdown into logical blocks & attach matching actionable op checkboxes inline
  function parseAdvisoryBlocks(md: string): string[] {
    const lines = md.replace(/\r\n/g, "\n").split("\n");
    const blocks: string[] = [];
    let cur: string[] = [];
    const flush = () => {
      const text = cur.join("\n").trim();
      if (text) blocks.push(text);
      cur = [];
    };
    const isListStart = (l: string) => /^(\s*\d+[.)]\s+|\s*[-*•]\s+)/.test(l);
    const isHeading = (l: string) => /^#{1,4}\s+/.test(l);
    for (const line of lines) {
      if (!line.trim()) {
        flush();
      } else if (isHeading(line)) {
        flush();
        blocks.push(line.trim());
      } else if (isListStart(line) && !/^\s{2,}/.test(line)) {
        flush();
        cur.push(line);
      } else {
        cur.push(line);
      }
    }
    flush();
    return blocks;
  }

  let inlineAdvisoryData = $derived.by(() => {
    const md = (proposal?.diff.advisory_markdown ?? "").trim();
    const allOps = effectiveDiffOps;
    if (!md || allOps.length === 0) {
      return { blocks: [] as Array<{ html: string; ops: typeof allOps }>, unmatchedOps: allOps, hasMatches: false };
    }
    const rawBlocks = parseAdvisoryBlocks(md);
    const norm = (s: string) => s.toLowerCase().replace(/[`*_#\[\]()«»"']/g, "").replace(/\s+/g, " ").trim();
    const assigned = new Set<number>();
    const blocks = rawBlocks.map((bText) => {
      const nb = norm(bText);
      const matched: typeof allOps = [];
      for (const op of allOps) {
        if (!op.allowed || assigned.has(op.index)) continue;
        const uid = (op.target_uid || "").trim().toLowerCase();
        const nt = norm(op.target_title || "");
        const hitUid = uid.length >= 6 && nb.includes(uid);
        const hitTitle = nt.length >= 6 && nb.includes(nt);
        const hitPrefix = nt.length >= 8 && nb.includes(nt.slice(0, 18));
        if (hitUid || hitTitle || hitPrefix) {
          assigned.add(op.index);
          matched.push(op);
        }
      }
      return { html: renderMarkdownReadHtml(bText), ops: matched };
    });
    const unmatchedOps = allOps.filter((op) => !assigned.has(op.index));
    return { blocks, unmatchedOps, hasMatches: assigned.size > 0 };
  });
  let batchVariantOpIndices = $derived.by(() => {
    const s = new Set<number>();
    for (const g of batchVariantGroups) {
      for (const o of g.opts) s.add(o.idx);
    }
    return s;
  });
  let remainingOps = $derived(
    (inlineAdvisoryData.hasMatches ? inlineAdvisoryData.unmatchedOps : effectiveDiffOps).filter(
      (op) => !batchVariantOpIndices.has(op.index),
    ),
  );

  // Reset reasoning buffer when a new run starts
  $effect(() => {
    if (running && elapsedSec === 0) {
      rawReasoningBuf = "";
      bufferedReasoningText = "";
    }
  });

  let batchVariantGroups = $derived.by(() => {
    if (!proposal) return [] as Array<{ uid: string; origTitle: string; opts: Array<{ idx: number; title: string }> }>;
    const byUid = new Map<string, { origTitle: string; opts: Array<{ idx: number; title: string }> }>();
    proposal.changeset.ops.forEach((op, idx) => {
      if (op.op === "update_task" && op.uid && op.title) {
        const d = proposal?.diff.ops.find((x) => x.index === idx);
        if (!d?.allowed) return;
        const entry = byUid.get(op.uid) ?? { origTitle: d.target_title || op.uid, opts: [] };
        entry.opts.push({ idx, title: op.title });
        byUid.set(op.uid, entry);
      }
    });
    return Array.from(byUid.entries())
      .filter(([, v]) => v.opts.length >= 2)
      .map(([uid, v]) => ({ uid, origTitle: v.origTitle, opts: v.opts }));
  });

  function pickBatchVariant(uid: string, chosenIdx: number, allIdxs: number[]) {
    batchVariantPick = { ...batchVariantPick, [uid]: chosenIdx };
    const nextSel = { ...selectedOps };
    for (const idx of allIdxs) {
      nextSel[idx] = idx === chosenIdx;
    }
    selectedOps = nextSel;
  }

  let selectedAllowedCount = $derived.by(() => {
    if (!proposal) return 0;
    return effectiveDiffOps.filter((op) => op.allowed && selectedOps[op.index] !== false).length;
  });

  let jediEnabled = $derived((store.appPrefs.jedi_mode ?? "off") !== "off");

  let quickActions = $derived.by(() => {
    const en = isEn();
    if (jediEnabled) {
      const mustLim = Math.max(1, store.appPrefs.jedi_must_today_limit ?? 3);
      const mustCnt = store.jediMetrics?.must_today_count ?? store.items.length;
      if (selectedScope === "today") {
        return en
          ? [
              {
                icon: "sun",
                label:
                  mustCnt > mustLim
                    ? `Unload Focus Today (${mustCnt} → ${mustLim})`
                    : "Build calm daily plan (1–3 priorities)",
                sub: "Keep only what matters today and move the rest to This Week",
                prompt: `Review Today's list: keep at most ${mustLim} main priorities (including 1 🟢 goal-moving task for the morning) and move secondary items to "This Week". Never delete tasks. Do not mention internal JSON keys in text.`,
              },
              {
                icon: "sparkles",
                label: "Pick 1 goal-moving task for morning",
                sub: "Mark ONLY 1 meaningful task (no bulk reshuffling)",
                prompt:
                  "Read my wishlist/goals note if present and choose EXACTLY 1 genuine 🟢 goal-moving task for the first 15–30 minutes of the morning. Propose AT MOST 1–2 operations (ONLY mark that single chosen task as goal-moving and place it in Focus Today). Do NOT modify, move, or rephrase any other tasks.",
              },
              {
                icon: "edit",
                label: "Simplify stuck tasks (first step)",
                sub: "Rewrite vague wording into easy 10–15 min physical actions",
                prompt:
                  "Find up to 3 vague or carried-over tasks in Today and rewrite them into concrete 10–15 minute physical first steps with fresh wording. Do not mention internal field names.",
              },
              {
                icon: "ban",
                label: "Prune old tails (-10%)",
                sub: "Suggest safe Won't Do (with reason) or Incubator moves",
                prompt:
                  "Identify stale, low-value tasks and propose cancelling them with a short reason or moving them to Incubator (never delete!).",
              },
            ]
          : [
              {
                icon: "sun",
                label:
                  mustCnt > mustLim
                    ? `Разгрузить «Главные на сегодня» (${mustCnt} → ${mustLim})`
                    : "Собрать спокойный план дня (1–3 главных)",
                sub: "Оставить действительно важное, остальное перенести на неделю",
                prompt: `Разгрузи «Главные на сегодня» до ${mustLim} задач (включая 1 дело «🟢 К цели» на утро). Остальное перенеси в раздел «На этой неделе». Ничего не удаляй и не пиши технические ключи в тексте.`,
              },
              {
                icon: "sparkles",
                label: "Выбрать 1 дело «К цели» на утро",
                sub: "Отметит ТОЛЬКО 1 задачу (без массовой перетасовки списка)",
                prompt:
                  "Сверься с заметкой целей/желаний (если есть) и выбери РОВНО 1 задачу «🟢 К цели» на первые 15–30 минут утра. Предложи СТРОГО 1–2 операции (только отметить эту одну выбранную задачу флагом цели и поставить в «Главные на сегодня»). НЕ трогай и НЕ переноси остальные задачи.",
              },
              {
                icon: "edit",
                label: "Упростить зависшие задачи (первый шаг)",
                sub: "Переписать размытые дела в понятное действие на 10–15 мин",
                prompt:
                  "Найди до 3 размытых или застоявшихся задач и перепиши их другими словами в простой физический первый шаг на 10–15 мин. Не используй технические имена полей в тексте.",
              },
              {
                icon: "ban",
                label: "Проредить старые хвосты (-10%)",
                sub: "Предложить отмену («Не буду») с причиной или перенос в Инкубатор",
                prompt:
                  "Выдели устаревшие или потерявшие ценность задачи и предложи мягко отменить их с короткой причиной или перенести в Инкубатор (без удалений!).",
              },
            ];
      }
      if (selectedScope === "projects" || (selectedScope === "task" && store.selectedDetail?.kind !== "note")) {
        return en
          ? [
              {
                icon: "subtask",
                label: "Extract 1 immediate next step",
                sub: "Pick a concrete 10–20 min action for this week",
                prompt:
                  "Extract 1–2 concrete, unblocked physical next steps (10–20 min) for this week as subtasks or updated task wording.",
              },
              {
                icon: "shield",
                label: "Reluctant to start — check why",
                sub: "Spot hidden fear, missing clarity, or fatigue calmly",
                prompt:
                  "Analyze resistance and hesitation around this task/project calmly (check fatigue first, then hidden risks/assumptions via clear if-then-because logic). Return structured Markdown.",
              },
              {
                icon: "sliders",
                label: "Weigh pros and risks of decision",
                sub: "Balanced 4 positive / 4 negative consequences (save as Note)",
                prompt:
                  "Evaluate this decision with 4 plausible positive and 4 negative consequences, plus arguments for and against each. Return clear Markdown suitable for saving as a Note.",
              },
            ]
          : [
              {
                icon: "subtask",
                label: "Вытащить 1 ближайший шаг",
                sub: "Конкретное простое действие на 10–20 мин на эту неделю",
                prompt:
                  "Выдели 1–2 простых конкретных ближайших шага (на 10–20 мин) на эту неделю — в виде подзадач или понятной формулировки задачи.",
              },
              {
                icon: "shield",
                label: "Не хочется браться — разобрать причину",
                sub: "Спокойно проверить усталость, страхи и логику без чувства вины",
                prompt:
                  "Спокойно разбери, почему не хочется браться за эту задачу/проект: сначала проверь возможную усталость, затем скрытые риски и предположения (связка «Если…, то…, потому что…»). Верни структурированный Markdown.",
              },
              {
                icon: "sliders",
                label: "Взвесить плюсы и риски решения",
                sub: "Сбалансированный разбор (4 плюса / 4 риска) для сохранения в Заметку",
                prompt:
                  "Разбери решение: сформулируй 4 вероятных плюса и 4 риска с аргументами «за» и «против». Верни чистый Markdown, удобный для сохранения в Заметку.",
              },
            ];
      }
      if (selectedScope === "inbox") {
        return en
          ? [
              {
                icon: "inbox",
                label: "Process oldest Inbox items (1 → N)",
                sub: "Clear actions, projects (+1 step), or Incubator",
                prompt:
                  "Process the oldest Inbox items: turn actionable ones into concrete 10–15 min steps, multi-step ones into projects (+1 step), and books/articles/ideas into Incubator.",
              },
              {
                icon: "tag",
                label: "Sort into buckets & tags",
                sub: "Assign realistic boxes without overloading Today",
                prompt:
                  "Organize Inbox items across Focus Today (max 3 total), This Week, Later, and Incubator with clean tags. Never delete items; mark obsolete ones as Won't Do with a short reason.",
              },
            ]
          : [
              {
                icon: "inbox",
                label: "Разобрать старейшие входящие (1 → N)",
                sub: "Понятные шаги, проекты (+1 шаг) или в Инкубатор",
                prompt:
                  "Разбери старейшие записи Входящих: действия перепиши в понятные шаги на 10–15 мин, многошаговое — в проекты (+1 шаг), книги/статьи/идеи — в Инкубатор.",
              },
              {
                icon: "tag",
                label: "Разложить по шагам и убрать идеи в Инкубатор",
                sub: "Не перегружать «Главные на сегодня» и ничего не удалять",
                prompt:
                  "Распредели записи Входящих между «На этой неделе», «Позже» и Инкубатором (в «Главные на сегодня» — не больше 3 дел всего). Ничего не удаляй, устаревшее отмечай как «Не буду» с короткой причиной.",
              },
            ];
      }
      if (selectedScope === "notes" || (selectedScope === "task" && store.selectedDetail?.kind === "note")) {
        return en
          ? [
              {
                icon: "sliders",
                label: "Weigh pros and risks of decision",
                sub: "Balanced 4+/4- analysis to keep in a Note",
                prompt:
                  "Analyze the decision in these notes with 4 positive and 4 negative plausible outcomes plus pros/cons. Return structured Markdown.",
              },
              {
                icon: "check-square",
                label: "Extract 1–2 concrete steps",
                sub: "Only real actions — preserve all links and facts",
                prompt:
                  "Read carefully, preserve every link/path, summarize the core idea in plain Markdown, and extract only 1–2 concrete actionable next steps.",
              },
              {
                icon: "shield",
                label: "Check logic of arguments",
                sub: "Spot weak assumptions or missing middle steps",
                prompt:
                  "Audit the key claims in this note for hidden assumptions, cause-effect gaps, and logical errors. Keep tone calm and constructive.",
              },
            ]
          : [
              {
                icon: "sliders",
                label: "Взвесить плюсы и риски решения",
                sub: "Сбалансированный разбор (4+/4−) для сохранения в Заметку",
                prompt:
                  "Проанализируй решение в заметке: 4 вероятных плюса и 4 риска с аргументами «за» и «против». Верни структурированный Markdown.",
              },
              {
                icon: "check-square",
                label: "Выделить 1–2 конкретных шага из заметки",
                sub: "Сохранить все ссылки и факты, вытянув только реальные действия",
                prompt:
                  "Сохрани все ссылки и пути, подведи суть в коротком разборе и предложи 1–2 конкретных первых шага только там, где нужно действие.",
              },
              {
                icon: "shield",
                label: "Проверить логику аргументов",
                sub: "Найти скрытые допущения и пропущенные шаги плана",
                prompt:
                  "Бережно проверь ключевые тезисы заметки на скрытые допущения, подмену причин и пропущенные промежуточные шаги.",
              },
            ];
      }
      if (selectedScope === "habits") {
        return en
          ? [
              {
                icon: "sparkles",
                label: "Pick 1 gentle experiment for this week",
                sub: "Small, guilt-free adjustment — no harsh streaks",
                prompt:
                  "Review my habits and suggest 1 tiny, calm experiment for the coming week (zero guilt, focus on rest, energy, and digital hygiene).",
              },
            ]
          : [
              {
                icon: "sparkles",
                label: "Подобрать 1 мягкий эксперимент на неделю",
                sub: "Маленький спокойный шаг без жёстких серий и чувства вины",
                prompt:
                  "Посмотри мои привычки и предложи 1 маленький спокойный эксперимент на эту неделю (без чувства вины, с опорой на сон, отдых и снижение шума).",
              },
            ];
      }
      if (selectedScope === "statistics") {
        return en
          ? [
              {
                icon: "ban",
                label: "Prune 10% oldest tasks",
                sub: "Safely mark stale backlog as Won't Do or move to Incubator",
                prompt:
                  "Propose a calm -10% pruning plan for my oldest tasks (mark as Won't Do with a short reason or move to Incubator, never delete).",
              },
              {
                icon: "bar-chart",
                label: "Balance weekly inflow & outflow",
                sub: "Plain summary of trends (no daily noise panic)",
                prompt:
                  "Review weekly inflow/outflow balance and backlog age trends. Give 2–3 calm, practical suggestions without daily noise overreaction.",
              },
            ]
          : [
              {
                icon: "ban",
                label: "Проредить 10% самых старых задач",
                sub: "Бережно убрать балласт в «Не буду» или Инкубатор",
                prompt:
                  "Предложи спокойный план прореживания 10% самых старых задач (отметить как «Не буду» с причиной или перенести в Инкубатор, без удалений).",
              },
              {
                icon: "bar-chart",
                label: "Сбалансировать приток и отток недели",
                sub: "Короткий вывод по тренду недели без тревоги от дневных скачков",
                prompt:
                  "Разбери баланс притока/оттока за неделю и возраст списка. Дай 2–3 спокойные практичные рекомендации.",
              },
            ];
      }
    }
    if (selectedScope === "task" && store.selectedDetail) {
      const det = store.selectedDetail;
      const chkCount = det.checklist.length;
      if (chkCount > 0) {
        return en
          ? [
              {
                icon: "layers",
                label: `Group & clean checklist (${chkCount})`,
                sub: "Merge duplicates and order by phases (set_checklist)",
                prompt:
                  "Group the current task's checklist by logical phases, remove duplicates, and return the updated list via set_checklist (checklist_mode: 'replace').",
              },
              {
                icon: "subtask",
                label: "Promote steps to subtasks",
                sub: "Create child subtasks (create_subtask) with priorities",
                prompt:
                  "Convert the key stages of this task into child subtasks using create_subtask with sensible priorities and schedules.",
              },
              {
                icon: "edit",
                label: "Atomic first step + structure",
                sub: "Clear verb title and clean notes without losing links",
                prompt:
                  "Rewrite the title as a concrete 15-25 minute first physical step and structure the description cleanly while preserving all URLs and paths.",
              },
              {
                icon: "shield",
                label: "Spot risks & dependencies",
                sub: "Advisory breakdown with blockers and follow-up steps",
                prompt:
                  "Analyze this task for hidden risks, blockers, missing prerequisites, and estimate effort in Pomodoros. Return advisory_markdown, insights, and follow_ups.",
              },
            ]
          : [
              {
                icon: "layers",
                label: `Сгруппировать и почистить чек-лист (${chkCount})`,
                sub: "Объединить дубли, упорядочить по фазам (set_checklist)",
                prompt:
                  "Сгруппируй пункты чек-листа текущей задачи по логическим этапам, убери дубли и верни обновлённый список через set_checklist (checklist_mode: 'replace').",
              },
              {
                icon: "subtask",
                label: "Вынести этапы в подзадачи",
                sub: "Создать дочерние подзадачи (create_subtask) с приоритетами",
                prompt:
                  "Преобразуй ключевые этапы текущей задачи в отдельные дочерние подзадачи через create_subtask со сроками, длительностью и приоритетами.",
              },
              {
                icon: "edit",
                label: "Атомарный первый шаг + структура",
                sub: "Чёткий глагол в заголовке и ясная структура заметки без потери ссылок",
                prompt:
                  "Сделай заголовок задачи конкретным понятным первым действием (на 15–25 минут старта) и аккуратно структурируй описание, сохранив все ссылки и пути.",
              },
              {
                icon: "shield",
                label: "Найти риски, зависимости и оценку",
                sub: "Подробный разбор блокеров и оценка в Помодоро (advisory)",
                prompt:
                  "Оцени риски, скрытые зависимости, возможные блокеры и трудоёмкость текущей задачи в Помодоро. Верни подробный advisory_markdown, insights и follow_ups.",
              },
            ];
      }
      return en
        ? [
            {
              icon: "check-square",
              label: "Break down into checklist",
              sub: "5-7 concrete verifiable steps (split_checklist)",
              prompt:
                "Break the current task into 5-7 concrete, verifiable checklist steps using split_checklist.",
            },
            {
              icon: "file-text",
              label: "Extract actions from notes",
              sub: "Turn hidden obligations into subtasks or tasks",
              prompt:
                "Inspect the note/description of this task and extract every hidden actionable item into create_subtask or create_task ops.",
            },
            {
              icon: "pomodoro",
              label: "Prep 25-min sprint",
              sub: "Achievable 25-min outcome + 3 starter steps",
              prompt:
                "Clarify the title as an achievable 25-minute Pomodoro result (update_task) and add a crisp 3-step starter checklist (set_checklist).",
            },
            {
              icon: "sliders",
              label: "Auto-tag, prioritize & schedule",
              sub: "Assign optimal list, priority, #tags, and due window",
              prompt:
                "Recommend the best list, priority, #tags, and realistic start_at/due_at with reminder for this task.",
            },
          ]
        : [
            {
              icon: "check-square",
              label: "Разбить на атомарный чек-лист",
              sub: "5–7 конкретных проверяемых шагов (split_checklist)",
              prompt:
                "Разбей текущую задачу на 5–7 максимально конкретных и проверяемых шагов чек-листа (через split_checklist).",
            },
            {
              icon: "file-text",
              label: "Вытянуть задачи из описания",
              sub: "Превратить скрытые обязательства текста в подзадачи",
              prompt:
                "Изучи заметку/описание текущей задачи и выдели из текста все скрытые отдельные действия в подзадачи (create_subtask) или задачи (create_task).",
            },
            {
              icon: "pomodoro",
              label: "Подготовить спринт на 25 мин",
              sub: "Достижимый результат Помодоро + 3 стартовых шага",
              prompt:
                "Уточни заголовок как достижимый 25-минутный результат Помодоро (update_task) и добавь короткий стартовый чек-лист из 3 шагов (set_checklist).",
            },
            {
              icon: "sliders",
              label: "Назначить срок, список и #метки",
              sub: "Авторазметка приоритета, списка, длительности и напоминаний",
              prompt:
                "Подбери подходящий список, приоритет, #метки и реалистичный срок start_at/due_at с напоминанием для текущей задачи.",
            },
          ];
    }

    if (selectedScope === "today") {
      return en
        ? [
            {
              icon: "sun",
              label: "Top-3 leverage plan + pin",
              sub: "Pick 3 highest-impact tasks and pin them for today",
              prompt:
                "Analyze Today's tasks: select the 3 highest-leverage items (set_priority: high, pin_task: true) and summarize a realistic execution order in advisory_markdown.",
            },
            {
              icon: "chevron-right",
              label: "Offload overload to next days",
              sub: "Batch-reschedule lower-priority tasks over 3-5 days",
              prompt:
                "Trim Today to a realistic 5-6 tasks: move secondary items to tomorrow and the next 3-5 days using batch_reschedule or set_schedule.",
            },
            {
              icon: "clock",
              label: "Time-block Today with buffers",
              sub: "Assign start_at/due_at windows with 15-min gaps",
              prompt:
                "Schedule Today's key tasks into concrete time slots (set_schedule with start_at and due_at, >=15 min buffers), starting with deep work.",
            },
            {
              icon: "check-circle",
              label: "Cleanup duplicates & vague items",
              sub: "Cancel stale noise, clarify titles via update_task",
              prompt:
                "Find duplicates, outdated, or vague tasks in Today: propose cancel_task for obsolete noise and crisp action verbs via update_task.",
            },
          ]
        : [
            {
              icon: "sun",
              label: "Фокус дня: Топ-3 рычага + закреп",
              sub: "Выделить 3 главных приоритета дня и реалистичный порядок",
              prompt:
                "Проанализируй задачи на Сегодня: выбери 3 самые рычаговые (set_priority: high, pin_task: true), остальные расставь без ложной срочности и добавь план дня в advisory_markdown.",
            },
            {
              icon: "chevron-right",
              label: "Разгрузить сегодняшний завал",
              sub: "Массово перенести второстепенное на 3–5 дней (batch_reschedule)",
              prompt:
                "Разгрузи сегодняшний день до реалистичного объёма (5–6 задач): второстепенные перенеси на завтра и ближайшие 3–5 дней через batch_reschedule или set_schedule.",
            },
            {
              icon: "clock",
              label: "Тайм-блокинг дня без перегруза",
              sub: "Расставить start_at и due_at по окнам дня с буферами",
              prompt:
                "Распредели ключевые задачи сегодняшнего дня по времени (set_schedule с start_at и due_at, минимум 15 минут буфера между блоками), начиная со сложных задач.",
            },
            {
              icon: "check-circle",
              label: "Быстрая зачистка: дубли и хвосты",
              sub: "Убрать балласт (cancel_task) и уточнить заголовки (update_task)",
              prompt:
                "Найди в сегодняшнем списке дубликаты, устаревшие или размытые задачи: неактуальные предложи отменить через cancel_task, а оставшиеся переформулируй через update_task.",
            },
          ];
    }

    if (selectedScope === "tomorrow") {
      return en
        ? [
            {
              icon: "sunrise",
              label: "Balance tomorrow's workload",
              sub: "Cap at 5 realistic tasks and move extras safely",
              prompt:
                "Review Tomorrow's tasks: balance them to 4-5 realistic items, move overflow with batch_reschedule, and propose morning top priorities.",
            },
            {
              icon: "clock",
              label: "Pre-plan morning deep work",
              sub: "Block 09:00-12:00 for the hardest priority task",
              prompt:
                "Set concrete morning time slots (set_schedule) for Tomorrow's hardest tasks and group light errands for afternoon.",
            },
            {
              icon: "check-square",
              label: "Prep starter checklists",
              sub: "Add 3 quick starter steps to ambiguous tasks",
              prompt:
                "Find vague or large tasks scheduled for Tomorrow and add 3-step starter checklists (set_checklist) so I can start instantly.",
            },
          ]
        : [
            {
              icon: "sunrise",
              label: "Сбалансировать нагрузку на завтра",
              sub: "Оставить 4–5 выполнимых задач, лишнее сдвинуть (batch_reschedule)",
              prompt:
                "Проверь задачи на Завтра: оставь реалистичный объём (4–5 задач), лишнее перенеси через batch_reschedule на следующие дни и предложи утренний фокус.",
            },
            {
              icon: "clock",
              label: "Запланировать утренний Deep Work",
              sub: "Поставить главную задачу на утро, рутину — на день",
              prompt:
                "Назначь конкретные утренние слоты (set_schedule) для самых сложных задач на Завтра, а мелкие дела перенеси на вторую половину дня.",
            },
            {
              icon: "check-square",
              label: "Подготовить стартовые чек-листы",
              sub: "Добавить 3 лёгких шага к крупным задачам завтрашнего дня",
              prompt:
                "Найди крупные или размытые задачи на Завтра и добавь к ним короткий стартовый чек-лист из 3 шагов (set_checklist).",
            },
          ];
    }

    if (selectedScope === "overdue") {
      return en
        ? [
            {
              icon: "rotate-ccw",
              label: "Smart overdue triage",
              sub: "Split into Today, reschedule week, or cancel stale",
              prompt:
                "Triage all overdue tasks: keep max 3 urgent for Today (set_schedule), spread salvageable items across the next 5 days (batch_reschedule), and propose cancel_task for obsolete ones.",
            },
            {
              icon: "check-square",
              label: "Unstick chronically delayed tasks",
              sub: "Rewrite into tiny 10-min entry steps (update_task)",
              prompt:
                "Identify why overdue items look stuck, rewrite vague titles into effortless 10-minute first actions via update_task, and explain insights in advisory_markdown.",
            },
            {
              icon: "ban",
              label: "Bankruptcy audit (cancel noise)",
              sub: "Highlight zero-ROI tasks safe to cancel",
              prompt:
                "Audit overdue tasks for outdated low-value backlog noise: propose cancel_task only for clearly obsolete items and list reasoning in insights.",
            },
          ]
        : [
            {
              icon: "rotate-ccw",
              label: "Умный триаж просрочки",
              sub: "До 3 срочных на Сегодня, остальное — по дням или отмена",
              prompt:
                "Разбери просроченные задачи: оставь до 3 действительно срочных на Сегодня, остальные распредели на ближайшие 5 дней (batch_reschedule / set_schedule), а явно устаревшее предложи отменить (cancel_task).",
            },
            {
              icon: "check-square",
              label: "Сдвинуть хронические зависания",
              sub: "Переписать страшные формулировки в микрошаг на 10 мин",
              prompt:
                "Выяви задачи, которые буксуют дольше всех, перепиши их заголовки в лёгкий первый шаг на 10 минут (update_task) и опиши наблюдения в advisory_markdown.",
            },
            {
              icon: "ban",
              label: "Ревизия балласта (кандидаты в отмену)",
              sub: "Безопасно отфильтровать неактуальный шум через cancel_task",
              prompt:
                "Проведи ревизию просрочки: выдели задачи с нулевой ценностью/устаревшие, предложи только cancel_task (не удаление) и обоснуй в insights.",
            },
          ];
    }

    if (selectedScope === "next7_days") {
      return en
        ? [
            {
              icon: "calendar-week",
              label: "Balance 7-day load",
              sub: "Even out daily spikes (3-5 key items/day)",
              prompt:
                "Analyze task distribution over the next 7 days and rebalance via set_schedule/batch_reschedule so each day holds 3-5 realistic priorities.",
            },
            {
              icon: "flag",
              label: "Spot deadline conflicts & prep",
              sub: "Create early prep subtasks 1-2 days ahead",
              prompt:
                "Find the biggest deadlines this week, highlight conflict risks in insights, and create prep subtasks or earlier slots 1-2 days beforehand.",
            },
            {
              icon: "tag",
              label: "Batch by context #tags",
              sub: "Assign consistent tags (#calls, #code, #errands)",
              prompt:
                "Tag the next 7 days of tasks with consistent context #tags using add_tag so similar tasks can be batched together.",
            },
            {
              icon: "sliders",
              label: "Clarify vague weekly tasks",
              sub: "Rewrite abstract items via update_task",
              prompt:
                "Rewrite vague weekly tasks into clear physical actions using update_task and flag any missing due times.",
            },
          ]
        : [
            {
              icon: "calendar-week",
              label: "Сбалансировать нагрузку на 7 дней",
              sub: "Выровнять число задач по дням (3–5 ключевых в день)",
              prompt:
                "Проанализируй распределение задач на ближайшие 7 дней и выровняй нагрузку через set_schedule / batch_reschedule, чтобы в каждом дне оставалось 3–5 ключевых задач без перегруза.",
            },
            {
              icon: "flag",
              label: "Выявить конфликты и сроки недели",
              sub: "Создать подготовительные подзадачи за 1–2 дня до дедлайна",
              prompt:
                "Найди самые крупные дедлайны и конфликты недели (опиши в insights) и создай подготовительные подзадачи или ранние слоты за 1–2 дня до срока.",
            },
            {
              icon: "tag",
              label: "Сгруппировать батчи по #меткам",
              sub: "Присвоить контекстные #метки (add_tag) для пакетной работы",
              prompt:
                "Разметь задачи на 7 дней едиными контекстными #метками (add_tag) и приоритетами, чтобы их можно было закрывать тематическими сериями.",
            },
            {
              icon: "sliders",
              label: "Гигиена и оценка длительности",
              sub: "Уточнить расплывчатые названия через update_task",
              prompt:
                "Переформулируй расплывчатые задачи недели в чёткие физические действия (update_task) и проставь реалистичную длительность там, где время не задано.",
            },
          ];
    }

    if (selectedScope === "calendar") {
      return en
        ? [
            {
              icon: "calendar",
              label: "Time-block untimed tasks",
              sub: "Find free slots avoiding external events",
              prompt:
                "Find all-day tasks without specific times and propose conflict-free start_at/due_at slots avoiding external_events_14d.",
            },
            {
              icon: "clock",
              label: "Fix overlaps & add buffers",
              sub: "Shift lower-priority blocks leaving 15-30m gaps",
              prompt:
                "Inspect the calendar for overlapping or back-to-back tasks: shift less critical items via set_schedule to leave 15-30 minute recovery buffers.",
            },
            {
              icon: "sunrise",
              label: "Deep Work AM, routine PM",
              sub: "Move demanding tasks into 09:00-13:00 peak window",
              prompt:
                "Move complex/high-priority dated tasks into morning peak hours (09:00-13:00) and push light routine errands to the afternoon.",
            },
            {
              icon: "rotate-ccw",
              label: "Slot overdue into free windows",
              sub: "Place stale tasks evenly across next 5 days",
              prompt:
                "Take overdue items and place them into open slots over the next 5 days (set_schedule); propose cancel_task only for obsolete noise.",
            },
          ]
        : [
            {
              icon: "calendar",
              label: "Затаймблочить задачи без времени",
              sub: "Подобрать свободные слоты с учётом внешних событий",
              prompt:
                "Найди задачи с датой без конкретного времени (all_day) и предложи для ключевых из них точные временные слоты start_at/due_at без накладок на external_events_14d.",
            },
            {
              icon: "clock",
              label: "Устранить накладки и добавить буферы",
              sub: "Разнести пересекающиеся задачи (буфер 15–30 мин)",
              prompt:
                "Проверь расписание в календаре на накладки по времени и тесные стыки: сдвинь менее критичные задачи через set_schedule, оставив буферы по 15–30 минут.",
            },
            {
              icon: "sunrise",
              label: "План дня: Deep Work утром, рутина днём",
              sub: "Перенести сложные задачи в утреннее окно 09:00–13:00",
              prompt:
                "Проанализируй задачи с датами и перемести наиболее сложные/приоритетные на утренние часы (09:00–13:00), а мелкую рутину — во вторую половину дня.",
            },
            {
              icon: "rotate-ccw",
              label: "Встроить просрочку в свободные окна",
              sub: "Распределить зависшие задачи на ближайшие 5 дней",
              prompt:
                "Возьми просроченные задачи и распредели их в свободные слоты календаря на ближайшие 5 дней (set_schedule), отменив явно устаревшее через cancel_task.",
            },
          ];
    }

    if (selectedScope === "pomodoro") {
      return en
        ? [
            {
              icon: "pomodoro",
              label: "Build sprint queue (4-6 Pomo)",
              sub: "Pick top tasks & add 25-min checklists",
              prompt:
                "Build a focused sprint queue: choose 3-5 highest-impact tasks (set_priority: high, pin_task: true) and add a crisp 25-min checklist (split_checklist).",
            },
            {
              icon: "sliders",
              label: "Tune focus intervals",
              sub: "Optimize Pomodoro length, breaks & pink noise",
              prompt:
                "Analyze recent_focus_sessions and focus_config: recommend optimal Pomodoro/break durations and propose update_focus_config (plus reasoning in advisory_markdown).",
            },
            {
              icon: "subtask",
              label: "Slice elephants into 25m sprints",
              sub: "Break daunting tasks into single-Pomo subtasks",
              prompt:
                "Find the largest stalled tasks and break them into 25-50 minute subtasks via create_subtask to eliminate startup friction.",
            },
            {
              icon: "ban",
              label: "Unstick stalled focus items",
              sub: "Rewrite entry step via update_task or cancel",
              prompt:
                "Find tasks with no progress: propose a tiny first-Pomodoro title via update_task or cancel_task if obsolete.",
            },
          ]
        : [
            {
              icon: "pomodoro",
              label: "Собрать спринт-очередь (4–6 Помо)",
              sub: "Отобрать главные задачи и добавить 25-мин чек-листы",
              prompt:
                "Сформируй оптимальную очередь фокуса: выбери 3–5 задач с максимальным эффектом (set_priority: high, pin_task: true) и добавь для каждой понятный 25-мин чек-лист (split_checklist).",
            },
            {
              icon: "sliders",
              label: "Настроить интервалы фокуса",
              sub: "Подобрать длину Помо, перерывов и розовый шум (update_focus_config)",
              prompt:
                "Проанализируй recent_focus_sessions и focus_config: порекомендуй оптимальные интервалы Помо/перерывов и дневную цель через update_focus_config с обоснованием в advisory_markdown.",
            },
            {
              icon: "subtask",
              label: "Нарезать «слонов» на 25-мин спринты",
              sub: "Разбить пугающие объёмные задачи на подзадачи (create_subtask)",
              prompt:
                "Найди самые крупные или давно висящие задачи и разбей их на конкретные подзадачи длительностью ровно 25–50 минут (create_subtask), чтобы снизить сопротивление старту.",
            },
            {
              icon: "ban",
              label: "Расчистить зависшие задачи без прогресса",
              sub: "Микрошаг первого Помодоро (update_task) или отмена",
              prompt:
                "Найди задачи, которые давно не двигаются: предложи понятный микрошаг первого Помодоро (update_task) или отмену через cancel_task.",
            },
          ];
    }

    if (selectedScope === "habits") {
      return en
        ? [
            {
              icon: "bar-chart",
              label: "Audit streaks & drop-offs",
              sub: "Diagnose weak days and adjust goals (update_habit)",
              prompt:
                "Audit my habits' last_7_days and streaks: explain drop-offs in advisory_markdown, suggest smaller realistic targets via update_habit, and list insights.",
            },
            {
              icon: "check-circle",
              label: "Quick check-in completed today",
              sub: "Log today's habit progress (checkin_habit)",
              prompt:
                "Review which habits are still unchecked today and propose a realistic MVP check-in plan (checkin_habit only when requested; otherwise update_habit reminders/goals).",
            },
            {
              icon: "plus",
              label: "Design a new keystone habit",
              sub: "Create a compact high-leverage habit (create_habit)",
              prompt:
                "Based on my existing habits and open workload, design 1-2 simple keystone habits using create_habit with clear minimal goals and reminders.",
            },
            {
              icon: "bell",
              label: "Embed reminders & clear conflicts",
              sub: "Update habit reminders and shift clashing tasks",
              prompt:
                "Optimize habit reminder_times via update_habit and move conflicting routine tasks to mid-day slots via set_schedule.",
            },
          ]
        : [
            {
              icon: "bar-chart",
              label: "Аудит серий и провалов",
              sub: "Разобрать слабые привычки и скорректировать цели (update_habit)",
              prompt:
                "Проведи аудит привычек (last_7_days и current_streak): объясни причины провалов в advisory_markdown, предложи посильные цели и напоминания через update_habit.",
            },
            {
              icon: "sun",
              label: "MVP-поддержка на сложный день",
              sub: "Уменьшить порог входа (update_habit) + рутинные чек-листы",
              prompt:
                "Для самых сложных привычек предложи минимальный 2-минутный вариант в description (update_habit) или поддерживающую задачу-рутину с чек-листом.",
            },
            {
              icon: "plus",
              label: "Создать опорную новую привычку",
              sub: "Добавить 1–2 рычаговые привычки (create_habit)",
              prompt:
                "С учётом текущих привычек и загрузки предложи 1–2 простые опорные привычки через create_habit с реалистичной целью и удобным графиком.",
            },
            {
              icon: "bell",
              label: "Настроить триггеры и убрать конфликты",
              sub: "Обновить напоминания (update_habit) и сдвинуть помехи",
              prompt:
                "Настрой удобные reminder_times у активных привычек (update_habit) и перенеси конфликтующие задачи с утренних/вечерних окон (set_schedule).",
            },
          ];
    }

    if (selectedScope === "statistics") {
      return en
        ? [
            {
              icon: "bar-chart",
              label: "Weekly productivity review",
              sub: "Deep analysis + bottlenecks (advisory, ops optional)",
              prompt:
                "Perform a deep executive review of statistics_month (completion rate, peak_hours, overdue tail, habits_rate_pct). Return a rich advisory_markdown report, 3-5 sharp insights, and actionable follow_ups (ops may be empty).",
            },
            {
              icon: "rotate-ccw",
              label: "Fix chronic overdue tail",
              sub: "Triage longest_overdue items to unblock metrics",
              prompt:
                "Target longest_overdue tasks to raise completion rate: split heavy tasks (split_checklist), reschedule realistic ones (batch_reschedule), and propose cancel_task for obsolete ballast.",
            },
            {
              icon: "layers",
              label: "List audit & smart filter",
              sub: "Find overloaded lists and create a focus filter",
              prompt:
                "Audit open workload across lists and #tags, align priorities, and create a useful focus filter (create_filter) with findings in advisory_markdown.",
            },
            {
              icon: "sun",
              label: "Next-week growth plan",
              sub: "Build a focused 7-day plan anchored to peak hours",
              prompt:
                "Using peak_hours from statistics_month, schedule the top 5-7 high-impact tasks into my strongest hours and summarize the weekly plan in advisory_markdown.",
            },
          ]
        : [
            {
              icon: "bar-chart",
              label: "Недельный разбор продуктивности",
              sub: "Глубокий аудит показателей и точек роста (advisory)",
              prompt:
                "Проведи подробный управленческий разбор statistics_month (выполнение, peak_hours, просрочка, habits_rate_pct). Верни содержательный advisory_markdown, 3–5 точных insights и готовые follow_ups (ops можно оставить пустым).",
            },
            {
              icon: "rotate-ccw",
              label: "Ликвидировать хроническую просрочку",
              sub: "Разобрать самый старый хвост задач для роста метрик",
              prompt:
                "Помоги улучшить процент выполнения: разбери longest_overdue, разбей тяжёлые задачи (split_checklist), перенеси реальные (batch_reschedule) и предложи cancel_task для балласта.",
            },
            {
              icon: "layers",
              label: "Аудит списков и умный фильтр",
              sub: "Навести порядок в перегрузке и создать фокус-фильтр",
              prompt:
                "Проанализируй открытые задачи по спискам и #меткам: выровняй приоритеты, приведи теги к единой системе и создай полезный умный фильтр (create_filter) с выводами в advisory_markdown.",
            },
            {
              icon: "sun",
              label: "План роста продуктивности на неделю",
              sub: "Выстроить ритм под ваши пиковые часы (peak_hours)",
              prompt:
                "Используя peak_hours из statistics_month, распредели 5–7 главных задач недели в самые продуктивные часы и дай краткую стратегию в advisory_markdown.",
            },
          ];
    }

    if (selectedScope === "notes") {
      return en
        ? [
            {
              icon: "file-text",
              label: "Executive summary of notes",
              sub: "Synthesize themes & decisions (advisory_markdown)",
              prompt:
                "Summarize the key themes, decisions, and open questions across these notes in advisory_markdown with crisp insights and follow_ups.",
            },
            {
              icon: "check-square",
              label: "Extract tasks from notes",
              sub: "Turn ideas into concrete tasks (create_task)",
              prompt:
                "Extract concrete actionable items from these notes into separate tasks (create_task) with appropriate lists, #tags, and priorities.",
            },
            {
              icon: "edit",
              label: "Structure & polish Markdown",
              sub: "Clean headings and lists via update_task",
              prompt:
                "Improve note titles and structure their Markdown cleanly (update_task) without losing any original facts, URLs, or paths.",
            },
            {
              icon: "tag",
              label: "Catalog: lists & #tags",
              sub: "Normalize #tags (add_tag) and organize (move_task)",
              prompt:
                "Apply consistent #tags (add_tag) and move notes into fitting thematic lists (move_task / create_list).",
            },
          ]
        : [
            {
              icon: "file-text",
              label: "Сделать выжимку заметок",
              sub: "Ключевые темы, решения и открытые вопросы (advisory)",
              prompt:
                "Сделай структурированную выжимку основных тем, решений и открытых вопросов по этим заметкам в advisory_markdown с insights и follow_ups.",
            },
            {
              icon: "check-square",
              label: "Превратить заметки в задачи",
              sub: "Вытянуть действия в отдельные задачи (create_task)",
              prompt:
                "Изучи заметки в области и вытяни из них конкретные действия в отдельные задачи (create_task) с подходящими списками, #метками и приоритетами.",
            },
            {
              icon: "edit",
              label: "Структурировать и оформить заметки",
              sub: "Добавить заголовки и списки через update_task",
              prompt:
                "Уточни заголовки заметок и аккуратно структурируй их Markdown-описание (update_task) без потери исходных фактов, ссылок и путей.",
            },
            {
              icon: "tag",
              label: "Каталог заметок: списки и #метки",
              sub: "Единые #метки (add_tag) и раскладка (move_task)",
              prompt:
                "Расставь единые #метки для заметок (add_tag) и разложи их по подходящим тематическим спискам (move_task / create_list).",
            },
          ];
    }

    if (selectedScope === "list" || selectedScope === "tag") {
      return en
        ? [
            {
              icon: "layers",
              label: "Structure this project",
              sub: "Create sections, align priorities & order tasks",
              prompt:
                "Organize this project/tag: propose clear sections (create_section), align priorities, and summarize bottlenecks in advisory_markdown.",
            },
            {
              icon: "check-square",
              label: "Break down big items",
              sub: "Add checklists (split_checklist) to complex tasks",
              prompt:
                "Find the largest or vaguest items in this view and break them into crisp checklists (split_checklist) or subtasks (create_subtask).",
            },
            {
              icon: "check-circle",
              label: "Spot duplicates & stale items",
              sub: "Clean up noise via cancel_task & update_task",
              prompt:
                "Identify duplicate or outdated items here: propose cancel_task for obsolete ones and clearer next-step titles via update_task.",
            },
          ]
        : [
            {
              icon: "layers",
              label: "Структурировать проект / метку",
              sub: "Секции (create_section), приоритеты и план действий",
              prompt:
                "Структурируй выбранный список/метку: предложи понятные секции (create_section), выровняй приоритеты и опиши узкие места в advisory_markdown.",
            },
            {
              icon: "check-square",
              label: "Разбить крупные задачи на чек-листы",
              sub: "Добавить конкретные шаги через split_checklist",
              prompt:
                "Найди самые крупные и размытые задачи в текущем списке/метке и разбей их на пошаговые чек-листы (split_checklist) или подзадачи (create_subtask).",
            },
            {
              icon: "check-circle",
              label: "Найти дубли и устаревшее",
              sub: "Отменить лишнее (cancel_task) и уточнить заголовки (update_task)",
              prompt:
                "Найди дубли и устаревшие задачи в текущем проекте/метке: предложи cancel_task для неактуального и понятные первые шаги через update_task.",
            },
          ];
    }

    return en
      ? [
          {
            icon: "inbox",
            label: "Inbox Zero triage",
            sub: "Assign lists, priorities, #tags, dates & cancel noise",
            prompt:
              "Triage tasks in the selected scope: assign appropriate lists (move_task), priorities, relevant #tags (add_tag), and realistic dates; propose cancel_task for obsolete items.",
          },
          {
            icon: "clock",
            label: "Rescue & rebalance backlog",
            sub: "Spread stale items across 3-7 days (batch_reschedule)",
            prompt:
              "Rebalance overloaded tasks across the next 3-7 days using batch_reschedule/set_schedule, boost priority on critical items, and cancel clearly obsolete noise.",
          },
          {
            icon: "sun",
            label: "Focus plan (Top-3 + pin)",
            sub: "Pick 3 highest-impact tasks and pin them",
            prompt:
              "Select up to 3 highest-leverage tasks in this scope (set_priority: high, pin_task: true), shift lower-value items later, and share execution order in advisory_markdown.",
          },
          {
            icon: "tag",
            label: "Hygiene: #tags, lists & titles",
            sub: "Consistent #tags, action-verb titles & smart filters",
            prompt:
              "Tidy up tasks: clarify vague titles via update_task, apply consistent #tags (add_tag), and suggest missing lists or filters (create_list / create_filter).",
          },
        ]
      : [
          {
            icon: "inbox",
            label: "Inbox Zero: разобрать и разложить",
            sub: "Списки (move_task), приоритеты, #метки (add_tag) и сроки",
            prompt:
              "Разбери задачи в выбранной области: подбери подходящие списки (move_task), приоритеты, релевантные #метки (add_tag) и реалистичные сроки. Неактуальный мусор отмечай через cancel_task.",
          },
          {
            icon: "clock",
            label: "Спасти и разгрузить завал",
            sub: "Перепланировать просрочку на 3–7 дней (batch_reschedule)",
            prompt:
              "Разгрузи список: распредели просроченные и накопившиеся задачи равномерно на ближайшие 3–7 дней (batch_reschedule / set_schedule), повысь приоритет действительно критичным и предложи cancel_task для устаревших.",
          },
          {
            icon: "sun",
            label: "Фокус дня (Топ-3 + закреп)",
            sub: "Выделить 3 главных приоритета, закрепить и дать порядок",
            prompt:
              "Выбери до 3 самых рычаговых задач в области (set_priority: high, pin_task: true), менее важные сдвинь на следующие дни и добавь порядок выполнения в advisory_markdown.",
          },
          {
            icon: "tag",
            label: "Гигиена: #метки, списки и формулировки",
            sub: "Единые #теги (add_tag), понятные заголовки (update_task)",
            prompt:
              "Наведи порядок в задачах: приведи размытые заголовки к конкретным действиям (update_task), проставь системные #метки (add_tag) и при необходимости создай недостающие списки или фильтры.",
          },
        ];
  });

  let activeScreenScope = $derived.by((): string => {
    if (store.activeTab === "statistics") return "statistics";
    if (store.activeTab === "pomodoro") return "pomodoro";
    if (store.activeTab === "habits") return "habits";
    if (store.activeTab === "calendar") return "calendar";
    if (store.selectedDetail && (!platform.caps.is_mobile || store.mobileDetailOpen)) return "task";
    const v = store.currentView;
    if (v.kind === "inbox") return "inbox";
    if (v.kind === "today") return "today";
    if (v.kind === "tomorrow") return "tomorrow";
    if (v.kind === "next7_days") return "next7_days";
    if (v.kind === "notes") return "notes";
    if (v.kind === "projects") return "projects";
    if (v.kind === "later") return "later";
    if (v.kind === "list") return "list";
    if (v.kind === "tag") return "tag";
    if (v.kind === "filter" && store.customFilters.find((f) => f.id === v.id)?.date_scope === "overdue") {
      return "overdue";
    }
    return "all";
  });

  let scopeOptionsOrdered = $derived.by(() => {
    const en = isEn();
    const list: { value: string; label: string }[] = [];
    if (store.aiSelectedUids.length > 0) {
      const cnt = Math.min(store.aiSelectedUids.length, 15);
      list.push({ value: "selected", label: en ? `Selected (${cnt})` : `Выбранные (${cnt})` });
    }
    if (store.selectedDetail) {
      list.push({ value: "task", label: `${en ? "Task" : "Задача"}: ${store.selectedDetail.title.slice(0, 32)}` });
    }
    list.push({ value: "inbox", label: en ? "Inbox" : "Входящие" });
    list.push({ value: "today", label: en ? "Today" : "Сегодня" });
    list.push({ value: "tomorrow", label: en ? "Tomorrow" : "Завтра" });
    list.push({ value: "next7_days", label: en ? "Next 7 Days" : "Следующие 7 дней" });
    list.push({ value: "overdue", label: en ? "Overdue" : "Просроченные" });
    list.push({ value: "calendar", label: en ? "Calendar & Time Blocks" : "Календарь и тайм-блоки" });
    list.push({ value: "pomodoro", label: en ? "Pomodoro & Focus" : "Pomodoro и фокус" });
    list.push({ value: "habits", label: en ? "Habits & Streaks" : "Привычки и серии" });
    list.push({ value: "statistics", label: en ? "Statistics & Analytics" : "Статистика и аналитика" });
    list.push({ value: "notes", label: en ? "Notes" : "Заметки" });
    if (store.currentView.kind === "projects") {
      list.push({ value: "projects", label: t("jediProjects") });
    }
    if (store.currentView.kind === "later") {
      list.push({ value: "later", label: t("jediLaterView") });
    }
    if (store.currentView.kind === "list") {
      list.push({ value: "list", label: `${en ? "List" : "Список"}: ${store.viewTitle()}` });
    }
    if (store.currentView.kind === "tag") {
      list.push({ value: "tag", label: `${en ? "Tag" : "Метка"}: ${store.viewTitle()}` });
    }
    list.push({ value: "all", label: en ? "All Open (top-50)" : "Все открытые (топ-50)" });

    const activeIdx = list.findIndex((o) => o.value === activeScreenScope);
    if (activeIdx > 0) {
      const [activeOpt] = list.splice(activeIdx, 1);
      list.unshift(activeOpt);
    }
    return list;
  });

  // Sync initial scope when drawer is explicitly opened or re-targeted via openAiPanel
  let lastOpenSignal = false;
  let lastOpenSeq = -1;
  let explicitScopeSeq = -1;
  let lastActiveTabKey = "";
  $effect(() => {
    const isOpen = store.aiPanelOpen;
    const seq = store.aiOpenSeq;
    if (isOpen && (!lastOpenSignal || seq !== lastOpenSeq)) {
      selectedScope = store.aiContextScope.scope || activeScreenScope;
      explicitScopeSeq = seq;
      if (store.aiContextScope.initialPrompt) {
        promptText = store.aiContextScope.initialPrompt;
      }
      const shouldAutoRun = Boolean(store.aiContextScope.autoRun && promptText.trim());
      if (store.aiContextScope.autoRun) {
        store.aiContextScope = { ...store.aiContextScope, autoRun: false };
      }
      selectedModel = store.appPrefs.ai.model_id || selectedModel;
      selectedEffort = store.appPrefs.ai.effort || selectedEffort;
      void refreshModels();
      void loadAuditRuns();
      if (!platform.caps.is_desktop) {
        void checkRemoteWorker();
      }
      lastActiveTabKey = `${store.activeTab}:${store.currentView.kind}`;
      lastOpenSeq = seq;
      if (shouldAutoRun) {
        const promptNow = promptText.trim();
        queueMicrotask(() => {
          if (!running && promptNow) void runProposal(promptNow);
        });
      }
    }
    lastOpenSignal = isOpen;
  });

  // Automatically re-target AI context to the newly opened tab/screen whenever navigation changes
  $effect(() => {
    const curKey = `${store.activeTab}:${store.currentView.kind}`;
    const targetScope = activeScreenScope;
    if (lastActiveTabKey && curKey !== lastActiveTabKey) {
      lastActiveTabKey = curKey;
      if (explicitScopeSeq !== store.aiOpenSeq) {
        selectedScope = targetScope;
      }
      explicitScopeSeq = -1;
    } else if (!lastActiveTabKey) {
      lastActiveTabKey = curKey;
    }
  });

  // Auto-fallback away from 'task' if no task is selected anymore
  $effect(() => {
    if (store.aiPanelOpen && selectedScope === "task" && !store.selectedDetail && !effectiveScopeId) {
      selectedScope = store.currentView.kind === "list" ? "list" : "today";
    }
  });

  // BL-215 / BL-197: Keep store.aiContextScope.scope synced with manual dropdown changes
  $effect(() => {
    if (store.aiPanelOpen && selectedScope && store.aiContextScope.scope !== selectedScope) {
      store.aiContextScope = { ...store.aiContextScope, scope: selectedScope };
    }
  });

  // Live elapsed timer while generation is running
  $effect(() => {
    if (!running) {
      elapsedSec = 0;
      return;
    }
    elapsedSec = 0;
    const id = setInterval(() => {
      elapsedSec += 1;
    }, 1000);
    return () => clearInterval(id);
  });

  // Clear stale proposal & errors whenever active context changes (so old task plans never linger!)
  let lastCtxSig = "";
  $effect(() => {
    const sig = `${selectedScope}:${effectiveScopeId ?? ""}`;
    if (restoredScopeSkip !== null && selectedScope === restoredScopeSkip) {
      restoredScopeSkip = null;
      lastCtxSig = sig;
      return;
    }
    if (lastCtxSig && sig !== lastCtxSig && !running) {
      proposal = null;
      lastProposalRef = null;
      refineOpen = false;
      refineDraft = "";
      errorMsg = null;
      selectedOps = {};
      expandedDiffDetails = {};
    }
    lastCtxSig = sig;
  });

  onMount(() => {
    if (!isTauriRuntime()) return;
    let unlisten: (() => void) | undefined;
    let unlistenReady: (() => void) | undefined;
    void listen<{ run_id: string; line: string; kind: string }>("ai:progress", (e) => {
      if (!activeRunId || e.payload.run_id === activeRunId) {
        progressLog = [...progressLog.slice(-40), e.payload.line];
        pushReasoningChunk(e.payload.line);
      }
    }).then((fn) => (unlisten = fn));
    void listen<{ run_id?: string }>("ai:proposal_ready", () => {
      void loadAuditRuns();
    }).then((fn) => (unlistenReady = fn));
    return () => {
      unlisten?.();
      unlistenReady?.();
    };
  });

  async function checkRemoteWorker() {
    checkingWorker = true;
    try {
      remoteWorkerStatus = await api.aiRemoteWorkerStatus();
    } catch {
      remoteWorkerStatus = null;
    } finally {
      checkingWorker = false;
    }
  }

  async function refreshModels() {
    try {
      const disc = await api.aiListModels(
        effectiveProviderKind,
        store.appPrefs.ai.api_base_url,
        store.appPrefs.ai.api_key,
      );
      agyDetected = disc.agy_detected;
      agyPath = disc.agy_path;
      claudeDetected = Boolean(disc.claude_detected);
      claudePath = disc.claude_path ?? null;
      discoveryWarn = disc.warning;
      const sorted = sortAiModels(disc.models ?? []);
      availableModels = sorted;
      if (sorted.length > 0 && !sorted.some((m) => m.id === selectedModel)) {
        selectedModel = sorted[0].id;
      }
    } catch {
      availableModels = [];
    }
  }

  async function persistAiPatch(patch: Partial<AiPrefsDto>) {
    await store.saveAppPrefs({
      ai: { ...store.appPrefs.ai, ...patch },
    });
  }

  async function loadAuditRuns() {
    try {
      const lim = Math.min(200, Math.max(5, store.appPrefs.ai.history_limit ?? 20));
      runsHistory = await api.aiListRuns(lim);
    } catch {
      runsHistory = [];
    }
  }

  function reopenProposedRun(run: AiRunRecordDto) {
    if (!run.changeset) {
      store.showToast(
        isEn() ? "Proposal payload unavailable" : "Контекст этого запроса недоступен",
      );
      return;
    }
    const diff = run.diff ?? {
      summary: run.summary || run.prompt,
      reasoning: run.changeset.reasoning ?? null,
      advisory_markdown: run.changeset.advisory_markdown ?? null,
      insights: run.changeset.insights ?? [],
      follow_ups: run.changeset.follow_ups ?? [],
      ops: [],
      allowed_count: 0,
      blocked_count: 0,
    };
    const targetScope = run.scope || "all";
    restoredScopeSkip = targetScope === selectedScope ? null : targetScope;
    selectedScope = targetScope;
    promptText = run.prompt;
    errorMsg = null;
    refineOpen = false;
    refineDraft = "";
    proposal = {
      run_id: run.id,
      provider: run.provider,
      model_id: run.model_id,
      session_id: run.session_id,
      changeset: run.changeset,
      diff,
      raw_output: "",
      est_input_tokens: run.est_input_tokens ?? 0,
    };
    lastProposalRef = {
      summary: diff.summary || run.prompt.slice(0, 120),
      opsSummary: diff.ops
        .slice(0, 8)
        .map((o) => `${o.op}(${o.target_title})`)
        .join(", "),
    };
    const initSel: Record<number, boolean> = {};
    const initExpand: Record<number, boolean> = {};
    for (const op of diff.ops) {
      if (op.allowed) initSel[op.index] = true;
      if ((op.detail_lines?.length ?? 0) > 0) initExpand[op.index] = true;
    }
    selectedOps = initSel;
    expandedDiffDetails = initExpand;
    activeRunId = run.id;
    tab = "assist";
  }

  async function dismissHistoryRun(runId: string) {
    try {
      await api.aiDismissRun(runId);
      await loadAuditRuns();
      store.scheduleAutoSync();
      store.showToast(isEn() ? "Removed from History" : "Удалено из Истории");
    } catch (e) {
      store.showToast(`${isEn() ? "Delete failed" : "Ошибка удаления"}: ${e}`);
    }
  }

  async function runProposal(explicitPrompt?: string, refineFromLast = false) {
    const baseClean = (explicitPrompt ?? promptText).trim();
    if (!baseClean || running) return;
    if (explicitPrompt !== undefined) {
      promptText = baseClean;
    }
    const effectivePrompt =
      refineFromLast && lastProposalRef
        ? `${isEn() ? "Refinement based on previous proposal" : "Уточнение предыдущего плана"}:\n- ${isEn() ? "Previous summary" : "Прошлое резюме"}: ${lastProposalRef.summary}\n- ${isEn() ? "Previous ops" : "Прошлые операции"}: ${lastProposalRef.opsSummary}\n\n${isEn() ? "New instruction" : "Новое указание"}: ${baseClean}`
        : baseClean;
    running = true;
    errorMsg = null;
    proposal = null;
    refineOpen = false;
    selectedOps = {};
    expandedDiffDetails = {};
    progressLog = [
      isEn()
        ? `Requesting ${providerLabel} (${selectedModel})...`
        : `Запрос к ${providerLabel} (${selectedModel})...`,
    ];
    const runId =
      "ai_" +
      (typeof crypto !== "undefined" && crypto.randomUUID
        ? crypto.randomUUID()
        : `${Date.now()}_${Math.random().toString(16).slice(2)}`);
    activeRunId = runId;
    try {
      const res = await api.aiProposeChanges(
        selectedScope,
        effectiveScopeId,
        effectivePrompt,
        null,
        selectedModel,
        selectedEffort,
        runId,
      );
      proposal = res;
      lastProposalRef = {
        summary: res.diff.summary || baseClean.slice(0, 120),
        opsSummary: res.diff.ops
          .slice(0, 8)
          .map((o) => `${o.op}(${o.target_title})`)
          .join(", "),
      };
      const initSel: Record<number, boolean> = {};
      const initExpand: Record<number, boolean> = {};
      const pickedUidSet = new Map<string, number[]>();
      if (store.aiBatchMode === "simplify3" || selectedScope === "selected") {
        // Group duplicate target update_task ops by uid for interactive 3-variant picking (BL-205)
        for (const op of res.changeset.ops) {
          if (op.op === "update_task" && op.uid && op.title) {
            const arr = pickedUidSet.get(op.uid) ?? [];
            arr.push(res.changeset.ops.indexOf(op));
            pickedUidSet.set(op.uid, arr);
          }
        }
      }
      const nextPick: Record<string, number> = {};
      for (const [uid, idxs] of pickedUidSet) {
        if (idxs.length >= 2) nextPick[uid] = idxs[0];
      }
      batchVariantPick = nextPick;
      batchKeepOrig = {};
      batchCustomTitle = {};
      for (const op of res.diff.ops) {
        if (op.allowed) {
          const rawOp = res.changeset.ops[op.index];
          const group = rawOp?.uid ? pickedUidSet.get(rawOp.uid) : undefined;
          if (group && group.length >= 2 && rawOp?.op === "update_task") {
            initSel[op.index] = op.index === group[0];
          } else {
            initSel[op.index] = true;
          }
        }
        if ((op.detail_lines?.length ?? 0) > 0) initExpand[op.index] = true;
      }
      selectedOps = initSel;
      expandedDiffDetails = initExpand;
      activeRunId = res.run_id;
      await loadAuditRuns();
      store.scheduleAutoSync();
    } catch (e) {
      errorMsg = e instanceof Error ? e.message : String(e);
      await loadAuditRuns();
      store.scheduleAutoSync();
    } finally {
      running = false;
    }
  }

  async function copyAdvisory() {
    if (!proposal) return;
    const parts: string[] = [];
    if (proposal.diff.summary) parts.push(proposal.diff.summary);
    if (proposal.diff.insights?.length) {
      parts.push(proposal.diff.insights.map((x) => `- ${x}`).join("\n"));
    }
    if (proposal.diff.advisory_markdown) parts.push(proposal.diff.advisory_markdown);
    await navigator.clipboard?.writeText(parts.join("\n\n"));
    store.showToast(isEn() ? "AI response copied" : "Ответ ИИ скопирован");
  }

  function handleAdvisoryClick(e: MouseEvent) {
    const target = e.target as HTMLElement | null;
    const link = target?.closest?.("a[data-link-target]") as HTMLAnchorElement | null;
    if (!link) return;
    e.preventDefault();
    const rawTarget = link.getAttribute("data-link-target");
    if (!rawTarget) return;
    const kind = link.getAttribute("data-link-kind") === "path" ? "path" : "url";
    void openParsedTarget(kind, rawTarget);
  }

  async function saveAdvisoryAsNote() {
    if (!proposal) return;
    const lines: string[] = [];
    if (proposal.diff.insights?.length) {
      lines.push(isEn() ? "### Key Insights" : "### Ключевые выводы");
      for (const ins of proposal.diff.insights) lines.push(`- ${ins}`);
      lines.push("");
    }
    if (proposal.diff.advisory_markdown) {
      lines.push(proposal.diff.advisory_markdown);
    } else if (proposal.diff.reasoning) {
      lines.push(proposal.diff.reasoning);
    }
    const title = proposal.diff.summary?.trim() || (isEn() ? "AI Summary Note" : "Заметка AI-ассистента");
    const inboxUid =
      store.sidebar?.lists.find((l) => l.uid === "inbox" || l.uid.startsWith("inbox"))?.uid ?? "inbox";
    try {
      await api.upsertItem({
        kind: "note",
        title: title.slice(0, 140),
        content: lines.join("\n"),
        list_uid: inboxUid,
        tags: ["ai"],
      });
      await store.refreshAfterMutation();
      store.showToast(isEn() ? "Saved as note in Inbox" : "Сохранено как заметка во Входящие");
    } catch (e) {
      store.showToast(`${isEn() ? "Save failed" : "Ошибка сохранения"}: ${e}`);
    }
  }

  async function cancelProposal() {
    if (activeRunId) {
      await api.aiCancelRun(activeRunId);
    }
    running = false;
    progressLog = [...progressLog, isEn() ? "Cancelled by user." : "Отменено пользователем."];
  }

  async function applyDiff(forceIgnorePendingRefine = false) {
    if (!proposal || applying) return;
    if (!forceIgnorePendingRefine && (selectedFollowUps.length > 0 || refineDraft.trim().length > 0)) {
      pendingApplyWarn = true;
      return;
    }
    pendingApplyWarn = false;
    const chosenOps = proposal.changeset.ops
      .map((op, idx) => {
        const d = proposal?.diff.ops.find((x) => x.index === idx);
        if (!d?.allowed || selectedOps[idx] === false) return null;
        if (op.op === "update_task" && op.uid) {
          const custom = batchCustomTitle[op.uid]?.trim();
          const nextBase = custom || op.title;
          if (nextBase && batchKeepOrig[op.uid] && d.target_title && !nextBase.includes(`(${d.target_title})`)) {
            return { ...op, title: `${nextBase} (${d.target_title})` };
          }
          if (custom) return { ...op, title: custom };
        }
        return op;
      })
      .filter((x): x is NonNullable<typeof x> => x !== null);
    if (chosenOps.length === 0) return;

    const appliedChangeLines = (proposal.diff.ops ?? [])
      .filter((d) => d.allowed && selectedOps[d.index] !== false)
      .map((d) => ({
        uid: d.target_uid ?? null,
        title: d.target_title,
        delta: formatOpChipText(d),
      }));

    applying = true;
    const curRunId = proposal.run_id;
    const curSummary = scrubRawKeys(proposal.diff.summary || "");
    try {
      const res = await api.aiApplyProposal(
        curRunId,
        proposal.provider,
        proposal.model_id,
        proposal.session_id,
        promptText.trim(),
        { ...proposal.changeset, ops: chosenOps },
      );
      const firstUid = res.affected_uids[0] ?? store.selectedUid ?? null;
      await store.refreshAfterMutation(firstUid ?? undefined);
      await loadAuditRuns();
      store.scheduleAutoSync();
      lastAppliedSummary = {
        runId: curRunId,
        appliedCount: res.applied_count,
        blockedCount: res.blocked_count,
        firstUid,
        summary: curSummary,
        changes: appliedChangeLines,
      };
      store.showToast(
        isEn()
          ? `Applied operations: ${res.applied_count}${res.blocked_count > 0 ? ` (blocked by shield: ${res.blocked_count})` : ""}`
          : `Применено операций: ${res.applied_count}${res.blocked_count > 0 ? ` (отклонено щитом: ${res.blocked_count})` : ""}`,
        {
          label: isEn() ? "Rollback" : "Откатить",
          onClick: () => void rollbackRun(curRunId),
        },
        6000,
      );
      proposal = null;
      selectedOps = {};
      selectedFollowUps = [];
      refineDraft = "";
      refineOpen = false;
    } catch (e) {
      errorMsg = e instanceof Error ? e.message : String(e);
    } finally {
      applying = false;
    }
  }

  async function rollbackRun(runId: string) {
    try {
      const res = await api.aiRollbackRun(runId);
      await store.refreshAfterMutation(res.affected_uids[0] ?? store.selectedUid ?? undefined);
      await loadAuditRuns();
      store.scheduleAutoSync();
      store.showToast(
        isEn()
          ? `Rolled back (${res.applied_count} objects restored)`
          : `Откат выполнен (${res.applied_count} объектов восстановлено)`,
      );
    } catch (e) {
      store.showToast(`${isEn() ? "Rollback error" : "Ошибка отката"}: ${e}`);
    }
  }
</script>

{#if store.aiPanelOpen}
  <aside
    class="ai-drawer"
    class:overlay={overlayMode}
    class:replace-detail={replaceDetailMode && !overlayMode}
    class:centered-beside={centeredMode && !overlayMode}
    aria-label={t("aiAgent")}
    style={platform.caps.is_mobile && sheetOffset > 0 ? `transform: translateY(${sheetOffset}px);` : undefined}
  >
    {#if platform.caps.is_mobile}
      <button
        type="button"
        class="ai-mobile-dismiss-handle"
        onclick={() => (store.aiPanelOpen = false)}
        ontouchstart={onAiHandleTouchStart}
        ontouchmove={onAiHandleTouchMove}
        ontouchend={onAiHandleTouchEnd}
        ontouchcancel={onAiHandleTouchEnd}
        aria-label={isEn() ? "Close AI Assistant" : "Закрыть AI-ассистента"}
      >
        <Icon name="chevron-down" size={26} strokeWidth={2.4} color="var(--ink-secondary)" />
      </button>
    {/if}
    <header class="ai-head" class:with-wc={isTauriRuntime() && platform.caps.is_desktop && !centeredMode} data-tauri-drag-region>
      <div class="ai-title-row" data-tauri-drag-region>
        <span class="ai-logo-dot" class:ok={providerReady} title={platform.caps.is_desktop ? (agyPath ?? providerLabel) : providerLabel}>
          <Icon name="sparkles" size={14} color="var(--accent-text)" />
        </span>
        <h3>{t("aiAgent")}</h3>
        {#if jediEnabled}
          <span class="ai-coach-badge">{t("jediCoachBadge")}</span>
        {/if}
        <span class="ai-prov-badge" title={platform.caps.is_desktop ? (agyPath ?? undefined) : providerLabel}>
          <span class="status-led" class:ok={providerReady}></span>
          {platform.caps.is_mobile
            ? isRelayMode
              ? checkingWorker || remoteWorkerStatus === null
                ? isEn() ? "Checking PC..." : "Проверка ПК..."
                : remoteWorkerStatus.online
                  ? `${isEn() ? "PC" : "ПК"}: ${remoteWorkerStatus.device_name || "PC"}`
                  : isEn() ? "PC offline" : "ПК оффлайн"
              : t("httpApiBadge")
            : providerLabel}
        </span>
      </div>
      <div class="ai-head-actions">
        <button
          type="button"
          class="ai-icon-btn"
          onclick={() => {
            store.settingsSection = "mcp";
            store.settingsDirectOpen = true;
            store.settingsModalOpen = true;
          }}
          title={isEn() ? "AI settings & system prompt" : "Настройки ИИ и системного промпта"}
        >
          <Icon name="settings" size={14} />
        </button>
        {#if !platform.caps.is_mobile}
          <button type="button" class="ai-icon-btn" onclick={() => (store.aiPanelOpen = false)} title={isEn() ? "Close" : "Закрыть"}>
            <Icon name="close" size={14} />
          </button>
        {/if}
      </div>
    </header>

    <div class="ai-subbar">
      <div class="ai-seg">
        {#if replaceDetailMode && store.selectedDetail && onSwitchToDetail}
          <button type="button" onclick={onSwitchToDetail} title={isEn() ? "Back to task card" : "Вернуться к карточке задачи"}>
            {isEn() ? "Task" : "Задача"}
          </button>
        {/if}
        <button type="button" class:active={tab === "assist"} onclick={() => (tab = "assist")}>{t("assistantTab")}</button>
        <button
          type="button"
          class:active={tab === "audit"}
          onclick={async () => {
            tab = "audit";
            await loadAuditRuns();
            historyBucket = "all";
          }}
        >
          {t("historyTab")} ({runsHistory.length})
        </button>
      </div>
      <div class="ai-sub-right">
        {#if !platform.caps.is_mobile && !overlayMode && store.activeTab === "tasks" && !["task", "note"].includes(selectedScope)}
          <button
            type="button"
            class="sys-pill"
            class:active={store.aiSideBySideList}
            aria-pressed={store.aiSideBySideList}
            onclick={() => (store.aiSideBySideList = !store.aiSideBySideList)}
            title={isEn() ? "Place AI beside task list (collapses task card)" : "Рядом со списком (сворачивает карточку задачи)"}
          >
            {isEn() ? "Beside list" : "Рядом со списком"}
          </button>
        {/if}
        {#if hasCustomSysPrompt}
          <button
            type="button"
            class="sys-pill"
            onclick={() => {
              store.settingsSection = "mcp";
              store.settingsDirectOpen = true;
              store.settingsModalOpen = true;
            }}
            title={isEn() ? "Custom system prompt active (click to edit)" : "Активен ваш системный промпт (нажмите для редактирования)"}
          >
            {isEn() ? "Prompt" : "Промпт"}
          </button>
        {/if}
        <button
          type="button"
          class="shield-pill"
          class:active={store.appPrefs.ai.exclude_protected}
          onclick={() => {
            shieldDisableConfirm = false;
            shieldModalOpen = true;
          }}
          title={store.appPrefs.ai.exclude_protected
            ? (isEn() ? "Shield active (click for details)" : "Щит активен (нажмите для подробностей)")
            : (isEn() ? "Shield off (click for details)" : "Щит выключен (нажмите для подробностей)")}
        >
          <Icon name="shield" size={12} color={store.appPrefs.ai.exclude_protected ? "var(--accent-text)" : "currentColor"} />
          <span>{store.appPrefs.ai.exclude_protected ? t("aiShieldOn") : t("aiShieldOff")}</span>
        </button>
      </div>
    </div>

    {#if tab === "assist"}
      <div class="ai-scroll">
        <div class="scope-card">
          <span class="scope-lbl">{t("contextLabel")}</span>
          <select class="scope-sel" bind:value={selectedScope}>
            {#each scopeOptionsOrdered as opt (opt.value)}
              <option value={opt.value}>{opt.value === activeScreenScope ? `• ${opt.label}` : opt.label}</option>
            {/each}
          </select>
          <span class="tok-pill tabular" title={isEn() ? "Estimated input context tokens (compact JSON)" : "Оценка объёма входного контекста в токенах (компактный JSON)"}>
            ~{proposal?.est_input_tokens ?? estContextTokens} {isEn() ? "tok" : "т."}
          </span>
        </div>

        {#if !platform.caps.is_desktop && isRelayMode && (checkingWorker || remoteWorkerStatus === null)}
          <div class="ai-checking">
            {isEn() ? "Checking PC..." : "Проверка ПК..."}
          </div>
        {:else if !platform.caps.is_desktop && isRelayMode && remoteWorkerStatus && !remoteWorkerStatus.online}
          <div class="ai-warn">
            <div>
              {isEn()
                ? "Your PC is currently offline. Keep TickLite Desktop running with Remote AI Relay enabled, or switch to HTTP API."
                : "ПК сейчас оффлайн. Запустите TickLite на ПК с включённым «Удалённым AI-релеем» или переключитесь на HTTP API."}
            </div>
            <div style="display:flex;gap:6px;flex-wrap:wrap;">
              <button
                type="button"
                class="warn-cfg-btn"
                disabled={checkingWorker}
                onclick={async () => {
                  await checkRemoteWorker();
                  await refreshModels();
                }}
              >
                {checkingWorker ? "..." : (isEn() ? "Check PC" : "Проверить ПК")}
              </button>
              <button
                type="button"
                class="warn-cfg-btn"
                onclick={async () => {
                  await persistAiPatch({ provider_kind: "openai_compat" });
                  await refreshModels();
                }}
              >
                {isEn() ? "Switch to HTTP API" : "Перейти на HTTP API"}
              </button>
            </div>
          </div>
        {:else if !platform.caps.is_desktop && !isRelayMode && !mobileHttpConfigured}
          <div class="ai-warn">
            <div>
              {isEn()
                ? "Add an HTTP API key (OpenAI / Anthropic / Gemini / Ollama) or select PC Relay in Settings → AI Agent."
                : "Укажите HTTP API ключ (OpenAI / Anthropic / Gemini / Ollama) или выберите «ПК-агент через VPS-релей» в Настройках → AI-агент."}
            </div>
            <button
              type="button"
              class="warn-cfg-btn"
              onclick={() => {
                store.settingsSection = "mcp";
                store.settingsDirectOpen = true;
                store.settingsModalOpen = true;
              }}
            >
              {isEn() ? "Open AI settings" : "Открыть настройки AI"}
            </button>
          </div>
        {:else if platform.caps.is_desktop && discoveryWarn && ((store.appPrefs.ai.provider_kind === "agy_cli" && !agyDetected) || (store.appPrefs.ai.provider_kind === "claude_code" && !claudeDetected))}
          <div class="ai-warn">
            <div>{discoveryWarn}</div>
            <button
              type="button"
              class="warn-cfg-btn"
              onclick={() => {
                store.settingsSection = "mcp";
                store.settingsDirectOpen = true;
                store.settingsModalOpen = true;
              }}
            >
              {isEn() ? "Configure AI provider..." : "Настроить провайдер ИИ..."}
            </button>
          </div>
        {/if}

        {#if errorMsg}
          <div class="ai-error">
            <div>{errorMsg}</div>
            {#if isGeoError}
              <div class="ai-geo-hint">
                {isEn()
                  ? "Tip: Your PC AI CLI (agy.exe) must be routed through a supported region proxy (a phone VPN is not needed). You can configure an optional proxy in Settings → AI & MCP."
                  : "Подсказка: CLI на ПК (agy.exe) должен идти через прокси поддерживаемого региона (VPN на телефоне не нужен). Опциональный прокси можно указать в Настройках → AI и MCP."}
              </div>
              <button
                type="button"
                class="warn-cfg-btn"
                onclick={() => {
                  store.settingsSection = "mcp";
                  store.settingsDirectOpen = true;
                  store.settingsModalOpen = true;
                }}
              >
                {isEn() ? "Open AI & Proxy settings" : "Открыть настройки AI и прокси"}
              </button>
            {/if}
          </div>
        {/if}

        {#if lastAppliedSummary && !proposal && !running}
          <div class="applied-card hairline-panel">
            <div class="applied-head">
              <strong>
                {isEn()
                  ? `Applied: ${lastAppliedSummary.appliedCount} op(s)`
                  : `Применено: ${lastAppliedSummary.appliedCount} опер.`}
              </strong>
              <button type="button" class="ai-icon-btn" onclick={() => (lastAppliedSummary = null)} aria-label="Close">
                <Icon name="close" size={12} />
              </button>
            </div>
            {#if lastAppliedSummary.summary}
              <div class="applied-sub">{lastAppliedSummary.summary}</div>
            {/if}
            {#if lastAppliedSummary.changes.length > 0}
              <div class="applied-changes">
                {#each lastAppliedSummary.changes.slice(0, 6) as ch, ci (`${ci}-${ch.title}`)}
                  <button
                    type="button"
                    class="applied-ch-row"
                    onclick={async () => {
                      if (!ch.uid) return;
                      if (platform.caps.is_mobile) await store.openDetailOverlay(ch.uid);
                      else await store.selectItem(ch.uid);
                      store.highlightItemBriefly(ch.uid);
                    }}
                  >
                    <strong class="truncate">{ch.title}</strong>
                    <span class="truncate">{ch.delta}</span>
                  </button>
                {/each}
                {#if lastAppliedSummary.changes.length > 6}
                  <div class="applied-sub">… {isEn() ? `and ${lastAppliedSummary.changes.length - 6} more` : `и ещё ${lastAppliedSummary.changes.length - 6}`}</div>
                {/if}
              </div>
            {/if}
            <div class="applied-btns">
              {#if lastAppliedSummary.firstUid}
                <button
                  type="button"
                  class="btn-run sm"
                  onclick={async () => {
                    const uid = lastAppliedSummary?.firstUid;
                    if (!uid) return;
                    store.aiPanelOpen = false;
                    if (platform.caps.is_mobile) {
                      await store.openDetailOverlay(uid);
                    } else {
                      await store.selectItem(uid);
                    }
                    store.highlightItemBriefly(uid);
                  }}
                >
                  {isEn() ? "Show changes" : "Показать изменения"}
                </button>
              {/if}
              <button
                type="button"
                class="btn-tui"
                onclick={() => {
                  const id = lastAppliedSummary?.runId;
                  if (id) void rollbackRun(id);
                  lastAppliedSummary = null;
                }}
              >
                {isEn() ? "Rollback" : "Откатить"}
              </button>
            </div>
          </div>
        {/if}

        {#if running}
          <div class="ai-live-bar">
            <span class="ai-live-dot"></span>
            <span class="ai-live-txt truncate">{thinkingStage}</span>
            <span class="ai-live-tm tabular">{elapsedSec}{isEn() ? "s" : "с"}</span>
            <button
              type="button"
              class="ai-reason-toggle"
              onclick={() => void persistAiPatch({ show_reasoning: !showReasoning })}
            >
              {showReasoning
                ? (isEn() ? "Hide steps" : "Скрыть ход")
                : (isEn() ? "Show steps" : "Показать ход")}
            </button>
          </div>
          {#if (bufferedReasoningText || progressLog.length > 0) && showReasoning}
            <div class="ai-progress">
              <div class="prog-line">{bufferedReasoningText || progressLog.join("\n")}</div>
            </div>
          {/if}
        {/if}

        {#if proposal}
          <div class="diff-card hairline-panel">
            <div class="diff-head">
              <strong>
                {proposal.diff.ops.length > 0
                  ? `${t("proposalPlan")} · ${proposal.diff.allowed_count}${proposal.diff.blocked_count > 0 ? ` (${t("blocked")}: ${proposal.diff.blocked_count})` : ""}`
                  : (isEn() ? "AI Analysis & Advice" : "Разбор и рекомендации ИИ")}
              </strong>
              <span class="diff-model tabular">
                {proposal.model_id}{proposal.est_input_tokens ? ` · ${proposal.est_input_tokens} ${isEn() ? "tok" : "т."}` : ""}
              </span>
            </div>
            <div class="diff-summary">{scrubRawKeys(proposal.diff.summary || "")}</div>
            {#if proposal.diff.reasoning}
              <div class="diff-reason-wrap">
                <button
                  type="button"
                  class="ai-reason-toggle"
                  onclick={() => void persistAiPatch({ show_reasoning: !showReasoning })}
                >
                  {showReasoning
                    ? (isEn() ? "Hide reasoning" : "Скрыть рассуждения")
                    : (isEn() ? "Show reasoning" : "Показать рассуждения")}
                </button>
                {#if showReasoning}
                  <div class="diff-reason">{proposal.diff.reasoning}</div>
                {/if}
              </div>
            {/if}

            {#if hasAdvisory}
              <div class="adv-card">
                {#if proposal.diff.insights?.length}
                  <ul class="adv-insights">
                    {#each proposal.diff.insights as ins}
                      <li>{ins}</li>
                    {/each}
                  </ul>
                {/if}
                {#if inlineAdvisoryData.hasMatches}
                  <!-- svelte-ignore a11y_click_events_have_key_events -->
                  <!-- svelte-ignore a11y_no_static_element_interactions -->
                  <div class="adv-md-blocks selectable" onclick={handleAdvisoryClick}>
                    {#each inlineAdvisoryData.blocks as blk, bi (bi)}
                      <div class="adv-block">
                        <div class="adv-md">{@html blk.html}</div>
                        {#if blk.ops.length > 0}
                          <div class="inline-op-chips">
                            {#each blk.ops as op (op.index)}
                              {@const opChecked = selectedOps[op.index] !== false}
                              <button
                                type="button"
                                class="inline-op-chip"
                                class:checked={opChecked}
                                role="checkbox"
                                aria-checked={opChecked}
                                onclick={() => {
                                  selectedOps = { ...selectedOps, [op.index]: !opChecked };
                                }}
                                title={op.target_title}
                              >
                                <span class="ai-chk-box" class:checked={opChecked} aria-hidden="true">
                                  {#if opChecked}
                                    <svg class="tl-chk-svg" viewBox="0 0 16 16"><path d="M3.2 8.4L6.4 11.6L12.8 4.8" /></svg>
                                  {/if}
                                </span>
                                <span class="inline-op-txt">{formatOpChipText(op)}</span>
                              </button>
                            {/each}
                          </div>
                        {/if}
                      </div>
                    {/each}
                  </div>
                {:else if advisoryHtml}
                  <!-- svelte-ignore a11y_click_events_have_key_events -->
                  <!-- svelte-ignore a11y_no_static_element_interactions -->
                  <div class="adv-md selectable" onclick={handleAdvisoryClick}>{@html advisoryHtml}</div>
                {/if}
                <div class="adv-actions">
                  <button type="button" class="btn-tui" onclick={() => void copyAdvisory()}>
                    <Icon name="copy" size={12} /> {isEn() ? "Copy" : "Копировать"}
                  </button>
                  <button type="button" class="btn-tui" onclick={() => void saveAdvisoryAsNote()}>
                    <Icon name="note" size={12} /> {isEn() ? "Save as Note" : "Сохранить как заметку"}
                  </button>
                </div>
                {#if proposal.diff.follow_ups?.length}
                  <div class="adv-followups-box">
                    <div class="fu-title">{isEn() ? "Select follow-ups to refine (multi-select):" : "Выберите уточнения (можно несколько):"}</div>
                    <div class="adv-followups">
                      {#each proposal.diff.follow_ups as fu}
                        {@const checked = selectedFollowUps.includes(fu)}
                        <button type="button" class="fu-chip" class:checked onclick={() => toggleFollowUp(fu)}>
                          <span class="ai-chk-box" class:checked aria-hidden="true">
                            {#if checked}
                              <svg class="tl-chk-svg" viewBox="0 0 16 16"><path d="M3.2 8.4L6.4 11.6L12.8 4.8" /></svg>
                            {/if}
                          </span>
                          <span>{fu}</span>
                        </button>
                      {/each}
                    </div>
                  </div>
                {/if}
              </div>
            {/if}

            {#if batchVariantGroups.length > 0}
              <div class="diff-ops" style="margin-bottom:8px;">
                <div class="other-ops-head">
                  {isEn() ? `Pick 1 variant per task (${batchVariantGroups.length})` : `Выберите 1 вариант для каждой задачи (${batchVariantGroups.length})`}
                </div>
                {#each batchVariantGroups as vg (vg.uid)}
                  {@const allIdxs = vg.opts.map((o) => o.idx)}
                  {@const curPick = batchVariantPick[vg.uid] ?? vg.opts[0].idx}
                  <div class="diff-op" style="display:flex;flex-direction:column;gap:6px;">
                    <div class="op-title-wrap" style="font-size:12px;font-weight:600;">{vg.origTitle}</div>
                    <div style="display:flex;flex-direction:column;gap:4px;">
                      {#each vg.opts as opt (opt.idx)}
                        <button
                          type="button"
                          class="fu-chip"
                          class:checked={curPick === opt.idx && selectedOps[opt.idx] !== false}
                          onclick={() => pickBatchVariant(vg.uid, opt.idx, allIdxs)}
                          style="justify-content:flex-start;text-align:left;"
                        >
                          <span>{curPick === opt.idx && selectedOps[opt.idx] !== false ? "●" : "○"}</span>
                          <span>{opt.title}</span>
                        </button>
                      {/each}
                    </div>
                    <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;font-size:11px;color:var(--ink-secondary);">
                      <label style="display:inline-flex;align-items:center;gap:5px;cursor:pointer;">
                        <input
                          type="checkbox"
                          checked={Boolean(batchKeepOrig[vg.uid])}
                          onchange={(e) => (batchKeepOrig = { ...batchKeepOrig, [vg.uid]: (e.currentTarget as HTMLInputElement).checked })}
                        />
                        <span>{isEn() ? "Keep original in parentheses" : "Оставить исходное в скобках"}</span>
                      </label>
                      <button
                        type="button"
                        class="ai-tool-btn"
                        onclick={() => {
                          const nextSel = { ...selectedOps };
                          for (const idx of allIdxs) nextSel[idx] = false;
                          selectedOps = nextSel;
                        }}
                      >
                        {isEn() ? "Skip" : "Пропустить"}
                      </button>
                    </div>
                    <input
                      type="text"
                      value={batchCustomTitle[vg.uid] ?? ""}
                      oninput={(e) => {
                        const val = (e.currentTarget as HTMLInputElement).value;
                        batchCustomTitle = { ...batchCustomTitle, [vg.uid]: val };
                        if (val.trim().length > 0 && !allIdxs.some((idx) => selectedOps[idx] !== false)) {
                          pickBatchVariant(vg.uid, allIdxs[0], allIdxs);
                        }
                      }}
                      placeholder={isEn() ? "Or type custom wording..." : "Или своя формулировка..."}
                      style="width:100%;height:26px;padding:0 8px;border-radius:6px;border:1px solid var(--border-subtle);background:var(--bg-void);color:var(--ink-primary);font-size:11.5px;"
                    />
                  </div>
                {/each}
              </div>
            {/if}

            {#if remainingOps.length > 0}
              {#if inlineAdvisoryData.hasMatches}
                <div class="other-ops-head">
                  {isEn() ? `Other actions (${remainingOps.length})` : `Прочие действия (${remainingOps.length})`}
                </div>
              {/if}
              <div class="diff-ops">
                {#each remainingOps as op (op.index)}
                  {@const opChecked = selectedOps[op.index] !== false}
                  <div class="diff-op" class:blocked={!op.allowed}>
                    <div class="op-top">
                      {#if op.allowed}
                        <button
                          type="button"
                          class="ai-chk-box op-chk-btn"
                          class:checked={opChecked}
                          role="checkbox"
                          aria-checked={opChecked}
                          onclick={() => {
                            selectedOps = { ...selectedOps, [op.index]: !opChecked };
                          }}
                          title={isEn() ? "Include operation" : "Включить операцию в применение"}
                        >
                          {#if opChecked}
                            <svg class="tl-chk-svg" viewBox="0 0 16 16" aria-hidden="true"><path d="M3.2 8.4L6.4 11.6L12.8 4.8" /></svg>
                          {/if}
                        </button>
                      {/if}
                      <span class="op-badge">{formatOpLabel(op)}</span>
                      <span class="op-title op-title-wrap">{op.target_title}</span>
                      <span class="op-risk" class:danger={!op.allowed}>{op.allowed ? "" : "BLOCKED"}</span>
                    </div>
                    {#if op.allowed}
                      <div class="op-delta">
                        <span class="delta-after">{formatOpChipText(op)}</span>
                      </div>
                      {#if (op.detail_lines?.length ?? 0) > 0}
                        <button
                          type="button"
                          class="op-det-toggle"
                          onclick={() => (expandedDiffDetails = { ...expandedDiffDetails, [op.index]: !expandedDiffDetails[op.index] })}
                        >
                          {expandedDiffDetails[op.index]
                            ? (isEn() ? "Hide details" : "Скрыть детали")
                            : (isEn() ? `Details (${op.detail_lines?.length ?? 0})` : `Детали (${op.detail_lines?.length ?? 0})`)}
                        </button>
                        {#if expandedDiffDetails[op.index]}
                          <div class="op-det-lines selectable">
                            {#each op.detail_lines ?? [] as line}
                              <div class="op-det-line">{line}</div>
                            {/each}
                          </div>
                        {/if}
                      {/if}
                    {:else}
                      <div class="op-block-msg">{op.block_reason}</div>
                    {/if}
                  </div>
                {/each}
              </div>
            {/if}

            {#if refineOpen || selectedFollowUps.length > 0}
              <div class="refine-box">
                {#if selectedFollowUps.length > 0}
                  <div class="refine-sel-note">
                    {isEn() ? `Selected refinements: ${selectedFollowUps.length}` : `Выбрано уточнений: ${selectedFollowUps.length}`}
                  </div>
                {/if}
                <textarea
                  rows="2"
                  class="refine-input"
                  bind:value={refineDraft}
                  placeholder={isEn() ? "Optional extra note (keeps current plan ops)..." : "Доп. комментарий к уточнению (текущие пункты сохранятся)..."}
                ></textarea>
                <div class="refine-acts">
                  <button
                    type="button"
                    class="btn-tui"
                    onclick={() => { selectedFollowUps = []; refineDraft = ""; refineOpen = false; pendingApplyWarn = false; }}
                  >
                    {isEn() ? "Clear" : "Сброс"}
                  </button>
                  <button
                    type="button"
                    class="btn-run sm"
                    disabled={selectedFollowUps.length === 0 && !refineDraft.trim()}
                    onclick={() => {
                      const parts = [...selectedFollowUps];
                      if (refineDraft.trim()) parts.push(refineDraft.trim());
                      const merged = `${isEn() ? "Preserve currently selected ops and merge these refinements:" : "Сохрани уже выбранные операции и дополни план следующими уточнениями:"}\n- ${parts.join("\n- ")}`;
                      selectedFollowUps = [];
                      refineDraft = "";
                      pendingApplyWarn = false;
                      void runProposal(merged, true);
                    }}
                  >
                    {isEn() ? "Update & merge" : "Обновить и объединить"}
                  </button>
                </div>
              </div>
            {/if}

            {#if pendingApplyWarn}
              <div class="pending-refine-warn">
                <span>{isEn() ? "You have pending refinements. Merge them first or apply current plan only?" : "Есть не применённые уточнения. Объединить их или применить только текущий план?"}</span>
                <div class="refine-acts">
                  <button
                    type="button"
                    class="btn-tui"
                    onclick={() => {
                      const parts = [...selectedFollowUps];
                      if (refineDraft.trim()) parts.push(refineDraft.trim());
                      const merged = `${isEn() ? "Preserve currently selected ops and merge:" : "Сохрани выбранные операции и объедини:"}\n- ${parts.join("\n- ")}`;
                      selectedFollowUps = [];
                      refineDraft = "";
                      pendingApplyWarn = false;
                      void runProposal(merged, true);
                    }}
                  >
                    {isEn() ? `Update & merge (+${selectedFollowUps.length + (refineDraft.trim() ? 1 : 0)})` : `Обновить и объединить (+${selectedFollowUps.length + (refineDraft.trim() ? 1 : 0)})`}
                  </button>
                  <button type="button" class="btn-run sm" onclick={() => void applyDiff(true)}>
                    {isEn() ? "Apply current only" : "Применить только текущий"}
                  </button>
                </div>
              </div>
            {/if}

            <div class="diff-actions">
              <button type="button" class="btn-tui" onclick={() => (proposal = null)}>{t("reject")}</button>
              <button type="button" class="btn-tui" onclick={() => (refineOpen = !refineOpen)}>
                {isEn() ? "Refine" : "Уточнить"}
              </button>
              {#if proposal.diff.ops.length > 0}
                <button
                  type="button"
                  class="btn-run"
                  disabled={selectedAllowedCount === 0 || applying}
                  onclick={() => void applyDiff()}
                >
                  <Icon name="check" size={14} /> {applying ? "..." : `${t("apply")} (${selectedAllowedCount}/${proposal.diff.allowed_count})`}
                </button>
              {/if}
            </div>
          </div>
        {:else if !running}
          <div class="qa-section">
            <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;margin-bottom:4px;">
              <div class="qa-sec-title" style="margin:0;">{isEn() ? "Quick scenarios (tap to run)" : "Быстрые сценарии (клик — сразу запуск)"}</div>
              <button
                type="button"
                class="ai-tool-btn"
                onclick={openNewSkillEditor}
                title={isEn() ? "Create custom AI scenario" : "Создать свой AI-сценарий"}
              >
                + {isEn() ? "Scenario" : "Сценарий"}
              </button>
            </div>
            {#if skillEditorOpen}
              <div class="adv-card" style="display:flex;flex-direction:column;gap:6px;margin-bottom:8px;padding:10px;">
                <input
                  type="text"
                  bind:value={skillNameDraft}
                  placeholder={isEn() ? "Scenario title..." : "Название сценария..."}
                  style="width:100%;height:30px;padding:0 8px;border-radius:7px;border:1px solid var(--border-default);background:var(--bg-void);color:var(--ink-primary);font-size:12px;"
                />
                <select
                  bind:value={skillScopeDraft}
                  style="height:28px;border-radius:7px;border:1px solid var(--border-default);background:var(--bg-void);color:var(--ink-primary);font-size:12px;padding:0 6px;"
                >
                  <option value="all">{isEn() ? "All scopes" : "Все разделы"}</option>
                  <option value="today">{isEn() ? "Today" : "Сегодня"}</option>
                  <option value="inbox">{isEn() ? "Inbox" : "Входящие"}</option>
                  <option value="projects">{isEn() ? "Projects" : "Проекты"}</option>
                  <option value="task">{isEn() ? "Task" : "Задача"}</option>
                  <option value="selected">{isEn() ? "Selected" : "Выбранные"}</option>
                  <option value="notes">{isEn() ? "Notes" : "Заметки"}</option>
                  <option value="habits">{isEn() ? "Habits" : "Привычки"}</option>
                  <option value="statistics">{isEn() ? "Statistics" : "Статистика"}</option>
                </select>
                <textarea
                  rows="3"
                  bind:value={skillPromptDraft}
                  placeholder={isEn() ? "Prompt template..." : "Текст промпта для сценария..."}
                  style="width:100%;padding:6px 8px;border-radius:7px;border:1px solid var(--border-default);background:var(--bg-void);color:var(--ink-primary);font-size:12px;resize:vertical;"
                ></textarea>
                <div style="display:flex;justify-content:flex-end;gap:6px;">
                  <button type="button" class="btn-tui" onclick={() => (skillEditorOpen = false)}>{t("cancel")}</button>
                  <button type="button" class="btn-run sm" disabled={!skillNameDraft.trim() || !skillPromptDraft.trim()} onclick={() => void saveCustomSkill()}>
                    {t("save")}
                  </button>
                </div>
              </div>
            {/if}
            <div class="qa-grid">
              {#each scopedCustomSkills as sk (sk.id)}
                <div class="qa-card-wrap">
                  <button type="button" class="qa-card" onclick={() => void runProposal(sk.prompt)}>
                    <span class="qa-ico"><Icon name="sparkles" size={14} color="var(--accent-text)" /></span>
                    <div class="qa-txt">
                      <span class="qa-lbl">{sk.name}</span>
                      <span class="qa-sub truncate">{sk.prompt.slice(0, 72)}</span>
                    </div>
                  </button>
                  <div style="display:flex;flex-direction:column;gap:2px;">
                    <button type="button" class="qa-edit-btn" title={isEn() ? "Edit scenario" : "Изменить"} onclick={() => openEditSkill(sk)}>
                      <Icon name="edit" size={11} />
                    </button>
                    <button type="button" class="qa-edit-btn" title={isEn() ? "Move up" : "Выше"} onclick={() => void moveCustomSkill(sk.id, -1)}>↑</button>
                    <button type="button" class="qa-edit-btn" title={isEn() ? "Move down" : "Ниже"} onclick={() => void moveCustomSkill(sk.id, 1)}>↓</button>
                    <button type="button" class="qa-edit-btn" title={isEn() ? "Delete" : "Удалить"} onclick={() => void deleteCustomSkill(sk.id)}>
                      <Icon name="close" size={11} />
                    </button>
                  </div>
                </div>
              {/each}
              {#each quickActions as qa}
                <div class="qa-card-wrap">
                  <button type="button" class="qa-card" onclick={() => void runProposal(qa.prompt)}>
                    <span class="qa-ico"><Icon name={qa.icon} size={14} color="var(--accent-text)" /></span>
                    <div class="qa-txt">
                      <span class="qa-lbl">{qa.label}</span>
                      <span class="qa-sub">{qa.sub}</span>
                    </div>
                  </button>
                  <button
                    type="button"
                    class="qa-edit-btn"
                    title={isEn() ? "Insert prompt into editor" : "Подставить в поле для правки"}
                    aria-label={isEn() ? "Insert prompt into editor" : "Подставить в поле для правки"}
                    onclick={() => (promptText = qa.prompt)}
                  >
                    <Icon name="edit" size={12} />
                  </button>
                </div>
              {/each}
            </div>
          </div>
        {/if}
      </div>

      <footer class="ai-composer">
        <div class="ai-model-row">
          <select
            class="model-sel"
            bind:value={selectedModel}
            onchange={() => void persistAiPatch({ model_id: selectedModel })}
            title={isEn() ? "AI model" : "Модель ИИ"}
          >
            {#if availableModels.length === 0}
              <option value={selectedModel}>{selectedModel}</option>
            {:else}
              {#each availableModels as m (m.id)}
                <option value={m.id}>{m.label || m.id}</option>
              {/each}
            {/if}
          </select>
          {#if !modelHasEffort}
            <select
              class="effort-sel"
              bind:value={selectedEffort}
              onchange={() => void persistAiPatch({ effort: selectedEffort })}
              title={isEn() ? "Reasoning effort" : "Глубина рассуждений (effort)"}
            >
              <option value="low">low</option>
              <option value="medium">med</option>
              <option value="high">high</option>
              <option value="xhigh">xhigh</option>
              <option value="max">max</option>
            </select>
          {/if}
        </div>

        <div class="ai-composer-bar">
          <span class="ai-composer-lbl">{isEn() ? "Prompt" : "Запрос к AI"}</span>
          <div class="ai-composer-tools">
            {#if promptText}
              <button
                type="button"
                class="ai-tool-btn"
                onclick={() => (promptText = "")}
                title={isEn() ? "Clear prompt" : "Очистить поле"}
              >
                {isEn() ? "Clear" : "Очистить"}
              </button>
            {/if}
            <button
              type="button"
              class="ai-tool-btn"
              onclick={() => (composerExpanded = !composerExpanded)}
              title={composerExpanded
                ? (isEn() ? "Collapse editor" : "Свернуть поле")
                : (isEn() ? "Expand editor" : "Развернуть поле")}
            >
              {composerExpanded
                ? (isEn() ? "Collapse" : "Свернуть")
                : (isEn() ? "Expand" : "Развернуть")}
            </button>
          </div>
        </div>

        <textarea
          class="ai-prompt"
          class:expanded={composerExpanded}
          rows={composerExpanded ? 9 : 5}
          bind:value={promptText}
          placeholder={platform.caps.is_desktop
            ? (isEn() ? "Ask the assistant (Ctrl+Enter) — edits go to Diff first..." : "Поручение для ассистента (Ctrl+Enter) — изменения сначала попадут в Diff...")
            : (isEn() ? "Ask the assistant — edits go to Diff first..." : "Поручение для ассистента — изменения сначала попадут в Diff...")}
          onkeydown={(e) => {
            if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
              e.preventDefault();
              void runProposal();
            }
          }}
        ></textarea>

        <div class="ai-run-row">
          {#if running}
            <button type="button" class="btn-cancel" onclick={() => void cancelProposal()}>{isEn() ? "Stop generation" : "Остановить генерацию"}</button>
          {:else}
            <button type="button" class="btn-run" onclick={() => void runProposal()} disabled={!promptText.trim()}>
              <Icon name="sparkles" size={14} /> {isEn() ? "Propose plan" : "Предложить план"}
            </button>
          {/if}
        </div>
      </footer>
    {:else}
      <div class="ai-scroll">
        <div class="hist-seg">
          <button
            type="button"
            class:active={historyBucket === "all"}
            onclick={() => (historyBucket = "all")}
          >
            {isEn() ? `All (${sortedRunsHistory.length})` : `Все (${sortedRunsHistory.length})`}
          </button>
          <button
            type="button"
            class:active={historyBucket === "pending"}
            onclick={() => (historyBucket = "pending")}
          >
            {isEn() ? `Pending (${pendingRuns.length})` : `Ждут (${pendingRuns.length})`}
          </button>
          <button
            type="button"
            class:active={historyBucket === "processed"}
            onclick={() => (historyBucket = "processed")}
          >
            {isEn() ? `Done (${processedRuns.length})` : `Отработанные (${processedRuns.length})`}
          </button>
        </div>

        {#if visibleRuns.length === 0}
          <div class="ai-empty">
            {historyBucket === "pending"
              ? (isEn() ? "No pending proposals" : "Неотработанных запросов нет")
              : historyBucket === "processed"
                ? (isEn() ? "No processed runs yet" : "Отработанных запросов пока не было")
                : (isEn() ? "History is empty" : "История пуста")}
          </div>
        {:else}
          <div class="audit-list">
            {#each visibleRuns as run (run.id)}
              <div class="audit-row">
                <div class="audit-top">
                  <span class="audit-status st-{run.status}">
                    {run.status === "proposed"
                      ? (isEn() ? "PENDING" : "ЖДЁТ")
                      : run.status === "applied"
                        ? (isEn() ? "APPLIED" : "ПРИМЕНЁН")
                        : run.status === "rolled_back"
                          ? (isEn() ? "UNDONE" : "ОТКАЧЕН")
                          : run.status === "failed"
                            ? (isEn() ? "FAILED" : "ОШИБКА")
                            : run.status}
                  </span>
                  <span class="audit-model">{run.model_id}</span>
                  {#if run.source_device}
                    <span class="audit-dev" title={run.source_device}>{run.source_device.slice(0, 12)}</span>
                  {/if}
                  <span class="audit-tm tabular">{new Date(run.created_at).toLocaleString(isEn() ? "en-US" : "ru-RU", { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" })}</span>
                </div>
                <div class="audit-sum">{run.summary || run.prompt}</div>
                {#if run.summary && run.prompt && run.summary !== run.prompt}
                  <div class="audit-prompt-hint truncate">{run.prompt}</div>
                {/if}
                {#if run.diff && run.diff.ops.length > 0}
                  <button
                    type="button"
                    class="op-det-toggle"
                    onclick={() => (expandedAuditRuns = { ...expandedAuditRuns, [run.id]: !expandedAuditRuns[run.id] })}
                  >
                    {expandedAuditRuns[run.id]
                      ? (isEn() ? "Hide Diff" : "Скрыть Diff")
                      : (isEn() ? `Show Diff (${run.diff.ops.length})` : `Показать Diff (${run.diff.ops.length})`)}
                  </button>
                  {#if expandedAuditRuns[run.id]}
                    <div class="audit-diff-list">
                      {#each run.diff.ops as dop (dop.index)}
                        <div class="audit-diff-item">
                          <div class="op-top">
                            <span class="op-badge">{formatOpLabel(dop)}</span>
                            <span class="op-title truncate">{dop.target_title}</span>
                          </div>
                          {#if dop.before || dop.after}
                            <div class="op-delta">
                              <span class="delta-before">{scrubRawKeys(dop.before)}</span>
                              <span class="delta-arrow">→</span>
                              <span class="delta-after">{scrubRawKeys(dop.after)}</span>
                            </div>
                          {/if}
                          {#if (dop.detail_lines?.length ?? 0) > 0}
                            <div class="op-det-lines selectable">
                              {#each dop.detail_lines ?? [] as line}
                                <div class="op-det-line">{line}</div>
                              {/each}
                            </div>
                          {/if}
                        </div>
                      {/each}
                    </div>
                  {/if}
                {/if}
                <div class="audit-foot">
                  <span class="tabular">
                    {#if run.status === "proposed"}
                      {isEn() ? `Ops: ${run.diff?.ops.length ?? run.changeset?.ops.length ?? 0}` : `Операций: ${run.diff?.ops.length ?? run.changeset?.ops.length ?? 0}`}
                    {:else}
                      {isEn() ? `Applied: ${run.ops_applied}` : `Применено: ${run.ops_applied}`}{run.ops_blocked > 0 ? ` · ${isEn() ? "Blocked" : "Блок"}: ${run.ops_blocked}` : ""}
                    {/if}
                  </span>
                  <div class="audit-actions">
                    {#if run.status === "proposed"}
                      {#if run.changeset}
                        <button type="button" class="btn-rb" onclick={() => reopenProposedRun(run)}>
                          {isEn() ? "Open & Apply" : "Открыть и выполнить"}
                        </button>
                      {/if}
                      <button type="button" class="btn-del-run" onclick={() => void dismissHistoryRun(run.id)}>
                        {isEn() ? "Delete" : "Удалить"}
                      </button>
                    {:else}
                      <button
                        type="button"
                        class="btn-del-run"
                        onclick={() => {
                          promptText = run.prompt;
                          tab = "assist";
                        }}
                      >
                        {isEn() ? "Reuse" : "Повторить"}
                      </button>
                      {#if run.can_rollback}
                        <button type="button" class="btn-rb" onclick={() => void rollbackRun(run.id)}>
                          <Icon name="rotate-ccw" size={12} /> {isEn() ? "Rollback" : "Откатить"}
                        </button>
                      {:else if run.status === "failed" || run.status === "blocked"}
                        <button type="button" class="btn-del-run" onclick={() => void dismissHistoryRun(run.id)}>
                          {isEn() ? "Delete" : "Удалить"}
                        </button>
                      {/if}
                    {/if}
                  </div>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
  </aside>

  {#if shieldModalOpen}
    <div class="shield-modal-backdrop" role="presentation" onclick={() => (shieldModalOpen = false)}>
      <div class="shield-modal hairline-panel" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
        <h4>{isEn() ? "AI Shield (Protected contour)" : "Защищённый контур (AI Shield)"}</h4>
        <p class="sm-desc">
          {isEn()
            ? "• Shield ON: tasks, lists, and tags marked with AI Shield are completely hidden from the AI context and blocked from any edits.\n• Shield OFF: the AI may read protected items for planning context, while mutations remain protected by server-side safety checks."
            : "• Щит ВКЛ: задачи, списки и метки с отметкой AI Shield полностью скрыты от ИИ и защищены от правок.\n• Щит ВЫКЛ: ИИ может читать защищённые элементы для контекста, но изменения остаются ограничены проверками безопасности."}
        </p>
        {#if store.appPrefs.ai.exclude_protected && !shieldDisableConfirm}
          <div class="sm-btns">
            <button type="button" class="btn-tui" onclick={() => (shieldModalOpen = false)}>{isEn() ? "Keep ON" : "Оставить ВКЛ"}</button>
            <button type="button" class="btn-tui danger" onclick={() => (shieldDisableConfirm = true)}>
              {isEn() ? "Turn OFF..." : "Отключить..."}
            </button>
          </div>
        {:else if store.appPrefs.ai.exclude_protected && shieldDisableConfirm}
          <div class="sm-confirm">
            {isEn() ? "Confirm disabling AI Shield? Protected items will become visible to the AI context." : "Подтвердите отключение AI Shield: помеченные задачи станут видны в контексте ИИ."}
          </div>
          <div class="sm-btns">
            <button type="button" class="btn-tui" onclick={() => { shieldDisableConfirm = false; shieldModalOpen = false; }}>{isEn() ? "Cancel" : "Отмена"}</button>
            <button
              type="button"
              class="btn-tui danger"
              onclick={async () => {
                await persistAiPatch({ exclude_protected: false });
                shieldDisableConfirm = false;
                shieldModalOpen = false;
              }}
            >
              {isEn() ? "Confirm disable" : "Подтвердить отключение"}
            </button>
          </div>
        {:else}
          <div class="sm-btns">
            <button type="button" class="btn-tui" onclick={() => (shieldModalOpen = false)}>{isEn() ? "Close" : "Закрыть"}</button>
            <button
              type="button"
              class="btn-run sm"
              onclick={async () => {
                await persistAiPatch({ exclude_protected: true });
                shieldModalOpen = false;
              }}
            >
              {isEn() ? "Enable AI Shield" : "Включить AI Shield"}
            </button>
          </div>
        {/if}
      </div>
    </div>
  {/if}
{/if}

<style>
  :global(html.is-mobile-ui) .ai-drawer {
    position: fixed !important;
    inset: 0 !important;
    width: 100% !important;
    max-width: 100% !important;
    height: 100% !important;
    z-index: 80 !important;
    border-left: none;
    background: var(--bg-sidebar);
    padding-top: var(--mobile-safe-top, env(safe-area-inset-top, 0px));
    padding-bottom: var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px));
  }
  :global(html.is-mobile-ui) .shield-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    box-shadow: none;
    color: var(--accent-text);
  }
  :global(html.is-mobile-ui) .btn-run {
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    box-shadow: none;
    color: var(--btn-primary-fg);
  }
  .ai-mobile-dismiss-handle {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    min-height: 40px;
    padding: 4px 0 0;
    background: transparent;
    border: none;
    cursor: pointer;
    flex-shrink: 0;
  }
  .ai-geo-hint {
    margin-top: 6px;
    font-size: 11px;
    color: var(--ink-secondary);
    line-height: 1.35;
  }
  .applied-card {
    padding: 10px;
    border-radius: 10px;
    background: color-mix(in srgb, var(--ok, #22c55e) 12%, var(--bg-elevated));
    border: 1px solid color-mix(in srgb, var(--ok, #22c55e) 42%, transparent);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .applied-changes {
    display: flex;
    flex-direction: column;
    gap: 3px;
    max-height: 168px;
    overflow-y: auto;
  }
  .applied-ch-row {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 1px;
    text-align: left;
    padding: 5px 7px;
    border-radius: 6px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    font-size: 11.5px;
    color: var(--ink-secondary);
    cursor: pointer;
  }
  .applied-ch-row strong {
    color: var(--ink-primary);
    width: 100%;
  }
  .applied-ch-row:hover {
    border-color: var(--accent-border);
  }
  .applied-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12.5px;
  }
  .applied-sub {
    font-size: 11.5px;
    color: var(--ink-secondary);
  }
  .applied-btns,
  .refine-acts,
  .sm-btns {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    justify-content: flex-end;
  }
  .adv-followups-box {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .fu-title {
    font-size: 10.5px;
    color: var(--ink-muted);
  }
  .fu-chip.checked {
    background: color-mix(in srgb, var(--accent-solid, var(--accent)) 32%, transparent);
    border-color: var(--accent);
    font-weight: 600;
  }
  .fu-chk {
    font-size: 12px;
    line-height: 1;
  }
  .ai-chk-box {
    width: 17px;
    height: 17px;
    min-width: 17px;
    min-height: 17px;
    border-radius: 5px;
    border: 1.5px solid var(--border-strong);
    background: var(--bg-void);
    color: var(--chk-done-stroke, #ffffff);
  }
  .fu-chip {
    min-height: 36px;
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
  }
  :global(html.is-mobile-ui) .fu-chip {
    min-height: 44px;
  }
  .op-title-wrap {
    white-space: normal;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    line-height: 1.3;
  }
  .adv-md-blocks {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .adv-block {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .inline-op-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    padding-left: 6px;
  }
  .inline-op-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px;
    min-height: 30px;
    border-radius: 7px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
    font-size: 11px;
    text-align: left;
  }
  .inline-op-chip.checked {
    border-color: var(--accent-border);
    background: var(--accent-soft);
    color: var(--ink-primary);
  }
  :global(html.is-mobile-ui) .inline-op-chip {
    min-height: 44px;
    padding: 6px 10px;
  }
  .inline-op-txt {
    line-height: 1.25;
  }
  .other-ops-head {
    font-size: 10.5px;
    font-weight: 600;
    color: var(--ink-muted);
    text-transform: uppercase;
    letter-spacing: 0.4px;
    margin-top: 2px;
  }
  .prog-line {
    white-space: pre-wrap;
    word-break: break-word;
    line-height: 1.45;
  }
  .refine-box,
  .pending-refine-warn {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    font-size: 11.5px;
  }
  .pending-refine-warn {
    border-color: var(--warn, #f59e0b);
  }
  .refine-sel-note {
    font-size: 11px;
    color: var(--accent-text);
    font-weight: 600;
  }
  .shield-modal-backdrop {
    position: fixed;
    inset: 0;
    z-index: 140;
    background: rgba(0, 0, 0, 0.65);
    display: grid;
    place-items: center;
    padding: 16px;
  }
  .shield-modal {
    width: min(380px, 100%);
    background: var(--bg-elevated);
    border-radius: 14px;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .shield-modal h4 {
    margin: 0;
    font-size: 15px;
  }
  .sm-desc {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.45;
    white-space: pre-line;
    color: var(--ink-secondary);
  }
  .sm-confirm {
    font-size: 12px;
    color: var(--danger, #f87171);
    background: rgba(255, 77, 109, 0.12);
    padding: 8px 10px;
    border-radius: 8px;
  }
  .btn-tui.danger {
    color: var(--danger, #f87171);
    border-color: rgba(255, 77, 109, 0.45);
  }
  .ai-drawer {
    width: min(420px, calc(100vw - 16px));
    max-width: 100vw;
    box-sizing: border-box;
    flex-shrink: 0;
    height: 100%;
    background: var(--bg-sidebar, var(--bg-elevated));
    border-left: 1px solid var(--border-subtle);
    box-shadow: none;
    display: flex;
    flex-direction: column;
    z-index: 35;
  }
  .ai-drawer.replace-detail {
    width: auto;
    flex: 1 1 0%;
    min-width: 380px;
    max-width: none;
  }
  .ai-drawer.centered-beside {
    width: clamp(320px, 24vw, 380px);
  }
  .ai-drawer.overlay {
    position: fixed;
    right: 0;
    top: 0;
    bottom: 0;
    width: min(376px, calc(100vw - 48px));
    z-index: 55;
    box-shadow: -14px 0 42px rgba(0, 0, 0, 0.65);
  }
  .ai-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 11px 12px 9px;
    border-bottom: 1px solid var(--border-subtle);
    gap: 8px;
  }
  .ai-head.with-wc {
    padding-top: 34px;
  }
  .ai-title-row {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
  }
  .ai-logo-dot {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }
  .ai-title-row h3 {
    margin: 0;
    font-size: 15px;
    font-weight: 700;
    color: var(--ink-primary);
    white-space: nowrap;
  }
  .ai-coach-badge {
    display: inline-flex;
    align-items: center;
    padding: 2px 7px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
    white-space: nowrap;
  }
  .ai-prov-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 10.5px;
    padding: 2px 7px;
    border-radius: 99px;
    background: var(--bg-interactive);
    color: var(--ink-secondary);
    border: 1px solid var(--border-subtle);
    white-space: nowrap;
  }
  .status-led {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--warn);
  }
  .status-led.ok {
    background: var(--ok, #38b87c);
  }
  .ai-head-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }
  .ai-icon-btn {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    display: grid;
    place-items: center;
    color: var(--ink-secondary);
  }
  .ai-icon-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .ai-subbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .ai-sub-right {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .ai-seg {
    display: inline-flex;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 2px;
    gap: 2px;
  }
  .ai-seg button {
    padding: 4px 10px;
    border-radius: 6px;
    font-size: 11.5px;
    color: var(--ink-secondary);
  }
  .ai-seg button.active {
    background: var(--bg-interactive);
    color: var(--ink-primary);
    font-weight: 600;
  }
  .sys-pill {
    font-size: 10.5px;
    padding: 3px 7px;
    border-radius: 99px;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    color: var(--ink-secondary);
  }
  .sys-pill:hover {
    border-color: var(--accent-border);
    color: var(--accent-text);
  }
  .shield-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11px;
    padding: 4px 8px;
    border-radius: 99px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
    white-space: nowrap;
  }
  .shield-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--ink-primary);
  }
  .ai-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .scope-card {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 9px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
  }
  .scope-lbl {
    font-size: 11px;
    color: var(--ink-muted);
    white-space: nowrap;
  }
  .scope-sel {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    font-size: 12px;
    color: var(--ink-primary);
  }
  .scope-sel option {
    background: var(--bg-elevated);
    color: var(--ink-primary);
  }
  .tok-pill {
    font-size: 10px;
    color: var(--ink-muted);
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 5px;
    padding: 1px 5px;
    white-space: nowrap;
    flex-shrink: 0;
  }
  .qa-section {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .qa-sec-title {
    font-size: 10.5px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.4px;
    color: var(--ink-muted);
    padding: 2px 2px 0;
  }
  .qa-grid {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .qa-card-wrap {
    display: flex;
    align-items: stretch;
    gap: 5px;
  }
  .qa-card {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: flex-start;
    gap: 9px;
    padding: 8px 10px;
    border-radius: 9px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    text-align: left;
    transition: border-color 0.12s, background 0.12s;
  }
  .qa-card:hover {
    border-color: var(--accent-border);
    background: var(--bg-interactive);
  }
  .qa-edit-btn {
    width: 30px;
    flex: 0 0 30px;
    border-radius: 8px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    color: var(--ink-muted);
    display: grid;
    place-items: center;
  }
  .qa-edit-btn:hover {
    border-color: var(--accent-border);
    color: var(--accent-text);
    background: var(--bg-interactive);
  }
  .adv-card {
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 9px 10px;
    display: flex;
    flex-direction: column;
    gap: 7px;
  }
  .adv-insights {
    margin: 0;
    padding-left: 16px;
    font-size: 11.5px;
    color: var(--ink-primary);
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .adv-md {
    font-size: 12px;
    color: var(--ink-secondary);
    line-height: 1.48;
  }
  .adv-md :global(h1),
  .adv-md :global(h2),
  .adv-md :global(h3) {
    margin: 6px 0 3px;
    font-size: 12.5px;
    color: var(--ink-primary);
  }
  .adv-md :global(p) {
    margin: 3px 0;
  }
  .adv-md :global(ul),
  .adv-md :global(ol) {
    margin: 3px 0;
    padding-left: 16px;
  }
  .adv-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .adv-followups {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
  .fu-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 8px;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--ink-primary);
    font-size: 11px;
    text-align: left;
  }
  .refine-row {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .refine-input {
    flex: 1;
    min-width: 0;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 7px;
    padding: 6px 9px;
    font-size: 12px;
    color: var(--ink-primary);
  }
  .qa-ico {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    background: var(--accent-soft);
    display: grid;
    place-items: center;
    flex-shrink: 0;
    margin-top: 1px;
  }
  .qa-txt {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }
  .qa-lbl {
    font-size: 12px;
    font-weight: 600;
    color: var(--ink-primary);
  }
  .qa-sub {
    font-size: 11px;
    color: var(--ink-muted);
  }
  .ai-composer {
    padding: 10px 12px 12px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-void);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .ai-model-row {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .model-sel,
  .effort-sel {
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    border-radius: 7px;
    padding: 5px 8px;
    font-size: 11.5px;
    color: var(--ink-primary);
    min-width: 0;
  }
  .model-sel {
    flex: 1;
  }
  .effort-sel {
    flex: 0 0 72px;
  }
  .ai-composer-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .ai-composer-lbl {
    font-size: 11px;
    font-weight: 600;
    color: var(--ink-muted);
    letter-spacing: 0.02em;
  }
  .ai-composer-tools {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .ai-tool-btn,
  .ai-reason-toggle {
    font-size: 11px;
    font-weight: 600;
    color: var(--accent-text);
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 6px;
    padding: 2px 7px;
    flex-shrink: 0;
  }
  .ai-tool-btn:hover,
  .ai-reason-toggle:hover {
    border-color: var(--accent-border);
  }
  .ai-prompt {
    width: 100%;
    min-height: 120px;
    max-height: 300px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    border-radius: 8px;
    padding: 10px 12px;
    font-size: 13.5px;
    line-height: 1.45;
    color: var(--ink-primary);
    resize: vertical;
    overflow-y: auto;
    outline: none;
  }
  .ai-prompt.expanded {
    min-height: 220px;
  }
  :global(html.is-mobile-ui) .ai-prompt {
    font-size: 15px;
    resize: none;
  }
  .ai-prompt:focus {
    border-color: var(--accent);
  }
  .ai-live-bar {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 7px 9px;
    background: var(--bg-void);
    border: 1px solid var(--accent-border);
    border-radius: 8px;
    font-size: 11.5px;
  }
  .ai-live-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent);
    flex-shrink: 0;
    animation: aiPulse 1.2s ease-in-out infinite;
  }
  @keyframes aiPulse {
    0%, 100% { opacity: 0.35; }
    50% { opacity: 1; }
  }
  .ai-live-txt {
    flex: 1;
    min-width: 0;
    color: var(--ink-primary);
  }
  .ai-live-tm {
    color: var(--ink-muted);
    font-size: 11px;
    flex-shrink: 0;
  }
  .diff-reason-wrap {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
  }
  .hist-seg {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 4px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 3px;
    margin-bottom: 8px;
  }
  .hist-seg button {
    font-size: 11.5px;
    font-weight: 600;
    padding: 5px 8px;
    border-radius: 6px;
    color: var(--ink-secondary);
  }
  .hist-seg button.active {
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .st-proposed {
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .audit-prompt-hint {
    font-size: 11px;
    color: var(--ink-muted);
  }
  .audit-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    justify-content: flex-end;
  }
  .btn-del-run {
    padding: 3px 8px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
    font-size: 11px;
  }
  .btn-del-run:hover {
    border-color: var(--border-default);
    color: var(--ink-primary);
  }
  .ai-run-row {
    display: flex;
    gap: 6px;
  }
  .btn-run {
    flex: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    border-radius: 8px;
    padding: 8px 12px;
    font-size: 12.5px;
    font-weight: 600;
  }
  .btn-run:hover:not(:disabled) {
    background: var(--btn-primary-hover);
  }
  .btn-run:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
  .btn-tui,
  .btn-cancel {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    color: var(--ink-primary);
    border-radius: 7px;
    padding: 5px 9px;
    font-size: 12px;
  }
  .btn-tui:hover {
    border-color: var(--accent-border);
    color: var(--accent-text);
  }
  .btn-cancel {
    flex: 1;
    padding: 8px 12px;
    border-color: color-mix(in srgb, var(--danger) 50%, transparent);
    color: var(--danger);
  }
  .ai-checking,
  .ai-warn,
  .ai-error {
    font-size: 11.5px;
    padding: 8px 10px;
    border-radius: 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .ai-checking {
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
  }
  .ai-warn {
    background: color-mix(in srgb, var(--warn) 10%, transparent);
    border: 1px solid color-mix(in srgb, var(--warn) 35%, transparent);
    color: var(--warn);
  }
  .warn-cfg-btn {
    align-self: flex-start;
    padding: 3px 8px;
    border-radius: 6px;
    background: color-mix(in srgb, var(--warn) 16%, transparent);
    border: 1px solid color-mix(in srgb, var(--warn) 40%, transparent);
    color: var(--ink-primary);
    font-size: 11px;
    font-weight: 600;
  }
  .ai-error {
    background: rgba(255, 77, 109, 0.12);
    border: 1px solid rgba(255, 77, 109, 0.4);
    color: var(--danger);
    word-break: break-word;
  }
  .ai-progress {
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 8px 10px;
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--ink-secondary);
    max-height: 120px;
    overflow-y: auto;
  }
  .diff-card {
    background: var(--bg-elevated);
    border-radius: 10px;
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    border: 1px solid var(--accent-border);
  }
  .diff-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-size: 12px;
    gap: 6px;
  }
  .diff-model {
    font-size: 10.5px;
    color: var(--ink-muted);
  }
  .diff-summary {
    font-size: 12.5px;
    color: var(--ink-primary);
  }
  .diff-reason {
    font-size: 11.5px;
    color: var(--ink-muted);
  }
  .diff-ops {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .diff-op {
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 7px;
    padding: 7px 8px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 11.5px;
  }
  .diff-op.blocked {
    border-color: rgba(255, 77, 109, 0.45);
    background: rgba(255, 77, 109, 0.08);
  }
  .op-top {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .op-chk {
    accent-color: var(--accent);
    cursor: pointer;
    flex-shrink: 0;
  }
  .op-badge {
    font-family: var(--font-mono);
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 4px;
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .op-title {
    flex: 1;
    min-width: 0;
    font-weight: 600;
  }
  .op-risk {
    font-size: 10px;
    color: var(--ink-muted);
    text-transform: uppercase;
  }
  .op-risk.danger {
    color: var(--danger);
    font-weight: 700;
  }
  .op-delta {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    color: var(--ink-secondary);
  }
  .delta-before {
    opacity: 0.7;
  }
  .delta-arrow {
    color: var(--accent-text);
  }
  .delta-after {
    color: var(--ink-primary);
  }
  .op-det-toggle {
    align-self: flex-start;
    font-size: 10.5px;
    color: var(--accent-text);
    padding: 1px 0;
  }
  .op-det-lines {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 5px 7px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    max-height: 150px;
    overflow-y: auto;
    font-size: 11px;
    color: var(--ink-secondary);
  }
  .op-block-msg {
    color: var(--danger);
    font-size: 11px;
  }
  .diff-actions {
    display: flex;
    gap: 6px;
    padding-top: 4px;
  }
  .audit-list {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }
  .audit-row {
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 11.5px;
  }
  .audit-diff-list {
    display: flex;
    flex-direction: column;
    gap: 5px;
    margin-top: 2px;
  }
  .audit-diff-item {
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 6px;
    padding: 5px 7px;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .audit-top {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .audit-status {
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 4px;
    text-transform: uppercase;
    font-weight: 700;
  }
  .st-applied {
    background: color-mix(in srgb, var(--ok) 16%, transparent);
    color: var(--ok);
  }
  .st-rolled_back {
    background: color-mix(in srgb, var(--warn) 16%, transparent);
    color: var(--warn);
  }
  .st-failed {
    background: rgba(255, 77, 109, 0.16);
    color: var(--danger);
  }
  .audit-model {
    flex: 1;
    color: var(--ink-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .audit-dev {
    font-size: 9.5px;
    padding: 1px 5px;
    border-radius: 999px;
    border: 1px solid var(--border-default);
    background: var(--bg-interactive);
    color: var(--ink-muted);
    max-width: 96px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex-shrink: 0;
  }
  .audit-tm {
    color: var(--ink-muted);
    font-size: 10.5px;
  }
  .audit-sum {
    color: var(--ink-primary);
  }
  .audit-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    color: var(--ink-muted);
  }
  .btn-rb {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 8px;
    border-radius: 6px;
    background: var(--bg-interactive);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
    font-size: 11px;
    font-weight: 600;
  }
  .ai-empty {
    margin: auto;
    color: var(--ink-muted);
    font-size: 12.5px;
  }
  .truncate {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
