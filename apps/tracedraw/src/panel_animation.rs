//! The unified short transition for panel section collapse and expand, and
//! for panel switching (E55).
//!
//! A panel section does not cut from one extent to another: it eases between
//! them over a short, fixed time. This module is the pure logic of that
//! transition. It holds no interface, no renderer, no file system, no clock,
//! no network and no threads, so it compiles for wasm32 and can be tested
//! without a running app. The elapsed time is always supplied by the caller in
//! milliseconds; the module never reads the time itself.
//!
//! What it offers:
//! - [`DURATION_MS`]: the length of a transition, in the 120 to 180 ms range.
//! - [`ease`]: the cubic ease-out curve, `1 - (1 - p)^3`, clamped to 0..1 and
//!   deterministic for every input (including NaN and infinities).
//! - [`MotionMode`]: `Full`, `Reduced`, `Instant`, each with a stable snake_case
//!   code. Full plays the timed transition. Reduced and Instant finish at once,
//!   on the frame the change is requested: this is how a reduce-motion or a
//!   high-contrast setting, and the test or no-animation mode, are honoured.
//! - [`PanelAnimation`]: one panel's openness (0.0 shut to 1.0 open). It can be
//!   expanded, collapsed or toggled, and reports the linear progress, the eased
//!   openness, whether it is still running, and its target.
//! - `AnimationError`: the typed refusals of invalid input, each with a
//!   unique stable snake_case code, English [`Display`](std::fmt::Display) and
//!   [`std::error::Error`].
//!
//! ## Rapid toggles
//!
//! Every expand, collapse or toggle starts a fresh segment from the openness
//! the panel had at that moment, never from a remembered endpoint. Toggling
//! mid-transition therefore reverses direction from the current openness, so
//! the presented value never jumps, stays within 0.0..=1.0, and a burst of N
//! quick toggles ends on the parity-correct target (open when N makes the
//! target flip an odd number of times from the starting state).
//!
//! ## Layout stability
//!
//! `PanelAnimation::layout_visible` reports whether the panel should be laid
//! out at a given moment. The host measures the real, final layout of an
//! expanded panel once and animates only the presented extent; it never lays a
//! half-open panel out at a size that could overflow. See that method for the
//! exact rule.

/// The length of one panel transition, in milliseconds. It sits inside the
/// 120 to 180 ms sweet spot: long enough to read as motion, short enough that
/// a panel switch never feels slow.
pub const DURATION_MS: u64 = 150;

/// The stable code of the easing curve this module implements: a cubic
/// ease-out, `1 - (1 - p)^3`, applied by [`ease`].
#[cfg(test)]
pub const EASING: &str = "cubic_ease_out";

/// The most panel transitions expected to run at the same time (for example a
/// section collapsing while another panel switches). It is a hint for the host,
/// not a hard limit enforced here.
#[cfg(test)]
pub const MAX_TRACKED: usize = 8;

/// The cubic ease-out curve used for every transition.
///
/// `progress` is clamped into 0.0..=1.0 first, so the result is always in
/// 0.0..=1.0 and deterministic: `ease(0.0) == 0.0`, `ease(1.0) == 1.0`, the
/// midpoint `ease(0.5) == 0.875`, and the curve is monotonic non-decreasing.
/// A NaN input is treated as 0.0; plus or minus infinity clamp to 1.0 or 0.0.
pub fn ease(progress: f64) -> f64 {
    let p = if progress.is_nan() {
        0.0
    } else {
        progress.clamp(0.0, 1.0)
    };
    1.0 - (1.0 - p).powi(3)
}

/// How a panel change is played.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionMode {
    /// Play the timed transition over [`DURATION_MS`].
    Full,
    /// Reduce-motion or high-contrast: finish at once, on the frame requested.
    Reduced,
    /// Test or explicit no-animation mode: finish at once, on the frame
    /// requested.
    Instant,
}

impl MotionMode {
    /// Every mode, for iterating in the interface and in tests.
    #[cfg(test)]
    pub const ALL: [MotionMode; 3] = [MotionMode::Full, MotionMode::Reduced, MotionMode::Instant];

