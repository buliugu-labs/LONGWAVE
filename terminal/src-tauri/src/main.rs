//! Longwave Windows 壳（极简版）。
//!
//! 职责（对齐 RUST_MIGRATION_PLAN.md「Tauri 壳」节）：
//! 1. 拉起 `longwave-server.exe`（`--port=0` 随机口），按 stdout 握手行 `LONGWAVE_PORT=` 拿端口；
//! 2. WebView 窗口指 `http://127.0.0.1:<port>/`（web-ui 由 server 的 ServeDir 供给，壳零前端）；
//!    `drag_drop_enabled(false)`：Tauri 原生 DnD 会吃掉 HTML5 拖放上传；
//! 3. 托盘常驻（打开/退出）；关窗行为读 server 的 `GET /api/settings/desktop-state`
//!    （ASK 弹确认 / TRAY 隐藏 / QUIT 退出）；
//! 4. 单实例锁（二次启动聚焦已有窗口）；退出时杀 sidecar 子进程。
//!
//! UI/logo 是占位（System.Drawing 画的圆角 "L"），按设计稿替换不影响本文件结构。

// Release 必须是 GUI 子系统：否则双击启动时 Windows 给壳本身分配控制台黑窗，
// 且进程存活期间不关闭（托盘常驻时永远不关）。壳有了控制台还会连累 sidecar——
// CREATE_NO_WINDOW 对"父进程已挂控制台"的子进程不生效，server 会跟着继承/自建控制台。
// debug 构建保留控制台便于看日志（cfg_attr 只在非 debug 生效）。Tauri 官方模板标配。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::Value;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, RunEvent};
use tauri_plugin_dialog::DialogExt;

/// sidecar 句柄（None = server 进程已退出，此时壳必须跟着退）
struct Sidecar(Mutex<Option<Child>>);

static PORT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0);

/// web 侧退出确认桥是否已挂载（挂载后壳才把关闭请求交给自绘 Dialog）
static WEB_CLOSE_BRIDGE_READY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
fn shell_close_bridge_ready() {
    WEB_CLOSE_BRIDGE_READY.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// web 自绘退出确认框的选择回传：quit = 完全退出，tray = 留在后台（系统托盘）
#[tauri::command]
fn shell_close_decision(app: AppHandle, action: String) {
    match action.as_str() {
        "quit" => app.exit(0),
        "tray" => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.hide();
            }
        }
        _ => {}
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app);
        }))
        .manage(Sidecar(Mutex::new(None)))
        .invoke_handler(tauri::generate_handler![
            shell_close_bridge_ready,
            shell_close_decision
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let (child, port) = start_sidecar()?;
            if !attach_kill_on_close_job(&child) {
                eprintln!("[lw-shell] job object attach failed, orphan-guard disabled");
            }
            PORT.store(port, std::sync::atomic::Ordering::Relaxed);
            *app.state::<Sidecar>().0.lock().unwrap() = Some(child);

            // sidecar 死亡看门狗：server 挂了壳没有存在意义
            let wd = handle.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(1000));
                let dead = {
                    let sidecar = wd.state::<Sidecar>();
                    let mut guard = sidecar.0.lock().unwrap();
                    match guard.as_mut() {
                        Some(c) => match c.try_wait() {
                            Ok(Some(_)) => {
                                *guard = None;
                                true
                            }
                            _ => false,
                        },
                        None => true,
                    }
                };
                if dead {
                    eprintln!("[lw-shell] sidecar exited, shutting down");
                    wd.exit(0);
                    break;
                }
            });

            let url = format!("http://127.0.0.1:{port}/")
                .parse()
                .expect("valid loopback url");
            // 窗口本体在 tauri.conf.json 声明（dragDropEnabled:false 只存在于窗口配置，
            // builder 没有该 setter）：配置置 create=false，这里 from_config 手动建，
            // 才能挂上导航钩子。站内导航留在 WebView；外链（关于页的 GitHub/官网、
            // 对话里的引用链接等）交给系统默认浏览器——否则主 WebView 会自己导航走，
            // 整个应用变成网页且没有地址栏可回。
            let cfg = app
                .config()
                .app
                .windows
                .iter()
                .find(|w| w.label == "main")
                .ok_or("main window declared in config but missing")?
                .clone();
            let win = tauri::WebviewWindowBuilder::from_config(&handle, &cfg)?
                .on_navigation(|target| {
                    if is_internal_url(target) {
                        true
                    } else {
                        open_external(target);
                        false
                    }
                })
                .on_new_window(|target, _features| {
                    open_external(&target);
                    tauri::webview::NewWindowResponse::Deny
                })
                .build()?;
            win.navigate(url)?;
            win.show()?;

            build_tray(&handle)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                handle_close(window.app_handle().clone());
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to build Longwave shell")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                kill_sidecar(app);
            }
        });
}

