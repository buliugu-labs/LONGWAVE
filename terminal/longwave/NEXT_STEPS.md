# Longwave 下一步计划（2026-12-10 立）

来源：用户在真实设备上的上手体验反馈（主力机 + 平板），叠加此前挂账事项。
设备矩阵：

| 设备 | 系统 | 状态 |
|---|---|---|
| Xiaomi 13 Pro（备用机，开发验证机） | Android 16 / HyperOS | 各项正常 |
| Xiaomi 15 Ultra（主力机） | Android 17 / HyperOS 4 | A1、A2 问题机 |
| 小米平板 7 Pro | Android 17 / HyperOS 4 | A1、A2、B1 问题机 |

## P0 等接机诊断（需要把问题机插上电脑）

> A1/A2 均已定位修复；平板已实测，15 Ultra 待接机复验。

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

### A2. “应用内高刷不生效”实为误诊 → 键盘弹起时壳层鬼畜 —— ✅ 已定位并修复
- 用户二次观察：**高刷本身正常**（其他动画都是高刷）；真正问题是点输入框、虚拟键盘弹起时
  整个 webui 壳"鬼畜"，看起来像掉帧。
- CDP 逐帧采集实锤（旧包，平板 120Hz，rAF 间隔 8ms）：
  - `innerHeight`（布局视口）744→323 单调收缩，但尾巴拖了 ~1s；
  - **`visualViewport.height` 逐帧 311↔324 抖（±13 CSS px ≈ 36 设备像素）、
    `visualViewport.offsetTop` 0→124→0 冲高回落**——这一抖就是"鬼畜"观感来源。
- 根因（两个叠加）：
  1. 两套机制抢同一段位移：壳层 ValueAnimator 逐帧 animate paddingBottom（布局视口缩），
     Chromium 自己的 OSK 视觉视口处理（视觉视口缩 + scroll-into-view）也在缩；
     两者节奏不同步 → 视觉视口在布局视口里反复校正；
  2. 动画被 WebView relayout 触发的 insets 重派发反复重启（目标值没变也重启 220ms 动画）
     → 位移变指数拖尾，220ms 动画拖成 ~1s 爬行。
- 修法（MainActivity.kt）：
  1. **消费 IME insets**：`WindowInsets.Builder(insets).setInsets(ime, Insets.NONE)`
     （API 30+）——WebView 收不到键盘 insets，Chromium 的 OSK 视口处理不再参与，
     键盘让位只由壳层 padding 这一条路径负责；
  2. **动画只在目标值变化时启动**（`lastTarget` 门控）：同一目标的重复派发全部忽略，
     杜绝拖尾；
  3. 保留 A1 语义：top/left/right 每次 dispatch 立即生效（无动画运行时也补齐四边）。
- 配套 web 兜底（`root.tsx` KeyboardFocusGuard）：消费 IME 后 Chromium 不再自动
  scroll-into-view；视口明显变矮（>50px）且聚焦输入框真的出界时，等两帧布局稳定后
  `scrollIntoView({block:"nearest"})` 一次。底部 composer 天然贴底不受影响。
- 验证（f1f1225c / 平板 7 Pro，CDP 逐帧采集，修复后）：
  - 开键盘：744→323 约 250ms 单调完成，**vvh 方向变化 0、vvTop 全程 0、零抖动**；
  - 关键盘：323→744 同样单调，约 250ms；
  - 首页 composer 位于键盘上方、侧栏共存布局不受影响（截图确认）；
  - 复验次数 ≥3 轮，每轮结果一致。
- 兼容：API < 30 不做消费（返回原 insets），老系统本来就是窗口真縮（adjustResize 生效），
  无此抖动；13 Pro / 15 Ultra 待装新包回归（改动在壳层通用路径）。
- 备注：这条也解释了为什么"看起来没高刷"——鬼畜期间视觉抖动盖过了高刷的顺滑感。

### A3. 安卓终端「连不上电台」——✅ 已定位（不是防火墙）
- 症状：手机同步报 `tcp connect error: Connection timed out (os error 110)`，
  或 `https://…` 一直挂到 60s 超时。
- 实测：
  - 电台 `0.0.0.0:19080` 正常监听，手机 `curl http://192.168.1.16:19080/dav/…`
    立即返回 401（链路 + 端口通）；同网段另一台电脑也能连，防火墙对
    `LongwaveStation.exe` 的入站规则在 Private/Public 都是 Allow。
  - 手机配置是 `https://192.168.1.30:19080`：`.30` 是另一台电脑（无电台，
    Windows 防火墙静默丢包 → 超时）；且自建电台默认只有**明文 HTTP**，
    `https://` 打到明文端口会挂到超时，不是秒失败。
  - 令牌还是旧电台实例签发的：换/重建电台数据目录后旧 token 一律 401。
