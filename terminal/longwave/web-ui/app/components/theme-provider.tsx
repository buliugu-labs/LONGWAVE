import { createContext, useContext, useEffect, useState } from "react";
import { pushNativeAppearance } from "~/lib/native-appearance";

export type ThemeMode = "dark" | "light" | "system";
export type Theme = ThemeMode;
export type ColorTheme = "default" | "custom";

export const COLOR_THEMES: ColorTheme[] = ["default", "custom"];

const COLOR_THEME_STORAGE_SUFFIX = "-color";
const CUSTOM_THEME_LIGHT_STORAGE_SUFFIX = "-custom-light";
const CUSTOM_THEME_DARK_STORAGE_SUFFIX = "-custom-dark";
const CUSTOM_THEME_STYLE_ID = "rikkahub-custom-theme";

type ThemeProviderProps = {
  children: React.ReactNode;
  defaultTheme?: ThemeMode;
  defaultColorTheme?: ColorTheme;
  storageKey?: string;
};

export type CustomThemeCss = {
  light: string;
  dark: string;
};

type ThemeProviderState = {
  theme: ThemeMode;
  setTheme: (theme: ThemeMode) => void;
  colorTheme: ColorTheme;
  setColorTheme: (theme: ColorTheme) => void;
  customThemeCss: CustomThemeCss;
  setCustomThemeCss: (theme: CustomThemeCss) => void;
};

const initialState: ThemeProviderState = {
  theme: "system",
  colorTheme: "default",
  customThemeCss: {
    light: "",
    dark: "",
  },
  setTheme: () => null,
  setColorTheme: () => null,
  setCustomThemeCss: () => null,
};

const ThemeProviderContext = createContext<ThemeProviderState>(initialState);

function isThemeMode(value: string | null): value is ThemeMode {
  return value === "light" || value === "dark" || value === "system";
}

function isColorTheme(value: string | null): value is ColorTheme {
  return !!value && COLOR_THEMES.includes(value as ColorTheme);
}

function removeBlacklistedCss(value: string): string {
  return value
    .replace(/@theme\s+inline\s*\{[\s\S]*?\}/g, "")
    .replace(/(^|\n)\s*body\s*\{[\s\S]*?\}/g, "")
    .trim();
}

