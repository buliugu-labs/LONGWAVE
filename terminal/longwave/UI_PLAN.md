# Longwave UI 开工备忘录（2026-12-04）

用户画图纸 + 我写代码，边做边检视。Penpot MCP 连接不稳，已放弃，**直接照截图做**。

## 代码落点（已踩点确认）
- UI 源码 = `rikkahub-master/web-ui`：React Router 7 + Tailwind v4 + shadcn + motion + lucide + zustand。
- 主页/会话页 = `app/routes/conversations.tsx`（`home.tsx` 只是 re-export）。
  布局：`SidebarProvider → ConversationSidebar + SidebarInset`（顶部 header 条含 SidebarTrigger + 会话标题 L1155；中间 ResizablePanelGroup 聊天区 + workbench）。
- 侧边栏 = `app/components/conversation-sidebar.tsx`，根元素 `<Sidebar collapsible="offcanvas" variant="sidebar">`（L910）。
- shadcn 原语 = `app/components/ui/sidebar.tsx`：
  - variant="floating" 时 container 自动 `p-2`，inner `rounded-lg border shadow-sm`（L237-247）；
  - 染色都在 inner div `data-sidebar="sidebar"` 的 `bg-sidebar`；
  - 圆角/透明改造点 = 给 `<Sidebar>` 传 className 覆盖，或改 variant="floating"。
- 主题变量 = `app/app.css`：`--sidebar/--background` 等按 data-theme + .dark 分套（default/claude/t3-chat/mono/bubblegum × light/dark）。

## 第一块任务（图纸 = 用户截图，1920×1080 基准）
- 窗口基础分辨率 **1920×1080**（`src-tauri/tauri.conf.json` 现在是 1280×860，一行改）。
- 侧边栏：**3px 圆角**（rounded-[3px]）+ **80% 透明**（bg-sidebar/20 + backdrop-blur 保可读性；
  真透到桌面要 Tauri `transparent: true`，先不做，等用户提）。
- 图纸布局（文字化）：左侧栏=顶部 LONGWAVE logo，中部会话列表区，底部=胶囊搜索框+圆形按钮一行、其下 4 个方形图标按钮一行；右侧=内容区顶部 title。
- 先做：侧边栏容器形态（圆角+透明+浮动感），让用户检视后再调内容排布。

## 工程习惯（沿用）
- 改前先读该文件既有约定；新组件放 `components/` 同层。
- 验证跑法下次开工确认：`pnpm dev` 热调（node_modules 已装）；出包链路 `pnpm build && tsx copy.ts` 的拷贝目的地没查过——开工第一件事确认它和 lw-server `--static-root` 的衔接。
- 后端接缝现状：形态唯一判据 = settings 树顶层 `stationConfig.enabled`（改后重启生效）；
  若 UI 要「测试连接」按钮，我补一个代理探测端点（十几分钟活）。

## 状态
- 后端 M5 全部收官。UI 阶段持续进行中。
- **已提交 `7fed541`**（上一提交 `4211b0d` 之后的全部 UI 工作）：
  - 字体：HarmonyOS Sans SC 子集（woff2 400/500/700，含 LICENSE）+ Geist Mono，
    `--font-sans/mono` 单栈逐字回退（拉丁=等宽、中文=HarmonyOS）
  - 主题裁成纯黑白（light 纯黑前景 / dark 纯白）
  - 外壳：顶部渐隐毛玻璃 titlebar、侧栏品牌行 + 三色渐变条、21rem 侧栏、tauri 窗口默认 1920×1080
  - 设置页：两栏宫格（左栏目 + 流动色带滑标，右栏方向性上下滑动面板）；「账号」常驻带启用徽标；
    `/settings/account` 子页（stationConfig，保存后提示重启生效）
  - 缩放转场 `app/lib/settings-zoom.tsx`：打开 = 灰块+SVG图标爆发放大→切页→溶掉（K1 270 / K2 切页 285 / K3 淡出 310-450）；
    关闭 = 子页缩走(100) → 灰块淡入(160) → K2A 快冲(160, ~52%行程) → K2B 匀减速滑行(300, 速度线性归零落回按钮)；
    全局 portal 挂在 root 跨路由存活；子页 resize 后 origin 失效 → 裸导航防歪飞
- 转场关键帧参数集中在 `settings-zoom.tsx` 顶部常量，逐段 rAF 采样验证过曲线形状。
- 下一步候选：设置各子页与新壳风格对齐检查；主页/会话页布局（UI 图纸后续）；
  后端小活按需穿插（连接测试端点 / M6 LiveSync / /v1/search 代理）。