- 修法（终端侧，无需改电台）：同步目标填 `http://<电台IP>:19080`（不带 `/dav`），
  令牌用当前电台「终端令牌」页新签发的那个。13 Pro 已按此修好并同步成功。
- 顺手加固（lw-core）：`normalize_base_url` 自动补 `http://`、去掉误粘贴的
  尾部 `/dav`；`normalize_item` 把旧配置的 `DATABASE` 映射为 `SETTINGS`
  （此前 UI 显示"设置"已勾选、实际只同步了附件）。
- 注意：`.30`/`.16` 是 DHCP 下两台电脑互换过的地址；地址变动后所有终端都要改。

### A4. Android 16+ 静默拦截 App 的局域网访问 — ✅ 已修复（平板 + 15 Ultra 实测通过）
- 症状：App 内同步报 `tcp connect error: Connection timed out (os error 110)`，
  但同一台手机 shell 里 `curl http://192.168.1.16:19080/…` 秒回 401（网络明明通）；
  地址/令牌全对也连不上。
- 根因：Android 16（API 36）起 `ACCESS_LOCAL_NETWORK` 成为运行时权限。App 未声明/
  未授予时，系统对发往局域网的包**静默丢包**（不是拒连，所以表现为 TCP 超时而非
  秒失败）。13 Pro（A16/HyperOS）未强制拦截所以能连；平板与 15 Ultra
  （A17/HyperOS 4）强制 → 局域网同步全部超时。
- 修法（三处）：
  1. `AndroidManifest.xml` 声明 `<uses-permission android:name="android.permission.ACCESS_LOCAL_NETWORK"/>`
     （低版本系统忽略未知权限，无副作用）；
  2. `MainActivity.onCreate`：SDK_INT ≥ 36 且未授予时 `requestPermissions` 弹系统框
     （首启授权；已授予时静默跳过）；
  3. 已装旧包的设备一次性 `adb shell pm grant com.buliugu.longwave android.permission.ACCESS_LOCAL_NETWORK`。
- 验证：f1f1225c（平板 7 Pro）与 92510dc4（15 Ultra）均装新包 + 授权，
  `sync/test` 200、`sync/run` 成功、自动同步循环正常（电台 manifest revision 持续
  增长，settings.json 正确进 manifest）。
- 踩坑记录：15 Ultra 第一次 `pm grant` 看似成功（dumpsys granted=true），几分钟后
  复查变 granted=false、同步仍超时（疑为 HyperOS 权限管家回收，或排查期间
  `appops set` 干扰）；**重新 grant 一次后稳定生效**。以后再遇到同步超时，先查
  设置 → 应用管理 → Longwave → 权限 → 本地网络是否为「允许」。
- 关联（两个电台并存）：另一台电脑（192.168.1.30）也起了一个电台，其数据目录是
  .16 在 17:59 的快照副本（收同一个令牌），但**两电台数据互不相通**——每个终端只
  与一个电台同步。当前所有终端都指向 .16；若改以 .30 为主电台，需全部终端切换，
  且 .30 上的数据停留在 17:59 快照。
- 关联（旧版终端会抹掉设置备份）：观察到 manifest 里 settings.json 忽有忽无
  （revision 41 被 writer win-8fcb63b5 推成只剩 files.json，随后新版手机又推回）。
  疑似另一台电脑的 Longwave 客户端仍是旧版（不认 DATABASE→SETTINGS 映射），其
  周期同步把设置项挤出 manifest。建议该电脑也升级到 98c79b4 之后的构建，并让各
  终端的备份勾选项保持一致。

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
  3. **手势（跟手拖拽，与手机抽屉同手感标准）**：
     - 拉出：收起态从左侧区（视口 75% 内）右滑 → 侧栏贴手指滑入，占位条同步展宽；
     - 收起：**全屏幕任意位置左滑**（用户实测反馈："在侧栏上右滑收起太反人类"）；
     - 松手：推过 40% 或同向甩速 >0.5px/ms → 补完动画提交；否则弹回原位；
     - 实现：拖拽期间内联 transition:none 逐帧联动 gap.width + 容器 left；
       松手统一「清内联样式 +（提交时）setOpen」，计算值回到 class 驱动，
       组件已有 transition-[left/width] 200ms 自动从手指位置补间——提交与弹回共用收尾路径；
     - 横向主导（|dx|>10 且 |dx|>1.2|dy|）才接管并锁轴；弹层/菜单/分隔手柄内触摸不算手势。
