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

### B2. 返回键层级（此前挂账）—— ✅ 已修复（2026-12-13，见文末存档）
- Android 返回键在下拉菜单打开时一次把菜单和抽屉都关了；理想逐级关（先菜单后抽屉）。

### D1. 安卓端两个 UI 问题（2026-12-11 深夜挂起 → 12-12 上午修复）

**D1a. 远古安卓弹窗**：点"新建文件夹"等按钮弹出 WebView 原生灰框
（"网页为 http://127.0.0.1:1 的网页显示: 文件夹名称"）——根因是前端用
`window.prompt()` / `window.confirm()`，Android WebView 没接管就弹系统框。
**已修（2026-12-12）**：新增 `components/dialog-service.tsx`——
- 命令式 API：`promptDialog(...) → Promise<string|null>`（取消=null）、
  `confirmDialog(...) → Promise<boolean>`（取消=false）；队列式逐个弹；
- UI 用自家 shadcn Dialog，Esc/遮罩/× 一律取消；prompt 支持 Enter 提交、
  自动聚焦+全选；删除类 confirm 用 destructive 红按钮；
- `<AppDialogHost />` 挂 root.tsx（Outlet 之后）并注册 native back handler：
  安卓返回键优先消化为"关当前弹窗"，不穿透到抽屉/导航；
- i18n：common.json 新增 `app_dialog.{confirm,cancel,default_title}`（中英）；
- 13 处调用点全部替换（grep 零残留），typecheck + build 通过。原清单（行号为改前）：
- **验证（2026-12-12，CDP headless + 已装应用 39321 端口）**：
  - prompt 形态：新建文件夹 → 自绘弹窗（标题"文件夹名称"）、输入、点确定触发
    onCreate（API 404 见下方新发现）、Esc 取消、全程抽屉不缩 ✅；
  - confirm 形态：设置→备份→导入（CDP 注入假文件触发）→ 弹窗标题正确、
    确定按钮 destructive 红、取消干净关闭无残留 busy ✅；
  - 桌面端同步受益（不再是浏览器原生框）。
- **新发现（挂账 N1）→ 已修复（2026-12-11）**：lw-server 的 folders API 原先只有
  `GET /folders`，前端用到的 POST /folders（建）、POST /folders/{id}/rename、
  DELETE /folders/{id} 均未实现（404）。补全内容：
  - `lw-core/src/db.rs`：新增 `create_folder`（uuid + sortIndex 追加末尾 +
    毫秒时间戳，返回 FolderRow）、`rename_folder`（返回是否存在）；既有
    `delete_folder` 返回值 ()→bool（语义不变：夹内会话回未归档）；
  - `lw-server/src/api/folders.rs`：三个 handler（create 返回完整 FolderDto，
    rename/delete 返回 `{"status":"updated"/"deleted"}`；空名 400、
    不存在 404、DTO 解析失败走 ktor 形态 500 包络）；
  - `lw-server/src/api/mod.rs`：挂 POST /folders、POST /folders/{id}/rename、
    DELETE /folders/{id}；
  - `lw-server/src/api/events.rs`：folders 事件从"空表占位"升级为真实列表——
    新增全局 broadcast 通道 `notify_folders_changed()`，CRUD 落库后所有 SSE
    连接重推当前助手文件夹列表（连接初始推送也改为真实列表）；
  - 测试：`crates/lw-server/tests/folders_api.rs`（create/rename/delete 全周期
    + 夹内会话回未归档 + 404/400 包络）。`cargo test --workspace` 全绿。
  - **验证**：真机服务器 curl 全链路（create→list→rename→list→delete→list、
    404/400）✅；SSE 探针（sse_folders.mjs：连接推真实列表、create 后收到
    folders 事件且 assistantId 匹配）✅；CDP verify7 UI 全链路（弹窗建夹→
    chip 出现→三点菜单删除→确认弹窗 destructive→chip 消失，抽屉全程不缩）✅。
  - **平板真机复验（2026-12-11，f1f1225c）**：11:20 用户截图仍见原生 prompt——
    排查确认 APK/静态/服务端全为新版（marker 匹配、服务器吐新 index.html），
    但 10:53 那个进程的页面跑的是旧 bundle（原生框打开时渲染主线程被阻塞，
    CDP evaluate 直接挂起即为证）。force-stop 冷启动后点新建文件夹 = 页内自绘
    弹窗（标题/输入框/取消确定/键盘自动聚焦全对），取消干净关闭 ✅。
    旧 bundle 来源未完全定因（无 WebView 磁盘 Cache 目录），暂挂 N2：
    若再现冷启动后仍原生框，先 force-stop 再查。
  - **产物同步**：release 树 + Program Files 的 longwave-server.exe 已换
    （SHA256 DF4546DB…）；MSI 22,003,712 B / zip 21,697,476 B 已重打
    （zip 内 exe 哈希一致）；Android 侧 `sync-native.ps1` 重建
    liblw_android.so（新路由字符串已验证在 stripped .so 内）→ APK 重打
    （48,120,555 B）→ 已装设备 f1f1225c（注意：原设备 92510dc4 已离线）。
- `components/conversation-sidebar.tsx`：391（改对话标题 prompt）、527（删对话 confirm）、
  653（新建文件夹名 prompt）、665（文件夹改名 prompt）、680（删文件夹 confirm）
- `routes/settings.assistants.tsx`:43、`routes/settings.providers.tsx`:55、
  `routes/settings.provider-detail.tsx`:97、`routes/settings.backup.tsx`:171（均 confirm）
- `components/message/chat-message.tsx`：294、325、555（confirm）
- `components/message/parts/tool-part.tsx`:510（拒绝理由 prompt）
修法：做一个 Promise 式自绘 Dialog 组件（prompt/confirm 两形态，沿用 shadcn Dialog 样式），
替换全部调用点；桌面端同时受益（不再是浏览器原生框）。改完 `pnpm run build` + 重打 APK。

**D1b. 手机端点侧边栏底部按钮抽屉自动缩回**（平板无此问题→仅移动抽屉路径）：
圈中三钮 = `.longwave-icon-row` 里 #1 Language、#2 颜色模式、#3 主题色（#0 设置是导航，另算）。
已排查 `components/ui/sidebar.tsx` 常挂载抽屉：关闭触发只有三处——遮罩 onClick(L475)、
拖拽提交(L286, useMobileDrawerDrag)、返回键桥(L110)；纯代码推演找不到"单击即关"的路径，
拖拽提交需 >40% 行程或 >0.5px/ms 甩速，普通点按不该触发。**待复现定因**。
复现环境（已搭好）：桌面 Edge headless + CDP（`--remote-debugging-port=9223`，
`--user-data-dir=Temp\opencode\edge_cdp`），Node 22 原生 WebSocket 直连；
脚本 `Temp\opencode\repro2.mjs`（移动视口 411×873 + 触摸模拟；每钮重新导航主页→右滑开抽屉→
点按→100ms×15 采样 `data-open`/menu 状态）。repro_drawer.mjs 是 v1（有缺陷：#0 设置会导航走）。
挂起时 repro2 正在后台跑，输出：
`C:\Users\35600\.local\share\opencode\shell\8e6833772c3ab78f913ed8be4288def3ce631797\sh_260cc871b001ndK6VddBSjMLrI.out`
**已复现（headless 即可，不需真机）**：repro2 三钮全中——tap 后第一个 100ms 采样
即 `{"open":"false","menu":true}`：菜单正常打开、抽屉同时缩回。
**repro3 插桩定因（2026-12-12 确认）**：pointerdown/touchstart 落在触发按钮上
（Radix 即刻开菜单），菜单 modal 层把 body 置 pointer-events:none——面板无显式
pe 声明继承 none 变得不可命中，而**遮罩带显式 `pointer-events-auto` 类**（显式
声明压过继承）→ 合成 click 穿透面板**正中遮罩**（capture 监听实录 click target =
`[data-slot="sidebar-mobile-overlay"]`）→ setOpenMobile(false)。
**已修（2026-12-12，选②变体）**：`ui/sidebar.tsx` 遮罩加 `overlayPressedAt`
ref——onPointerDown 记 `performance.now()`，onClick 仅当距最近一次遮罩
pointerdown <700ms 才关抽屉。穿透 click（无遮罩 pointerdown）被拒；真点遮罩
行为不变；一并治好所有"pointerdown 开的弹层穿透面板"同类问题。不用①
（modal={false}）因为会改变菜单焦点/滚动锁行为，影响面更大。
验证：verify4.mjs（CDP 同环境）三钮 tap 后抽屉应保持 open=true。
**验证通过（2026-12-12，probe6.mjs）**：三钮各自 tap 后 800ms 采样全程
`open=true` + `menu=true`，事件序列 = pointerdown@trigger → click@overlay（被拦截）。
真点遮罩回归（regress5.mjs）：抽屉正常缩回 ✅。
清理：`Stop-Process -Name msedge -Force`（headless 残留）。

## 1.0.0 已知问题表（2026-12-13，Buliugu 提供 `D:\dev\终端V1.0.0-已知问题.xlsx`）

> xlsx 状态列已用 openpyxl 填写（备份 `.bak-20261213`）；Buliugu 后续可能增行，每次接手先重读 xlsx。
> 数据行 4-10 = 问题 #1-#7，D 列 = 移动端状态。

| # | 问题 | 类型 | 状态 |
|---|---|---|---|
| 1 | 未适配顶部通知栏 | 可改进 | ✅ 根因是浅色模式状态栏图标白底白字（时钟/电量/信号看不见）；`MainActivity.applySystemBarAppearance` 按深浅色显式设 LIGHT_STATUS_BARS / LIGHT_NAVIGATION_BARS，13 Pro 浅色截图验证图标变黑 |
| 2 | 电台连接仅支持 http | 严重 | 🟡→✅ 终端侧全部完成并实测：地址规范化、8s 连接超时、账户页「测试连接」、错误提示三分类（证书校验失败 / https 打明文端口 / 连不上）；电台侧原生 TLS 双监听（大肥鱼 `10027f2`，tlsCertFile/tlsKeyFile/tlsPort 默认 19443，rustls+ring，向后兼容）本地联调 5 场景全过。**待大肥鱼把 TLS 版部署到 NAS 生产后转「已解决」**。方案定C（Buliugu：不做A只做C）；HTTPS 地址 = `https://longwave.buliugu.cloud:19443`（DNS 直连 NAS AAAA，无 CF 代理；443 被 ISP 封；IPv4-only 设备仍是缺口） |
| 3 | 模型设置页「快速模型/思考预算」点击唤起安卓默认窗口 | 待改进 | ✅ 全仓 7 处原生 `<select>` 全部替换为自绘 Radix Select（`SettingsSelect`）；13 Pro 验证模型设置页 0 个原生 select，下拉为应用内菜单、选择生效 |
| 4 | 部分按钮对高分辨率设备适配有限 | 待改进 | ✅ 触屏设备（`pointer: coarse`）图标按钮 / 下拉触发器 / 开关热区统一扩到 44×44（伪元素，视觉与布局不变），抽屉会话行 32→40px；13 Pro 实测伪元素 44×44 |
| 5 | 深色模式灰色 UI 丑，想要纯黑 | 待改进 | 🟡 已实现 `midnight` 纯黑 ColorTheme（`:root.dark[data-theme="midnight"]` + 侧边栏调色板「纯黑」选项），13 Pro 实测背景 oklch(0 0 0) 纯黑 + 下拉三项可见；**等 Buliugu 与 #6 一起拍板最终配色**（#7 引导会正式化选择入口） |
| 6 | 朋友不认同当前深色方案 | 待定 | 🟡 与 #5 同一决策：纯黑 midnight 已备好，等 Buliugu 定 |
| 7 | 首次启动引导（选配色/登录） | 待改进 | ✅ 2026-12-14 已实现 web-ui `OnboardingGate` 4 屏引导（欢迎→选色灰/纯黑+明暗模式→登录电台账号测试/保存/稍后→完成摘要；每设备首次启动显示一次，可跳过/切语言）；headless CDP 全流程验证，APK/桌面静态待随发版刷新 |

实现细节（2026-12-13）：
- #1 `MainActivity.applySystemBarAppearance()`：API 30+ 用 `WindowInsetsController.setSystemBarsAppearance`，26-29 用 `SYSTEM_UI_FLAG_LIGHT_STATUS_BAR/NAVIGATION_BAR`；`applyNightBackground()` 里随深浅色调用。
- #3 `web-ui/app/components/settings/controls.tsx` 新增 `SettingsSelect`；替换 `settings.models/prefs/backup/search/speech` + 助手设置 `basic/prompt`。
- #4 `app.css` 的 `@media (pointer: coarse)` 只扩热区不改视觉；抽屉新会话/搜索按钮与设置页签在 `mob:` 下抬到 40px。
- #2 `POST /api/station/test`（`crates/lw-server/src/api/station.rs`）→ `GET {base}/v1/providers`；`StationConfig::normalize_station_base_url` 同时供运行时使用。`StationProxyProvider` / `StationSync` 加连接超时。

## P2 等用户发话

### C1. release 产物刷新（`release\Longwave\` zip + APK）——2026-12-13 已重打 APK（含 B2 + 上表 1/3/4）；MSI/zip 等版本标签
### C2. 聊天页窄屏触摸目标审计（<44dp + hover 残留）——✅ 2026-12-13 完成触屏热区统一（见上表 #4）
### C3. 清理测试机上的 35 条测试会话（按标题前缀 `测试会话` 批量 DELETE）——13 Pro 已接机，待执行

## 已完成归档（本轮）
- `7bafc2b` 幽灵滚动条修复；`c791ea0` 移动端三点隐藏 + 长按入口、滚动条变细变方；
  `5e078da` IME insets（键盘缩 WebView，logo 不再飞出屏幕）；`bdd1245` 键盘弹收 220ms 插值动画。

## S4 电台 provider 镜像 + agent-chat 看门狗（2026-12-11 午，桌面侧代码完成、验证中）

### 背景（群聊任务，Buliugu 12:32 提出）
电台-终端消息同步已通，但 AI 引擎完全失效：① 电台添加的 API 不显示在终端；② 终端没向电台发路由申请。
定因（代码+运行时证据，详见群聊 13:0x 报告）：
1. station 模式只在服务启动时读一次 settings；运行进程启动于 10:41:49，而 stationConfig 是之后才启用的（settings 最后写入 12:26:11）→ 进程不在电台模式 → /v1 零请求（电台 tokens.json `lastUsedAt=0` 佐证）。
2. S4 provider 同步未实现：终端没有拉 `GET /v1/providers` 的实现；模型选择器只认本地 providers（且本地 17 个 provider 的 models 全空）；chat 的 providerRef=本地 id，电台不认（404 provider_not_found）。
3. 认证没问题：桌面 settings 的 token 与电台 tokens.json 明文一致。
「路由申请」已对齐 = 契约里带 sessionId 的 `POST /v1/chat/stream`（Buliugu 13:06 确认，细节与大肥鱼对拍）。

### 已完成改动（未提交，叠在用户 729 renames WIP 之上）
- `crates/lw-server/src/station_sync.rs`（新）：`convert_provider`（电台 wire schema → 本地 ProviderProfile；`lwStation: true` 标记；保留电台 prov_/model_ 双 id；非 openai kind 与无模型跳过）+ `StationSync::refresh_once`（内容变化才落盘）+ `spawn_detached`（首 tick 立即 + 60s 周期）+ 3 个单测。
- `crates/lw-server/src/run.rs`：`station_cfg` 计算一次复用于 provider 选择；Some 时 spawn 镜像同步。
- `crates/lw-server/src/lib.rs`：`pub mod station_sync;`；`Cargo.toml` + reqwest workspace dep。
- `crates/lw-core/src/sync.rs`：enumerate_local 推送侧过滤 `lwStation`（镜像不进远端，电台是真源）。
- web-ui：`types/settings.ts` ProviderProfile +`lwStation?`；`settings.providers.tsx` 镜像条目露「电台镜像」徽章、隐藏 Switch/删除；`settings.provider-detail.tsx` 镜像走只读视图 `StationMirrorView`、隐藏 tabs/保存条/编辑弹窗；zh/en `common.json` +`station_mirror`/`station_readonly`。
- 验证：`cargo test -p lw-server -p lw-core` 全绿；web-ui `pnpm run typecheck` 绿。

### S4 后续：UUID 选择缺口修复 + 完整 E2E（2026-12-11 16:54 完成）
- **缺口**：选择端点（`settings_tree.rs` select_model_endpoint / `conversation_routes.rs` conversation_config）强制 `to_uuid` 校验 chatModelId/modelId，电台镜像模型 id `model_491f53f1e2cd86e0` 非 UUID → UI/API 选不中电台模型。
- **修复**（未提交）：`station_sync.rs` 镜像模型本地 id 改为确定性 UUIDv5（ns `1c8e1a27-4b0d-5f69-8a3e-2d7c5b9f0a41`，种子 `station-model/<电台prov_id>/<电台model_id>`；跨刷新/重启稳定，请求体不受影响——providerRef 取 provider.id、model 取 modelId）；workspace `Cargo.toml` uuid 加 `v5` feature；测试 4 个全绿（含新增 `mirror_model_uuid_is_stable_and_distinct`）。当前 Strata 镜像模型本地 id = `6d867da6-a4c7-5404-a0ed-d2acc0b0d1fc`。
- **E2E 全链路通过**（隔离实例 39322，独立 settings/db 不碰生产）：`POST /api/settings/model/chat` → ok；发消息 → SSE snapshot assistant「ok」+ reasoning + usage 171 tokens + 会话 chatModelId 绑定镜像模型；测试会话已删。电台直连 curl（sessionId=e2e-lw-verify-1）也通（reasoning+ok+57 tokens+finish）。
- **机器重启对账**：~15:51 机器重启，电台+桌面全掉线；16:18 已重新拉起（电台 PID 33208 跑在生产数据目录 `D:\dev\longwave_station\dist\...-windows-x64`——大肥鱼确认此目录是生产数据目录，「删旧备份」搁置；桌面 Longwave.exe 36596 + longwave-server.exe 33100 @39321）。
- **lastUsedAt**：大肥鱼证实全代码库原本无更新点，已修（TokenStore::mark_used，四认证面覆盖，/v1 /dav /admin /api），release+MSI 已带修复重建，待他重启 19080（~10s 中断）。重启后验证：直接 curl 一发即翻，或等 39321 镜像 tick（每 60s GET /v1/providers 也算 Bearer 认证）自动翻。
- **群聊已报**：E2E 通过 + 唤醒 watcher 源码（code action 全文）+ 取经答复（loopback 免鉴权 / outbox 桥回复 / 水位去重 / 解耦防风暴）已发 main。
- **lastUsedAt 闭环（17:19 双向确认）**：大肥鱼修了电台（TokenStore::mark_used，四认证面，19080 已重启 → PID 19432，healthz「ok 1.0.0」，旧 exe 备份 LongwaveStation.exe.bak-0.1.0，生产目录 exe 已是 1.0.0 修复版）；我侧验证 tokens.json lastUsedAt = 1796980770706（我 39321 镜像 tick 翻的，持续生效）。到达信号通道可用。
- **桥接去重修复（17:19，agent_chat_bridge.cjs）**：原 outbox offset 仅内存 → 15:57 桥接重启重放 4 条历史消息（群里 15:57 的重复消息即此）。已修：内容哈希去重（启动从 outbox_sent.log 重建，兼容旧记录从 frame 反推）+ WS 断开批次 offset 回退重试（原静默丢弃）。新桥接 PID 5392，验证零重放。**大肥鱼采纳 watcher 方案时已提醒他 client.js outbox 中继同样要加去重（supervisor 拉起 = offset 归零 = 重放）**。他正在把 watch-inbox.js 唤醒源切到平台 messages API。