    /// The mode as a stable snake_case code.
    #[cfg(test)]
    pub fn code(self) -> &'static str {
        match self {
            MotionMode::Full => "full",
            MotionMode::Reduced => "reduced",
            MotionMode::Instant => "instant",
        }
    }

    /// Parse a stable snake_case code back into a mode. Unknown text is
    /// refused with [`AnimationError::UnknownMode`]; the text is not echoed.
    #[cfg(test)]
    pub fn parse(text: &str) -> Result<Self, AnimationError> {
        match text {
            "full" => Ok(MotionMode::Full),
            "reduced" => Ok(MotionMode::Reduced),
            "instant" => Ok(MotionMode::Instant),
            _ => Err(AnimationError::UnknownMode),
        }
    }

    /// Whether this mode plays the timed transition at all. Only `Full` does;
    /// `Reduced` and `Instant` finish at once.
    fn animates(self) -> bool {
        matches!(self, MotionMode::Full)
    }
}

/// Which openness a validation failure is about.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpennessField {
    From,
    To,
}

/// The refusal of an invalid input to [`PanelAnimation::with_from_to`] or
/// [`MotionMode::parse`].
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimationError {
    /// The start openness is NaN or infinite.
    FromNotFinite,
    /// The target openness is NaN or infinite.
    ToNotFinite,
    /// The start openness is below 0.0 or above 1.0.
    FromOutOfRange,
    /// The target openness is below 0.0 or above 1.0.
    ToOutOfRange,
    /// The motion mode text is not `full`, `reduced` or `instant`.
    UnknownMode,
}

#[cfg(test)]
impl AnimationError {
    /// The refusal as a unique stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            AnimationError::FromNotFinite => "from_not_finite",
            AnimationError::ToNotFinite => "to_not_finite",
            AnimationError::FromOutOfRange => "from_out_of_range",
            AnimationError::ToOutOfRange => "to_out_of_range",
            AnimationError::UnknownMode => "unknown_mode",
        }
    }
}

#[cfg(test)]
impl std::fmt::Display for AnimationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            AnimationError::FromNotFinite => "the start openness is not a finite number",
            AnimationError::ToNotFinite => "the target openness is not a finite number",
            AnimationError::FromOutOfRange => "the start openness is outside 0.0 to 1.0",
            AnimationError::ToOutOfRange => "the target openness is outside 0.0 to 1.0",
            AnimationError::UnknownMode => "the motion mode text is not known",
        };
        f.write_str(message)
    }
}

#[cfg(test)]
impl std::error::Error for AnimationError {}

/// Check one openness value, naming the field in the refusal.
#[cfg(test)]
fn check_openness(value: f64, field: OpennessField) -> Result<(), AnimationError> {
    if !value.is_finite() {
        return Err(match field {
            OpennessField::From => AnimationError::FromNotFinite,
            OpennessField::To => AnimationError::ToNotFinite,
        });
    }
    if !(0.0..=1.0).contains(&value) {
        return Err(match field {
            OpennessField::From => AnimationError::FromOutOfRange,
            OpennessField::To => AnimationError::ToOutOfRange,
        });
    }
    Ok(())
}

/// One panel's openness transition. Openness is 0.0 fully shut and 1.0 fully
/// open. Time is elapsed milliseconds supplied by the caller.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelAnimation {
    /// Openness the current segment starts from.
    from: f64,
    /// Openness the current segment heads to (0.0 or 1.0).
    to: f64,
    /// Whether the panel is heading to, or sitting at, expanded.
    target_expanded: bool,
    /// Elapsed milliseconds when the current segment started.
    start_ms: u64,
    /// How the current segment is played.
    mode: MotionMode,
    /// Whether the current segment still needs timed motion. When false the
    /// segment is already at its end state (a no-op change, or a mode that
    /// finishes at once).
    running: bool,
}

impl PanelAnimation {
    /// A panel at rest: fully open when `expanded`, fully shut otherwise, not
    /// animating.
    pub fn at_rest(expanded: bool) -> Self {
        let openness = if expanded { 1.0 } else { 0.0 };
        PanelAnimation {
            from: openness,
            to: openness,
            target_expanded: expanded,
            start_ms: 0,
            mode: MotionMode::Full,
            running: false,
        }
    }

    /// Build a transition with an explicit start and target openness, both
    /// validated into 0.0..=1.0. This is the only entry that can receive an
    /// openness from outside; the change methods derive the start openness from
    /// the current value, which is always valid.
    #[cfg(test)]
    pub fn with_from_to(
        from: f64,
        to: f64,
        expanded: bool,
        start_ms: u64,
        mode: MotionMode,
    ) -> Result<Self, AnimationError> {
        check_openness(from, OpennessField::From)?;
        check_openness(to, OpennessField::To)?;
        let running = mode.animates() && (to - from).abs() > f64::EPSILON;
        Ok(PanelAnimation {
            from,
            to,
            target_expanded: expanded,
            start_ms,
            mode,
            running,
        })
    }

