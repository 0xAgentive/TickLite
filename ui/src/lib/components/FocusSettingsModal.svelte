<script lang="ts">
  import { untrack } from "svelte";
  import { api, type FocusConfig } from "../api";
  import { isEn } from "../i18n.svelte";
  import { pinkNoise } from "../pinkNoise.svelte";
  import { platform } from "../platform.svelte";
  import { formatRingtoneLabel, playPomoSound, RINGTONE_OPTIONS } from "../sound";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  let draft = $state<FocusConfig>({
    pomo_minutes: 25,
    short_break_minutes: 5,
    long_break_minutes: 10,
    long_break_interval: 10,
    daily_goal: 4,
    sounds_on: true,
    pomo_sound: "chime",
    break_sound: "bell",
    mini_style: "orb",
    auto_break: false,
    auto_pomo: false,
    sync_across_devices: false,
    pink_noise_auto: false,
    pink_noise_pause_on_break: true,
    pink_noise_volume: 45,
    pause_external_media_on_noise: false,
    resume_external_media_on_break: false,
  });

  let prevOpen = false;
  $effect(() => {
    const isOpen = store.focusSettingsOpen;
    if (isOpen && !prevOpen) {
      const cfg = untrack(() => store.focus?.config);
      if (cfg) {
        draft = {
          ...cfg,
          pomo_sound: cfg.pomo_sound ?? "chime",
          break_sound: cfg.break_sound ?? "bell",
          mini_style: cfg.mini_style ?? "orb",
          pink_noise_auto: cfg.pink_noise_auto ?? false,
          pink_noise_pause_on_break: cfg.pink_noise_pause_on_break ?? true,
          pink_noise_volume: cfg.pink_noise_volume ?? 45,
          pause_external_media_on_noise: cfg.pause_external_media_on_noise ?? false,
          resume_external_media_on_break: cfg.resume_external_media_on_break ?? false,
        };
      }
    }
    prevOpen = isOpen;
  });

  async function pickCustom(field: "pomo_sound" | "break_sound") {
    try {
      const picked = await api.pickCustomRingtone();
      if (!picked) return;
      draft[field] = picked;
      playPomoSound(picked, store.appPrefs.notifications.volume);
      store.showToast(isEn() ? "Custom audio loaded" : "Свой аудиофайл выбран");
    } catch (e) {
      store.showToast(`${isEn() ? "Audio file error" : "Ошибка выбора аудио"}: ${e}`);
    }
  }

  async function saveConfig() {
    const clean: FocusConfig = {
      ...draft,
      pomo_minutes: Math.max(1, Math.min(180, Math.round(Number(draft.pomo_minutes) || 25))),
      short_break_minutes: Math.max(1, Math.min(60, Math.round(Number(draft.short_break_minutes) || 5))),
      long_break_minutes: Math.max(1, Math.min(90, Math.round(Number(draft.long_break_minutes) || 15))),
      long_break_interval: Math.max(1, Math.min(20, Math.round(Number(draft.long_break_interval) || 4))),
      daily_goal: Math.max(1, Math.min(30, Math.round(Number(draft.daily_goal) || 4))),
    };
    store.focus = await api.updateFocusConfig(clean);
    await store.notifyMutated({ sync: true, invalidate: true, focus: true });
    store.focusSettingsOpen = false;
    store.showToast(isEn() ? "Focus settings saved" : "Настройки фокусировки сохранены");
  }
</script>

