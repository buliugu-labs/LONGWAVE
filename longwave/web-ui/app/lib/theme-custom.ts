// 自定义主题 -> CSS 变量：复刻安卓端 CustomTheme.generateColorScheme
// (Hct + ColorSpec 2025 + TONAL_SPOT + MaterialDynamicColors)
import {
  DynamicScheme,
  Hct,
  MaterialDynamicColors,
  TonalPalette,
  Variant,
} from "@material/material-color-utilities";

import type { CustomTheme } from "~/types";
import type { ThemeVars } from "~/lib/theme-presets";

// 与 scripts/gen-theme-presets.mjs 里的 MAP 保持一致
const MD3_TO_CSS: Record<string, string[]> = {
  background: ["background"],
  onBackground: ["foreground"],
  onSurface: ["card-foreground", "popover-foreground", "sidebar-foreground"],
  secondaryContainer: ["secondary"],
  onSecondaryContainer: ["secondary-foreground"],
  primary: ["primary", "ring", "sidebar-primary"],
  onPrimary: ["primary-foreground", "sidebar-primary-foreground"],
  surfaceVariant: ["muted", "accent"],
  onSurfaceVariant: ["muted-foreground", "accent-foreground", "sidebar-accent-foreground"],
  error: ["destructive"],
  onError: ["destructive-foreground"],
  outlineVariant: ["border", "sidebar-border"],
  outline: ["input"],
  surfaceContainerLow: ["card", "sidebar"],
  surfaceContainerHigh: ["popover", "sidebar-accent"],
};

function argbToHex(argb: number): string {
  return `#${(argb >>> 0).toString(16).padStart(8, "0").slice(2)}`;
}

const ROLE_COLORS = {
  background: MaterialDynamicColors.background,
  onBackground: MaterialDynamicColors.onBackground,
  onSurface: MaterialDynamicColors.onSurface,
  secondaryContainer: MaterialDynamicColors.secondaryContainer,
  onSecondaryContainer: MaterialDynamicColors.onSecondaryContainer,
  primary: MaterialDynamicColors.primary,
  onPrimary: MaterialDynamicColors.onPrimary,
  surfaceVariant: MaterialDynamicColors.surfaceVariant,
  onSurfaceVariant: MaterialDynamicColors.onSurfaceVariant,
  error: MaterialDynamicColors.error,
  onError: MaterialDynamicColors.onError,
  outlineVariant: MaterialDynamicColors.outlineVariant,
  outline: MaterialDynamicColors.outline,
  surfaceContainerLow: MaterialDynamicColors.surfaceContainerLow,
  surfaceContainerHigh: MaterialDynamicColors.surfaceContainerHigh,
};

function varsFor(theme: CustomTheme, dark: boolean): ThemeVars {
  const hct = Hct.fromInt(theme.primaryColorArgb | 0);
  const scheme = new DynamicScheme({
    sourceColorHct: hct,
    variant: Variant.TONAL_SPOT,
    isDark: dark,
    contrastLevel: 0.0,
    specVersion: "2025",
    ...(theme.secondaryColorArgb != null
      ? { secondaryPalette: TonalPalette.fromInt(theme.secondaryColorArgb | 0) }
      : {}),
    ...(theme.tertiaryColorArgb != null
      ? { tertiaryPalette: TonalPalette.fromInt(theme.tertiaryColorArgb | 0) }
      : {}),
  });

  const vars: ThemeVars = {};
  for (const [role, dynamicColor] of Object.entries(ROLE_COLORS)) {
    const cssVars = MD3_TO_CSS[role];
    if (!cssVars) continue;
    const hex = argbToHex(dynamicColor.getArgb(scheme));
    for (const v of cssVars) vars[`--${v}`] = hex;
  }
  return vars;
}

export function generateCustomThemeVars(theme: CustomTheme): {
  light: ThemeVars;
  dark: ThemeVars;
} {
  return { light: varsFor(theme, false), dark: varsFor(theme, true) };
}
