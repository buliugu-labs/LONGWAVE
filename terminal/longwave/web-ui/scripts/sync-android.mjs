// 把 build/client 同步到安卓壳的 assets/static（先清空再拷，防旧哈希文件残留）。
// 用法：pnpm build:android（构建+同步一步到位），或单独 node scripts/sync-android.mjs
import { cpSync, rmSync, readdirSync, statSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const src = join(root, "build/client");
const dest = join(root, "..", "android/app/src/main/assets/static");

try {
  statSync(src);
} catch {
  console.error("build/client 不存在，先跑 react-router build");
  process.exit(1);
}

rmSync(dest, { recursive: true, force: true });
cpSync(src, dest, { recursive: true });

const count = (dir) =>
  readdirSync(dir, { withFileTypes: true }).reduce(
    (n, e) => n + (e.isDirectory() ? count(join(dir, e.name)) : 1),
    0,
  );
console.log(`synced ${count(dest)} files -> ${dest}`);