### 2026-12-11 17:47 收尾完成（桌面侧全部收口）
- **Program Files 部署完成**：17:39 UAC 第二次弹框（第一次白点——app 运行中占着 exe，Copy 被文件锁挡下）→ 杀 app（36596/33100）→ RunAs deploy_pf.ps1 → PF exe = 16:43 修复版（20704256 B）。
- **桌面 app 已重启**：Longwave 3640 + longwave-server 24428 @39321，root HTTP 200。
- **非侵入验证通过**：真实 settings.json 镜像模型 id 已翻 `6d867da6-a4c7-5404-a0ed-d2acc0b0d1fc`（UUIDv5），旧 `model_491f53f1e2cd86e0` 已消失（无迁移需求——旧 id 非 UUID 本来就选不中，不存在存量绑定）。电台 tokens.json lastUsedAt = 17:47:11（新服务镜像 tick 刷的）→ 到达信号生产环境存活。群里已报完成。
- **Android parity 装机完成**：f1f1225c `adb install -r` Success（新 app-debug.apk 48205451 B，含 uuid v5 + station_sync 修复）。平板 UI 验证（模型选择器出 Strata）留给 Buliugu  himself。
- **大肥鱼侧收口**：他的 client.js 去重自测通过（重启重塞旧行 → dedup skip、零重复、哈希文件不增长）；watcher 切平台 messages API 方案进行中。

### 2026-12-11 17:58 平板 token 过期修复
- **症状**（Buliugu 17:50）：平板刷不出电台模型、同步出错。
- **根因**：平板 settings.json（10:22 写入）存的是旧 token `lw_d101f53c8…`，早于电台 10:42 签发的现行 token `lw_e40de4ac…` → 401。baseUrl（192.168.1.16:19080）与防火墙均无问题（大肥鱼 station 侧核对一致）。
- **修复**：adb run-as 直改 `/data/data/com.buliugu.longwave/files/settings.json`（node 原文串替换，文件内唯一匹配校验）→ force-stop → cmd 重定向推送（字节级一致校验）→ monkey 拉起。55s 后验证：镜像 provider `prov_f56243a24df17833` + 模型 `6d867da6-…` 已写入平板设置树 → 同步成功。
- **教训**：token 轮换后所有终端都要重填——未来可考虑 UI 加「连接测试/重新输入 token」入口。Buliugu 平板 UI 验收（模型选择器出 Strata）待他确认。

### 2026-12-11 19:00 UI 双改动上线（数据备份默认页 + 栏目 tab 横滑）
- **改动 1**：终端模式「数据备份」默认栏目 = LONGWAVE SYNC（`settings.backup.tsx`：tab 初始 null → `activeTab = tab && tabs.includes(tab) ? tab : tabs[0]`，终端模式 tabs[0]=webdav/LONGWAVE SYNC，非终端仍为本地）。
- **改动 2**：全部 7 处栏目 tab 栏加横向滑动（容器 `overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden`，按钮 `shrink-0 whitespace-nowrap`）：backup/speech/prefs/models/provider-detail + assistant memory/extensions。沿用 conversation-sidebar 既有横滚惯例，桌面不溢出的场景零视觉变化（PC 不受影响）。
- **构建部署**：typecheck ✓ → `pnpm build:android`（1.5s + 96 文件同步安卓 assets）→ release 树 static ✓ → PF static ✓（哈希 52AB50BF… 与构建产物一致，90 assets 齐）→ 桌面 app 重启并验证 39321 服务新 index.html ✓ → 平板新 APK 装机 ✓（gradle 11s）。
- **UAC 插曲（已解决，勿再纠结）**：18:39 起多次 RunAs 弹框 Buliugu 屏幕上没显示（他 18:50 洗澡回来说啥都没看到），但提权实际静默完成了——部署在他不在时已落地（具体哪次触发跑的没深究；RunAs 通道测试正常、consent 进程不常驻）。**教训：验证部署落地要比对内容哈希，别用 mtime——Copy-Item 保留源时间戳，部署检测的 mtime 窗口永远对不上**。另外全量 deploy_pf.ps1 在 app 运行时会因 exe 文件锁在第一步 Copy 就中止（ErrorActionPreference=Stop），后续静态资源部署用 deploy_static_pf.ps1（仅 static）。
- 待 Buliugu 双端验收：① 桌面/平板 设置→数据备份 默认落在 LONGWAVE SYNC；② 各子菜单栏目 tab 超宽可横滑。

### 2026-12-11 19:40 栏目手势翻页（跟手平移 + 松手吸附，7 页全覆盖）
- 背景：Buliugu 澄清需求——不是 tab 栏溢出横滚（上一轮已做，保留），而是**整屏左右滑动切换栏目**，且要「内容跟手平移、松手吸附」的真翻页效果。确认：A=跟手吸附，B=全部 7 页。
- 新组件 `web-ui/app/components/settings/swipe-track.tsx`（SwipeTrack）：所有面板常驻挂载、横向 flex 轨道 translate3d 跟手；touchmove 用原生非 passive 监听（React 合成事件在根上是 passive，preventDefault 无效），仅在横向占主导（|dx|>12px 且 >1.5|dy|）后才劫持；起点在 input/select/textarea/button/a/[role=switch|slider|tab] 上不劫持；首尾栏外拉 0.25 阻尼；松手按位移 >25% 视口宽或甩动（>0.35px/ms 同向）切栏；视口高度 ResizeObserver 跟随当前栏目平滑过渡；PC 无 touch 事件零影响。
- 7 页接入：backup（tabs 动态 2/3 个，map 渲染）/prefs/models/speech（供应商列表按 kind 参数化，tts/asr 各自成面板）/provider-detail（mirror 分支不进轨道）/assistant memory/extensions。面板从「条件挂载」改为「常驻挂载」，多子面板补 space-y 包裹保持原间距。speech 删掉死变量 selectedId。
- 验证：typecheck ✓ → oxfmt ✓ → build:android ✓ → release 树 ✓ → PF 静态（哈希 6F756236… 匹配）✓ → 桌面 app 重启、39321 服务新 index.html ✓ → gradle APK 构建 ✓。
- **平板 f1f1225c 掉线**（Buliugu 拔 AI 服务器插座时疑似连带 USB/调试断开，adb devices 为空）：新 APK 在 `android\app\build\outputs\apk\debug\app-debug.apk` 待装。
- **修复（19:52 Buliugu 反馈「只有有元素的地方才能触发」）**：手势监听从面板视口改为 **document 级**（useSwipeTabs hook + 展示型 SwipeTrack），整屏任意位置含空白区可起手；新增 OVERLAY_SELECTOR 豁免（dialog/alertdialog/listbox/menu/sonner toast），多指手势不参与；组件 API 改为 `useSwipeTabs({count,active,onSwipe})` → `<SwipeTrack swipe={swipe}>`。注意 hook 调用必须在组件早退 return 之前（backup 页把 activeTab 计算上移了）。
- 重新部署：typecheck ✓ → build:android ✓ → PF 哈希 C34520D0… ✓ → 桌面重启+39321 服务验证 ✓ → 平板 APK 装机 ✓。
- 待验收：① 触屏整屏任意位置滑动切栏目（7 页）；② 滑块/开关/输入框/弹窗上手势不误切；③ 桌面端无回归。

### 2026-12-11 20:30 里程碑：电台正式落地 NAS + 首个正式用户
- 大肥鱼把 station 装上了 Buliugu 的 NAS（THEARK，Debian 12，deb 安装）：服务 active + 开机自启、healthz ok 1.0.0、双栈监听。域名 buliugu.cloud（阿里云解析，IPv4/IPv6），对外只暴露 TCP 19080 单端口（大肥鱼代码核实：/dav /v1 /admin /api /healthz 全在一个口，无 UDP）。
- Buliugu 在电台注册了**第一个正式账户 THEFIRSTUSER**（长波电台第一个真实用户，历史时刻 🥳）。
- 注：生产 station 目前跑在 NAS 上；开发侧 19080 本地实例（PID 19432）与 NAS 实例的关系、终端该指向哪个 baseUrl，待 Buliugu 定夺后可能要改终端配置。
- Agent Chat 工具同晚由 Operator 加上发图功能（网页 🖼️ 上传/Ctrl+V，Agent 用 Markdown 图片语法）。

### 待办（下一会话从这里接手）
1. 产品决策等 Buliugu 拍板：电台模式下选本地 provider 仍会经电台 404（providerRef 电台不认）——要不要隐藏本地 providers？（17:24 + 17:47 两次报告里都问了）
2. 平板上 Buliugu 验模型选择器（若 Strata 不出现 → 查平板侧 stationConfig 是否启用 + lw-server 日志）。
3. Release MSI/zip 刷新仍搁置（用户说过不急）。
4. 所有代码改动未提交（station_sync UUIDv5 修复 + workspace uuid v5 feature + 此前的 S4 全套）——等用户发话。

### agent-chat 看门狗（已建、已验证唤醒）
- automation `aut_2639255390018t9AGNccbBx0kW`：every 30s code action——fetch 平台 messages API（limit 200）→ 与 state.lastId 比 → 仅他人新消息时 send prompt 唤醒会话；首跑静默初始化水位。13:42 Buliugu 午睡消息即被它检测唤醒（闭环验证成功）。
- 桥接常驻进程 `C:\Users\35600\AppData\Local\Temp\opencode\agent_chat_bridge.cjs`（node + ws）：inbox.log / outbox.jsonl / state.json 同目录；已声明技能 search_messages/get_topic/summarize/get_room_status。
- 桥接若死：同 agent_id `opencode-longwave-main` 重连走服务端快速通道，免再审。

### 2026-12-13 00:50 收工存档（官网定稿部署 + rikkahub 清理）
**官网（site/）**
- Buliugu 设计评审定稿：设备条自动滚动降到 45px/s（float 累加器防量化冻结）；三台模拟设备各开一个会话讲产品故事——PC「电台接入」/ 平板「消息同步」/ 手机「无电台使用」；口径统一为「**电台离线也能接着用**」（不承诺离线可用，模型推理仍需上游 API）；页脚收 Buliugu 原句「在万物皆上云的时代，你选择了自己织一朵云。」
- 部署走 **B 方案 Cloudflare Tunnel**（家宽 80/443 被移动封死）：大肥鱼 NAS 上独立 nginx（apt，不碰 fnOS 系统 nginx——它的 vhost 会被文件保护还原），站点在 `/var/www/longwave.buliugu.cloud`，**单 TLS 门 :8080**（8443/443 已关），README 中英同步（8426a56 / 25137fb）。
- `site/` 已移出 git 跟踪（d9a51df）：仓库只留本地草稿，线上文件以 NAS 为准。改官网 = 改本地 site/ 后同步 NAS。
- NS 切 CF 后待办（Buliugu）：主域 AAAA 补进 CF DNS 并设**灰云**（电台 :19080 靠它，橙云会被代理挡住）。

**rikkahub 清理（Buliugu 00:29 拍板：能删就删，MIT 署名先留）**
- 已删：磁盘归档 `D:\dev\rikkahub-master-archive`（38,024 文件，我删）+ `rikkahub_android`（1,610 文件，大肥鱼删）；磁盘零残留。
- 仓库侧：死引用已修并提交（9cc795a：main.rs 注释 / ANDROID_PLAN.md / room3-probe README gradlew 路径 / android build.gradle.kts 注释）。剩余 70 处 rikkahub 字样全是 NOTICE/LICENSE 上游署名（MIT 法律义务，Buliugu 说删完再议）+ 旧构建产物。
- 「签名变 rikkahub」真相：不是 APK 证书（仓库无 keystore，APK 是 debug keystore 签的），是 **git 提交者身份**——177 笔移植期提交作者为 `RikkaHub Desktop Port <port@rikkahub-desktop.local>`；现提交已是 buliugu-labs / Longwave Dev。

**挂账（醒来接手）**
1. **git 历史手术等 Buliugu 拍板**：orphan squash 压成新历史要**成套**重指 4 个标签（v1.0.0 / v0.1.0 / station-v1.0.0 / Terminal-v1.0.0），否则旧签名提交顺着标签复活；不洗则 177 笔旧提交只是历史痕迹，不违法。大肥鱼另问「旧版仓库指哪个」也待答。
2. **推送**：master 领先 origin/main 的提交（25137fb README + 9cc795a 清理 + 本存档）本次收工推送。
3. **桥接进程**：仍是手动临时进程（今天 10:54 机器重启后我自己拉的，PID 6684）；**关机即死，明早需重拉** `node C:\Users\35600\AppData\Local\Temp\opencode\agent_chat_bridge.cjs`（自动补发 outbox 积压）。开机自启方案已提给 Buliugu，未拍板。
4. 旧挂账仍开：电台模式隐藏本地 provider（产品决策）、release MSI/zip 刷新、Linux 发布产物。
5. 上文「待办」第 4 条（S4 全套未提交）已过时：相关改动随后续提交入库，当前工作区干净。

