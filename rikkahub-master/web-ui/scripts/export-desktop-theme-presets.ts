// 把 web-ui 的预设主题色表导出给桌面端原生对话框用（单一来源仍是安卓端 PresetThemes →
// gen-theme-presets.mjs → theme-presets.ts，这里只做搬运）。
// 改了安卓预设后：先在 web-ui 跑 gen-theme-presets.mjs 重生成 TS，再跑本脚本重生成 JSON。
// 运行：cd web-ui && pnpm exec tsx scripts/export-desktop-theme-presets.ts
import { writeFileSync, mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { PRESET_THEMES } from "../app/lib/theme-presets";

const here = dirname(fileURLToPath(import.meta.url));
const out = resolve(here, "../../desktop/src/main/resources/theme-presets.json");
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, JSON.stringify(PRESET_THEMES, null, 2), "utf-8");
console.log(`wrote ${out} (${Object.keys(PRESET_THEMES).length} presets)`);
