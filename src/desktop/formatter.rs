//! Compact, locale-independent metric labels. A missing sample is not a zero.
pub const UNKNOWN: &str = "—";
fn decimal(n: f64, digits: usize) -> String {
    let s = format!("{n:.digits$}");
    s.trim_end_matches('0').trim_end_matches('.').into()
}
pub fn tokens(n: u64) -> String {
    let (scale, suffix) = match n {
        0..1000 => return n.to_string(),
        1000..999_995 => (1_000, "K"),
        999_995..999_995_000 => (1_000_000, "M"),
        _ => (1_000_000_000, "B"),
    };
    let hundredths = (n as u128 * 100 + scale / 2) / scale;
    let whole = hundredths / 100;
    let tail = hundredths % 100;
    match tail {
        0 => format!("{whole}{suffix}"),
        n if n % 10 == 0 => format!("{whole}.{}{suffix}", n / 10),
        n => format!("{whole}.{n:02}{suffix}"),
    }
}
pub fn percent(n: Option<f64>) -> String {
    n.map_or_else(|| UNKNOWN.into(), |v| format!("{}%", decimal(v, 1)))
}
pub fn tps(n: Option<f64>, estimate: bool) -> String {
    n.map_or_else(
        || UNKNOWN.into(),
        |v| format!("{}{v:.0} TPS", if estimate { "≈" } else { "" }),
    )
}
// Keep the footer at eight columns for normal sessions. Details never discard seconds.
pub fn short_clock(us: u64) -> String {
    let minutes = us / 60_000_000;
    if minutes >= 100 * 60 {
        format!("{}h {:02}m", minutes / 60, minutes % 60)
    } else {
        clock(us)
    }
}
pub fn clock(us: u64) -> String {
    let s = us / 1_000_000;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}
/// Timeline labels only. Journal and telemetry samples retain their original units.
pub fn execution_time(ms: u64, running: bool) -> gpui::SharedString {
    let s = ms / 1000;
    if s == 0 {
        return if running { "0s" } else { "<1s" }.into();
    }
    // Loading and streaming can repaint the same rows many times a second.
    // Reuse GPUI text by whole second; never retain a map of past tasks.
    thread_local! {
        static LABELS: std::cell::RefCell<[(u64, gpui::SharedString); 32]> = Default::default();
    }
    LABELS.with_borrow_mut(|labels| {
        let slot = &mut labels[s as usize % labels.len()];
        if slot.0 != s {
            let text = match s {
                0..60 => format!("{s}s"),
                60..3600 => format!("{}m {}s", s / 60, s % 60),
                _ => format!("{}h {}m {}s", s / 3600, s / 60 % 60, s % 60),
            };
            *slot = (s, text.into());
        }
        slot.1.clone()
    })
}
pub fn ttft(us: Option<u64>) -> String {
    us.map_or_else(
        || UNKNOWN.into(),
        |n| {
            if n < 1000 {
                format!("{}ms", decimal(n as f64 / 1000., 3))
            } else {
                format!("{}s", decimal(n as f64 / 1e6, 3))
            }
        },
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timeline_never_rounds_up() {
        for ms in [0, 1, 999] {
            assert_eq!(execution_time(ms, true), "0s");
            assert_eq!(execution_time(ms, false), "<1s");
        }
        for (ms, expected) in [
            (1000, "1s"),
            (9999, "9s"),
            (10000, "10s"),
            (17280, "17s"),
            (59999, "59s"),
            (60000, "1m 0s"),
            (92000, "1m 32s"),
            (3599999, "59m 59s"),
            (3600000, "1h 0m 0s"),
            (5025000, "1h 23m 45s"),
        ] {
            for running in [true, false] {
                assert_eq!(execution_time(ms, running), expected);
            }
        }
    }

    #[test]
    fn compact_units() {
        for (n, s) in [
            (0, "0"),
            (378, "378"),
            (999, "999"),
            (1000, "1K"),
            (1255, "1.26K"),
            (2500, "2.5K"),
            (167581, "167.58K"),
            (872000, "872K"),
            (999999, "1M"),
            (1000000, "1M"),
            (9180026, "9.18M"),
            (1000000000, "1B"),
        ] {
            assert_eq!(tokens(n), s);
        }
        assert_eq!(clock(9_999_999), "00:00:09");
        assert_eq!(clock(60_000_000), "00:01:00");
        assert_eq!(clock(3_600_000_000), "01:00:00");
        assert_eq!(short_clock(359_999_999_999), "99:59:59");
        assert_eq!(short_clock(360_000_000_000), "100h 00m");
        assert_eq!(short_clock(360_181_000_000), "100h 03m");
        assert_eq!(clock(360_181_000_000), "100:03:01");
        assert_eq!(percent(None), UNKNOWN);
        assert_eq!(percent(Some(0.)), "0%");
        assert_eq!(percent(Some(99.91)), "99.9%");
        assert_eq!(percent(Some(99.99)), "100%");
        assert_eq!(ttft(Some(12000)), "0.012s");
        assert_eq!(ttft(None), UNKNOWN);
        assert_eq!(tps(None, true), UNKNOWN);
        assert_eq!(tps(Some(74.6), true), "≈75 TPS");
    }
}
