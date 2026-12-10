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

### B1. 平板触摸难用 —— ✅ 已按用户反馈定稿：推挤共存布局 + 触摸增强
- 用户原话："咋一看用 PC 界面适配不错，再一上手就发现操作相当的不宜用。"
- **方向修正（用户看覆盖抽屉方案后明确否决）**：平板要的是 DeepSeek/桌面端那种
  **侧边栏与主页并排共存**（推挤式，内容让位），不是拉出后盖住主页的覆盖抽屉。
- 最终形态（三层正交）：
  1. **结构**（纯宽度 `useIsMobile`/`md:`）：手机 <768px → Sheet 抽屉 + 单列；
     宽屏（含平板）→ 桌面推挤布局，侧栏与内容共存；
  2. **行为**（`desk:`/`mob:` = 宽度+pointer）：输入框手机样式、行内三点隐藏+长按、
     触点放大、首页欢迎区居中沉底输入——平板全继承移动端行为；
  3. **手势**：左缘右滑拉出（MobileEdgeSwipe 双模式泛化）；平板推挤侧栏上右滑收起
     （useSidebarCollapseDrag，阈值 56px+横向主导，复用 200ms 过渡，暂不跟手）。
- 用户三个原始诉求落点：
  1. 侧栏滑动拉出/推回 → 左缘右滑展开 + 侧栏右滑收起（推挤式，不覆盖）✅；
  2. 触摸点调大 → 消息操作 24→32px/热区 44px、SidebarTrigger 热区 44px、侧栏行热区扩展 ✅；
  3. 输入框手机样式 → mob: 判据含 coarse，平板自动手机 composer（h-11+浮动发送键）✅。
- **踩坑记录 1**：PowerShell 批量替换把 7 个含中文文件写坏（ANSI 读写 UTF-8），
  已还原并用 node 字节安全脚本重做。以后批量改文件一律走 node。
- **踩坑记录 2**：`@custom-variant mob (@media (width < 48rem), (pointer: coarse))`
  简写形式的**逗号媒体查询列表会被 Tailwind 变体解析器截掉后半**（实测只剩宽度条件）。
  必须用块式 + `@slot` 拆成两个独立 `@media`。
- **踩坑记录 3**：桌面侧栏分支根节点是 `hidden desk:block`——平板（coarse）不命中
  desk: 会整条消失。结构可见性必须用纯宽度 `md:`，`desk:` 只留给行为类。
- 验证（f1f1225c / 小米平板 7 Pro，Android 17，CDP 合成触摸实测）：
  - 无 Sheet、侧栏容器可见（left=0, gap=336, 内容区从 336 起）→ 共存 ✅；
  - 侧栏上右滑 → gap 336→0、容器滑出（收起）✅；左缘右滑 → 复原（展开）✅；
  - composer textarea 44px 手机样式 ✅；
  - A1 同包复验：状态栏独占顶行、无重合、全屏无黑边。
- 手机回归：判据未动（<768px 仍走 Sheet+跟手拖拽），风险低；15 Ultra 有空可装新包扫一眼。

### B2. 返回键层级（此前挂账）
- Android 返回键在下拉菜单打开时一次把菜单和抽屉都关了；理想逐级关（先菜单后抽屉）。

## P2 等用户发话

### C1. release 产物刷新（`release\Longwave\` zip + APK）——用户明确"别急打包"
### C2. 聊天页窄屏触摸目标审计（<44dp + hover 残留）
### C3. 清理测试机上的 35 条测试会话（按标题前缀 `测试会话` 批量 DELETE）

## 已完成归档（本轮）
- `7bafc2b` 幽灵滚动条修复；`c791ea0` 移动端三点隐藏 + 长按入口、滚动条变细变方；
  `5e078da` IME insets（键盘缩 WebView，logo 不再飞出屏幕）；`bdd1245` 键盘弹收 220ms 插值动画。