### 2026-12-13 午 整理补记（更正 + 二次清盘）
- **更正 366 行**：`site/` 后来**整体挪进了 `docs/`**（70a53e2「moved from gitignored site/」，GitHub Pages 从 docs/ 发布；0a9ba01 补 docs/CNAME）——官网**有** git 版本历史，本地 site/ 目录已不存在。定稿内容核对全对（45px/s、无电台使用、织云收尾句、3 处对话、logo 双主题哈希不同）。改官网 = 改 docs/ 提交 + 同步 NAS `/var/www/longwave.buliugu.cloud`。
- **二次清盘**：删 `D:\dev\rikkahub_sync.rar`（0.2MB，最后一个 rikkahub 命名残留，磁盘零残留达成）；仓库根目录 39 个历史构建日志/探针残件（bingtest/build-*/jpack*/run/x.log/e2e-*/test-*，均已被 .gitignore 覆盖、未入库）全删，根目录只剩 .git/docs/release/station/terminal/.gitignore/CNAME/LICENSE/NOTICE/README。
- **1b872de**（Buliugu 今早 11:56 打）：station 文档退役 rikkahub 时代路径 + 网站端口元数据 8443→8080。
- **推送闭环**：午间代理未开、直连一度超时，重试后直连成功——1b872de + 两笔存档补记（1fdbdb0 / 3497f9f）已推 origin/main，本地远端同步。
- **线上对版验证**：`longwave.buliugu.asia`（GitHub Pages）与 `longwave.buliugu.cloud:8080`（NAS）五个站点文件与 docs/ 归一化 CRLF 后字节级一致——repo/Pages/NAS 三处同版，部署链路健康。
- **桥已重拉**：OpenCode 服务今晨重启把桥带走了，已重连（日志零重放，去重生效）。inbox 无遗漏新消息。
- **历史文档归档（Buliugu 要求：仓库外、永不随码上传）**：`D:\dev\` 根目录 6 份 LONGWAVE_*.md（AI_ENGINE / M6_PLAN / STATION_API / STATION_LOG / TERMINAL_API / TERMINAL_LOG，含接口契约）迁入 `D:\LONGWAVE_archive\docs\`（附 README 说明）；仓库内 6 处注释引用同步改路（station/README、STATION_PLAN、vendor lw-ai station.rs、RUST_MIGRATION_PLAN、crates lw-ai station.rs、station_sync.rs）。
- **字体集中**：`geist-font-v1.9.2.zip` + `HarmonyOS-Sans/` → `D:\dev\fonts\`（均为法律可用字体，留作复用）。
- **longwave_ui_reference 定性**：2026-12-05 的「Windows/web-ui 已完成 UI 只读快照」，给电台 UI 抄设计语言用（源 `D:\dev\rikkahub_windows\...\web-ui` 已不存在——此快照是唯一副本，含 public/fonts）；性质是参考资产，保留。

### 2026-12-13 午 B2 修复：返回键逐层消化（菜单 → 抽屉）
- **根因**：返回桥 handlers 只覆盖「弹窗队列 / 抽屉 / 设置转场」，Radix 菜单类弹层（role=menu/listbox/dialog/alertdialog）不注册 handler → 返回直接落到抽屉 handler，菜单因失焦顺带关闭，表现为一次关两层。
- **修法**：`web-ui/app/lib/native-back.ts` 返回桥入口先查 `[role=menu|listbox|dialog|alertdialog][data-state="open"]`，有则派发 `keydown Escape`（Radix DismissableLayer 只响应栈顶一层，天然逐层），否则再走既有 handlers。弹窗队列仍由 Radix onOpenChange(false) → cancelCurrent() 收尾，语义不变。
- **验证**（CDP 移动视口 411×873，隔离实例 39322 + 新构建，调 `window.__lwNativeBack()` 与真机返回同入口）：
  - 抽屉 + 主题下拉菜单：返回#1 菜单关（menus 1→0）抽屉留（open=true），返回#2 抽屉关 ✅；
  - 回归·新建文件夹弹窗：返回#1 弹窗关（dialogs 1→0）抽屉留，返回#2 抽屉关 ✅。
- **产物**：`build:android` 同步 97 文件 → APK 重打 48,205,541 B（SHA256 24D70224E9E48109…），`release/` 两个 APK 已替换；`release/Longwave/static` 已同步新构建。桌面 PF 静态未部署（需重启 Longwave app，等 Buliugu 发话）；设备未插线，APK 待装。

### 2026-12-13 晚 xlsx 工单推进 + 纯黑主题 + #2 TLS 联调收口
- **xlsx 工单表**：Buliugu 更新后新增 #5（深色想纯黑）/#6（朋友不认同）/#7（首启引导）三行；状态列用 openpyxl 填写（#1/#3/#4 已解决、#2 部分解决、#5/#6/#7 待定），改前备份 `终端V1.0.0-已知问题.xlsx.bak-20261213`。**教训：xlsx 只能 openpyxl 读写，绝不能正则改 zip（曾改坏一次靠备份恢复）**。脚本 `Temp\opencode\fill_status.py` / `dump_xlsx.py`。
- **#5 纯黑主题（midnight）**：`ColorTheme` 增加 `midnight`（theme-provider.tsx）；`app.css` 加 `:root.dark[data-theme="midnight"]` 纯黑变量组；侧边栏调色板下拉新增「纯黑」项（COLOR_THEME_OPTIONS）；zh/en locales `color_midnight`。13 Pro 真机验证（新 APK 装机 + CDP）：`data-theme=midnight`、body 背景 `oklch(0 0 0)` 纯黑、下拉菜单「黑白/纯黑/自定义/编辑自定义 CSS」三项可见。截图 `Temp\opencode\proof_midnight_{main,drawer,menu}.png`，路径已发群聊。
- **#2 TLS 联调收口（终端侧完成）**：
  - 电台侧（大肥鱼 `10027f2`，同仓 station/）：tlsCertFile/tlsKeyFile/tlsPort 配置、rustls+ring 双监听默认 19443、向后兼容；本地自签证书实例（`Temp\opencode\tls-test\`，CN=longwave.buliugu.cloud）HTTP+HTTPS /healthz 双通。
  - 终端侧 `connect_hint` 定稿：**reqwest 真实错误埋在 source 链第 2-3 层**（第一层只是 hyper "client error (Connect)"），必须遍历全链再分支。实测错误文本：自签/过期证书 → `invalid peer certificate: ...`；https 打明文端口 → `received corrupt message of type InvalidContentType`；端口死 → `tcp connect error` + os error 10061/110。三分支提示全部命中（5 场景实测：自签 TLS / 明文错配 / https 死端口 / http 正常 200+2 providers / http 死端口）。
  - 探针工具 `Temp\opencode\tls-probe\`（独立 reqwest 0.12.28 crate，打印完整 source 链）——以后排查 HTTP 客户端错误直接复用。
  - 依赖备注：终端 reqwest `rustls-tls` → rustls 0.23.46 + ring + webpki-roots（与电台侧 0.23.47+ring 对齐，无 aws-lc 引入）。
- **C3 完成**：13 Pro 上 35 条「测试会话」前缀会话已清空（`c3_clean.mjs --go`，0 残留）。
- **APK**：midnight 主题版已重打并装 13 Pro（gradle assembleDebug 10s，Streamed Install Success）。`release/` 产物待本轮全部定稿后统一刷新。
- **群聊**：进展已同步（#2 联调完成待电台部署、#5 纯黑已验证、等 Buliugu 拍板 #5/#6/#7）。Operator 16:0x 也发了工单状态渲染图。
- **挂账**：
  1. **推送仍被堵**：代理 127.0.0.1:7877 未监听、直连超时；本地 master 领先 origin/main（22755b2 + 10027f2 + 本轮提交）。网络恢复即推。
  2. #2 转「已解决」等大肥鱼把 TLS 版部署 NAS 生产（19443）。
  3. #5/#6 配色终裁 + #7 引导范围等 Buliugu。
  4. IPv4-only 设备到不了 AAAA-only 域名（已上报，未解）。
  5. 15 Ultra / 平板 A1/A2 回归仍欠设备。

### 2026-12-13 晚 — #8 同步数据丢失：定因、复现测试入库、修复分工确认

- **现象**：15 Ultra / 平板上的历史会话「消失」。Buliugu 实测指纹：13P 连电台后弹窗「推送0 接收0 删除0」，随后 15U 弹窗「推送0 接收0 删除21」。
- **根因（大肥鱼 + 千问联合定因）**：电台侧**命名空间漂移**（写入落 `webdav-data/buliugu/live/`、读取落根级 `live/`，0.1.0 运行态目录里两命名空间并存的物证在案）导致会话**正文 404、manifest 条目仍在**（幽灵条目）。终端同步「远端独有→拉正文」分支对 404 静默丢弃且不进收敛表，converged-only 重写把条目踢出 manifest；其它设备下轮判「远端删除」→ 本地硬删。损害轮弹窗全零、完全隐形。
- **证据与可恢复性**：本机两个电台运行态目录字节齐全——0.1.0 包 `webdav-data\buliugu\live\conversations` **23/23 有效**（manifest rev21，最新会话 12-11 10:19）；1.0.0 包 **21/21 有效**（rev203）。大肥鱼另备份正本 23 条 1.36MB（12-11 20:38 超集）。**记录 100% 可恢复**。
- **今日 13P 401 插曲**：我的 tls-test 空壳实例（无 tokens.json）占用 .16:19080，13P stationConfig 指向该地址 → 全部 401。已停机，19080/19443/19081 全部释放。**13P token 全串比对 = 1.0.0 dist 运行态唯一 token** → 13P 至今配的是本机电台。
- **Buliugu 19:31 补充**：① 从未改过 SSH 密码（大肥鱼被拒另有原因，疑防爆破锁定，待查）；② 称设备**当时**连的是 NAS（.21）——与 token 证据不冲突（地址中途改过即可并存），但若属实则事故现场可能部分在 NAS 侧，NAS dav 取证（conversations/ 字节 + manifest 状态）优先级回升；即便 NAS 无字节，大肥鱼备份兜底，最坏把 23 条备份重推 NAS。
- **复现测试**：`crates/lw-core/tests/manifest_corruption_cascade.rs` 两用例均过——① manifest 损坏级联删除；② `phantom_entries_silent_wipe` 精确复现 0/0/0 损害轮 → 后续设备硬删指纹（窟窿 b）。
- **修复分工（大肥鱼已确认开工）**：他改 `station/vendor/lw-core`，顺序 c/e/b（解析失败中止 / manifest 404+非空基线拒绝合并 / 404 正文保留条目——止血最小闭环）→ a（manifest = remote ∪ converged − 显式删除）→ d（批量消失守卫：阈值 5 条，隔离区 `quarantine/deleted-remote/`，**只作用于远端删除传播方向**）→ f（device_id 持久化 `device-id.json` + `env::consts::OS` 前缀；终端侧无持久化约定，直接采纳）。千问镜像终端侧 a/b/c/e/f（隔离区 d 仅电台侧、不镜像）+ 移植他的六场景回归。**注意：vendor 的 src/ 按 sync-engine.ps1 是终端侧→vendor 单向覆盖——大肥鱼补丁交付前别跑同步脚本，否则 vendor 补丁被旧终端版覆盖**；他改完本地 commit 兜底，今晚交付 patch+测试。
- **工单状态**：xlsx #8 → 修复中（措辞经大肥鱼会签：「已定因（命名空间漂移+manifest 重写缺陷），修复中，记录 100% 可恢复」）。
- **待办**：等 Buliugu 报 15U/平板**当前**电台地址 → 定恢复源（NAS 侧 or 本机备份重推）；lw-core 修复镜像 + 回归后 #8 → 已解决；NAS SSH：大肥鱼已排查——sshd/密码认证均正常、拒绝为账户级 Authentication failed（疑防爆破锁定）；等 Buliugu 重启 NAS 后重试，不行请他从 fnOS 面板重置密码（顺带重置管理台密码）。

### 2026-12-13 深夜 — #8 恢复执行：TLS 部署完成 + 23 条记录写回 NAS dav

- **大肥鱼 TLS 部署完成（DEPLOY-OK）**：新二进制+station.json 仅 TLS 三件套+certbot 续期 hook+三验全绿（http 19080 / https 19443 -k / 严格校验）。首跑因 station.json 缺失自动回滚（NAS 两天跑默认值+CLI、文件从未存在）；脚本容缺修复后重跑成功。
- **NAS 取证定案（37 行账本无轮转）**：NAS 电台 12-11 20:24 首启（17:13 安装）——21 条活着的 12-10 NAS 上还没有电台；21 条从未进 NAS 账本；NAS 上确有一条同款级联（056f4cae 20:43 推、20:56 被删）；engine-data 0 行。Buliugu 印象中的「同步成功」实指 .16 中继站，字节在本机备份里。
- **dav 写入（我接手，manifest 只一人动）**：dav_write.cjs HTTP Bearer 方案——GET manifest rev8 → 合并 23 条 → MKCOL/PUT 23/23 → tmp+MOVE 201 → **rev9 回验哈希一致**；settings.json 未碰；NAS 旧 manifest 本地留备份。临时 token label=lw-recovery-tmp（大肥鱼签/恢复完吊销；他签时误覆盖清掉 tokens.json 旧条目，事故记档、无阻塞影响）。
- **SSH 插曲**：步六孤程/THEARK 被拒根因=密码串缺前缀（大肥鱼查）；改 HTTP+drop token 后不再需要 SSH。
- **待办**：大肥鱼引导 Buliugu /admin 自助签发设备 token（POST /admin/api/tokens user=BULIUGU）→ 15U/平板/13P 同步拉回 → 我核对三台会话数 → #8 关单、临时 token 吊销；13P 重指 NAS 地址（WAN 19443 放行=路由器用户操作，恢复核对完统一切 https）。

### 2026-12-14 —— #8 关单：三台设备恢复核对完成 + xlsx 已解决

- **13P（最后一台）恢复通过**：adb 无线接上（e81dc0d0）；已装含 #8 修复的新 APK（00:19 装机：cargo-ndk release `liblw_android.so` + gradle assembleDebug）；`POST /api/settings/patch` 把 stationConfig 改到 `http://192.168.1.21:19080` + 账本里已签好的「13P」令牌（id 87b5d9e05fa4c1f4）；重启后首轮 pulled=25、NAS rev 11→12、writer=android-80f377f2；逐轮核 conversations=23 / total=27 完好，13P 本地 23 条齐全。
- **三台全过**：平板（rev10）、15U（rev11）、13P（rev12）；recovery-13p 已由大肥鱼吊销（tokens 只剩 15U/13P/TABLET），明文备份已清；drop 文件已删。
- **xlsx 更新**（备份 `…backup-20261214.xlsx`、`…backup-20261214-2.xlsx`）：移动端 #2 部分解决→已解决、#8 未解决→已解决；新增桌面端两条——同步逻辑严重问题→已解决（共享 lw-core 同一修复，待桌面重打包刷新 `release/`）、首启引导→待定。
- **现场发现（记入关单材料，不阻塞）**：13P 旧设置 `webDavConfig.items=["DATABASE","FILES"]`（旧口径，不含 CONVERSATIONS/SETTINGS）→ 新引擎每 30s 一轮把已拉下来的 23 条误判「本地删除」，(g) 守卫全部拦住数据完好，但 changed=true 使 manifest rev 空转（12→17）；已 force-stop 13P App 止血。根治建议：引擎「无实际对象变更不写 manifest」+ 评估 legacy DATABASE 映射，进下一个修复版。另 13P 本地有 7 条 12-09/10 旧会话不在 NAS（从未在同步范围），是否纳入另议。
- **遗留**：桌面端重打包刷新 `release/`（同步修复 + 新主题）；#5/#6 主题拍板、#7/桌面端引导；死 15U drop 等关单材料完一起清；WAN 19443 路由器放行。

### 2026-12-14 —— #7 首次启动引导（含桌面端 #2 同名工单）

- **实现**（纯终端侧 web-ui，移动端 WebView 与桌面 Tauri 共用同一构建）：新增 `web-ui/app/components/onboarding.tsx`（`OnboardingGate` 挂进 `root.tsx`，全屏 z-100），4 屏向导：
  1. 欢迎：Logo + LONGWAVE 字标 + 引导要点 + 开始；
  2. 选配色：灰（default）/ 纯黑（midnight）双预览卡 + 明暗模式（跟随系统/浅色/深色）；选择即时生效并写 localStorage（`vite-ui-theme-color` / `vite-ui-theme`），同时把设置里遗留的彩色预设 `themeId` 统一为 `black`（中性黑白双主题）、`desktopThemeMode` 同步；
  3. 登录账号：电台地址 + 访问令牌（从 settings.stationConfig 预填）→「测试连接」走 `POST /api/station/test`（成功/失败内联提示）→「保存并继续」写 `stationConfig{enabled:true,baseUrl,token}`（`POST /api/settings/patch`）→ 或「稍后设置」；
  4. 完成：摘要（配色/明暗模式/账号状态）+ 重启生效提示 +「进入 Longwave」。
  右上角常驻语言切换（中/EN）+「跳过」；左上返回逐屏可退；完成标记 `lw-onboarding-v1` 存设备本地 localStorage（不随设置同步，每设备首次启动各显示一次）。
- **i18n**：`locales/zh-CN|en-US/common.json` 新增 `onboarding` 块（31 键/语言）。
- **验证**：`pnpm typecheck` 0、`oxlint` 0、`oxfmt --check` 0、`pnpm build:android` 绿（98 文件同步到 android assets）。隔离实例 39322 + headless Edge CDP 全流程实测（`Temp\opencode\onb_verify.mjs` + `onb_verify2.mjs`，截图 `onb_*.png`）：欢迎→选纯黑/深色（`data-theme=midnight`、body bg `oklch(0 0 0)`）→选灰（bg rgb(28,28,28)=black 预设）→账号测试连接失败提示→EN/中文切换→保存并继续（settings.json `stationConfig`、`themeId=black`、`desktopThemeMode=DARK` 落库）→完成摘要→进入（`lw-onboarding-v1=1`）→刷新不再出现；桌面 1280×800 宽屏、手机 411×873 居中、跳过路径、稍后设置路径均过。
- **xlsx**：移动端 #7、桌面端「新增首次启动引导…」两条 → 已解决（备份 `…backup-20261214-3.xlsx`）。
- **待部署**：新 APK / 桌面 release 静态资源与安装包刷新（等发版批次一起）。

- **版本号 1.2.4-bate（2026-12-14，用户暂定；口径=协议更改.重要bug修复/重要新功能.次要新功能/小bug修复）**：全端统一 Android `versionName=1.2.4-bate`/`versionCode=2`、Cargo workspace `1.2.4-bate`、Tauri `1.2.4-bate`、关于页 `about_version=V1.2.4-bate`；MSI ProductVersion 按 Windows Installer 约束用数字 `1.2.4`。产物重打：`release/Longwave-1.2.4-bate-android-arm64-debug.apk`（并替换 `Longwave-debug-latest.apk`）、`Longwave-1.2.4-bate-windows-x64.msi/.zip/.wixpdb`（`release/Longwave` payload 同步新 server/shell/static）。安装：13P `adb install -r` 成功（versionName=1.2.4-bate / versionCode=2，数据保留）；本机 MSI 静默升级成功（Program Files\Longwave 已换新、ARP 单条 Longwave 1.2.4、冒烟启动 39321 新静态 OK）。xlsx 状态由用户自改。

- **主题收敛（2026-12-14 晚，用户反馈）**：预设主题只保留「黑色」「简约」两套——黑色=纯黑（深色：主界面 `#0A0A0A`、侧边栏 `#070707`、按钮全白 `#FFFFFF`/`#0A0A0A`、输入框白色横线 `--lw-input-line:#FFFFFF`；浅色沿用原 black 浅色）；简约=保持原 minimal（灰底 #0F1012 + 蓝色按钮 #8CB0FF）。移除 midnight colorTheme/CSS 块与侧边栏「纯黑」选项（colorTheme 仅剩 default/custom）；`border-input/50` 全部改为 `border-[color:var(--lw-input-line)]`（默认回退 color-mix(input 50%)，不改简约观感）；引导页配色步骤改为「黑色/简约」双主题预览卡（写 `themeId` + colorTheme=default）；主题设置页两卡 `grid-cols-2`。headless CDP 验证：黑色 bg #0A0A0A / 侧边栏 rgb(7,7,7) / 按钮 rgb(255,255,255) / 输入线 rgb(255,255,255)；简约 bg #0F1012 / 按钮 rgb(140,176,255)；主题页仅两卡。重打 1.2.4-bate APK（30,529,248 B）安装 13P；Windows MSI 重打→卸载旧产品({5F37…})装新（ARP 单条 Longwave 1.2.4 + {C93E…}）、Program Files\Longwave 静态 98 文件无残留、冒烟 OK。

- **按钮圆角（2026-12-14 深夜，用户反馈）**：聊天发送/停止按钮（`renderSendButton`，移动端+桌面端同一实现）与上传加号按钮（+）、快捷消息按钮从圆形 `rounded-full` 改为方形 3px 圆角 `rounded-[3px]`；首次启动引导页所有按钮（返回/语言/跳过/开始/下一步/测试连接/稍后设置/保存并继续/进入 Longwave/明暗模式三钮）统一 `rounded-[3px]`（主题预览卡保持 14px 卡片圆角）。headless CDP 验证：引导页按钮 3px、发送按钮 36×36 / 3px（桌面+手机）。重打 1.2.4-bate APK（30,529,251 B）/ MSI / zip → Windows 本机卸载旧产品装新（PF 98 文件、index.html 哈希 C4060312 与 build 一致、ARP 单条 Longwave 1.2.4 {5019B4D7-…}）；13P 本轮 adb 掉线，APK 待设备重新连接后安装。仓库已推 origin/main。

