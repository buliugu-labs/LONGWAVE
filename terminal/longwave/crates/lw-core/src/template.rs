//! `TemplateTransformer.kt` 等价物：把助手 messageTemplate 套到非合成消息的每个 Text part。
//!
//! 引擎选型：Kotlin 用 Pebble（autoEscaping=false），Rust 用 minijinja（Jinja2 语法，
//! 同样默认不转义）。两者 `{{ var }}`/`{% if %}`/`{% for %}`/`|filter` 通用形态一致；
//! Pebble 特有语法（如 `~` 字符串拼接）是已知不兼容面，用户模板绝大多数只写
//! `{{ message }}` 与 time/date 变量（默认模板即 `{{ message }}` 恒等式）。
//!
//! 变量语义对齐：
//! - message：该 Text part 原文
//! - role：小写角色名（user/assistant/system/tool）
//! - time/date：消息**自身** createdAt 的本地时钟（Kotlin 用 createdAt 而非 now 保证
//!   prompt 缓存稳定；且 LocalDateTime→Instant→Local 同区往返 = 直取字符串，无需时区运算），
//!   格式 = java FormatStyle.MEDIUM + JVM 默认 locale（见 medium_date/medium_time）

use std::sync::OnceLock;

use anyhow::{anyhow, Result};
use lw_ai::ui::{UIMessage, UIMessagePart};
use minijinja::{context, Environment};

/// Kotlin Assistant.messageTemplate 默认值（Assistant.kt:34）
pub const DEFAULT_MESSAGE_TEMPLATE: &str = "{{ message }}";

