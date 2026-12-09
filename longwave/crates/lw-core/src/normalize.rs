//! Settings 树规整 —— `SettingsNormalization.kt` 的 Value 树移植。
//!
//! Kotlin 侧每次 `settingsStore.update{}` 都会跑 `normalized()` 再落盘
//! （PreferencesStore.kt:271），读盘后也跑一遍（PreferencesStore.kt:236）。
//! 这意味着规整是**每个写端点的隐形后置契约**，最反直觉的实测行为：
//! 删除内置 provider 返回 200 ok，但下一份快照里它又被按 DEFAULT_PROVIDERS
//! 的顺序补回列表末尾（真机验证过，2026-11-30）。
//!
//! 差异说明：
//! - `provider.builtIn` 是 @Transient（ProviderSetting.kt:88），不上盘不进 API，跳过同步；
//! - 内置 provider/tts 的默认 JSON 从 fixtures 快照导出（assets/），Kotlin 改默认值时需重导。

use serde_json::{Map, Value};
use std::collections::HashSet;
use std::sync::LazyLock;

static DEFAULT_PROVIDERS: LazyLock<Vec<Value>> =
    LazyLock::new(|| parse_asset(include_str!("../assets/default_providers.json")));
static DEFAULT_TTS_PROVIDERS: LazyLock<Vec<Value>> =
    LazyLock::new(|| parse_asset(include_str!("../assets/default_tts_providers.json")));
static DEFAULT_ASSISTANTS: LazyLock<Vec<Value>> =
    LazyLock::new(|| parse_asset(include_str!("../assets/default_assistants.json")));

/// Kotlin `Settings()` 无保存值时的出厂默认树（缺啥补啥的静态部分）。
/// Kotlin 侧 typed Settings 恒有全部字段，序列化快照也恒有；Value 树移植
/// 后全新安装（无 settings.json）必须在规整里补齐，否则前端读到
/// `displaySetting` 等 undefined 直接白屏（Oops）。
/// 资产由真实 Kotlin 快照克隆而来（生成脚本见 M6 后的打包记录），
/// 其中运行时随机的 UUID 字段与 normalize 自带的 providers/assistants/tts
/// 默认列表不入库。
static DEFAULT_SETTINGS: LazyLock<Vec<(String, Value)>> = LazyLock::new(|| {
    let tree: Value =
        serde_json::from_str(include_str!("../assets/default_settings.json")).expect(
            "assets/default_settings.json must be a valid JSON object",
        );
    let map = tree.as_object().expect("default settings must be an object");
    map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
});

/// Kotlin 里 `Uuid.random()` 初始化的字段：仅在缺失时现生成一次并落盘
const RANDOM_UUID_KEYS: &[&str] = &[
    "chatModelId",
    "fastModelId",
    "imageGenerationModelId",
    "translateModeId",
    "ocrModelId",
];

fn parse_asset(text: &str) -> Vec<Value> {
    serde_json::from_str(text).expect("assets/*.json must be a valid JSON array")
}

/// 对象数组按 "id" 去重（保留首次出现的对象与顺序，对齐 Kotlin `distinctBy { it.id }`）。
fn distinct_by_id(arr: &mut Vec<Value>) {
    let mut seen: HashSet<String> = HashSet::new();
    arr.retain(|v| {
        let key = v
            .get("id")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_lowercase();
        // 无 id 的元素全保留？Kotlin Uuid 必有值；Value 树里缺 id 视为脏数据也去重（空 key 只留一个）
        seen.insert(key)
    });
}

/// 取顶层数组（缺失或类型不对时补空数组），对齐 Kotlin 里恒为非空 List 的类型保证
fn arr<'a>(root: &'a mut Map<String, Value>, key: &str) -> &'a mut Vec<Value> {
    if !root.get(key).is_some_and(|v| v.is_array()) {
        root.insert(key.to_string(), Value::Array(Vec::new()));
    }
    root.get_mut(key).unwrap().as_array_mut().unwrap()
}

fn arr_ref<'a>(root: &'a Map<String, Value>, key: &str) -> &'a Vec<Value> {
    static EMPTY: LazyLock<Vec<Value>> = LazyLock::new(Vec::new);
    root.get(key).and_then(|v| v.as_array()).unwrap_or(&EMPTY)
}

