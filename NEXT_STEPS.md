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
- 未推 commits：b8bb939（#35②）、ffd3288（睡前存档 chore）。
- **#35① 持久化 bug 未修**：代码链无缺陷；差决定性探针（设备调字号→读 files/settings.json）；adb/PS 编码坑+探针脚本 `D:\dev\lw-wsl-scratch\probe-load.py`。
- #31/#32/#21/#33 已修+13P 验证；#33 平板态待验（平板被占用画分镜）。13P serial `e81dc0d0`，必带 `-s`。
- 工单表 `D:\dev\终端-已知问题.xlsx`（#35/#22 在 row 44）；写表协议=锁检查→备份→断言→写→验证。
- 群聊 outbox：`D:\dev\lw-wsl-scratch\agent-chat-qianwen\outbox.jsonl`。

## 下轮开场
1. 问用户午睡醒后 #12 左右卷效果是否 OK（他说了"基本"还会再调）。
2. OK → 做 #13（终端 UI 卡片+头顶长波放射弧；挂 37.92s 槽）。
3. 修 BUG 类（#35① 探针等）可直接推进。