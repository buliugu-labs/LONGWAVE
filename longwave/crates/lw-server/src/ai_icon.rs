//! `AIIconRoutes.kt` + `AIIconMatcher.kt`（web 版）逐字移植：provider/模型名 → lobehub 图标。
//! Kotlin 从 classpath `/icons/` 读；Rust 用 include_dir 编译期内嵌 `assets/icons/`（单二进制）。
//! 正则表带负向后顾视 `(?<!o)llama`，故用 fancy-regex（regex crate 不支持 lookaround）。

use std::sync::OnceLock;

use axum::extract::Query;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use fancy_regex::Regex;
use include_dir::{include_dir, Dir};

use crate::error::{ApiError, ApiResponse};

static ICONS: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/assets/icons");

/// (正则, 图标文件) —— 顺序 = Kotlin when 分支顺序（先匹配先赢，别重排！）
/// 图标文件缺失时走 fallback（对齐 Kotlin runCatching 取不到字节 → 落 fallback 分支）。
const PATTERN_TABLE: &[(&str, &str)] = &[
    ("(gpt|openai|o\\d)", "openai.svg"),
    ("(gemini|nano-banana)", "gemini-color.svg"),
    ("google", "google-color.svg"),
    ("claude", "claude-color.svg"),
    ("anthropic", "anthropic.svg"),
    ("deepseek", "deepseek-color.svg"),
    ("grok", "xai.svg"),
    ("qwen|qwq|qvq|\\bwanx?[\\d-]", "qwen-color.svg"),
    ("doubao|豆包|火山", "doubao-color.svg"),
    ("openrouter", "openrouter.svg"),
    ("zhipu|智谱|glm", "zhipu-color.svg"),
    ("mistral", "mistral-color.svg"),
    ("meta\\b|(?<!o)llama|muse", "meta-color.svg"),
    ("hunyuan|tencent|\\bhy(\\b|\\d)", "hunyuan-color.svg"),
    ("gemma", "gemma-color.svg"),
    ("perplexity", "perplexity-color.svg"),
    ("aliyun|阿里云|百炼", "alibabacloud-color.svg"),
    ("bytedance|火山", "bytedance-color.svg"),
    ("silicon|硅基", "siliconflow.svg"),
    ("aihubmix", "aihubmix-color.svg"),
    ("naapi|钠api|鈉api", "naapi-color.svg"),
    ("sta1n", "sta1n.png"),
    ("ollama", "ollama.svg"),
    ("github", "github.svg"),
    ("cloudflare", "cloudflare-color.svg"),
    ("minimax", "minimax-color.svg"),
    ("xai", "xai.svg"),
    ("juhenext", "juhenext.png"),
    ("kimi|k3", "kimi-color.svg"),
    ("moonshot|月之暗面", "moonshot.svg"),
    ("302", "302ai.svg"),
    ("step|阶跃", "stepfun-color.svg"),
    ("intern|书生", "internlm-color.svg"),
    ("cohere|command-.+", "cohere-color.svg"),
    ("tavern", "tavern.png"),
    ("cerebras", "cerebras-color.svg"),
    ("nvidia|nemotron|英伟达", "nvidia-color.svg"),
    (
        "sensenova|sensetime|sensechat|商汤|日日新",
        "sensenova-color.svg",
    ),
    ("ppio|派欧", "ppio-color.svg"),
    ("vercel", "vercel.svg"),
    ("groq", "groq.svg"),
    ("tokenpony|小马算力", "tokenpony.svg"),
    ("ling|ring|百灵", "ling.png"),
    ("mimo|xiaomi|小米", "xiaomimimo.svg"),
    ("longcat", "longcat-color.svg"),
    ("elevenlabs", "elevenlabs.svg"),
    ("fish.?audio|fishaudio", "fish-audio.svg"),
    ("rikka|auto", "rikkahub.svg"),
    ("linkup", "linkup.png"),
    ("bing", "bing.png"),
    ("tavily", "tavily.png"),
    ("exa", "exa.png"),
    ("brave", "brave.svg"),
    ("metaso|秘塔", "metaso.svg"),
    ("firecrawl", "firecrawl.svg"),
    ("jina", "jina.svg"),
    ("searxng", "searxng.svg"),
    // 以下为 longwave 侧扩充（本地 OpenAI 兼容软件），追加在 Kotlin 表之后，不影响对拍顺序。
    ("lm.?studio", "lmstudio.svg"),
    ("unsloth", "unsloth.svg"),
    ("strata", "strata.svg"),
];