{#if store.focusSettingsOpen}
  <div class="backdrop" role="presentation" onclick={() => (store.focusSettingsOpen = false)}>
    <div
      class="modal hairline-panel"
      role="dialog"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.key === "Escape" && (store.focusSettingsOpen = false)}
    >
      <div class="modal-head">
        <h3>{isEn() ? "Focus Settings" : "Настройки фокусировки внимания"}</h3>
        <button class="close-btn" onclick={() => (store.focusSettingsOpen = false)} aria-label={isEn() ? "Close" : "Закрыть"}>
          <Icon name="close" size={15} />
        </button>
      </div>

      <label class="sync-banner">
        <span>
          {isEn()
            ? "When enabled, Focus mode status and timer settings sync across all devices via VPS."
            : "Если включено, статус режима «Сосредоточение» и настройки будут синхронизироваться на всех устройствах через VPS."}
        </span>
        <input class="switch" type="checkbox" bind:checked={draft.sync_across_devices} />
      </label>

      <div class="sec-title">{isEn() ? "Timer Options" : "Параметры таймера"}</div>
      <div class="group-card">
        <div class="row">
          <span>{isEn() ? "Pomodoro duration" : "Длительность Pomo"}</span>
          <div class="unit-inp">
            <input type="number" min="1" max="180" bind:value={draft.pomo_minutes} />
            <span class="unit">{isEn() ? "min" : "мин"}</span>
          </div>
        </div>
        <div class="row">
          <span>{isEn() ? "Short break duration" : "Длительность маленького перерыва"}</span>
          <div class="unit-inp">
            <input type="number" min="1" max="60" bind:value={draft.short_break_minutes} />
            <span class="unit">{isEn() ? "min" : "мин"}</span>
          </div>
        </div>
        <div class="row">
          <span>{isEn() ? "Long break duration" : "Длительность большого перерыва"}</span>
          <div class="unit-inp">
            <input type="number" min="1" max="90" bind:value={draft.long_break_minutes} />
            <span class="unit">{isEn() ? "min" : "мин"}</span>
          </div>
        </div>
        <div class="row">
          <span>{isEn() ? "Pomodoros per long break" : "Помидоры на длинный перерыв"}</span>
          <div class="unit-inp">
            <input type="number" min="1" max="20" bind:value={draft.long_break_interval} />
            <span class="unit">{isEn() ? "pomo" : "помо"}</span>
          </div>
        </div>
        <div class="row">
          <span>{isEn() ? "Daily goal" : "Дневная цель"}</span>
          <div class="unit-inp">
            <input type="number" min="1" max="30" bind:value={draft.daily_goal} />
            <span class="unit">{isEn() ? "pomo" : "помо"}</span>
          </div>
        </div>
      </div>

      <div class="sec-title">{isEn() ? "Automation & Sounds" : "Автоматизация и звуки"}</div>
      <div class="group-card">
        <label class="row switch-row">
          <span>{isEn() ? "Auto-start next Pomodoro" : "Автостарт следующего Pomo"}</span>
          <input class="switch" type="checkbox" bind:checked={draft.auto_pomo} />
        </label>
        <label class="row switch-row">
          <span>{isEn() ? "Auto-start break" : "Автостарт перерыва"}</span>
          <input class="switch" type="checkbox" bind:checked={draft.auto_break} />
        </label>
        <label class="row switch-row">
          <span>{isEn() ? "Completion sounds" : "Звуки уведомлений"}</span>
          <input class="switch" type="checkbox" bind:checked={draft.sounds_on} />
        </label>
        <div class="row">
          <span>{isEn() ? "Focus end ringtone" : "Мелодия завершения Помо"}</span>
          <div class="unit-inp">
            <select class="sound-sel" bind:value={draft.pomo_sound}>
              {#each RINGTONE_OPTIONS as opt (opt.id)}
                <option value={opt.id}>{isEn() ? opt.labelEn : opt.labelRu}</option>
              {/each}
              {#if draft.pomo_sound?.startsWith("custom:")}
                <option value={draft.pomo_sound}>{formatRingtoneLabel(draft.pomo_sound, isEn())}</option>
              {/if}
            </select>
            <button type="button" class="btn-test" onclick={() => void pickCustom("pomo_sound")} title={isEn() ? "Choose custom audio file" : "Выбрать свой аудиофайл"}>
              {isEn() ? "File" : "Файл"}
            </button>
            <button
              type="button"
              class="btn-test"
              onclick={() => playPomoSound(draft.pomo_sound ?? "chime", store.appPrefs.notifications.volume)}
            >
              {isEn() ? "Test" : "Тест"}
            </button>
          </div>
        </div>
        <div class="row">
          <span>{isEn() ? "Break end ringtone" : "Мелодия завершения перерыва"}</span>
          <div class="unit-inp">
            <select class="sound-sel" bind:value={draft.break_sound}>
              {#each RINGTONE_OPTIONS as opt (opt.id)}
                <option value={opt.id}>{isEn() ? opt.labelEn : opt.labelRu}</option>
              {/each}
              {#if draft.break_sound?.startsWith("custom:")}
                <option value={draft.break_sound}>{formatRingtoneLabel(draft.break_sound, isEn())}</option>
              {/if}
            </select>
            <button type="button" class="btn-test" onclick={() => void pickCustom("break_sound")} title={isEn() ? "Choose custom audio file" : "Выбрать свой аудиофайл"}>
              {isEn() ? "File" : "Файл"}
            </button>
            <button
              type="button"
              class="btn-test"
              onclick={() => playPomoSound(draft.break_sound ?? "bell", store.appPrefs.notifications.volume)}
            >
              {isEn() ? "Test" : "Тест"}
            </button>
          </div>
        </div>
        {#if !platform.caps.is_mobile}
        <div class="row">
          <span>{isEn() ? "Mini-timer style (always on top)" : "Стиль мини-таймера (поверх окон)"}</span>
          <select class="sound-sel" bind:value={draft.mini_style}>
            <option value="orb">{isEn() ? "Neon Orb" : "Неоновый круг (Orb)"}</option>
            <option value="bar">{isEn() ? "Progress Bar" : "Полоса прогресса (Bar)"}</option>
            <option value="compact">{isEn() ? "Compact Line" : "Компактная строка"}</option>
          </select>
        </div>
        {/if}
      </div>

      <div class="sec-title">{isEn() ? "Ambient Audio (Pink Noise)" : "Фоновый звук (Розовый шум)"}</div>
      <div class="group-card">
        <label class="row switch-row">
          <span>{isEn() ? "Auto-play on Pomodoro start" : "Автостарт при запуске Помодоро"}</span>
          <input class="switch" type="checkbox" bind:checked={draft.pink_noise_auto} />
        </label>
        <label class="row switch-row">
          <span>{isEn() ? "Pause during breaks / on stop" : "Ставить на паузу в перерывах / при стопе"}</span>
          <input class="switch" type="checkbox" bind:checked={draft.pink_noise_pause_on_break} />
        </label>
        {#if !platform.caps.is_mobile}
        <label class="row switch-row">
          <span>{isEn() ? "Pause system music when noise starts" : "Ставить музыку Windows на паузу при включении розового шума"}</span>
          <input class="switch" type="checkbox" bind:checked={draft.pause_external_media_on_noise} />
        </label>
        <label class="row switch-row">
          <span>{isEn() ? "Resume music on break" : "Возобновлять музыку при переходе на перерыв"}</span>
          <input class="switch" type="checkbox" bind:checked={draft.resume_external_media_on_break} />
        </label>
        {/if}
        <div class="row">
          <span>{isEn() ? "Volume" : "Громкость"} ({draft.pink_noise_volume ?? 45}%)</span>
          <div class="unit-inp">
            <input
              type="range"
              class="noise-range"
              min="0"
              max="100"
              value={draft.pink_noise_volume ?? 45}
              oninput={(e) => {
                const v = Number((e.currentTarget as HTMLInputElement).value);
                draft.pink_noise_volume = v;
                pinkNoise.setVolume(v);
              }}
            />
            <button
              type="button"
              class="btn-test"
              onclick={() => void pinkNoise.toggleManual(draft.pink_noise_volume ?? 45)}
            >
              {pinkNoise.playing ? (isEn() ? "Stop" : "Стоп") : (isEn() ? "Test" : "Тест")}
            </button>
          </div>
        </div>
      </div>

      <div class="actions">
        <button class="btn-sec" onclick={() => (store.focusSettingsOpen = false)}>{isEn() ? "Cancel" : "Отмена"}</button>
        <button class="btn-pri" onclick={saveConfig}>{isEn() ? "Save" : "Сохранить"}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(4, 4, 5, 0.78);
    display: grid;
    place-items: center;
    z-index: 80;
  }
  .modal {
    width: 520px;
    max-width: 94vw;
    max-height: 90vh;
    overflow-y: auto;
    background: var(--bg-elevated);
    border-radius: 16px;
    padding: 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .modal-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  .modal-head h3 {
    margin: 0;
    font-size: var(--fs-modal-title);
  }
  .close-btn {
    color: var(--ink-muted);
    font-size: 16px;
  }
  .sync-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    padding: 10px 12px;
    font-size: 12px;
    color: var(--ink-secondary);
    cursor: pointer;
  }
  .sec-title {
    font-size: 12.5px;
    font-weight: 700;
    color: var(--ink-primary);
  }
  .group-card {
    background: var(--bg-void);
    border: 1px solid var(--border-subtle);
    border-radius: 12px;
    padding: 6px 12px;
    display: flex;
    flex-direction: column;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    padding: 9px 0;
    border-bottom: 1px solid var(--border-subtle);
    font-size: 13px;
  }
  .row:last-child {
    border-bottom: none;
  }
  .switch-row {
    cursor: pointer;
    flex-wrap: nowrap;
  }
  .unit-inp {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    max-width: 100%;
  }
  .unit-inp input {
    width: 62px;
    text-align: center;
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    border-radius: 7px;
    padding: 4px 6px;
    font-size: 13px;
    font-family: var(--font-mono);
  }
  .sound-sel {
    background: var(--bg-elevated);
    border: 1px solid var(--border-default);
    border-radius: 7px;
    padding: 4px 8px;
    font-size: 12px;
    max-width: 150px;
    color: var(--ink-primary);
  }
  .btn-test {
    padding: 4px 9px;
    border-radius: 7px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-default);
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .btn-test:hover {
    color: var(--ink-primary);
    border-color: var(--accent-border);
  }
  .noise-range {
    width: 110px !important;
    padding: 0 !important;
    border: none !important;
    background: transparent !important;
    accent-color: var(--accent-solid);
  }
  .unit {
    font-size: 12px;
    color: var(--ink-muted);
    width: 34px;
  }
  .switch {
    appearance: none;
    width: 38px;
    height: 20px;
    border-radius: 99px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-default);
    position: relative;
    cursor: pointer;
    flex-shrink: 0;
  }
  .switch::after {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: #fff;
    transition: transform 0.14s ease;
  }
  .switch:checked {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
  }
  .switch:checked::after {
    transform: translateX(18px);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }
  .btn-sec {
    padding: 8px 14px;
    border-radius: 8px;
    background: var(--bg-interactive);
    border: 1px solid var(--border-default);
    font-size: 13px;
  }
  .btn-pri {
    padding: 8px 16px;
    border-radius: 8px;
    background: var(--btn-primary-bg);
    border: 1px solid var(--btn-primary-border);
    color: var(--btn-primary-fg);
    font-weight: 600;
    font-size: 13px;
  }
  .btn-pri:hover {
    background: var(--btn-primary-hover);
  }
</style>
