//! S4 provider 同步：拉电台 `GET /v1/providers`，转换成本地 provider schema 后
//! 镜像进 settings 树（带 `lwStation: true` 标记），让电台模型出现在模型选择器里、
//! 且 chat 的 providerRef 天然变成电台 id（station.rs 契约：providerRef = 本地树
//! provider.id，S4 同步镜像同名 id；model 取 model.modelId，见 request.rs openai_config）。
//!
//! 模型本地 id 说明（2026-12-11）：选择端点（全局/会话级 chatModelId）强制 UUID 校验
//! （settings_tree to_uuid / conversation_routes），电台的 `model_` id 过不了这道门。
//! 因此镜像模型的本地 id 用确定性 UUIDv5（电台 prov_id + model_id 派生）——请求体不
//! 受影响（providerRef 取 provider.id、model 取 modelId，都不走模型本地 id）；电台
//! provider id（`prov_`）保持同名镜像，它才是 providerRef 的来源。
//!
//! 设计约束（2026-12-11 与 Buliugu/大肥鱼 对齐）：
//! - 镜像条目是**带标记的普通 provider**，不是只读 overlay：normalize 拿 providers 树
//!   校验 chatModelId 等键，纯 overlay 会让电台模型的选择被 normalize 剪掉；进树还能
//!   让选择跨重启存活（normalize 认盘上的镜像条目）。
//! - 标记键 `lwStation` 有两个消费方：LiveSync 推送侧过滤（镜像不进远端，电台才是真源，
//!   见 lw-core sync.rs enumerate_local）；web-ui provider 管理页只读展示（编辑权在电台）。
//! - 刷新只在内容真变化时 update（避免空转 churn settings.json mtime / 同步 marker）。
//! - stationConfig 未启用时本模块不启动（run.rs 门控）。

use std::time::Duration;

use serde_json::{json, Value};
use uuid::Uuid;

use lw_core::SettingsStore;

/// 镜像刷新周期（电台侧 provider 变更频率极低，60s 足够；首 tick 立即）
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(60);

/// 镜像模型本地 id 的固定命名空间。**不要改**：换了命名空间 = 所有已选中的镜像模型
/// chatModelId 绑定全部失效（normalize 会按新 id 重新查找）。
const MIRROR_MODEL_NS: &str = "1c8e1a27-4b0d-5f69-8a3e-2d7c5b9f0a41";

/// 镜像模型本地 id = UUIDv5(ns, `station-model/<电台provider id>/<电台model id>`)。
/// - 为什么不用电台 `model_` id 直接当本地 id：选择端点强制 UUID 校验，非 UUID 选不中；
/// - 为什么确定性派生：无状态、跨刷新/跨重启同输入同 id，chatModelId 绑定稳定存活；
/// - 种子取电台 model id（而非 modelId 上游名）：电台改上游模型名时绑定不碎。
fn mirror_model_uuid(provider_id: &str, station_model_id: &str) -> String {
    let ns = Uuid::parse_str(MIRROR_MODEL_NS).expect("valid namespace uuid");
    Uuid::new_v5(&ns, format!("station-model/{provider_id}/{station_model_id}").as_bytes())
        .to_string()
}