- 用户三个原始诉求落点：
  1. 侧栏滑动拉出/推回 → 左缘右滑跟手展开 + 全屏左滑跟手收起（推挤式，不覆盖）✅；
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
   - 跟手拖拽矩阵（CDP 合成触摸）：拖拽中 left/gap 1:1 跟手（如 left=-60/gap=276）；
     慢速左滑 150px→收起（行程>40%）、慢速左缘右滑 150px→展开、慢速短滑 60px→弹回、
     快速甩 80px→收起（甩速）、左缘慢速短滑 56px→弹回；每次松手内联样式无残留 ✅；
  - composer textarea 44px 手机样式 ✅；
  - A1 同包复验：状态栏独占顶行、无重合、全屏无黑边。
- 手机回归：判据未动（<768px 走移动结构，已由 B3 改为常挂载跟手抽屉）。

### B3. 手机端侧边栏拉出改跟手拖拽 —— ✅ 已完成并 13 Pro 实测通过
- 用户反馈："平板这个太强了……手机端的侧边栏拉出会卡一下，总感觉有点卡手。"
- 根因：手机拉出走 **阈值触发**（滑过 56px 才挂载 Sheet 播 Radix 入场关键帧），
  手指与动画断开 → 顿挫感；只有收起方向有跟手（旧 useMobileSheetDrag）。
- **实现**：移动侧栏弃用 Radix Sheet（关闭即卸载，无从跟手），改为
  **常挂载的覆盖抽屉**，与平板推挤式同架构（sidebar.tsx）：
  - 面板+遮罩常驻 DOM：关闭态 `-translate-x-full` 屏外 + 遮罩 `opacity-0
    pointer-events-none`；展开态 `translate-x-0` + 遮罩可点（点击关闭）；
  - 单一 `useMobileDrawerDrag(panel, overlay)` 双向接管：关闭态左侧区
    （视口 75% 内）右滑拉出、展开态全屏左滑收起；方向不符不接管；
  - 拖拽期间内联 `transition:none` 逐帧跟手（面板 translate + 遮罩 opacity 联动）；
  - 松手统一「清内联样式 +（提交时）setOpenMobile」→ class 上的
    `transition-transform duration-200` 自动从手指位置补间，四条收尾路径共用一条；
  - 提交判据与平板一致：行程 >40% 或同向甩速 >0.5px/ms（共用 DRAWER_* 常量）；
  - 保留：返回键逐级关闭（registerNativeBackHandler 未动）、遮罩点击关闭、
    顶栏开关切换、`data-mobile="true"` 测试锚点、`aria-hidden` 随开合；
  - 阴影只在展开态加（`shadow-lg` 条件类）——关闭态紧贴屏幕左缘，
    阴影会渗出右缘形成暗边；
  - 代价：失去 Radix 焦点陷阱/aria 语义（导航抽屉可接受，平板推挤布局本就没有）。
- **踩坑记录 4（重要）**：Tailwind v4 的 `-translate-x-full` / `translate-x-0` 编译
  到 CSS **`translate` 属性**（不是 `transform`）。拖拽时若内联 `transform`，两个位移
  会叠加——关闭态拉出时前 288px 被抵消（表现为"拖半天抽屉才出来"）。内联必须用
  同属性 `panel.style.translate`；`transition-transform` 在 v4 里已含
  `transform, translate, scale, rotate`，收尾补间照常生效。
- 验证（e81dc0d0 / 13 Pro，Android 16，CDP 合成触摸，viewport 411×873）：
  - 拉出 1:1 跟手（手指 dx 30/80/140/200 → 面板 x -258/-208/-148/-88，恰好 = dx-288）；
    遮罩 opacity 同步（dx/288）；
  - 慢速拉出 170px → 展开（行程提交）；松手采样 x -118→-84→-44→-8→0 平滑补间；
  - 展开态全屏左滑 1:1 跟手（-30/-80/-140）→ 收起；短滑 70px → 弹回；快甩 90px → 展开发；
  - 遮罩点击关闭 ✅；顶栏开关开/合 ✅；反向手势（关闭态左滑）不接管 ✅；
  - 每次松手内联 translate/transition 零残留；关闭态无阴影渗出。
- 回归：平板推挤式代码路径未动，结构类 `md:` 未动；桌面端不受影响。

### B2. 返回键层级（此前挂账）
- Android 返回键在下拉菜单打开时一次把菜单和抽屉都关了；理想逐级关（先菜单后抽屉）。

## P2 等用户发话

### C1. release 产物刷新（`release\Longwave\` zip + APK）——用户明确"别急打包"
### C2. 聊天页窄屏触摸目标审计（<44dp + hover 残留）
### C3. 清理测试机上的 35 条测试会话（按标题前缀 `测试会话` 批量 DELETE）

## 已完成归档（本轮）
- `7bafc2b` 幽灵滚动条修复；`c791ea0` 移动端三点隐藏 + 长按入口、滚动条变细变方；
  `5e078da` IME insets（键盘缩 WebView，logo 不再飞出屏幕）；`bdd1245` 键盘弹收 220ms 插值动画。