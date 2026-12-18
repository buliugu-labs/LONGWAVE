//! M6-c 联网搜索（search 模块 Rust 移植）：5 个常用 provider + AgentLoop 工具接线。
//!
//! 语义对齐 ChatToolFactory.kt:32 `shouldUseExternalWebSearch`：
//! `assistant.enableWebSearch && 模型无原生 tools:["search"]` → 注入 `search_web`
//! （当前服务商有 scrapingParameters 时再加 `scrape_web`，即 Tavily /extract）。
//!
//! provider 选择完全按 settings 树现状读取（searchServices[searchServiceSelected]），
//! 每次 execute 现读，改配置下一轮生成即生效。
//!
//! 收录：bing_local（零配置默认）/ searxng / brave / tavily / zhipu；
//! 其余 15 种类型 UI 可添加但此运行时暂不支持（报 actionable 错误，不是 panic）。

use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Result};
use async_trait::async_trait;
use lw_ai::agent::tool::AgentTool;
use lw_ai::ui::part::UIMessagePart;
use serde_json::{json, Map, Value};

use crate::SettingsStore;

/// `SearchService.kt SEARCH_QUERY_DESCRIPTION` 原样搬运
const SEARCH_QUERY_DESCRIPTION: &str = concat!(
    "Concise search keywords, not a full sentence. Write them in the language the best sources on the topic ",
    "are written in: usually English for technology, science and international topics; the local language ",
    "for region-specific topics such as local news, policies, communities or products. ",
    "Keep proper nouns, product names and error messages verbatim."
);

// ---------------------------------------------------------------------------
// 服务商配置（settings.searchServices[i] 原始 JSON → 强类型）
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct SearchOutcome {
    pub answer: Option<String>,
    pub items: Vec<(String, String, String)>, // (title, url, text)
    pub images: Vec<String>,
    pub supports_scraping: bool,
}

#[derive(Debug)]
enum SearchProvider {
    BingLocal,
    Searxng {
        url: String,
        engines: String,
        language: String,
        username: String,
        password: String,
    },
    Brave {
        api_key: String,
    },
    Tavily {
        api_key: String,
        depth: String,
        include_answer: bool,
    },
    Zhipu {
        api_key: String,
    },
}

impl SearchProvider {
    /// `SearchService.getService(settings.searchServices[searchServiceSelected])`
    fn from_settings(settings: &Value) -> Result<Self> {
        let services = settings.get("searchServices").and_then(|v| v.as_array());
        let selected = settings
            .get("searchServiceSelected")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let svc = services
            .and_then(|arr| arr.get(selected.max(0) as usize))
            .ok_or_else(|| anyhow!("No search service configured"))?;
        let str_field = |key: &str| {
            svc.get(key)
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string()
        };
        match svc.get("type").and_then(|v| v.as_str()).unwrap_or_default() {
            "bing_local" => Ok(Self::BingLocal),
            "searxng" => Ok(Self::Searxng {
                url: str_field("url"),
                engines: str_field("engines"),
                language: str_field("language"),
                username: str_field("username"),
                password: str_field("password"),
            }),
            "brave" => Ok(Self::Brave {
                api_key: str_field("apiKey"),
            }),
            "tavily" => Ok(Self::Tavily {
                api_key: str_field("apiKey"),
                depth: {
                    let d = str_field("depth");
                    if d.is_empty() { "advanced".into() } else { d }
                },
                include_answer: svc
                    .get("includeAnswer")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true),
            }),
            "zhipu" => Ok(Self::Zhipu {
                api_key: str_field("apiKey"),
            }),
            other => bail!(
                "Search provider '{other}' is not supported by Longwave (built-in: bing_local, searxng, brave, tavily, zhipu)"
            ),
        }
    }

    /// `SearchCommonOptions.resultSize`（缺省 10）
    fn result_size(settings: &Value) -> usize {
        settings
            .get("searchCommonOptions")
            .and_then(|v| v.get("resultSize"))
            .and_then(|v| v.as_i64())
            .unwrap_or(10)
            .clamp(1, 50) as usize
    }
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .expect("valid client")
    })
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn short_id() -> String {
    uuid::Uuid::new_v4().to_string()[..6].to_string()
}

