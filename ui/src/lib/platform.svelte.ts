import { api, type PlatformCapabilitiesDto } from "./api";

export type { PlatformCapabilitiesDto };

function defaultCaps(): PlatformCapabilitiesDto {
  const isTouchMobile =
    typeof navigator !== "undefined" && /android|iphone|ipad|ipod/i.test(navigator.userAgent);
  return {
    platform: isTouchMobile ? "mobile-preview" : "windows",
    is_desktop: !isTouchMobile,
    is_mobile: isTouchMobile,
    multi_window: !isTouchMobile,
    window_groups: !isTouchMobile,
    system_media_control: !isTouchMobile,
    global_hotkeys: !isTouchMobile,
    tray_daemon: !isTouchMobile,
    local_cli_ai: !isTouchMobile,
    local_mcp_server: !isTouchMobile,
    cloud_http_ai: true,
    local_obsidian_fs: !isTouchMobile,
    vps_sync: true,
    native_notifications: true,
    telegram_bot: true,
  };
}

class PlatformState {
  caps = $state.raw<PlatformCapabilitiesDto>(defaultCaps());
  initialized = false;

  async init() {
    if (this.initialized) return;
    this.initialized = true;
    try {
      this.caps = await api.getPlatformCapabilities();
    } catch {
      this.caps = defaultCaps();
    }
  }
}

export const platform = new PlatformState();
