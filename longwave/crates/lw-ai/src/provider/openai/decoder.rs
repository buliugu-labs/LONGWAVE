//! `ChatCompletionsStreamDecoder` 移植：OpenAI Chat Completions 的 SSE data → StreamChunk。
//!
//! 忠实复刻 Kotlin 行为，包括对脏中转的容忍：
//! - `[DONE]` 结束；`data: null` 等非对象行跳过；payload 内嵌 error 直接抛；
//! - tool_calls 缺 id 时用 `{responseId}:tool-{index}` 合成并缓存；
//! - usage 的 cached_tokens 三家方言（嵌套 prompt_tokens_details / 顶层 cached_tokens / deepseek prompt_cache_hit_tokens）。
use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use crate::provider::types::ProviderError;
use crate::ui::annotation::UIMessageAnnotation;
use crate::ui::chunk::StreamChunk;
use crate::ui::part::{ReasoningType, UIMessagePart};
use crate::ui::time;
use crate::ui::usage::TokenUsage;

#[derive(Debug)]
pub struct DecodeResult {
    pub chunks: Vec<StreamChunk>,
    pub completed: bool,
}
pub struct ChatCompletionsStreamDecoder {
    stream_state: StreamState,
    tool_ids_by_index: HashMap<usize, String>,
    reasoning_details_by_index: BTreeMap<usize, Value>,
    response_id: Option<String>,
    response_model: Option<String>,
    finish_reason: Option<String>,
    finished: bool,
}

impl Default for ChatCompletionsStreamDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl ChatCompletionsStreamDecoder {
    pub fn new() -> Self {
        Self {
            stream_state: StreamState::default(),
            tool_ids_by_index: HashMap::new(),
            reasoning_details_by_index: BTreeMap::new(),
            response_id: None,
            response_model: None,
            finish_reason: None,
            finished: false,
        }
    }

