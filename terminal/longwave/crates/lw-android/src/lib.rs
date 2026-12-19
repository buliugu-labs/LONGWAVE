//! lw-android：Longwave 安卓 JNI 壳。
//!
//! 安卓禁止 exec 侧车二进制，所以 lw-server 编成 `liblw_android.so` 进壳进程。
//! Kotlin 壳（com.buliugu.longwave）在 Application 阶段调 `nativeStart` 起服，
//! WebView 加载 `http://127.0.0.1:<port>`；进程死亡即服务消亡，无孤儿问题。
//!
//! 数据布局对齐桌面版（src-tauri resolve_paths）：
//!   <dataDir>/settings.json  <dataDir>/longwave.sqlite  <dataDir>/files/
//!
//! JNI 入口命名对应 Kotlin：
//!   com.buliugu.longwave.NativeBridge.nativeStart(String, String): Int
//!   com.buliugu.longwave.NativeBridge.nativeStop(): Unit

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use jni::objects::{JClass, JString};
use jni::sys::jint;
use jni::JNIEnv;

/// 已启动服务器的持有槽：runtime 必须与 handle 同寿（spawn 的任务跑在 runtime 上）。
struct ServerSlot {
    #[allow(dead_code)]
    runtime: tokio::runtime::Runtime,
    handle: lw_server::ServerHandle,
}

static SLOT: OnceLock<Mutex<Option<ServerSlot>>> = OnceLock::new();

/// 固定服务端口：WebView origin 决定 localStorage 隔离（详见 nativeStart 内注释）。
/// 桌面壳（src-tauri）用同一约定，两端同机并存时后起的一方自动回退随机口。
const FIXED_PORT: u16 = 39321;

fn slot() -> &'static Mutex<Option<ServerSlot>> {
    SLOT.get_or_init(|| Mutex::new(None))
}

/// stdout/stderr 在安卓上被 logcat 接管（tag System.out/System.err），fmt 输出可直接 adb 看。
fn init_tracing() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(
                tracing_subscriber::EnvFilter::try_from_default_env()
                    .unwrap_or_else(|_| "info,lw_server=debug".into()),
            )
            .try_init();
    });
}

fn fail(env: &mut JNIEnv, msg: String) -> jint {
    let _ = env.throw_new("java/lang/RuntimeException", msg);
    -1
}

/// 起服（幂等：重复调用直接返回既有端口）。
/// data_dir = Kotlin filesDir；static_dir = 已解压的 web 静态根。
/// 返回实际端口；失败抛 RuntimeException 并返回 -1。
#[no_mangle]
pub extern "system" fn Java_com_buliugu_longwave_NativeBridge_nativeStart<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    data_dir: JString<'local>,
    static_dir: JString<'local>,
) -> jint {
    // 快路径：已起服
    {
        let guard = slot().lock().unwrap();
        if let Some(s) = guard.as_ref() {
            return s.handle.port() as jint;
        }
    }
    init_tracing();

    let data_dir: String = match env.get_string(&data_dir) {
        Ok(s) => s.into(),
        Err(e) => return fail(&mut env, format!("bad dataDir arg: {e}")),
    };
    let static_dir: String = match env.get_string(&static_dir) {
        Ok(s) => s.into(),
        Err(e) => return fail(&mut env, format!("bad staticDir arg: {e}")),
    };
    let data = PathBuf::from(&data_dir);
    if let Err(e) = std::fs::create_dir_all(&data) {
        return fail(&mut env, format!("create data dir {}: {e}", data.display()));
    }

    let cfg = lw_server::ServerConfig {
        static_root: PathBuf::from(&static_dir),
        settings: data.join("settings.json"),
        db: data.join("longwave.sqlite"),
        // 保持 None（回退 = <db 目录>/files = filesDir/files 双根）：files_dir=filesDir 会把
        // settings.json/sqlite/static//备份快照全卷进 files_root——FILES 同步外泄设置、备份
        // 打包活库、/api/files/path 取 sqlite（大肥鱼复核 12-19 ①②）。双根与 URL 错位改在
        // web 侧解：resolveFileUrl 贪婪剥最后一个 /files/（web-ui lib/files.ts），单/双 files
        // 都落 upload/x，旧上传原位可读、sync/backup/接口零副作用。
        files_dir: None,
        // 自立门户：不导入 RikkaHub 数据（无 legacy 参数）
        import_pb: None,
        import_legacy_db: None,
        // 固定端口：WebView 的 origin（scheme+host+port）决定 localStorage 隔离，
        // 随机口会让语言/主题/设置宫格折叠态等 UI 持久化每次重启全丢。被占则回退
        // 随机口（降级：该次丢持久化，功能正常）。
        port: FIXED_PORT,
    };

    let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => return fail(&mut env, format!("tokio runtime: {e}")),
    };
    let handle = match rt.block_on(lw_server::start(cfg)) {
        Ok(h) => h,
        Err(e) => {
            tracing::warn!("lw-android: port {FIXED_PORT} unavailable ({e:#}), retrying on ephemeral port");
            let mut retry = lw_server::ServerConfig {
                static_root: PathBuf::from(&static_dir),
                settings: data.join("settings.json"),
                db: data.join("longwave.sqlite"),
                files_dir: None,
                import_pb: None,
                import_legacy_db: None,
                port: 0,
            };
            match rt.block_on(lw_server::start(retry)) {
                Ok(h) => h,
                Err(e2) => return fail(&mut env, format!("server start: {e2:#}")),
            }
        }
    };
    let port = handle.port();
    tracing::info!("lw-android: server up on port {port}");
    *slot().lock().unwrap() = Some(ServerSlot { runtime: rt, handle });
    port as jint
}

/// 停服（优雅关停）。进程退出路径用不到，留给调试/测试。
#[no_mangle]
pub extern "system" fn Java_com_buliugu_longwave_NativeBridge_nativeStop<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    if let Some(mut s) = slot().lock().unwrap().take() {
        s.handle.shutdown();
        drop(s); // runtime 随槽释放，worker 线程收尾
    }
}
