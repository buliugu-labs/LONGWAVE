/**
 * 把 Web 当前实际主题（明暗 + 背景色）推给安卓壳，让系统状态栏/导航栏底色和图标
 * 明暗跟随应用主题，而不是只跟随系统深浅色（否则系统浅色 + 应用深色主题时，
 * 顶部通知栏会是一条突兀的白色）。
 */
type NativeBridge = {
  setAppearance?: (dark: boolean, backgroundHex: string) => void;
};

function colorToHex(color: string, fallback: string): string {
  if (typeof document === "undefined") return fallback;
  try {
    const canvas = document.createElement("canvas");
    canvas.width = 1;
    canvas.height = 1;
    const context = canvas.getContext("2d", { willReadFrequently: true });
    if (!context) return fallback;
    context.fillStyle = fallback;
    context.fillStyle = color;
    context.fillRect(0, 0, 1, 1);
    const [r, g, b] = context.getImageData(0, 0, 1, 1).data;
    return `#${[r, g, b].map((v) => v.toString(16).padStart(2, "0")).join("")}`;
  } catch {
    return fallback;
  }
}

export function pushNativeAppearance(): void {
  if (typeof window === "undefined") return;
  const native = (window as Window & { __lwNative?: NativeBridge }).__lwNative;
  if (!native || typeof native.setAppearance !== "function") return;
  const root = document.documentElement;
  const dark = root.classList.contains("dark");
  const fallback = dark ? "#000000" : "#ffffff";
  const bodyBg = getComputedStyle(document.body).backgroundColor;
  const rootBg = getComputedStyle(root).getPropertyValue("--background").trim();
  const hex = colorToHex(bodyBg || rootBg, fallback);
  try {
    native.setAppearance(dark, hex);
  } catch {
    // 原生桥异常不影响页面渲染
  }
}
