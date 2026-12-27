//! Shared time texts for the interface: "x ago" and "took" labels.
//!
//! Every panel that shows a relative time ("12 秒前", "3m ago") or a
//! duration ("耗时 1.2s") asks this module, so the buckets, the rounding
//! and the language keys stay the same everywhere:
//! - [`bucket_since`] places a whole-second age in a [`TimeBucket`]
//!   (under five seconds is "now", then whole seconds, minutes, hours)
//!   and [`ago_text`] renders it through the `ui.time_*` keys;
//! - [`bucket_duration`] places a fractional duration (sub-minute times
//!   keep their fraction) and [`duration_text`] / [`duration_secs_text`]
//!   render it through `ui.time_duration`, shrinking the unit as the
//!   time grows (one-decimal seconds, whole minutes, whole hours).

use crate::i18n::{tr, trf};

/// Where an elapsed time falls for display.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimeBucket {
    /// Under five seconds: shown as "just now".
    Now,
    /// Whole seconds, five to 59.
    Seconds(u32),
    /// Whole minutes, one to 59.
    Minutes(u32),
    /// Whole hours, one and up.
    Hours(u32),
    /// A fractional duration in seconds, for sub-minute took texts.
    Duration(f64),
}

/// The bucket of `elapsed_secs` for an "x ago" text: under five seconds
/// is now, under a minute whole seconds, under an hour whole minutes,
/// and past that whole hours.
pub fn bucket_since(elapsed_secs: u64) -> TimeBucket {
    match elapsed_secs {
        0..=4 => TimeBucket::Now,
        5..=59 => TimeBucket::Seconds(elapsed_secs as u32),
        60..=3599 => TimeBucket::Minutes((elapsed_secs / 60) as u32),
        _ => TimeBucket::Hours((elapsed_secs / 3600) as u32),
    }
}

/// The bucket of a fractional duration in seconds for a "took" text:
/// sub-minute times keep their fraction, longer ones fall in whole
/// minutes and hours. Negative and not-a-number values count as zero.
pub fn bucket_duration(elapsed_secs_f: f64) -> TimeBucket {
    if !elapsed_secs_f.is_finite() || elapsed_secs_f <= 0. {
        return TimeBucket::Duration(0.);
    }
    if elapsed_secs_f < 60. {
        TimeBucket::Duration(elapsed_secs_f)
    } else if elapsed_secs_f < 3600. {
        TimeBucket::Minutes((elapsed_secs_f / 60.) as u32)
    } else {
        TimeBucket::Hours((elapsed_secs_f / 3600.) as u32)
    }
}

/// "x ago" for `elapsed_secs`, in the interface language.
pub fn ago_text(elapsed_secs: u64) -> String {
    match bucket_since(elapsed_secs) {
        TimeBucket::Now => tr("ui.time_now"),
        TimeBucket::Seconds(n) => trf("ui.time_seconds_ago", &[("n", &n.to_string())]),
        TimeBucket::Minutes(n) => trf("ui.time_minutes_ago", &[("n", &n.to_string())]),
        TimeBucket::Hours(n) => trf("ui.time_hours_ago", &[("n", &n.to_string())]),
        TimeBucket::Duration(secs) => trf("ui.time_seconds_ago", &[("n", &format!("{secs:.0}"))]),
    }
}

/// "took" text for `elapsed_secs` in whole seconds.
pub fn duration_text(elapsed_secs: u64) -> String {
    duration_secs_text(elapsed_secs as f64)
}

/// The bare compact duration inside a sentence: "127ms", "1.2s", "12m",
/// "2h". Panels that already say what the time is for ("Read in {time}")
/// put this into their own key instead of [`duration_secs_text`]'s
/// "Took …" sentence.
pub fn duration_compact(elapsed_secs_f: f64) -> String {
    let secs = if elapsed_secs_f.is_finite() && elapsed_secs_f > 0. {
        elapsed_secs_f
    } else {
        0.
    };
    match bucket_duration(secs) {
        TimeBucket::Duration(d) if d < 1. => format!("{:.0}ms", d * 1000.),
        TimeBucket::Duration(d) => format!("{d:.1}s"),
        TimeBucket::Minutes(m) => format!("{m}m"),
        TimeBucket::Hours(h) => format!("{h}h"),
        _ => format!("{secs:.1}s"),
    }
}

