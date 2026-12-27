//! AI image generation controls (E07, issue #177).
//!
//! This module selects and validates the parameters of an AI image run: the
//! mode (a single picture, a batch of pictures, or several rounds of
//! pictures), the requested quantity, the images per round and the round
//! count. It answers one question only: which numbers will a run use, and are
//! they acceptable. It holds no interface, no network, no clock, no threads
//! and no file or environment access, so it compiles for wasm32 and is tested
//! on its own.
//!
//! It is deliberately separate from `crate::ai_progress`, the sibling that
//! follows a run once it starts (how many results are done, which round is
//! current, whether the run ended). Progress tracking owns the counters of a
//! live run; this module owns the selection that a run is built from. A
//! [`ValidatedControls`] maps straight onto an
//! `ai_progress::ProgressConfig::new(rounds, per_round)`.
//!
//! What it offers:
//! - [`GenerationMode`]: `Single`, `Batch` and `Rounds`, each with a stable
//!   snake_case [`GenerationMode::id`].
//! - [`GenerationControls`]: the four stored fields (`mode`, `quantity`,
//!   `per_round`, `rounds`) with defaults, per field setters, a saturating
//!   [`GenerationControls::total_images`], a bounded English
//!   [`GenerationControls::summary`] and [`GenerationControls::validate`].
//! - [`ValidatedControls`]: the effective quantity, images per round and
//!   round count a run will actually use, derived per mode.
//! - [`ControlsError`]: the typed refusal of a bad selection, each with a
//!   unique stable snake_case [`ControlsError::code`], English
//!   [`Display`](std::fmt::Display) and [`std::error::Error`].
//!
//! Rules the selection keeps:
//! - `Single` produces exactly one image and ignores the stored quantity,
//!   images per round and round count, so those may hold any value and the
//!   selection is still valid.
//! - `Batch` reads only `quantity`: one round of `quantity` images. The images
//!   per round and round count are ignored.
//! - `Rounds` reads only `per_round` and `rounds`: `rounds` rounds of
//!   `per_round` images. The stored quantity is ignored and the effective
//!   quantity is their product.
//! - Setters store the value as given; they do not clamp. [`validate`] is the
//!   one place that refuses a value below 1 or above a public limit, so an
//!   invalid selection is representable and reported instead of panicking.
//!
//! [`validate`]: GenerationControls::validate

#![allow(dead_code)]

/// The most images a `Batch` run may request.
pub const MAX_QUANTITY: u32 = 16;

/// The most images a single round of a `Rounds` run may hold.
pub const MAX_PER_ROUND: u32 = 16;

/// The most rounds a `Rounds` run may have.
pub const MAX_ROUNDS: u32 = 64;

/// The largest total any valid selection produces, the `Rounds` ceiling of
/// `MAX_ROUNDS * MAX_PER_ROUND`. A `Batch` tops out at [`MAX_QUANTITY`] and a
/// `Single` at one, both below this.
pub const MAX_TOTAL_IMAGES: u32 = MAX_ROUNDS * MAX_PER_ROUND;

/// The most characters [`GenerationControls::summary`] keeps. Longer text is
/// cut at a character boundary, never in the middle of a multibyte character.
pub const MAX_SUMMARY_CHARS: usize = 48;

/// How a run's pictures are asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GenerationMode {
    /// One picture.
    Single,
    /// One round of `quantity` pictures.
    Batch,
    /// `rounds` rounds of `per_round` pictures each.
    Rounds,
}

impl GenerationMode {
    /// Every mode, in display order.
    pub const ALL: [GenerationMode; 3] = [
        GenerationMode::Single,
        GenerationMode::Batch,
        GenerationMode::Rounds,
    ];

    /// The mode as a stable snake_case id, for settings, the interface and
    /// tests.
    pub fn id(self) -> &'static str {
        match self {
            GenerationMode::Single => "single",
            GenerationMode::Batch => "batch",
            GenerationMode::Rounds => "rounds",
        }
    }

    /// The mode for a stable id, or `None` if the id is unknown.
    pub fn from_id(id: &str) -> Option<GenerationMode> {
        match id {
            "single" => Some(GenerationMode::Single),
            "batch" => Some(GenerationMode::Batch),
            "rounds" => Some(GenerationMode::Rounds),
            _ => None,
        }
    }
}

