# Longwave 安卓版计划（2026-12-09 定稿，待开工）

## 目标
给 **Longwave（Rust 重写版）** 做 Android 客户端。**不是**编 rikkahub-master 的 Kotlin 原版 App（用户已明确否决该方向）。

## 架构
```
Longwave.apk
├── Kotlin 壳（单 Activity + WebView，~300 行）
│     启动：assets/static 解压到 filesDir → JNI nativeStart() → WebView 载 http://127.0.0.1:<port>
└── liblw_android.so（新 crate lw-android：cdylib + jni crate）
      复用 lw-server 全部路由/聊天/同步/备份（安卓禁 exec 侧车二进制，故编 so 进壳进程）
```

## 侦察结论（已验证，勿重查）
- lw-core/lw-ai/lw-server **零** `cfg(windows)`/winapi，全可移植 Rust
- reqwest 用 **rustls**（无 OpenSSL 交叉编译坑）；唯一 C 依赖 = rusqlite bundled SQLite（NDK clang 可编）
- `lw-server/src/main.rs` 仅 211 行，服务器组装全在其中；已支持 `--port=0` + 绑 127.0.0.1，stdout 打 `LONGWAVE_PORT=<port>` 握手行
- lw-server 另有 lib.rs（导出 api/AppState/ChatState/FilesState）；src 下还有 ai_icon.rs、error.rs、files.rs、api/

## 步骤
1. `rustup target add aarch64-linux-android x86_64-linux-android`；`cargo install cargo-ndk`
2. lw-server：main.rs 组装逻辑抽到 lib `run` 模块 → `start(ServerConfig) -> anyhow::Result<u16>`（返回实际端口）；main.rs 变薄壳，Windows 行为不变（cargo test 回归）
3. 新 crate `crates/lw-android`（cdylib，crate-type 加进 workspace）：JNI `nativeStart(dataDir, staticDir) -> port` / `nativeStop()`，内部起 tokio runtime 线程调 lw_server::run
4. 交叉编译 `-t arm64-v8a`（模拟器再加 x86_64）。**风险点**：rusqlite bundled C、ring/rustls、`sys-locale`（唯一存疑，安卓不支持就 cfg 回退）
5. Gradle 工程 `longwave/android/`：复用已缓存工具链（AGP 9.4.0 / Kotlin 2.4.21 / Gradle 9.6 / compileSdk android-37.2 / minSdk 26），WebView 壳 + 首启 assets 解压 + jniLibs/arm64-v8a/liblw_android.so；INTERNET 权限 + 127.0.0.1 cleartext 放行
6. web-ui 静态产物（已构建好的：`release/Longwave/static`，~11MB/96 文件；UI 源码在归档 `D:\dev\rikkahub-master-archive\web-ui`）拷进 APK assets → `gradlew assembleDebug` 出包；用户手机实测（问是否 adb 连机）

## 环境（昨晚已就绪，全部复用）
- NDK **r28b**：`D:\dev\android-sdk\ndk\28.1.13356709`；SDK 根 `D:\dev\android-sdk`（platform 37.2、build-tools 37.0.0、platform-tools 37.0.3、cmdline-tools 24.0=新 Android CLI，注意 `android.exe --sdk=<root> sdk install <pkg>` 语法，分号包名要引号）
- JDK 21：`C:\Program Files\Java\jdk-21.0.11`（用户级 JAVA_HOME 已设）
- 用户级 ANDROID_HOME/ANDROID_SDK_ROOT/Path 已设；Gradle/Maven 依赖缓存已热（rikkahub 首-build 29min 拉齐的）
- D 盘余 171GB

## 遗留/待决
- ~~rikkahub-master 处置~~ **已解决（12-09）**：整树挪到 `D:\dev\rikkahub-master-archive`（非 git 仓库，无历史损失；web-ui 源码在其中，改 UI 时去归档树取）。`src-tauri` 开发期静态路径已改指 `release/Longwave/static`。
- Longwave Windows V1.0 已交付（提交 2b104bd/8b01668/8a1a086，zip 在 release/），桌面冒烟实例可能还开着（TEMP 数据目录）
- 数据目录语义：app 私有 filesDir，自立门户，不导入 RikkaHub 数据
