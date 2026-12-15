import * as React from "react";

import { useSettingsStore } from "~/stores";

function clamp(value: number, min: number, max: number, fallback: number): number {
  if (!Number.isFinite(value)) return fallback;
  return Math.min(max, Math.max(min, value));
}

/**
 * 把界面偏好（字号倍率 / 基准字重）同步到根元素 CSS 变量。
 * app.css 用 --lw-font-scale 缩放根字号（rem 等比生效），用 --lw-fw-* 整体平移字重。
 */
export function DisplayPrefsSync() {
  const display = useSettingsStore((state) => state.settings?.displaySetting);
  const ratio = clamp(Number(display?.fontSizeRatio ?? 1), 0.8, 1.4, 1);
  const weight = clamp(Number(display?.fontWeight ?? 400), 300, 600, 400);

  React.useEffect(() => {
    const root = document.documentElement;
    root.style.setProperty("--lw-font-scale", String(ratio));
    root.style.setProperty("--lw-fw-normal", String(weight));
    root.style.setProperty("--lw-fw-light", String(Math.max(100, weight - 100)));
    root.style.setProperty("--lw-fw-medium", String(Math.min(900, weight + 100)));
    root.style.setProperty("--lw-fw-semibold", String(Math.min(900, weight + 200)));
    root.style.setProperty("--lw-fw-bold", String(Math.min(900, weight + 300)));
  }, [ratio, weight]);

  return null;
}
