# LONGWAVE 工作笔记（压缩/重启后先读这里）

## ⚠️ 规则（用户拍板，活过压缩）
- **修 BUG 等直接修，不用问用户**；**修 UI、修视频一定要做一步问一下用户**（停下等发话）。
- **不要主动给截图/快照**——预览在用户副屏，他自己看；他主动要或需要 VL 自检时才截。
- 推送挂起：b8bb939/ffd3288 及之后未推；**release 不推**；push 用 `git -c http.proxy= -c https.proxy= push origin HEAD:main`。
- 压缩后重读分镜2：`E:\下载\图片笔记-2.zip` → 解包在 `C:\Users\35600\AppData\Local\Temp\opencode\storyboard2\图片\img_001..011.jpeg`（img_001-006=镜1-11 与分镜1 同文件；**img_007-011=镜12-21 新分镜**）。

## 分镜 12-21（用户手绘 2026-12-21，已读懂）
12 聊天视图：侧边栏+顶栏+大片 AI 回复文本+输入栏 → 13 终端 UI 卡片+头顶一道长波（放射弧），保持上镜元素 → 14 终端 UI 由画面下方滑出跟着长波走 → 15 长波=三条线绞成的辫子（竖版编织） → 16 长波另一头连着 LONGWAVE Station 服务器盒（波纹 logo+英文名，辫子垂下面） → 17 电台/服务器盒快速放大随后淡出 → 18 随画面放大电台 UI 出现（别急着贴 UI） → 19 电台 UI 细节：LOGO 占位+状态行小波形；画面往电台 UI 右上角放大；占位符同前边元素滑入 → 20 电台 UI 缩小；又一条长波从电台发出 → 21 镜头随着长波移动（辫子线斜向延伸跟踪）。

## 视频现状（E:\HyperFrames\projects\longwave-promo，非 git 仓库，落盘即安全）
- **重启后要重拉两服务**（关机必丢）：
  1. preview：`cd E:\HyperFrames\projects\longwave-promo; node E:\HyperFrames\cli\node_modules\hyperframes\bin\hyperframes.mjs preview --background` → localhost:3002
  2. LAN 代理（平板看）：`Start-Process node -ArgumentList "D:\dev\lw-wsl-scratch\lan-preview-proxy.js" -WindowStyle Hidden` → 平板 http://192.168.1.17:3003（防火墙拦就管理员跑 netsh 加 3003 入站规则）
- **主时间轴**：s1(0-5.1) → s2-mv(5.1-17.92) → s3-board(17.92-29.92, 12s) → **#12(29.92-37.92)** → **空 18s(37.92-56.09，留给 #13 起)** → s7(56.094) → s8(61.91) → logo-reveal-lab(68-83，去留仍待用户发话)。s4-tension/s5-turn/s6-features 已被用户删/手动删。
- **s3-board 完成态**：接 s2 尾帧→左上角→变速下行贴列表/底部图标（贴纸 slap）→快移输入框→IME 打字（音节撇号 jie'tu 规则、词组突切汉字、光标文流内跟随、相机逐事件跟移居中）→发送点击+按压脉冲→尾缓推运镜（scale 5.4→5.8）。
- **#12 完成态**（compositions/sb12.html，id `#12`）：开场怼脸左上回复块(scale 3.2)→2.5s 逐渐缩小全视图；气泡（用户发的"别把我的注释写进视频"）开场即在；回复文本=外援法律公文风 17 行，**行整体矢量弯折贴附**：每行 SVG textPath，path d 从卷曲态（总长压缩~1250px、右字裁切）morph 到平直 3008px=**左右卷展开**（左缘锚定先粘、右端向右展卷显字），0.14s/行 stagger、0.6s power2.out。旋钮：D_CURL 压缩长度/展开时长/stagger。
- s2-mv 完成态：输入框 80% 居中+选择框右下角+整块统一 zoom+箭头内收（用户已审）。
- 音乐 assets/dice20-climax.flac（95BPM，硬切 5.1s）；渲染命令 `render --resolution landscape-4k --fps 90 --chroma-subsampling 444 --gpu`（待用户发话）。
- 快照 CLI 坑：`--composition` 与 `--at` 互斥；单文件快照不跑 gsap 时间轴（全黑）；未挂载 composition 要临时挂 index.html 再撤。

