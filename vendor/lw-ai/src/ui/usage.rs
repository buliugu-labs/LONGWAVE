//! `me.rerere.ai.core.TokenUsage` 及其合并语义。
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    #[serde(default)]
    pub prompt_tokens: i32,
    #[serde(default)]
    pub completion_tokens: i32,
    #[serde(default)]
    pub cached_tokens: i32,
    #[serde(default)]
    pub total_tokens: i32,
}

impl TokenUsage {
    /// 同一次请求内的 usage 快照合并：各字段取最新的非零值，total 重新计算。
    /// （Usage.kt merge）
    pub fn merge(&self, other: &TokenUsage) -> TokenUsage {
        let prompt_tokens = if other.prompt_tokens > 0 {
            other.prompt_tokens
        } else {
            self.prompt_tokens
        };
        let completion_tokens = if other.completion_tokens > 0 {
            other.completion_tokens
        } else {
            self.completion_tokens
        };
        let cached_tokens = if other.cached_tokens > 0 {
            other.cached_tokens
        } else {
            self.cached_tokens
        };
        TokenUsage {
            prompt_tokens,
            completion_tokens,
            cached_tokens,
            total_tokens: prompt_tokens + completion_tokens,
        }
    }

    /// 跨请求累计（多步工具调用），prompt 也直接相加。
    pub fn add(&self, other: &TokenUsage) -> TokenUsage {
        TokenUsage {
            prompt_tokens: self.prompt_tokens + other.prompt_tokens,
            completion_tokens: self.completion_tokens + other.completion_tokens,
            cached_tokens: self.cached_tokens + other.cached_tokens,
            total_tokens: self.total_tokens + other.total_tokens,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_keeps_latest_nonzero() {
        let a = TokenUsage {
            prompt_tokens: 10,
            completion_tokens: 5,
            cached_tokens: 2,
            total_tokens: 15,
        };
        let b = TokenUsage {
            prompt_tokens: 20,
            completion_tokens: 0,
            cached_tokens: 0,
            total_tokens: 0,
        };
        assert_eq!(
            a.merge(&b),
            TokenUsage {
                prompt_tokens: 20,
                completion_tokens: 5,
                cached_tokens: 2,
                total_tokens: 25
            }
        );
    }

    #[test]
    fn add_accumulates() {
        let a = TokenUsage {
            prompt_tokens: 10,
            completion_tokens: 5,
            cached_tokens: 1,
            total_tokens: 15,
        };
        let b = TokenUsage {
            prompt_tokens: 12,
            completion_tokens: 3,
            cached_tokens: 2,
            total_tokens: 15,
        };
        assert_eq!(
            a.add(&b),
            TokenUsage {
                prompt_tokens: 22,
                completion_tokens: 8,
                cached_tokens: 3,
                total_tokens: 30
            }
        );
    }
}