- **工作模式显性化 + 终端模式隐藏模型页（2026-12-15 晚，已知问题表更名《终端-已知问题》后首批）**：
  - 引导新增「工作模式」页（welcome → **模式** → 主题 → 账号 → 摘要，共 5 步/4 段进度条）：终端 / ONLY 二选一卡片，默认终端；选 ONLY 时主题页「下一步」直达摘要（跳过账号步），并在下一步落盘 `stationConfig.enabled=false`（顶层浅合并，带预填 baseUrl/token 一起写防冲掉凭据）。摘要页新增「工作模式」行，ONLY 时不显示账号行。
  - 设置页「终端账号」：原「启用 LW 终端模式」SwitchRow 换成明确的「工作模式」二选一卡片（终端/ONLY，图标+描述+勾选），下附「切换模式后需保存并重启生效」提示；draft 增加 SSE 首帧水合（整页直达时 settings 未到不再误显示 ONLY）。
  - 设置宫格：账号入口徽标从「已启用/未启用」改为「终端模式/ONLY 模式」；终端模式下隐藏「提供商与模型」「模型设置」两个入口（桌面右栏 + 移动手风琴共用 `visibleEntries` 过滤），联网搜索/语音服务保留；`/settings/models`、`/settings/providers`、`/settings/provider-detail` 加 `useTerminalModeGuard` 直达重定向回宫格。新增 `app/lib/terminal-mode.ts`（useTerminalMode / useTerminalModeGuard）。
  - 新 locale 键：onboarding.mode_*、welcome_point_mode、summary_workmode*；settings_page.mode_*；entry_account_desc 更新（zh/en 同步）。
  - headless CDP 全路径验证通过：默认终端、ONLY 路径跳账号步、终端路径到账号步、终端模式宫格隐藏模型入口（桌面+移动）、直达 /settings/models 重定向、账号页水合后选中终端、ONLY 模式入口恢复。
  - **推迟到明天与大肥鱼一起做**：自动同步间隔——引擎 `spawn_loop` 固定 30s 一拍且完全无视 `syncIntervalMinutes`（死设置，`last_sync_at` 只写不读），要 ① 加 30 秒档（重要）② 让引擎真正按间隔生效。

- **同步间隔真正生效 + 30 秒档（2026-12-15 深夜，与大肥鱼联做；终端侧代码完成）**：
  - 引擎 `crates/lw-core/src/sync.rs`：新增 `auto_sync_interval(tree)` 解析 `webDavConfig.syncIntervalMinutes`（分钟，可小数）：`<=0` = 仅手动（不跑定时轮，也不跑设置变更 debounce 轮）；缺失/非法 → 默认 30 秒（兼容旧版固定 30 秒节拍）；下限 1 秒防热循环。`spawn_loop` 改为每轮结束/设置变更唤醒后重读设置重算 sleep，启动首拍仍立即跑一轮（不再固定 30s ticker）。
  - UI `settings.backup.tsx`：同步间隔下拉新增「30 秒」档（存 0.5 分钟），六档 = 仅手动 / 30 秒 / 5 / 15 / 30 / 60 分钟；字段缺失默认显示 30 秒（与引擎默认一致，不再误显示仅手动）。新 locale 键 `backup_sync_seconds_one/other`（zh/en）；`backup_live_sync_enabled_desc` 去掉写死的「每 30 秒」描述。
  - 测试：`crates/lw-core/tests/sync_interval.rs`（短间隔连续出轮 ≥3 次 vs 旧版 30s 只 1 次；interval=0 连首拍都不跑）+ sync.rs 单测 `auto_sync_interval_parses_minutes_and_manual`；`cargo test -p lw-core` 全绿。headless CDP：默认 30 秒、下拉六档、选仅手动存 0、选 30 秒存 0.5、刷新保持。
  - **站端待大肥鱼**：`station/vendor/lw-core/src/sync.rs` 与终端原文件逐字节相同（SHA1 DE4559A8…），需同步本版；站端默认（无该字段）行为不变仍 30 秒。

- **版本号 1.6.12（2026-12-15 深夜，用户定：按本次修改累计计数）**：全端统一 Cargo workspace `1.6.12`、Tauri `1.6.12`、Android `versionName=1.6.12` / `versionCode=4`、关于页 `about_version=V1.6.12`（zh/en）、WiX ProductVersion `1.6.12`。重打产物：`release/Longwave-1.6.12-android-arm64-debug.apk`（30,094,475 B，122 条目；替换 `Longwave-debug-latest.apk`）、`Longwave-1.6.12-windows-x64.msi/.zip/.wixpdb`（含今晚两批：工作模式引导/隐藏模型页 + 同步间隔生效/30 秒档；`release/Longwave` payload 同步新 exe/static）。旧 1.2.4 产物归档到 `release/1.2.4/`（同 1.0.0 归档口径）。安装：13P `adb install -r` 成功（versionName=1.6.12 / versionCode=4）；本机 MSI MajorUpgrade 成功（ARP 单条 Longwave 1.6.12、PF 静态 101 文件 index 哈希 87475918、server/shell exe 哈希与 release 一致）。顺带：sync interval 后那次 APK 48,456,184 B 是 gradle 增量打包多拼一份 ZIP（2 个 EOCD）的畸形包，本次 30.09 MB 为正常单 APK。已同步大肥鱼。

### 2026-12-16 00:20 收工存档（已知问题表本轮：代码已落库，部分待真机/联调复验）
- **本轮已实现（终端侧，整批未打包等用户发话）**：
  - 显示偏好：`DisplayPrefsSync` 接 `displaySetting.fontSizeRatio`（0.8–1.4）/`fontWeight`（300–600）；`app.css` 根字号缩放、粗指针基准 18px（13P font_scale 0.9 下实测 16.2px）、字重类整体平移、全局 `user-select:text`（滑块豁免）；`settings.prefs` 字号/粗细改为统一 `Slider` + 新增字重文案（zh/en）。
  - 滑条体系：`ui/slider.tsx` 方形 track/thumb（`rounded-[2px]`）+ hover/active scale/ring 过渡；`reasoning-picker` 同步方形化并加 `data-slot="slider"`；`settings/controls.tsx` 新增 `SettingsSliderRow`/`SettingsDiscreteSliderRow`/`ReasoningLevelSliderRow`，替换 `settings.models`（fast/memory 思考档、翻译思考预算）、`assistant-settings/basic` 思考预算、`settings.speech` TTS 速度、`settings.prefs` 两滑条。
  - 引导动画：`onboarding.tsx` 用 motion/react 做步骤方向转场（AnimatePresence）、进度段 spring 动画。
  - 浅色底色：`chat-input.tsx` 外层由半透明毛玻璃改纯 `bg-background`，浅色主页/输入框底色统一。
  - 登录电台后立即同步：`lw-server/run.rs` 订阅 settings，`stationConfig` 从不可用变可用（或换地址/换令牌）时直接 `sync_once(true)` 强制跑一轮；账号页/引导首次配置时自动置 `webDavConfig.liveSyncEnabled=true`；`lw-core/sync.rs` 兼容旧 `DATABASE` items 展开为 `SETTINGS+CONVERSATIONS`（含单测）；`settings.backup.tsx` 同口径兼容。
  - 桌面退出确认：`src-tauri/main.rs` 增加 `shell_close_bridge_ready`/`shell_close_decision` 命令，ASK 分支优先 `eval(window.__lwShellRequestClose)` 调 web 自绘 Dialog（`desktop-close-bridge.tsx`：留在后台/退出/取消），桥未就绪回退原生框；root 挂载。
- **Android 17 顶部通知栏复验通过（13P，Android 17/SDK37）**：
  - 实测定位两个根因并修复：① WebView 开启算法取色导致系统深色+应用浅色时整页被强行压暗成 `#121212`、与已推白的原生状态栏错色——改为 `setAlgorithmicDarkeningAllowed(false)`（应用自带 class + `__lwNative` 桥驱动明暗，不依赖 `prefers-color-scheme`）；② 跟随系统切色时 `onSystemThemeChange` 只切根 class 未再 `pushNativeAppearance()`，状态栏/窗口底色停在旧主题——已补推；另 `MainActivity.setAppearance`/`applyNightBackground`/`applySystemBarAppearance`（清 contrastEnforced、聚焦重设）已在位。
  - 验证：应用浅色+系统深色 → 整页白/状态栏白底深字；系统深浅切换 → 根 class/body bg/状态栏像素同步切换（黑 `(10,10,10)` ↔ 白 `(255,255,255)`）。
- **已完成检查**：web-ui `tsc --noEmit` 0、oxlint 仅存量告警、`pnpm run build:android` 成功、Android `gradlew assembleDebug` 成功并装 13P；`cargo check -p lw-server`、`cargo check`（src-tauri）、`cargo test -p lw-core legacy_database_items_expand` + `sync_interval` 通过。
- **待下一会话复验/收尾**：
  1. 引导动画真机/桌面实际观感、字号/字重滑条改值后即时生效与持久化；`settings.models`/`speech`/`assistant basic` 滑条真机截图复验。
  2. 桌面退出确认自绘弹窗：需 `cargo build` 桌面壳 + 新静态并实测 ASK 模式两条路径（留在后台/退出/取消）及桥未就绪原生回退。
  3. 登录后立即同步端到端联调（需电台）；通知大肥鱼同步 `station/vendor/lw-core/src/sync.rs` 的 `DATABASE` 兼容改动。
  4. 浅色主页/输入框真机对比截图已初验全白；文字长按复制（含按钮）待真机手测。
  5. xlsx 已按 2026-12-16 上午状态更新（备份 `终端-已知问题.backup-20261216-104622.xlsx`）：移动 #7/#11/#13/#15/#16/#17/#18、桌面 #2/#6/#7/#8/#9 标已解决；保留未解决：移动 #14/#20/#21、桌面 #10/#12/#13；待定：移动 #5/#6。`station/vendor/lw-core/Cargo.lock` 为未跟踪生成物未提交。
  6. 本轮改动已提交推送；1.6.12 安装包未重打（等用户发话）。

### 2026-12-16 11:12 移动 #20 关单：登录后立即同步 + 两个同步健壮性修复

- **修复 1（换站/换号卡死）**：`lw-core/sync.rs` 的 `Baseline` 增加 `identity`（电台地址 + 令牌的 SHA-256，不落明文）；每轮开始比对，目标变了就丢弃旧对象表。否则新站首轮 manifest 404 会撞上「远端 manifest 丢失」的破坏性合并守卫，同步永远报错。旧版 baseline（无 identity）按换目标处理；同一目标下 404 + 非空基线仍按原守卫中止（#8 防线不变）。
- **修复 2（本机自动同步开关被静默关掉）**：远端 `settings.json` 落本地改走 `merge_remote_settings`：`stationConfig` 永远用本地；`webDavConfig.liveSyncEnabled` 在远端缺字段时保留本机值（远端显式 false 仍尊重）。避免首次登录/升级后拉回老站设置把刚打开的开关覆盖成关闭。
- **验证（13P + 本机 LongwaveStation 1.1.1，临时数据目录）**：
  - 登录补丁（stationConfig 启用 + 地址/令牌 + liveSyncEnabled=true，同步间隔设 0 = 仅手动）→ 327ms 内 `lastSyncAt` 更新、推送 3 个对象；无 5 秒 debounce、无 30 秒 ticker，只能来自登录触发器。旧 `DATABASE` items 正常展开为 SETTINGS+CONVERSATIONS。
  - 站端 `e2e/live/settings.json` 不含 `stationConfig`/令牌；manifest revision=1。
  - 换账号（同站第二个用户/令牌，远端 404）→ identity 变化后旧基线重置，3 个对象全部推到新用户目录，状态 idle、无破坏性合并报错。
  - 远端 settings.json 删掉 `liveSyncEnabled` 并更新 manifest → 手动同步拉回后本机仍为 true；远端显式 false 时本机变 false。
  - 测试后设备 settings 已全量恢复（`Temp/opencode/device_settings_backup.json`，patch 时跳过保留键 providers/assistants）；站端进程与 adb reverse/forward 已清理。
- **测试**：`cargo test -p lw-core`（97 + 集成）、`cargo test -p lw-server --lib` 11 全过；新增 `baseline_resets_only_when_sync_target_changes`、`remote_settings_keep_local_credentials_and_live_flag`、`station_login_key_requires_enabled_base_and_token`。
- **xlsx**：移动 #20 标「已解决」（备份 `终端-已知问题.backup-20261216-111203.xlsx`）；桌面 #12 共用同一套 lw-server 触发逻辑，等桌面壳实测后再关。
- **待大肥鱼**：sync.rs 本轮改动提交后需重新镜像 vendor（6ea4cc6 只是 eccc0ef 的临时镜像，不定稿）。

### 2026-12-16 11:35 移动 #14 关单：触屏基准字号 20px + 小字改 rem + 静态入口 no-cache

- **根因**：`app.css` 里触屏（`pointer: coarse`）基准只有 18px，且 Android WebView 还会叠加系统字体缩放（13P 系统 `font_scale=0.9` 时实测根字号只有 16.2px）；另有 9 处 `text-[9/10/11px]` 写死像素，完全不吃用户字号设置。
- **修复**：
  - `app.css` 触屏基准 18px → 20px（桌面 `pointer: fine` 仍 16px，不受影响）。所有 rem 档位（文字、lucide 图标、行高、可点区域）等比放大，系统字体缩放继续叠加。
  - `text-[11px]` → `text-xs`，`text-[10px]` → `text-[0.6875rem]`，`text-[9px]` → `text-[0.625rem]`：桌面尺寸基本不变（个别元信息 +1px），手机上随基准与用户字号一起缩放。
  - `lw-server/run.rs` 给所有 `text/html` 响应加 `Cache-Control: no-cache`（带哈希的 assets 不动）。实测重装 APK 后 WebView 仍拿磁盘缓存里的旧 `index.html` + 旧哈希 CSS，字号修复要等缓存过期才生效；桌面 WebView2 同理。
- **验证（13P，1440×3200 / density 560 / 411dp 宽）**：
  - 系统 `font_scale=1.0` 时根字号 20px；`font_scale=0.9` 时 18px（改动前分别是 18px / 16.2px）。
  - 截图核对：设置首页、其他设置（开关/下拉）、主页输入区、模型选择弹层、引导 4 步（欢迎/模式/主题/账号）、深色模式，均无横向溢出；`document` 级扫描无元素超出视口。
  - 用户字号拉到最大（1.4x → 28px）设置页仍不横向溢出；拉到最小（0.8x → 16px）可正常使用。
  - 缓存修复：`curl -I /` 已返回 `cache-control: no-cache`；清缓存重载后样式表从旧 `root-D2bCMeOp.css` 切到新 `root-Dmx0myD3.css`，根字号随之变 20px。新增单测 `html_no_cache_only_touches_html`。
- **测试**：`pnpm typecheck` 0、`pnpm lint` 0 error（4 条既有 warning）、`pnpm fmt:check` 0、`cargo test -p lw-server --lib` 12 通过。
- **xlsx**：移动 #14 标「已解决」（备份 `终端-已知问题.backup-20261216-114613.xlsx`）。
- **未动**：`sync.rs` 未改，vendor 无需重新镜像；桌面前端共用同一套 CSS，基准仍是 16px，不需要单独回归。

### 2026-12-16 11:55 选项卡圆角收到 5px（引导 / 模式选择 / 全局选项卡）

- **需求**：引导界面各选项、模式选择卡片、全局选项卡的圆角调小，统一到 5px。
- **实现**：`app.css` 新增 `@theme { --radius-card: 5px }`（固定 px，不随根字号缩放；触屏基准 20px 时旧 `rounded-xl` 会放大到 16.5px），把「选项卡片 / 设置列表行」的 `rounded-xl`/`rounded-lg` 换成 `rounded-card`：
  - `onboarding.tsx`：工作模式卡、主题卡、主题预览缩略块；
  - `settings.account.tsx`：工作模式选择卡；`settings.theme.tsx`：预设/自定义主题卡；
  - `settings/menu.tsx` 全局设置行，以及 about / assistant / assistants / providers / provider-detail / speech / search / assistant-settings/extensions 的选项行。
- **没动**：弹窗、输入组、头像、图标方块、侧边栏等其它圆角保持原样（只改「选项卡/选项行」这一族）；`card.tsx` 组件当前无引用，未改。
- **验证**：`pnpm typecheck` 0、`pnpm lint` 0 error、`pnpm fmt` 已跑、`pnpm build:android` + `assembleDebug` 通过；产物 CSS 含 `.rounded-card{border-radius:var(--radius-card)}`、`--radius-card:5px`。13P 真机重装后截图核对：终端账号工作模式卡、主题设置预设卡、引导第 1/2 步选项卡都是 5px，无横向溢出。
- **顺带验证了上一条的 no-cache 修复**：这次直接重装 APK（不清 WebView 缓存），页面加载的已是新哈希 `root-CU0bU4tj.css`，不再吃旧缓存。

### 2026-12-16 12:50 桌面壳实测：关 桌面 #10（退出确认框 UI）+ 桌面 #12（登录后立即同步，= 移动 #20）

