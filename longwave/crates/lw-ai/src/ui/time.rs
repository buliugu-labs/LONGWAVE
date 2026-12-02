//! kotlinx.date/time 的 toString 复刻。
//!
//! blob 与 API 里的时间戳都按「原样透传」处理（存 raw String），
//! 但新生成的消息/part 时间必须和 kotlinx 输出逐字节一致，否则对拍会挂。
//!
//! kotlinx 规则：
//! - `LocalDateTime.toString`：`2026-12-01T08:30:45`；秒与纳秒全为 0 时省略 `:ss`；
//!   有小数秒时按 3 位一组输出（最多 9 位），裁掉末尾的全 0 组。
//! - `Instant.toString`：同上但用 UTC 并追加 `Z`。
use chrono::{Local, NaiveDateTime, Timelike, Utc};

/// 按 kotlinx 规则格式化小数秒部分（不含前导点），全 0 返回 None。
fn fraction_string(nanos: u32) -> Option<String> {
    let digits = format!("{nanos:09}");
    let trimmed = digits.trim_end_matches('0');
    if trimmed.is_empty() {
        return None;
    }
    // kotlinx 按 3 位一组输出，不足一组时补齐到组边界：
    // 例如 1 位 → 3 位（"100"），4 位 → 6 位（"100000"）
    let keep = ((trimmed.len() + 2) / 3) * 3;
    let mut frac = trimmed.to_string();
    while frac.len() < keep {
        frac.push('0');
    }
    Some(frac)
}

fn format_inner(dt: &NaiveDateTime, nanos: u32, zulu: bool) -> String {
    let date = dt.format("%Y-%m-%dT%H:%M");
    let frac = fraction_string(nanos);
    let mut s = if dt.second() == 0 && frac.is_none() {
        format!("{date}")
    } else {
        format!("{date}:{:02}", dt.second())
    };
    if let Some(frac) = frac {
        s.push('.');
        s.push_str(&frac);
    }
    if zulu {
        s.push('Z');
    }
    s
}

/// kotlinx `Clock.System.now().toLocalDateTime(currentSystemDefault()).toString()` 等价物。
/// 对应 UIMessage.createdAt/finishedAt（无 Z 的本地时间）。
pub fn kotlinx_local_now() -> String {
    let now = Local::now();
    format_inner(&now.naive_local(), now.nanosecond(), false)
}

/// kotlinx `Clock.System.now().toString()` 等价物（UTC + Z）。
/// 对应 part 级时间戳（reasoning/tool 的 createdAt/finishedAt/startedAt）。
pub fn kotlinx_instant_now() -> String {
    let now = Utc::now();
    format_inner(&now.naive_utc(), now.nanosecond(), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn naive(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").unwrap()
    }

    #[test]
    fn microsecond_keeps_6_digits() {
        // fixture 实测形态: "2026-11-18T20:03:48.709925" 与 instant "…T12:03:49.017509Z"
        assert_eq!(
            format_inner(&naive("2026-11-18T20:03:48"), 709_925_000, false),
            "2026-11-18T20:03:48.709925"
        );
        assert_eq!(
            format_inner(&naive("2026-11-18T12:03:49"), 17_509_000, true),
            "2026-11-18T12:03:49.017509Z"
        );
    }

    #[test]
    fn nanosecond_keeps_9_digits() {
        assert_eq!(
            format_inner(&naive("1970-01-01T00:00:00"), 123_456_789, false),
            "1970-01-01T00:00:00.123456789"
        );
    }

    #[test]
    fn trailing_zero_groups_are_trimmed_to_3_digit_groups() {
        assert_eq!(
            format_inner(&naive("1970-01-01T00:00:00"), 100_000_000, false),
            "1970-01-01T00:00:00.100"
        );
        assert_eq!(
            format_inner(&naive("1970-01-01T00:00:00"), 120_000_000, false),
            "1970-01-01T00:00:00.120"
        );
        assert_eq!(
            format_inner(&naive("1970-01-01T00:00:00"), 123_000_000, false),
            "1970-01-01T00:00:00.123"
        );
        assert_eq!(
            format_inner(&naive("1970-01-01T00:00:00"), 123_400_000, false),
            "1970-01-01T00:00:00.123400"
        );
    }

    #[test]
    fn whole_second_has_no_fraction() {
        assert_eq!(
            format_inner(&naive("1970-01-01T00:00:30"), 0, false),
            "1970-01-01T00:00:30"
        );
    }

    #[test]
    fn zero_second_zero_nano_omits_seconds() {
        assert_eq!(
            format_inner(&naive("1970-01-01T00:00:00"), 0, false),
            "1970-01-01T00:00"
        );
    }

    #[test]
    fn instant_appends_zulu_and_micro_padding() {
        assert_eq!(
            format_inner(&naive("1970-01-01T00:00:30"), 1_000, false),
            "1970-01-01T00:00:30.000001"
        );
        assert_eq!(
            format_inner(&naive("1970-01-01T00:00:30"), 0, true),
            "1970-01-01T00:00:30Z"
        );
    }
}