function scopeCustomThemeCss(value: string, mode: "light" | "dark"): string {
  const trimmed = value.trim();
  if (!trimmed) {
    return "";
  }

  const filtered = removeBlacklistedCss(trimmed);
  if (!filtered) {
    return "";
  }

  if (mode === "light") {
    const scoped = filtered.replace(
      /(^|\n)\s*:root(?!\.dark)(?!\[data-theme="custom"\])\s*\{/g,
      '$1:root[data-theme="custom"] {',
    );

    if (/:root\[data-theme="custom"\]\s*\{/.test(scoped)) {
      return scoped;
    }

    return `:root[data-theme="custom"] {\n${filtered}\n}`;
  }

  const scopedDarkRoot = filtered.replace(
    /(^|\n)\s*:root\.dark(?!\[data-theme="custom"\])\s*\{/g,
    '$1:root.dark[data-theme="custom"] {',
  );
  const scoped = scopedDarkRoot.replace(
    /(^|\n)\s*\.dark(?![a-zA-Z0-9_-])\s*\{/g,
    '$1:root.dark[data-theme="custom"] {',
  );

  if (/:root\.dark\[data-theme="custom"\]\s*\{/.test(scoped)) {
    return scoped;
  }

  return `:root.dark[data-theme="custom"] {\n${filtered}\n}`;
}

export function ThemeProvider({
  children,
  defaultTheme = "system",
  defaultColorTheme = "default",
  storageKey = "vite-ui-theme",
  ...props
}: ThemeProviderProps) {
  const colorThemeStorageKey = `${storageKey}${COLOR_THEME_STORAGE_SUFFIX}`;
  const customThemeLightStorageKey = `${storageKey}${CUSTOM_THEME_LIGHT_STORAGE_SUFFIX}`;
  const customThemeDarkStorageKey = `${storageKey}${CUSTOM_THEME_DARK_STORAGE_SUFFIX}`;

  const [theme, setTheme] = useState<ThemeMode>(() => {
    const stored = localStorage.getItem(storageKey);
    return isThemeMode(stored) ? stored : defaultTheme;
  });

  const [colorTheme, setColorTheme] = useState<ColorTheme>(() => {
    const stored = localStorage.getItem(colorThemeStorageKey);
    return isColorTheme(stored) ? stored : defaultColorTheme;
  });

  const [customThemeCss, setCustomThemeCss] = useState<CustomThemeCss>(() => ({
    light: localStorage.getItem(customThemeLightStorageKey) ?? "",
    dark: localStorage.getItem(customThemeDarkStorageKey) ?? "",
  }));

  useEffect(() => {
    const root = window.document.documentElement;
    const mediaQuery = window.matchMedia("(prefers-color-scheme: dark)");

    // Android 壳桥（见 MainActivity 的 __lwNative）：部分内核/ROM 的
    // prefers-color-scheme 不随系统深浅色变化（恒报 light），「跟随系统」会失效。
    // 系统深浅色的唯一真值是原生 Configuration.uiMode，有桥时以它为准；
    // 桌面（Tauri/WebView2）与浏览器没有这个桥，回退 matchMedia，行为不变。
    const w = window as Window & {
      __lwNative?: { isNight: () => boolean };
      __lwSystemThemeChange?: ((isNight: boolean) => void) | null;
    };
    const native = w.__lwNative && typeof w.__lwNative.isNight === "function" ? w.__lwNative : null;
    const systemIsDark = () => (native ? native.isNight() : mediaQuery.matches);

    const applyMode = (mode: ThemeMode) => {
      root.classList.remove("light", "dark");

      if (mode === "system") {
        root.classList.add(systemIsDark() ? "dark" : "light");
        return;
      }

      root.classList.add(mode);
    };

    applyMode(theme);
    // 主题一变就把明暗与底色推给安卓壳（顶栏/导航栏图标与底色跟随应用主题）
    pushNativeAppearance();
    const raf = window.requestAnimationFrame(() => pushNativeAppearance());

    if (theme !== "system") {
      return () => window.cancelAnimationFrame(raf);
    }

    const onSystemThemeChange = () => {
      applyMode("system");
      // 系统深浅色切换后应用主题可能跟着变，必须重新把明暗/底色推给壳，
      // 否则状态栏图标与窗口底色还停在旧主题（Android 17 顶部通知栏错色）
      pushNativeAppearance();
    };

    mediaQuery.addEventListener("change", onSystemThemeChange);

    // 原生在系统深浅色变化时（onConfigurationChanged）主动推送；收到后重读原生真值刷新。
    // 有桥时 matchMedia 在安卓上基本不触发，两条通道并存不冲突。
    if (native) {
      w.__lwSystemThemeChange = onSystemThemeChange;
    }

    return () => {
      window.cancelAnimationFrame(raf);
      mediaQuery.removeEventListener("change", onSystemThemeChange);
      if (native) {
        w.__lwSystemThemeChange = null;
      }
    };
  }, [theme]);

  useEffect(() => {
    const root = window.document.documentElement;
    root.dataset.theme = colorTheme;
  }, [colorTheme]);

  useEffect(() => {
    const lightCss = scopeCustomThemeCss(customThemeCss.light, "light");
    const darkCss = scopeCustomThemeCss(customThemeCss.dark, "dark");
    const cssBlocks = [lightCss, darkCss].filter(Boolean).join("\n\n");

    const existingStyle = document.getElementById(CUSTOM_THEME_STYLE_ID);

    if (!cssBlocks) {
      existingStyle?.remove();
      return;
    }

    const styleElement = existingStyle ?? document.createElement("style");
    styleElement.id = CUSTOM_THEME_STYLE_ID;
    styleElement.textContent = cssBlocks;

    if (!existingStyle) {
      document.head.appendChild(styleElement);
    }
  }, [customThemeCss.dark, customThemeCss.light]);

  const value = {
    theme,
    colorTheme,
    customThemeCss,
    setTheme: (theme: ThemeMode) => {
      localStorage.setItem(storageKey, theme);
      setTheme(theme);
    },
    setColorTheme: (theme: ColorTheme) => {
      localStorage.setItem(colorThemeStorageKey, theme);
      setColorTheme(theme);
    },
    setCustomThemeCss: (themeCss: CustomThemeCss) => {
      localStorage.setItem(customThemeLightStorageKey, themeCss.light);
      localStorage.setItem(customThemeDarkStorageKey, themeCss.dark);
      setCustomThemeCss(themeCss);
    },
  };

  return (
    <ThemeProviderContext.Provider {...props} value={value}>
      {children}
    </ThemeProviderContext.Provider>
  );
}

export const useTheme = () => {
  const context = useContext(ThemeProviderContext);

  if (context === undefined) throw new Error("useTheme must be used within a ThemeProvider");

  return context;
};
