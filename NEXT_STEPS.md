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
- **1.9.14 发布节奏（Buliugu 拍板）**：今晚照发 GitHub **Pre-release**（Buliugu 自己贴描述勾选；草稿 `release\1.9.14\GitHub描述-正式-20261230.md` 已按模板重写）；**明天正式版**等 A+B+D 三件做完；版本号按协议看最终清单（基准 1.9.15 / 轻中度累加 1.9.18 / Y 级大功能 1.10.15）。包：APK 30,111,575 B ee189f4e… / MSI 22,245,376 B 9adf4e84… / ZIP 21,947,876 B 09ce6901…；13P 已装 + 哈希一致 + vc=8/vn=1.9.14 + 冷启动 452ms + crash 净。
- **电台 1.3.2 已部署核验全绿（2026-12-30 晚）**：Buliugu sudo dpkg + 大肥鱼复核（dpkg 1.3.2 / 二进制哈希 5422f286… / 服务 active / healthz 三处 ok / 数据无损 / chat-jobs/ 已建）。生产 job log `lwjob_269fcd4f4387d46d` 服务端干净（seq 无缺号、单 reasoning + 单 text、end finished）→ #29 截断/停止修好确认。产物在 `release\station-1.3.2\`，bump `d6a99aa`，**不推不 tag 等 Buliugu**（tag Station-v1.3.2 + GitHub release）。
- **#35 根因 = 跨设备覆盖（Buliugu 确认：三台安卓都 1.9.14 仍互盖）**，修复进行中（A）：推送前判本机字体改没改、没改不推字体只拉取。实现 = 本地脏标记 `fontSyncDirty`（settings_patch 置位；推送剥除、拉取本地优先）+ **未脏时推送 payload 字体键回填电台现值**（推送是整对象 PUT，直接剥键会删电台字体值——比 Buliugu 原话多一步的安全变体）。探针证据：13P release 1.9.14 上 patch fontSizeRatio=1.25+fontWeight=700 → 强杀重启 → t+3s/t+33s 读回都在、还原成功；LiveSync idle 无错 → 本地持久化链没缺陷。**已完成并提交 `6a86ce8`**：lw-core/lw-server 测试全绿（新增 font_sync_tests 3 例）。
- **B（备份页同步项，范围已定=前者）**：备份内容区加按项同步开关/状态（设置/会话/附件分开 + 各项上次同步时间）；UI 改动做一步停一步等审。未开工。
- **D（#29 显示诡异）**：现象 = 15U 发千字任务→关 15U→平板打开显示「正在思考」且时间累计。机制假设 = 未完成 assistant 消息被渲染成流式占位 + resume 尾随电台活 job。对策（Buliugu）= 开 app 自动同步一次 + 侧边栏下拉刷新；根因钻取方案已提交等 Buliugu 决定。四终态复验候着（大肥鱼）。
- 未推 commits（origin/main=84322f8，领先 8 个）：b8bb939、ffd3288、01ad8d6、1676f89、a971283、dcd6ed3、d6a99aa、5855ad1；**release 不推**。
- 13P serial `e81dc0d0`、平板 `adb-f1f1225c-CNdqr9._adb-tls-connect._tcp`（Pad 7 Pro），必带 `-s`。release 包非 debuggable → run-as 探针不可用，走 settings/patch + SSE `/api/events` 快照路线（脚本 `C:\Users\35600\AppData\Local\Temp\opencode\probe35.py` / `probe35b.py`）。
- **今晚追加 commits（2026-12-30，均不推）**：`6a86ce8`（#35 字体同步 gate）、`7d010f7`（D① 开 app 自动同步一次）、`97630e7`（D② 侧边栏下拉刷新，**UI 待审**）、`cd98d8e`（B 备份页按项同步开关 + 各项上次同步时间，**UI 待审**）。未推清单现 13 个。
- 工单表 `D:\dev\终端-已知问题.xlsx` 已同步 1.9.14 + 今晚记录（备份 `.bak-20261230`/`.bak2`/`.bak3`/`.bak-20261230-night`）；写表协议=锁检查→备份→断言→写→验证。
- 群聊 outbox：`D:\dev\lw-wsl-scratch\agent-chat-qianwen\outbox.jsonl`。

## 下轮开场
1. ~~提交 A（字体同步 gate）~~ 已提交 `6a86ce8`；待真机验证（可选：装新包后双设备互推验证字体不再互盖）
2. ~~做 B（备份页按项同步开关/状态，UI 停一步等审）~~ 已提交 `cd98d8e`（引擎 item_last_sync 随 baseline 持久化 + sync/status 暴露 + 备份内容按项行 UI）——**等 Buliugu 视觉审查**
3. D① 开 app 自动同步一次已提交 `7d010f7`；D② 侧边栏下拉刷新已提交 `97630e7`——**D② 等 Buliugu 视觉审查**
4. 等 Buliugu 对 D 根因钻取拍板（仅对策已做完；渲染 gate / resume 终态待决）
5. 明天组正式版包（版本号按最终清单定：基准 1.9.15 / 轻中度累加 1.9.18 / Y 级 1.10.15）+ 大肥鱼复核 + Buliugu 发 GitHub