/// settings 树 → `search_web` 工具输出 JSON（Kotlin SearchTools.kt:72-84 的
/// items[].id/index 注入 + retrievedAt 同构；pretty 输出给模型看）
fn outcome_to_json(outcome: SearchOutcome, retrieved_at: &str) -> String {
    let mut root = Map::new();
    if let Some(answer) = outcome.answer.as_deref().filter(|s| !s.is_empty()) {
        root.insert("answer".into(), json!(answer));
    }
    let items: Vec<Value> = outcome
        .items
        .iter()
        .enumerate()
        .map(|(i, (title, url, text))| {
            json!({
                "title": title,
                "url": url,
                "text": text,
                "id": short_id(),
                "index": i + 1,
            })
        })
        .collect();
    root.insert("items".into(), Value::Array(items));
    root.insert("images".into(), json!(outcome.images));
    root.insert("retrievedAt".into(), json!(retrieved_at));
    serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_else(|_| "{}".into())
}

// ---------------------------------------------------------------------------
// bing_local：零配置 HTML 抓取（BingSearchService.kt 移植）
// ---------------------------------------------------------------------------

const BING_UAS: [&str; 3] = [
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36",
];
const BING_HOSTS: [&str; 2] = ["www.bing.com", "cn.bing.com"];
const BING_MAX_ATTEMPTS: usize = 3;

fn pseudo_random() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0)
}

/// 去标签 + 常见实体还原（jsoup text() 的够用近似）
fn html_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = 0usize;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '<' {
            depth += 1;
            continue;
        }
        if c == '>' {
            depth = depth.saturating_sub(1);
            continue;
        }
        if depth == 0 {
            out.push(c);
        }
    }
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Bing 的 /ck/a 跳转还原（u=a1<base64url>）
fn resolve_bing_link(raw: &str, host: &str) -> String {
    let mut href = raw.trim().to_string();
    if href.starts_with('/') {
        href = format!("https://{host}{href}");
    }
    if href.contains("/ck/a") {
        if let Some(rest) = href.split("?u=").nth(1).or_else(|| href.split("&u=").nth(1)) {
            let u = rest.split('&').next().unwrap_or_default().to_string();
            let payload = u.strip_prefix("a1").or_else(|| u.strip_prefix("a0")).unwrap_or(&u);
            let padded = match payload.len() % 4 {
                0 => payload.to_string(),
                n => format!("{}{}", payload, "=".repeat(4 - n)),
            };
            use base64::Engine;
            if let Ok(bytes) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(padded.trim_end_matches('=')) {
                if let Ok(decoded) = String::from_utf8(bytes) {
                    if decoded.starts_with("http") {
                        return decoded;
                    }
                }
            }
        }
    }
    href
}

fn bing_canonical(url: &str) -> String {
    url.split('#')
        .next()
        .unwrap_or_default()
        .trim_end_matches('/')
        .to_lowercase()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("www.")
        .to_string()
}