/// 收集 id 集合（小写比较；Kotlin 按 Uuid 类型比较，Value 树用小写字符串模拟）
fn id_set(values: &[Value]) -> HashSet<String> {
    values
        .iter()
        .filter_map(|v| v.get("id").and_then(|x| x.as_str()))
        .map(|s| s.to_lowercase())
        .collect()
}

/// 助手引用列表：过滤不存在的 id + 去重 + 保序（Kotlin `.filter{..}.toSet()`，
/// List.toSet() 是 LinkedHashSet 保插入序）
fn filter_id_refs(assistant: &mut Value, field: &str, valid: &HashSet<String>) {
    let Some(arr) = assistant.get_mut(field).and_then(|v| v.as_array_mut()) else {
        return;
    };
    let mut seen: HashSet<String> = HashSet::new();
    arr.retain(|v| {
        let Some(s) = v.as_str().map(|s| s.to_lowercase()) else {
            return false;
        };
        valid.contains(&s) && seen.insert(s)
    });
}

/// 入口：对应 Kotlin `Settings.normalized()`
pub fn normalize(tree: &mut Value) {
    let Some(root) = tree.as_object_mut() else {
        return;
    };
    with_factory_defaults(root);
    with_built_in_defaults(root);
    without_invalid_references(root);
    with_values_in_range(root);
}

/// 补齐 Kotlin typed Settings 恒存在的出厂字段（只补缺失，不动已有值）
fn with_factory_defaults(root: &mut Map<String, Value>) {
    for (k, v) in DEFAULT_SETTINGS.iter() {
        if !root.contains_key(k) {
            root.insert(k.clone(), v.clone());
        }
    }
    // Uuid.random() 字段与 BingLocalOptions()（默认 searchServices，id 随机）
    for key in RANDOM_UUID_KEYS {
        if !root.contains_key(*key) {
            root.insert(
                (*key).to_string(),
                Value::String(uuid::Uuid::new_v4().to_string()),
            );
        }
    }
    if !root.contains_key("searchServices") {
        root.insert(
            "searchServices".to_string(),
            serde_json::json!([{ "type": "bing_local", "id": uuid::Uuid::new_v4().to_string() }]),
        );
    }
}

fn with_built_in_defaults(root: &mut Map<String, Value>) {
    // providers：ifEmpty 取内置，再逐 id 补漏（SettingsNormalization.kt:9-20）。
    // 纯补漏已覆盖 ifEmpty 的效果（空表时 forEach 会按内置顺序全量补入）。
    let providers = arr(root, "providers");
    for def in DEFAULT_PROVIDERS.iter() {
        if !providers.iter().any(|p| id_eq(p, def)) {
            providers.push(def.clone());
        }
    }
    // 内置助手可以删，只在空时整组补回，不按 id 逐个补（kt:21-22）
    let assistants = arr(root, "assistants");
    if assistants.is_empty() {
        assistants.extend(DEFAULT_ASSISTANTS.iter().cloned());
    }
    // tts 逐 id 补回（kt:23-28）
    let tts = arr(root, "ttsProviders");
    for def in DEFAULT_TTS_PROVIDERS.iter() {
        if !tts.iter().any(|p| id_eq(p, def)) {
            tts.push(def.clone());
        }
    }
}

fn id_eq(a: &Value, b: &Value) -> bool {
    let ka = a
        .get("id")
        .and_then(|x| x.as_str())
        .map(|s| s.to_lowercase());
    let kb = b
        .get("id")
        .and_then(|x| x.as_str())
        .map(|s| s.to_lowercase());
    ka.is_some() && ka == kb
}