/// 电台 Provider（wire schema，D:\LONGWAVE_archive\docs\LONGWAVE_STATION_API.md §1.2）→ 本地 ProviderProfile。
/// kind 非 openai 或无可用模型返回 None（搜索类 provider 不进聊天模型树）。
pub fn convert_provider(src: &Value) -> Option<Value> {
    let kind = src.get("kind")?.as_str()?;
    if kind != "openai" {
        return None;
    }
    let id = src.get("id")?.as_str()?;
    let src_models = src.get("models").and_then(Value::as_array)?;
    let models: Vec<Value> = src_models
        .iter()
        .filter_map(|m| {
            let model_id = m.get("modelId")?.as_str()?;
            if model_id.is_empty() {
                return None;
            }
            // 本地 id 用确定性 UUIDv5（选择端点要 UUID）；电台 model id 只作派生种子
            let station_model_id = m.get("id").and_then(Value::as_str).unwrap_or(model_id);
            Some(json!({
                "id": mirror_model_uuid(id, station_model_id),
                "modelId": model_id,
                "displayName": m.get("displayName").and_then(Value::as_str).unwrap_or(model_id),
                "type": "CHAT",
                "inputModalities": m.get("inputModalities").cloned().unwrap_or_else(|| json!(["TEXT"])),
                "outputModalities": m.get("outputModalities").cloned().unwrap_or_else(|| json!(["TEXT"])),
                "abilities": m.get("abilities").cloned().unwrap_or_else(|| json!([])),
                "tools": m.get("tools").cloned().unwrap_or_else(|| json!([])),
            }))
        })
        .collect();
    if models.is_empty() {
        return None;
    }
    Some(json!({
        "type": "openai",
        "id": id,
        "enabled": true,
        "name": src.get("name").and_then(Value::as_str).unwrap_or(id),
        // 标记：电台镜像、终端只读（LiveSync 推送过滤 / web-ui 隐藏编辑入口）
        "lwStation": true,
        "baseUrl": src.get("baseUrl").and_then(Value::as_str).unwrap_or_default(),
        // 电台模式 key 不出电台（StationProxyProvider 不用 base_url/api_key），留空防误用
        "apiKey": "",
        "chatCompletionsPath": src.get("chatCompletionsPath").and_then(Value::as_str).unwrap_or("/chat/completions"),
        "includeHistoryReasoning": src.get("includeHistoryReasoning").and_then(Value::as_bool).unwrap_or(true),
        "customHeaders": src.get("customHeaders").cloned().unwrap_or_else(|| json!([])),
        "useResponseApi": false,
        "responsesPath": "/responses",
        "quotaQuery": {
            "enabled": false,
            "method": "GET",
            "url": "{{baseUrl}}/credits",
            "headers": [],
            "body": "",
            "resultPath": "data.total_usage"
        },
        "models": models,
    }))
}

/// 树内现有镜像条目（lwStation 标记）
fn mirror_entries(tree: &Value) -> Vec<Value> {
    tree.get("providers")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|p| p.get("lwStation").and_then(Value::as_bool) == Some(true))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

pub struct StationSync {
    store: SettingsStore,
    base_url: String,
    token: String,
    http: reqwest::Client,
}

