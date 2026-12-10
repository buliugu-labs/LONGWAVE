# vendored lw-ai

这是 `terminal/longwave/crates/lw-ai`（monorepo 终端工作区）的**只读快照**，让
`longwave_station` 在没有同级仓库时也能独立构建，并保证 CI 可复现。

- 上游：`terminal/longwave/crates/lw-ai`（monorepo 终端工作区，开发期真实来源）
- 许可证：MIT（见 `LICENSE`）；station 整体为 MIT（D16），MIT 代码可直接引入。
- 不要直接修改本目录。更新快照：

```powershell
pwsh scripts/sync-lw-ai.ps1
```

脚本会从 `/v1` 所使用的 lw-ai 源码重新复制 `src/`，并保留这里的
`Cargo.toml`（显式依赖版本，不依赖上游 workspace 继承）。发布前按 D8 把
workspace 依赖从 path 切到锁定的 git tag。

**为什么 vendor 而不是直接 path 依赖同级仓库**：GitHub Actions 只 checkout
本仓库，`../rikkahub_windows/...` 不存在会导致依赖解析失败。快照让 CI 自包含，
同时保留 `sync-lw-ai.ps1` 把上游当作唯一事实来源。
