//! M4 step7：会话端点字节级对拍（Kotlin 靶子沙箱实录 vs Rust replay）。
//! fixture = tests/fixtures/kotlin/conv_recordings/（2026-12-02 录自 18121 沙箱实例），
//! 快照 DB = conv_db_snapshot.sqlite(+wal)：录制全序列跑完后的最终态。
//! 因此每个用例必须**无状态依赖**：读端点直接对拍；动作端点幂等（updateAt 不 bump，
//! 由 detail_empty.bin == config_noop_200.bin 字节恒等证明）。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Method, Request};
use axum::Router;
use http_body_util::BodyExt;
use lw_ai::agent::AiProvider;
use lw_ai::provider::types::{GenerationParams, OpenAiConfig, ProviderError, TextGenerationResult};
use lw_ai::ui::{StreamChunk, UIMessage};
use lw_core::db::Db;
use lw_core::import::{import_legacy_db, migrate_legacy_settings};
use lw_core::{ChatService, SettingsStore};
use lw_server::{api, AppState, ChatState};
use serde_json::{json, Value};
use tower::ServiceExt;

/// serde_json 开 preserve_order 后对象键 = 输出序；拿它断言键序等价于断言字节前缀
fn first_object_keys(v: &Value) -> Vec<String> {
    v.as_object().unwrap().keys().cloned().collect()
}

const RICH: &str = "0dfc0e35-c133-4f17-ac17-85e32abe310f";
const EMPTY: &str = "66f3e3ab-024d-4976-aa37-f5764d5b431e";
const MID: &str = "3b623140-fef6-4e97-aec5-951c9c34de1a";
const MISS: &str = "bbbbbbbb-0000-0000-0000-000000000002";
const ZERO: &str = "00000000-0000-0000-0000-000000000000";

fn rec_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/kotlin/conv_recordings")
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(rec_dir().join(format!("{name}.bin")))
        .unwrap_or_else(|e| panic!("fixture {name}.bin: {e}"))
}

