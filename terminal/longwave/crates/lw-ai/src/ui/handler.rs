//! `me.rerere.ai.ui.StreamChunkHandler`：把 Provider 的通用流事件合并成一条 UIMessage。
//!
//! 每条并发响应流必须使用独立实例（保存一次流的合并状态）；收到 Finish 后清空索引。
//! 流异常中断时已合并的内容保留——由调用方负责收尾（见 agent 循环）。

use std::collections::HashMap;

use serde_json::Value;

use crate::ui::chunk::StreamChunk;
use crate::ui::message::{finish_reasoning, UIMessage};
use crate::ui::part::{ServerToolStatus, ToolApprovalState, UIMessagePart};
use crate::ui::time;
use crate::ui::MessageRole;

pub struct StreamChunkHandler {
    /// model.id：新开的助手消息带上它（Kotlin `model?.id`）
    model_id: Option<String>,
    // 值是对应 part 在当前助手消息 parts 里的下标
    text_part_indexes: HashMap<String, usize>,
    reasoning_part_indexes: HashMap<String, usize>,
    image_part_indexes: HashMap<String, usize>,
    server_tool_input_buffers: HashMap<String, String>,
}

impl StreamChunkHandler {
    pub fn new(model_id: Option<String>) -> Self {
        Self {
            model_id,
            text_part_indexes: HashMap::new(),
            reasoning_part_indexes: HashMap::new(),
            image_part_indexes: HashMap::new(),
            server_tool_input_buffers: HashMap::new(),
        }
    }

    /// 把 chunk 合并进列表末尾的助手消息（末尾不是助手则先开一条空的）。
    /// 就地修改 `messages`，与 Kotlin 返回新列表语义等价（调用方不重用旧列表）。
    ///
    /// panic: `messages` 为空（Kotlin require）
    pub fn handle(&mut self, messages: &mut Vec<UIMessage>, chunk: StreamChunk) {
        assert!(!messages.is_empty(), "messages must not be empty");
        // #29 meta 首帧不建消息壳：job id 不属于消息内容，直接忽略
        if matches!(chunk, StreamChunk::Meta { .. }) {
            return;
        }
        if messages.last().map(|m| m.role) != Some(MessageRole::Assistant) {
            messages.push(
                UIMessage::builder(MessageRole::Assistant)
                    .model_id_opt(self.model_id.clone())
                    .build(),
            );
        }
        let mut last = messages.pop().expect("checked non-empty");
        self.append(&mut last, chunk);
        messages.push(last);
    }

