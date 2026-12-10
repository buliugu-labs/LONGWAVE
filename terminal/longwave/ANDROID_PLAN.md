# Longwave 安卓版计划（2026-12-09 定稿并开工，进度见各步标注）

## 目标
给 **Longwave（Rust 重写版）** 做 Android 客户端。**不是**编 rikkahub-master 的 Kotlin 原版 App（用户已明确否决该方向）。

## 已定决策
- **包名 `com.buliugu.longwave`**（用户拍板：有 buliugu.cloud/.asia 域名+备案，走传统 com. 风格；用户与原版开发者无关，GitHub/HF 名 Buliugu）
- 应用名 Longwave，versionName 1.0.0 / versionCode 1，debug 先交付
- 数据布局对齐桌面版：`<filesDir>/settings.json`、`<filesDir>/longwave.sqlite`、`<filesDir>/files/`；自立门户，不导入 RikkaHub 数据
- 服务器随进程生灭：Application.onCreate 起服（MainActivity 重建不影响），无 nativeStop 常规路径

## 架构
```
Longwave.apk
├── Kotlin 壳（longwave/android/，单 Activity + WebView，无 androidx 依赖）
│     Application：assets/static 解压到 filesDir/static → NativeBridge.nativeStart(filesDir, staticDir) → port
│     MainActivity：WebView 载 http://127.0.0.1:<port>，console 转发 logcat（tag LongwaveWeb），debug 开 chrome://inspect
└── liblw_android.so（crates/lw-android，cdylib + jni 0.21 手写 #[no_mangle] 入口）
      nativeStart/nativeStop → tokio runtime（静态槽持有）→ lw_server::start(ServerConfig)
```

## 步骤进度
1. ✅ `rustup target add aarch64-linux-android x86_64-linux-android`；`cargo install cargo-ndk`（4.1.2）
2. ✅ lw-server 抽 `run::start(ServerConfig) -> ServerHandle`（run.rs；ServerHandle 带 port + 优雅关停 oneshot）；main.rs 变薄壳；**232 测试全绿**；提交 fd0acfa
3. ✅ 新 crate `crates/lw-android`：JNI 入口 `Java_com_buliugu_longwave_NativeBridge_nativeStart/nativeStop`（jni 0.21.1 的 `#[jni]` 宏不存在，改手写 `#[no_mangle] extern "system" fn` + `mut env: JNIEnv<'local>` 直收，官方文档模式）；llvm-nm 验证符号正确
4. ✅ 交叉编译 `-t arm64-v8a` 一次过（1m24s）：sys-locale/ring/SQLite-C 全部无坑；产物 25.7MB（未 strip，留符号好查崩溃；嫌大可 `[profile.release] strip=true`）
5. ✅ Gradle 工程 `longwave/android/`：AGP 9.4.0 + Gradle 9.6.0（腾讯镜像，缓存复用）+ **AGP 9 内置 Kotlin（无 kotlin.android 插件，装了反而报错）**；compileSdk release(37)+minorApiLevel 2、minSdk 26、targetSdk 37；assets 94 文件（=release/Longwave/static 逐一对拍一致）；jniLibs/arm64-v8a/liblw_android.so；INTERNET + network_security_config 仅放行 127.0.0.1/localhost 明文
6. ✅ debug APK 已出：`release/Longwave-1.0.0-android-arm64-debug.apk`（28.4MB，V2 调试签名，94 assets + 18.1MB strip 后 so；构建 43s）→ 待用户手机实测（问是否 adb 连机）

## 环境
- NDK **r28b**：`D:\dev\android-sdk\ndk\28.1.13356709`；SDK 根 `D:\dev\android-sdk`（platforms android-37.0/37.2、build-tools 37.0.0、platform-tools 37.0.3、cmdline-tools 24.0=新 Android CLI：`android.exe --sdk=<root> sdk install "<pkg>"`）
- JDK 21：`C:\Program Files\Java\jdk-21.0.11`；Gradle 发行版缓存：gradle-9.6.0-bin ✅
- 构建脚本（TEMP\opencode）：build_android_so.ps1（cargo-ndk）、build_apk.ps1（gradlew）、scaffold_android.ps1（wrapper/assets/so 拷贝）