fn without_invalid_references(root: &mut Map<String, Value>) {
    // provider 去重 + 每个 provider 的 models 去重（kt:51-53）
    distinct_by_id(arr(root, "providers"));
    let providers = root.get_mut("providers").unwrap().as_array_mut().unwrap();
    for p in providers.iter_mut() {
        if let Some(models) = p.get_mut("models").and_then(|m| m.as_array_mut()) {
            distinct_by_id(models);
        }
    }

    // 助手去重 + 引用清洗（kt:54-72）。有效集来自各引用源列表。
    let valid_mcp = id_set(arr_ref(root, "mcpServers"));
    let valid_mode = id_set(arr_ref(root, "modeInjections"));
    let valid_lore = id_set(arr_ref(root, "lorebooks"));
    let valid_quick = id_set(arr_ref(root, "quickMessages"));
    {
        let assistants = arr(root, "assistants");
        distinct_by_id(assistants);
        for a in assistants.iter_mut() {
            filter_id_refs(a, "mcpServers", &valid_mcp);
            filter_id_refs(a, "modeInjectionIds", &valid_mode);
            filter_id_refs(a, "lorebookIds", &valid_lore);
            filter_id_refs(a, "quickMessageIds", &valid_quick);
        }
    }

    // 选中的助手被删后改选第一个（kt:46-50）
    let assistants = arr_ref(root, "assistants");
    let assistant_ids: HashSet<String> = id_set(assistants);
    let current_assistant = root
        .get("assistantId")
        .and_then(|v| v.as_str())
        .map(|s| s.to_lowercase());
    if let Some(cur) = current_assistant {
        if !assistant_ids.contains(&cur) {
            if let Some(first) = assistants
                .first()
                .and_then(|a| a.get("id"))
                .and_then(|v| v.as_str())
            {
                root.insert("assistantId".into(), Value::String(first.to_string()));
            }
        }
    }

    distinct_by_id(arr(root, "ttsProviders"));
    let asr = arr(root, "asrProviders");
    distinct_by_id(asr);
    // selectedASRProviderId：无效则改选第一个（哪怕原来就是 null，kt:76-78 也是这个语义）
    let asr_ids = id_set(asr);
    let asr_first = asr
        .first()
        .and_then(|a| a.get("id"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let cur_asr = root
        .get("selectedASRProviderId")
        .and_then(|v| v.as_str())
        .map(|s| s.to_lowercase());
    let needs_replace = match &cur_asr {
        Some(s) => !asr_ids.contains(s),
        None => asr_first.is_some(),
    };
    if needs_replace {
        let next = asr_first.map(Value::String).unwrap_or(Value::Null);
        root.insert("selectedASRProviderId".into(), next);
    }

    // favoriteModels：过滤不存在的模型 id 并去重（kt:79，模型恒在 providers[*].models 里）
    let valid_model_ids: HashSet<String> = arr_ref(root, "providers")
        .iter()
        .flat_map(|p| {
            p.get("models")
                .and_then(|m| m.as_array())
                .map(|m| id_set(m))
                .unwrap_or_default()
        })
        .collect();
    {
        let fav = arr(root, "favoriteModels");
        let mut seen: HashSet<String> = HashSet::new();
        fav.retain(|v| {
            let Some(s) = v.as_str().map(|s| s.to_lowercase()) else {
                return false;
            };
            valid_model_ids.contains(&s) && seen.insert(s)
        });
    }

    distinct_by_id(arr(root, "modeInjections"));
    distinct_by_id(arr(root, "lorebooks"));
    distinct_by_id(arr(root, "quickMessages"));
}

fn with_values_in_range(root: &mut Map<String, Value>) {
    // 删掉搜索服务后选中下标可能越界（kt:87-88）
    let services_len = arr_ref(root, "searchServices").len() as i64;
    if let Some(v) = root
        .get_mut("searchServiceSelected")
        .and_then(|v| v.as_i64())
    {
        let clamped = v.min((services_len - 1).max(0)).max(0);
        root.insert("searchServiceSelected".into(), Value::from(clamped));
    }
    clamp_number(root, "defaultTTSPlaybackSpeed", 0.5, 2.0);
    clamp_number(root, "autoCompressThreshold", 0.5, 0.95);
}

fn clamp_number(root: &mut Map<String, Value>, key: &str, lo: f64, hi: f64) {
    if let Some(v) = root.get_mut(key).and_then(|v| v.as_f64()) {
        if v.is_finite() {
            let clamped = v.clamp(lo, hi);
            root.insert(
                key.to_string(),
                serde_json::Number::from_f64(clamped)
                    .map(Value::Number)
                    .unwrap_or(Value::Number(serde_json::Number::from_f64(lo).unwrap())),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn builtin_provider_backfilled_after_delete() {
        // 真机实测契约：删除内置 provider 后，规整按 code 默认把它补回列表末尾
        let snapshot: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/kotlin/settings_snapshot.json"
        ))
        .unwrap();
        let openai_id = "1eeea727-9ee5-4cae-93e6-6fb01a4d051e";
        let mut tree = snapshot.clone();
        {
            let providers = tree.get_mut("providers").unwrap().as_array_mut().unwrap();
            providers.retain(|p| p.get("id").and_then(|v| v.as_str()) != Some(openai_id));
            assert_eq!(providers.len(), 20);
        }
        normalize(&mut tree);
        let providers = tree["providers"].as_array().unwrap();
        assert_eq!(providers.len(), 21);
        assert_eq!(
            providers.last().unwrap()["id"].as_str().unwrap(),
            openai_id,
            "内置 provider 应被补回末尾"
        );
        // 内容必须与内置默认逐字节一致
        assert_eq!(providers.last().unwrap(), &snapshot["providers"][0]);
    }

    #[test]
    fn assistant_id_falls_back_when_current_deleted() {
        let mut tree = json!({
            "assistantId": "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa",
            "assistants": [{ "id": "11111111-1111-1111-1111-111111111111" }],
        });
        normalize(&mut tree);
        assert_eq!(
            tree["assistantId"],
            json!("11111111-1111-1111-1111-111111111111")
        );
    }

    #[test]
    fn reference_filtering_dedups_and_keeps_order() {
        let mut tree = json!({
            "mcpServers": [{ "id": "22222222-2222-2222-2222-222222222222" }],
            "assistants": [{
                "id": "11111111-1111-1111-1111-111111111111",
                "mcpServers": ["33333333-3333-3333-3333-333333333333", "22222222-2222-2222-2222-222222222222", "22222222-2222-2222-2222-222222222222"],
            }],
        });
        normalize(&mut tree);
        assert_eq!(
            tree["assistants"][0]["mcpServers"],
            json!(["22222222-2222-2222-2222-222222222222"])
        );
    }

    #[test]
    fn search_index_and_floats_clamped() {
        let mut tree = json!({
            "searchServices": [{ "type": "bing" }],
            "searchServiceSelected": 99,
            "defaultTTSPlaybackSpeed": 5.0,
            "autoCompressThreshold": 0.3,
        });
        normalize(&mut tree);
        assert_eq!(tree["searchServiceSelected"], json!(0));
        assert_eq!(tree["defaultTTSPlaybackSpeed"], json!(2.0));
        assert_eq!(tree["autoCompressThreshold"], json!(0.5));
    }

    #[test]
    fn fresh_install_gets_kotlin_factory_defaults() {
        // 全新安装（无 settings.json）后快照必须带上前端硬读的 typed 默认字段，
        // 否则 conversations 页读 settings.displaySetting.userNickname 直接 OOPs
        let mut tree = json!({});
        normalize(&mut tree);
        assert_eq!(tree["displaySetting"]["userNickname"], json!(""));
        assert_eq!(tree["displaySetting"]["fontSizeRatio"], json!(1));
        assert_eq!(tree["themeId"], json!("minimal"));
        assert_eq!(tree["dynamicColor"], json!(true));
        assert_eq!(tree["networkSetting"]["enableAutoRetry"], json!(true));
        assert_eq!(tree["assistantId"], json!("0950e2dc-9bd5-4801-afa3-aa887aa36b4e"));
        assert_eq!(tree["backupReminderConfig"]["enabled"], json!(false));
        assert_eq!(tree["webDavConfig"]["liveSyncEnabled"], json!(false));
        assert_eq!(tree["stationConfig"]["enabled"], json!(false));
        // 随机 UUID 字段：缺失时补齐且形如 uuid4
        for key in ["chatModelId", "fastModelId", "imageGenerationModelId", "translateModeId", "ocrModelId"] {
            let v = tree[key].as_str().unwrap_or_default();
            assert!(uuid::Uuid::parse_str(v).is_ok(), "{key} 应为 uuid: {v}");
        }
        assert_eq!(tree["searchServices"].as_array().unwrap().len(), 1);
        assert_eq!(tree["searchServices"][0]["type"], json!("bing_local"));
        // 已有值绝不覆盖
        let mut tree2 = json!({ "themeId": "claude", "displaySetting": { "userNickname": "hi" } });
        normalize(&mut tree2);
        assert_eq!(tree2["themeId"], json!("claude"));
        assert_eq!(tree2["displaySetting"]["userNickname"], json!("hi"));
        // displaySetting 缺子字段也不补（Kotlin 整个对象要么全有要么没有，patch 语义原样）
        assert!(!tree2["displaySetting"].as_object().unwrap().contains_key("fontSizeRatio"));
    }
}