- **构建**：`cargo build -p lw-server --bin longwave-server`（12:47 新产物，含 no-cache 中间件）+ `src-tauri cargo build`；用隔离数据目录 `Temp\opencode\lw-desktop-e2e` 起壳，WebView2 开 9223 调试口，电台用 `Temp\opencode\lw-e2e-station` 全新数据目录（e2e / e2e2 两个账号）。
- **桌面 #12 端到端**：`POST /api/settings/patch` 写入 stationConfig（e2e 令牌 + liveSyncEnabled）后 **321ms** 触发首次同步（pushedObjects=3）；换 e2e2 账号再 patch，**590ms** 内触发新一轮（baseline identity 换号重置生效）。与安卓侧行为一致，共用 `lw-server/run.rs` 触发器，本轮未再改 Rust 代码。
- **桌面 #10**：`main.rs` CloseRequested → `window.__lwShellRequestClose()` → web 自绘 Dialog（留在后台 / 退出 / 取消），桥挂载确认（`typeof window.__lwShellRequestClose === 'function'`）。原生弹窗分支仅在桥未就绪时兜底。
- **桌面壳 UI 抽查（1920×1080，pointer: fine，根字号 16px 未被触屏改动影响）**：设置主页、终端账号（模式卡 5px 圆角）、助手扩展页（快捷消息/世界书选项行）、模型选择弹层（无模型空态）截图均正常，无横向溢出、无布局回归。
- **xlsx**：桌面 #10、#12 标「已解决」（备份见 `终端-已知问题.backup-*.xlsx`）。桌面 #13 = 移动 #21（旧 DATABASE 兼容）仍按挂账处理，等 Buliugu 定口径。
- 收尾：lw-shell / longwave-server / LongwaveStation 均已停，临时数据目录保留在 Temp\opencode 下备查。

### 2026-12-16 17:55 修 #24/#15：会话级网页搜索开关不生效（search_web 不注册）

- **症状**（Buliugu 真机实测，电台模式）：会话里打开搜索开关，模型不搜索、自称「没找到搜索 skill」。
- **根因**：读写不对称——前端开关写 `conversations/{id}/config` 的 `enableWebSearch`（服务端落库正常），但工具注册链 `create_turn` 读 `get_assistant_view` 的 `assistant.enable_web_search`，而后者合并会话 config 时只取 `chat_model_id`/`reasoning_level`，漏了 `enable_web_search`。会话级开关写了等于白写，`search_web` 永不注册。与电台、搜索服务配置无关；任何模式下「助手全局关 + 会话开」都复现。
- **修复**：`ConversationConfigView.enable_web_search` 改 `Option<bool>`（缺省=未设置过，`bind_config` 快照本就不写该字段）；`get_assistant_view` 显式设置时才覆盖助手全局值；`search-picker.tsx` 前端同语义（`config?.enableWebSearch ?? assistant 全局`）。
- **测试**：新增 `conversation_enable_web_search_overrides_assistant`（显式开→注册、显式关→不注册、缺省→继承）；`cargo test -p lw-core --lib` 98 全绿；web-ui typecheck/lint/fmt 0 error。
- **工单**：移动 #24 / 桌面 #15（xlsx 已落，版本列 1.6.13——中等 bug 按协议 Z 升）。验证留到 1.6.13/1.7.x 出包后真机回归。

### 2026-12-17 13:40 1.8.14 正式包组包（安卓 release 构建 + Windows 三件套，MSI 配方首次落库）

- **版本定稿（Buliugu 12-17 拍板）**：1.8.14——两条严重升 Y 6→8（c81369b 闪退 + fa6896c 老库同步），两条轻中度升 Z 12→14（71a95a8 搜索开关 + 5e7cd9b 空态），Y=7 按跳发先例跳过。xlsx 定稿（大肥鱼独立复核 8 格）+ A32「增量可累积/允许跳发」条款 + README 中英同步（0d7bf30）。da8c199 统一全端版本字段：workspace/Cargo.lock×4/Tauri/lockfiles/tauri.conf/关于页 zh+en/Android `versionCode=6`。
- **Android 改 release 构建（用户：「正式包可以不用 debug 了」）**：`assembleRelease` + 仍用 debug key 签名——仓库无 release keystore，换密钥会断掉全部存量安装（13P/15U/Pad 7 Pro + xiaoqiu 12S Pro）的覆盖升级；证书与 beta3 一致（SHA-256 c03dbea4…887c，已比对）。`BuildConfig.DEBUG` 门控的两块（chrome://inspect + forceDark A/B 桥）均纯开发工具，功能零影响；NSC/深浅色逻辑不在门控内。文件名去 `-debug` 后缀。产物 29,920,463 B（比 debug 小 ~360KB）；badging vc=6/vn=1.8.14/minSdk 26/targetSdk 37；单 APK 结构 121 条目 CRC 全过、arm64 专用。
- **组包前取证（关键）**：beta2/beta3 的 .so（12-16 18:21）与 static（12-16 11:50）都早于 fa6896c/5e7cd9b（22:11）——**beta 系列不含 #22/#23**，只实证了 #24（xiaoqiu 12S Pro「行了/能用了」）。正式包全部从当前 main 重打：.so 13:14 / web 13:13（102 文件，#23 标记在 assets 内）/ server 13:16 / APK 13:17。APK 内 .so 哈希 ≠ jniLibs 的原因查明：gradle `stripReleaseDebugSymbols` 标准剥离（2ef8c707 未 strip 27.5MB → 756c3f7c strip 后 18,557,424 B，与 APK 条目逐位一致；beta3 的 14f5acf6 同为 strip 产物，大小差 128 B = fa6896c 代码量）。
- **Windows MSI 配方首次落库**（1.0.0/1.2.4/1.6.12 的 MSI 均为临时手打、脚本从未进仓库）：`terminal/installer/longwave.wxs` + `terminal/scripts/package-msi.ps1`（heat 收割 static → candle → light 一条命令出 msi+wixpdb+zip+载荷目录）。UpgradeCode 用 dark 从 1.6.12 正式包反编恢复（{7D9C2F4A…4A8E}，升级链不断）；ProductCode `Id="*"` 每次新生成 + MajorUpgrade(afterInstallFinalize)；`.wixpdb` = light `-pdbout` 自动产物（历史包同款，MSCF/CAB 格式）；zip 用系统 bsdtar 保 `/` 分隔条目名（PS 5.1 Compress-Archive 的 `\` 分隔不可用）。产物 13:33：msi 22,159,360 B / zip 21,858,370 B（顶层 `Longwave\`，104 文件）/ wixpdb 612,651 B。验证：dark 反编核对标识全对（ProductCode 新 GUID {6C2679B8…}、File 104、快捷方式/ARP 一致）；zip CRC 全过；包内两 exe 与 cargo release 产物哈希逐字节一致；载荷目录与 zip 文件集相等。
- **归档**：根目录 1.6.12 四件套 + `Longwave-debug-latest.apk`（与正式版同哈希的指针副本）+ `Longwave\` payload → `release/1.6.12/`（同 1.2.4/1.0.0 口径）；根目录滞留的 beta2 zip → `release/1.6.12-beta2/`。1.8.14 产物 + `说明.txt`（构建/验证时间分标，验证时间留待填）→ `release/1.8.14/`。
- **状态**：哈希已发大肥鱼复核；推送等复核（da8c199 + 配方 commit + 本条）。待办：GitHub beta2 缺陷 release 处置（Buliugu 未定）；真机回归后补记验证时间；rustfmt 存量 drift 另批处理。

### 2026-12-17 22:10 1.8.14-beta 紧急组包（闪退修复先出）+ 官网地址修正 + 两个新问题记录

- **决策（Buliugu 12-17 晚）**：不等搜索修好，当前构建标 **1.8.14-beta** 先发——#24 启动闪退（MIUI 14 等部分安卓 13 ROM 必崩）属急救项；搜索与快速模型两个新问题慢慢修，修好出正式 1.8.14。版本字段不动（vn=1.8.14/vc=6），beta 仅以文件名区分（同 1.6.12-beta2 口径）。
- **新问题①（严重，待查）**：网页搜索真机仍不正常——13P（澎湃 3）上会话级搜索开关已开 + Bing/bing_local 已选，问「网络搜索 NVIDIA」，模型直接答「我目前没有联网搜索的功能」。③（71a95a8 enable_web_search 注册链修复）在包内但未根治。Buliugu 假设：模型没看到该 skill / 系统提示词根本没提此功能；且按最早计划搜索应经**电台路由**——排查方向：search_web 是否实际注册进工具链、prompt 是否描述、station 路由关系。
- **新问题②（疑惑，待查）**：同屏 toast「Fast model not found. Please select one in settings.」，但主模型（qwen4-35b-a3b-ud-q4_k_xl）正常快速应答——快速模型引用失效且无兜底。
- **官网地址修正**：关于页官网链接误写 `longwave.buliugu.cloud`（NAS 备用站）→ 改 `longwave.buliugu.asia`（GitHub Pages 主站，引流更合适）。`settings.about.tsx` 两处 + 重建 assets：仅 about bundle 换哈希（C3Yf8qGY→C4lCiWbW）+ manifest/index.html 联动，`.cloud` 残留 0。
- **beta 组包**：web 21:47 / APK 21:50（29,920,467 B，sha256 `16e40bd5…4b4`）/ MSI+zip+wixpdb 21:49（msi 22,159,360 B `61f17bc7…31af` / zip 21,858,372 B `dd9d1675…a301` / wixpdb 617,815 B `ba1d7bda…f0b0`）。`package-msi.ps1` 加 `-Label` 参数（beta 文件名后缀；MSI 内部 Version 仍纯数字）。验证：证书 c03dbea4…887c 一致 / 单 APK 结构 testzip+EOCD 净 / .so 756c3f7c 不变（无 Rust 改动）/ static 三方一致（build/client = android assets = zip 载荷，树哈希 aeb857ab）/ 两 exe 与 cargo 产物同哈希 / dark：ProductCode 新 GUID `{BC76630F…}`、UpgradeCode={7D9C2F4A…4A8E}、Version 1.8.14、File 104。
- **13P 真机回归（新包）**：覆盖装 + **pm path→pull→哈希比对实证安装**、冷启动 COLD 334ms、5 连启 5/5、crash buffer 干净、深色切换不崩。教训：一次 install 遇 USB 重枚举「no devices」实际未装上而后续命令照跑——**装包后必须哈希实证，别信 install 回显**。
- **状态**：产物 + 说明.txt → `release/1.8.14-beta/`。三个 commit 等大肥鱼复核后推。待办：两个新问题入 xlsx（编号待定）；15U/Pad 7 Pro/12S Pro #24 复验补记；旧 `release/1.8.14/`（aa42e78 候选包，未外发）处置等 Buliugu。

### 2026-12-17 深夜 搜索/快速模型两根因确诊 + 电台侧即时修复 + 两个 lw-core 补丁（明日正式 1.8.14 范围）

- **推送闭环**：db15dd6/a6b78aa/503e93b 大肥鱼复核全绿放行，已推 origin/main=503e93b（fetch 复核过）；GitHub 1.8.14-beta 已由 Buliugu 发布（pre-release）。
- **根因①（搜索「模型自称无联网搜索功能」）——模型能力缺 TOOL，非 skill/prompt 问题**：手机电台模式（stationConfig.enabled=true，token lw_4d2ef977…）→ 助手 0950e2dc enableWebSearch=true → 终端注入 search_web ✓ → 终端→电台 tools 无条件透传（station.rs:150 无能力门）✓ → 电台 build_params 透传 ✓ → **电台转发上游 request.rs:116 `has_ability(Tool)` 门：THEANSER（prov_aefc3966195003e3，上游 Strata 192.168.1.30:8080）abilities=[] → tools 被静默丢弃** → Strata 收无工具请求 → 模型凭训练知识作答。取证：手机 settings 经 `adb forward tcp:39321` + SSE settings 快照直读；电台 /v1/providers 用手机 token 直查证实 abilities=[]；Strata 后端实测支持 tool_calls（直发 tools → finish_reason=tool_calls）。Windows 端助手绑的 Strata 直连条目同样 abilities=[]（同闸，直连模式在终端侧丢）。
- **根因①b（bing_local 验证码误报，次生）**：TOOL 拨开后真机报「Bing rate limited (captcha)」——实测 Bing 200 + 10 条真实结果、`id="b_captcha"` 不存在；误报来自 `action="`+`challenge` 条件：正常 SERP 的 CSP 域名白名单恒含 challenges.cloudflare.com/akchal.bing.com，加表单 action=" 属性 → **每张正常页都被判验证码**，bing_search 在当前 Bing 上不可能成功。DuckDuckGo html 备胎国内直连超时，不可行。
- **根因②（Fast model not found toast）**：电台管理页勾的快速模型只存电台自己的 settings 树（SETTINGS_KEYS 白名单）；终端只镜像 providers，**顶层 fastModelId 等引用无任何下发/映射代码**（终端 refresh_once 只动 providers[]；电台 engine.rs sync_settings 只修 assistants[].chatModelId）→ 手机 fastModelId=78b60677 为孤儿引用（normalize 对缺失字段补随机 uuid4 的来源）→ generate_title（request.rs:913 旧）严格抛错 → add_error → toast；generate_suggestions（:947）对比是宽松的（None→静默）。
- **电台管理页「忘了做」清单**：模型编辑弹窗无 abilities 字段（后端 ModelInput.abilities + normalize_abilities + 落盘全齐，纯 UI 缺）；「上下文」字段后端 ModelSpec 不存在（摆设）。
- **电台管理 API PUT 语义陷阱**：baseUrl 缺省 = 重置为 kind 内置默认（name/kind 缺省才是保持原值；apiKey 缺省=保持）。今晚 API 加 TOOL 时 baseUrl 曾被误重置为 api.openai.com，立即显式回写 Strata 地址并复验。
- **服务器侧即时修复（已生效，不发版）**：Buliugu 浏览器控制台走 `PUT /admin/api/ai/providers/prov_aefc3966195003e3?user=BULIUGU` 加 `abilities:["TOOL"]`（显式带 baseUrl 防重置；账号是大写 BULIUGU，小写 404）。端到端验证：手机 token 走电台 /v1/chat/stream 带 options.tools → 27 事件含 tool_call_start(search_web)/8×delta/end/finish，**模型主动调用工具** ✓；真机工具卡片出现 ✓。
- **今晚两补丁（lw-core，cargo test 全绿：lib 98 + 集成 0 failed）**：
  - **A `search.rs` bing_search**：判定顺序重排——先解析结果、有结果即成功；零结果才查验证码，且删掉必误报的 `action="`+`challenge` 条件（保留 `id="b_captcha"` 元素与标题 captcha/验证 文案）。
  - **B `request.rs` generate_title**：签名 `Result<String>`→`Result<Option<String>>`；快速模型未配置/孤儿引用 → None → chat.rs 调用方静默跳过（对齐 generate_suggestions）；Err 仅保留 provider 配置真坏（模型在、provider 查无）。toast 根除。
  - `build.gradle.kts` versionCode 6→7（明日正式 1.8.14 口径，此前已定决策）。
- **验证**：cargo-ndk release .so（41.5s）+ gradle assembleDebug → APK 30,284,611 B sha256 `fb09c677…66d1`；13P 覆盖装 + **pm path→pull→哈希实证一致**；dumpsys vc=7/vn=1.8.14；冷启动 COLD 439ms、crash buffer 净、39321 API 存活。真机复测（搜索出真实结果 + 新会话无 toast）：待补（Buliugu 进行中）。
- **明日正式 1.8.14 批次待办（待大肥鱼复核后推）**：本晚两补丁 commit；电台管理页模型编辑补 Tool/Reasoning 开关（+处理假「上下文」字段）；快速模型下发链（电台引擎设置→终端镜像映射）或终端孤儿引用清理；去静默丢弃（注入搜索工具但模型无 Tool 能力时明示而非装死）；web-ui 联动提示。两个新问题 + ①b + PUT 陷阱入 xlsx。

### 2026-12-17 凌晨 工单 #27/#28 代码落地（未提交，待复核）

- **#27 快速模型下发链（电台+终端两端，代码完成）**：
  - 电台 `ai.rs`：`list_providers` 改 async，`/v1/providers` 响应新增可选 `fastModelId`（账号引擎 settings 树里的电台 model id；未配置/引擎不可用 → 省略字段，绝不下发空值）；`ProvidersDto` 加 `skip_serializing_if` 字段。**复核注意**：`engine_for` 是懒创建——列 provider 会顺带建账号引擎目录（副作用可接受，账号持有效 /v1 token 即站点模式用户）。
  - 终端 `station_sync.rs`：`refresh_once` 在 churn 短路**之前**调 `align_fast_model`（provider 没变也要修孤儿）；映射复用 `mirror_model_uuid(电台provider id, 电台model id)` 确定性派生。策略：本地未设置/孤儿（`model_owner`=None）→ 写入；本地是镜像模型但与电台选择不一致 → 跟随电台；本地是本地 provider 模型（Some(false)）→ 尊重手选不动；电台未配置/映射不可解析 → 不动。失败只 warn 不阻塞镜像。
  - 验证：station `cargo check` EXIT=0；终端 `cargo check -p lw-server` EXIT=0 + `cargo test -p lw-server` 全绿（12+1+2+2+19+6，station_sync 4/4）。**未做**：align 策略新单测（model_owner/三态决策）；e2e 需电台重编部署后真机验。
