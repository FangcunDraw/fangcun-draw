//! Keep only numeric limits from the current synchronous probe.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    pub remaining: Option<u64>,
    pub reset: Option<u64>,
}

thread_local! {
    static ACTIVE: std::cell::Cell<Option<Limits>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn capture<T>(probe: impl FnOnce() -> T) -> (T, Limits) {
    let previous = ACTIVE.replace(Some(Limits::default()));
    let result = probe();
    (result, ACTIVE.replace(previous).unwrap_or_default())
}

#[cfg(any(test, not(target_arch = "wasm32")))]
pub(super) fn observe<'a>(header: impl Fn(&str) -> Option<&'a str>) {
    if ACTIVE.get().is_none() {
        return;
    }
    let number = |name: &str| {
        let text = header(name)?.trim();
        if !text.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        text.parse::<u64>().ok()
    };
    // RateLimit-Reset is a delay. X-RateLimit-Reset is ambiguous across
    // providers, so accept only explicit seconds or plausible Unix dates.
    let remaining = number("ratelimit-remaining");
    let limits = if remaining.is_some() || header("ratelimit-reset").is_some() {
        Limits {
            remaining,
            reset: number("ratelimit-reset")
                .filter(|n| *n <= 31_536_000)
                .and_then(|n| now().checked_add(n)),
        }
    } else {
        let requests = header("x-ratelimit-remaining-requests").is_some()
            || header("x-ratelimit-reset-requests").is_some();
        let (left, reset) = if requests {
            (
                "x-ratelimit-remaining-requests",
                "x-ratelimit-reset-requests",
            )
        } else {
            ("x-ratelimit-remaining", "x-ratelimit-reset")
        };
        let reset = header(reset).and_then(|raw| {
            if let Some(seconds) = raw.trim().strip_suffix('s') {
                if !seconds.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                return seconds
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n <= 31_536_000)
                    .and_then(|n| now().checked_add(n));
            }
            number(reset).filter(|n| (1_000_000_000..=4_102_444_800).contains(n))
        });
        Limits {
            remaining: number(left),
            reset,
        }
    };
    ACTIVE.set(Some(limits));
}

#[cfg(any(test, not(target_arch = "wasm32")))]
fn now() -> u64 {
    jiff::Timestamp::now().as_second().max(0) as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_numeric_probe_metadata_survives() {
        let (_, limits) = capture(|| {
            observe(|name| match name {
                "x-ratelimit-remaining" => Some(" 0 "),
                "x-ratelimit-reset" => Some("1800000000"),
                _ => None,
            })
        });
        assert_eq!(
            limits,
            Limits {
                remaining: Some(0),
                reset: Some(1800000000)
            }
        );
        for raw in ["", "-1", "account-7", "18446744073709551616", "1.5"] {
            assert_eq!(capture(|| observe(|_| Some(raw))).1, Limits::default());
        }
        let before = now();
        let (_, partial) = capture(|| observe(|name| (name == "ratelimit-reset").then_some("10")));
        assert!(partial.remaining.is_none());
        assert!(partial
            .reset
            .is_some_and(|n| (before + 10..=now() + 10).contains(&n)));
        assert_eq!(capture(|| ()).1, Limits::default());
    }
}
