import * as React from "react";

import { generateCustomThemeVars } from "~/lib/theme-custom";
import { pushNativeAppearance } from "~/lib/native-appearance";
import { PRESET_THEMES, type ThemeVars } from "~/lib/theme-presets";
import { useSettingsStore } from "~/stores";

const STYLE_ID = "rikkahub-settings-theme";

function varsToCss(vars: ThemeVars): string {
  return Object.entries(vars)
    .map(([name, value]) => `  ${name}: ${value};`)
    .join("\n");
}

export function SettingsThemeSync() {
  const settings = useSettingsStore((state) => state.settings);

  React.useEffect(() => {
    const existing = (document.getElementById(STYLE_ID) as HTMLStyleElement | null) ?? undefined;

    if (!settings) return;
    const themeId = settings.themeId;
    let resolved: { light: ThemeVars; dark: ThemeVars } | undefined;
    const preset = PRESET_THEMES[themeId];
    if (preset) {
      resolved = preset;
    } else {
      const custom = (settings.customThemes ?? []).find((t) => t.id === themeId);
      if (custom) resolved = generateCustomThemeVars(custom);
    }

    if (!resolved) {
      existing?.remove();
      return;
    }

    const css = [
      `:root:not(.dark) {\n${varsToCss(resolved.light)}\n}`,
      `:root.dark {\n${varsToCss(resolved.dark)}\n}`,
    ].join("\n\n");

    const style = existing ?? document.createElement("style");
    style.id = STYLE_ID;
    style.textContent = css;
    if (!existing) document.head.appendChild(style);
    // 预设切换会改 --background，原生壳底色跟着更新
    pushNativeAppearance();
    const raf = window.requestAnimationFrame(() => pushNativeAppearance());
    return () => window.cancelAnimationFrame(raf);
  }, [settings?.themeId, JSON.stringify(settings?.customThemes ?? [])]);

  return null;
}