/// 对齐 TemplateTransformer.transform：跳过 isSynthetic，只改 Text part。
/// 模板编译失败/渲染失败 → Err（Kotlin 里 Pebble 异常会打断本轮生成）。
pub fn apply_message_template(template_src: &str, messages: &mut [UIMessage]) -> Result<()> {
    let mut env = Environment::new();
    env.add_template("assistant", template_src)
        .map_err(|e| anyhow!("Invalid message template: {e}"))?;
    let tmpl = env.get_template("assistant").unwrap(); // add 成功则必在

    // 模板常量变量（role/time/date）按消息缓存，Text part 只是 message 变量不同
    for msg in messages.iter_mut() {
        if msg.is_synthetic {
            continue;
        }
        let role = msg.role.name().to_lowercase();
        let date = medium_date(&msg.created_at);
        let time = medium_time(&msg.created_at);
        for part in &mut msg.parts {
            if let UIMessagePart::Text { text, .. } = part {
                let rendered = tmpl
                    .render(context! {
                        message => text.as_str(),
                        role => role.as_str(),
                        time => time.as_str(),
                        date => date.as_str(),
                    })
                    .map_err(|e| anyhow!("Failed to evaluate message template: {e}"))?;
                *text = rendered;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// time/date 格式化：Instant.toLocalDate()/toLocalTime()（TimeUtil.kt），
// 即 ZoneId.systemDefault() 下的 FormatStyle.MEDIUM + Locale.getDefault()。
//
// createdAt 是 kotlinx LocalDateTime 字符串（本地时钟），往返后就是字面值，
// 只需要 locale 化排版。JVM 的 CLDR 表不可能全量对齐，取实际会碰到的两支：
//   zh*：date "yyyy年M月d日"（2026年12月3日），time "HH:mm:ss"（24h 带秒）
//   其余：en_US date "MMM d, yyyy"（Dec 3, 2026），time "h:mm:ss a"（12h 带秒）
// ---------------------------------------------------------------------------

/// JVM 默认 locale 的语言前缀（sys-locale 读 OS 用户区域，近似 Locale.getDefault()）
fn locale_lang() -> &'static str {
    static LANG: OnceLock<String> = OnceLock::new();
    LANG.get_or_init(|| {
        sys_locale::get_locale()
            .unwrap_or_else(|| "en-US".into())
            .to_lowercase()
    })
    .as_str()
}

/// 解析 "YYYY-MM-DDTHH:MM[:SS[.frac]]" → (年,月,日,时,分,秒)；秒缺省 0。
/// 解析失败返回 None（Kotlin 端 createdAt 必可解析，这里只兜底不炸）
fn parse_clock(created_at: &str) -> Option<(u32, u32, u32, u32, u32, u32)> {
    let (date, time) = created_at.split_once('T')?;
    let mut d = date.split('-');
    let (y, m, dd) = match (d.next(), d.next(), d.next()) {
        (Some(y), Some(m), Some(dd)) => (y.parse().ok()?, m.parse().ok()?, dd.parse().ok()?),
        _ => return None,
    };
    let mut t = time.split(':');
    let h: u32 = t.next()?.parse().ok()?;
    let mm: u32 = t.next()?.parse().ok()?;
    // 秒可能带小数秒（.789），取整秒部分
    let s: u32 = match t.next() {
        Some(sec) => sec.split('.').next().unwrap_or("").parse().ok()?,
        None => 0,
    };
    Some((y, m, dd, h, mm, s))
}

pub fn medium_date(created_at: &str) -> String {
    let Some((y, m, d, _, _, _)) = parse_clock(created_at) else {
        // 解析不了就把日期段原样给出（等价 Kotlin 不会走到这里的保险丝）
        return created_at.split('T').next().unwrap_or("").to_string();
    };
    if locale_lang().starts_with("zh") {
        format!("{y}年{m}月{d}日")
    } else {
        const MON: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let mon = MON.get(m.wrapping_sub(1) as usize).copied().unwrap_or("?");
        format!("{mon} {d}, {y}")
    }
}

pub fn medium_time(created_at: &str) -> String {
    let Some((_, _, _, h, mm, s)) = parse_clock(created_at) else {
        return created_at.split('T').nth(1).unwrap_or("").to_string();
    };
    if locale_lang().starts_with("zh") {
        format!("{h:02}:{mm:02}:{s:02}")
    } else {
        let ampm = if h >= 12 { "PM" } else { "AM" };
        let h12 = match h % 12 {
            0 => 12,
            v => v,
        };
        format!("{h12}:{mm:02}:{s:02} {ampm}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lw_ai::ui::MessageRole;

    #[test]
    fn identity_template_is_noop_byte_exact() {
        // 默认模板 + 不转义：文本原样（含花括号/中文/emoji），这是存量对话不漂移的底线
        let raw = "看这张图 {{x}} <b>粗</b> 😀 100% 完成";
        let mut msgs = vec![UIMessage::user(raw)];
        apply_message_template(DEFAULT_MESSAGE_TEMPLATE, &mut msgs).unwrap();
        assert_eq!(msgs[0].to_text(), raw);
    }

    #[test]
    fn synthetic_messages_and_non_text_parts_untouched() {
        let mut sys = UIMessage::system("system {{ message }}");
        sys.is_synthetic = true;
        let mut msgs = vec![sys];
        apply_message_template("今天{{ date }}", &mut msgs).unwrap();
        assert_eq!(msgs[0].to_text(), "system {{ message }}");
    }

    #[test]
    fn vars_render_role_and_clock() {
        let mut m = UIMessage {
            created_at: "2026-12-03T14:07:09".into(),
            ..UIMessage::user("问题")
        };

        m.role = MessageRole::Assistant;
        let mut msgs = vec![m];
        apply_message_template("[{{role}}] {{date}} {{time}} :: {{message}}", &mut msgs).unwrap();
        let out = msgs[0].to_text();
        // 语言分支取决于跑测试机器的 OS locale，两支都接受
        let zh_ok = out == "[assistant] 2026年12月3日 14:07:09 :: 问题";
        let en_ok = out == "[assistant] Dec 3, 2026 2:07:09 PM :: 问题";
        assert!(zh_ok || en_ok, "out={out}");
    }

    #[test]
    fn clock_parsing_tolerates_frac_and_missing_seconds() {
        assert_eq!(
            parse_clock("2026-12-03T14:07:09.789"),
            Some((2026, 12, 3, 14, 7, 9))
        );
        assert_eq!(
            parse_clock("2026-01-01T00:00:00"),
            Some((2026, 1, 1, 0, 0, 0))
        );
        assert_eq!(parse_clock("2026-01-01T00:00"), Some((2026, 1, 1, 0, 0, 0)));
        assert_eq!(parse_clock("garbage"), None);
    }

    #[test]
    fn conditional_template_applies_per_part() {
        // Jinja/Pebble 通用的 {% if %} 形态
        let src = "{% if role == 'user' %}Q: {% endif %}{{ message }}";
        let mut msgs = vec![UIMessage::user("你好"), UIMessage::assistant("在的")];
        apply_message_template(src, &mut msgs).unwrap();
        assert_eq!(msgs[0].to_text(), "Q: 你好");
        assert_eq!(msgs[1].to_text(), "在的");
    }

    #[test]
    fn empty_template_empties_text_like_pebble() {
        // Kotlin：模板串为 ""（用户显式清空）→ evaluate 出空串，文本被擦
        let mut msgs = vec![UIMessage::user("hi")];
        apply_message_template("", &mut msgs).unwrap();
        assert_eq!(msgs[0].to_text(), "");
    }

    #[test]
    fn bad_template_errors() {
        let mut msgs = vec![UIMessage::user("hi")];
        assert!(apply_message_template("{% if %}", &mut msgs).is_err());
    }
}
