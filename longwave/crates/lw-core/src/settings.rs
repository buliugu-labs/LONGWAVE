//! Settings 存储：单文件 JSON + 进程内读写锁 + 变更广播。
//!
//! 与 Kotlin 版语义对齐的点（web-ui 契约）：
//! - `/settings/patch` 是**顶层 key 浅合并**后进一次全量校验（见 SettingsRoutes.kt:90）；
//! - `providers` / `assistants` 禁止从 patch 覆盖；
//! - 变更后 SSE `/api/events` 推 `settings` 事件，data 为完整 Settings JSON。
//!
//! 其余差异（无 DataStore protobuf、无多版本迁移）都是自立门户的自由度。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Map, Value};
use tokio::sync::{broadcast, Mutex};

/// 与 Kotlin 侧 forbidden 集合保持一致
pub const PATCH_FORBIDDEN_KEYS: &[&str] = &["providers", "assistants"];

#[derive(Clone)]
pub struct SettingsStore {
    inner: Arc<Mutex<Value>>,
    path: Arc<PathBuf>,
    notify: broadcast::Sender<()>,
}

impl SettingsStore {
    /// 打开（或初始化）设置文件。文件不存在时用初值创建并立即落盘。
    pub async fn open(path: &Path, seed: Value) -> anyhow::Result<Self> {
        let value = if path.exists() {
            let text = tokio::fs::read_to_string(path).await?;
            serde_json::from_str(&text)?
        } else {
            if let Some(parent) = path.parent() {
                tokio::fs::create_dir_all(parent).await.ok();
            }
            seed.clone()
        };
        let store = Self {
            inner: Arc::new(Mutex::new(value.clone())),
            path: Arc::new(path.to_path_buf()),
            notify: broadcast::channel(16).0,
        };
        if !path.exists() {
            // seed 必须立即可见地落盘，崩溃重启不丢初始配置
            store.persist(&value).await.map_err(|e| anyhow::anyhow!(e))?;
        }
        Ok(store)
    }

    pub async fn snapshot(&self) -> Value {
        self.inner.lock().await.clone()
    }

    /// 读-改-写原语：在锁内对整棵树做变换，成功才落盘并广播。
    /// 返回 Err(消息) 时不落盘（对齐 Kotlin update{} 里 throw BadRequest 不改存储的语义）。
    pub async fn update<F>(&self, f: F) -> Result<(), String>
    where
        F: FnOnce(Value) -> Result<Value, String>,
    {
        let merged = {
            let mut guard = self.inner.lock().await;
            let next = f(guard.clone())?;
            *guard = next.clone();
            next
        };
        self.persist(&merged).await?;
        let _ = self.notify.send(());
        Ok(())
    }

    /// 顶层浅合并补丁。返回错误消息（调用方翻译成 {error, code:400}）。
    pub async fn patch(&self, incoming: Map<String, Value>) -> Result<(), String> {
        let offending: Vec<&String> = incoming
            .keys()
            .filter(|k| PATCH_FORBIDDEN_KEYS.contains(&k.as_str()))
            .collect();
        if !offending.is_empty() {
            return Err(format!(
                "Cannot patch reserved keys: {}",
                offending
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let merged = {
            let mut guard = self.inner.lock().await;
            let current = guard.as_object_mut().ok_or("settings root is not an object")?;
            for (k, v) in incoming {
                current.insert(k, v);
            }
            guard.clone()
        };
        self.persist(&merged).await?;
        let _ = self.notify.send(());
        Ok(())
    }

    async fn persist(&self, value: &Value) -> Result<(), String> {
        let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
        // 先写临时文件再 rename，避免写一半崩溃损坏配置
        let tmp = self.path.with_extension("json.tmp");
        tokio::fs::write(&tmp, text).await.map_err(|e| e.to_string())?;
        tokio::fs::rename(&tmp, self.path.as_path()).await.map_err(|e| e.to_string())?;
        Ok(())
    }

    /// SSE 订阅者用来感知变更
    pub fn subscribe(&self) -> broadcast::Receiver<()> {
        self.notify.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn patch_merges_top_level_and_rejects_reserved() {
        let dir = std::env::temp_dir().join("lw-settings-test");
        let path = dir.join("settings.json");
        let _ = std::fs::remove_file(&path);
        let store = SettingsStore::open(&path, json!({"a": 1})).await.unwrap();

        let mut patch = Map::new();
        patch.insert("b".into(), json!(2));
        store.patch(patch).await.unwrap();
        assert_eq!(store.snapshot().await, json!({"a": 1, "b": 2}));

        let mut bad = Map::new();
        bad.insert("providers".into(), json!([]));
        assert!(store.patch(bad).await.is_err());

        // 重开验证落盘
        let reopened = SettingsStore::open(&path, json!({})).await.unwrap();
        assert_eq!(reopened.snapshot().await, json!({"a": 1, "b": 2}));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