// ---------------------------------------------------------------------------
// 导航策略：站内留 WebView，外链交系统浏览器
// ---------------------------------------------------------------------------

/// 站内页面（本机回环 server 与初始化空白页）留在 WebView。
fn is_internal_url(url: &tauri::Url) -> bool {
    match url.scheme() {
        "http" | "https" => matches!(
            url.host_str(),
            Some("127.0.0.1") | Some("localhost") | Some("::1") | Some("[::1]")
        ),
        "about" | "data" | "blob" => true,
        _ => false,
    }
}

/// 外链交给系统默认浏览器。Windows 走 rundll32（不经 cmd，URL 里的 `&` 不会被
/// 当命令分隔符二次解析）；其他平台交给 xdg-open。
fn open_external(url: &tauri::Url) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url.as_str()])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("xdg-open").arg(url.as_str()).spawn();
    }
}

// ---------------------------------------------------------------------------
// sidecar 生命周期
// ---------------------------------------------------------------------------

/// 开发期路径假设（生产打包后用 env LONGWAVE_SERVER/LONGWAVE_STATIC_ROOT 或同目录约定覆盖）：
///   shell exe  = src-tauri/target/debug/lw-shell.exe
///   server exe = longwave/target/debug/longwave-server.exe
///   static     = release/Longwave/static（web-ui 构建产物；前身参考仓库已彻底删除）
fn resolve_paths() -> Result<(PathBuf, PathBuf, PathBuf, PathBuf), String> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")); // .../src-tauri
    let repo = manifest.parent().ok_or("no repo dir")?.to_path_buf();

    let server = if let Ok(p) = std::env::var("LONGWAVE_SERVER") {
        PathBuf::from(p)
    } else if cfg!(debug_assertions) {
        repo.join("longwave/target/debug/longwave-server.exe")
    } else {
        std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("longwave-server.exe")
    };
    if !server.exists() {
        return Err(format!("longwave-server.exe not found: {}", server.display()));
    }

    let static_root = if let Ok(p) = std::env::var("LONGWAVE_STATIC_ROOT") {
        PathBuf::from(p)
    } else if cfg!(debug_assertions) {
        repo.join("release/Longwave/static")
    } else {
        std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("static")
    };
    if !static_root.join("index.html").exists() {
        return Err(format!("web-ui static root invalid: {}", static_root.display()));
    }

    // 数据目录与 Kotlin 版默认对齐（%APPDATA%\Longwave），便于无缝接管既有数据
    let data_dir = std::env::var("LONGWAVE_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("Longwave"));
    std::fs::create_dir_all(&data_dir).map_err(|e| e.to_string())?;

    Ok((
        server,
        static_root,
        data_dir.join("settings.json"),
        data_dir.join("longwave.sqlite"),
    ))
}

/// 固定服务端口：WebView 的 origin（scheme+host+port）决定 localStorage 隔离，
/// 随机口会让语言/主题/设置宫格折叠态等 UI 持久化每次重启全丢。被占则回退随机口
/// （降级：该次丢持久化，功能正常）。与 lw-android 的 FIXED_PORT 同一约定。
const FIXED_PORT: u16 = 39321;

fn spawn_sidecar_with(port: u16) -> Result<(Child, u16), Box<dyn std::error::Error>> {
    let (server, static_root, settings, db) = resolve_paths()?;

    let mut child = {
        let mut cmd = Command::new(&server);
        cmd.arg("--static-root")
            .arg(&static_root)
            .arg("--settings")
            .arg(&settings)
            .arg("--db")
            .arg(&db)
            .arg(format!("--port={port}"))
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        // GUI 壳下别弹 console 黑窗
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        cmd.spawn()?
    };

    let stdout = child.stdout.take().ok_or("sidecar has no stdout")?;
    let actual = BufReader::new(stdout)
        .lines()
        .map_while(Result::ok)
        .find_map(|l| l.strip_prefix("LONGWAVE_PORT=").map(|p| p.trim().to_string()))
        .and_then(|p| p.parse::<u16>().ok())
        .ok_or("no LONGWAVE_PORT handshake from sidecar")?;
    Ok((child, actual))
}

