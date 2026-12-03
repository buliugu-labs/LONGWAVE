//! `me.rerere.ai.agent.Notices`：`expandNotices()` 的移植。
//!
//! 把消息里的 Notice part 在所在位置拆成独立 user 消息，组装请求时在最后调用。
//! 助手消息里的 Notice 是这一轮中途取走的，只会出现在开头或一批工具执行完之后，
//! 拆开后和模型看到的轮次一致：`[Tool, Notice, Text]` 变成
//! 助手(tool_use) → user(tool_result) → user(notice) → 助手(text)。
//!
//! 由调用方组装请求时调用，不放进 agent 循环：压缩这类不经过 run_agent 的请求也要用，
//! 否则请求前缀不一致。
use crate::ui::part::UIMessagePart;
use crate::ui::UIMessage;

pub fn expand_notices(messages: &[UIMessage]) -> Vec<UIMessage> {
    let mut out: Vec<UIMessage> = Vec::with_capacity(messages.len());
    for message in messages {
        if !message
            .parts
            .iter()
            .any(|p| matches!(p, UIMessagePart::Notice { .. }))
        {
            out.push(message.clone());
            continue;
        }
        let mut buffer: Vec<UIMessagePart> = Vec::new();
        // flush：buffer 非空时以原消息的形态（role/id/时间戳不变）另发一段
        for part in &message.parts {
            if let UIMessagePart::Notice { text, .. } = part {
                if !buffer.is_empty() {
                    let mut split = message.clone();
                    split.parts = std::mem::take(&mut buffer);
                    out.push(split);
                }
                buffer.clear();
                let mut notice_msg = UIMessage::user(text);
                // Notice 只是展示层拆分，时间戳跟随原消息保持轮次一致
                notice_msg.created_at = message.created_at.clone();
                out.push(notice_msg);
            } else {
                buffer.push(part.clone());
            }
        }
        if !buffer.is_empty() {
            let mut split = message.clone();
            split.parts = buffer;
            out.push(split);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::MessageRole;

    #[test]
    fn message_without_notice_passes_through() {
        let msgs = vec![
            UIMessage::user("hi"),
            UIMessage::builder(MessageRole::Assistant)
                .part(UIMessagePart::text("yo"))
                .build(),
        ];
        assert_eq!(expand_notices(&msgs), msgs);
    }

    #[test]
    fn assistant_notice_splits_turns() {
        // [Tool(已执行), Notice, Text] → 助手(tool) → user(notice) → 助手(text)
        let assistant_msg = UIMessage::builder(MessageRole::Assistant)
            .part(UIMessagePart::Tool {
                tool_call_id: "c1".into(),
                tool_name: "f".into(),
                input: "{}".into(),
                output: vec![UIMessagePart::text("ok")],
                approval_state: Default::default(),
                metadata: None,
                started_at: None,
                finished_at: None,
            })
            .part(UIMessagePart::notice("bg", "command finished"))
            .part(UIMessagePart::text("the answer"))
            .created_at("2026-01-01T00:00:00")
            .build();
        let original_id = assistant_msg.id.clone();
        let out = expand_notices(&[assistant_msg]);
        assert_eq!(out.len(), 3);
        // 第一段保持原 id/role，只有 tool part
        assert_eq!(out[0].id, original_id);
        assert_eq!(out[0].role, MessageRole::Assistant);
        assert_eq!(out[0].parts.len(), 1);
        assert!(out[0].parts[0].is_tool());
        // 第二段是 Notice 文本拆出的 user 消息，时间戳跟随原消息
        assert_eq!(out[1].role, MessageRole::User);
        assert!(
            matches!(&out[1].parts[0], UIMessagePart::Text { text, .. } if text == "command finished")
        );
        assert_eq!(out[1].created_at, "2026-01-01T00:00:00");
        // 第三段继续助手消息，只有正文
        assert_eq!(out[2].role, MessageRole::Assistant);
        assert!(
            matches!(&out[2].parts[0], UIMessagePart::Text { text, .. } if text == "the answer")
        );
    }
}