/// 回放库 = 录制时的同一状态：导入 conv_db_snapshot（Room schema → v1 schema）
async fn replay() -> Router {
    let dir = std::env::temp_dir().join(format!("lw-wire-{}", uuid::Uuid::new_v4()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // 快照 db 与 wal 成对复制到临时路径，rusqlite 打开时自动回放 WAL
    let legacy = dir.join("legacy_snapshot.sqlite");
    std::fs::copy(rec_dir().join("conv_db_snapshot.sqlite"), &legacy).unwrap();
    std::fs::copy(
        rec_dir().join("conv_db_snapshot.sqlite-wal"),
        dir.join("legacy_snapshot.sqlite-wal"),
    )
    .unwrap();

    let target = Db::open(&dir.join("longwave.sqlite")).unwrap();
    let stats = import_legacy_db(&legacy, &target).unwrap();
    assert!(stats.conversations > 15, "快照导入行数异常: {stats:?}");

    let seed = migrate_legacy_settings(&std::fs::read(rec_dir().join("conv_settings.pb")).unwrap())
        .unwrap();
    let store = SettingsStore::open(&dir.join("settings.json"), seed)
        .await
        .unwrap();

    let app_state = Arc::new(AppState {
        settings: store.clone(),
        db: target.clone(),
    });
    // 本文件对拍的所有用例都不触发生成（无 API key），provider 只作编译装配
    let chat = ChatService::new(Arc::new(target), store, Arc::new(NoProvider));
    let chat_state = Arc::new(ChatState {
        app: Arc::clone(&app_state),
        chat,
    });
    Router::new().nest(
        "/api",
        api::api_routes()
            .with_state(Arc::clone(&app_state))
            .merge(api::chat_api_routes().with_state(Arc::clone(&chat_state))),
    )
}

struct NoProvider;

#[async_trait]
impl AiProvider for NoProvider {
    async fn stream_text(
        &self,
        _c: &OpenAiConfig,
        _m: &[UIMessage],
        _p: &GenerationParams,
    ) -> Result<
        tokio::sync::mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>,
        ProviderError,
    > {
        Err(ProviderError::http("wire contract must not generate"))
    }

    async fn generate_text(
        &self,
        _c: &OpenAiConfig,
        _m: &[UIMessage],
        _p: &GenerationParams,
    ) -> Result<TextGenerationResult, ProviderError> {
        Err(ProviderError::http("wire contract must not generate"))
    }
}

async fn call(app: &Router, method: Method, path: &str, body: Option<&str>) -> (u16, Vec<u8>) {
    let mut builder = Request::builder().uri(format!("/api{path}")).method(method);
    let req = match body {
        Some(b) => {
            builder = builder.header("content-type", "application/json");
            builder.body(Body::from(b.to_string())).unwrap()
        }
        None => builder.body(Body::empty()).unwrap(),
    };
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    (
        status,
        res.into_body().collect().await.unwrap().to_bytes().to_vec(),
    )
}

/// 用例名 → 录制时 HTTP 状态码（与 record_conv3/4 输出逐行核对）
fn want_status(name: &str) -> u16 {
    match name {
        "detail_notfound"
        | "delete_notfound"
        | "title_missing_404"
        | "folder_badid"
        | "folder_otherassistant"
        | "regenerate_badmsg"
        | "fork_badmsg"
        | "delete_msg_baduuid"
        | "config_badmodel_404"
        | "select_badnode_404"
        | "regen_title_missing" => 404,
        "title_blank_400"
        | "detail_baduuid"
        | "move_badassistant"
        | "config_unknown_mcp_400"
        | "config_baduuid_400"
        | "injections_unknown_400" => 400,
        "send_badbody_500" => 500,
        "tool_approval_ok" | "edit_badmsg" => 202,
        _ => 200,
    }
}

/// 状态码 + 原始字节双重对拍（字节级 = 键序/转义/小数位全都要一致）
async fn case(app: &Router, name: &str, method: Method, path: &str, body: Option<&str>) {
    let (status, bytes) = call(app, method, path, body).await;
    let expect = fixture(name);
    assert_eq!(status, want_status(name), "{name} 状态码");
    if bytes != expect {
        let got = String::from_utf8_lossy(&bytes);
        let want = String::from_utf8_lossy(&expect);
        let pos = got
            .char_indices()
            .zip(want.chars())
            .find(|((_, a), b)| a != b)
            .map(|((i, _), _)| i)
            .unwrap_or_else(|| got.len().min(want.len()));
        let win = 300;
        let gs = pos.saturating_sub(win / 2);
        let ws = pos.saturating_sub(win / 2);
        panic!(
            "{name} 字节级不等（len {} vs {}），first-diff@{pos}\n  got  @{gs} …{}\n  want @{ws} …{}",
            got.len(),
            want.len(),
            got.get(gs..(gs + win).min(got.len())).unwrap_or(&got),
            want.get(ws..(ws + win).min(want.len())).unwrap_or(&want),
        );
    }
}

// ---------------------------------------------------------------------------
// 读端点：录制与回放共享同一最终态 DB → 必须逐字节相等
// ---------------------------------------------------------------------------

#[tokio::test]
async fn read_endpoints_bytes() {
    let app = replay().await;
    case(&app, "list", Method::GET, "/conversations", None).await;
    case(
        &app,
        "paged_limit3",
        Method::GET,
        "/conversations/paged?offset=0&limit=3",
        None,
    )
    .await;
    case(
        &app,
        "paged_offset9999",
        Method::GET,
        "/conversations/paged?offset=9999&limit=5",
        None,
    )
    .await;
    case(
        &app,
        "detail_rich",
        Method::GET,
        &format!("/conversations/{RICH}"),
        None,
    )
    .await;
    case(
        &app,
        "detail_mid",
        Method::GET,
        &format!("/conversations/{MID}"),
        None,
    )
    .await;
    case(
        &app,
        "detail_empty",
        Method::GET,
        &format!("/conversations/{EMPTY}"),
        None,
    )
    .await;
    case(
        &app,
        "detail_notfound",
        Method::GET,
        &format!("/conversations/{MISS}"),
        None,
    )
    .await;
    case(
        &app,
        "detail_baduuid",
        Method::GET,
        "/conversations/not-a-uuid",
        None,
    )
    .await;
    case(
        &app,
        "search_blank",
        Method::GET,
        "/conversations/search?query=%20%20",
        None,
    )
    .await;
    case(
        &app,
        "search_hit",
        Method::GET,
        "/conversations/search?query=%E6%90%9C%E7%B4%A2",
        None,
    )
    .await;
    case(
        &app,
        "search_noquery",
        Method::GET,
        "/conversations/search",
        None,
    )
    .await;
}

// ---------------------------------------------------------------------------
// 错误分支：不触库改态，错误包络逐字节
// ---------------------------------------------------------------------------

#[tokio::test]
async fn error_branches_bytes() {
    let app = replay().await;
    case(
        &app,
        "send_badbody_500",
        Method::POST,
        &format!("/conversations/{RICH}/messages"),
        Some("not json"),
    )
    .await;
    case(
        &app,
        "title_blank_400",
        Method::POST,
        &format!("/conversations/{RICH}/title"),
        Some(r#"{"title":"   "}"#),
    )
    .await;
    case(
        &app,
        "title_missing_404",
        Method::POST,
        &format!("/conversations/{MISS}/title"),
        Some(r#"{"title":"x"}"#),
    )
    .await;
    case(
        &app,
        "move_badassistant",
        Method::POST,
        &format!("/conversations/{EMPTY}/move"),
        Some(&format!(r#"{{"assistantId":"{ZERO}"}}"#)),
    )
    .await;
    case(
        &app,
        "folder_badid",
        Method::POST,
        &format!("/conversations/{EMPTY}/folder"),
        Some(&format!(r#"{{"folderId":"{ZERO}"}}"#)),
    )
    .await;
    case(
        &app,
        "folder_otherassistant",
        Method::POST,
        &format!("/conversations/{RICH}/folder"),
        Some(&format!(r#"{{"folderId":"{ZERO}"}}"#)),
    )
    .await;
    case(
        &app,
        "regenerate_badmsg",
        Method::POST,
        &format!("/conversations/{RICH}/regenerate"),
        Some(&format!(r#"{{"messageId":"{ZERO}"}}"#)),
    )
    .await;
    case(
        &app,
        "fork_badmsg",
        Method::POST,
        &format!("/conversations/{RICH}/fork"),
        Some(&format!(r#"{{"messageId":"{ZERO}"}}"#)),
    )
    .await;
    case(
        &app,
        "delete_notfound",
        Method::DELETE,
        &format!("/conversations/{MISS}"),
        None,
    )
    .await;
    case(
        &app,
        "delete_msg_baduuid",
        Method::DELETE,
        &format!("/conversations/{RICH}/messages/{ZERO}"),
        None,
    )
    .await;
    case(
        &app,
        "config_badmodel_404",
        Method::POST,
        &format!("/conversations/{EMPTY}/config"),
        Some(r#"{"chatModelId":"b7055fb4-39f9-4042-a88a-0d80ed76cf08"}"#),
    )
    .await;
    case(
        &app,
        "config_unknown_mcp_400",
        Method::POST,
        &format!("/conversations/{EMPTY}/config"),
        Some(&format!(r#"{{"mcpServerIds":["{ZERO}"]}}"#)),
    )
    .await;
    case(
        &app,
        "config_baduuid_400",
        Method::POST,
        &format!("/conversations/{EMPTY}/config"),
        Some(r#"{"chatModelId":"nope"}"#),
    )
    .await;
    case(
        &app,
        "injections_unknown_400",
        Method::POST,
        &format!("/conversations/{EMPTY}/injections"),
        Some(&format!(
            r#"{{"modeInjectionIds":["{ZERO}"],"lorebookIds":[]}}"#
        )),
    )
    .await;
    case(
        &app,
        "select_badnode_404",
        Method::POST,
        &format!("/conversations/{EMPTY}/nodes/{ZERO}/select"),
        Some(r#"{"selectIndex":0}"#),
    )
    .await;
    case(
        &app,
        "regen_title_missing",
        Method::POST,
        &format!("/conversations/{MISS}/regenerate-title"),
        Some("{}"),
    )
    .await;
}

// ---------------------------------------------------------------------------
// 成功动作：对最终态全部幂等（updateAt 不 bump），响应体逐字节
// ---------------------------------------------------------------------------

#[tokio::test]
async fn success_actions_bytes() {
    let app = replay().await;
    // pin 是 toggle（Kotlin:165 注释 + toggleConversationPinned），快照态 isPinned=true
    // 不可幂等重放 → 含完整 DTO 的 config_noop_200 必须在一切破坏性动作之前跑
    case(
        &app,
        "config_noop_200",
        Method::POST,
        &format!("/conversations/{EMPTY}/config"),
        Some("{}"),
    )
    .await;
    case(
        &app,
        "folder_remove_ok",
        Method::POST,
        &format!("/conversations/{EMPTY}/folder"),
        Some(r#"{"folderId":""}"#),
    )
    .await;
    case(
        &app,
        "title_ok",
        Method::POST,
        &format!("/conversations/{EMPTY}/title"),
        Some(r#"{"title":"  fixture 标题  "}"#),
    )
    .await;
    case(
        &app,
        "stop_ok",
        Method::POST,
        &format!("/conversations/{EMPTY}/stop"),
        Some("{}"),
    )
    .await;
    case(
        &app,
        "tool_approval_ok",
        Method::POST,
        &format!("/conversations/{EMPTY}/tool-approval"),
        Some(r#"{"toolCallId":"tc-1","approved":true}"#),
    )
    .await;
    case(
        &app,
        "edit_badmsg",
        Method::POST,
        &format!("/conversations/{RICH}/messages"),
        Some(&format!(
            r#"{{"messageId":"{ZERO}","parts":[{{"type":"text","text":"x"}}]}}"#
        )),
    )
    .await;
    case(
        &app,
        "pin_ok",
        Method::POST,
        &format!("/conversations/{EMPTY}/pin"),
        Some("{}"),
    )
    .await;
}

// ---------------------------------------------------------------------------
// SSE /stream：字节 = HTTP 分帧 + chunked 壳，剥壳后对 frame 序列
// ---------------------------------------------------------------------------

/// 剥 HTTP/1.1 头 + chunked 分帧（stream_*.bin 是 TcpClient 原始抓包）
fn dechunk(raw: &[u8]) -> Vec<u8> {
    let body_at = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("HTTP 头结束")
        + 4;
    let mut data = &raw[body_at..];
    let mut out = Vec::new();
    loop {
        // 跳过分帧间的 CRLF
        while data.starts_with(b"\r\n") {
            data = &data[2..];
        }
        let nl = match data.iter().position(|&b| b == b'\n') {
            Some(i) => i,
            None => break,
        };
        let hex = match std::str::from_utf8(&data[..nl]) {
            Ok(h) => h.trim().split(';').next().unwrap_or("").trim().to_string(),
            Err(_) => break,
        };
        let len = match usize::from_str_radix(&hex, 16) {
            Ok(l) => l,
            Err(_) => break, // 截断的最后一帧（录制限时）忽略
        };
        data = &data[nl + 1..];
        if len == 0 {
            break;
        }
        let take = len.min(data.len());
        out.extend_from_slice(&data[..take]);
        data = &data[take..];
    }
    out
}

/// 流式读前 dur（与 conversation_api.rs 同款 reader 的精简版）
async fn read_stream_head(app: Router, path: &str, dur: Duration) -> Vec<u8> {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Vec<u8>>(64);
    let path = path.to_string();
    tokio::spawn(async move {
        let res = app
            .oneshot(
                Request::get(format!("/api{path}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status().as_u16(), 200);
        let mut stream = res.into_body();
        while let Some(Ok(frame)) = stream.frame().await {
            if let Some(chunk) = frame.data_ref() {
                if tx.send(chunk.to_vec()).await.is_err() {
                    break;
                }
            }
        }
    });
    let mut buf: Vec<u8> = Vec::new();
    let deadline = tokio::time::Instant::now() + dur;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        match tokio::time::timeout(remaining, rx.recv()).await {
            Ok(Some(chunk)) => buf.extend_from_slice(&chunk),
            _ => break,
        }
    }
    buf
}

/// 提取流字节里的第一个 snapshot 帧 JSON（要求第一帧前必有 heartbeat 注释）
fn first_snapshot(text: &str) -> Value {
    assert!(
        text.starts_with(": heartbeat\r\n\r\n"),
        "Ktor 字节序：t=0 先心跳，实际流头 {text}"
    );
    let pos = text
        .find("event: snapshot\r\ndata: ")
        .unwrap_or_else(|| panic!("必须 snapshot 帧，流文本 {text}"));
    let rest = &text[pos + "event: snapshot\r\ndata: ".len()..];
    let end = rest.find("\r\n\r\n").unwrap_or(rest.len());
    serde_json::from_str(&rest[..end]).unwrap()
}

/// 抹掉两侧时间噪声（serverTime + 合成会话的 createAt/updateAt）后对拍
fn normalize_event(mut v: Value) -> Value {
    v["serverTime"] = Value::Null;
    if v["conversation"].is_object() {
        v["conversation"]["createAt"] = Value::Null;
        v["conversation"]["updateAt"] = Value::Null;
    }
    v
}

#[tokio::test]
async fn stream_snapshot_frame_matches() {
    let app = replay().await;
    // stream_head.bin 是 60KB 截断抓包（171KB 的 snapshot 帧不完整）→
    // 它的用途降级为验证 Ktor 帧序（t=0 heartbeat → snapshot），
    // 完整 snapshot 内容从 detail_rich.bin（同库同刻的 GET 响应）重建。
    let fixture_text = String::from_utf8_lossy(&dechunk(&fixture("stream_head"))).to_string();
    assert!(
        fixture_text.starts_with(": heartbeat\r\n\r\n")
            && fixture_text.contains("event: snapshot\r\ndata: "),
        "fixture 帧序必须是 heartbeat→snapshot：{}",
        &fixture_text[..fixture_text.len().min(120)]
    );

    let got = String::from_utf8(
        read_stream_head(
            app.clone(),
            &format!("/conversations/{RICH}/stream"),
            Duration::from_millis(3200),
        )
        .await,
    )
    .unwrap();
    let got_event = first_snapshot(&got);
    let conversation: Value = serde_json::from_slice(&fixture("detail_rich")).unwrap();
    let want = json!({
        "type": "snapshot",
        "seq": 1,
        "conversation": conversation,
        "serverTime": 0,
    });
    assert_eq!(
        normalize_event(got_event.clone()),
        normalize_event(want),
        "snapshot 帧内容对拍"
    );
    // seq/键序是形态关键，不参与 normalize：再钉一层
    assert_eq!(got_event["type"], "snapshot");
    assert_eq!(got_event["seq"], 1);
    assert_eq!(
        first_object_keys(&got_event),
        vec!["type", "seq", "conversation", "serverTime"],
        "snapshot 事件键序"
    );
}

#[tokio::test]
async fn stream_missing_conversation_synthesizes_snapshot() {
    let app = replay().await;
    let got = String::from_utf8(
        read_stream_head(
            app,
            &format!("/conversations/{MISS}/stream"),
            Duration::from_millis(1600),
        )
        .await,
    )
    .unwrap();
    let want = first_snapshot(&String::from_utf8_lossy(&dechunk(&fixture(
        "stream_missing",
    ))));
    let got_event = first_snapshot(&got);
    // 关键形态再钉一层：config=null（Kotlin 合成会话不带 config 快照）
    assert_eq!(want["conversation"]["config"], Value::Null);
    assert_eq!(got_event["conversation"]["config"], Value::Null);
    assert_eq!(
        normalize_event(got_event),
        normalize_event(want),
        "合成空会话 snapshot 对拍"
    );
}

#[tokio::test]
async fn stream_baduuid_empty_stream() {
    let app = replay().await;
    let got = read_stream_head(
        app,
        "/conversations/not-a-uuid/stream",
        Duration::from_millis(600),
    )
    .await;
    assert!(
        got.is_empty(),
        "坏 uuid = 200 空流（stream_baduuid.bin 剥壳后 0B）: {got:?}"
    );
    assert!(dechunk(&fixture("stream_baduuid")).is_empty());
}
