//! `me.rerere.ai.agent.Retry` 的移植。
//!
//! Kotlin 默认只重试 IOException（连不上/超时/读到一半断开）；
//! Rust 对应 `ProviderError::Transport`（reqwest 传输层错误）。
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use crate::agent::AgentError;
use crate::provider::types::ProviderError;

/// 重试后默认判定：只有传输层故障可重试；
/// HTTP 4xx/5xx（HttpException 等价）与流合并错误不可重试。
pub fn default_retry_on(err: &AgentError) -> bool {
    matches!(err, AgentError::Provider(ProviderError::Transport(_)))
}

/// `RetryPolicy`：最多重试 max_retries 次，等待从 initial_delay 开始每次翻倍。
/// `retry_on = None` 表示永不重试（对应 Kotlin `RetryPolicy.NONE`）。
#[derive(Clone)]
pub struct RetryPolicy {
    pub max_retries: usize,
    pub initial_delay: Duration,
    retry_on: Option<Arc<dyn Fn(&AgentError) -> bool + Send + Sync>>,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self::NONE
    }
}

impl RetryPolicy {
    pub const NONE: RetryPolicy = RetryPolicy {
        max_retries: 0,
        initial_delay: Duration::from_secs(1),
        retry_on: None,
    };

    /// 网络自动重试：最多 3 次，间隔 1s、2s、4s
    pub fn network() -> Self {
        Self {
            max_retries: 3,
            initial_delay: Duration::from_secs(1),
            retry_on: Some(Arc::new(default_retry_on)),
        }
    }

    pub fn with_retry_on(
        mut self,
        f: impl Fn(&AgentError) -> bool + Send + Sync + 'static,
    ) -> Self {
        self.retry_on = Some(Arc::new(f));
        self
    }

    pub fn with_initial_delay(mut self, d: Duration) -> Self {
        self.initial_delay = d;
        self
    }

    fn retry_on_err(&self, err: &AgentError) -> bool {
        self.retry_on.as_ref().is_some_and(|f| f(err))
    }
}

/// 第 `retry` 次重试（共 `max_retries` 次）将在 `delay` 后开始
#[derive(Debug, Clone)]
pub struct RetryAttempt {
    pub cause: String,
    pub retry: usize,
    pub max_retries: usize,
    pub delay: Duration,
}

/// `withRetry`：失败且允许重试时先回调，指数退避后重跑 block。
/// block 每次重试都会重新执行（流式重试必须重建 handler 与请求）。
pub async fn with_retry<T, F, Fut>(
    policy: &RetryPolicy,
    on_retry: &mut (dyn FnMut(RetryAttempt) + Send),
    mut block: F,
) -> Result<T, AgentError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, AgentError>>,
{
    let mut retries = 0usize;
    loop {
        match block().await {
            Ok(v) => return Ok(v),
            Err(err) => {
                // 取消在 Rust 里是 drop future，走不到这里；Kotlin 的 ensureActive 防御等价省略
                if retries >= policy.max_retries || !policy.retry_on_err(&err) {
                    return Err(err);
                }
                retries += 1;
                let backoff = policy.initial_delay * (1u32 << (retries - 1) as u32);
                let cause = err.to_string();
                on_retry(RetryAttempt {
                    cause,
                    retry: retries,
                    max_retries: policy.max_retries,
                    delay: backoff,
                });
                tokio::time::sleep(backoff).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn no_retry_without_policy() {
        let mut calls = 0;
        let r: Result<u32, AgentError> = with_retry(&RetryPolicy::NONE, &mut |_| {}, || {
            calls += 1;
            async {
                Err(AgentError::Provider(ProviderError::Transport(
                    "boom".into(),
                )))
            }
        })
        .await;
        assert!(r.is_err());
        assert_eq!(calls, 1);
    }

    #[tokio::test]
    async fn retries_transport_until_success() {
        let mut calls = 0;
        let mut notified = 0;
        let r = with_retry(
            &RetryPolicy::network().with_initial_delay(Duration::from_millis(1)),
            &mut |_| notified += 1,
            || {
                calls += 1;
                let n = calls;
                async move {
                    if n < 3 {
                        Err(AgentError::Provider(ProviderError::Transport("net".into())))
                    } else {
                        Ok(n)
                    }
                }
            },
        )
        .await
        .unwrap();
        assert_eq!(r, 3);
        assert_eq!(notified, 2);
    }

    #[tokio::test]
    async fn handling_error_never_retried() {
        let mut calls = 0;
        let r: Result<u32, AgentError> = with_retry(&RetryPolicy::network(), &mut |_| {}, || {
            calls += 1;
            async { Err(AgentError::Handling("merge bug".into())) }
        })
        .await;
        assert!(r.is_err());
        assert_eq!(calls, 1);
    }
}