    /// Start expanding toward fully open at `start_ms`.
    pub fn expand(&mut self, start_ms: u64, mode: MotionMode) {
        self.change_to(true, start_ms, mode);
    }

    /// Start collapsing toward fully shut at `start_ms`.
    #[cfg(test)]
    pub fn collapse(&mut self, start_ms: u64, mode: MotionMode) {
        self.change_to(false, start_ms, mode);
    }

    /// Flip the target at `start_ms`: expand when shut or shutting, collapse
    /// when open or opening. The new segment starts from the openness the panel
    /// has at `start_ms`, so a toggle mid-transition reverses in place.
    pub fn toggle(&mut self, start_ms: u64, mode: MotionMode) {
        let expanded = !self.target_expanded;
        self.change_to(expanded, start_ms, mode);
    }

    /// The linear progress of the current segment at `now_ms`, in 0.0..=1.0,
    /// monotonic non-decreasing in time up to completion. It is 1.0 whenever
    /// the segment is already at its end state (not running, or a mode that
    /// finishes at once).
    pub fn progress(&self, now_ms: u64) -> f64 {
        if !self.mode.animates() || !self.running {
            return 1.0;
        }
        let elapsed = now_ms.saturating_sub(self.start_ms);
        let raw = elapsed as f64 / DURATION_MS as f64;
        raw.clamp(0.0, 1.0)
    }

    /// The eased openness at `now_ms`: the start openness plus the eased part
    /// of the way to the target, always in 0.0..=1.0.
    pub fn openness(&self, now_ms: u64) -> f64 {
        let eased = ease(self.progress(now_ms));
        let value = self.from + (self.to - self.from) * eased;
        value.clamp(0.0, 1.0)
    }

    /// Whether the segment still has timed motion left at `now_ms`. It is
    /// always false for [`MotionMode::Reduced`] and [`MotionMode::Instant`].
    pub fn is_running(&self, now_ms: u64) -> bool {
        self.running && self.progress(now_ms) < 1.0
    }

    /// Whether the panel is heading to, or sitting at, expanded. A burst of
    /// toggles leaves this on the parity-correct target.
    pub fn target(&self) -> bool {
        self.target_expanded
    }

    /// Jump to the end state at once: openness becomes the target and nothing
    /// is left running.
    pub fn finish(&mut self) {
        self.from = self.to;
        self.running = false;
    }

    /// Whether the panel should be laid out at `now_ms` given `threshold`, the
    /// openness above which it counts as shown. The value is strictly greater
    /// than the threshold, so the default `0.0` reads as visible once any part
    /// is shown and hidden once fully shut. The host measures the real, final
    /// layout of the expanded panel once and animates only the presented
    /// extent, so a half-open panel is never laid out at an overflowing size.
    #[cfg(test)]
    pub fn layout_visible(&self, now_ms: u64, threshold: f64) -> bool {
        let bound = if threshold.is_nan() {
            0.0
        } else {
            threshold.clamp(0.0, 1.0)
        };
        self.openness(now_ms) > bound
    }