fn compiled_patterns() -> &'static [(Regex, &'static str)] {
    static COMPILED: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    COMPILED.get_or_init(|| {
        PATTERN_TABLE
            .iter()
            .map(|(pat, file)| (Regex::new(pat).expect("bad ai-icon pattern"), *file))
            .collect()
    })
}

/// `computeAIIconByName`：小写名 + containsMatchIn（非锚定）首个命中。
/// fancy-regex 回溯报错按不命中处理（Kotlin 真爆了也只是回 fallback，不炸请求）。
fn compute_ai_icon_by_name(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    compiled_patterns()
        .iter()
        .find(|(re, _)| re.is_match(&lower).unwrap_or(false))
        .map(|(_, file)| *file)
}

/// `resolveContentType`
fn resolve_content_type(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    }
}

/// `buildFallbackSvg`：首字母大写圆角牌。Kotlin 源 LF 行尾（fixture 钉死），照抄。
fn build_fallback_svg(name: &str) -> String {
    let text = name
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "A".to_string());
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\"', "&quot;")
        .replace('\'', "&apos;");
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"64\" height=\"64\" viewBox=\"0 0 64 64\">\n  <rect x=\"0\" y=\"0\" width=\"64\" height=\"64\" rx=\"32\" fill=\"#E9EAEE\"/>\n  <text x=\"32\" y=\"36\" font-family=\"system-ui, sans-serif\" font-size=\"24\" font-weight=\"600\" text-anchor=\"middle\" fill=\"#4E5969\">{escaped}</text>\n</svg>"
    )
}

/// GET /api/ai-icon?name=xxx
/// Ktor queryParameters["name"] 取首值：同名多值时按出现顺序取第一个。
pub async fn ai_icon(Query(params): Query<Vec<(String, String)>>) -> ApiResponse<Response> {
    let name = params
        .iter()
        .find(|(k, _)| k == "name")
        .map(|(_, v)| v.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::bad_request("Missing name"))?;

    if let Some(icon_path) = compute_ai_icon_by_name(&name) {
        if let Some(f) = ICONS.get_file(icon_path) {
            let bytes = f.contents();
            if !bytes.is_empty() {
                return Ok((
                    [
                        (header::CACHE_CONTROL, "public, max-age=86400"),
                        (header::CONTENT_TYPE, resolve_content_type(icon_path)),
                    ],
                    bytes.to_vec(),
                )
                    .into_response());
            }
        }
    }

    Ok((
        [
            (header::CACHE_CONTROL, "public, max-age=3600"),
            (header::CONTENT_TYPE, "image/svg+xml"),
        ],
        build_fallback_svg(&name),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matcher_order_edge_cases() {
        // ollama 不能被 meta 的 (?<!o)llama 抢走（ollama 前是 o）
        assert_eq!(compute_ai_icon_by_name("ollama"), Some("ollama.svg"));
        // 但 olllam 前面不是 o……"olllama" 最后一段 llama 前是 l → meta 命中
        assert_eq!(compute_ai_icon_by_name("olllama"), Some("meta-color.svg"));
        // grok 在 xai 之前：grok → xai.svg（同一文件，不同注册位）
        assert_eq!(compute_ai_icon_by_name("grok-2"), Some("xai.svg"));
        // o1 走 openai 的 o\d
        assert_eq!(compute_ai_icon_by_name("o1-mini"), Some("openai.svg"));
        // command-r+ 走 cohere
        assert_eq!(
            compute_ai_icon_by_name("command-r-plus"),
            Some("cohere-color.svg")
        );
        // auto → rikkahub
        assert_eq!(compute_ai_icon_by_name("auto"), Some("rikkahub.svg"));
        // 不命中
        assert_eq!(compute_ai_icon_by_name("问心"), None);
        // 火山：doubao 在 bytedance 之前，同图标无所谓；豆包 → doubao
        assert_eq!(
            compute_ai_icon_by_name("豆包 pro"),
            Some("doubao-color.svg")
        );
        // "ring" 非锚定包含："spring" 命中 ling.png（Kotlin 就这么毛糙，照抄）
        assert_eq!(compute_ai_icon_by_name("spring"), Some("ling.png"));
    }

    #[test]
    fn embedded_icons_present() {
        // 表里引用的文件必须都在（漏拷在测试期就炸，而不是线上回 fallback）
        for (_, file) in PATTERN_TABLE {
            assert!(
                ICONS.get_file(file).is_some(),
                "icon missing in assets/icons: {file}"
            );
        }
    }
}
