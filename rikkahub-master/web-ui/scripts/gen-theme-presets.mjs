// 从安卓端 ui/theme/presets/*.kt 提取 MD3 颜色表, 生成 web 可用的 CSS 变量映射
// 用法: node scripts/gen-theme-presets.mjs
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const presetsDir = path.resolve(
  here,
  "../../app/src/main/java/me/rerere/rikkahub/ui/theme/presets",
);
const outFile = path.resolve(here, "../app/lib/theme-presets.ts");

// MD3 ColorScheme 角色 -> shadcn CSS 变量（一个角色可覆盖多个变量）
// 解析顺序即 Kotlin 文件声明顺序: 后面的角色会覆盖前面的同名变量
const MAP = {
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

const files = fs
  .readdirSync(presetsDir)
  .filter((f) => f.endsWith(".kt"))
  .map((f) => path.join(presetsDir, f));

const result = {};
for (const file of files) {
  const src = fs.readFileSync(file, "utf8");
  const idMatch = src.match(/id\s*=\s*"([a-z_]+)"/);
  if (!idMatch) continue;
  const id = idMatch[1];
  const out = { light: {}, dark: {} };
  const re = /private val (\w+?)(Light|Dark) = Color\(0x([0-9A-Fa-f]{8})\)/g;
  let m;
  while ((m = re.exec(src)) !== null) {
    const [, role, mode, argb] = m;
    const hex = `#${argb.slice(2)}`;
    const vars = MAP[role];
    if (!vars) continue;
    for (const v of vars) {
      out[mode.toLowerCase()][`--${v}`] = hex;
    }
  }
  result[id] = out;
}

const order = ["sakura", "ocean", "spring", "autumn", "black", "minimal", "claude"];
const header = `// 由 scripts/gen-theme-presets.mjs 从安卓端 PresetThemes 自动生成, 勿手改
export type ThemeVars = Record<string, string>;

export const PRESET_THEME_IDS = ${JSON.stringify(order)} as const;

export const PRESET_THEMES: Record<string, { light: ThemeVars; dark: ThemeVars }> = `;

const body = Object.fromEntries(order.filter((id) => result[id]).map((id) => [id, result[id]]));
fs.writeFileSync(outFile, `${header}${JSON.stringify(body, null, 2)};\n`, "utf8");
console.log(`wrote ${Object.keys(body).length} presets to ${outFile}`);
