# Longwave 下一步计划（2026-12-10 立）

来源：用户在真实设备上的上手体验反馈（主力机 + 平板），叠加此前挂账事项。
设备矩阵：

| 设备 | 系统 | 状态 |
|---|---|---|
| Xiaomi 13 Pro（备用机，开发验证机） | Android 16 / HyperOS | 各项正常 |
| Xiaomi 15 Ultra（主力机） | Android 17 / HyperOS 4 | A1、A2 问题机 |
| 小米平板 7 Pro | Android 17 / HyperOS 4 | A1、A2、B1 问题机 |

## P0 等接机诊断（需要把问题机插上电脑）

### A1. Android 17 / HyperOS 4 上顶栏与状态栏 / 灵动岛重合 —— ✅ 已修复（15 Ultra 实测通过，待平板复验）
- 根因（15 Ultra 接机日志实锤，非 Android 17 insets 语义变化）：
  insets 数值一直是对的（`bars.top=169`），但 `MainActivity` 的 padding 逻辑有 bug——
  四面 setPadding 只写在「bottom 变化才跑」的键盘动画分支里。15 Ultra / HyperOS 4 手势条
  bottom inset 恒 0 → `current == target`（0==0）→ 分支整个跳过 → top=169 收了不用，
  顶栏压到状态栏底下。13 Pro（A16）bottom inset ≠ 0，首次 dispatch 碰巧走动画分支，top 顺带生效，
  所以一直没暴露。（键盘弹出后 bottom 变了才"顺手修好"，解释了为何有时看起来正常。）
- 修法：top/left/right 存变量、每次 dispatch 立即生效；只有 bottom 走 220ms 插值动画；
  bottom 不变但侧边/顶部变化时补一个立即 setPadding 分支。诊断日志已撤。
- 验证（92510dc4 / 15 Ultra）：截图确认状态栏独占顶行、应用顶栏在其下；
  CDP 合成触摸弹键盘 → 视口 808→468、composer 在键盘上方、blur 恢复 808，键盘动画未回归。
- 注意：该 ROM 上 `adb input tap` 被系统拦截（模拟点击不进应用），自动化触摸要用
  CDP `Input.dispatchTouchEvent`（CSS 像素坐标，不是设备像素）。
- 待办：小米平板 7 Pro 装上同版本 APK 复验（同一根因，理论上一并治好）。

### A2. 应用内高刷不生效（平板实测）
- 现象：系统设置「高刷新率应用」里 Longwave 开关已开，应用内体验仍是纯低刷。
- 诊断步骤：应用前台时 `dumpsys display` / `dumpsys window` 看实际 display mode 与
  `preferredDisplayModeId` → 查 HyperOS 4 的 per-app 高刷机制是否要求应用主动请求。
- 候选修法：`WindowManager.LayoutParams.preferredDisplayModeId` 显式请求最高档；
  或核实 WebView 合成器是否有独立刷新率策略（Chromium 侧省电降刷）。

## P1 可立即开工（不依赖设备）

### B1. 平板拿到桌面布局，触摸操作难用 —— ✅ 已修复并平板实测通过
- 用户原话："咋一看用 PC 界面适配不错，再一上手就发现操作相当的不宜用。"
  用户补充的三个具体点（全部解决）：
  1. 左侧边栏没法靠滑动拉出/推回 → 平板走移动布局后抽屉 + 边缘滑动手势生效（实测：左缘右滑开、左滑收）；
  2. 触摸点适当调大 → 消息操作按钮 24→32px（热区 44px）；SidebarTrigger 28px 视觉 + 热区扩到 44px；
     侧栏行原本就有 after:-inset-2 热区扩展；
  3. 输入框调成与手机相同样式 → isMobile 判定含 pointer 后自动切手机 composer（实测 textarea 44px、
     发送键浮动输入区右侧）。
- 方案：布局分叉判据从「纯宽度」改为「宽度 + 指针类型」——
  `pointer: coarse`（触摸）一律走移动布局，桌面布局只给 `pointer: fine`。
  - app.css：自定义变体 `desk:`（≥48rem 且 fine）/ `mob:`（<48rem **或** coarse），
    全仓 12 个 tsx 的 `md:`→`desk:`、`max-md:`→`mob:`。
  - useIsMobile()：加 `(pointer: coarse)` 判定 → Sidebar 抽屉 + 手势钩子在平板生效。
  - **踩坑记录 1**：PowerShell 批量替换把 7 个含中文文件写坏（ANSI 读写 UTF-8），
    已还原并用 node 字节安全脚本重做。以后批量改文件一律走 node。
  - **踩坑记录 2**：`@custom-variant mob (@media (width < 48rem), (pointer: coarse))`
    简写形式的**逗号媒体查询列表会被 Tailwind 变体解析器截掉后半**（实测只剩宽度条件，
    平板不命中）。必须用块式 + `@slot` 拆成两个独立 `@media`。
- 验证（f1f1225c / 小米平板 7 Pro，Android 17）：
  - coarse=true / fine=false / 宽 1163px → 移动布局生效；
  - CDP 合成触摸：左缘右滑抽屉开、抽屉左滑收 ✅；
  - composer：textarea 44px（h-11 手机样式）、发送键 36×36 浮动 ✅；
  - SidebarTrigger：视觉 28×28 + ::after -8px → 热区 44×44 ✅；
  - A1 同包复验：状态栏独占顶行、无重合、全屏无黑边（之前预览图的"黑边"是缩图伪影，像素实测无）。
- 待办：手机（13 Pro / 15 Ultra）装新包回归一眼（判据对窄屏触摸设备等价，风险低）；
  消息操作按钮调大需有消息的会话才能眼见为实（平板还没会话，未发真实消息避免耗配额）。

### B2. 返回键层级（此前挂账）
- Android 返回键在下拉菜单打开时一次把菜单和抽屉都关了；理想逐级关（先菜单后抽屉）。

## P2 等用户发话

### C1. release 产物刷新（`release\Longwave\` zip + APK）——用户明确"别急打包"
### C2. 聊天页窄屏触摸目标审计（<44dp + hover 残留）
### C3. 清理测试机上的 35 条测试会话（按标题前缀 `测试会话` 批量 DELETE）

## 已完成归档（本轮）
- `7bafc2b` 幽灵滚动条修复；`c791ea0` 移动端三点隐藏 + 长按入口、滚动条变细变方；
  `5e078da` IME insets（键盘缩 WebView，logo 不再飞出屏幕）；`bdd1245` 键盘弹收 220ms 插值动画。