/// Why a [`GenerationControls`] selection was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ControlsError {
    /// `quantity` is below 1 (checked in `Batch`).
    ZeroQuantity,
    /// `quantity` is above [`MAX_QUANTITY`] (checked in `Batch`).
    QuantityTooLarge,
    /// `per_round` is below 1 (checked in `Rounds`).
    ZeroPerRound,
    /// `per_round` is above [`MAX_PER_ROUND`] (checked in `Rounds`).
    PerRoundTooLarge,
    /// `rounds` is below 1 (checked in `Rounds`).
    ZeroRounds,
    /// `rounds` is above [`MAX_ROUNDS`] (checked in `Rounds`).
    RoundsTooLarge,
}

impl ControlsError {
    /// The refusal as a stable snake_case code, for the interface and tests.
    pub fn code(self) -> &'static str {
        match self {
            ControlsError::ZeroQuantity => "zero_quantity",
            ControlsError::QuantityTooLarge => "quantity_too_large",
            ControlsError::ZeroPerRound => "zero_per_round",
            ControlsError::PerRoundTooLarge => "per_round_too_large",
            ControlsError::ZeroRounds => "zero_rounds",
            ControlsError::RoundsTooLarge => "rounds_too_large",
        }
    }
}

impl std::fmt::Display for ControlsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            ControlsError::ZeroQuantity => "the quantity must be at least one",
            ControlsError::QuantityTooLarge => "the quantity is above the limit",
            ControlsError::ZeroPerRound => "the images per round must be at least one",
            ControlsError::PerRoundTooLarge => "the images per round is above the limit",
            ControlsError::ZeroRounds => "the round count must be at least one",
            ControlsError::RoundsTooLarge => "the round count is above the limit",
        };
        f.write_str(message)
    }
}

impl std::error::Error for ControlsError {}

/// The selection a run is built from: its mode and the three raw numbers.
///
/// The fields are private and only settable one at a time, so a caller can
/// never build a half written value by accident. They are stored exactly as
/// given; [`GenerationControls::validate`] derives the effective numbers per
/// mode and refuses an out of range one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenerationControls {
    mode: GenerationMode,
    quantity: u32,
    per_round: u32,
    rounds: u32,
}

impl Default for GenerationControls {
    /// One single picture: `Single`, quantity 1, one image per round, one
    /// round. This is the smallest selection that is always valid.
    fn default() -> GenerationControls {
        GenerationControls {
            mode: GenerationMode::Single,
            quantity: 1,
            per_round: 1,
            rounds: 1,
        }
    }
}

impl GenerationControls {
    /// The active mode.
    pub fn mode(&self) -> GenerationMode {
        self.mode
    }

    /// The stored quantity. Only read in `Batch`.
    pub fn quantity(&self) -> u32 {
        self.quantity
    }

    /// The stored images per round. Only read in `Rounds`.
    pub fn per_round(&self) -> u32 {
        self.per_round
    }

    /// The stored round count. Only read in `Rounds`.
    pub fn rounds(&self) -> u32 {
        self.rounds
    }

    /// Switch the active mode. The three numbers are left as they are, so a
    /// mode switched away from and back keeps its own choice; the effective
    /// numbers are derived per mode by [`GenerationControls::validate`].
    pub fn set_mode(&mut self, mode: GenerationMode) {
        self.mode = mode;
    }

    /// Store the quantity. It is used only in `Batch` and is not clamped.
    pub fn set_quantity(&mut self, quantity: u32) {
        self.quantity = quantity;
    }

    /// Store the images per round. It is used only in `Rounds` and is not
    /// clamped.
    pub fn set_per_round(&mut self, per_round: u32) {
        self.per_round = per_round;
    }

    /// Store the round count. It is used only in `Rounds` and is not clamped.
    pub fn set_rounds(&mut self, rounds: u32) {
        self.rounds = rounds;
    }

    /// The number of images the selection asks for, derived per mode:
    /// `Single` is 1, `Batch` is `quantity`, `Rounds` is
    /// `rounds * per_round`.
    ///
    /// The `Rounds` product uses a saturating multiply, so even raw values at
    /// `u32::MAX` never wrap, and each mode's total is then clamped to its
    /// public ceiling: [`MAX_QUANTITY`] for `Batch` and [`MAX_TOTAL_IMAGES`]
    /// for `Rounds`. The result therefore never wraps and never exceeds those
    /// constants. For a value that passes [`validate`] the clamp does not
    /// change the answer, because the effective numbers are already within
    /// range.
    ///
    /// [`validate`]: GenerationControls::validate
    pub fn total_images(&self) -> u32 {
        match self.mode {
            GenerationMode::Single => 1,
            GenerationMode::Batch => self.quantity.min(MAX_QUANTITY),
            GenerationMode::Rounds => self
                .rounds
                .saturating_mul(self.per_round)
                .min(MAX_TOTAL_IMAGES),
        }
    }

