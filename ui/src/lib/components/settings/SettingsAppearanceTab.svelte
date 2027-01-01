<script lang="ts">
  import {
    APP_ICONS,
    DEFAULT_POPOUT_TOOLBAR_ACTIONS,
    DEFAULT_WINDOW_DOCK_ACTIONS,
    type AppPrefsDto,
    type CustomThemeProfileDto,
    type DetailSectionId,
    type MobileBottomTabId,
  } from "../../api";
  import { isEn, t } from "../../i18n.svelte";
  import { platform } from "../../platform.svelte";
  import { QUICK_ACTION_MAP } from "../../quickActions";
  import { store } from "../../store.svelte";
  import {
    CURATED_ACCENTS,
    THEME_PRESETS,
    getPresetMeta,
    normalizeHex,
  } from "../../theme";
  import Icon from "../Icon.svelte";

  interface Props {
    highlightedSettingId: string | null;
    onSelectTheme: (id: AppPrefsDto["theme"]) => void;
  }

  let { highlightedSettingId, onSelectTheme }: Props = $props();

  let appearanceTab = $state<"theme" | "icons" | "display">("theme");
  let bgHexDraft = $state("");
  let fgHexDraft = $state("");
  let accHexDraft = $state("");
  let profileNameDraft = $state("");
  let savedProfiles = $derived<CustomThemeProfileDto[]>(store.appPrefs.custom_theme_profiles ?? []);

  async function saveCurrentAsProfile() {
    const nm = profileNameDraft.trim();
    if (!nm) return;
    const nowIso = new Date().toISOString();
    const prof: CustomThemeProfileDto = {
      id: `tp_${Date.now()}_${Math.random().toString(16).slice(2, 6)}`,
      name: nm,
      base_theme: store.appPrefs.theme,
      accent: normalizeHex(store.appPrefs.custom_accent) ?? getPresetMeta(store.appPrefs.theme).accent,
      background: normalizeHex(store.appPrefs.custom_background) ?? getPresetMeta(store.appPrefs.theme).bg,
      foreground: normalizeHex(store.appPrefs.custom_foreground) ?? getPresetMeta(store.appPrefs.theme).fg,
      created_at: nowIso,
      updated_at: nowIso,
    };
    profileNameDraft = "";
    await store.saveAppPrefs({
      custom_theme_profiles: [...savedProfiles, prof],
      active_custom_profile_id: prof.id,
    });
    store.showToast(isEn() ? `Theme profile "${nm}" saved` : `Профиль темы «${nm}» сохранён`);
  }

  async function applyThemeProfile(prof: CustomThemeProfileDto) {
    await store.saveAppPrefs({
      theme: (prof.base_theme === "plum" ? "plum" : "obsidian-neon") as AppPrefsDto["theme"],
      custom_accent: prof.accent ?? null,
      custom_background: prof.background ?? null,
      custom_foreground: prof.foreground ?? null,
      active_custom_profile_id: prof.id,
    });
  }

  async function updateActiveProfile(prof: CustomThemeProfileDto) {
    const next = savedProfiles.map((p) =>
      p.id === prof.id
        ? {
            ...p,
            base_theme: store.appPrefs.theme,
            accent: normalizeHex(store.appPrefs.custom_accent) ?? getPresetMeta(store.appPrefs.theme).accent,
            background: normalizeHex(store.appPrefs.custom_background) ?? getPresetMeta(store.appPrefs.theme).bg,
            foreground: normalizeHex(store.appPrefs.custom_foreground) ?? getPresetMeta(store.appPrefs.theme).fg,
            updated_at: new Date().toISOString(),
          }
        : p,
    );
    await store.saveAppPrefs({ custom_theme_profiles: next, active_custom_profile_id: prof.id });
    store.showToast(isEn() ? `Profile "${prof.name}" updated` : `Профиль «${prof.name}» обновлён`);
  }

  async function deleteThemeProfile(profId: string) {
    const next = savedProfiles.filter((p) => p.id !== profId);
    await store.saveAppPrefs({
      custom_theme_profiles: next,
      active_custom_profile_id: store.appPrefs.active_custom_profile_id === profId ? null : store.appPrefs.active_custom_profile_id ?? null,
    });
  }

  $effect(() => {
    const p = getPresetMeta(store.appPrefs.theme);
    bgHexDraft = (store.appPrefs.custom_background || p.bg).replace(/^#/, "").toUpperCase();
    fgHexDraft = (store.appPrefs.custom_foreground || p.fg).replace(/^#/, "").toUpperCase();
    accHexDraft = (store.appPrefs.custom_accent || p.accent).replace(/^#/, "").toUpperCase();
  });

  $effect(() => {
    if (!platform.caps.is_desktop && appearanceTab === "icons") {
      appearanceTab = "theme";
    }
  });

  $effect(() => {
    if (highlightedSettingId === "mobile_detail_style" || highlightedSettingId === "mobile_bottom_nav") {
      appearanceTab = "display";
    } else if (highlightedSettingId === "theme_icons") {
      appearanceTab = "theme";
    }
  });

  function applyCustomColor(
    field: "custom_background" | "custom_foreground" | "custom_accent",
    raw: string,
  ) {
    const norm = normalizeHex(raw);
    if (!norm) return;
    void store.saveAppPrefs({ [field]: norm });
  }

  function resetCustomColors() {
    void store.saveAppPrefs({
      custom_background: null,
      custom_foreground: null,
      custom_accent: null,
      active_custom_profile_id: null,
    });
  }

  let detailSectionLabels = $derived<Record<DetailSectionId, string>>({
    notes: isEn() ? "Notes & description (Markdown)" : "Заметки и описание (Markdown)",
    checklist: isEn() ? "Checklist" : "Чек-лист",
    subtasks: isEn() ? "Subtasks" : "Подзадачи",
  });

  const defaultDetailOrder: DetailSectionId[] = ["notes", "checklist", "subtasks"];

  function currentDetailOrder(): DetailSectionId[] {
    const raw = store.appPrefs.detail_section_order;
    if (Array.isArray(raw) && raw.length === defaultDetailOrder.length) return raw;
    return defaultDetailOrder;
  }

  function moveDetailSection(idx: number, dir: -1 | 1) {
    const next = [...currentDetailOrder()];
    const swapIdx = idx + dir;
    if (swapIdx < 0 || swapIdx >= next.length) return;
    [next[idx], next[swapIdx]] = [next[swapIdx], next[idx]];
    void store.saveAppPrefs({ detail_section_order: next });
  }

  const POPOUT_TOOLBAR_ITEMS: { id: string; ru: string; en: string }[] = [
    { id: "create_group", ru: "Создать группу (+)", en: "Create group (+)" },
    { id: "groups_menu", ru: "Меню групп окон", en: "Window groups menu" },
    { id: "detach_group", ru: "Убрать окно из группы", en: "Remove from group" },
    { id: "minimize_group", ru: "Свернуть группу", en: "Minimize group" },
    { id: "close_group", ru: "Закрыть группу", en: "Close group" },
    { id: "pick_window", ru: "Прикрепить окно кликом", en: "Attach window by click" },
    { id: "group_editor", ru: "Состав и хоткей", en: "Members & hotkey" },
    { id: "toggle_dock", ru: "Показать/скрыть Mini-Dock", en: "Toggle Mini-Dock" },
    { id: "pin", ru: "Закрепить поверх (F12)", en: "Pin on top (F12)" },
  ];

  const DOCK_TOOLBAR_ITEMS: { id: string; ru: string; en: string }[] = [
    { id: "create_group", ru: "Создать группу (+)", en: "Create group (+)" },
    { id: "pin_group", ru: "Закрепить группу поверх", en: "Pin active group" },
    { id: "pick_window", ru: "Прикрепить окно кликом", en: "Attach window by click" },
    { id: "group_editor", ru: "Настройка состава группы", en: "Configure group members" },
    { id: "minimize_all", ru: "Свернуть все группы", en: "Minimize all groups" },
    { id: "close_except_main", ru: "Закрыть все кроме главного", en: "Close all except main" },
    { id: "collapse", ru: "Свернуть/развернуть Mini-Dock", en: "Collapse/expand Mini-Dock" },
  ];

  function toggleToolbarPref(key: "popout_toolbar_actions" | "window_dock_actions", defaults: string[], id: string) {
    const cur = Array.isArray(store.appPrefs[key]) ? [...store.appPrefs[key]!] : [...defaults];
    const next = cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id];
    void store.saveAppPrefs({ [key]: next });
  }

  function moveToolbarPref(key: "popout_toolbar_actions" | "window_dock_actions", defaults: string[], id: string, dir: -1 | 1) {
    const cur = Array.isArray(store.appPrefs[key]) ? [...store.appPrefs[key]!] : [...defaults];
    const idx = cur.indexOf(id);
    if (idx < 0) return;
    const swap = idx + dir;
    if (swap < 0 || swap >= cur.length) return;
    [cur[idx], cur[swap]] = [cur[swap], cur[idx]];
    void store.saveAppPrefs({ [key]: cur });
  }

  function quickActionLabel(id: string, fallback: string): string {
    if (!isEn()) return fallback;
    switch (id) {
      case "due_today": return "Due today";
      case "due_tomorrow": return "Due tomorrow";
      case "priority_high": return "High priority";
      case "add_subtask": return "Add subtask";
      case "link_parent": return "Link parent task";
      case "pin": return "Pin / unpin";
      case "cancel": return "Won't Do";
      case "move": return "Move to";
      case "tags": return "Tags";
      case "focus": return "Start focus";
      case "duplicate": return "Duplicate";
      case "copy_link": return "Copy link";
      case "popout": return "Open in new window";
      case "convert_kind": return "Task ↔ Note";
      case "export_md": return "Export Markdown (.md)";
      case "delete": return "Move to trash";
      default: return fallback;
    }
  }

  const BOTTOM_TAB_OPTIONS: { id: MobileBottomTabId; labelRu: string; labelEn: string; icon: string }[] = [
    { id: "tasks", labelRu: "Задачи", labelEn: "Tasks", icon: "check-square" },
    { id: "calendar", labelRu: "Календарь", labelEn: "Calendar", icon: "calendar" },
    { id: "pomodoro", labelRu: "Фокус", labelEn: "Focus", icon: "pomodoro" },
    { id: "habits", labelRu: "Привычки", labelEn: "Habits", icon: "habits" },
    { id: "search", labelRu: "Поиск", labelEn: "Search", icon: "search" },
    { id: "statistics", labelRu: "Статистика", labelEn: "Statistics", icon: "bar-chart" },
  ];

  function toggleBottomTab(id: MobileBottomTabId) {
    const cur = store.appPrefs.mobile_bottom_tabs ?? ["tasks", "calendar", "pomodoro", "habits", "search"];
    if (cur.includes(id)) {
      if (cur.length <= 2) return;
      void store.saveAppPrefs({ mobile_bottom_tabs: cur.filter((x) => x !== id) });
    } else if (cur.length < 5) {
      void store.saveAppPrefs({ mobile_bottom_tabs: [...cur, id] });
    } else {
      store.showToast(isEn() ? "Maximum 5 bottom tabs" : "Максимум 5 вкладок в нижней панели");
    }
  }
</script>

<div class="st-group" data-setting-id="language-top" class:setting-pulse={highlightedSettingId === "language-top"}>
  <div class="st-row">
    <span class="st-row-lbl">{t("languageLabel")}</span>
    <select
      class="st-select"
      value={store.appPrefs.language}
      onchange={(e) => store.saveAppPrefs({ language: (e.currentTarget as HTMLSelectElement).value as "ru" | "en" })}
    >
      <option value="ru">Русский</option>
      <option value="en">English</option>
    </select>
  </div>
</div>

<div class="app-seg-wrap">
  <div class="app-seg">
    <button type="button" class:active={appearanceTab === "theme"} onclick={() => (appearanceTab = "theme")}>{t("themeTab")}</button>
    {#if platform.caps.is_desktop}
      <button type="button" class:active={appearanceTab === "icons"} onclick={() => (appearanceTab = "icons")}>{t("iconsTab")}</button>
    {/if}
    <button type="button" class:active={appearanceTab === "display"} onclick={() => (appearanceTab = "display")}>{t("screenTab")}</button>
  </div>
</div>

{#if appearanceTab === "theme"}
  {@const activePreset = getPresetMeta(store.appPrefs.theme)}
  {@const hasCustomColors = Boolean(store.appPrefs.custom_background || store.appPrefs.custom_foreground || store.appPrefs.custom_accent)}
  <div class="st-subhead" data-setting-id="theme_icons" class:setting-pulse={highlightedSettingId === "theme_icons"}>{isEn() ? "Color Theme" : "Цветовая тема"}</div>
  <div class="theme-grid">
    {#each THEME_PRESETS as preset (preset.id)}
      <button
        type="button"
        class="theme-card"
        class:active={store.appPrefs.theme === preset.id}
        onclick={() => onSelectTheme(preset.id)}
      >
        <div class="swatches">
          {#each preset.swatches as sw}
            <span style="background:{sw}"></span>
          {/each}
        </div>
        <div class="th-name">{preset.name}</div>
      </button>
    {/each}
  </div>

  <div class="st-subhead" style="margin-top:6px">{isEn() ? "Theme Palette (Antigravity style)" : "Палитра темы (как в Antigravity)"}</div>
  <div class="ag-theme-panel">
    <div class="ag-row">
      <span class="ag-lbl">{isEn() ? "UI Font" : "Шрифт интерфейса"}</span>
      <div class="ag-ctrl">
        <select
          class="ag-select"
          value={store.appPrefs.ui_font ?? "default"}
          onchange={(e) =>
            store.saveAppPrefs({
              ui_font: (e.currentTarget as HTMLSelectElement).value as AppPrefsDto["ui_font"],
            })}
        >
          <option value="default">{isEn() ? "Default (Segoe UI)" : "По умолчанию (Segoe UI)"}</option>
          <option value="system">System UI</option>
          <option value="inter">Inter</option>
          <option value="google-sans">Google Sans</option>
        </select>
      </div>
    </div>

    <div class="ag-row">
      <span class="ag-lbl">Preset</span>
      <div class="ag-ctrl">
        {#if hasCustomColors || store.appPrefs.active_custom_profile_id}
          <button type="button" class="ag-reset-btn" onclick={resetCustomColors} title={isEn() ? "Reset custom colors to preset" : "Сбросить пользовательские цвета к пресету"}>
            ↺
          </button>
        {/if}
        <select
          class="ag-select"
          value={store.appPrefs.active_custom_profile_id ? `profile:${store.appPrefs.active_custom_profile_id}` : `preset:${store.appPrefs.theme}`}
          onchange={(e) => {
            const val = (e.currentTarget as HTMLSelectElement).value;
            if (val.startsWith("profile:")) {
              const id = val.slice("profile:".length);
              const prof = savedProfiles.find((p) => p.id === id);
              if (prof) void applyThemeProfile(prof);
            } else if (val.startsWith("preset:")) {
              const presetId = val.slice("preset:".length) as AppPrefsDto["theme"];
              onSelectTheme(presetId);
              void store.saveAppPrefs({ active_custom_profile_id: null });
            }
          }}
        >
          <optgroup label={isEn() ? "Built-in themes" : "Встроенные темы"}>
            {#each THEME_PRESETS as preset (preset.id)}
              <option value={`preset:${preset.id}`}>{preset.name}</option>
            {/each}
          </optgroup>
          {#if savedProfiles.length > 0}
            <optgroup label={isEn() ? "Saved custom profiles" : "Пользовательские профили"}>
              {#each savedProfiles as prof (prof.id)}
                <option value={`profile:${prof.id}`}>{prof.name}</option>
              {/each}
            </optgroup>
          {/if}
        </select>
      </div>
    </div>

    <div class="ag-row">
      <span class="ag-lbl">Background</span>
      <div class="ag-hex-pill">
        <label class="ag-color-swatch" style="background: {normalizeHex(store.appPrefs.custom_background) || activePreset.bg}">
          <input
            type="color"
            value={normalizeHex(store.appPrefs.custom_background) || activePreset.bg}
            oninput={(e) => applyCustomColor("custom_background", (e.currentTarget as HTMLInputElement).value)}
          />
        </label>
        <span class="ag-hash">#</span>
        <input
          type="text"
          class="ag-hex-inp tabular"
          maxlength="7"
          bind:value={bgHexDraft}
          oninput={(e) => {
            const val = (e.currentTarget as HTMLInputElement).value;
            if (normalizeHex(val)) applyCustomColor("custom_background", val);
          }}
        />
      </div>
    </div>

    <div class="ag-row">
      <span class="ag-lbl">Foreground</span>
      <div class="ag-hex-pill">
        <label class="ag-color-swatch" style="background: {normalizeHex(store.appPrefs.custom_foreground) || activePreset.fg}">
          <input
            type="color"
            value={normalizeHex(store.appPrefs.custom_foreground) || activePreset.fg}
            oninput={(e) => applyCustomColor("custom_foreground", (e.currentTarget as HTMLInputElement).value)}
          />
        </label>
        <span class="ag-hash">#</span>
        <input
          type="text"
          class="ag-hex-inp tabular"
          maxlength="7"
          bind:value={fgHexDraft}
          oninput={(e) => {
            const val = (e.currentTarget as HTMLInputElement).value;
            if (normalizeHex(val)) applyCustomColor("custom_foreground", val);
          }}
        />
      </div>
    </div>

    <div class="ag-row ag-row-accent">
      <div class="ag-accent-left">
        <span class="ag-lbl">Accent</span>
        <div class="ag-quick-dots">
          {#each CURATED_ACCENTS as sw (sw.hex)}
            {@const curAcc = (normalizeHex(store.appPrefs.custom_accent) || activePreset.accent).toUpperCase()}
            <button
              type="button"
              class="ag-dot"
              class:active={curAcc === sw.hex.toUpperCase()}
              style="background:{sw.hex}"
              title="{sw.label} ({sw.hex})"
              aria-label={sw.label}
              onclick={() => applyCustomColor("custom_accent", sw.hex)}
            ></button>
          {/each}
        </div>
      </div>
      <div class="ag-hex-pill">
        <label class="ag-color-swatch" style="background: {normalizeHex(store.appPrefs.custom_accent) || activePreset.accent}">
          <input
            type="color"
            value={normalizeHex(store.appPrefs.custom_accent) || activePreset.accent}
            oninput={(e) => applyCustomColor("custom_accent", (e.currentTarget as HTMLInputElement).value)}
          />
        </label>
        <span class="ag-hash">#</span>
        <input
          type="text"
          class="ag-hex-inp tabular"
          maxlength="7"
          bind:value={accHexDraft}
          oninput={(e) => {
            const val = (e.currentTarget as HTMLInputElement).value;
            if (normalizeHex(val)) applyCustomColor("custom_accent", val);
          }}
        />
      </div>
    </div>
  </div>

  <div class="st-subhead" style="margin-top:8px">{isEn() ? "Saved Color Profiles" : "Сохранённые цветовые профили"}</div>
  <div class="tp-panel">
    <form class="tp-add-row" onsubmit={(e) => { e.preventDefault(); void saveCurrentAsProfile(); }}>
      <input
        type="text"
        class="tp-name-inp"
        bind:value={profileNameDraft}
        placeholder={isEn() ? "New profile name (e.g. Emerald Night)..." : "Имя профиля (напр. Изумрудная ночь)..."}
        maxlength="40"
      />
      <button type="submit" class="btn sm primary" disabled={!profileNameDraft.trim()}>
        {isEn() ? "Save profile" : "Сохранить профиль"}
      </button>
    </form>
    {#if savedProfiles.length === 0}
      <div class="st-note">{isEn() ? "Save your custom colors as named profiles to switch in 1 click across Desktop & Mobile." : "Сохраняйте наборы цветов в именованные профили для переключения в 1 клик на ПК и телефоне."}</div>
    {:else}
      <div class="tp-list">
        {#each savedProfiles as prof (prof.id)}
          {@const isActive = store.appPrefs.active_custom_profile_id === prof.id}
          <div class="tp-row" class:active={isActive}>
            <button type="button" class="tp-apply" onclick={() => void applyThemeProfile(prof)}>
              <span class="tp-swatches">
                <span style="background:{prof.background || '#070708'}"></span>
                <span style="background:{prof.accent || '#8A04ED'}"></span>
                <span style="background:{prof.foreground || '#FFFFFF'}"></span>
              </span>
              <span class="tp-lbl">{prof.name}</span>
              {#if isActive}<span class="tp-badge">{isEn() ? "Active" : "Активен"}</span>{/if}
            </button>
            <div class="tp-acts">
              <button type="button" class="btn sm" onclick={() => void updateActiveProfile(prof)} title={isEn() ? "Overwrite with current colors" : "Обновить текущими цветами"}>↻</button>
              <button type="button" class="btn sm" onclick={() => void deleteThemeProfile(prof.id)} title={isEn() ? "Delete profile" : "Удалить профиль"}>✕</button>
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </div>

{:else if appearanceTab === "icons" && platform.caps.is_desktop}
  <div class="st-subhead">{isEn() ? "App Icons (window, tray, and taskbar)" : "Иконки приложения (окно, трей и панель задач)"}</div>
  <div class="icon-grid">
    {#each APP_ICONS as ic (ic.id)}
      {@const active = store.appPrefs.app_icon === ic.id}
      <button
        type="button"
        class="app-icon-card"
        class:active
        onclick={() => store.setAppIcon(ic.id)}
        title={store.appPrefs.language === "en" ? ic.labelEn : ic.labelRu}
      >
        <div class="icon-img-wrap">
          <img src={ic.path} alt={isEn() ? ic.labelEn : ic.labelRu} width="54" height="54" />
          {#if active}
            <span class="ic-badge"><Icon name="check" size={11} strokeWidth={2.8} /></span>
          {/if}
        </div>
        <span class="ic-name">{store.appPrefs.language === "en" ? ic.labelEn : ic.labelRu}</span>
      </button>
    {/each}
  </div>

{:else}
  <div class="st-subhead">{isEn() ? "Display" : "Параметры экрана"}</div>
  <div class="st-group">
    <div class="st-row">
      <span class="st-row-lbl">{isEn() ? "Task list density" : "Плотность списка задач"}</span>
      <select
        class="st-select"
        value={store.appPrefs.display_density}
        onchange={(e) => store.saveAppPrefs({ display_density: (e.currentTarget as HTMLSelectElement).value as AppPrefsDto["display_density"] })}
      >
        <option value="compact">{isEn() ? "Compact" : "Компактная"}</option>
        <option value="comfortable">{isEn() ? "Comfortable" : "Свободная"}</option>
      </select>
    </div>
    <div class="st-row">
      <span class="st-row-lbl">{isEn() ? "Font size" : "Размер шрифта"}</span>
      <select
        class="st-select"
        value={store.appPrefs.font_scale}
        onchange={(e) => store.saveAppPrefs({ font_scale: (e.currentTarget as HTMLSelectElement).value as AppPrefsDto["font_scale"] })}
      >
        <option value="normal">{isEn() ? "Normal" : "Стандартный"}</option>
        <option value="large">{isEn() ? "Large" : "Крупный"}</option>
      </select>
    </div>
    <div class="st-row">
      <div>
        <div class="st-row-lbl">{isEn() ? "Show line numbers in editor" : "Номера строк в редакторе заметок"}</div>
        <div class="st-note">{isEn() ? "Hidden by default (Obsidian style). Reading mode (Ctrl+E) never shows line numbers." : "По умолчанию скрыты (в стиле Obsidian). Режим чтения (Ctrl+E) всегда без номеров."}</div>
      </div>
      <input
        type="checkbox"
        class="p5-switch"
        checked={store.appPrefs.editor_show_line_numbers}
        onchange={(e) => store.saveAppPrefs({ editor_show_line_numbers: (e.currentTarget as HTMLInputElement).checked })}
      />
    </div>
    <div class="st-row">
      <div>
        <div class="st-row-lbl">{isEn() ? "Show activity log in task card" : "Показывать историю изменений в карточке задачи"}</div>
        <div class="st-note">{isEn() ? "Controls visibility of the Activity Log section at the bottom of task details." : "Управляет видимостью блока «История изменений» внизу карточки задачи."}</div>
      </div>
      <input
        type="checkbox"
        class="p5-switch"
        checked={store.appPrefs.show_activity_log !== false}
        onchange={(e) => store.saveAppPrefs({ show_activity_log: (e.currentTarget as HTMLInputElement).checked })}
      />
    </div>
    <div class="st-row">
      <div>
        <div class="st-row-lbl">{isEn() ? "Formatting toolbar open by default" : "Панель форматирования открыта во всех вкладках"}</div>
        <div class="st-note">{isEn() ? "Synced globally across main window and all popout tabs." : "Синхронизируется между главным окном и всеми открытыми вкладками."}</div>
      </div>
      <input
        type="checkbox"
        class="p5-switch"
        checked={store.appPrefs.editor_toolbar_open !== false}
        onchange={(e) => store.saveAppPrefs({ editor_toolbar_open: (e.currentTarget as HTMLInputElement).checked })}
      />
    </div>
    {#if platform.caps.window_groups}
      <div class="st-row">
        <div>
          <div class="st-row-lbl">{isEn() ? "Floating Mini-Dock orientation" : "Ориентация плавающего Mini-Dock"}</div>
          <div class="st-note">{isEn() ? "Vertical column (default) or compact horizontal bar." : "Вертикальный столбец (по умолчанию) или горизонтальная строка."}</div>
        </div>
        <select
          class="st-select"
          value={store.appPrefs.window_dock_orientation === "horizontal" ? "horizontal" : "vertical"}
          onchange={(e) =>
            store.saveAppPrefs({
              window_dock_orientation: (e.currentTarget as HTMLSelectElement).value as "vertical" | "horizontal",
            })}
        >
          <option value="vertical">{isEn() ? "Vertical" : "Вертикально"}</option>
          <option value="horizontal">{isEn() ? "Horizontal" : "Горизонтально"}</option>
        </select>
      </div>
      <div class="st-row">
        <div>
          <div class="st-row-lbl">{isEn() ? "Hide popout top dock bar (all windows)" : "Скрывать верхний док во всех отдельных окнах"}</div>
          <div class="st-note">{isEn() ? "Synced globally across all open popout windows." : "Синхронизируется мгновенно между всеми открытыми окнами."}</div>
        </div>
        <input
          type="checkbox"
          class="p5-switch"
          checked={Boolean(store.appPrefs.popout_hide_top_bar)}
          onchange={(e) => store.saveAppPrefs({ popout_hide_top_bar: (e.currentTarget as HTMLInputElement).checked })}
        />
      </div>
    {/if}
  </div>

  {#if platform.caps.window_groups}
    {@const activePop = Array.isArray(store.appPrefs.popout_toolbar_actions) ? store.appPrefs.popout_toolbar_actions : DEFAULT_POPOUT_TOOLBAR_ACTIONS}
    {@const activeDock = Array.isArray(store.appPrefs.window_dock_actions) ? store.appPrefs.window_dock_actions : DEFAULT_WINDOW_DOCK_ACTIONS}
    <div class="st-card">
      <div class="card-title">{isEn() ? "Popout Titlebar Buttons" : "Кнопки верхней панели отдельных окон"}</div>
      <div class="sec-order-list">
        {#each [...activePop, ...POPOUT_TOOLBAR_ITEMS.map((x) => x.id).filter((id) => !activePop.includes(id))] as aid (aid)}
          {@const meta = POPOUT_TOOLBAR_ITEMS.find((x) => x.id === aid)}
          {#if meta}
            {@const checked = activePop.includes(aid)}
            {@const idx = activePop.indexOf(aid)}
            <div class="sec-order-row">
              <label style="display:inline-flex;align-items:center;gap:8px;cursor:pointer;">
                <input type="checkbox" {checked} onchange={() => toggleToolbarPref("popout_toolbar_actions", DEFAULT_POPOUT_TOOLBAR_ACTIONS, aid)} />
                <span class="st-row-lbl">{isEn() ? meta.en : meta.ru}</span>
              </label>
              {#if checked}
                <div class="btn-row">
                  <button type="button" class="btn sm" disabled={idx <= 0} onclick={() => moveToolbarPref("popout_toolbar_actions", DEFAULT_POPOUT_TOOLBAR_ACTIONS, aid, -1)}>↑</button>
                  <button type="button" class="btn sm" disabled={idx >= activePop.length - 1} onclick={() => moveToolbarPref("popout_toolbar_actions", DEFAULT_POPOUT_TOOLBAR_ACTIONS, aid, 1)}>↓</button>
                </div>
              {/if}
            </div>
          {/if}
        {/each}
      </div>
      <div class="btn-row end">
        <button type="button" class="btn sm" onclick={() => store.saveAppPrefs({ popout_toolbar_actions: [...DEFAULT_POPOUT_TOOLBAR_ACTIONS] })}>
          {isEn() ? "Reset defaults" : "Сбросить по умолчанию"}
        </button>
      </div>
    </div>

    <div class="st-card">
      <div class="card-title">{isEn() ? "Floating Mini-Dock Shortcuts" : "Ярлыки плавающего Mini-Dock"}</div>
      <div class="sec-order-list">
        {#each [...activeDock, ...DOCK_TOOLBAR_ITEMS.map((x) => x.id).filter((id) => !activeDock.includes(id))] as aid (aid)}
          {@const meta = DOCK_TOOLBAR_ITEMS.find((x) => x.id === aid)}
          {#if meta}
            {@const checked = activeDock.includes(aid)}
            {@const idx = activeDock.indexOf(aid)}
            <div class="sec-order-row">
              <label style="display:inline-flex;align-items:center;gap:8px;cursor:pointer;">
                <input type="checkbox" {checked} onchange={() => toggleToolbarPref("window_dock_actions", DEFAULT_WINDOW_DOCK_ACTIONS, aid)} />
                <span class="st-row-lbl">{isEn() ? meta.en : meta.ru}</span>
              </label>
              {#if checked}
                <div class="btn-row">
                  <button type="button" class="btn sm" disabled={idx <= 0} onclick={() => moveToolbarPref("window_dock_actions", DEFAULT_WINDOW_DOCK_ACTIONS, aid, -1)}>↑</button>
                  <button type="button" class="btn sm" disabled={idx >= activeDock.length - 1} onclick={() => moveToolbarPref("window_dock_actions", DEFAULT_WINDOW_DOCK_ACTIONS, aid, 1)}>↓</button>
                </div>
              {/if}
            </div>
          {/if}
        {/each}
      </div>
      <div class="btn-row end">
        <button type="button" class="btn sm" onclick={() => store.saveAppPrefs({ window_dock_actions: [...DEFAULT_WINDOW_DOCK_ACTIONS] })}>
          {isEn() ? "Reset defaults" : "Сбросить по умолчанию"}
        </button>
      </div>
    </div>
  {/if}

  <div class="st-card">
    <div class="card-title">{isEn() ? "Task Card Layout" : "Макет карточки задачи"}</div>
    <div class="st-row" style="padding:4px 0 8px;">
      <div>
        <div class="st-row-lbl">{isEn() ? "Show extracted link chips under title" : "Показывать чипсы ссылок под заголовком"}</div>
        <div class="st-note">{isEn() ? "Off by default to keep header compact; links remain clickable in Notes & Checklist." : "По умолчанию выключено для компактной шапки; ссылки всегда кликабельны в Заметках и Чек-листе."}</div>
      </div>
      <input
        type="checkbox"
        class="p5-switch"
        checked={Boolean(store.appPrefs.show_title_links)}
        onchange={(e) => store.saveAppPrefs({ show_title_links: (e.currentTarget as HTMLInputElement).checked })}
      />
    </div>
    <div class="st-row" style="padding:4px 0 8px;">
      <div>
        <div class="st-row-lbl">{isEn() ? "Show empty (0/0) section counters" : "Показывать пустые счётчики (0/0) в карточке"}</div>
        <div class="st-note">{isEn() ? "Off by default — hides (0/0) and (0) when Checklist, Subtasks, or Attachments are empty." : "По умолчанию выключено — скрывает (0/0) и (0), когда Чек-лист, Подзадачи или Вложения пусты."}</div>
      </div>
      <input
        type="checkbox"
        class="p5-switch"
        checked={Boolean(store.appPrefs.show_empty_section_counters)}
        onchange={(e) => store.saveAppPrefs({ show_empty_section_counters: (e.currentTarget as HTMLInputElement).checked })}
      />
    </div>
    <div class="st-note">{isEn() ? "Controls global section order across main window, popouts, and mobile (Notes, Checklist, Subtasks)." : "Задаёт глобальный порядок секций в главном окне, отдельных окнах и на телефоне («Заметки», «Чек-лист», «Подзадачи»)."}</div>
    <div class="sec-order-list">
      {#each currentDetailOrder() as secId, i (secId)}
        <div class="sec-order-row">
          <span class="st-row-lbl">{detailSectionLabels[secId]}</span>
          <div class="btn-row">
            <button type="button" class="btn sm" disabled={i === 0} onclick={() => moveDetailSection(i, -1)} title={isEn() ? "Move up" : "Выше"}>↑</button>
            <button type="button" class="btn sm" disabled={i === currentDetailOrder().length - 1} onclick={() => moveDetailSection(i, 1)} title={isEn() ? "Move down" : "Ниже"}>↓</button>
          </div>
        </div>
      {/each}
    </div>
    <div class="btn-row end">
      <button type="button" class="btn sm" onclick={() => store.saveAppPrefs({ detail_section_order: [...defaultDetailOrder] })}>
        {isEn() ? "Reset (Checklist above subtasks)" : "Сбросить (Чек-лист над подзадачами)"}
      </button>
    </div>
  </div>

  {#if !platform.caps.is_mobile}
    <div class="st-subhead">{isEn() ? "Task hover quick actions" : "Быстрые действия при наведении на задачу"} ({store.appPrefs.pinned_quick_actions.length}/5)</div>
    <div class="qa-chips-preview">
      {#each store.appPrefs.pinned_quick_actions as qaId (qaId)}
        {@const def = QUICK_ACTION_MAP.get(qaId)}
        {#if def}
          <span class="qa-pill">
            <Icon name={def.icon} size={14} color={def.color ?? "currentColor"} />
            <span>{quickActionLabel(def.id, def.label)}</span>
            <button
              type="button"
              onclick={() =>
                store.saveAppPrefs({
                  pinned_quick_actions: store.appPrefs.pinned_quick_actions.filter((x) => x !== qaId),
                })
              }
            >
              <Icon name="close" size={11} />
            </button>
          </span>
        {/if}
      {/each}
    </div>
  {/if}

  {#if platform.caps.is_mobile}
    <div class="st-card" style="margin-top:8px;" data-setting-id="mobile_detail_style" class:setting-pulse={highlightedSettingId === "mobile_detail_style"}>
      <div class="card-title">{isEn() ? "Task details style (mobile)" : "Стиль подробностей задачи (мобильный)"}</div>
      <div class="detail-style-grid">
        <button
          type="button"
          class="ds-card"
          class:active={(store.appPrefs.mobile_detail_style ?? "page") === "page"}
          onclick={() => void store.saveAppPrefs({ mobile_detail_style: "page" })}
        >
          <div class="ds-phone">
            <div class="ds-bar"></div>
            <div class="ds-line"></div>
            <div class="ds-line short"></div>
            <div class="ds-line"></div>
          </div>
          <span>{(store.appPrefs.mobile_detail_style ?? "page") === "page" ? "● " : "○ "}{isEn() ? "Page" : "Страница"}</span>
        </button>
        <button
          type="button"
          class="ds-card"
          class:active={store.appPrefs.mobile_detail_style === "dialog"}
          onclick={() => void store.saveAppPrefs({ mobile_detail_style: "dialog" })}
        >
          <div class="ds-phone">
            <div class="ds-dim"></div>
            <div class="ds-sheet">
              <div class="ds-grip"></div>
              <div class="ds-line"></div>
              <div class="ds-line short"></div>
            </div>
          </div>
          <span>{store.appPrefs.mobile_detail_style === "dialog" ? "● " : "○ "}{isEn() ? "Dialog" : "Диалог"}</span>
        </button>
      </div>
      <div class="st-note">{isEn() ? "Choose full-screen page or bottom sheet dialog for task details." : "Выберите полноэкранную страницу или всплывающий диалог снизу."}</div>
    </div>

    <div class="st-card" data-setting-id="mobile_bottom_nav" class:setting-pulse={highlightedSettingId === "mobile_bottom_nav"}>
      <div class="card-title">{isEn() ? "Mobile bottom navigation (up to 5)" : "Нижняя панель навигации (до 5 из 6)"}</div>
      <div class="qa-chips-preview">
        {#each BOTTOM_TAB_OPTIONS as tab (tab.id)}
          {@const active = (store.appPrefs.mobile_bottom_tabs ?? ["tasks", "calendar", "pomodoro", "habits", "search"]).includes(tab.id)}
          <button type="button" class="btn sm" class:primary={active} onclick={() => toggleBottomTab(tab.id)}>
            <Icon name={tab.icon} size={13} />
            <span>{isEn() ? tab.labelEn : tab.labelRu}</span>
          </button>
        {/each}
      </div>
      <div class="st-row" style="margin-top:6px;">
        <div>
          <div class="st-row-lbl">{isEn() ? "Show labels in bottom navigation" : "Показывать подписи в нижней панели"}</div>
          <div class="st-note">{isEn() ? "When off, displays enlarged icons only." : "При выключении остаются только крупные иконки."}</div>
        </div>
        <input
          type="checkbox"
          class="p5-switch"
          checked={store.appPrefs.mobile_bottom_nav_labels !== false}
          onchange={(e) => void store.saveAppPrefs({ mobile_bottom_nav_labels: (e.currentTarget as HTMLInputElement).checked })}
        />
      </div>
      <button
        type="button"
        class="btn sm"
        style="align-self:flex-start;margin-top:4px;"
        onclick={() => {
          store.settingsModalOpen = false;
          store.activeTab = "statistics";
        }}
      >
        <Icon name="bar-chart" size={14} color="var(--accent-text)" />
        <span>{isEn() ? "Open Statistics & Analytics →" : "Открыть Статистику и аналитику →"}</span>
      </button>
    </div>
  {/if}
{/if}

<style>
  .app-seg-wrap {
    display: flex;
    justify-content: center;
  }
  .app-seg {
    display: inline-flex;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 99px;
    padding: 3px;
    gap: 2px;
  }
  .app-seg button {
    padding: 5px 18px;
    border-radius: 99px;
    font-size: var(--fs-sm);
    color: var(--ink-secondary);
  }
  .app-seg button.active {
    background: var(--bg-interactive);
    color: var(--ink-primary);
    font-weight: 600;
  }
  .theme-grid {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 10px;
  }
  .theme-card {
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    padding: 12px;
    text-align: left;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .theme-card.active {
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .swatches {
    display: flex;
    gap: 5px;
  }
  .swatches span {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    border: 1px solid rgba(255, 255, 255, 0.16);
  }
  .th-name {
    font-size: var(--fs-base);
    font-weight: 600;
    color: var(--ink-primary);
  }
  .ag-theme-panel {
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 12px;
    overflow: hidden;
    flex-shrink: 0;
  }
  .ag-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 14px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .ag-row:last-child {
    border-bottom: none;
  }
  .ag-row-accent {
    flex-wrap: wrap;
  }
  .ag-accent-left {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }
  .ag-lbl {
    font-size: var(--fs-base);
    font-weight: 500;
    color: var(--ink-primary);
  }
  .ag-ctrl {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  .ag-reset-btn {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    display: grid;
    place-items: center;
    color: var(--ink-secondary);
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    font-size: 14px;
  }
  .ag-reset-btn:hover {
    color: var(--ink-primary);
    border-color: var(--accent-border);
  }
  .ag-select {
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    border-radius: 99px;
    padding: 4px 12px;
    font-size: var(--fs-sm);
    color: var(--ink-primary);
    outline: none;
    cursor: pointer;
  }
  .ag-hex-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    border-radius: 99px;
    padding: 3px 10px 3px 5px;
  }
  .ag-hex-pill:focus-within {
    border-color: var(--accent-border);
    box-shadow: var(--focus-ring);
  }
  .ag-color-swatch {
    width: 18px;
    height: 18px;
    border-radius: 5px;
    border: 1px solid rgba(255, 255, 255, 0.2);
    cursor: pointer;
    overflow: hidden;
    position: relative;
    flex-shrink: 0;
  }
  .ag-color-swatch input[type="color"] {
    position: absolute;
    inset: -6px;
    width: 32px;
    height: 32px;
    opacity: 0;
    cursor: pointer;
  }
  .ag-hash {
    font-size: var(--fs-sm);
    color: var(--ink-muted);
    font-family: var(--font-mono);
  }
  .ag-hex-inp {
    width: 62px;
    background: transparent;
    border: none;
    outline: none;
    font-size: var(--fs-sm);
    font-weight: 600;
    font-family: var(--font-mono);
    color: var(--ink-primary);
    text-transform: uppercase;
  }
  .ag-quick-dots {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .ag-dot {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    border: 2px solid transparent;
    transition: transform 0.12s, border-color 0.12s;
  }
  .ag-dot:hover {
    transform: scale(1.14);
  }
  .ag-dot.active {
    border-color: var(--ink-primary);
    box-shadow: 0 0 0 1px rgba(0, 0, 0, 0.6);
  }
  .icon-grid {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 10px;
  }
  .app-icon-card {
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 12px;
    padding: 12px 10px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }
  .app-icon-card:hover {
    border-color: var(--border-strong);
  }
  .app-icon-card.active {
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .icon-img-wrap {
    position: relative;
    width: 54px;
    height: 54px;
  }
  .icon-img-wrap img {
    border-radius: 12px;
    display: block;
    object-fit: cover;
  }
  .ic-badge {
    position: absolute;
    right: -4px;
    bottom: -4px;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--btn-primary-bg);
    color: var(--btn-primary-fg);
    display: grid;
    place-items: center;
    border: 1px solid var(--btn-primary-border);
    box-shadow: 0 0 0 2px var(--bg-elevated);
  }
  .ic-name {
    font-size: var(--fs-sm);
    color: var(--ink-primary);
    font-weight: 500;
  }
  .detail-style-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
  }
  .ds-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 12px 10px;
    border-radius: 12px;
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    color: var(--ink-secondary);
    font-size: var(--fs-base);
  }
  .ds-card.active {
    border-color: var(--accent-border);
    background: var(--accent-soft);
    color: var(--ink-primary);
  }
  .ds-phone {
    width: 68px;
    height: 112px;
    border-radius: 12px;
    border: 2px solid rgba(255, 255, 255, 0.25);
    background: var(--bg-elevated);
    position: relative;
    overflow: hidden;
    padding: 8px 6px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .ds-bar {
    height: 8px;
    border-radius: 3px;
    background: rgba(255, 255, 255, 0.2);
  }
  .ds-line {
    height: 6px;
    border-radius: 3px;
    background: rgba(255, 255, 255, 0.14);
  }
  .ds-line.short {
    width: 62%;
  }
  .ds-dim {
    position: absolute;
    inset: 0;
    background: rgba(0, 0, 0, 0.4);
  }
  .ds-sheet {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 58%;
    border-radius: 9px 9px 0 0;
    background: var(--bg-card);
    border-top: 1px solid rgba(255, 255, 255, 0.22);
    padding: 5px 6px;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .ds-grip {
    width: 18px;
    height: 3px;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.35);
    align-self: center;
  }
  :global(html.is-mobile-ui) .ag-row {
    flex-wrap: wrap;
    gap: 8px;
  }
  :global(html.is-mobile-ui) .ag-select {
    max-width: 100%;
    min-width: 0;
  }
  :global(html.is-mobile-ui) .theme-grid {
    grid-template-columns: 1fr;
  }
  :global(html.is-mobile-ui) .icon-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  @media (max-width: 720px) {
    .icon-grid {
      grid-template-columns: repeat(2, 1fr);
    }
  }
  .tp-panel {
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .tp-add-row {
    display: flex;
    gap: 6px;
    align-items: center;
    flex-wrap: wrap;
  }
  .tp-name-inp {
    flex: 1;
    min-width: 160px;
    background: var(--bg-void);
    border: 1px solid var(--border-default);
    border-radius: 7px;
    padding: 6px 9px;
    font-size: 12.5px;
    color: var(--ink-primary);
  }
  .tp-list {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .tp-row {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 6px;
    border-radius: 8px;
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
  }
  .tp-row.active {
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }
  .tp-apply {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
    padding: 3px 4px;
    color: var(--ink-primary);
  }
  .tp-swatches {
    display: inline-flex;
    gap: 2px;
    flex-shrink: 0;
  }
  .tp-swatches span {
    width: 12px;
    height: 12px;
    border-radius: 3px;
    border: 1px solid rgba(255, 255, 255, 0.16);
  }
  .tp-lbl {
    font-size: 12.5px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tp-badge {
    font-size: 10px;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
    margin-left: auto;
    flex-shrink: 0;
  }
  .tp-acts {
    display: inline-flex;
    gap: 4px;
    flex-shrink: 0;
  }
</style>
