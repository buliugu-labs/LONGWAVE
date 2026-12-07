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
use tokio::sync::broadcast;

/// 与 Kotlin 侧 forbidden 集合保持一致
pub const PATCH_FORBIDDEN_KEYS: &[&str] = &["providers", "assistants"];

/// 写路径错误：Kotlin 用 BadRequest/NotFound 异常区分状态码，这里带上状态码一起走。
#[derive(Debug)]
pub struct UpdateError {
    pub status: u16,
    pub message: String,
}

impl UpdateError {
    pub fn bad_request(msg: impl Into<String>) -> Self {
        Self {
            status: 400,
            message: msg.into(),
        }
    }
    pub fn not_found(msg: impl Into<String>) -> Self {
        Self {
            status: 404,
            message: msg.into(),
        }
    }
    pub fn internal_error(msg: impl Into<String>) -> Self {
        Self {
            status: 500,
            message: msg.into(),
        }
    }
}

/// 设置树仓库。`inner` 用 std Mutex：读快照必须能在同步路径里发生
/// （session flush 的 prepare_write、后台驱逐任务都要读 settings），
/// 锁内只做纯内存 JSON 变换，落盘一律在放锁之后。
#[derive(Clone)]
pub struct SettingsStore {
    inner: Arc<std::sync::Mutex<Value>>,
    path: Arc<PathBuf>,
    notify: broadcast::Sender<()>,
}

impl SettingsStore {
    /// 打开（或初始化）设置文件。文件不存在时用初值创建并立即落盘。
    pub async fn open(path: &Path, seed: Value) -> anyhow::Result<Self> {
        let mut value = if path.exists() {
            let text = tokio::fs::read_to_string(path).await?;
            serde_json::from_str(&text)?
        } else {
            if let Some(parent) = path.parent() {
                tokio::fs::create_dir_all(parent).await.ok();
            }
            seed.clone()
        };
        // Kotlin 读盘后也要过规整（PreferencesStore.kt:236），脏数据当场洗掉
        crate::normalize::normalize(&mut value);
        let store = Self {
            inner: Arc::new(std::sync::Mutex::new(value.clone())),
            path: Arc::new(path.to_path_buf()),
            notify: broadcast::channel(16).0,
        };
        if !path.exists() {
            // seed 必须立即可见地落盘，崩溃重启不丢初始配置
            store
                .persist(&value)
                .await
                .map_err(|e| anyhow::anyhow!(e))?;
        }
        Ok(store)
    }

    pub fn snapshot(&self) -> Value {
        self.inner.lock().unwrap().clone()
    }

    /// settings 文件路径（LiveSync 用 mtime+size 做廉价 marker）
    pub fn path_marker(&self) -> &std::path::Path {
        &self.path
    }

    /// 测试用：不落盘的纯内存 store（normalize 照常执行）
    #[cfg(test)]
    pub(crate) fn from_value_for_test(mut value: Value) -> Self {
        crate::normalize::normalize(&mut value);
        Self {
            inner: Arc::new(std::sync::Mutex::new(value)),
            path: Arc::new(PathBuf::from(":memory:")),
            notify: broadcast::channel(16).0,
        }
    }

    /// 读-改-写原语：在锁内对整棵树做变换，成功才落盘并广播。
    /// 返回 Err 时不落盘（对齐 Kotlin update{} 里 throw BadRequest 不改存储的语义）。
    /// 变换结果先过 normalize 再写内存/磁盘/广播（对齐 PreferencesStore.kt:271）。
    pub async fn update<F>(&self, f: F) -> Result<(), UpdateError>
    where
        F: FnOnce(Value) -> Result<Value, UpdateError>,
    {
        let merged = {
            let mut guard = self.inner.lock().unwrap();
            let mut next = f(guard.clone())?;
            crate::normalize::normalize(&mut next);
            *guard = next.clone();
            next
        };
        self.persist(&merged)
            .await
            .map_err(UpdateError::internal_error)?;
        let _ = self.notify.send(());
        Ok(())
    }

    /// 顶层浅合并补丁。同样过规整（Kotlin 的 patch 走 update{} 全链路）。
    pub async fn patch(&self, incoming: Map<String, Value>) -> Result<(), UpdateError> {
        let offending: Vec<&String> = incoming
            .keys()
            .filter(|k| PATCH_FORBIDDEN_KEYS.contains(&k.as_str()))
            .collect();
        if !offending.is_empty() {
            return Err(UpdateError::bad_request(format!(
                "Cannot patch reserved keys: {}",
                offending
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        let merged = {
            let mut guard = self.inner.lock().unwrap();
            let current = guard
                .as_object_mut()
                .ok_or_else(|| UpdateError::bad_request("settings root is not an object"))?;
            for (k, v) in incoming {
                current.insert(k, v);
            }
            crate::normalize::normalize(&mut guard);
            guard.clone()
        };
        self.persist(&merged)
            .await
            .map_err(UpdateError::internal_error)?;
        let _ = self.notify.send(());
        Ok(())
    }

    async fn persist(&self, value: &Value) -> Result<(), String> {
        let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
        // 先写临时文件再 rename，避免写一半崩溃损坏配置
        let tmp = self.path.with_extension("json.tmp");
        tokio::fs::write(&tmp, text)
            .await
            .map_err(|e| e.to_string())?;
        tokio::fs::rename(&tmp, self.path.as_path())
            .await
            .map_err(|e| e.to_string())?;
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
        let snap = store.snapshot();
        assert_eq!(snap["a"], json!(1));
        assert_eq!(snap["b"], json!(2));
        // 写路径全部过后 normalize：seed 没有 providers 也会被内置默认补回
        assert!(!snap["providers"].as_array().unwrap().is_empty());

        let mut bad = Map::new();
        bad.insert("providers".into(), json!([]));
        assert!(store.patch(bad).await.is_err());

        // 重开验证落盘
        let reopened = SettingsStore::open(&path, json!({})).await.unwrap();
        let rs = reopened.snapshot();
        assert_eq!(rs["a"], json!(1));
        assert_eq!(rs["b"], json!(2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn update_failure_does_not_persist() {
        let dir = std::env::temp_dir().join("lw-settings-test2");
        let path = dir.join("settings.json");
        let _ = std::fs::remove_file(&path);
        let store = SettingsStore::open(&path, json!({"a": 1})).await.unwrap();
        let err = store
            .update(|tree| {
                let mut tree = tree;
                tree["a"] = json!(999);
                Err(UpdateError::not_found("nope"))
            })
            .await
            .unwrap_err();
        assert_eq!(err.status, 404);
        assert_eq!(store.snapshot()["a"], json!(1));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
