//! 金样测试：真机 legacy.db 的全部 312 个 message_node.messages blob
//! 解码 → 重新序列化必须与原字节**完全一致**。
//!
//! 这一条过了，等于同时钉死：字段声明序、explicitNulls、内部 tag 位置、
//! snake_case tag 值、时间戳 raw 透传、Option→null。
//! fixture 见 longwave/tests/fixtures/kotlin/message_blobs.jsonl（每行一个 blob）。

use lw_ai::ui::UIMessage;

fn fixture_path() -> std::path::PathBuf {
    // crates/lw-ai/tests -> longwave/tests/fixtures/kotlin
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .join("../../tests/fixtures/kotlin/message_blobs.jsonl")
        .canonicalize()
        .expect("fixture missing; regenerate with extract_blobs2.js")
}

#[test]
fn all_blobs_roundtrip_byte_identical() {
    let content = std::fs::read_to_string(fixture_path()).unwrap();
    let mut checked = 0usize;
    let mut messages = 0usize;
    let mut tags = std::collections::BTreeMap::new();
    let mut roles = std::collections::BTreeMap::new();

    for (lineno, line) in content.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let parsed: Vec<UIMessage> = serde_json::from_str(line)
            .unwrap_or_else(|e| panic!("line {}: decode failed: {e}", lineno + 1));
        let reencoded = serde_json::to_string(&parsed)
            .unwrap_or_else(|e| panic!("line {}: encode failed: {e}", lineno + 1));
        if reencoded != line {
            // 打印第一个差异点方便定位
            let diff = reencoded
                .bytes()
                .zip(line.bytes())
                .position(|(a, b)| a != b);
            panic!(
                "line {}: bytes differ at {diff:?}\n got: {}\nwant: {}",
                lineno + 1,
                &reencoded
                    [diff.unwrap_or(0)..diff.unwrap_or(0).saturating_add(120).min(reencoded.len())],
                &line[diff.unwrap_or(0)..diff.unwrap_or(0).saturating_add(120).min(line.len())],
            );
        }
        checked += 1;
        for m in &parsed {
            messages += 1;
            *roles.entry(format!("{:?}", m.role)).or_insert(0) += 1;
            for p in &m.parts {
                let tag = serde_json::to_value(p)
                    .unwrap()
                    .get("type")
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_string();
                *tags.entry(tag).or_insert(0) += 1;
            }
        }
    }

    // 覆盖度断言：fixture 若被截断/退化要立刻发现（与 2026-11-30 探针计数吻合）
    assert_eq!(checked, 312, "blob count");
    assert_eq!(messages, 329, "message count");
    assert_eq!(roles.get("Assistant"), Some(&159));
    assert_eq!(roles.get("User"), Some(&170));
    assert_eq!(tags.get("reasoning"), Some(&186));
    assert_eq!(tags.get("tool"), Some(&41));
    assert_eq!(tags.get("image"), Some(&73));
}