    /// Derive the effective numbers for the active mode and refuse an out of
    /// range one.
    ///
    /// - `Single` always succeeds and ignores the stored numbers: effective
    ///   quantity, images per round and rounds are all 1.
    /// - `Batch` reads only `quantity` (1 to [`MAX_QUANTITY`]) and reports one
    ///   round of that many images.
    /// - `Rounds` reads only `per_round` (1 to [`MAX_PER_ROUND`]) and `rounds`
    ///   (1 to [`MAX_ROUNDS`]) and reports `rounds` rounds of `per_round`
    ///   images; the effective quantity is their product.
    ///
    /// In `Rounds` the round count is checked before the images per round,
    /// matching `ai_progress::ProgressConfig::new`.
    pub fn validate(&self) -> Result<ValidatedControls, ControlsError> {
        match self.mode {
            GenerationMode::Single => Ok(ValidatedControls {
                mode: GenerationMode::Single,
                quantity: 1,
                per_round: 1,
                rounds: 1,
            }),
            GenerationMode::Batch => {
                if self.quantity < 1 {
                    return Err(ControlsError::ZeroQuantity);
                }
                if self.quantity > MAX_QUANTITY {
                    return Err(ControlsError::QuantityTooLarge);
                }
                Ok(ValidatedControls {
                    mode: GenerationMode::Batch,
                    quantity: self.quantity,
                    per_round: self.quantity,
                    rounds: 1,
                })
            }
            GenerationMode::Rounds => {
                if self.rounds < 1 {
                    return Err(ControlsError::ZeroRounds);
                }
                if self.rounds > MAX_ROUNDS {
                    return Err(ControlsError::RoundsTooLarge);
                }
                if self.per_round < 1 {
                    return Err(ControlsError::ZeroPerRound);
                }
                if self.per_round > MAX_PER_ROUND {
                    return Err(ControlsError::PerRoundTooLarge);
                }
                let total = self.rounds.saturating_mul(self.per_round);
                Ok(ValidatedControls {
                    mode: GenerationMode::Rounds,
                    quantity: total,
                    per_round: self.per_round,
                    rounds: self.rounds,
                })
            }
        }
    }

    /// A short English description of the selection, derived per mode and
    /// bounded to [`MAX_SUMMARY_CHARS`] characters.
    ///
    /// It reads the stored numbers, so it reports the request as entered even
    /// when [`validate`] would refuse it. Call [`validate`] for the decision.
    ///
    /// [`validate`]: GenerationControls::validate
    pub fn summary(&self) -> String {
        let text = match self.mode {
            GenerationMode::Single => "single: 1 image".to_string(),
            GenerationMode::Batch => {
                let count = self.quantity;
                format!("batch: {count} {}", image_word(count))
            }
            GenerationMode::Rounds => {
                let rounds_count = self.rounds;
                let per_round = self.per_round;
                let total = self.total_images();
                format!(
                    "rounds: {rounds_count} {} of {per_round} {} ({total} total)",
                    round_word(rounds_count),
                    image_word(per_round)
                )
            }
        };
        bound_summary(&text)
    }
}

/// The effective numbers a run will use, produced only by
/// [`GenerationControls::validate`], so every field is in range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValidatedControls {
    mode: GenerationMode,
    quantity: u32,
    per_round: u32,
    rounds: u32,
}

impl ValidatedControls {
    /// The mode that was validated.
    pub fn mode(&self) -> GenerationMode {
        self.mode
    }

    /// The effective total number of images.
    pub fn quantity(&self) -> u32 {
        self.quantity
    }

    /// The effective images per round.
    pub fn per_round(&self) -> u32 {
        self.per_round
    }

    /// The effective round count.
    pub fn rounds(&self) -> u32 {
        self.rounds
    }

    /// The effective total, `per_round * rounds`, saturating so it never
    /// wraps. For a validated value it equals [`ValidatedControls::quantity`]
    /// and is bounded by [`MAX_TOTAL_IMAGES`].
    pub fn total(&self) -> u32 {
        self.per_round.saturating_mul(self.rounds)
    }
}

/// The English word for a picture count, singular for exactly one.
fn image_word(count: u32) -> &'static str {
    if count == 1 {
        "image"
    } else {
        "images"
    }
}