async fn bing_search(query: &str) -> Result<SearchOutcome> {
    let mut last_error = String::new();
    let mut had_captcha = false;
    for attempt in 0..BING_MAX_ATTEMPTS {
        let host = BING_HOSTS[attempt % BING_HOSTS.len()];
        let ua = BING_UAS[(pseudo_random() as usize) % BING_UAS.len()];
        let url = format!(
            "https://{host}/search?q={}&count=15&form=QBLH",
            form_urlencoded(query)
        );
        let resp = http_client()
            .get(&url)
            .header(reqwest::header::USER_AGENT, ua)
            .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,image/webp,*/*;q=0.8")
            .header("Accept-Language", "zh-CN,zh")
            .header("Referer", format!("https://{host}/"))
            .header("Cookie", "SRCHHPGUSR=ULSR=1")
            .timeout(Duration::from_secs(8))
            .send()
            .await;
        match resp {
            Err(e) => {
                last_error = format!("{e}");
                tokio::time::sleep(Duration::from_millis(400 + pseudo_random() % 600)).await;
                continue;
            }
            Ok(r) => {
                let body = r.text().await.unwrap_or_default();
                // 先解析结果：有结果即成功。正常 SERP 里永远带着 CSP 域名白名单字样
                // （challenges.cloudflare.com / akchal.bing.com）和表单 action=" 属性，
                // 验证码判定放前面会把每张正常页都误杀（2026-12-17 实测教训）。
                let items = parse_bing_results(&body, host);
                if !items.is_empty() {
                    return Ok(SearchOutcome {
                        answer: None,
                        items,
                        images: Vec::new(),
                        supports_scraping: false,
                    });
                }
                // 零结果才查验证码；只认具体标记（b_captcha 元素 / 标题文案），
                // 不再用 action= + challenge 宽 substring（必误报）。
                let title_tag = regex::Regex::new(r"(?is)<title[^>]*>(.*?)</title>")
                    .unwrap()
                    .captures(&body)
                    .map(|c| html_text(&c[1]))
                    .unwrap_or_default();
                if body.contains("id=\"b_captcha\"")
                    || title_tag.to_lowercase().contains("captcha")
                    || title_tag.contains("验证")
                {
                    had_captcha = true;
                    last_error = "Bing returned a captcha page (rate limited)".into();
                    tokio::time::sleep(Duration::from_millis(800 + pseudo_random() % 1200)).await;
                    continue;
                }
                last_error = "Search failed: no organic results found".into();
                tokio::time::sleep(Duration::from_millis(500 + pseudo_random() % 800)).await;
            }
        }
    }
    if had_captcha {
        bail!("Bing rate limited this device temporarily (captcha). Try again in a minute.")
    }
    bail!("{} after {BING_MAX_ATTEMPTS} attempts", last_error)
}

fn form_urlencoded(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                String::from(b as char)
            }
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn parse_bing_results(html: &str, host: &str) -> Vec<(String, String, String)> {
    let block_re = regex::Regex::new(r#"(?is)<li[^>]*class="[^"]*\bb_algo\b[^"]*"[^>]*>(.*?)</li>"#).unwrap();
    let h2_re = regex::Regex::new(r"(?is)<h2[^>]*>(.*?)</h2>").unwrap();
    let a_re = regex::Regex::new(r#"(?is)<a[^>]*href="([^"]*)""#).unwrap();
    let snippet_re = regex::Regex::new(r#"(?is)<div class="b_caption[^"]*"[^>]*>.*?<p[^>]*>(.*?)</p>"#)
        .or_else(|_| regex::Regex::new(r"(?is)<p[^>]*>(.*?)</p>"))
        .unwrap();
    let ad_re = regex::Regex::new(r#"(?is)class="[^"]*\b(b_ad|b_adSel)\b|\bb_ad\b|data-bing-ad"#).unwrap();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for cap in block_re.captures_iter(html) {
        // 广告标记在 <li> 开标签的 class 上，必须看 cap[0]（整块含开标签）
        if ad_re.is_match(&cap[0]) {
            continue;
        }
        let block = &cap[1];
        let Some(h2) = h2_re.captures(block).map(|c| c[1].to_string()) else {
            continue;
        };
        let title = html_text(&h2);
        if title.is_empty() {
            continue;
        }
        let raw_href = match a_re.captures(&h2) {
            Some(c) => resolve_bing_link(&c[1], host),
            None => continue,
        };
        if !raw_href.starts_with("http") {
            continue;
        }
        let snippet = snippet_re
            .captures(block)
            .map(|c| html_text(&c[1]))
            .unwrap_or_default();
        let canonical = bing_canonical(&raw_href);
        if !seen.insert(canonical) {
            continue;
        }
        out.push((title, raw_href, snippet));
        if out.len() >= 10 {
            break;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// JSON API providers
// ---------------------------------------------------------------------------

impl SearchProvider {
    async fn search(&self, query: &str, topic: Option<&str>, result_size: usize) -> Result<SearchOutcome> {
        match self {
            Self::BingLocal => bing_search(query).await,
            Self::Searxng {
                url,
                engines,
                language,
                username,
                password,
            } => {
                if url.trim().is_empty() {
                    bail!("SearXNG URL cannot be empty");
                }
                let base = url.trim_end_matches('/');
                let mut full = format!("{base}/search?q={}&format=json", form_urlencoded(query));
                if !engines.is_empty() {
                    full.push_str(&format!("&engines={}", form_urlencoded(engines)));
                }
                if !language.is_empty() {
                    full.push_str(&format!("&language={}", form_urlencoded(language)));
                }
                let mut req = http_client().get(&full);
                if !username.is_empty() && !password.is_empty() {
                    use base64::Engine;
                    let token = base64::engine::general_purpose::STANDARD
                        .encode(format!("{username}:{password}"));
                    req = req.header("Authorization", format!("Basic {token}"));
                }
                let resp = req.send().await?;
                let status = resp.status();
                if !status.is_success() {
                    bail!("SearXNG request failed with status {}", status.as_u16());
                }
                let body: Value = resp.json().await.map_err(|e| {
                    anyhow!("Failed to decode SearXNG response: {e}")
                })?;
                Ok(SearchOutcome {
                    answer: None,
                    items: parse_searxng(&body, result_size),
                    images: Vec::new(),
                    supports_scraping: false,
                })
            }
            Self::Brave { api_key } => {
                let url = format!(
                    "https://api.search.brave.com/res/v1/web/search?q={}&count={}",
                    form_urlencoded(query),
                    result_size
                );
                let resp = http_client()
                    .get(&url)
                    .header("Accept", "application/json")
                    .header("X-Subscription-Token", api_key)
                    .send()
                    .await?;
                let status = resp.status();
                if !status.is_success() {
                    let msg = resp.text().await.unwrap_or_default();
                    bail!("Brave search failed with code {}: {}", status.as_u16(), msg);
                }
                let body: Value = resp.json().await?;
                Ok(SearchOutcome {
                    answer: None,
                    items: parse_brave(&body),
                    images: Vec::new(),
                    supports_scraping: false,
                })
            }
            Self::Tavily {
                api_key,
                depth,
                include_answer,
            } => {
                let topic = topic.unwrap_or("general");
                if !matches!(topic, "general" | "news" | "finance") {
                    bail!("topic must be one of `general`, `news`, `finance`");
                }
                let body = json!({
                    "query": query,
                    "max_results": result_size,
                    "search_depth": depth,
                    "topic": topic,
                    "include_answer": if *include_answer { json!("advanced") } else { json!(false) },
                    "include_images": true,
                });
                let resp = http_client()
                    .post("https://api.tavily.com/search")
                    .header("Authorization", format!("Bearer {api_key}"))
                    .json(&body)
                    .send()
                    .await?;
                let status = resp.status();
                if !status.is_success() {
                    bail!("Tavily response failed #{}", status.as_u16());
                }
                let body: Value = resp.json().await?;
                Ok(parse_tavily(&body))
            }
            Self::Zhipu { api_key } => {
                let body = json!({
                    "search_query": query,
                    "search_engine": "search_std",
                    "count": result_size,
                });
                let resp = http_client()
                    .post("https://open.bigmodel.cn/api/paas/v4/web_search")
                    .header("Authorization", format!("Bearer {api_key}"))
                    .json(&body)
                    .send()
                    .await?;
                let status = resp.status();
                if !status.is_success() {
                    let msg = resp.text().await.unwrap_or_default();
                    bail!("Zhipu search response failed #{}: {}", status.as_u16(), msg);
                }
                let body: Value = resp.json().await?;
                Ok(SearchOutcome {
                    answer: None,
                    items: parse_zhipu(&body),
                    images: Vec::new(),
                    supports_scraping: false,
                })
            }
        }
    }

    /// 仅 Tavily 有 `scrapingParameters` → scrape_web 的注册判定
    fn supports_scraping(&self) -> bool {
        matches!(self, Self::Tavily { .. })
    }

    /// Tavily /extract（Kotlin TavilySearchService.scrape）
    async fn scrape(&self, url: &str) -> Result<Value> {
        let Self::Tavily { api_key, .. } = self else {
            bail!("Scraping is not supported for this search provider");
        };
        let resp = http_client()
            .post("https://api.tavily.com/extract")
            .header("Authorization", format!("Bearer {api_key}"))
            .json(&json!({ "urls": [url] }))
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            bail!("Tavily extract response failed #{}", status.as_u16());
        }
        let body: Value = resp.json().await?;
        Ok(json!({ "urls": parse_tavily_extract(&body), "retrievedAt": now_rfc3339() }))
    }
}

// ---------------------------------------------------------------------------
// 响应解析（纯函数，测试对拍用）
// ---------------------------------------------------------------------------

type Item = (String, String, String);

fn triple(
    r: &Value,
    title: &str,
    url: &str,
    text: &str,
) -> Item {
    (
        r.get(title).and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        r.get(url).and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        r.get(text).and_then(|v| v.as_str()).unwrap_or_default().to_string(),
    )
}

fn items_from(body: &Value, path: &[&str], url_key: &str, text_key: &str) -> Vec<Item> {
    let mut cur = body;
    for k in path {
        cur = cur.get(*k).unwrap_or(&Value::Null);
    }
    cur.as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|r| triple(&r, "title", url_key, text_key))
        .collect()
}

fn parse_searxng(body: &Value, limit: usize) -> Vec<Item> {
    items_from(body, &["results"], "url", "content")
        .into_iter()
        .take(limit)
        .collect()
}

fn parse_brave(body: &Value) -> Vec<Item> {
    items_from(body, &["web", "results"], "url", "description")
}

fn parse_zhipu(body: &Value) -> Vec<Item> {
    items_from(body, &["search_result"], "link", "content")
}

fn parse_tavily(body: &Value) -> SearchOutcome {
    SearchOutcome {
        answer: body.get("answer").and_then(|v| v.as_str()).map(String::from),
        items: items_from(body, &["results"], "url", "content"),
        images: body
            .get("images")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect(),
        supports_scraping: true,
    }
}

fn parse_tavily_extract(body: &Value) -> Vec<Value> {
    body.get("results")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|r| {
            json!({
                "url": r.get("url").and_then(|v| v.as_str()).unwrap_or_default(),
                "content": r.get("raw_content").and_then(|v| v.as_str()).unwrap_or_default(),
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// AgentTool 接线（ChatToolFactory.kt:63 的 Rust 等价）
// ---------------------------------------------------------------------------

pub struct WebSearchTool {
    settings: SettingsStore,
    /// Kotlin 在 createTools 时把当天日期烧进描述；Rust 侧工具每轮生成新建一次，等价
    description: String,
    has_topic: bool,
}

impl WebSearchTool {
    fn new(settings: SettingsStore) -> Self {
        let description = format!(
            "Search the web for up-to-date or specific information.\n\
             Use this when the user asks for the latest news, current facts, or needs verification.\n\
             Do not treat result order as proof of freshness. Prefer primary sources and inspect\n\
             each result's title, URL, publication date, and content before making a current claim.\n\
             Use the optional publication-date and domain filters only when they match the question.\n\
             If a date or primary source is missing, or sources conflict, run another focused search\n\
             or use scrape_web to verify the most relevant source before answering.\n\
             Generate focused keywords and run multiple searches if needed.\n\
             Today is {}.\n\n\
             Response format:\n\
             - retrievedAt is the local retrieval time, never a publication date\n\
             - items[].id (short id), index, title, url, publishedDate (if supplied), highlights (if supplied), text\n\
             - images[]: image urls related to the query (may be empty)\n\n\
             Citations:\n\
             - After using results, add `[citation,domain](id)` after the sentence.\n\
             - Multiple citations are allowed.\n\
             - If no results are cited, omit citations.\n\n\
             Images:\n\
             - When images help the user understand the answer, embed relevant ones using Markdown: `![](url)`.\n\
             - Embed 2 to 4 images, and only use urls from `images[]` (never fabricate or alter urls).\n\
             - Usually place the images at the very beginning of your reply; skip them entirely if none are relevant.\n\n\
             Example:\n\
             The capital of France is Paris. [citation,example.com](abc123)\n\
             The population is about 2.1 million. [citation,example.com](abc123) [citation,example2.com](def456)",
            chrono::Local::now().format("%Y-%m-%d")
        );
        let has_topic = SearchProvider::from_settings(&settings.snapshot())
            .map(|p| matches!(p, SearchProvider::Tavily { .. }))
            .unwrap_or(false);
        Self {
            settings,
            description,
            has_topic,
        }
    }
}

#[async_trait]
impl AgentTool for WebSearchTool {
    fn name(&self) -> &str {
        "search_web"
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn parameters(&self) -> Option<Value> {
        let mut properties = Map::new();
        properties.insert(
            "query".into(),
            json!({ "type": "string", "description": SEARCH_QUERY_DESCRIPTION }),
        );
        // topic 参数只有 Tavily 暴露（Kotlin parameters(options) 按服务商给 schema）
        if self.has_topic {
            properties.insert(
                "topic".into(),
                json!({
                    "type": "string",
                    "description": "search topic (one of `general`, `news`, `finance`)",
                    "enum": ["general", "news", "finance"]
                }),
            );
        }
        Some(json!({
            "type": "object",
            "properties": properties,
            "required": ["query"]
        }))
    }

    async fn execute(&self, args: Value) -> Result<Vec<UIMessagePart>> {
        let settings = self.settings.snapshot();
        let provider = SearchProvider::from_settings(&settings)?;
        let query = args
            .get("query")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("query is required"))?;
        let topic = args.get("topic").and_then(|v| v.as_str());
        let outcome = provider
            .search(query, topic, SearchProvider::result_size(&settings))
            .await?;
        Ok(vec![UIMessagePart::text(outcome_to_json(
            outcome,
            &now_rfc3339(),
        ))])
    }
}

pub struct ScrapeWebTool {
    settings: SettingsStore,
}

#[async_trait]
impl AgentTool for ScrapeWebTool {
    fn name(&self) -> &str {
        "scrape_web"
    }

    fn description(&self) -> &str {
        concat!(
            "Scrape a URL for detailed page content.\n",
            "Use this when the user requests content from a specific page, when search snippets are insufficient,\n",
            "or when a current claim needs verification against a specific source.\n",
            "Avoid using it for common questions unless the user asks."
        )
    }

    fn parameters(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {
                "url": { "type": "string", "description": "url to scrape" }
            },
            "required": ["url"]
        }))
    }

    async fn execute(&self, args: Value) -> Result<Vec<UIMessagePart>> {
        let settings = self.settings.snapshot();
        let provider = SearchProvider::from_settings(&settings)?;
        let url = args
            .get("url")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("url is required"))?;
        let payload = provider.scrape(url).await?;
        Ok(vec![UIMessagePart::text(
            serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".into()),
        )])
    }
}

/// `createSearchTools(settings)`：search_web 恒有；当前服务商支持抓取时再加 scrape_web。
/// 调用方（ChatService）判定 `assistant.enableWebSearch && !模型原生 search` 后调用。
pub fn build_search_tools(settings: SettingsStore) -> Vec<std::sync::Arc<dyn AgentTool>> {
    let mut tools: Vec<std::sync::Arc<dyn AgentTool>> =
        vec![std::sync::Arc::new(WebSearchTool::new(settings.clone()))];
    if SearchProvider::from_settings(&settings.snapshot())
        .map(|p| p.supports_scraping())
        .unwrap_or(false)
    {
        tools.push(std::sync::Arc::new(ScrapeWebTool { settings }));
    }
    tools
}

// ---------------------------------------------------------------------------
// tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_text_strips_tags_and_decodes_entities() {
        assert_eq!(html_text("<h2>Rust &amp; <b>tower&#39;s</b> h</h2>  &nbsp;next"), "Rust & tower's h next");
    }

    #[test]
    fn resolve_bing_link_decodes_ck_a() {
        use base64::Engine;
        let target = "https://rust-lang.github.io/async-book/";
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(target.as_bytes());
        let href = format!("/ck/a?!&&p=xx&utm=1&u=a1{b64}&ntf=1");
        assert_eq!(resolve_bing_link(&href, "www.bing.com"), target);
        // 直链原样保留
        assert_eq!(resolve_bing_link("https://example.com/a", "www.bing.com"), "https://example.com/a");
    }

    fn bing_block(title: &str, href: &str, snippet: &str) -> String {
        format!(
            "<li class=\"b_algo\"><h2><a href=\"{href}\">{title}</a></h2><div class=\"b_caption\"><p>{snippet}</p></div></li>"
        )
    }

    #[test]
    fn parse_bing_results_filters_ads_and_dedupes() {
        let html = format!(
            "{}{}{}",
            bing_block("First", "https://a.example.com/x/", "one"),
            // 广告块：含 b_ad 标记，跳过
            bing_block("Ad", "https://ad.example.com/", "buy").replace("b_algo", "b_algo b_ad"),
            // 同 canonical（www/尾斜杠差异）重复 → 去重
            bing_block("First dup", "https://www.a.example.com/x", "dup"),
        );
        let out = parse_bing_results(&html, "www.bing.com");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].0, "First");
        assert_eq!(out[0].1, "https://a.example.com/x/");
        assert_eq!(out[0].2, "one");
    }

    #[test]
    fn outcome_to_json_shape() {
        let out = outcome_to_json(
            SearchOutcome {
                answer: Some("42".into()),
                items: vec![("t".into(), "https://u".into(), "s".into())],
                images: vec!["https://img".into()],
                supports_scraping: false,
            },
            "2026-12-07T00:00:00Z",
        );
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["answer"], json!("42"));
        assert_eq!(v["items"][0]["index"], json!(1));
        assert_eq!(v["items"][0]["id"].as_str().unwrap().len(), 6);
        assert_eq!(v["images"][0], json!("https://img"));
        assert_eq!(v["retrievedAt"], json!("2026-12-07T00:00:00Z"));
    }

    #[test]
    fn json_provider_parsers() {
        let brave = json!({"web":{"results":[{"title":"B","url":"https://b","description":"d"}]}});
        assert_eq!(parse_brave(&brave)[0].2, "d");

        let tavily = json!({"answer":"A","results":[{"title":"T","url":"https://t","content":"c"}],"images":["https://i"]});
        let o = parse_tavily(&tavily);
        assert_eq!(o.answer.as_deref(), Some("A"));
        assert_eq!(o.items.len(), 1);
        assert_eq!(o.images.len(), 1);
        assert!(o.supports_scraping);

        let zhipu = json!({"search_result":[{"title":"Z","link":"https://z","content":"zc"}]});
        assert_eq!(parse_zhipu(&zhipu)[0].1, "https://z");

        let sx = json!({"results":[
            {"title":"S","url":"https://s","content":"sc"},
            {"title":"S2","url":"https://s2","content":"sc2"}
        ]});
        assert_eq!(parse_searxng(&sx, 1).len(), 1);

        let extract = json!({"results":[{"url":"https://e","raw_content":"body text"}]});
        let urls = parse_tavily_extract(&extract);
        assert_eq!(urls[0]["content"], json!("body text"));
    }

    #[test]
    fn unsupported_type_gives_actionable_error() {
        let settings = json!({
            "searchServices": [{"id":"x","type":"exa","apiKey":"k"}],
            "searchServiceSelected": 0
        });
        let err = SearchProvider::from_settings(&settings).unwrap_err().to_string();
        assert!(err.contains("not supported by Longwave"), "{err}");
    }

    #[test]
    fn provider_selection_and_defaults() {
        // tavily 默认 depth=advanced / includeAnswer=true；空列表报 actionable 错误
        let settings = json!({
            "searchServices": [
                {"type": "bing_local"},
                {"type": "tavily", "apiKey": "k"}
            ],
            "searchServiceSelected": 1
        });
        match SearchProvider::from_settings(&settings).unwrap() {
            SearchProvider::Tavily { depth, include_answer, .. } => {
                assert_eq!(depth, "advanced");
                assert!(include_answer);
            }
            _ => panic!("wrong provider"),
        }
        assert!(matches!(
            SearchProvider::from_settings(&json!({"searchServices": [], "searchServiceSelected": 0})),
            Err(e) if e.to_string().contains("No search service configured")
        ));
    }

    // searxng：URL 可配 → 假实例 e2e（校验 query/engines/language/format=json/basic-auth）
    #[tokio::test]
    async fn searxng_e2e_against_fake_instance() {
        use axum::{routing::get, Json, Router};
        let seen: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>> = Default::default();
        let seen2 = seen.clone();
        let app = Router::new().route("/search", get(move |h: axum::http::HeaderMap, uri: axum::http::Uri| {
            let seen2 = seen2.clone();
            async move {
                let auth = h
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_string();
                seen2.lock().unwrap().push((uri.query().unwrap_or_default().to_string(), auth));
                Json(json!({"results": [
                    {"title": "R", "url": "https://r.example", "content": "rc", "extra": "ignored"}
                ]}))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let base = format!("http://{addr}");

        let provider = SearchProvider::Searxng {
            url: format!("{base}/"), // 尾斜杠应被 trim
            engines: "google,bing".into(),
            language: "zh-cn".into(),
            username: "u".into(),
            password: "p".into(),
        };
        let outcome = provider.search("rust tokio", None, 5).await.unwrap();
        assert_eq!(outcome.items.len(), 1);
        assert_eq!(outcome.items[0].1, "https://r.example");
        let (query, auth) = seen.lock().unwrap()[0].clone();
        assert!(query.contains("q=rust+tokio"), "{query}");
        assert!(query.contains("format=json"), "{query}");
        assert!(query.contains("engines=google%2Cbing"), "{query}");
        assert!(query.contains("language=zh-cn"), "{query}");
        // Basic base64("u:p") = dTpw
        assert_eq!(auth, "Basic dTpw");

        // 空 URL → actionable 错误
        let bad = SearchProvider::Searxng {
            url: " ".into(),
            engines: String::new(),
            language: String::new(),
            username: String::new(),
            password: String::new(),
        };
        let err = bad.search("q", None, 5).await.unwrap_err().to_string();
        assert!(err.contains("URL cannot be empty"), "{err}");
    }

    // 工具装配：tavily → search_web + scrape_web（schema 带 topic），bing_local → 只有 search_web
    #[tokio::test]
    async fn tool_assembly_per_provider() {
        let dir = std::env::temp_dir().join(format!("lw-search-tools-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = |svc: Value| {
            let dir = dir.clone();
            async move {
                let path = dir.join(format!("s-{}.json", svc["type"].as_str().unwrap()));
                SettingsStore::open(
                    &path,
                    json!({"searchServices": [svc], "searchServiceSelected": 0}),
                )
                .await
                .unwrap()
            }
        };
        let tools = build_search_tools(store(json!({"type": "tavily", "apiKey": "k"})).await);
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0].name(), "search_web");
        assert_eq!(tools[1].name(), "scrape_web");
        let params = tools[0].parameters().unwrap();
        assert!(params["properties"]["topic"]["enum"].is_array());
        // 描述含当天日期（Kotlin 在 createTools 时烧日期，等价）
        assert!(tools[0]
            .description()
            .contains(&chrono::Local::now().format("%Y-%m-%d").to_string()));

        let tools = build_search_tools(store(json!({"type": "bing_local"})).await);
        assert_eq!(tools.len(), 1);
        let params = tools[0].parameters().unwrap();
        assert!(params["properties"].get("topic").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