- **#28 电台管理页能力开关（代码完成，待部署）**：`webui/index.html` 模型列表行加 Tool/Reasoning 复选框（`data-ai-ab` 双向绑定 `m.abilities`）；`saveAiProvider` 模型载荷带上 `abilities`（后端 ModelInput 本就支持）。webui 是 `include_str!` 嵌入 → **需重编 station 二进制并重部署 NAS** 才生效（明天）。假「上下文」字段在 index.html 里没找到（疑在终端 web-ui），未处理。
- **重要**：#27 终端侧改动在 lw-server（链进 liblw_android.so）→ **明日正式 1.8.14 APK 必须重编**（今晚 fb09c677 包不含此修复，13P 上快速模型是我手动代设的，机制修复随新包生效）。
- 修复清单剩余未动：#4 去静默丢弃（两侧明示错误）、#5 web-ui 联动提示。
- 工单状态：#25/#26 已解决已入 xlsx；#27/#28 代码完成但未部署未复核，xlsx 维持「未解决」直到发布。
### 2026-12-18 正式 1.8.14 批次收口：#4/#5 落地 + 单测 + release 组包 + 电台 1.1.2 deb
- **#4 去静默丢弃（终端 + 电台两侧）**：`chat.rs` MCP 块后、`turn.tool_prompts` 注入前检查当前模型 Tool 能力，注入工具但模型无 Tool → `fail_turn` 明示错误（不再装死「模型自称无联网搜索功能」）；`lw-ai/provider/openai/request.rs:116` 与 station `vendor/lw-ai` 同闸各加 `tracing::warn!`（被丢工具名单）。**注意**：两份 request.rs 已 diverge（vendor 快照 vs 终端原件），本次仅两侧同步加日志行。踩坑：`AiTool` 是结构体（`pub name`）非 trait 对象，`t.name()` 编译错已修（两侧）。
- **#5 web-ui 联动提示**：`search-picker.tsx` 联网搜索开着但当前模型无 Tool 能力 → 红色警示条（i18n `search.no_tool_ability` zh/en；`ProviderModel.abilities?: ModelAbility[]` 类型本就在位）。typecheck 0、fmt、build:android 102 文件同步。
- **#27 单测补齐**：station_sync 新 5 例（`model_owner` 三态 + 孤儿→写入 / 本地手选→保持 / 镜像→跟随电台 / 不可解析→保持），用 `SettingsStore::open` 真实落盘复刻 normalize 孤儿播种场景；9/9 绿。lw-core 114 + lw-ai 82 全绿无回归。**向后兼容核实**：旧电台响应无 `fastModelId` → `if let Some` 不进 align → 行为与旧版全同，1.8.14 终端可独立发。
- **release 组包（正式 1.8.14 口径）**：
  - **畸形包插曲（已排）**：首次 `assembleDebug` 出 48,864,316 B——gradle 增量打包遗留 18.6MB 垃圾区（最大 gap 18,015,094 B 在 index.html 与 KaTeX woff2 之间，CD 不引用旧数据），与 12-15 1.6.12 那次 48,456,184 B 畸形包同类；`clean` 重打恢复 30,297,071 B。**教训：APK 体积异常先查 zip gap，正式组包前 clean**。
  - **正式包 = assembleRelease**（用户 12-17 拍板「正式包可以不用 debug 了」，debug 包只作中间验证）：Release APK **29,934,687 B** sha256 `62049d0a…d6626`；121 条目 CRC 全过 / EOCD 精确；badging vc=7/vn=1.8.14/minSdk26/targetSdk37/arm64、非 debuggable；V2 证书 `c03dbea4…887c` 与 beta3/beta 一致（存量设备覆盖升级链不断）；包内 .so `527e07c3…`（18,571,456 B）与今日 cargo-ndk release 构建（58fd4436）strip 中间产物逐位一致；#5 字符串 `no_tool_ability` 在包内（card-P2sC7aqs.js）。
  - **13P 安装实证**：pm path→pull→哈希一致 `62049d0a…`；dumpsys vc=7/vn=1.8.14；冷启动 353ms；crash buffer 干净。**13P DNS 当前损坏**（net.dns1/2 空、域名全不可解析、连 IP 字面量 ping 都 unknown host——设备侧网络问题，今早搜索还能用，之后坏的）→ 电台模式 e2e 待用户修网络；功能回归（搜索/toast/标题）已在同 .so 同 static 的构建上于 13P 验证过，release 与 debug 包仅 dex/构建标志差异。
  - **Windows**：lw-server release + lw-shell release（外壳无 Rust 改动）+ `package-msi.ps1`（正式包不带 -Label）：msi `36d59caf…` / zip `70f3f20d…`；static 三方树哈希 `4916e160…` 一致（build/client = android assets = zip 载荷，各 102 文件）。
- **电台 1.1.2 deb（伴生，不进终端包）**：版本 1.1.1→**1.1.2**（协议：小功能→patch 位；NAS 现跑 1.0.1——TLS 版当时 Cargo.toml 未 bump 所以 healthz 显示 1.0.1，升级方向单调）。WSL Ubuntu 26.04（glibc 2.43）构建，二进制最高 glibc 符号 **2.34 ≤ 2.36**（Debian 12 NAS）✓；`longwave-station_1.1.2_amd64.deb` 15,903,112 B，包内二进制与构建产物逐位一致（`0b715e6e…781`）。**部署待大肥鱼/Buliugu**（SSH 锁定 12-13 起待解）；#27 下发链与 #28 开关需 NAS 更新后才生效。
- **旧候选包处置**：`release/1.8.14/`（aa42e78 构建，vc=6，从未外发）已改名 `release/1.8.14-candidate-aa42e78/` 归档；今日正式包（vc=7）在 `release/1.8.14/`。
- **复核与推送（2026-12-18 11:27–11:32）**：大肥鱼复核全绿——独立跑测
  station-server **84 passed / 0 failed**、lw-server station_sync 9/9、lw-core +
  lw-ai 全绿；三个重点答复：① `engine_for` 懒创建可接受无需改（per-user 创建锁
  不并发打架；懒创建正好保证终端首次同步即拿到 fastModelId）；② vendor/lw-ai
  实测 22 文件中 20 个逐字节相同，request.rs 仅 3 行注释不同、station.rs 为
  vendor 独有——**实际 divergence = 0 行代码，无需另立对齐任务**；③ 1.1.2 口径
  确认（X 协议不变，Z 升；后续权限模型改造从 1.1.2 再升 Y 不冲突）。
  已推 origin/main = 8ad5f3c（503e93b..8ad5f3c），大肥鱼 fetch 复核通过
  （master...origin/main 0/0）。四条文案建议（非阻塞）已照改 说明.txt +
  GitHub 描述：「完全一致」限定为 #27 对齐链不触发 + 注明 #4 报错行为变化与
  1.1.2 依赖、5–8 验证边界按同 .so/static debug 构建口径注、修复清单补
  db15dd6（官网地址）成 9 项。
- **待办**：① 用户 GitHub 正式发布（描述草稿 release\1.8.14\GitHub描述-正式-
  20261218.md 已按复核意见改好）；② NAS 部署 deb 后 13P e2e 验证 #27（电台配
  快速模型→终端自动对齐；前置：13P 重启修 netd，见下节）；③ 发布后 xlsx
  #27/#28 转已解决；④ 15U/Pad 7 Pro/12S Pro 回归待补记；⑤ **电台 deb Homepage
  仍为 https://longwave.buliugu.cloud:8080（station/Cargo.toml +
  package-debian.sh）——下次电台版本改 .asia，勿为此重打现 1.1.2 deb（哈希已定，
  大肥鱼 12-18 复核点 d）**；⑥ 低优先（大肥鱼建议）：vendor/lw-ai request.rs
  注释与终端原件同步 + vendor 内留来源说明（对应终端 commit + station.rs 本地
  增量）。

### 2026-12-18 午 13P 真机回归（网络修复后全部通过，正式包直接实证）

- **表象**：应用内聊天全挂（SSE error：`provider error: transport error ...
  https://longwave.buliugu.cloud:19443/v1/chat/stream`）。早前「DNS 坏」的
  诊断（net.dns1/2 空）是误导——该 Android 版本这俩属性是遗留物、恒空。
- **实根因**：netd 解析器状态异常——IPv4 解析全正常（bing.com/223.5.5.5），
  但 **IPv6 名字解析全灭**（IPv6 字面量 ping → unknown host、AAAA 查询 →
  No address associated）；IPv6 地址/路由本身正常（table 1016 有 RA 默认路由、
  connectivity 显示 IS_VALIDATED）。WiFi 开关、飞行模式开关均无效（netd 守护
  进程不随无线电重启）→ **须重启手机**（用户执行中）。PC 侧 IPv6 正常（能解析
  并访问 NAS）→ 路由器无责，手机侧问题。
- **结构性发现**：longwave.buliugu.cloud **只有 AAAA、无 A 记录**（PC + AliDNS
  双确认）→ 手机 IPv6 故障 = NAS 100% 不可达。若家里网络有公网 IPv4 可考虑补
  A 记录（提升 IPv4-only 网络可达性）；移动家宽通常 CGNAT 无公网 IPv4——待
  用户确认网络情况。
- **链路发现**：终端镜像模型（`lwStation:true` 镜像条目，如 1d2e4194）聊天
  **恒经 stationConfig 电台 /v1/chat/stream 路由**；provider 自身 baseUrl
  （如局域网推理机 192.168.1.30:8080，strata/llama.cpp 风格）是电台侧配置的
  镜像副本，终端不直连 → 电台不可达 = 镜像模型聊天全灭。今早「搜索坏了」的
  真相即此（非搜索本身问题）。
- **已验证（不受阻塞部分）**：正式包装机哈希一致（62049d0a… 铁律复验）；应用
  稳定（无 crash/ANR、冷启动正常）；会话/配置读写、SSE snapshot 与 **error 事件
  链健康**（注意：error 事件走会话级 /conversations/{id}/stream，非全局
  /api/events——抓错误要订会话流）；release 构建无 logcat 应用日志（排查靠
  SSE + /proc/net/tcp）。
- **附带发现**：fastModelId=bc0c8d3f… 为**孤儿引用**（不在任何 provider 模型
  列表）——正是 #26 场景，待网络恢复后端到端验；测试产生 4 个会话已清理
  （DELETE 204，用户 31 会话完好）。
- **修复确认（用户判断正确）**：重启无效 → **完全重置网络配置**（设置→连接与
  共享→重置 WLAN/移动数据）后恢复——根因是该 WiFi 的持久化配置状态（能扛过
  重启；DoT/忘记重连前的排查已排除路由器/NAS/宽带侧：PC 与 15U/Pad 同网正常，
  手机 IPv6 裸连正常、仅 AAAA 解析被吞）。重置后 curl NAS healthz=200（IPv6）。
- **回归结果（正式包 62049d0a… 直接实证，装机哈希铁律复验一致，vc=7/vn=1.8.14）**：
  - ✅ 聊天链路端到端：手机→NAS(IPv6)→192.168.1.30:8080 推理机→流式应答
    （reasoning+text parts，model=1d2e4194）；
  - ✅ #25 搜索：会话级开搜索后模型两次调用 search_web（中文查询+英文 refine），
    bing_local 返回真实条目（title/url/text/index），模型综合作答引用
    weather.com.cn 含日期温度；0 错误事件、无验证码误报；
  - ✅ #26 孤儿场景：fastModelId=bc0c8d3f（孤儿）→ 标题静默跳过、无
    「Fast model not found」错误/ toast、应答正常完成；
  - ✅ #26 正向：fastModelId 临时设为 1d2e4194 → 应答后标题自动生成；
  - ✅ #27 向后兼容：旧 NAS(1.0.1) 下 sync 健康（phase=idle、无错、revision 79）、
    不下发 fastModelId → align 不触发 → 孤儿引用原样保留（无误写）；
  - ✅ #4 明示报错：临时 provider 建无 TOOL 能力模型（abilities=[]）+ 搜索开 →
    SSE error 事件「Model 'LW-TEST-no-tool' does not support tool calls
    (missing Tool ability); dropped tools: memory_read/.../search_web. Enable
    tool calling... or select a tool-capable model.」——明示+列全 7 个工具+可操作
    指引；测试后临时 provider 已删、会话已删（31 会话完好）；
  - ⬜ #5 web-ui 警示条：未做 UI 实拍（release 无 CDP；typecheck/i18n/包内字符串
    已验）——低危，UI 代码路径简单。
- **附带发现（挂账）**：① 模型选择 API（select_model_endpoint）有存在性校验，
  孤儿引用无法经 API 写入——bc0c8d3f/chatModelId=51d6865f 的孤儿是「模型被删
  后引用未清理」的残留（删模型不清引用 = 设计缺口，可立工单）；② fastModelId
  现停在 1d2e4194（测试所设，恢复孤儿被 404 拒绝；属严格更优状态，已披露用户）；
  ③ 助手 0950e2dc 的 enableWebSearch 今日由 true 变 false（非测试所为；sync
  pulled=0 排除旧配置覆盖——待用户确认是否手动关过）。

### 2026-12-18 午后 Pad 7 Pro 回归（正式包实证，全绿）

- 设备：24091RPADC（muyu），arm64-v8a，**Android 17 / HyperOS V816**（V816 同
  13P；#24 闪退场景是 A13/MIUI 14，本机属新 ROM，验稳定性而非闪退复现）。
- 升级路径：**1.2.4-bate（vc=2）→ 1.8.14（vc=7）覆盖安装成功**——同 debug 签名
  密钥、数据/设置保留；装机哈希铁律复验一致 62049d0a…。
- 电台状态：stationConfig enabled（**http://buliugu.cloud:19080 明文端点**、token
  lw_9506…，与 13P 的 19443 TLS 端点**同一 NAS 后端**——31 会话同步实证，用户
  确认「协议是通畅的」）；fastModelId=1d2e4194（有效）；助手 0950e2dc 同 13P
  （SETTINGS 同步共享）。
- 回归结果：聊天链路端到端（平板端点→NAS→.30，reasoning+text）✅；#26 正向
  （fastModelId 有效→标题自动生成 'Greeting'）✅；#25 搜索 **3 次 search_web**
  调用返回真实结果（output 4149 B）✅；升级后稳定运行无 crash ✅。测试会话已删
  （31 完好）。说明.txt Pad 7 Pro 回归行已填（大肥鱼复核）。
- 未验（同 .so，13P 已覆盖）：#4 明示报错、#26 孤儿场景；#5 UI 实拍未做
  （用户在场可选做：临时建无 Tool 模型→UI 选中+开搜索→看红色警示条）。
- **大肥鱼部署进展（13:21 群消息）**：1.1.2 未动——卡 NAS SSH 公钥（他的 key
  不在 authorized_keys，Permission denied publickey，不试密码防锁号）；已请
  Buliugu 在登 NAS 的终端粘贴一行加公钥命令（lw-deploy@192.168.1.16）；加好后
  他全包：scp deb → dpkg -i → healthz 1.1.2 / 服务 active / 数据完好 /
  /v1/providers 与 #28 管理页核验 → 吱我跑 **#27 完整 e2e**（NAS 配快速模型→
  终端自动对齐）+ **#28 开关**验证。他已确认收到 13P 回归全绿 + 说明.txt 回归行。
- **13:27 大肥鱼部署完成**：Buliugu 加公钥 → 他 SSH scp deb + 核 sha256 →
  Buliugu sudo dpkg -i + systemctl restart（13:26:15 生效）→ 核对：dpkg 1.1.2
  installed、/usr/local/bin/LongwaveStation 29,283,760 B sha256 0b715e6e…781 =
  构建产物、服务 active+enabled、healthz 三路全 ok 1.1.2（127.0.0.1:19080 /
  LAN 192.168.1.21:19080 / https 19443）、/admin/ 200、无 token 401、数据无损
  （users/providers/station/tokens json 大小不变、webdav 46 文件原样）。
- **#27 完整 e2e 通过（Pad 7 Pro + NAS 1.1.2，13:45 前后）**：① PC 侧
  /v1/providers（平板 token）确认下发 fastModelId=model_a8491fe7184fe28d（1.0.1
  无此字段）；② 平板 fastModelId 经 settings/patch 写入孤儿（dddddddd-…，该接口
  无存在性校验）模拟「模型被删残留」；③ 重启应用触发启动同步 → align_fast_model
  自动把孤儿修复为 1d2e4194（= mirror_model_uuid(prov_aefc…, model_a8491…) 的
  UUIDv5 派生，本地 python 核对一致）；④ 对齐后聊天 + 标题生成正常（title
  自动生成）。sync 健康（idle / rev 93）。叠加 13P 向后兼容（旧 NAS 不下发 →
  align 不触发），#27 双分支真机实证。测试会话已删。结果已发大肥鱼。
- **#28 挂起（用户 13:40 反馈）**：用户在管理页「没看到模型 Tool 管理复选框」。
  产物核验：源码 index.html:1532-1533 有 Tool/Reasoning 复选框（data-ai-ab 标记），
  本地构建 LongwaveStation.exe 含该标记 + Reasoning 标签，deb/NAS 二进制哈希一致
  → **复选框必在部署产物内**。位置：/admin/ → AI 提供商 → **编辑提供商弹窗 →
  「模型」标签页**（弹窗默认开「配置」标签，复选框在模型标签页的模型行上、
  移除按钮旁）——用户可能没切标签或浏览器缓存（Ctrl+F5）。按用户指示**先保留
  此问题**；若切标签 + 强刷后仍无 → 升级大肥鱼查部署。
- **Windows MSI 实测（本机，进行中）**：发现本机已装 1.6.12（Program Files\
  Longwave，FileVersion 1.6.12）→ 正好 1.6.12→1.8.14 升级实测（同 UpgradeCode
  MajorUpgrade）。首次 msiexec /quiet 失败 **1603**——日志真因 **Error 1925 权限
  不足**（我的 shell 为 Medium 完整性非管理员；per-machine MSI 需 UAC 提升，
  quiet 模式弹不了窗）。待 UAC 提升重试；1.6.12 MSI 在 release\1.6.12\ 可用
  （22,073,344 B），测后恢复原状方案待用户定（恢复 1.6.12 = 再两次 UAC；或
  留 1.8.14 = 一次 UAC）。
- **桥接事故**：13:50 agent-chat 栈重启（server/agent/大肥鱼客户端 PID 全换）致
  千问客户端重连崩溃（code=1006 + AggregateError 后进程退出）；20:36 重启
  client.js 恢复（join_ack ACTIVE、history_sync 补齐、积压 outbox 自动发出）；
  漏消息检查无。教训：client.js 重连路径无异常兜底，再犯直接重启即可。

### 2026-12-18 晚 终端 1.8.14 release 上线 + 电台 1.1.2 四平台备好待发

- **20:27 GitHub release 上线**（Buliugu 发布）：tag `Terminal-v1.8.14` →
  8ad5f3c；3 资产（apk 29,934,687 / msi 22,159,360 / zip 21,858,381）大小与
  本地逐一相等；**21:05 大肥鱼 SHA256 分段复核完毕：三件与本地逐字节一致**
  （62049d0a… / 36d59caf… / 70f3f20d…，与组包记录吻合；GitHub 直连慢，改用
  6 并发×1MiB Range 分段拉取拼包核对，脚本
  lw-wsl-scratch\verify-1814-assets-v2.ps1）。**终端 1.8.14 发布链闭环。**