    /// Start a new segment toward `expanded` from the current openness.
    fn change_to(&mut self, expanded: bool, start_ms: u64, mode: MotionMode) {
        let current = self.openness(start_ms);
        let to = if expanded { 1.0 } else { 0.0 };
        self.from = current.clamp(0.0, 1.0);
        self.to = to;
        self.target_expanded = expanded;
        self.start_ms = start_ms;
        self.mode = mode;
        self.running = mode.animates() && (self.to - self.from).abs() > f64::EPSILON;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn constants_are_within_expected_ranges() {
        assert!((120..=180).contains(&DURATION_MS));
        assert!(!EASING.is_empty());
        assert!(MAX_TRACKED >= 1);
    }

    #[test]
    fn ease_endpoints_and_monotonic_midpoint() {
        assert!(approx(ease(0.0), 0.0));
        assert!(approx(ease(1.0), 1.0));
        assert!(approx(ease(0.5), 0.875));
        // Clamped outside 0..1 and at NaN.
        assert!(approx(ease(-1.0), 0.0));
        assert!(approx(ease(2.0), 1.0));
        assert!(approx(ease(f64::NAN), 0.0));
        assert!(approx(ease(f64::INFINITY), 1.0));
        assert!(approx(ease(f64::NEG_INFINITY), 0.0));
        // Non-decreasing across the whole range.
        let mut previous = ease(0.0);
        for step in 1..=20 {
            let value = ease(step as f64 / 20.0);
            assert!(value >= previous);
            assert!((0.0..=1.0).contains(&value));
            previous = value;
        }
    }

    #[test]
    fn expand_reaches_one_and_stops() {
        let mut anim = PanelAnimation::at_rest(false);
        assert!(!anim.target());
        anim.expand(0, MotionMode::Full);
        assert!(anim.target());
        assert!(approx(anim.openness(0), 0.0));
        assert!(anim.is_running(0));
        assert!(approx(anim.progress(DURATION_MS), 1.0));
        assert!(approx(anim.openness(DURATION_MS), 1.0));
        assert!(!anim.is_running(DURATION_MS));
        // Beyond the end it stays fully open.
        assert!(approx(anim.openness(DURATION_MS + 5_000), 1.0));
        assert!(!anim.is_running(DURATION_MS + 5_000));
    }

    #[test]
    fn collapse_reaches_zero() {
        let mut anim = PanelAnimation::at_rest(true);
        anim.collapse(0, MotionMode::Full);
        assert!(!anim.target());
        assert!(approx(anim.openness(DURATION_MS), 0.0));
        assert!(!anim.is_running(DURATION_MS));
        assert!(approx(anim.openness(DURATION_MS + 5_000), 0.0));
    }

    #[test]
    fn reduced_and_instant_complete_immediately() {
        for mode in [MotionMode::Reduced, MotionMode::Instant] {
            let mut opening = PanelAnimation::at_rest(false);
            opening.expand(1_000, mode);
            assert!(approx(opening.progress(1_000), 1.0));
            assert!(approx(opening.openness(1_000), 1.0));
            assert!(!opening.is_running(1_000));
            assert!(opening.target());

            let mut closing = PanelAnimation::at_rest(true);
            closing.collapse(1_000, mode);
            assert!(approx(closing.progress(1_000), 1.0));
            assert!(approx(closing.openness(1_000), 0.0));
            assert!(!closing.is_running(1_000));
            assert!(!closing.target());
        }
    }

    #[test]
    fn rapid_toggles_end_at_parity_target() {
        // Even number of toggles from shut returns to shut.
        let mut anim = PanelAnimation::at_rest(false);
        let mut last_time = 0;
        for step in 0..6 {
            last_time = step * 20;
            anim.toggle(last_time, MotionMode::Full);
            let value = anim.openness(last_time);
            assert!(
                (0.0..=1.0).contains(&value),
                "openness out of range: {value}"
            );
        }
        assert!(!anim.target());
        assert!(approx(anim.openness(last_time + DURATION_MS), 0.0));

        // Odd number of toggles from shut ends open.
        let mut odd = PanelAnimation::at_rest(false);
        let mut odd_last = 0;
        for step in 0..5 {
            odd_last = step * 20;
            odd.toggle(odd_last, MotionMode::Full);
            let value = odd.openness(odd_last);
            assert!(
                (0.0..=1.0).contains(&value),
                "openness out of range: {value}"
            );
        }
        assert!(odd.target());
        assert!(approx(odd.openness(odd_last + DURATION_MS), 1.0));
    }

    #[test]
    fn progress_is_monotonic_over_samples() {
        let mut anim = PanelAnimation::at_rest(false);
        anim.expand(0, MotionMode::Full);
        let mut previous = anim.progress(0);
        for step in 1..=30 {
            let now = DURATION_MS * step / 30;
            let value = anim.progress(now);
            assert!(value >= previous);
            assert!((0.0..=1.0).contains(&value));
            previous = value;
        }
        assert!(approx(previous, 1.0));
    }

    #[test]
    fn restart_from_current_value_does_not_jump() {
        let mut anim = PanelAnimation::at_rest(false);
        anim.expand(0, MotionMode::Full);
        let mid = 75;
        let before = anim.openness(mid);
        assert!(before > 0.0 && before < 1.0);
        // Collapsing mid-transition starts from the current openness.
        anim.collapse(mid, MotionMode::Full);
        let after = anim.openness(mid);
        assert!(approx(before, after));
        assert!(approx(anim.progress(mid), 0.0));
        // It then heads down and finishes shut.
        assert!(approx(anim.openness(mid + DURATION_MS), 0.0));
    }

    #[test]
    fn progress_clamps_before_start_and_after_end() {
        let mut anim = PanelAnimation::at_rest(false);
        anim.expand(1_000, MotionMode::Full);
        // Before the segment starts, progress and openness stay at the start.
        assert!(approx(anim.progress(0), 0.0));
        assert!(approx(anim.openness(0), 0.0));
        assert!(anim.is_running(0));
        // At the start of the segment, progress is zero.
        assert!(approx(anim.progress(1_000), 0.0));
        // After the segment ends, progress is one.
        assert!(approx(anim.progress(1_000 + DURATION_MS + 10_000), 1.0));
    }

    #[test]
    fn invalid_from_to_are_refused() {
        assert_eq!(
            PanelAnimation::with_from_to(f64::NAN, 0.0, false, 0, MotionMode::Full).unwrap_err(),
            AnimationError::FromNotFinite
        );
        assert_eq!(
            PanelAnimation::with_from_to(0.0, f64::NAN, true, 0, MotionMode::Full).unwrap_err(),
            AnimationError::ToNotFinite
        );
        assert_eq!(
            PanelAnimation::with_from_to(-1.0, 1.0, true, 0, MotionMode::Full).unwrap_err(),
            AnimationError::FromOutOfRange
        );
        assert_eq!(
            PanelAnimation::with_from_to(0.0, 2.0, true, 0, MotionMode::Full).unwrap_err(),
            AnimationError::ToOutOfRange
        );
        assert_eq!(
            PanelAnimation::with_from_to(f64::INFINITY, 0.0, false, 0, MotionMode::Full)
                .unwrap_err(),
            AnimationError::FromNotFinite
        );
        // The valid boundary values are accepted.
        assert!(PanelAnimation::with_from_to(0.0, 1.0, true, 0, MotionMode::Full).is_ok());
        assert!(PanelAnimation::with_from_to(1.0, 0.0, false, 0, MotionMode::Full).is_ok());
    }

    #[test]
    fn motion_mode_codes_and_parse() {
        assert_eq!(MotionMode::Full.code(), "full");
        assert_eq!(MotionMode::Reduced.code(), "reduced");
        assert_eq!(MotionMode::Instant.code(), "instant");
        assert_eq!(MotionMode::ALL.len(), 3);
        assert_eq!(MotionMode::parse("full").unwrap(), MotionMode::Full);
        assert_eq!(MotionMode::parse("reduced").unwrap(), MotionMode::Reduced);
        assert_eq!(MotionMode::parse("instant").unwrap(), MotionMode::Instant);
        assert_eq!(
            MotionMode::parse("sometimes").unwrap_err(),
            AnimationError::UnknownMode
        );
    }

    #[test]
    fn error_codes_are_unique() {
        let codes = [
            AnimationError::FromNotFinite.code(),
            AnimationError::ToNotFinite.code(),
            AnimationError::FromOutOfRange.code(),
            AnimationError::ToOutOfRange.code(),
            AnimationError::UnknownMode.code(),
        ];
        for (index, code) in codes.iter().enumerate() {
            assert!(!code.is_empty());
            for other in &codes[index + 1..] {
                assert_ne!(code, other);
            }
        }
    }

    #[test]
    fn error_display_and_trait_object() {
        assert_eq!(
            AnimationError::FromNotFinite.to_string(),
            "the start openness is not a finite number"
        );
        assert_eq!(
            AnimationError::ToOutOfRange.to_string(),
            "the target openness is outside 0.0 to 1.0"
        );
        assert_eq!(
            AnimationError::UnknownMode.to_string(),
            "the motion mode text is not known"
        );
        let boxed: Box<dyn std::error::Error> = Box::new(AnimationError::UnknownMode);
        assert_eq!(boxed.to_string(), "the motion mode text is not known");
    }

    #[test]
    fn finish_jumps_to_target() {
        let mut anim = PanelAnimation::at_rest(false);
        anim.expand(0, MotionMode::Full);
        assert!(anim.is_running(50));
        anim.finish();
        assert!(!anim.is_running(50));
        assert!(approx(anim.openness(0), 1.0));
        assert!(approx(anim.progress(0), 1.0));
    }

    #[test]
    fn extreme_elapsed_never_panics() {
        let mut anim = PanelAnimation::at_rest(false);
        anim.expand(0, MotionMode::Full);
        assert!(approx(anim.progress(0), 0.0));
        assert!(approx(anim.progress(u64::MAX), 1.0));
        assert!(approx(anim.openness(u64::MAX), 1.0));
        assert!(!anim.is_running(u64::MAX));

        // A start at the extreme still clamps without panicking.
        let mut late = PanelAnimation::at_rest(true);
        late.collapse(u64::MAX, MotionMode::Full);
        assert!((0.0..=1.0).contains(&late.openness(u64::MAX)));
        assert!((0.0..=1.0).contains(&late.openness(0)));
    }
}
