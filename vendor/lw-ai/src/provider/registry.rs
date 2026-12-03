//! `me.rerere.ai.registry` 的 M4 最小子集。
//!
//! 只移植 Chat Completions 请求构造需要的判定：
//! OPENAI_O_MODELS / GPT_5（温度屏蔽）与 KIMI_K2_5/K2_6/K3/K3_ALIAS（温度屏蔽 + moonshot keep:all）。
//! Tokenize 规则与 ModelDsl.kt 逐行一致：小写、连续字母/数字成 token、其余单字符成 token；
//! 序列匹配跳过 magnitude 数字（紧跟 b/k 的数字是参数量不是版本号）。

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokenSpec {
    /// `|` 分隔的候选（parseTokenSpec 小写）
    Alts(Vec<String>),
    /// tokenRegex("^\d+$")：纯数字 token
    Digits,
}

impl TokenSpec {
    fn parse(spec: &str) -> Self {
        Self::Alts(
            spec.split('|')
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty())
                .collect(),
        )
    }

    fn matches(&self, token: &str) -> bool {
        match self {
            Self::Alts(alts) => alts.iter().any(|a| a == token),
            Self::Digits => !token.is_empty() && token.bytes().all(|b| b.is_ascii_digit()),
        }
    }
}

pub fn tokenize(model_id: &str) -> Vec<String> {
    let input = model_id.to_lowercase();
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_alphabetic() {
            let start = i;
            i += 1;
            while i < chars.len() && chars[i].is_alphabetic() {
                i += 1;
            }
            tokens.push(chars[start..i].iter().collect());
        } else if ch.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            tokens.push(chars[start..i].iter().collect());
        } else {
            tokens.push(ch.to_string());
            i += 1;
        }
    }
    tokens
}

/// 紧跟 b/k 的数字是参数量或上下文长度（8b、a3b、32k），不参与版本号匹配
fn is_magnitude(tokens: &[String], index: usize) -> bool {
    let first_digit = tokens[index]
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_digit());
    first_digit
        && matches!(
            tokens.get(index + 1).map(String::as_str),
            Some("b") | Some("k")
        )
}

fn token_sequence_match(tokens: &[String], specs: &[TokenSpec]) -> bool {
    if specs.is_empty() {
        return false;
    }
    let mut spec_index = 0;
    for (index, token) in tokens.iter().enumerate() {
        if is_magnitude(tokens, index) {
            continue;
        }
        if specs[spec_index].matches(token) {
            spec_index += 1;
            if spec_index == specs.len() {
                return true;
            }
        }
    }
    false
}

/// `ModelSelector`：合取范式（AND of 序列匹配 / 反序列匹配 / 精确 id）
#[derive(Debug, Clone)]
pub struct ModelSelector {
    positive: Vec<Vec<TokenSpec>>,
    negative: Vec<Vec<TokenSpec>>,
    exact: Option<String>,
}

impl ModelSelector {
    fn new() -> Self {
        Self {
            positive: Vec::new(),
            negative: Vec::new(),
            exact: None,
        }
    }

    fn tokens(&mut self, specs: &[TokenSpec]) -> &mut Self {
        self.positive.push(specs.to_vec());
        self
    }

    fn not_tokens(&mut self, specs: &[TokenSpec]) -> &mut Self {
        self.negative.push(specs.to_vec());
        self
    }

    fn exact(&mut self, id: &str) -> &mut Self {
        self.exact = Some(id.to_lowercase());
        self
    }

    pub fn matches(&self, model_id: &str) -> bool {
        let tokens = tokenize(model_id);
        if let Some(exact) = &self.exact {
            // ExactIdMatcher：modelId 不分大小写全等，且仍要求其余条件成立
            if &model_id.to_lowercase() != exact {
                return false;
            }
        }
        self.positive
            .iter()
            .all(|specs| token_sequence_match(&tokens, specs))
            && self
                .negative
                .iter()
                .all(|specs| !token_sequence_match(&tokens, specs))
    }
}

fn sel(specs: &[&str]) -> Vec<TokenSpec> {
    specs.iter().map(|s| TokenSpec::parse(s)).collect()
}

/// 惰性 once（OnceLock）：避免 lazy_static/once_cell 依赖
impl ModelSelector {
    /// `ModelRegistry.OPENAI_O_MODELS` = tokens(tokenRegex(^o$), tokenRegex(^\d+$))
    fn openai_o() -> Self {
        let mut s = Self::new();
        s.tokens(&[TokenSpec::Alts(vec!["o".into()]), TokenSpec::Digits]);
        s
    }