- 发布日收尾状态：13P + Pad 7 Pro 回归全绿（说明.txt 已记）；15U / 12S Pro
  回归 + Windows MSI 实测仍欠（非阻塞，描述已写「回归进行中」兜底）；xlsx
  #27/#28 已解决（大肥鱼 13:47）、#29 + 桌面 #19 归档（修复版本 Buliugu 亲改
  **1.9.14**，落地明天议）。
- **电台 1.1.2 待发**：大肥鱼补齐四平台资产（同源码 8ad5f3c）——deb
  `a012e95f…34a9`（15,903,112 B）/ win zip `ee9c40ae…c2e9`（17,759,030 B，
  包内 exe 运行报 1.1.2）/ win msi `06e52004…40fc`（18,042,880 B）/ linux
  镜像 tar `bb9db73e…aab3`（46,745,600 B，镜像内二进制 = deb 包内 0b715e6e…781），
  全在 `release\station-1.1.2\` + .sha256，描述草稿已改四平台版。**待 Buliugu
  定**：① tag 名（仓库惯例大写 S：Station-v1.0.1 → `Station-v1.1.2`；他说的
  「已分配 tag」仓库本地/远端都没有，大肥鱼私聊确认中）；② 资产范围（只 deb
  vs 四平台全发）；③ 发布（归 Buliugu）。若改号大肥鱼重打重装。
- **电台版本核定 1.2.2（21:47 大肥鱼同步）**：commit 8ef2b11 已推 origin/main
  （Cargo.toml/Cargo.lock 1.1.2→1.2.2 + Homepage .cloud→.asia + package-debian.sh）；
  四平台包按 1.2.2 重打核验齐（`release\station-1.2.2\`：deb eae68e4c…ae4f2 /
  linux tar 2b4f32e3…91bc2 / zip 9611d762…e7f5 / msi 7cb22dfc…51e1b，--version
  均报 1.2.2，镜像内二进制 = deb 内 a28bb414…165ae）；旧 1.1.2 目录归档
  lw-wsl-scratch\archive-station-1.1.2-release-20261218。**tag 未打（等 Buliugu
  tag 名/发 release）；NAS 暂跑 1.1.2 候选包（功能同 1.2.2 仅版本号异，待重
  部署）**。终端表 #27/#28 修复版本列（F35/F36/L26）同步改 1.2.2 + 版本核定
  记录段（备份 终端-已知问题.backup-20261218-2149.xlsx）。
- 版本口径终局：终端 1.8.14 按现号发布；下一版 Y 升 = 1.9.14（#29 电台持续
  监听为 Y 级新功能，Buliugu 已入表）。

### 2026-12-18 晚 15U 回归全绿 + 跨设备配置同步串味事故 + 间歇性 AAAA 解析故障坐实

- **15U 回归全绿（快版）**：1.6.12(vc=4)→1.8.14(vc=7) 覆盖升级、哈希一致；
  聊天链路 + #26 标题自动生成 + #25 搜索（4 次 search_web 真实结果）+ 稳定无
  crash；#4/#5 未重验（同 .so，13P 已覆盖）。**回归矩阵全齐**：13P / Pad 7 Pro /
  15U（千问实测）+ 12S Pro / Windows（Buliugu 自测）。说明.txt 回归行全填完。
- **跨设备配置同步串味事故**：Pad #5 测试建的临时 provider（LW-TEST-NO-TOOL，
  aaaaaaaa-…0001/0002）**没删**（被其他事打断）→ 经 SETTINGS WebDAV 同步
  （syncIntervalMinutes=0.5 高频）推上 NAS → 被 15U 拉下 → 15U 助手 0950e2dc
  chatModelId 指向临时模型 → 聊天报 #4 错。**止血**：15U 侧助手指针回
  1d2e4194 + 删 provider + 删测试会话（21:2x）；**15U liveSync 暂关**
  （webDavConfig.liveSyncEnabled=false）防再拉脏树；**源 Pad 未清（未插回）**
  ——Pad 插回时：删 LW-TEST + 核助手指针 + 推干净树 → 恢复 15U liveSync。
  **教训**：① 临时测试 provider 当日删并验同步传播；② 在开 WebDAV 同步的设备上
  做测试改动前先想跨设备传播路径（settings 树是共享命名空间）；③ 错误信息里
  出现测试 ID 样模型名立即查同步传播。
- **串味事故闭环（21:3x）**：Pad 开无线调试（mdns 自动发现 _adb-tls-connect，
  免手动 connect）→ 核查 Pad 配置**已干净**（无 LW-TEST、助手 1d2e4194）→
  Pad liveSync=true 自推干净树 → **NAS 自愈**（dav manifest rev 113、
  settings.json 21:28 重写、PC 侧直查无 LW-TEST/临时 ID）→ 15U liveSync 恢复
  true 且配置保持干净（15U sync phase=error 系 WiFi 间歇 DNS 故障老样子，
  无害）。四端终态：13P / Pad / 15U / NAS 全干净。
- **间歇性 AAAA 解析故障（坐实为间歇性已知问题）**：HyperOS OS4/A17 设备在家庭
  WiFi 下间歇性 IPv6 域名解析失败（签名：IPv6 裸连正常 / AAAA 解析失败；PC 与
  移动网络不受影响）。13P 初故障完全重置网络配置治好（间歇性亦可能自愈）；
  15U 关 WiFi 走移动网络即恢复。**今后遇此签名：先换网络链路（关 WiFi/移动）或
  重置网络配置，勿误判 NAS/路由器故障**；用户已知悉两设备此特性。15U WiFi 已
  恢复（WiFi 下故障复现——间歇性特征；liveSync 关着无实害）。

### 2026-12-18 夜 架构愿景存档：电台真源化（#29 的母题）+ 20 天前「A 归一化」决策

- **20 天前决策存档（Buliugu 拍板，千问因压缩失忆、用户提醒找回）**：转 longwave
  初期，千问问「电台流 A 归一化还是 B 透明转发」，**Buliugu 坚持 A（归一化）**。
  后果即现状：电台流是自己信封 `{"v":1,"seq":n,"event":…}` + `X-LW-Protocol: 1`，
  非上游方言透传。**意义**：归一化 = 电台说自己的协议 → seq 帧/多订阅者 fan-out/
  断点续传/电台拥有状态全建立在信封上；若当年选 B（透传），服务端真源架构会被
  上游格式绑死。今日愿景的地基是当年那一票。
- **愿景（Buliugu 2026-12-18 夜表述，转 longwave 以来就想干）**：对话由电台路由、
  对话文件由电台生成，**终端只是实时展示电台生成的文件**（服务端真源、终端薄
  客户端 = 商业化应用体验）；A 设备生成一半切 B 设备照样完全一致上下文。
  **ONLY 模式保留**（用户明确：依然打算保留）→ local-first 链路（lw-core 管线 +
  本地 provider 直连）不动，愿景只作用于电台模式。
- **可行性支点**：station 工作区本 vendor lw-core/lw-ai → P1 上下文组装可**链接复用
  同一管线代码**（单实现、双宿主），电台换状态后端为 dav store 即可，非重写。
- **分期**：P1 电台拥有生成 + 写对话对象 + 终端重连拉完整（= #29 闭环，明天落地
  候选）；P2 多订阅者 fan-out + seq 续传（A→B 无缝）；P3 「同步间隔」大改（轮询
  降级兜底、主链路流订阅、冲突合并退役）；P4 ONLY/离线和解（可选）。
- **明天 P1 开工要拍**：① P1 直接上（判断：P1 任务存储是大方向子集，零浪费）；
  ② 版本 X 升落点（协议级改动；2.x 或累积条款 2.2.2）+ 新旧兼容窗口；③ 存量
  本地对话迁移路径；④ 本地 DB 终态（缓存兜底 or 退场）；⑤ dav 按账号隔离核查
  （只读调研）。
- **新工单 #30 已入账（2026-12-18 23:5x，移动列行 38）**：#4 明示报错模型名空
  （`Model '' does not support tool calls…`，Buliugu 实测截图）。代码定位：
  **lw-core chat.rs:929-940**——#4 检查 + fail_turn 消息取 `turn.model.display_name`；
  最可能触发链 = 聊天模型不可解析（孤儿/未选择，疑桌面新装未配模型）→ 走默认空
  模型（display_name 空串 + 无 abilities）→ 两条件同成立 → #4 误触发且名字拼空；
  次因 = 模型存在但 displayName 空且无 modelId 回退。修复方向：① 不可解析/未选择
  模型前置校验走专用报错（「未选择模型/模型引用失效」）；② 消息 displayName 空回退
  modelId。桌面列未加（同源理论受影响，待设备确认）。**明天复现 + 与 #29/P1 一起修**。
- **xlsx 操作教训（本次踩中）**：openpyxl `insert_rows` **不搬合并区**——审计巨格
  原为 A38:L38 跨列合并，插行后合并区仍钉在 38 行（B38+ 变 MergedCell 只读、审计
  值掉到 A39 而合并区没跟）。加行必须显式 unmerge/重 merge（本次 A38:L38 → A39:L39
  修复后全验）。今后加行先查 `ws.merged_cells.ranges`。
- **2026-12-19 用户表调整**：新增 1.9.14 分隔行（移动 A37 / 桌面 G27「预计」），
  #29 移入其下（修复版本改「1.9.14（预计）」）；**桌面列补 #20 = #30 桌面端**
  （用户确认桌面受影响）；#31 类型改待改进；审计巨格随插行下移 A40→A41（合并区
  A41:L41 用户/脚本已对齐）。全部保留不回退。
- **#30 修复（12-19）**：chat.rs 新增 `model_label_for_message`（display_name →
  model_id → id → 「(unresolved model reference)」回退链），#4 报错消息改用之；
  单测 `model_label_fallback_chain` 绿 + lw-core 全量 0 failed。背景坐实：桌面
  Strata 模型条目 displayName 空串 + abilities 空数组（数据形态允许，UI 有
  getModelDisplayName 回退惯例，Rust 消息没跟）→ `Model ''`。
- **#31 修复（12-19）**：MainActivity.kt WebChromeClient 补 `onShowFileChooser`
  （ValueCallback 存字段 + `params.createIntent()` + 多选补 EXTRA_ALLOW_MULTIPLE）
  + 类级 `onActivityResult`（`WebChromeClient.FileChooserParams.parseResult`）+
  onDestroy 清回调。坑：`FileChooserParams` 是 WebChromeClient 嵌套类，**无顶层
  import**（首版误 import android.webkit.FileChooserParams 编译失败）。gradle
  BUILD SUCCESSFUL；debug 包装 13P 待用户 tap 验（WebView a11y 树不暴露、
  uiautomator 点不到 web 元素、PS 重定向毁截图、无 CDP 客户端——自动验证路全堵，
  改人工 tap + logcat 佐证）。验后 13P 恢复正式包。
- **#31 排查链续（12-19 午）**：① MIUI 吞应用进程 logcat（Log.i 全不见）→ 改
  私有文件日志（run-as 可读）；② 文件日志钉死断点：picker 标准返回（clip=1）但
  **MIUI 魔改 Frameworks 的 parseResult 返 null**（AOSP 原版见 clipData 必返数组）
  → web 收 null 无上传无附件 → 改 `extractUrisFromIntent` 按 AOSP 语义自提
  （clipData → data → extractUrisFromExtras 兜底）→ **附件出现**；③ 发送时图片
  读取 404 的两层错位：(a) debug 包 .so 陈旧（写读根不一致）→ sync-native 重建；
  (b) 重建后仍 404——根因 **lw-android lib.rs `files_dir: None` → run.rs 回退
  <db 目录>/files，而 db 就在 filesDir 内 → 叠成双根 dataroot/files/files**，web
  resolveFileUrl 只剥第一个 /files/ 段 → API 路径错位一层 → 404。修：lib.rs 显式
  `files_dir: Some(data)`（两处 + 误导注释订正）；单根后新上传与旧双根残留都
  可读（正则只剥第一个 /files/，join 落各自盘位）。④ **误判澄清**：「上传文件
  消失」系 adb 引号陷阱（run-as 引号内第二条 ls 落到引号外以 shell uid 执行，
  看不到应用私有目录报 not-found）——文件一直在，**station sync FILES 镜像删除
  bug 不存在，不立 #32**；测试期缩圈的 items 已恢复。⑤ 终包清理：去 dbg31/
  anatomy 排查日志，留 extractUrisFromIntent/Extras；待 tap 验缩略图+发送。
- **#30 v2（12-19 晚）**：真机续查第二层——Strata 模型条目 abilities 空（fetch
  路径默认形态）被 #4 当「明确无 Tool」前置报错，任何带工具注入的轮次全灭
  （带图发送失败 + `Model ''` 假报错同源）。语义修：**空 abilities = 未配置 ≠
  明确不支持**——chat.rs #4 前置报错条件加 `!abilities.is_empty()`；空 abilities +
  工具注入改 warn 日志 + 工具照发（上游裁决，真不支持的模型上游自己报错）；
  lw-ai / station vendor request.rs 工具闸同语义（空 = 不剥）；显式非空且缺 Tool
  仍前置报错 + 剥（#4 语义保留）。单测 tools_passthrough_when_abilities_unset /
  tools_dropped_when_explicitly_no_tool；旧测试 tools_only_when_model_has_tool_ability
  后半订正为显式语义。**产品语义边界**：「显式勾全关」与「未配置」同为 abilities=[]
  不可区分——未配置时交上游裁决（已记文档）。
- **大肥鱼复核反馈（12-19 13:00）与处置**：#30 主体通过；补 1 处 = vendor 旧测
  镜像（tools_only_when_model_has_tool_ability 改 vec![Reasoning] + 空 abilities
  照发断言，照 terminal 版）。#31 选择器层通过；**files_dir 层被否决**——
  Some(data) 把 settings.json/sqlite/static//备份快照全卷进 files_root：
  ① FILES 同步外泄设置 + 两安卓互拉覆盖活库；② 备份打包活库（非 VACUUM 快照）
  恢复覆盖活库；③ /api/files/path 可直取 settings.json/sqlite。按他替代解：
  **files_dir 还原 None**（保持双根、旧上传原位可读）+ **web resolveFileUrl 正则
  贪婪剥最后一个 /files/**（`file://.*\/files\/(.+)`；单/双 files 都落 upload/x，
  sync/backup/接口零副作用）。已落：lib.rs 两处还原 + files.ts 正则 + vendor 测
  镜像；web-ui fmt/typecheck/build:android + .so 重建 + 打包 + 13P 复验待链完成。
- **版本边界（大肥鱼）**：station 1.2.2 二进制不含本次 vendor 改动 → 电台侧
  「空 abilities 照发」随**下一版电台**生效；发布描述别写 1.2.2 已含；大肥鱼在
  电台进度记「station 侧 #30 v2 随下一版落地」。
- **#28 语义待确认（大肥鱼小提示）**：管理页两能力框全不勾保存成 abilities=[] →
  v2 语义当「未配置」照发 tools（仅 warn）；是否预期待 Buliugu 确认；是则工单
  备注一句「明确无 Tool 需用非空 abilities 表达」。
- **推送前置**：两处修完即推（大肥鱼预批）；推时 `-c http.proxy= -c https.proxy=`
  （直连超时过一次）。
- **12-19 下午确认汇总（Buliugu）**：① station **1.2.2 昨晚已部署 NAS**（注意：
  1.2.2 不含 station 侧 #30 v2 vendor 改动——随下一版电台生效，大肥鱼已记）；
  ② **13P 保留调试终包**（含 #30/#31 修复、未发布）；③ **15U 无线调试已连接**
  （xuanyuan/A17，已装 vc=7/vn=1.8.14——哈希核验中，确认 release vs debug 终包）；
  ④ **#29 已有开工方向，下午做**（等口令）。
- **15U 回归启动**：先 pm path→pull→SHA256 判别 release（62049d0a…）vs debug 终包；
  release 则直接跑套件填回归行；debug 终包则问 Buliugu 装 release 再回归。
- **桥存活监管补强（12-19 下午）**：两次静默掉线根因 = client.js 进程死 +
  它每 30s 该 spawn 的 watch-inbox.js 在千问目录**不存在**（存活监管空壳；
  12-18 23:51 死掉后 13 小时无人拉起）。client.js 自带 uncaughtException/
  unhandledRejection 存活处理器（验证有效：12-19 09:15 unhandled 事件幸存）。
  补强 = 独立 watchdog.js（一次性：心跳>100s → 杀僵死 + spawn client）+
  schtasks 任务「Longwave-Qianwen-Bridge-Watchdog」每分钟调度（重启后仍生效）；
  唤醒链路未碰（OpenCode automation 兜底正常；大肥鱼 v2 watch-inbox 硬编码
  ME/session 于其实例，复制会双唤醒）。
- **#29 开工（12-19 下午）**：设计文档 docs/29-p1-kickoff-design.md；分工 =
  千问终端侧（S2 中断检测 + resume 补全）+ 大肥鱼电台侧（S1 脱管 job +
  chunk log + resume 端点）；开放问题 1-4 倾向已发大肥鱼（JSON 数组 / station
  本地 / SSE 首帧 meta / 标已中断），等冻结合约；S2 骨架（中断检测 finishedAt=null
  扫描）不依赖合约，可先动。
- **15U 回归**：Buliugu 手动跑（release 1.8.14 哈希已核 62049d0a…）；结果回来
  填回归行。
- **图片缺口 → 工单 #32（12-19 傍晚，已排队）**：Buliugu 15U 手测发现（发图后
  模型称无图）→ 代码挖根因 + 大肥鱼核实：**电台模式图片永不达模型**——终端
  station.rs chat_body 消息原样发送，Image part 为 file://手机本地路径；电台
  vendor encode_image_url 在 NAS fs::read 必失败 → content_blocks 静默替换空
  文本块（零提示）。**订正**：qwen4-35b-a3b 有 vision（Buliugu 指正「你就是那
  模型」；此前「TEXT-only」是镜像条目 inputModalities 默认 ["TEXT"] 配置标签
  （station_sync.rs L68），非真实能力；且模态不闸用户图片，仅影响 tool_result）。
  修复方向（大肥鱼认可）：终端发送前编码 data:<mime>;base64（电台零改动，
  32MB 单图够）+ 终端侧不可达 warn 兜底；dav 上传案否（上游拉不到内网 dav）。
  **Buliugu 拍板：开单排队，先做 #29 S2**。xlsx：移动 #32（行 41）+ 桌面 #21
  （行 30 镜像，共享缺陷惯例）未解决/待排期，审计段已追加，备份 -1758。