/// The English word for a round count, singular for exactly one.
fn round_word(count: u32) -> &'static str {
    if count == 1 {
        "round"
    } else {
        "rounds"
    }
}

/// The first [`MAX_SUMMARY_CHARS`] characters of `text`, never splitting a
/// character.
fn bound_summary(text: &str) -> String {
    text.chars().take(MAX_SUMMARY_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_single_with_one_image() {
        let controls = GenerationControls::default();
        assert_eq!(controls.mode(), GenerationMode::Single);
        assert_eq!(controls.quantity(), 1);
        assert_eq!(controls.per_round(), 1);
        assert_eq!(controls.rounds(), 1);
        assert_eq!(controls.total_images(), 1);
        assert_eq!(controls.summary(), "single: 1 image");

        let valid = controls.validate().expect("the default is valid");
        assert_eq!(valid.mode(), GenerationMode::Single);
        assert_eq!(valid.quantity(), 1);
        assert_eq!(valid.per_round(), 1);
        assert_eq!(valid.rounds(), 1);
        assert_eq!(valid.total(), 1);
    }

    #[test]
    fn switching_modes_derives_the_active_total() {
        let mut controls = GenerationControls::default();
        assert_eq!(controls.total_images(), 1);

        // In single the quantity is ignored.
        controls.set_quantity(4);
        assert_eq!(controls.total_images(), 1);

        controls.set_mode(GenerationMode::Batch);
        assert_eq!(controls.total_images(), 4);
        let batch = controls.validate().expect("a valid batch");
        assert_eq!((batch.quantity(), batch.per_round(), batch.rounds()), (4, 4, 1));

        controls.set_per_round(3);
        controls.set_rounds(2);
        controls.set_mode(GenerationMode::Rounds);
        assert_eq!(controls.total_images(), 6);
        let rounds = controls.validate().expect("a valid run of rounds");
        assert_eq!((rounds.quantity(), rounds.per_round(), rounds.rounds()), (6, 3, 2));

        controls.set_mode(GenerationMode::Single);
        assert_eq!(controls.total_images(), 1);
        let single = controls.validate().expect("a valid single");
        assert_eq!((single.quantity(), single.per_round(), single.rounds()), (1, 1, 1));
    }

    #[test]
    fn single_ignores_the_stored_numbers() {
        let mut controls = GenerationControls::default();
        controls.set_quantity(0);
        controls.set_per_round(0);
        controls.set_rounds(0);
        assert_eq!(controls.mode(), GenerationMode::Single);
        let zero = controls.validate().expect("single ignores zero");
        assert_eq!((zero.quantity(), zero.per_round(), zero.rounds()), (1, 1, 1));
        assert_eq!(controls.total_images(), 1);

        controls.set_quantity(u32::MAX);
        controls.set_per_round(u32::MAX);
        controls.set_rounds(u32::MAX);
        let huge = controls.validate().expect("single ignores huge too");
        assert_eq!((huge.quantity(), huge.per_round(), huge.rounds()), (1, 1, 1));
        assert_eq!(controls.total_images(), 1);
    }

    #[test]
    fn batch_uses_quantity_as_one_round() {
        let mut controls = GenerationControls::default();
        controls.set_mode(GenerationMode::Batch);
        controls.set_quantity(5);
        let valid = controls.validate().expect("a valid batch");
        assert_eq!(valid.mode(), GenerationMode::Batch);
        assert_eq!(valid.quantity(), 5);
        assert_eq!(valid.per_round(), 5);
        assert_eq!(valid.rounds(), 1);
        assert_eq!(valid.total(), 5);
        assert_eq!(controls.total_images(), 5);
    }

    #[test]
    fn rounds_use_rounds_and_per_round() {
        let mut controls = GenerationControls::default();
        controls.set_mode(GenerationMode::Rounds);
        controls.set_per_round(4);
        controls.set_rounds(3);
        let valid = controls.validate().expect("a valid run of rounds");
        assert_eq!(valid.mode(), GenerationMode::Rounds);
        assert_eq!((valid.quantity(), valid.per_round(), valid.rounds()), (12, 4, 3));
        assert_eq!(valid.total(), 12);
        assert_eq!(controls.total_images(), 12);

        // The stored quantity is ignored in rounds mode.
        controls.set_quantity(u32::MAX);
        assert_eq!(controls.total_images(), 12);
        assert!(controls.validate().is_ok());
    }

    #[test]
    fn zero_values_are_refused_per_mode() {
        let mut controls = GenerationControls::default();

        controls.set_mode(GenerationMode::Batch);
        controls.set_quantity(0);
        assert_eq!(controls.validate(), Err(ControlsError::ZeroQuantity));

        controls.set_mode(GenerationMode::Rounds);
        controls.set_per_round(0);
        assert_eq!(controls.validate(), Err(ControlsError::ZeroPerRound));

        controls.set_per_round(1);
        controls.set_rounds(0);
        assert_eq!(controls.validate(), Err(ControlsError::ZeroRounds));
    }

    #[test]
    fn over_limits_are_refused_per_mode() {
        let mut controls = GenerationControls::default();

        controls.set_mode(GenerationMode::Batch);
        controls.set_quantity(MAX_QUANTITY + 1);
        assert_eq!(controls.validate(), Err(ControlsError::QuantityTooLarge));
        controls.set_quantity(u32::MAX);
        assert_eq!(controls.validate(), Err(ControlsError::QuantityTooLarge));

        controls.set_mode(GenerationMode::Rounds);
        controls.set_rounds(MAX_ROUNDS + 1);
        controls.set_per_round(1);
        assert_eq!(controls.validate(), Err(ControlsError::RoundsTooLarge));
        controls.set_rounds(1);
        controls.set_per_round(MAX_PER_ROUND + 1);
        assert_eq!(controls.validate(), Err(ControlsError::PerRoundTooLarge));
    }

    #[test]
    fn at_bound_values_are_accepted() {
        let mut controls = GenerationControls::default();

        controls.set_mode(GenerationMode::Batch);
        controls.set_quantity(MAX_QUANTITY);
        let batch = controls.validate().expect("the batch bound is inclusive");
        assert_eq!(batch.quantity(), MAX_QUANTITY);
        assert_eq!(controls.total_images(), MAX_QUANTITY);

        controls.set_mode(GenerationMode::Rounds);
        controls.set_per_round(MAX_PER_ROUND);
        controls.set_rounds(MAX_ROUNDS);
        let rounds = controls.validate().expect("the rounds bound is inclusive");
        assert_eq!(rounds.per_round(), MAX_PER_ROUND);
        assert_eq!(rounds.rounds(), MAX_ROUNDS);
        assert_eq!(rounds.quantity(), MAX_TOTAL_IMAGES);
        assert_eq!(controls.total_images(), MAX_TOTAL_IMAGES);
        assert_eq!(MAX_TOTAL_IMAGES, MAX_ROUNDS * MAX_PER_ROUND);
    }

    #[test]
    fn total_images_saturates_and_stays_bounded() {
        let mut controls = GenerationControls::default();
        // Single is always one, whatever the stored numbers.
        controls.set_quantity(u32::MAX);
        assert_eq!(controls.total_images(), 1);

        // Batch clamps the raw quantity to MAX_QUANTITY.
        controls.set_mode(GenerationMode::Batch);
        assert_eq!(controls.total_images(), MAX_QUANTITY);
        controls.set_quantity(MAX_QUANTITY);
        assert_eq!(controls.total_images(), MAX_QUANTITY);

        // Rounds multiplies with saturation, then clamps to MAX_TOTAL_IMAGES.
        controls.set_mode(GenerationMode::Rounds);
        controls.set_per_round(u32::MAX);
        controls.set_rounds(u32::MAX);
        assert_eq!(controls.total_images(), MAX_TOTAL_IMAGES);

        controls.set_per_round(2);
        controls.set_rounds(u32::MAX / 2 + 1);
        assert_eq!(controls.total_images(), MAX_TOTAL_IMAGES);

        // A zero factor never underflows or panics.
        controls.set_per_round(0);
        controls.set_rounds(0);
        assert_eq!(controls.total_images(), 0);
    }

    #[test]
    fn summary_is_bounded_english() {
        let mut controls = GenerationControls::default();
        assert_eq!(controls.summary(), "single: 1 image");

        controls.set_mode(GenerationMode::Batch);
        controls.set_quantity(1);
        assert_eq!(controls.summary(), "batch: 1 image");
        controls.set_quantity(4);
        assert_eq!(controls.summary(), "batch: 4 images");

        controls.set_mode(GenerationMode::Rounds);
        controls.set_per_round(1);
        controls.set_rounds(1);
        assert_eq!(controls.summary(), "rounds: 1 round of 1 image (1 total)");
        controls.set_per_round(3);
        controls.set_rounds(2);
        assert_eq!(controls.summary(), "rounds: 2 rounds of 3 images (6 total)");

        // Extreme numbers stay within the character bound.
        controls.set_per_round(u32::MAX);
        controls.set_rounds(u32::MAX);
        let summary = controls.summary();
        assert!(!summary.is_empty());
        assert_eq!(
            summary.chars().count(),
            MAX_SUMMARY_CHARS,
            "the long summary is cut to the bound: {summary}"
        );
    }

    #[test]
    fn generation_mode_ids_are_unique_and_stable() {
        assert_eq!(GenerationMode::Single.id(), "single");
        assert_eq!(GenerationMode::Batch.id(), "batch");
        assert_eq!(GenerationMode::Rounds.id(), "rounds");

        for mode in GenerationMode::ALL {
            assert_eq!(GenerationMode::from_id(mode.id()), Some(mode));
        }
        assert_eq!(GenerationMode::from_id("nope"), None);
        assert_eq!(GenerationMode::from_id(""), None);

        let mut ids: Vec<&str> = GenerationMode::ALL.iter().map(|mode| mode.id()).collect();
        for id in &ids {
            assert!(!id.is_empty());
        }
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), GenerationMode::ALL.len(), "ids are unique: {ids:?}");
    }

    #[test]
    fn error_codes_are_unique_and_stable() {
        assert_eq!(ControlsError::ZeroQuantity.code(), "zero_quantity");
        assert_eq!(ControlsError::QuantityTooLarge.code(), "quantity_too_large");
        assert_eq!(ControlsError::ZeroPerRound.code(), "zero_per_round");
        assert_eq!(ControlsError::PerRoundTooLarge.code(), "per_round_too_large");
        assert_eq!(ControlsError::ZeroRounds.code(), "zero_rounds");
        assert_eq!(ControlsError::RoundsTooLarge.code(), "rounds_too_large");

        let errors = [
            ControlsError::ZeroQuantity,
            ControlsError::QuantityTooLarge,
            ControlsError::ZeroPerRound,
            ControlsError::PerRoundTooLarge,
            ControlsError::ZeroRounds,
            ControlsError::RoundsTooLarge,
        ];
        let mut codes: Vec<&str> = errors.iter().map(|error| error.code()).collect();
        for code in &codes {
            assert!(!code.is_empty());
        }
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), errors.len(), "codes are unique: {codes:?}");
    }

    #[test]
    fn error_display_and_error_trait() {
        let errors = [
            ControlsError::ZeroQuantity,
            ControlsError::QuantityTooLarge,
            ControlsError::ZeroPerRound,
            ControlsError::PerRoundTooLarge,
            ControlsError::ZeroRounds,
            ControlsError::RoundsTooLarge,
        ];
        for error in errors {
            assert!(!error.to_string().is_empty());
            let as_error: &dyn std::error::Error = &error;
            assert_eq!(as_error.to_string(), error.to_string());
        }
        assert_eq!(
            ControlsError::ZeroQuantity.to_string(),
            "the quantity must be at least one"
        );
        assert_eq!(
            ControlsError::QuantityTooLarge.to_string(),
            "the quantity is above the limit"
        );
        assert_eq!(
            ControlsError::ZeroPerRound.to_string(),
            "the images per round must be at least one"
        );
        assert_eq!(
            ControlsError::PerRoundTooLarge.to_string(),
            "the images per round is above the limit"
        );
        assert_eq!(
            ControlsError::ZeroRounds.to_string(),
            "the round count must be at least one"
        );
        assert_eq!(
            ControlsError::RoundsTooLarge.to_string(),
            "the round count is above the limit"
        );
    }

    #[test]
    fn extreme_values_never_panic() {
        let samples = [
            0u32,
            1,
            MAX_QUANTITY,
            MAX_PER_ROUND,
            MAX_ROUNDS,
            MAX_ROUNDS + 1,
            u32::MAX,
        ];
        for mode in GenerationMode::ALL {
            for sample in samples {
                let mut controls = GenerationControls::default();
                controls.set_mode(mode);
                controls.set_quantity(sample);
                controls.set_per_round(sample);
                controls.set_rounds(sample);
                let _ = controls.total_images();
                let _ = controls.validate();
                let summary = controls.summary();
                assert!(
                    summary.chars().count() <= MAX_SUMMARY_CHARS,
                    "summary stays bounded for {mode:?} at {sample}"
                );
            }
        }
    }
}