    /// GPT_5：tokens(gpt,5) + notTokens(gpt,5,.) + notTokens(gpt,5,chat)
    fn gpt5() -> Self {
        let mut s = Self::new();
        s.tokens(&sel(&["gpt", "5"]));
        s.not_tokens(&sel(&["gpt", "5", "."]));
        s.not_tokens(&sel(&["gpt", "5", "chat"]));
        s
    }

    fn kimi_k2_5() -> Self {
        let mut s = Self::new();
        s.tokens(&sel(&["kimi", "k", "2", "5"]));
        s
    }

    fn kimi_k2_6() -> Self {
        let mut s = Self::new();
        s.tokens(&sel(&["kimi", "k", "2", "6"]));
        s
    }

    fn kimi_k3() -> Self {
        let mut s = Self::new();
        s.tokens(&sel(&["kimi", "k", "3"]));
        s
    }

    fn kimi_k3_alias() -> Self {
        let mut s = Self::new();
        s.exact("k3");
        s
    }
}

macro_rules! registry {
    ($name:ident, $ctor:ident) => {
        fn $name() -> &'static ModelSelector {
            static CELL: std::sync::OnceLock<ModelSelector> = std::sync::OnceLock::new();
            CELL.get_or_init(ModelSelector::$ctor)
        }
    };
}

registry!(openai_o_models, openai_o);
registry!(gpt_5, gpt5);
registry!(kimi_k2_5, kimi_k2_5);
registry!(kimi_k2_6, kimi_k2_6);
registry!(kimi_k3, kimi_k3);
registry!(kimi_k3_alias, kimi_k3_alias);

/// `ChatCompletionsAPI.isModelAllowTemperature`
pub fn is_model_allow_temperature(model_id: &str) -> bool {
    let is_moonshot_restricted = kimi_k2_5().matches(model_id)
        || kimi_k2_6().matches(model_id)
        || kimi_k3().matches(model_id)
        || kimi_k3_alias().matches(model_id);
    !openai_o_models().matches(model_id) && !gpt_5().matches(model_id) && !is_moonshot_restricted
}

/// moonshot 系 thinking.keep=all 的条件
pub fn is_kimi_k2_6(model_id: &str) -> bool {
    kimi_k2_6().matches(model_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenize_rules() {
        assert_eq!(tokenize("gpt-5.1"), vec!["gpt", "-", "5", ".", "1"]);
        assert_eq!(tokenize("Qwen3-32B"), vec!["qwen", "3", "-", "32", "b"]);
        assert_eq!(tokenize("k3"), vec!["k", "3"]);
    }

    #[test]
    fn o_models() {
        // 序列匹配：先 "o" token，再纯数字 token（可隔着别的 token）
        assert!(openai_o_models().matches("o3-mini"));
        assert!(openai_o_models().matches("o1"));
        assert!(!openai_o_models().matches("gpt-4o")); // o 之后没有数字 token
        assert!(!openai_o_models().matches("gpt-4o-mini"));
        assert!(!openai_o_models().matches("llama-3"));
    }

    #[test]
    fn gpt5_family() {
        assert!(gpt_5().matches("gpt-5"));
        assert!(!gpt_5().matches("gpt-5.1")); // notTokens gpt,5,.
        assert!(!gpt_5().matches("gpt-5-chat"));
        assert!(!gpt_5().matches("gpt-4"));
    }

    #[test]
    fn kimi_family() {
        assert!(kimi_k2_6().matches("moonshotai/kimi-k2.6"));
        assert!(kimi_k2_6().matches("kimi-k2.6"));
        assert!(!kimi_k2_6().matches("kimi-k2.5"));
        assert!(kimi_k3_alias().matches("K3"));
        assert!(kimi_k3().matches("kimi-k3"));
        // 参数量数字不算版本：qwen 32b 的 32 是 magnitude
        assert!(!kimi_k2_5().matches("kimi-k100b"));
    }

    #[test]
    fn temperature_mask() {
        assert!(!is_model_allow_temperature("o3"));
        assert!(!is_model_allow_temperature("gpt-5"));
        assert!(!is_model_allow_temperature("moonshotai/kimi-k2.6"));
        assert!(is_model_allow_temperature("deepseek-chat"));
        assert!(is_model_allow_temperature("gpt-4o"));
    }
}