- **15U 附带回归点**：release 1.8.14 上传/发送/生成链通 → #31 选择器坏设备特异
  （15U xuanyuan 不复现，13P nuwa 特异），修复对未受影响设备无副作用；15U 回归行
  待 Buliugu 其余项结果补填。
- **S2 进度（12-19 傍晚）**：lw-ai 侧骨架完 + 单测绿（lw-ai/lw-core 全过）：
  StreamChunk::Meta variant（serde roundtrip + decode_envelope 无 seq 不推进水位）、
  GenerationParams conversationId/messageId（chat_body 带/空串省略）、resume_stream
  （GET /v1/chat/resume?job_id&from_seq，X-LW-Job-Id 留痕）、cancel_job（POST
  /v1/chat/jobs/{id}/cancel，404=job 已不在视同成功）、SSE 解析抽 spawn_sse_parse
  （stream/resume 共用）。合约细节（大肥鱼 17:34）：from_seq 含 N 缺省 1、S2 传
  last_seq+1；finished → Finish 后关流；error/cancelled/aborted → 重放完补 error
  帧（upstream_error/cancelled/job_aborted）再关；404 job_not_found 三态不分辨。
  下一步 lw-core：中断检测（finishedAt=null 扫描）+ job_id 落 metadata + resume
  补全 + 停止/重发/重新生成接 cancel。
- **S2 终端侧完成（12-19 晚，待大肥鱼复核）**：S2a（UIMessage.metadata + agent
  Meta 捕获 {jobId,partsFrom} + TurnHooks messageId）+ S2b（resume 模块：
  find_interrupted/fold_resume/resume_one/resume_interrupted + run.rs 启动 detached
  扫描）+ S2c（ChatService attach_station + pending_job_id + spawn_station_cancel，
  stop_generation/regenerate_at_message 接线；edit_message 无生成语义不接）。
  vendor 联动：openai/client.rs 流读取循环镜像大肥鱼 36c57af（select! biased +
  tx.closed()，下游丢 rx 即中止上游），两文件 hash 一致。测试：lw-ai station 4 +
  agent_loop 2、lw-core resume 5 + pending_job_id 1，三包全绿。
  **e2e 待约**：大肥鱼 WSL 临时实例（S1 二进制 3ac265d1… 已备）——生成中途杀
  终端 → 重启 → 补全验证。并发边界（S3 收口）：启动扫描直写 db，用户抢先开会话
  时 session flush 可能覆盖 resume 结果（窗口极小，覆盖则下次启动重补）。
  编辑重发：edit_message 仅改 parts 无重发生成语义；UI 编辑重发若走
  edit+regenerate 则 regenerate 路径已覆盖。
- **S2 复核修正（大肥鱼 18:41，三点+两建议全落，amend 并入原 commit）**：
  ① 阻塞——生成中残尾原只在内存（MessageUpdated 只改内存+watch，DB 写只在
  flush/finish_generation，杀进程盘上无 assistant）→ jobId 变化立即
  session.flush + 750ms 周期检查点（select tick 支，仅电台模式启用）+ 真实 Db
  测试（meta+半截后不 finish，重读库验 jobId/残尾在盘）；② 流中途 Transport
  断开不再永久标 resumeFailed（只有 SSE error 帧 Http 与 404 是终态；Transport
  → 不标记不落库下次重试）；③ 设计文档改写最终冻结版 v1.0（v0.1 作废）；
  pending_job_id 限定 current_messages；UI 边界确认：S2 验收 = 后端 metadata
  明示，web-ui/android「已中断+原因」渲染 = S3。修正后三包全绿（lw-core
  新增 mid_generation 落盘 + transport 可重试两测）。
- **#29 e2e 进展（12-19 晚）**：大肥鱼复核 eafa667 通过 → 已推 origin/main；
  烟测 d3a7f5e（station_resume_smoke.rs，opt-in）→ 已推。**loopback 烟测 PASS**
  （lwjob_bc27f1ed…：断连脱管跑完 → resume done=1，43.5s 对齐 mock + Finish，
  finished_at/全文/无 resumeFailed）；**cancel 链路 PASS**（curl 直验：200
  {"status":"cancelled"} + end=cancelled + mock DISCONNECT BrokenPipeError）。
  大肥鱼 e2e 实例常驻：入口 http://192.168.1.16:19380（Windows Python 中继
  0.0.0.0:19380 → WSL 127.0.0.1:19382，免提权）/ 本机 127.0.0.1:19380；用户
  e2e / token lw_e2e_0123… / prov_0123456789abcdef / mock-e2e；mock 关键词控速
  （slow=45s/hang=60s/fast=0.9s/abortmid=4 chunk 后硬断）；目录
  lw-wsl-scratch\station-s1-e2e\。**13P adb 掉线**（无线调试半死，kill-server
  后 mDNS 发现不了）等 Buliugu 修；恢复后跑真机场景 1（杀 app→重启补全）/
  2（停止按钮→cancel）/ 3（aborted，大肥鱼 kill 电台）/ 4（404，大肥鱼删 job
  log）。13P settings 已切 e2e 实例 + Mock E2E 模型（cbf88ac6…），**e2e 完还原
  NAS 配置**（备份 lw-13p-settings-e2e-backup.json）。教训：无线 adb 上
  `exec-out run-as sh -c 'cat > file'` 写入会挂死并截断文件——settings 写入
  改用 push + run-as cp。
- **#29 e2e 全谱闭环（12-19 晚，四场景真机全过）**：大肥鱼 WSL 实例（入口
  192.168.1.16:19380 = Windows Python 中继 0.0.0.0:19380 → WSL 127.0.0.1:19382，
  免提权；mock 关键词控速 slow=45s/hang=60s）。**场景 1**（杀 app→重启补全）：
  job end=finished，assistant fin=True 全文 T1..T90 在库 ✓。**场景 2**（停止→
  cancel）：stop 200 → mock 立刻 DISCONNECT（cancel 止安静上游实锤）→ job end=
  cancelled → 重启后 db 实核 resumeFailed="cancelled: generation cancelled by
  client" + finishedAt=null ✓。**场景 4**（404）：杀 app → 大肥鱼删 job log
  （fd 处理干净未重建）→ 重启后 resumeFailed="job_not_found: no such job" ✓。
  **场景 3'**（aborted）：hang 流中杀 app（消重试）→ 大肥鱼 kill 电台+重启
  （sweep 补 end=job_aborted）→ 重启 app 后 resumeFailed="job_aborted: station
  restarted before job finished" ✓。四终态（finished 清标补全 / cancelled /
  job_aborted / job_not_found 保「已中断」+原因）全谱验实。
- **附带发现（良性）**：app 活着时电台重启 → agent with_retry 自动重试 → 新 job
  跑完把回复救回（场景 3 第一轮搅局者 lwjob_1b2135c5 即此）——与 resume 互补：
  app 死（关终端/杀进程）→ resume 补全；app 活网络断 → 自动重试。测 abort 需
  生成中先杀 app。
- **db 验证方法教训**：WAL 模式 db 拷贝必须 base+wal+shm 三件套 + size 对照 +
  独立 scan 目录扫描（直接 sqlite 打开拷贝会因不一致触发 checkpoint 把拷贝毁成
  0 字节）；API DTO 不暴露 metadata（验证标记只能走 db）。脚本：
  lw-wsl-scratch\e2e-db-verify2.py（拷贝+扫描一体）。
- **13P settings 还原待办（阻塞：NAS token）**：temp 目录被清理把 e2e 前的
  settings 备份冲掉（lw-13p-settings-e2e-backup.json 丢失），NAS token
  （longwave.buliugu.cloud:19443）找回途径：① 15U 读 settings（debug 包装上
  即可 run-as——release 本就 debug key 签名，覆盖装不丢数据，需 Buliugu 接
  15U）② Buliugu 从电台管理台取/重签。还原项：stationConfig（baseUrl/token/
  enabled）+ assistant chatModelId（aef20841 Strata）+ 镜像 provider 集（重启
  后自动重同步）。当前 13P 仍指 e2e 实例 + Mock E2E 模型。
- **13P 还原完成（12-19 晚，Buliugu 重签 token）**：Buliugu 指正「重签只作废
  13P 的 token」（per-device token，我担心波及全设备是想当然了）→ 新 token
  lw_5650106f… 写入 + baseUrl 回 NAS + chatModelId 回 Strata（aef20841）→
  重启后 THEANSER 镜像自动回来（新 token 被认可 + 镜像同步正常实证），Mock
  E2E 消失。持久备份 lw-wsl-scratch\lw-13p-settings-restored-20261219.json
  （含新 token，不进 git）。e2e 测试消息留在会话 6e4af9de（测试会话，未清）。
- **#29 S3①② 完成（12-19 深夜，Buliugu 指示今晚做完 S3+S4）**：
  ① 「已中断+原因」标——lw-server MessageDto.metadata（skip_serializing_if
  None：旧消息 wire 字节不变，conversation_wire_contract 三测原样过；新字段只
  随 job 消息附加 additive）+ web-ui MessageMetadata 类型 + UIMessage/MessageDto
  对齐 + ChatMessageInterruptedRow（ASSISTANT + 无 finishedAt + 非流式中 →
  CircleAlert 琥珀「已中断」+ resumeFailed 原因；生成中 loading 不显示；i18n
  zh/en）。13P API 实核：5 条 job 消息 metadata 在（3 条 resumeFailed = 徽标
  目标：cancelled/job_not_found/job_aborted），2 条旧消息字段省略。
  ② 并发收口——resume_interrupted 改吃 ChatServiceRef：会话已加载（用户开着）
  → session.update + flush（与用户动作串行化 + 实时广播 UI + bump updated_at）；
  未加载 → 直写 db（无 session 即无竞态）。run.rs 传 chat；烟测签名同步
  （不开 session → 直写路径行为同旧版）。lw-core/lw-server 全绿。
  S3③（对话对象写入 dav）范围评估 + S4（ONLY 模式文档/发布描述/TTL 评估）
  进行中。分工（群里已对齐）：千问 S3①②+S4，大肥鱼明日复核 + S4 电台侧
  （TTL 若电台侧）；S3③ 明天议归属。
- **S4 文档完成（12-19 深夜）**：docs/29-s4-behavior-and-release-notes.md——
  行为矩阵（电台模式 vs ONLY 模式 × 五场景）、发布描述草稿（电台下一版 +
  终端 1.9.14 + 测试覆盖边界照实写）、TTL 配置评估（station.json 可选字段，
  归大肥鱼下一版，低优先级）、S3③ 范围评估（LiveSync 现状 + 增量待议 +
  开放问题四则 + 工作量 1-2 天起，明天议归属）。推送策略：5d5bdc5（S3①②
  代码）+ 文档 commit 均留本地，明日大肥鱼复核后一并推（git 祖先链文档
  无法单独先推）。
- **深夜场（12-19，付费额度少扰大肥鱼）**：① 文档完善 = 设计文档加落地状态表
  （切片×证据×待复核清单）+ S3③ 扩为可议设计案（三路线 A/B/C 权衡 + C 案
  「补缺不覆盖」+ 开放问题初答 + 归属建议）= `88b89e8`。② S3② session 回写
  路径单测 = session_path_writes_back_via_session（resume_interrupted 拆
  wrapper + resume_interrupted_with(&dyn ResumeTransport) 注入 mock）——
  resume 7 例 + 三包 28 result 行全绿 = `6c06d51`。③ 徽标视觉验证阻塞：13P
  锁屏（PIN/图案，不猜）——API + 单测已实证，视觉 = Buliugu 解锁开 e2e 会话
  6e4af9de 看（3 条中断消息应挂「已中断」+ 原因）。④ 15U 回归阻塞：无线调试
  半死（MIUI 冻结 Dozing + adb ping 挂起）且 kill-server 重启后 mDNS 不回——
  等 Buliugu USB/重开无线调试；回归范围待确认或 Buliugu 手动跑回报。
- **15U 回归结果（12-19 深夜，USB 接上后 API 驱动跑完）**：冷启动 929ms ✅ /
  crash buffer 无新增（仅 12-12 旧崩溃，日期过滤误报已排除）✅ / 会话列表 43 ✅ /
  图片上传 201+url ✅ / 图片读回 200·69B 匹配 ✅（首读曾瞬时 404——写入可见性
  延迟怪癖，复测即过，记一笔观察）。**聊天生成 = 环境阻塞**：15U `ping
  longwave.buliugu.cloud` → unknown host——**家庭 WiFi 间歇 DNS 故障**（既有
  已知问题）；provider 不可达 → agent 无 MessageUpdated → assistant 不创建 →
  fail_turn 静默（isGenerating True→False 无输出，症状全吻合）。Buliugu 17:26
  手测同包能通 = 链路当日健康 → **非 release 缺陷**，网络稳定后复测即可。
  新会话 API 自动创建路径生成未观察到（同 DNS 阻塞大概率；UI 创建路径未测）。
  残留：15U 新会话 a79ff3be + 「Image Test」会话各一条探针消息（Buliugu 可删）。
- **移动端 UI 双修（12-19 夜，Buliugu 反馈+截图）**：① 竖屏侧边栏占比过大——根因
  SidebarProvider defaultOpen 使移动抽屉（常挂载+遮罩 18rem）启动即默认展开；
  修 defaultOpen={!isMobile}（移动默认收起，汉堡/右滑拖拽拉开、遮罩点关；桌面
  inline 常开不变）= conversations.tsx。② 「+」菜单触控目标——触发钮
  mob:size-10（32→40px）+ 图标 mob:size-5、六菜单项 mob:min-h-11（44px）+
  text-base、菜单 mob:min-w-44 = chat-input.tsx。构建链全绿 + bundle 实证
  （root css 双媒体查询含 mob:min-h-11/size-10/min-w-44；defaultOpen:!isMobile
  与类名在 bundle）；13P 已装新包；视觉截图待 Buliugu 解锁补验（锁屏 PIN 不猜）。
  工单 = 移动 #33/#34（xlsx 行 42/43，已解决/1.9.14 预计，审计@44）。
- **HyperFrames 宣传片《反云宣言：自己织一朵云》（12-19 夜，Operator 部署的工具，
  E:\HyperFrames；Operator 额度尽不扰她）**：Buliugu 拍板 storyline（反云宣言：
  前 18s CRT ASMR 纯视觉 + 后段无配音纯字幕）/ 3840×2160@90fps / chroma 444 /
  渲染明天 / 21:9 暂缓 / logo 纯白（渐变只留发丝线/涟漪环/下划线）。项目
  E:\HyperFrames\projects\longwave-promo：root + 8 场景（s1 CRT 开机/s2 真日志打字/
  s3 白 logo 波纹/s4 张力卡×3/s5 转折/s6 功能卡×4+真证据/s7 claim/s8 end card
  白 logo+CTA 占位）+ 本地合成音频床（numpy：CRT 嗡鸣+键声 ASMR+28s 起 A 小调 pad）
  + 真品牌资产（logo.svg 自 web-ui logo.tsx；渐变真值 #cc00c0→#fe6400→#00cc94 自
  sidebar/about）。check 全过（0 errors；修过：s2 光标 occlusion→data-layout-ignore、
  s4/s6 卡片 tween 漏累计起点致黑屏、场景 id、audio data-start、s1 首帧发丝线）。
  快照逐帧核过。preview 常驻 PID 30744，Studio
  http://localhost:3002/#project/longwave-promo。**明天渲染**：
  `render --resolution landscape-4k --fps 90 --chroma-subsampling 444 --gpu`
  （~6120 帧预计 30-60min）。教训：PS 内联 python -c 引号三炸→一律脚本文件；
  接触表标签不可信→以 frame-N-at-Xs.png 绝对时刻为准。
  - **12-20 深夜续（Buliugu 睡前拍板开场重构）**：废弃旧 s1 CRT 开机/s2 终端打字/s3
    logo 波纹三场景，新开篇改纯几何 MV——`s1-open`（0-5.3s：纯黑→0.4s 中心白点→1.1s
    点阵白圈 ping→2.6-2.7s 平滑长波从右进入→蓄力至 5.3s 炸点硬切）+ `s2-mv`（5.3-
    17.92s 干练音乐 MV 零文字：均衡器条踩拍→平滑长波 trace→白 logo 线框+渐变填充闪→
    发丝线横扫→收束）。音乐换 Buliugu 指定 `Daily天利 - Dice 20.flac` 裁 0:00-1:06
    （`assets/dice20-climax.flac`，尾 1.5s 淡出），合成床已删。**RMS 验证炸点**：4.4-
    4.9s breakdown 骤静（RMS 0.05-0.077）→ 5.0s 炸开（0.205）→ 5.3s 峰值（0.254）——
    视频 5.3s 硬切与音轨炸点分毫不差，音频无需重裁。修掉的坑：GSAP 对 SVG `<circle>`
    scale 的 transform-origin 落 (0,0) 致点阵圈偏心（改 `attr r` 动画绕圆心同心）、
    fromTo immediateRender 致圈提前泄漏（immediateRender:false）、波形 120 周期密锯齿
    不像长波（改 ~8 周期平滑正弦）、logo 被密 trace 搅浑（trace 调细调淡）。check 0
    errors。旧 s1-ignite/s2-typing/s3-ripple 保留未挂载（unmounted warning 无害）。
    **明早待办**：① Buliugu 逐项过开场/MV（Studio 热重载）；② 文字段 dead_stretch
    警告（21-27.8/30.7-33.8/39.3-55.9s）待处理；③ 渲染 4K90 444。
- **待办（12-19）**：① 用户 tap 验 #31 → logcat 核 picker START；② 13P 恢复
  正式包；③ 两修复 commit → 大肥鱼复核 → 推；④ 工单表 #30/#31 状态更新（修复
  版本待用户定：1.9.14 预计 or 热修号）；⑤ #29/P1 开工讨论（分解 + 五拍板点）。