    fn append(&mut self, message: &mut UIMessage, chunk: StreamChunk) {
        match chunk {
            // #29 电台脱管 job id 首帧：不进消息 parts（job_id 由调用方落消息
            // metadata），折叠路径直接忽略。
            StreamChunk::Meta { .. } => {}
            StreamChunk::TextStart { id, metadata } => {
                if self.text_part_indexes.contains_key(&id) {
                    return;
                }
                message.parts.push(UIMessagePart::Text {
                    text: String::new(),
                    metadata,
                });
                self.text_part_indexes.insert(id, message.parts.len() - 1);
            }
            StreamChunk::TextDelta { id, text, metadata } => {
                let index = self.text_part_indexes.get(&id).copied();
                match index
                    .and_then(|i| message.parts.get_mut(i))
                    .and_then(|p| matches!(p, UIMessagePart::Text { .. }).then_some(()))
                {
                    Some(()) => {
                        if let UIMessagePart::Text {
                            text: cur,
                            metadata: md,
                        } = &mut message.parts[index.unwrap()]
                        {
                            cur.push_str(&text);
                            if metadata.is_some() {
                                *md = metadata;
                            }
                        }
                    }
                    // 容忍 Provider 未发送 Start：首次 Delta 直接建 part
                    None => {
                        message.parts.push(UIMessagePart::Text { text, metadata });
                        self.text_part_indexes.insert(id, message.parts.len() - 1);
                    }
                }
            }
            StreamChunk::TextEnd { id } => {
                self.text_part_indexes.remove(&id);
            }

            StreamChunk::ReasoningStart {
                id,
                metadata,
                reasoning_type,
            } => {
                if self.reasoning_part_indexes.contains_key(&id) {
                    return;
                }
                message.parts.push(UIMessagePart::Reasoning {
                    reasoning: String::new(),
                    created_at: time::kotlinx_instant_now(),
                    finished_at: None,
                    metadata,
                    reasoning_type,
                });
                self.reasoning_part_indexes
                    .insert(id, message.parts.len() - 1);
            }
            StreamChunk::ReasoningDelta {
                id,
                text,
                metadata,
                reasoning_type,
            } => {
                let index = self.reasoning_part_indexes.get(&id).copied();
                let hit = index.is_some_and(|i| {
                    matches!(message.parts.get(i), Some(UIMessagePart::Reasoning { .. }))
                });
                if hit {
                    if let Some(UIMessagePart::Reasoning {
                        reasoning,
                        metadata: md,
                        reasoning_type: rt,
                        ..
                    }) = message.parts.get_mut(index.unwrap())
                    {
                        reasoning.push_str(&text);
                        if metadata.is_some() {
                            *md = metadata;
                        }
                        *rt = reasoning_type;
                    }
                } else {
                    message.parts.push(UIMessagePart::Reasoning {
                        reasoning: text,
                        created_at: time::kotlinx_instant_now(),
                        finished_at: None,
                        metadata,
                        reasoning_type,
                    });
                    self.reasoning_part_indexes
                        .insert(id, message.parts.len() - 1);
                }
            }
            StreamChunk::ReasoningEnd { id, metadata } => {
                let index = self.reasoning_part_indexes.remove(&id);
                let hit = index.is_some_and(|i| {
                    matches!(message.parts.get(i), Some(UIMessagePart::Reasoning { .. }))
                });
                if hit {
                    if let Some(UIMessagePart::Reasoning {
                        finished_at,
                        metadata: md,
                        ..
                    }) = message.parts.get_mut(index.unwrap())
                    {
                        *finished_at = Some(time::kotlinx_instant_now());
                        if metadata.is_some() {
                            *md = metadata;
                        }
                    }
                }
            }

            StreamChunk::ToolCallStart {
                id,
                tool_name,
                metadata,
            } => {
                if message.parts.iter().any(|p| matches!(p, UIMessagePart::Tool { tool_call_id, .. } if tool_call_id == &id)) {
                    return;
                }
                message.parts.push(UIMessagePart::Tool {
                    tool_call_id: id,
                    tool_name,
                    input: String::new(),
                    output: Vec::new(),
                    approval_state: ToolApprovalState::Auto,
                    metadata,
                    started_at: None,
                    finished_at: None,
                });
            }
            StreamChunk::ToolCallDelta {
                id,
                tool_name_delta,
                input_delta,
                metadata,
            } => {
                // 工具调用可并行，用 toolCallId 而非位置定位
                for part in message.parts.iter_mut() {
                    if let UIMessagePart::Tool {
                        tool_call_id,
                        tool_name,
                        input,
                        metadata: md,
                        ..
                    } = part
                    {
                        if tool_call_id == &id {
                            tool_name.push_str(&tool_name_delta);
                            input.push_str(&input_delta);
                            if metadata.is_some() {
                                *md = metadata;
                            }
                            break;
                        }
                    }
                }
            }
            StreamChunk::ToolCallEnd { id: _ } => {}
            StreamChunk::ToolCallOutput { id, output } => {
                for part in message.parts.iter_mut() {
                    if let UIMessagePart::Tool {
                        tool_call_id,
                        output: out,
                        ..
                    } = part
                    {
                        if tool_call_id == &id {
                            *out = vec![UIMessagePart::Text {
                                text: output,
                                metadata: None,
                            }];
                            break;
                        }
                    }
                }
            }

            StreamChunk::ServerToolStart {
                id,
                tool_name,
                input,
                metadata,
            } => {
                let index = server_tool_index(message, &id);
                match index {
                    None => message.parts.push(UIMessagePart::ServerTool {
                        tool_call_id: id,
                        tool_name,
                        input,
                        output: None,
                        status: ServerToolStatus::InProgress,
                        metadata,
                    }),
                    Some(i) => {
                        if let Some(UIMessagePart::ServerTool {
                            tool_name: tn,
                            input: inp,
                            metadata: md,
                            ..
                        }) = message.parts.get_mut(i)
                        {
                            if !tool_name.is_empty() {
                                *tn = tool_name;
                            }
                            if input.is_some() {
                                *inp = input;
                            }
                            *md = merge_metadata(md.take(), metadata);
                        }
                    }
                }
            }
            StreamChunk::ServerToolInputDelta {
                id,
                input_delta,
                metadata,
            } => {
                self.server_tool_input_buffers
                    .entry(id.clone())
                    .or_default()
                    .push_str(&input_delta);
                if let Some(i) = server_tool_index(message, &id) {
                    if let Some(UIMessagePart::ServerTool { metadata: md, .. }) =
                        message.parts.get_mut(i)
                    {
                        *md = merge_metadata(md.take(), metadata);
                    }
                }
            }
            StreamChunk::ServerToolInputEnd { id } => {
                let input = self
                    .server_tool_input_buffers
                    .remove(&id)
                    .filter(|s| !s.trim().is_empty())
                    .map(parse_server_tool_json);
                if let Some(input) = input {
                    if let Some(i) = server_tool_index(message, &id) {
                        if let Some(UIMessagePart::ServerTool { input: ti, .. }) =
                            message.parts.get_mut(i)
                        {
                            *ti = Some(input);
                        }
                    }
                }
            }
            StreamChunk::ServerToolEnd {
                id,
                mut input,
                output,
                status,
                metadata,
            } => {
                let buffered_input = self
                    .server_tool_input_buffers
                    .remove(&id)
                    .filter(|s| !s.trim().is_empty())
                    .map(parse_server_tool_json);
                match server_tool_index(message, &id) {
                    None => message.parts.push(UIMessagePart::ServerTool {
                        tool_call_id: id,
                        tool_name: String::new(),
                        input: input.or(buffered_input),
                        output,
                        status,
                        metadata,
                    }),
                    Some(i) => {
                        if let Some(UIMessagePart::ServerTool {
                            input: ti,
                            output: to,
                            status: st,
                            metadata: md,
                            ..
                        }) = message.parts.get_mut(i)
                        {
                            // Kotlin `chunk.input ?: bufferedInput ?: tool.input`
                            if input.is_none() {
                                input = buffered_input.or_else(|| ti.take());
                            }
                            *ti = input;
                            if output.is_some() {
                                *to = output;
                            }
                            *st = status;
                            *md = merge_metadata(md.take(), metadata);
                        }
                    }
                }
            }

            StreamChunk::ImageStart {
                id,
                mime_type,
                metadata,
            } => {
                if self.image_part_indexes.contains_key(&id) {
                    return;
                }
                message.parts.push(UIMessagePart::Image {
                    url: format!("data:{mime_type};base64,"),
                    metadata,
                });
                self.image_part_indexes.insert(id, message.parts.len() - 1);
            }
            StreamChunk::ImageDelta { id, data, metadata } => {
                let index = self.image_part_indexes.get(&id).copied();
                let hit = index.is_some_and(|i| {
                    matches!(message.parts.get(i), Some(UIMessagePart::Image { .. }))
                });
                if hit {
                    if let Some(UIMessagePart::Image { url, metadata: md }) =
                        message.parts.get_mut(index.unwrap())
                    {
                        url.push_str(&data);
                        if metadata.is_some() {
                            *md = metadata;
                        }
                    }
                } else {
                    message.parts.push(UIMessagePart::Image {
                        url: data,
                        metadata,
                    });
                    self.image_part_indexes.insert(id, message.parts.len() - 1);
                }
            }
            StreamChunk::ImageSnapshot { id, data, metadata } => {
                let index = self.image_part_indexes.get(&id).copied();
                let hit = index.is_some_and(|i| {
                    matches!(message.parts.get(i), Some(UIMessagePart::Image { .. }))
                });
                if hit {
                    if let Some(UIMessagePart::Image { url, metadata: md }) =
                        message.parts.get_mut(index.unwrap())
                    {
                        // 快照只替换 data URL 的数据部分，不追加
                        let prefix = url
                            .split(',')
                            .next()
                            .filter(|p| p.starts_with("data:"))
                            .map(|p| p.to_string())
                            .unwrap_or_else(|| "data:image/png;base64".to_string());
                        *url = format!("{prefix},{data}");
                        if metadata.is_some() {
                            *md = metadata;
                        }
                    }
                } else {
                    message.parts.push(UIMessagePart::Image {
                        url: format!("data:image/png;base64,{data}"),
                        metadata,
                    });
                    self.image_part_indexes.insert(id, message.parts.len() - 1);
                }
            }
            StreamChunk::ImageEnd { id } => {
                self.image_part_indexes.remove(&id);
            }

            StreamChunk::Annotations { annotations } => {
                // 追加并去重（distinct 保首个）
                for a in annotations {
                    if !message.annotations.contains(&a) {
                        message.annotations.push(a);
                    }
                }
            }
            StreamChunk::Usage { usage } => {
                message.usage = Some(match message.usage {
                    None => usage,
                    Some(cur) => cur.merge(&usage),
                });
            }
            StreamChunk::Finish { .. } => {
                message.finished_at = Some(time::kotlinx_local_now());
                // 结束尚未显式关闭的 reasoning
                *message = finish_reasoning(message);
                self.text_part_indexes.clear();
                self.reasoning_part_indexes.clear();
                self.image_part_indexes.clear();
                self.server_tool_input_buffers.clear();
            }
        }
    }
}