## 源码布局（2026-12-09 源码收编后）
- **前端源码 `longwave/web-ui/`**（从归档区收编入 git；单源码树 + 响应式分叉策略：移动端优化用 Tailwind `md:` 断点和移动专属组件，同一份构建产物 PC/安卓通用）
- 构建管线：`pnpm install` 一次 → `pnpm build:android`（react-router build + scripts/sync-android.mjs 同步到 android assets）；PC 静态 = `pnpm build` 后手动取 `build/client`
- 原归档区 `D:\dev\rikkahub-master-archive\web-ui` 退役，以仓库内为准
- **静态资源指纹**：Assets.kt 用 assets/static/index.html 的 SHA-256 做解压标记（不再是版本号）——同号覆盖安装也能触发重解压，开发期改前端装机不再需要 pm clear

## 踩坑记录
- AGP 9.0+：`org.jetbrains.kotlin.android` 插件被禁（内置 Kotlin 支持），声明即报错；rikkahub 主工程 plugins 里也没有它
- AGP 9.4 compileSdk 新 DSL：`compileSdk { version = release(37) { minorApiLevel = 2 } }`（不是整数）
- jni 0.21.1 无 `#[jni]` 宏；手写入口直接收 `mut env: JNIEnv<'local>`（FFI-safe 透明包装）
- PS 5.1 内联命令吞 `$var`/`$_` → 一律 -File 脚本
- **AssetManager.list() 对文件路径在新版 Android 返回空数组而非 null**：只判 null 会把 assets 文件全建成空目录（HyperOS 实测白屏根因）；Assets.kt 已改 `isNullOrEmpty()`
- HyperOS 侧载第三方 APK 需开发者选项开「USB 安装」，否则 `INSTALL_FAILED_USER_RESTRICTED`
- **targetSdk 35+ 强制 edge-to-edge**：WebView 内容顶到状态栏底下（顶栏按钮被时钟压住点不到）；且 **WebView 无视 View padding**，须外套 FrameLayout、insets padding 加容器上（MainActivity 已修）
- **静态资源版本标记陷阱**：`.lw-static-version` 只认 versionName+Code，同号覆盖安装不会重新解压 assets → 手机上跑旧前端。改前端后要么 `pm clear`，要么升版本号
- web-ui 侧栏品牌彩条原写死 `w-[315px]`（桌面 21rem 面板），手机抽屉 18rem 装不下会溢出到遮罩；已改 `w-[calc(100%+13px)]` 自适应（源码在归档区 web-ui，非 git）
- **Android 16 (targetSdk 36) 返回分发默认切到 OnBackInvokedDispatcher**：`enableOnBackInvokedCallback` 缺省即 true，传统 `onBackPressed()` 重写**静默失效**——表现为设置页返回手势直接 finish 回桌面（测试机 Xiaomi 13 Pro / Android 16 / HyperOS V816 实测）。修法：manifest 显式 `android:enableOnBackInvokedCallback="false"` + `onBackPressed()` 里先问 web 桥（`window.__lwNativeBack`，见 `app/lib/native-back.ts`：转场反放/关抽屉认领返回，native 带 300ms 看门狗兜底 history 后退/退出）；转场反放的落点导航用 history idx 精确回退（`settings-zoom.tsx`），不在栈里留陈旧条目（提交 32658ca + 返回桥后续提交）
- **WebView localStorage 按 origin（scheme+host+port）隔离，服务端随机端口 = 每次重启全丢 UI 持久化**：两端壳都 `port: 0` 让系统挑口 → `http://127.0.0.1:<随机口>` 每次启动不同 origin → 语言/主题/设置宫格折叠态等 localStorage 持久化重启即失效（leveldb 有写入但新 origin 读不到，极易误判成"没写盘"）。修法：固定端口 39321（lw-android `FIXED_PORT` + src-tauri `start_sidecar` 先试固定口、握手失败回退随机口），origin 稳定后持久化自然生效。排查口诀：**持久化"随机失效"先怀疑 origin 变了**

## 遗留/待决
- rikkahub-master 已归档 `D:\dev\rikkahub-master-archive`（web-ui 源码在其中）；工作区已改名 `D:\dev\LONGWAVE`（用户手动完成）
- Windows V1.0 已交付（提交 2b104bd/8b01668/8a1a086）；桌面冒烟实例可能还开着
- 后续候选：启动图标（现在系统默认）、x86_64 模拟器目标、release 签名、web-ui 移动端适配审查（web-ui 是桌面布局，手机 WebView 下侧栏/输入区体验待实测）
