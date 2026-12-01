//! `me.rerere.ai.core.Tool` 的 trait 化移植。
//!
//! Kotlin 的 Tool 是带函数字段的 data class；Rust 用 `async_trait` 对象表达，
//! 由 lw-core 侧注册具体实现（M4 beta 裁剪：不注册 MCP，只保留结构）。
use async_trait::async_trait;
use serde_json::Value;

use crate::provider::types::AiTool;
use crate::ui::UIMessagePart;

#[async_trait]
pub trait AgentTool: Send + Sync {
    /// 唯一工具名（与模型返回的 toolName 匹配）
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    /// JSON Schema；None → wire 层补 `{"type":"object","properties":{}}`
    fn parameters(&self) -> Option<Value> {
        None
    }
    /// `needsApproval`：执行前是否要用户审批
    fn needs_approval(&self, _args: &Value) -> bool {
        false
    }
    /// `execute`：返回输出 parts；空列表会被循环替换成 `(no output)` 占位
    async fn execute(&self, args: Value) -> anyhow::Result<Vec<UIMessagePart>>;
}

/// Tool → wire 形态（`buildChatCompletionRequest` 的 `tools` 数组元素）
pub fn to_ai_tool(tool: &dyn AgentTool) -> AiTool {
    AiTool {
        name: tool.name().to_string(),
        description: tool.description().to_string(),
        parameters: tool.parameters(),
    }
}