fn start_sidecar() -> Result<(Child, u16), Box<dyn std::error::Error>> {
    // 先试固定口；sidecar 绑不上会带着错误退出（拿不到握手行），杀掉换随机口重试
    match spawn_sidecar_with(FIXED_PORT) {
        Ok(pair) => Ok(pair),
        Err(e) => {
            eprintln!("longwave: port {FIXED_PORT} unavailable ({e}), retrying on ephemeral port");
            spawn_sidecar_with(0)
        }
    }
}

fn kill_sidecar(app: &AppHandle) {
    if let Some(mut child) = app.state::<Sidecar>().0.lock().unwrap().take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Windows Job Object：sidecar 进 job（KILL_ON_JOB_CLOSE），句柄进程存续期间故意不关。
/// 正常退出走 kill_sidecar；taskkill /F、崩溃等暴力路径下内核关进程句柄 → job 最后引用
/// 归零 → sidecar 连坐被杀，绝不留孤儿。
#[cfg(windows)]
fn attach_kill_on_close_job(child: &Child) -> bool {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    static JOB: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return false;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        let raw: HANDLE = child.as_raw_handle() as HANDLE;
        let assigned = ok != 0 && AssignProcessToJobObject(job, raw) != 0;
        if !assigned {
            CloseHandle(job);
            return false;
        }
        JOB.store(job as isize, Ordering::Relaxed); // 故意泄漏：进程死时内核代为关闭触发连坐
        true
    }
}

#[cfg(not(windows))]
fn attach_kill_on_close_job(_child: &Child) -> bool {
    false
}

// ---------------------------------------------------------------------------
// 关窗行为（值从 server 读，壳不持有设置）
// ---------------------------------------------------------------------------

fn handle_close(app: AppHandle) {
    let port = PORT.load(std::sync::atomic::Ordering::Relaxed);
    let behavior = fetch_desktop_state(port)
        .and_then(|v| v["desktopCloseBehavior"].as_str().map(String::from))
        .unwrap_or_else(|| "ASK".into());
    match behavior.as_str() {
        "QUIT" => app.exit(0),
        "TRAY" => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.hide();
            }
        }
        // ASK（含未知值兜底）：优先让 web 用应用自己的 Dialog 弹退出确认；
        // web 桥未就绪（页面还没加载完/JS 挂了）才退回原生确认框兜底。
        _ => {
            if WEB_CLOSE_BRIDGE_READY.load(std::sync::atomic::Ordering::Relaxed) {
                if let Some(w) = app.get_webview_window("main") {
                    if w.eval(
                        "window.__lwShellRequestClose && window.__lwShellRequestClose()",
                    )
                    .is_ok()
                    {
                        return;
                    }
                }
            }
            let app2 = app.clone();
            app.dialog()
                .message("退出 Longwave，还是留在后台（系统托盘）？")
                .title("退出 Longwave")
                .buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancelCustom(
                    "退出".into(),
                    "留在后台".into(),
                ))
                .show(move |ok| if ok { app2.exit(0) });
        }
    }
}

/// 一次性裸 HTTP GET（loopback、无 TLS），不为壳引 http client 依赖
fn fetch_desktop_state(port: u16) -> Option<Value> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream.set_read_timeout(Some(Duration::from_millis(1500))).ok()?;
    stream
        .write_all(b"GET /api/settings/desktop-state HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .ok()?;
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).ok()?;
    let body = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| &buf[i + 4..])?;
    serde_json::from_slice(body).ok()
}

// ---------------------------------------------------------------------------
// 托盘 + 窗口聚焦
// ---------------------------------------------------------------------------

fn build_tray(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let show = MenuItem::with_id(app, "show", "打开 Longwave", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
    let icon = tauri::include_image!("icons/tray.png");
    TrayIconBuilder::with_id("main")
        .icon(icon)
        .tooltip("Longwave")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            // 左键双击回窗口（对齐 Kotlin 壳行为）
            if let TrayIconEvent::DoubleClick { .. } = event {
                show_main(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(())
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.set_focus();
    }
}