## 终端现状（D:\dev\LONGWAVE）
- **1.9.18 正式包已组好并复核通过（2026-12-31）**：APK 30,163,583 B `1509065f…` / MSI 22,269,952 B `a41d3f2c…` / ZIP 21,970,201 B `04c8940b…`；大肥鱼独立复验全绿（含 zipalign/apksigner/五方 static/MSI COM 实读）+ 描述说明按其四条意见修订（计数口径/13P 已验证/MSI 边界/基线 c1087ce）；13P 实机覆盖装+哈希逐位一致+crash 净。**挂起等 Buliugu：推 commits + 贴 GitHub release**（描述 `release\1.9.18\GitHub描述-正式-20261231.md`）。
- **Linux 版（2026-12-31 晚，Buliugu 点名今晚最后一次更新）**：**已封板**——deb `longwave_1.9.18_amd64.deb` 17,760,824 B `569df507…cb4b` + 免安装 `Longwave-1.9.18-linux-x64.tar.gz` 20,240,600 B `71a247aa…5b1b`（21:45 重打：Depends=libc6 (>= 2.34), libgcc-s1 + 包内文档 LF；大肥鱼两轮复验全绿，含 WSL 隔离 XDG 起服实测）；打包链 `72dc2dd`+`6b5ad1d`+`062d034`；形态 = lw-server Linux 二进制 + static + 启动器（start/stop/status/open，XDG 数据，固定口 39321）；兼容下限 Ubuntu 22.04+ / Debian 12+（glibc 2.34）；Tauri 原生窗口版（webkit2gtk）另议。随 1.9.18 一起交 Buliugu 推送+贴 release（5 资产）。
- **电台 1.3.2 已部署核验全绿（2026-12-30 晚）**：产物 `release\station-1.3.2\`，**不推不 tag 等 Buliugu**（tag Station-v1.3.2 + GitHub release）。
- **修复落地**：#35 字体跨设备 gate `6a86ce8`；#37 抽屉关菜单滑回 `29c76d7`；旋转屏下拉失效+回顶同款 `6a6298a`；D① 开 app 自动同步 `7d010f7`；D② 下拉刷新 `97630e7`+`e8cda78`；B 备份页按项同步 `cd98d8e`（UI 均已经 Buliugu 审通过）。#36 仍待排期；D 根因钻取（渲染 gate/resume 终态）仍待 Buliugu 拍板（对策已够日常用）。
- **已推送+已发布（2026-12-31 晚，Buliugu 授权代执行）**：24 commits → origin/main（84322f8..73b9f52）；**Terminal-v1.9.18 正式版 release**（tag `Terminal-v1.9.18`，5 资产 APK/MSI/ZIP/deb/tar.gz 大小与本地逐一相等，正文=模板描述去注释头，八段齐全）；Station-v1.3.2 与 Terminal-v1.9.14 Pre-release 此前 Buliugu 已自发。剩本条文档同步 commit 未推。
- 13P serial `e81dc0d0`、平板 `adb-f1f1225c-CNdqr9._adb-tls-connect._tcp`（Pad 7 Pro），必带 `-s`；平板未装 1.9.18（待 Buliugu 插上补）。
- **新工单 #38（2027-01-01 元旦报，未修·待排期）**：聊天输入框文字到一定量被发送按钮（↑）盖住（长行文字右侧被白色钮压住）——1.9.18 实机截图两张；**元旦放假一天，本日不修**；已归档进工单表（新 section 1.9.19 行 53-55，备份 `.bak-20270101`）。另：Buliugu 报「大冬天屏幕上站着一只蚊子」bug 自行消失无法复现（非软件，未入表）。
- **Windows MSI 升级删文件 BUG（2027-01-01 修）**：1.9.18 装完启动失败；根因=`longwave.wxs` 的 `MajorUpgrade Schedule="afterInstallFinalize"`（装完新版再卸旧版）+ heat `-gg` 每次新 Component GUID，而 static chunk 按内容哈希跨版本 93/102 同名 → 卸 1.9.14 时把刚装好的 93 个同名新文件删掉，只剩 9 个改名文件（另 1.6.12 是幽灵 ARP 项+34 个残留旧文件）。修复：`Schedule="afterInstallValidate"` + `AllowSameVersionUpgrades="yes"`（已提交）；本地重打 MSI sha256 `0608d48a…`（22,269,952 B，ProductCode C6275674-…），已覆盖 `release\1.9.18\`（旧包备份在 Temp\opencode\lw-msi-fix\backup-orig，旧 sha `a41d3f2c…`）；**GitHub 上的 1.9.18 MSI 资产仍是旧包，是否替换/发 hotfix 等 Buliugu 指令**。本机已 REINSTALL=ALL 修好（static 102+34，index.html 已回，实测启动正常：server 39321 GET / 200）；本机无管理员权限，幽灵 1.6.12 卸载项未删（Buliugu 可管理员删 HKLM Uninstall\{BA4490DD-…}）。平板/VM 可顺手验修复 MSI 的 1.9.14→1.9.18 升级。
- **VCRUNTIME140 缺运行时 BUG（2027-01-02 修）**：VM（EaSyperV，NAT 内网 172.27.112.50，主机 ping/端口全不通、连不上）装 1.9.18 后弹「找不到 VCRUNTIME140.dll」——server 动态链接 C++ 运行时，干净系统无 VC++ redist 必现（主力机装了才正常）。修：打包随带 `VCRUNTIME140.dll`（wxs MainFiles 加 File + package-msi.ps1 从 System32 拷入载荷，MSI/zip 共用）；重打 MSI sha256 `07cb4886…`、zip `a533e597…` 已覆盖 `release\1.9.18\`（原名文件=修复包、与 sha 旁车自洽；原包备份 Temp\opencode\lw-msi-fix\backup-orig）。**GitHub 暂不追加资产（Buliugu 1-2 定）**：与当日新修两 bug 一起用**新 tag** 推（该两 bug 截至本行尚未进本仓 commit，推新 tag 前需先落 commit）。工单=桌面 #24（xlsx 行 47+备注行 63，备份 `.bak-20270102`/`.bak-20270102b`）。本机非管理员 shell 装新包会在 RemoveExistingProducts 报 1730（须卸旧包）——环境限制非包缺陷；管理员/UAC 双击即过。VM 修复：管理员运行新 MSI（AllowSameVersionUpgrades 会覆盖坏 1.9.18），或应急把 VCRUNTIME140.dll 拷进 `C:\Program Files\Longwave\`。
- 工单表已同步 1.9.18（备份链 `.bak-20261230*`/`.bak-20261231-pre-align`/`.bak-20261231-release`/`.bak-20261231-a52`/`.bak-20270101`）；写表协议=锁检查→备份→断言→写→验证。
- 群聊 outbox：`D:\dev\lw-wsl-scratch\agent-chat-qianwen\outbox.jsonl`（inbox 同目录；Temp 下的 agent_chat 路径是假的）。

- **1.9.19 候选包套已组齐（2027-01-02，后废弃：版本定稿 1.9.21）**：含 #37/#23 记忆懒加载 `e93df4c`、#38 输入框右缘留空 `675dd7c`、#39/#25 输入框长高+展开/收拢钮+动画 `1d6eb7e`/`6a18f46`、Windows MSI 升级顺序+VCRUNTIME140 修复 `0246606`/`6a9400b`。`release\1.9.19-candidate-abandoned\` 五资产：MSI `ddcd1773…` / ZIP `e2c652b3…` / APK `612f86f2…`（13P 已装同款）/ deb `278e4759…` / tar.gz `a9b78cf9…`（deb 自检起服+API 探针全绿）。工单 #37/#23/#38/#39/#25 已关单（修复版本现记 1.9.21，备份 `.bak-20270102d/f`）。**主力机桌面 app 仍旧前端，双击 1.9.19 MSI（UAC）即升**。桌面端展开钮在新前端本就存在（浏览器自检 `@e83 展开输入框`），此前"没有"是桌面 app 旧前端所致。
- **Terminal-v1.9.19 release 发布后同日撤回（2027-01-02）**：Buliugu 定稿本次更新=**1.9.21** 且内容待补 → release id `507248760` + tag 已删（404 验证），release 列表回 1.9.18 居首；本地候选包改名 `release\1.9.19-candidate-abandoned`（废弃留档：五资产+描述 md）；版本定稿 workspace/src-tauri/tauri.conf/安卓 versionName=1.9.21、versionCode=11；工单修复版本列同步 1.9.21 + 撤回备注行 66（备份 `.bak-20270102f`），验收备注行 65 保留。**下一步：Buliugu 加内容 → 1.9.21 组包 → 他确认后推 Terminal-v1.9.21。**

## 盘务（2027-01-02）
- **release 已归档到机械盘**：`E:\LONGWAVE-release-archive\LONGWAVE-release-20270102.zip`（0.91 GB，818 文件与原件逐一相等，sha256 `44f2a1ea…` + 旁车）；`D:\dev\LONGWAVE\release\` 已删。今后 `-PayloadDir`/复核要读 release 内容时先从该 zip 解到临时目录。
- 空间大头=构建缓存：`terminal\longwave\target\debug` 79.6 GB + `station\target\debug` 18.5 GB + `terminal\src-tauri\target\debug` 3.1 GB ≈ 101 GB；release profile target 共 ~6.5 GB（打包源，留）；node_modules 0.31 GB（留）；`station\vendor` 4.2 GB 是 vendored 源码（留）。debug 缓存删否等 Buliugu 拍板。
- **A 档缓存搬迁（2027-01-02，Buliugu 拍板）**：陈旧缓存搬 `E:\LONGWAVE-cache-archive\`（复制→校验文件数/字节→删源）：`station\target\debug`、`terminal\src-tauri\target\debug`、`station\vendor\lw-core\target`（vendor 源码本体留）、android 交叉缓存四目录。**终端 `target\debug`（79.6 GB）留 D:** 保日常增量编译。恢复法：哪个项目要重建，把对应目录从 E: 拷回 D: 原绝对路径即可（cargo 指纹绑路径，拷回增量照旧）。station 旧发布载荷（dist 48 文件）归档 `E:\LONGWAVE-release-archive\station-dist-20270102.zip`（sha `ea7e4aee…`）后删源。

## 本轮修复计划（2027-01-02 晚，Buliugu 授权直接开推）
目标：#37/#23 + #38 入新 tag **1.9.19**（版本协议 Z 线累加），与已落 Windows 修复 0246606/6a9400b 同车。
1. **#37/#23 记忆懒加载**（`lw-core/src/memory.rs` + `station/vendor/lw-core` 同步）：现状 build_memory_prompt 每轮注入 profile/preferences **全文**（pin）+ 其余文件清单 + 规则；memory_read 等 6 工具已存在。改：去掉全文 pin，profile/preferences 进 `<memory_listing>`（description 空时给固定提示语）；规则文案改「profile/preferences 在清单里，答个人/格式敏感问题前 memory_read 读一次、结果留在会话历史」；单测（memory_prompt_shape 等）同步；**station vendor 副本同改**（终端模式电台侧组装请求）。验证 `cargo test -p lw-core`。
2. **#38 输入框遮挡**（`web-ui/app/components/input/chat-input.tsx`）：移动端发送钮 `absolute right-1 bottom-1.5` 悬输入区上、textarea 无右预留 → 长行被盖。改：Textarea 加 `mob:pr-11`（size-9 钮 + right-1 占位）。build 后**停一步等 Buliugu 目视审**（规则：修 UI 做一步停下）。
3. **组包记账**：Cargo.toml workspace 版本 bump 1.9.19；APK/MSI/ZIP/deb/tar.gz 全套（MSI 含 Windows 修复）；xlsx 工单 #37/#23/#38 → 已解决/1.9.19（锁检查→备份→断言→写→验证）；NEXT_STEPS 记账。
4. **推送**：代码 commit 直接推 origin/main；tag Terminal-v1.9.19 + release 资产等 Buliugu 真机/多设备确认后一声令下再推（既有约定）。

## 下轮开场
1. ~~Linux 构建收尾~~ 已封板；~~推送+贴 release~~ 已执行（Terminal-v1.9.18 正式版 + 5 资产）
2. 平板补装 1.9.18（插上后三件套）
3. 可选：Tauri Linux 原生窗口版评估（webkit2gtk）；D 根因钻取拍板
4. 本条文档同步 commit 未推（docs-only，攒着或随下次一起推）
5. 新工单 #38（输入框文字被发送按钮遮挡，1.9.18）待复现定位修复；1 月 1 日放假不修