impl StationSync {
    pub fn new(store: SettingsStore, cfg: &lw_ai::provider::station::StationConfig) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(lw_ai::provider::station::StationConfig::CONNECT_TIMEOUT)
            // provider 元数据很小；整体超时避免半开连接把刷新循环拖住
            .timeout(Duration::from_secs(20))
            .build()
            .expect("build station sync http client");
        Self {
            store,
            base_url: cfg.base_url.clone(),
            token: cfg.token.clone(),
            http,
        }
    }

    /// 拉一次并写树；返回镜像条目数。内容无变化则不落盘（空转不 churn mtime）。
    pub async fn refresh_once(&self) -> Result<usize, String> {
        let resp = self
            .http
            .get(format!("{}/v1/providers", self.base_url))
            .header("Authorization", format!("Bearer {}", self.token))
            .header("X-LW-Protocol", "1")
            .send()
            .await
            .map_err(|e| format!("transport: {e}"))?;
        let status = resp.status();
        let text = resp.text().await.map_err(|e| format!("read body: {e}"))?;
        if !status.is_success() {
            return Err(format!("HTTP {status}: {}", text.trim()));
        }
        let parsed: Value = serde_json::from_str(&text).map_err(|e| format!("bad json: {e}"))?;
        let list = parsed
            .get("providers")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let converted: Vec<Value> = list.iter().filter_map(convert_provider).collect();

        // 内容真变化才落盘（空转不 churn settings.json mtime / 同步 marker）
        let count = converted.len();
        if mirror_entries(&self.store.snapshot()) == converted {
            return Ok(count);
        }
        self.store
            .update(move |mut tree| {
                if let Some(arr) = tree.get_mut("providers").and_then(Value::as_array_mut) {
                    arr.retain(|p| p.get("lwStation").and_then(Value::as_bool) != Some(true));
                    arr.extend(converted.iter().cloned());
                }
                Ok(tree)
            })
            .await
            .map_err(|e| format!("update settings: {}", e.message))?;
        Ok(count)
    }

    /// 常驻刷新循环（启动立即一次 + 周期）。失败只 warn 不中断（电台离线时保留旧镜像）。
    pub fn spawn_detached(self) {
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(REFRESH_INTERVAL);
            loop {
                tick.tick().await;
                match self.refresh_once().await {
                    Ok(n) => tracing::debug!("station provider mirror: {n} entries"),
                    Err(e) => tracing::warn!("station provider mirror refresh failed: {e}"),
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn station_provider() -> Value {
        json!({
            "id": "prov_f56243a24df17833",
            "user": "buliugu",
            "name": "Strata",
            "kind": "openai",
            "baseUrl": "http://192.168.1.30:8080/v1",
            "chatCompletionsPath": "/chat/completions",
            "includeHistoryReasoning": true,
            "customHeaders": [],
            "models": [
                {
                    "id": "model_491f53f1e2cd86e0",
                    "modelId": "qwen4-35b-a3b-ud-q4_k_xl",
                    "displayName": "qwen4-35b-a3b-ud-q4_k_xl",
                    "inputModalities": ["TEXT"],
                    "outputModalities": ["TEXT"],
                    "abilities": [],
                    "tools": []
                }
            ],
            "hasKey": false,
            "createdAt": 1,
            "updatedAt": 2
        })
    }

    #[test]
    fn convert_openai_provider_keeps_station_ids() {
        let out = convert_provider(&station_provider()).expect("openai provider converts");
        // providerRef 契约：本地树镜像同名 id；model 取 modelId
        assert_eq!(out["id"], json!("prov_f56243a24df17833"));
        assert_eq!(out["lwStation"], json!(true));
        assert_eq!(out["enabled"], json!(true));
        // 模型本地 id：确定性 UUID（选择端点 to_uuid 校验要过），不等于电台 model id
        let local_id = out["models"][0]["id"].as_str().expect("model id");
        assert!(Uuid::parse_str(local_id).is_ok(), "local model id must be a uuid");
        assert_ne!(local_id, "model_491f53f1e2cd86e0");
        assert_eq!(out["models"][0]["modelId"], json!("qwen4-35b-a3b-ud-q4_k_xl"));
        assert_eq!(out["models"][0]["type"], json!("CHAT"));
        assert_eq!(out["apiKey"], json!(""));
        // 确定性：同输入两次转换 → 同 id（chatModelId 绑定跨刷新稳定）
        let out2 = convert_provider(&station_provider()).expect("converts again");
        assert_eq!(out, out2);
    }

    #[test]
    fn mirror_model_uuid_is_stable_and_distinct() {
        let a = mirror_model_uuid("prov_x", "model_1");
        let b = mirror_model_uuid("prov_x", "model_1");
        let c = mirror_model_uuid("prov_y", "model_1");
        let d = mirror_model_uuid("prov_x", "model_2");
        assert_eq!(a, b, "same input → same uuid");
        assert_ne!(a, c, "provider id participates in seed");
        assert_ne!(a, d, "station model id participates in seed");
        assert!(Uuid::parse_str(&a).is_ok());
    }

    #[test]
    fn convert_skips_non_chat_and_empty() {
        let mut search = station_provider();
        search["kind"] = json!("tavily");
        search["models"] = json!([]);
        assert!(convert_provider(&search).is_none());

        let mut no_models = station_provider();
        no_models["models"] = json!([]);
        assert!(convert_provider(&no_models).is_none());
    }

    #[test]
    fn mirror_entries_only_lw_station() {
        let tree = json!({
            "providers": [
                { "id": "local-1", "enabled": true },
                { "id": "prov_x", "enabled": true, "lwStation": true }
            ]
        });
        let m = mirror_entries(&tree);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0]["id"], json!("prov_x"));
    }
}