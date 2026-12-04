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
- 后端 M5 全部收官（HEAD `8594951`，工作区干净）。
- UI：**零代码改动**，纯踩点。下一条消息从这里继续。