/// "took" text for a fractional duration in seconds: whole
/// milliseconds under a second, one-decimal seconds under a minute,
/// whole minutes under an hour, whole hours past that.
pub fn duration_secs_text(elapsed_secs_f: f64) -> String {
    trf(
        "ui.time_duration",
        &[("n", &duration_compact(elapsed_secs_f))],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_split_at_the_second_minute_and_hour_edges() {
        assert_eq!(bucket_since(0), TimeBucket::Now);
        assert_eq!(bucket_since(4), TimeBucket::Now);
        assert_eq!(bucket_since(5), TimeBucket::Seconds(5));
        assert_eq!(bucket_since(59), TimeBucket::Seconds(59));
        assert_eq!(bucket_since(60), TimeBucket::Minutes(1));
        assert_eq!(bucket_since(61), TimeBucket::Minutes(1));
        assert_eq!(bucket_since(3599), TimeBucket::Minutes(59));
        assert_eq!(bucket_since(3600), TimeBucket::Hours(1));
        assert_eq!(bucket_since(7199), TimeBucket::Hours(1));
        assert_eq!(bucket_since(7200), TimeBucket::Hours(2));
    }

    #[test]
    fn duration_buckets_keep_sub_minute_fractions() {
        assert_eq!(bucket_duration(-1.), TimeBucket::Duration(0.));
        assert_eq!(bucket_duration(f64::NAN), TimeBucket::Duration(0.));
        assert_eq!(bucket_duration(0.), TimeBucket::Duration(0.));
        assert_eq!(bucket_duration(0.5), TimeBucket::Duration(0.5));
        assert_eq!(bucket_duration(59.9), TimeBucket::Duration(59.9));
        assert_eq!(bucket_duration(60.), TimeBucket::Minutes(1));
        assert_eq!(bucket_duration(3599.9), TimeBucket::Minutes(59));
        assert_eq!(bucket_duration(3600.), TimeBucket::Hours(1));
        assert_eq!(bucket_duration(7200.), TimeBucket::Hours(2));
    }

    #[test]
    fn ago_texts_follow_the_language_keys() {
        crate::i18n::with_thread_language("zh-CN", || {
            assert_eq!(ago_text(0), "刚刚");
            assert_eq!(ago_text(4), "刚刚");
            assert_eq!(ago_text(5), "5 秒前");
            assert_eq!(ago_text(59), "59 秒前");
            assert_eq!(ago_text(60), "1 分钟前");
            assert_eq!(ago_text(3599), "59 分钟前");
            assert_eq!(ago_text(3600), "1 小时前");
            assert_eq!(ago_text(7200), "2 小时前");
        });
        crate::i18n::with_thread_language("en", || {
            assert_eq!(ago_text(3), "Just now");
            assert_eq!(ago_text(12), "12s ago");
            assert_eq!(ago_text(125), "2m ago");
            assert_eq!(ago_text(7200), "2h ago");
        });
    }

    #[test]
    fn duration_texts_shrink_the_unit_as_the_time_grows() {
        crate::i18n::with_thread_language("zh-CN", || {
            assert_eq!(duration_text(0), "耗时 0ms");
            assert_eq!(duration_text(1), "耗时 1.0s");
            assert_eq!(duration_text(59), "耗时 59.0s");
            assert_eq!(duration_text(60), "耗时 1m");
            assert_eq!(duration_text(3599), "耗时 59m");
            assert_eq!(duration_text(3600), "耗时 1h");
            assert_eq!(duration_secs_text(0.012), "耗时 12ms");
            assert_eq!(duration_secs_text(1.25), "耗时 1.2s");
        });
        crate::i18n::with_thread_language("en", || {
            assert_eq!(duration_text(2), "Took 2.0s");
            assert_eq!(duration_text(90), "Took 1m");
            assert_eq!(duration_secs_text(0.127), "Took 127ms");
        });
    }

    #[test]
    fn compact_durations_carry_no_sentence_and_match_the_took_text() {
        crate::i18n::with_thread_language("en", || {
            for secs in [0., 0.012, 1.25, 59.9, 60., 3_599.9, 7_200.] {
                let compact = duration_compact(secs);
                assert!(!compact.contains("Took"), "{secs}: {compact}");
                assert!(!compact.contains("ui.time"), "{secs}: {compact}");
                assert_eq!(
                    duration_secs_text(secs),
                    format!("Took {compact}"),
                    "{secs}"
                );
            }
            assert_eq!(duration_compact(0.), "0ms");
            assert_eq!(duration_compact(0.127), "127ms");
            assert_eq!(duration_compact(1.25), "1.2s");
            assert_eq!(duration_compact(750.), "12m");
            assert_eq!(duration_compact(7_200.), "2h");
            assert_eq!(duration_compact(f64::NAN), "0ms");
        });
    }

    #[test]
    fn time_texts_never_echo_the_key_or_a_placeholder() {
        crate::i18n::with_thread_language("en", || {
            for secs in [0u64, 4, 5, 59, 60, 3599, 3600, 86399, 86400] {
                let text = ago_text(secs);
                assert!(!text.contains('{'), "{secs}: {text}");
                assert!(!text.contains("ui.time"), "{secs}: {text}");
                assert!(!text.contains("time_"), "{secs}: {text}");
            }
            for secs in [0u64, 1, 59, 60, 3599, 3600, 7200] {
                let text = duration_text(secs);
                assert!(!text.contains('{'), "{secs}: {text}");
                assert!(!text.contains("ui.time"), "{secs}: {text}");
            }
            for secs in [0., 0.012, 1.25, 59.9, 60., 3600.] {
                let text = duration_secs_text(secs);
                assert!(!text.contains('{'), "{secs}: {text}");
                assert!(!text.contains("ui.time"), "{secs}: {text}");
            }
        });
    }
}