    /// 处理一条 SSE 事件的 data 字段（可含多行 JSON）
    pub fn accept(&mut self, data: &str) -> Result<DecodeResult, ProviderError> {
        if self.finished {
            return Ok(DecodeResult {
                chunks: Vec::new(),
                completed: true,
            });
        }
        if data == "[DONE]" {
            let chunks = self.finish();
            return Ok(DecodeResult {
                chunks,
                completed: true,
            });
        }

        let mut chunks = Vec::new();
        for line in data.trim().lines().filter(|l| !l.trim().is_empty()) {
            // 部分中转会夹杂 `data: null` 之类的非对象行，直接跳过
            let Ok(payload) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let Some(payload) = payload.as_object() else {
                continue;
            };

            if let Some(error) = payload.get("error") {
                return Err(crate::provider::openai::error::parse_error_detail(error));
            }
            if let Some(id) = payload.get("id").and_then(Value::as_str) {
                self.response_id = Some(id.to_string());
            }
            if let Some(model) = payload.get("model").and_then(Value::as_str) {
                self.response_model = Some(model.to_string());
            }

            let choice = payload
                .get("choices")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_object);
            if let Some(choice) = choice {
                let message = choice
                    .get("delta")
                    .or_else(|| choice.get("message"))
                    .and_then(Value::as_object);
                if let Some(message) = message {
                    // tool_calls 走单独通道，content 通道先剥离它
                    let without_tools: serde_json::Map<String, Value> = message
                        .iter()
                        .filter(|(k, _)| k.as_str() != "tool_calls")
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    let parsed = self.parse_message(&Value::Object(without_tools))?;
                    chunks.extend(self.stream_state.append(
                        &parsed.0,
                        &parsed.1,
                        self.response_id.as_deref(),
                    ));

                    if let Some(tool_calls) = message.get("tool_calls").and_then(Value::as_array) {
                        for (fallback_index, element) in tool_calls.iter().enumerate() {
                            let Some(tool_call) = element.as_object() else {
                                continue;
                            };
                            let index = tool_call
                                .get("index")
                                .and_then(Value::as_u64)
                                .map(|i| i as usize)
                                .unwrap_or(fallback_index);
                            let tool_id = match tool_call.get("id").and_then(Value::as_str) {
                                Some(id) => {
                                    self.tool_ids_by_index.insert(index, id.to_string());
                                    id.to_string()
                                }
                                None => self
                                    .tool_ids_by_index
                                    .entry(index)
                                    .or_insert_with(|| {
                                        format!(
                                            "{}:tool-{index}",
                                            self.response_id
                                                .clone()
                                                .unwrap_or_else(|| "response".into())
                                        )
                                    })
                                    .clone(),
                            };
                            let function = tool_call.get("function").and_then(Value::as_object);
                            let tool_name = function
                                .and_then(|f| f.get("name"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let input = function
                                .and_then(|f| f.get("arguments"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let parts = vec![UIMessagePart::Tool {
                                tool_call_id: tool_id,
                                tool_name,
                                input,
                                output: Vec::new(),
                                approval_state: Default::default(),
                                metadata: None,
                                started_at: None,
                                finished_at: None,
                            }];
                            chunks.extend(self.stream_state.append(
                                &parts,
                                &[],
                                self.response_id.as_deref(),
                            ));
                        }
                    }
                }
                if let Some(fr) = choice.get("finish_reason").and_then(Value::as_str) {
                    self.finish_reason = Some(fr.to_string());
                }
            }
            if let Some(usage) = payload.get("usage").and_then(Value::as_object) {
                if let Some(usage) = parse_usage(usage) {
                    chunks.push(StreamChunk::Usage { usage });
                }
            }
        }
        Ok(DecodeResult {
            chunks,
            completed: false,
        })
    }

    /// 流被关闭但没收到 [DONE] 时的收尾
    pub fn on_closed(&mut self) -> Vec<StreamChunk> {
        self.finish()
    }

    fn finish(&mut self) -> Vec<StreamChunk> {
        if self.finished {
            return Vec::new();
        }
        self.finished = true;
        self.stream_state.finish(
            self.finish_reason.take(),
            self.response_id.clone(),
            self.response_model.clone(),
        )
    }

    /// delta/message → (parts, annotations)
    fn parse_message(
        &mut self,
        payload: &Value,
    ) -> Result<(Vec<UIMessagePart>, Vec<UIMessageAnnotation>), ProviderError> {
        let obj = payload.as_object().expect("object checked by caller");
        let parsed_content = parse_chat_completions_content(obj.get("content"));
        let content = parsed_content.0;
        let reasoning = obj
            .get("reasoning_content")
            .and_then(Value::as_str)
            .or_else(|| obj.get("reasoning").and_then(Value::as_str))
            .map(|s| s.to_string())
            .or(parsed_content.1);
        let reasoning_metadata = self
            .accumulate_reasoning_details(obj.get("reasoning_details").and_then(Value::as_array));
        let images: Vec<&Value> = obj
            .get("images")
            .and_then(Value::as_array)
            .map(|a| a.iter().collect())
            .unwrap_or_default();

        let mut parts = Vec::new();
        if !reasoning.as_deref().unwrap_or("").is_empty() || reasoning_metadata.is_some() {
            parts.push(UIMessagePart::Reasoning {
                reasoning: reasoning.unwrap_or_default(),
                created_at: time::kotlinx_instant_now(),
                finished_at: None,
                metadata: reasoning_metadata,
                reasoning_type: ReasoningType::ReasoningText,
            });
        }
        if !content.is_empty() {
            parts.push(UIMessagePart::text(content));
        }
        for image in images {
            let Some(image_object) = image.as_object() else {
                continue;
            };
            if image_object.get("type").and_then(Value::as_str) != Some("image_url") {
                continue;
            }
            let Some(url) = image_object
                .get("image_url")
                .and_then(Value::as_object)
                .and_then(|i| i.get("url"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            // Kotlin require(url.startsWith("data:image"))
            if !url.starts_with("data:image") {
                return Err(ProviderError::http("Only data uri is supported"));
            }
            let data = url
                .strip_prefix("data:image/png;base64,")
                .unwrap_or(url)
                .to_string();
            parts.push(UIMessagePart::Image {
                url: data,
                metadata: None,
            });
        }

        let annotation_values: Vec<&Value> = obj
            .get("annotations")
            .and_then(Value::as_array)
            .map(|a| a.iter().collect())
            .unwrap_or_default();
        let annotations = parse_annotations(&annotation_values)?;
        Ok((parts, annotations))
    }

    /// OpenRouter reasoning_details 按 index 累积合并（delta 字段拼接）
    fn accumulate_reasoning_details(&mut self, details: Option<&Vec<Value>>) -> Option<Value> {
        let details = details?;
        for (fallback_index, element) in details.iter().enumerate() {
            let Some(incoming) = element.as_object() else {
                continue;
            };
            let index = incoming
                .get("index")
                .and_then(Value::as_u64)
                .map(|i| i as usize)
                .unwrap_or(fallback_index);
            let merged =
                merge_reasoning_detail(self.reasoning_details_by_index.get(&index), incoming);
            self.reasoning_details_by_index.insert(index, merged);
        }
        Some(Value::Object(serde_json::Map::from_iter([(
            "openrouter_reasoning_details".to_string(),
            Value::Array(self.reasoning_details_by_index.values().cloned().collect()),
        )])))
    }
}

const REASONING_DETAIL_DELTA_FIELDS: [&str; 4] = ["text", "summary", "data", "signature"];

fn merge_reasoning_detail(
    existing: Option<&Value>,
    incoming: &serde_json::Map<String, Value>,
) -> Value {
    let mut result = existing
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let has_existing = existing.is_some();
    for (key, value) in incoming {
        let delta = value.as_str();
        if has_existing && REASONING_DETAIL_DELTA_FIELDS.contains(&key.as_str()) && delta.is_some()
        {
            let previous = result
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            result.insert(
                key.clone(),
                Value::String(format!("{previous}{}", delta.unwrap())),
            );
        } else {
            result.insert(key.clone(), value.clone());
        }
    }
    Value::Object(result)
}

/// (text, reasoning)：字符串 content 直取；块数组按 type 收集（Mistral thinking 块）
pub(crate) fn parse_chat_completions_content(content: Option<&Value>) -> (String, Option<String>) {
    if let Some(Value::String(s)) = content {
        return (s.clone(), None);
    }
    let Some(chunks) = content.and_then(Value::as_array) else {
        return (String::new(), None);
    };
    let mut text = String::new();
    let mut reasoning = String::new();
    for element in chunks {
        let Some(chunk) = element.as_object() else {
            continue;
        };
        match chunk.get("type").and_then(Value::as_str) {
            Some("text") => text.push_str(chunk.get("text").and_then(Value::as_str).unwrap_or("")),
            Some("thinking") => {
                if let Some(inner_chunks) = chunk.get("thinking").and_then(Value::as_array) {
                    for inner in inner_chunks {
                        if inner.get("type").and_then(Value::as_str) == Some("text") {
                            reasoning
                                .push_str(inner.get("text").and_then(Value::as_str).unwrap_or(""));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    (
        text,
        if reasoning.is_empty() {
            None
        } else {
            Some(reasoning)
        },
    )
}

pub(crate) fn parse_annotations(
    array: &[&Value],
) -> Result<Vec<UIMessageAnnotation>, ProviderError> {
    let mut out = Vec::new();
    for element in array {
        let annotation = element
            .as_object()
            .ok_or_else(|| ProviderError::http("type is null"))?;
        let type_ = annotation
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| ProviderError::http("type is null"))?;
        match type_ {
            "url_citation" => {
                let citation = annotation.get("url_citation").and_then(Value::as_object);
                out.push(UIMessageAnnotation::UrlCitation {
                    title: citation
                        .and_then(|c| c.get("title"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    url: citation
                        .and_then(|c| c.get("url"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                });
            }
            other => {
                return Err(ProviderError::http(format!(
                    "unknown annotation type: {other}"
                )))
            }
        }
    }
    Ok(out)
}

/// usage → TokenUsage，cached_tokens 三家方言兜底
pub(crate) fn parse_usage(usage: &serde_json::Map<String, Value>) -> Option<TokenUsage> {
    Some(TokenUsage {
        prompt_tokens: usage
            .get("prompt_tokens")
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32,
        completion_tokens: usage
            .get("completion_tokens")
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32,
        total_tokens: usage
            .get("total_tokens")
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32,
        cached_tokens: usage
            .get("prompt_tokens_details")
            .and_then(Value::as_object)
            .and_then(|d| d.get("cached_tokens"))
            .and_then(Value::as_i64)
            .or_else(|| usage.get("cached_tokens").and_then(Value::as_i64))
            .or_else(|| usage.get("prompt_cache_hit_tokens").and_then(Value::as_i64))
            .unwrap_or(0) as i32,
    })
}

/// `ChatCompletionsStreamState`：文本/推理/图片互斥开启、工具按 id 追踪的有限状态机
#[derive(Default)]
struct StreamState {
    sequence: u64,
    text_id: Option<String>,
    reasoning_id: Option<String>,
    image_id: Option<String>,
    open_tool_ids: Vec<String>,
    last_tool_id: Option<String>,
}

impl StreamState {
    fn append(
        &mut self,
        parts: &[UIMessagePart],
        annotations: &[UIMessageAnnotation],
        source_id: Option<&str>,
    ) -> Vec<StreamChunk> {
        let mut out = Vec::new();
        for part in parts {
            match part {
                UIMessagePart::Text { text, .. } => {
                    if text.is_empty() {
                        continue;
                    }
                    out.extend(self.close_reasoning());
                    out.extend(self.close_image());
                    out.extend(self.close_tools());
                    let (id, started) = match &self.text_id {
                        Some(id) => (id.clone(), Vec::new()),
                        None => {
                            let id = self.next_id(source_id, "text");
                            self.text_id = Some(id.clone());
                            (
                                id.clone(),
                                vec![StreamChunk::TextStart { id, metadata: None }],
                            )
                        }
                    };
                    out.extend(started);
                    out.push(StreamChunk::TextDelta {
                        id,
                        text: text.clone(),
                        metadata: None,
                    });
                }
                UIMessagePart::Reasoning {
                    reasoning,
                    metadata,
                    reasoning_type,
                    ..
                } => {
                    if reasoning.is_empty() && metadata.is_none() {
                        continue;
                    }
                    out.extend(self.close_text());
                    out.extend(self.close_image());
                    out.extend(self.close_tools());
                    let (id, started) = match &self.reasoning_id {
                        Some(id) => (id.clone(), Vec::new()),
                        None => {
                            let id = self.next_id(source_id, "reasoning");
                            self.reasoning_id = Some(id.clone());
                            (
                                id.clone(),
                                vec![StreamChunk::ReasoningStart {
                                    id,
                                    metadata: metadata.clone(),
                                    reasoning_type: *reasoning_type,
                                }],
                            )
                        }
                    };
                    out.extend(started);
                    out.push(StreamChunk::ReasoningDelta {
                        id,
                        text: reasoning.clone(),
                        metadata: metadata.clone(),
                        reasoning_type: *reasoning_type,
                    });
                }
                UIMessagePart::Tool {
                    tool_call_id,
                    tool_name,
                    input,
                    metadata,
                    ..
                } => {
                    out.extend(self.close_text());
                    out.extend(self.close_reasoning());
                    out.extend(self.close_image());
                    let id = if !tool_call_id.is_empty() {
                        tool_call_id.clone()
                    } else {
                        self.last_tool_id
                            .clone()
                            .unwrap_or_else(|| self.next_id(source_id, "tool"))
                    };
                    let mut name_delta = tool_name.clone();
                    if !self.open_tool_ids.contains(&id) {
                        self.open_tool_ids.push(id.clone());
                        name_delta = String::new();
                        out.push(StreamChunk::ToolCallStart {
                            id: id.clone(),
                            tool_name: tool_name.clone(),
                            metadata: metadata.clone(),
                        });
                    }
                    self.last_tool_id = Some(id.clone());
                    if !name_delta.is_empty() || !input.is_empty() {
                        out.push(StreamChunk::ToolCallDelta {
                            id,
                            tool_name_delta: name_delta,
                            input_delta: input.clone(),
                            metadata: metadata.clone(),
                        });
                    }
                }
                UIMessagePart::Image { url, metadata } => {
                    out.extend(self.close_text());
                    out.extend(self.close_reasoning());
                    out.extend(self.close_tools());
                    let (id, started) = match &self.image_id {
                        Some(id) => (id.clone(), Vec::new()),
                        None => {
                            let id = self.next_id(source_id, "image");
                            self.image_id = Some(id.clone());
                            (
                                id.clone(),
                                vec![StreamChunk::ImageStart {
                                    id,
                                    mime_type: "image/png".into(),
                                    metadata: metadata.clone(),
                                }],
                            )
                        }
                    };
                    out.extend(started);
                    // 剥掉 data URL 前缀只发 base64 数据
                    let data = url.rsplit(";base64,").next().unwrap_or(url).to_string();
                    out.push(StreamChunk::ImageDelta {
                        id,
                        data,
                        metadata: metadata.clone(),
                    });
                }
                _ => {}
            }
        }
        if !annotations.is_empty() {
            out.push(StreamChunk::Annotations {
                annotations: annotations.to_vec(),
            });
        }
        out
    }

    fn finish(
        &mut self,
        reason: Option<String>,
        response_id: Option<String>,
        model: Option<String>,
    ) -> Vec<StreamChunk> {
        let mut out = Vec::new();
        out.extend(self.close_text());
        out.extend(self.close_reasoning());
        out.extend(self.close_image());
        out.extend(self.close_tools());
        out.push(StreamChunk::Finish {
            finish_reason: reason,
            response_id,
            model,
        });
        out
    }

    fn close_text(&mut self) -> Vec<StreamChunk> {
        self.text_id
            .take()
            .map(|id| vec![StreamChunk::TextEnd { id }])
            .unwrap_or_default()
    }

    fn close_reasoning(&mut self) -> Vec<StreamChunk> {
        self.reasoning_id
            .take()
            .map(|id| vec![StreamChunk::ReasoningEnd { id, metadata: None }])
            .unwrap_or_default()
    }

    fn close_image(&mut self) -> Vec<StreamChunk> {
        self.image_id
            .take()
            .map(|id| vec![StreamChunk::ImageEnd { id }])
            .unwrap_or_default()
    }

    fn close_tools(&mut self) -> Vec<StreamChunk> {
        let ids = std::mem::take(&mut self.open_tool_ids);
        self.last_tool_id = None;
        ids.into_iter()
            .map(|id| StreamChunk::ToolCallEnd { id })
            .collect()
    }

    fn next_id(&mut self, source_id: Option<&str>, kind: &str) -> String {
        self.sequence += 1;
        match source_id.filter(|s| !s.is_empty()) {
            Some(sid) => format!("{sid}:{kind}-{}", self.sequence),
            None => format!("{kind}-{}", self.sequence),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::handler::StreamChunkHandler;
    use crate::ui::{MessageRole, UIMessage};

    fn feed(decoder: &mut ChatCompletionsStreamDecoder, data: &str) -> Vec<StreamChunk> {
        decoder.accept(data).unwrap().chunks
    }

    #[test]
    fn text_stream_lifecycle() {
        let mut d = ChatCompletionsStreamDecoder::new();
        let chunks = feed(
            &mut d,
            r#"{"id":"resp-1","model":"gpt-4o","choices":[{"delta":{"content":"Hel"}}]}"#,
        );
        assert!(matches!(&chunks[0], StreamChunk::TextStart { id, .. } if id == "resp-1:text-1"));
        assert!(matches!(&chunks[1], StreamChunk::TextDelta { text, .. } if text == "Hel"));
        let chunks = feed(&mut d, r#"{"choices":[{"delta":{"content":"lo"}}]}"#);
        // 复用同一 text part id，不再发 Start
        assert_eq!(chunks.len(), 1);
        assert!(
            matches!(&chunks[0], StreamChunk::TextDelta { id, text, .. } if id == "resp-1:text-1" && text == "lo")
        );

        let r = d.accept("[DONE]").unwrap();
        assert!(r.completed);
        assert!(r
            .chunks
            .iter()
            .any(|c| matches!(c, StreamChunk::TextEnd { .. })));
        assert!(r.chunks.iter().any(|c| matches!(c, StreamChunk::Finish { finish_reason: None, response_id: Some(id), .. } if id == "resp-1")));
        // 二次收尾幂等
        assert!(d.on_closed().is_empty());
    }

    #[test]
    fn reasoning_then_text_switch() {
        let mut d = ChatCompletionsStreamDecoder::new();
        let chunks = feed(
            &mut d,
            r#"{"choices":[{"delta":{"reasoning_content":"think"}}]}"#,
        );
        assert!(matches!(&chunks[0], StreamChunk::ReasoningStart { .. }));
        assert!(matches!(&chunks[1], StreamChunk::ReasoningDelta { text, .. } if text == "think"));
        let chunks = feed(&mut d, r#"{"choices":[{"delta":{"content":"answer"}}]}"#);
        // 正文开始必须先闭合思考
        assert!(matches!(&chunks[0], StreamChunk::ReasoningEnd { .. }));
        assert!(matches!(&chunks[1], StreamChunk::TextStart { .. }));
    }

    #[test]
    fn tool_call_incremental_synthesized_id() {
        let mut d = ChatCompletionsStreamDecoder::new();
        // 首帧带 id + name
        let chunks = feed(
            &mut d,
            r#"{"id":"r-9","choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_abc","function":{"name":"get_weather","arguments":""}}]}}]}"#,
        );
        assert_eq!(chunks.len(), 1);
        assert!(
            matches!(&chunks[0], StreamChunk::ToolCallStart { id, tool_name, .. } if id == "call_abc" && tool_name == "get_weather")
        );
        // 后续帧只有 arguments：不再发 Start，id 从缓存取
        let chunks = feed(
            &mut d,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"city\":"}}]}}]}"#,
        );
        assert_eq!(chunks.len(), 1);
        assert!(
            matches!(&chunks[0], StreamChunk::ToolCallDelta { id, tool_name_delta, input_delta, .. } if id == "call_abc" && tool_name_delta.is_empty() && input_delta == "{\"city\":")
        );
        // finish 时闭合工具
        let chunks = feed(
            &mut d,
            r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
        );
        assert!(chunks.is_empty());
        let r = d.accept("[DONE]").unwrap();
        assert!(r
            .chunks
            .iter()
            .any(|c| matches!(c, StreamChunk::ToolCallEnd { id } if id == "call_abc")));
        assert!(r.chunks.iter().any(|c| matches!(c, StreamChunk::Finish { finish_reason: Some(fr), .. } if fr == "tool_calls")));
    }

    #[test]
    fn tool_call_without_id_uses_synthesized_key() {
        let mut d = ChatCompletionsStreamDecoder::new();
        let chunks = feed(
            &mut d,
            r#"{"id":"r-7","choices":[{"delta":{"tool_calls":[{"index":1,"function":{"arguments":"{\"a\":1}"}}]}}]}"#,
        );
        assert!(matches!(&chunks[0], StreamChunk::ToolCallStart { id, .. } if id == "r-7:tool-1"));
        assert!(matches!(&chunks[1], StreamChunk::ToolCallDelta { id, .. } if id == "r-7:tool-1"));
    }

    #[test]
    fn usage_dialects() {
        let mut d = ChatCompletionsStreamDecoder::new();
        let chunks = feed(
            &mut d,
            r#"{"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15,"prompt_tokens_details":{"cached_tokens":3}}}"#,
        );
        assert!(
            matches!(&chunks[0], StreamChunk::Usage { usage } if usage.cached_tokens == 3 && usage.total_tokens == 15)
        );
        let chunks = feed(
            &mut d,
            r#"{"usage":{"prompt_tokens":1,"completion_tokens":2,"total_tokens":3,"cached_tokens":1}}"#,
        );
        assert!(matches!(&chunks[0], StreamChunk::Usage { usage } if usage.cached_tokens == 1));
        let chunks = feed(
            &mut d,
            r#"{"usage":{"prompt_tokens":1,"completion_tokens":2,"total_tokens":3,"prompt_cache_hit_tokens":1}}"#,
        );
        assert!(matches!(&chunks[0], StreamChunk::Usage { usage } if usage.cached_tokens == 1));
    }

    #[test]
    fn dirty_lines_and_errors() {
        let mut d = ChatCompletionsStreamDecoder::new();
        // 非对象行静默跳过
        assert!(feed(&mut d, "null").is_empty());
        assert!(feed(&mut d, "not json").is_empty());
        // 多行 data 逐行解析
        let chunks = feed(&mut d, "{\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n{\"choices\":[{\"delta\":{\"content\":\"b\"}}]}");
        let deltas: Vec<&str> = chunks
            .iter()
            .filter_map(|c| match c {
                StreamChunk::TextDelta { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(deltas, vec!["a", "b"]);
        // payload 内嵌 error → Err
        let err = d
            .accept(r#"{"error":{"message":"rate limited"}}"#)
            .unwrap_err();
        assert_eq!(err.to_string(), "rate limited");
    }

    #[test]
    fn mistral_thinking_content_blocks() {
        let mut d = ChatCompletionsStreamDecoder::new();
        // 收尾的 thinking 块 + 第一个 text 块同帧到达
        let chunks = feed(
            &mut d,
            r#"{"choices":[{"delta":{"content":[{"type":"thinking","thinking":[{"type":"text","text":"why"}]},{"type":"text","text":"answer"}]}}]}"#,
        );
        assert!(matches!(&chunks[0], StreamChunk::ReasoningStart { .. }));
        assert!(matches!(&chunks[1], StreamChunk::ReasoningDelta { text, .. } if text == "why"));
        assert!(matches!(&chunks[2], StreamChunk::ReasoningEnd { .. }));
        assert!(matches!(&chunks[3], StreamChunk::TextStart { .. }));
        assert!(matches!(&chunks[4], StreamChunk::TextDelta { text, .. } if text == "answer"));
    }

    #[test]
    fn annotations_citation() {
        let mut d = ChatCompletionsStreamDecoder::new();
        let chunks = feed(
            &mut d,
            r#"{"choices":[{"delta":{"content":"x","annotations":[{"type":"url_citation","url_citation":{"title":"t","url":"https://a.b"}}]}}]}"#,
        );
        assert!(
            matches!(&chunks[2], StreamChunk::Annotations { annotations } if annotations.len() == 1)
        );
    }

    #[test]
    fn end_to_end_through_handler() {
        // decoder → handler 全链路：最终消息应为单条 assistant，文本/推理/工具各归其位
        let mut d = ChatCompletionsStreamDecoder::new();
        let mut handler = StreamChunkHandler::new(Some("gpt-4o".into()));
        let mut messages: Vec<UIMessage> = vec![UIMessage::user("hi")];
        let inputs = [
            r#"{"id":"r-1","model":"gpt-4o","choices":[{"delta":{"reasoning_content":"hmm"}}]}"#,
            r#"{"choices":[{"delta":{"content":"Hello "}}]}"#,
            r#"{"choices":[{"delta":{"content":"world"}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"f","arguments":"{}"}}]}}]}"#,
            r#"{"usage":{"prompt_tokens":7,"completion_tokens":3,"total_tokens":10}}"#,
            r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
            "[DONE]",
        ];
        for data in inputs {
            let result = d.accept(data).unwrap();
            for chunk in result.chunks {
                handler.handle(&mut messages, chunk);
            }
        }
        assert_eq!(messages.len(), 2);
        let assistant = &messages[1];
        assert_eq!(assistant.role, MessageRole::Assistant);
        let text = assistant
            .parts
            .iter()
            .filter_map(|p| match p {
                UIMessagePart::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("");
        assert_eq!(text, "Hello world");
        assert!(assistant.parts.iter().any(
            |p| matches!(p, UIMessagePart::Reasoning { reasoning, .. } if reasoning == "hmm")
        ));
        assert!(assistant.parts.iter().any(|p| matches!(p, UIMessagePart::Tool { tool_call_id, tool_name, input, .. } if tool_call_id == "c1" && tool_name == "f" && input == "{}")));
        assert_eq!(assistant.usage.as_ref().map(|u| u.total_tokens), Some(10));
    }
}