fn server_tool_index(message: &UIMessage, id: &str) -> Option<usize> {
    message.parts.iter().position(
        |p| matches!(p, UIMessagePart::ServerTool { tool_call_id, .. } if tool_call_id == id),
    )
}

fn parse_server_tool_json(value: String) -> Value {
    serde_json::from_str(&value).unwrap_or(Value::String(value))
}

/// JsonObject 合并：同 key new 覆盖 old；非对象形态按 new 覆盖处理
fn merge_metadata(old: Option<Value>, new: Option<Value>) -> Option<Value> {
    match (old, new) {
        (None, n) => n,
        (o, None) => o,
        (Some(Value::Object(mut o)), Some(Value::Object(n))) => {
            for (k, v) in n {
                o.insert(k, v);
            }
            Some(Value::Object(o))
        }
        (_, n) => n,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::annotation::UIMessageAnnotation;
    use crate::ui::usage::TokenUsage;

    fn meta(v: Option<&str>) -> Option<Value> {
        v.map(|s| serde_json::from_str(s).unwrap())
    }

    #[test]
    fn text_flow_finishes_message() {
        let mut h = StreamChunkHandler::new(Some("model-uuid".into()));
        let mut msgs = vec![UIMessage::user("hi")];
        h.handle(
            &mut msgs,
            StreamChunk::TextStart {
                id: "t1".into(),
                metadata: None,
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::TextDelta {
                id: "t1".into(),
                text: "He".into(),
                metadata: None,
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::TextDelta {
                id: "t1".into(),
                text: "llo".into(),
                metadata: None,
            },
        );
        h.handle(&mut msgs, StreamChunk::TextEnd { id: "t1".into() });
        h.handle(
            &mut msgs,
            StreamChunk::Usage {
                usage: TokenUsage {
                    prompt_tokens: 5,
                    completion_tokens: 3,
                    cached_tokens: 0,
                    total_tokens: 8,
                },
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::Finish {
                finish_reason: Some("stop".into()),
                response_id: None,
                model: None,
            },
        );

        let last = msgs.last().unwrap();
        assert_eq!(last.role, MessageRole::Assistant);
        assert_eq!(last.model_id.as_deref(), Some("model-uuid"));
        assert_eq!(last.parts.len(), 1);
        assert!(matches!(&last.parts[0], UIMessagePart::Text { text, .. } if text == "Hello"));
        assert!(last.finished_at.is_some());
        assert_eq!(last.usage.unwrap().total_tokens, 8);
    }

    #[test]
    fn delta_without_start_creates_part() {
        let mut h = StreamChunkHandler::new(None);
        let mut msgs = vec![UIMessage::user("hi")];
        h.handle(
            &mut msgs,
            StreamChunk::TextDelta {
                id: "t".into(),
                text: "boom".into(),
                metadata: None,
            },
        );
        assert_eq!(msgs.len(), 2, "末尾非 assistant 时自动开空助手消息");
        assert!(matches!(&msgs[1].parts[0], UIMessagePart::Text { text, .. } if text == "boom"));
    }

    #[test]
    fn interleaved_reasoning_and_text() {
        let mut h = StreamChunkHandler::new(None);
        let mut msgs = vec![UIMessage::user("hi")];
        h.handle(
            &mut msgs,
            StreamChunk::ReasoningStart {
                id: "r".into(),
                metadata: None,
                reasoning_type: Default::default(),
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::ReasoningDelta {
                id: "r".into(),
                text: "think".into(),
                metadata: None,
                reasoning_type: Default::default(),
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::TextStart {
                id: "t".into(),
                metadata: None,
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::TextDelta {
                id: "t".into(),
                text: "answer".into(),
                metadata: None,
            },
        );
        // reasoning 没收到 End：Finish 时统一关闭
        h.handle(
            &mut msgs,
            StreamChunk::Finish {
                finish_reason: None,
                response_id: None,
                model: None,
            },
        );

        let last = msgs.last().unwrap();
        assert_eq!(last.parts.len(), 2);
        let UIMessagePart::Reasoning {
            reasoning,
            finished_at,
            ..
        } = &last.parts[0]
        else {
            panic!("first part must be reasoning")
        };
        assert_eq!(reasoning, "think");
        assert!(finished_at.is_some(), "Finish must close open reasoning");
        assert!(matches!(&last.parts[1], UIMessagePart::Text { text, .. } if text == "answer"));
    }

    #[test]
    fn tool_call_streaming_merge() {
        let mut h = StreamChunkHandler::new(None);
        let mut msgs = vec![UIMessage::user("hi")];
        h.handle(
            &mut msgs,
            StreamChunk::ToolCallStart {
                id: "call_1".into(),
                tool_name: "".into(),
                metadata: None,
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::ToolCallDelta {
                id: "call_1".into(),
                tool_name_delta: "search".into(),
                input_delta: "{\"q\":\"a".into(),
                metadata: None,
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::ToolCallDelta {
                id: "call_1".into(),
                tool_name_delta: "_web".into(),
                input_delta: "\"}".into(),
                metadata: None,
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::ToolCallEnd {
                id: "call_1".into(),
            },
        );

        let last = msgs.last().unwrap();
        let UIMessagePart::Tool {
            tool_name,
            input,
            output,
            ..
        } = &last.parts[0]
        else {
            panic!("expected tool")
        };
        assert_eq!(tool_name, "search_web");
        assert_eq!(input, r#"{"q":"a"}"#);
        assert!(output.is_empty());
    }

    #[test]
    fn image_delta_then_snapshot_replaces_data() {
        let mut h = StreamChunkHandler::new(None);
        let mut msgs = vec![UIMessage::user("hi")];
        h.handle(
            &mut msgs,
            StreamChunk::ImageStart {
                id: "img".into(),
                mime_type: "image/jpeg".into(),
                metadata: None,
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::ImageDelta {
                id: "img".into(),
                data: "AAA".into(),
                metadata: None,
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::ImageSnapshot {
                id: "img".into(),
                data: "BBB".into(),
                metadata: None,
            },
        );

        let last = msgs.last().unwrap();
        assert!(
            matches!(&last.parts[0], UIMessagePart::Image { url, .. } if url == "data:image/jpeg;base64,BBB")
        );
    }

    #[test]
    fn annotations_appended_distinct() {
        let mut h = StreamChunkHandler::new(None);
        let mut msgs = vec![UIMessage::user("hi")];
        let a = UIMessageAnnotation::UrlCitation {
            title: "t".into(),
            url: "u".into(),
        };
        h.handle(
            &mut msgs,
            StreamChunk::Annotations {
                annotations: vec![a.clone()],
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::Annotations {
                annotations: vec![a.clone(), a.clone()],
            },
        );
        assert_eq!(msgs.last().unwrap().annotations.len(), 1);
    }

    #[test]
    fn usage_merge_keeps_latest_nonzero() {
        let mut h = StreamChunkHandler::new(None);
        let mut msgs = vec![UIMessage::user("hi")];
        h.handle(
            &mut msgs,
            StreamChunk::Usage {
                usage: TokenUsage {
                    prompt_tokens: 10,
                    completion_tokens: 0,
                    cached_tokens: 0,
                    total_tokens: 10,
                },
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::Usage {
                usage: TokenUsage {
                    prompt_tokens: 0,
                    completion_tokens: 7,
                    cached_tokens: 0,
                    total_tokens: 7,
                },
            },
        );
        let u = msgs.last().unwrap().usage.unwrap();
        assert_eq!(
            (u.prompt_tokens, u.completion_tokens, u.total_tokens),
            (10, 7, 17)
        );
    }

    #[test]
    fn server_tool_input_delta_buffers_until_end() {
        let mut h = StreamChunkHandler::new(None);
        let mut msgs = vec![UIMessage::user("hi")];
        h.handle(
            &mut msgs,
            StreamChunk::ServerToolStart {
                id: "s".into(),
                tool_name: "web_search".into(),
                input: None,
                metadata: None,
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::ServerToolInputDelta {
                id: "s".into(),
                input_delta: "{\"query\":".into(),
                metadata: None,
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::ServerToolInputDelta {
                id: "s".into(),
                input_delta: "\"rust\"}".into(),
                metadata: None,
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::ServerToolEnd {
                id: "s".into(),
                input: None,
                output: meta(Some(r#"[{"t":"r"}]"#)),
                status: ServerToolStatus::Completed,
                metadata: None,
            },
        );

        let last = msgs.last().unwrap();
        let UIMessagePart::ServerTool {
            input,
            output,
            status,
            ..
        } = &last.parts[0]
        else {
            panic!("expected server tool")
        };
        assert_eq!(
            input
                .as_ref()
                .unwrap()
                .get("query")
                .unwrap()
                .as_str()
                .unwrap(),
            "rust"
        );
        assert_eq!(status, &ServerToolStatus::Completed);
        assert!(output.is_some());
    }

    #[test]
    fn finish_clears_indexes_so_same_id_starts_new_part() {
        // Finish 后索引清空但不开新消息：同 id 的 TextDelta 在末尾消息上新建 part
        let mut h = StreamChunkHandler::new(None);
        let mut msgs = vec![UIMessage::user("hi")];
        h.handle(
            &mut msgs,
            StreamChunk::TextDelta {
                id: "t".into(),
                text: "one".into(),
                metadata: None,
            },
        );
        h.handle(
            &mut msgs,
            StreamChunk::Finish {
                finish_reason: None,
                response_id: None,
                model: None,
            },
        );
        assert_eq!(msgs.len(), 2);
        h.handle(
            &mut msgs,
            StreamChunk::TextDelta {
                id: "t".into(),
                text: "two".into(),
                metadata: None,
            },
        );
        assert_eq!(
            msgs.len(),
            2,
            "Kotlin 语义：只有末尾非 assistant 才补开新消息"
        );
        assert_eq!(msgs[1].parts.len(), 2, "旧下标已释放，新事件建新 part");
        assert!(matches!(&msgs[1].parts[1], UIMessagePart::Text { text, .. } if text == "two"));
    }
}
