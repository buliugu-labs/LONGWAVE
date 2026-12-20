# LONGWAVE 工作笔记（压缩后先读这里）

## ⚠️ 规则（用户拍板，活过压缩）
- **修 BUG 等直接修，不用问用户**；**修 UI、修视频一定要做一步问一下用户**（停下等发话）。
- **不要主动给截图/快照**——预览框在用户副屏，他自己看；省工具调用省上下文（用户 2026-12-21 新规）。
- 推送挂起：b8bb939 及之后未推；**release 不推**（不建 GitHub release/tag）；push 用 `git -c http.proxy= -c https.proxy= push origin HEAD:main`。
- 压缩后重读分镜：`E:\下载\图片笔记.zip` → 解包在 `C:\Users\35600\AppData\Local\Temp\opencode\storyboard\图片\img_001..006.jpeg`（6 图 11 镜）。

## 分镜 11 镜（用户手绘，已读懂）
1. 输入框（框内白线） 2. 框+输入+右下小按钮 3. 放大选择框（不画框只展示） 4. 模型图标+模型名、Material 弹跳切名 5. 画面缩10%移左上、输入/选择框右下滑出 6. 滑至左上展示侧边栏、按钮贴纸粘入、LONGWAVE 字标+彩条（字标在侧边栏块里） 7. 侧边栏大块展示、+新建对话/搜索对话 便签贴纸滑入 8. 侧边栏会话列表（会话用长条代替） 9. 侧边栏满屏长条、滑到底画面缩20%、底部输入框、滑入有形变 10. 保留元素（侧边栏+输入框） 11. 输入文字、键入光标持续居中、画面跟着文字走。

## 视频现状（E:\HyperFrames\projects\longwave-promo，**非 git 仓库**，落盘即安全）
- 预览服务：`node E:\HyperFrames\cli\node_modules\hyperframes\bin\hyperframes.mjs preview --background` → http://localhost:3002（电脑重启会丢，需重拉）。
- 音乐：`assets/dice20-climax.flac`（Dice 20 0:00-1:06，95BPM，beats 标记在 `beats/assets/dice20-climax.flac.json`）。硬切点 5.1s。
- **s1-open**（0-5.1s）：完成。
- **s2-mv**（5.1-17.92s）：logo iris 揭示→淡出→功能演示。**本轮（12-21 深夜）按用户 Paint 版重构**：输入框+选择器包进 `.fd-ui` 面板；输入框左对齐左上（left:12% top:22% width:62%）+ 横线下 + 发送键右；选择器居中；zoom 改**整块 .fd-ui 统一 scale 6**（origin 50% 50%）→ 相对排版不变、文字不穿横线；`.fd-chev` zoom 时 x:-70 内收不贴边；输入框不再淡出。**用户睡前待确认**：副屏看 9-14s 排版/zoom/箭头位置。
- **s3-board**（独立 composition，**未挂主时间轴**）：分镜 1-11 粗剪。本轮修了侧边栏穿框（外壳 overflow:hidden + 内层 .bd-scroll 滚动）、字标移入侧边栏顶、6 根会话条。**用户还没看过这版**。
- 待办：分镜 10/11（打字光标居中、画面跟文字）；s3-board 整合进主时间轴；logo-reveal-lab（index.html 68-83s）去留问用户。
- 渲染命令（就绪后）：`render --resolution landscape-4k --fps 90 --chroma-subsampling 444 --gpu`。
- 快照 CLI 坑：`--composition` 与 `--at` 互斥；s3-board 未挂载时 `--composition` 扫不到（需临时挂 index.html 再撤）。

## 终端现状（D:\dev\LONGWAVE）
- 已提交未推：b8bb939（#35② 滑条移主题页+改名）。
- **#35① 持久化 bug 未修**：代码链全读无缺陷（patch 浅合并→normalize 不丢→persist json 树；display-prefs-sync 应用 CSS var）；差决定性探针（设备上调字号→读 files/settings.json 看存没存）。adb 坑：PS `>` 重定向写 UTF-16；run-as cat 读回怪癖；探针脚本在 `D:\dev\lw-wsl-scratch\probe-load.py`（subprocess 直喂 bytes）。
- #31/#32/#21/#33 已修+13P 验证（13P 装 vc=7 vn=1.8.14）；#33 平板态待验（平板被用户占用画分镜）。
- 13P serial `e81dc0d0`，多设备必带 `-s`；MIUI 吞 Log.i → run-as 私有文件。
- 工单表 `D:\dev\终端-已知问题.xlsx`：#35/#22 在 row 44；写表协议=锁检查→备份→断言前态→写→验证，禁 blind insert_rows。
- 群聊 outbox：`D:\dev\lw-wsl-scratch\agent-chat-qianwen\outbox.jsonl`（@提及才回、中文、≤3 连发）。

## 下轮开场
1. 问用户 s2-mv 本轮排版/zoom 是否 OK（他睡前没确认）。
2. OK → 做分镜 10/11；不 OK → 按反馈调。
3. 修 BUG 类（#35① 探针等）可直接推进。