//! Panel density levels and the spacing tokens each level derives (E57).
//!
//! A panel is laid out at one of three density levels: [`Density::Compact`],
//! [`Density::Standard`] and [`Density::Comfortable`]. Every level derives a
//! fixed set of spacing tokens ([`DensityTokens`]) from the base (standard)
//! values multiplied by a per-level multiplier, so a caller never has to
//! know the numbers: it asks for the tokens of the active level.
//!
//! The module is pure logic and self-contained: no interface, no file
//! system, no environment, no clock, no threads and no network, so it
//! compiles and runs the same in the browser build. [`DensitySettings`]
//! holds the active level plus a small bounded customisation layer (a row
//! height and a font scale override) and offers a versioned, strict
//! export and import used for persistence. A refused value is never
//! stored, and a refused import leaves the settings exactly as they were.
//!
//! Invariant: applying tokens never yields a non-finite or zero value.
//! [`Density::apply`] and [`DensitySettings::apply`] refuse a base that is
//! not finite and positive, and clamp the scaled result into the public
//! row height bounds, so the returned number is always finite and at least
//! [`MIN_ROW_HEIGHT`].
//!
//! See `docs/fangcun/e57-panel-density.md`.

#![allow(dead_code)]

use std::fmt;

use serde_json::Value;

/// The only export format version this build writes and reads.
pub const DENSITY_VERSION: u64 = 1;

/// Longest document [`DensitySettings::import_json`] accepts, in bytes.
pub const MAX_EXPORT_BYTES: usize = 1024;

/// Deepest nesting [`DensitySettings::import_json`] accepts. The format is
/// flat, so anything deeper is refused before it is parsed, which keeps a
/// hostile document from driving the JSON reader into deep recursion.
pub const MAX_NESTING_DEPTH: usize = 8;

/// Base row height (the standard level), in interface points.
pub const BASE_ROW_HEIGHT: f64 = 24.0;
/// Base space between two controls of a row, in interface points.
pub const BASE_CONTROL_SPACING: f64 = 6.0;
/// Base padding inside a panel, in interface points.
pub const BASE_PADDING: f64 = 8.0;
/// Base font scale (the standard level), a factor.
pub const BASE_FONT_SCALE: f64 = 1.0;

/// Row height multiplier of the compact level.
pub const COMPACT_ROW_MULTIPLIER: f64 = 0.75;
/// Control spacing multiplier of the compact level.
pub const COMPACT_CONTROL_MULTIPLIER: f64 = 0.5;
/// Padding multiplier of the compact level.
pub const COMPACT_PADDING_MULTIPLIER: f64 = 0.75;
/// Font scale multiplier of the compact level.
pub const COMPACT_FONT_MULTIPLIER: f64 = 0.9;

/// Row height multiplier of the standard level.
pub const STANDARD_ROW_MULTIPLIER: f64 = 1.0;
/// Control spacing multiplier of the standard level.
pub const STANDARD_CONTROL_MULTIPLIER: f64 = 1.0;
/// Padding multiplier of the standard level.
pub const STANDARD_PADDING_MULTIPLIER: f64 = 1.0;
/// Font scale multiplier of the standard level.
pub const STANDARD_FONT_MULTIPLIER: f64 = 1.0;

/// Row height multiplier of the comfortable level.
pub const COMFORTABLE_ROW_MULTIPLIER: f64 = 1.25;
/// Control spacing multiplier of the comfortable level.
pub const COMFORTABLE_CONTROL_MULTIPLIER: f64 = 1.5;
/// Padding multiplier of the comfortable level.
pub const COMFORTABLE_PADDING_MULTIPLIER: f64 = 1.25;
/// Font scale multiplier of the comfortable level.
pub const COMFORTABLE_FONT_MULTIPLIER: f64 = 1.15;

/// Smallest row height a customisation may ask for, in interface points.
pub const MIN_ROW_HEIGHT: f64 = 12.0;
/// Largest row height a customisation may ask for, in interface points.
pub const MAX_ROW_HEIGHT: f64 = 48.0;
/// Smallest font scale a customisation may ask for, a factor.
pub const MIN_FONT_SCALE: f64 = 0.75;
/// Largest font scale a customisation may ask for, a factor.
pub const MAX_FONT_SCALE: f64 = 2.0;

/// The fields a version 1 document may carry; anything else is unknown.
const ALLOWED_FIELDS: [&str; 4] = ["version", "density", "row_height", "font_scale"];

/// A panel density level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case", from = "serde_json::Value")]
pub enum Density {
    /// Tighter rows, smaller controls and text.
    Compact,
    /// The level TraceDraw comes with.
    #[default]
    Standard,
    /// Looser rows, larger controls and text.
    Comfortable,
}

// A bad preference must not discard the rest of the user's settings.
// The separate, versioned DensitySettings importer remains strict.
impl From<Value> for Density {
    fn from(value: Value) -> Self {
        value.as_str().and_then(Self::parse).unwrap_or_default()
    }
}

impl Density {
    /// Every level, from the tightest to the loosest.
    pub const ALL: [Density; 3] = [Density::Compact, Density::Standard, Density::Comfortable];

    /// The stable snake_case name of the level, as written in a document.
    pub fn id(self) -> &'static str {
        match self {
            Density::Compact => "compact",
            Density::Standard => "standard",
            Density::Comfortable => "comfortable",
        }
    }

    /// The level with this name, `None` when the name is not one of them.
    /// The comparison is exact: no trimming, no case folding.
    pub fn parse(text: &str) -> Option<Density> {
        match text {
            "compact" => Some(Density::Compact),
            "standard" => Some(Density::Standard),
            "comfortable" => Some(Density::Comfortable),
            _ => None,
        }
    }

    /// The multiplier the level applies to [`BASE_ROW_HEIGHT`].
    pub fn row_multiplier(self) -> f64 {
        match self {
            Density::Compact => COMPACT_ROW_MULTIPLIER,
            Density::Standard => STANDARD_ROW_MULTIPLIER,
            Density::Comfortable => COMFORTABLE_ROW_MULTIPLIER,
        }
    }

    /// The multiplier the level applies to [`BASE_CONTROL_SPACING`].
    pub fn control_multiplier(self) -> f64 {
        match self {
            Density::Compact => COMPACT_CONTROL_MULTIPLIER,
            Density::Standard => STANDARD_CONTROL_MULTIPLIER,
            Density::Comfortable => COMFORTABLE_CONTROL_MULTIPLIER,
        }
    }

    /// The multiplier the level applies to [`BASE_PADDING`].
    pub fn padding_multiplier(self) -> f64 {
        match self {
            Density::Compact => COMPACT_PADDING_MULTIPLIER,
            Density::Standard => STANDARD_PADDING_MULTIPLIER,
            Density::Comfortable => COMFORTABLE_PADDING_MULTIPLIER,
        }
    }

    /// The multiplier the level applies to [`BASE_FONT_SCALE`].
    pub fn font_multiplier(self) -> f64 {
        match self {
            Density::Compact => COMPACT_FONT_MULTIPLIER,
            Density::Standard => STANDARD_FONT_MULTIPLIER,
            Density::Comfortable => COMFORTABLE_FONT_MULTIPLIER,
        }
    }

    /// The canonical token table of the level. Every value is finite and
    /// greater than zero.
    pub fn tokens(self) -> DensityTokens {
        DensityTokens {
            row_height: BASE_ROW_HEIGHT * self.row_multiplier(),
            control_spacing: BASE_CONTROL_SPACING * self.control_multiplier(),
            padding: BASE_PADDING * self.padding_multiplier(),
            font_scale: BASE_FONT_SCALE * self.font_multiplier(),
        }
    }

    /// Scale the spacing `base` by the level's row multiplier and clamp
    /// the result into [`MIN_ROW_HEIGHT`] and [`MAX_ROW_HEIGHT`].
    ///
    /// The returned number is always finite and at least
    /// [`MIN_ROW_HEIGHT`]: a base that is not finite or not greater than
    /// zero is refused, and a product that leaves the range of `f64` is
    /// taken as the largest allowed row height. Applying tokens must
    /// never produce a non-finite or zero value.
    pub fn apply(self, base: f64) -> Result<f64, DensityError> {
        check_finite_positive(base)?;
        Ok(clamp_row_height(base * self.row_multiplier()))
    }
}

/// The spacing tokens one density level derives.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DensityTokens {
    /// Height of one panel row, in interface points.
    pub row_height: f64,
    /// Space between two controls of a row, in interface points.
    pub control_spacing: f64,
    /// Padding inside a panel, in interface points.
    pub padding: f64,
    /// Factor the interface font size is multiplied by.
    pub font_scale: f64,
}

impl DensityTokens {
    /// Whether every token is finite and greater than zero.
    pub fn is_usable(&self) -> bool {
        self.row_height.is_finite()
            && self.row_height > 0.0
            && self.control_spacing.is_finite()
            && self.control_spacing > 0.0
            && self.padding.is_finite()
            && self.padding > 0.0
            && self.font_scale.is_finite()
            && self.font_scale > 0.0
    }
}

/// Why a density value or document was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DensityError {
    /// A value was NaN or infinite.
    NonFiniteValue,
    /// A value was zero or negative.
    NonPositiveValue,
    /// A value was outside its public bounds.
    ValueOutOfRange,
    /// The document is not valid JSON text.
    MalformedDocument,
    /// The document is longer than [`MAX_EXPORT_BYTES`].
    DocumentTooLarge,
    /// The document nests deeper than [`MAX_NESTING_DEPTH`].
    DocumentTooDeep,
    /// The document's top level is not a JSON object.
    NotAnObject,
    /// The document carries a field version 1 does not know.
    UnknownField,
    /// The document lacks a field version 1 requires.
    MissingField,
    /// A field of the document has the wrong JSON type.
    WrongType,
    /// The document's version is not the one this build reads.
    UnsupportedVersion,
    /// The document names a density level that does not exist.
    UnknownDensity,
}

impl DensityError {
    /// Every error, for callers that check the set of codes.
    pub const ALL: [DensityError; 12] = [
        DensityError::NonFiniteValue,
        DensityError::NonPositiveValue,
        DensityError::ValueOutOfRange,
        DensityError::MalformedDocument,
        DensityError::DocumentTooLarge,
        DensityError::DocumentTooDeep,
        DensityError::NotAnObject,
        DensityError::UnknownField,
        DensityError::MissingField,
        DensityError::WrongType,
        DensityError::UnsupportedVersion,
        DensityError::UnknownDensity,
    ];

    /// The stable snake_case code of the error.
    pub fn code(self) -> &'static str {
        match self {
            DensityError::NonFiniteValue => "non_finite_value",
            DensityError::NonPositiveValue => "non_positive_value",
            DensityError::ValueOutOfRange => "value_out_of_range",
            DensityError::MalformedDocument => "malformed_document",
            DensityError::DocumentTooLarge => "document_too_large",
            DensityError::DocumentTooDeep => "document_too_deep",
            DensityError::NotAnObject => "not_an_object",
            DensityError::UnknownField => "unknown_field",
            DensityError::MissingField => "missing_field",
            DensityError::WrongType => "wrong_type",
            DensityError::UnsupportedVersion => "unsupported_version",
            DensityError::UnknownDensity => "unknown_density",
        }
    }
}

impl fmt::Display for DensityError {
    /// A fixed English sentence. It never repeats the refused input, so a
    /// long or hostile document cannot reach a message.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            DensityError::NonFiniteValue => "the panel density value is not a finite number",
            DensityError::NonPositiveValue => {
                "the panel density value must be greater than zero"
            }
            DensityError::ValueOutOfRange => {
                "the panel density value is outside the allowed bounds"
            }
            DensityError::MalformedDocument => "the panel density document is not valid JSON",
            DensityError::DocumentTooLarge => {
                "the panel density document is larger than the allowed size"
            }
            DensityError::DocumentTooDeep => "the panel density document is nested too deeply",
            DensityError::NotAnObject => "the panel density document is not a JSON object",
            DensityError::UnknownField => "the panel density document carries an unknown field",
            DensityError::MissingField => {
                "the panel density document is missing a required field"
            }
            DensityError::WrongType => "a field of the panel density document has the wrong type",
            DensityError::UnsupportedVersion => {
                "the panel density document version is not supported"
            }
            DensityError::UnknownDensity => {
                "the panel density document names an unknown density level"
            }
        };
        f.write_str(text)
    }
}

impl std::error::Error for DensityError {}

/// The active density level with its bounded customisation layer.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DensitySettings {
    density: Density,
    row_height_override: Option<f64>,
    font_scale_override: Option<f64>,
}

impl DensitySettings {
    /// The settings TraceDraw comes with: the standard level and no
    /// customisation.
    pub fn new() -> Self {
        DensitySettings {
            density: Density::default(),
            row_height_override: None,
            font_scale_override: None,
        }
    }

    /// The settings at `density`, with no customisation.
    pub fn with_density(density: Density) -> Self {
        DensitySettings {
            density,
            row_height_override: None,
            font_scale_override: None,
        }
    }

    /// The active level.
    pub fn density(&self) -> Density {
        self.density
    }

    /// Change the active level. Nothing else of the settings changes: the
    /// row height and font scale overrides stay as they are.
    pub fn set_density(&mut self, density: Density) {
        self.density = density;
    }

    /// The custom row height, `None` when the level's own is used.
    pub fn custom_row_height(&self) -> Option<f64> {
        self.row_height_override
    }

    /// The custom font scale, `None` when the level's own is used.
    pub fn custom_font_scale(&self) -> Option<f64> {
        self.font_scale_override
    }

    /// Ask for the row height `value` instead of the level's own. A value
    /// that is not finite, not greater than zero or outside
    /// [`MIN_ROW_HEIGHT`] and [`MAX_ROW_HEIGHT`] is refused and the
    /// settings stay as they were.
    pub fn set_row_height(&mut self, value: f64) -> Result<(), DensityError> {
        check_row_height(value)?;
        self.row_height_override = Some(value);
        Ok(())
    }

    /// Ask for the font scale `value` instead of the level's own. A value
    /// that is not finite, not greater than zero or outside
    /// [`MIN_FONT_SCALE`] and [`MAX_FONT_SCALE`] is refused and the
    /// settings stay as they were.
    pub fn set_font_scale(&mut self, value: f64) -> Result<(), DensityError> {
        check_font_scale(value)?;
        self.font_scale_override = Some(value);
        Ok(())
    }

    /// Go back to the level's own row height.
    pub fn clear_row_height(&mut self) {
        self.row_height_override = None;
    }

    /// Go back to the level's own font scale.
    pub fn clear_font_scale(&mut self) {
        self.font_scale_override = None;
    }

    /// The tokens of the active level with the customisation applied. The
    /// overrides were checked when they were stored, so every value is
    /// finite and greater than zero.
    pub fn tokens(&self) -> DensityTokens {
        let mut tokens = self.density.tokens();
        if let Some(row_height) = self.row_height_override {
            tokens.row_height = row_height;
        }
        if let Some(font_scale) = self.font_scale_override {
            tokens.font_scale = font_scale;
        }
        tokens
    }

    /// Scale the spacing `base` by the active level's row multiplier and
    /// clamp the result into [`MIN_ROW_HEIGHT`] and [`MAX_ROW_HEIGHT`].
    /// See [`Density::apply`].
    pub fn apply(&self, base: f64) -> Result<f64, DensityError> {
        self.density.apply(base)
    }

    /// Check the stored customisation. A value that is not finite, not
    /// greater than zero or outside its bounds is refused.
    pub fn validate(&self) -> Result<(), DensityError> {
        if let Some(row_height) = self.row_height_override {
            check_row_height(row_height)?;
        }
        if let Some(font_scale) = self.font_scale_override {
            check_font_scale(font_scale)?;
        }
        Ok(())
    }

    /// The version 1 document of the settings:
    /// `{"version":1,"density":"standard","row_height":null,"font_scale":null}`.
    ///
    /// The four fields are always written, in this order, and the two
    /// customisation fields are `null` when the level's own value is used.
    /// Every number written is one this module accepted, so the text is
    /// always shorter than [`MAX_EXPORT_BYTES`].
    pub fn export_json(&self) -> String {
        let row_height = match self.row_height_override {
            Some(value) => number_text(value),
            None => String::from("null"),
        };
        let font_scale = match self.font_scale_override {
            Some(value) => number_text(value),
            None => String::from("null"),
        };
        format!(
            "{{\"version\":{},\"density\":\"{}\",\"row_height\":{},\"font_scale\":{}}}",
            DENSITY_VERSION,
            self.density.id(),
            row_height,
            font_scale
        )
    }

    /// Read a version 1 document written by [`DensitySettings::export_json`].
    ///
    /// The reading is strict: a document longer than
    /// [`MAX_EXPORT_BYTES`], nested deeper than [`MAX_NESTING_DEPTH`], not
    /// valid JSON, not an object, carrying an unknown field, lacking a
    /// field, with a field of the wrong type, with another version, with
    /// an unknown density name or with a value outside its bounds is
    /// refused. Nothing is taken from a refused document: the settings
    /// keep the level and the customisation they had.
    pub fn import_json(&mut self, text: &str) -> Result<(), DensityError> {
        if text.len() > MAX_EXPORT_BYTES {
            return Err(DensityError::DocumentTooLarge);
        }
        if nesting_depth(text) > MAX_NESTING_DEPTH {
            return Err(DensityError::DocumentTooDeep);
        }
        let value: Value =
            serde_json::from_str(text).map_err(|_| DensityError::MalformedDocument)?;
        let object = value.as_object().ok_or(DensityError::NotAnObject)?;
        for key in object.keys() {
            if !ALLOWED_FIELDS.contains(&key.as_str()) {
                return Err(DensityError::UnknownField);
            }
        }
        let version_field = object.get("version").ok_or(DensityError::MissingField)?;
        if !version_field.is_number() {
            return Err(DensityError::WrongType);
        }
        let version = version_field
            .as_u64()
            .ok_or(DensityError::UnsupportedVersion)?;
        if version != DENSITY_VERSION {
            return Err(DensityError::UnsupportedVersion);
        }
        let density_field = object.get("density").ok_or(DensityError::MissingField)?;
        let density_id = density_field.as_str().ok_or(DensityError::WrongType)?;
        let density = Density::parse(density_id).ok_or(DensityError::UnknownDensity)?;
        let row_field = object.get("row_height").ok_or(DensityError::MissingField)?;
        let row_override = optional_number(row_field)?;
        let font_field = object.get("font_scale").ok_or(DensityError::MissingField)?;
        let font_override = optional_number(font_field)?;

        // Everything was read and checked; only now is anything stored, so
        // a refused document leaves the settings as they were.
        let mut candidate = DensitySettings::with_density(density);
        if let Some(row_height) = row_override {
            candidate.set_row_height(row_height)?;
        }
        if let Some(font_scale) = font_override {
            candidate.set_font_scale(font_scale)?;
        }
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }
}

/// Refuse a value that is not a finite number greater than zero.
fn check_finite_positive(value: f64) -> Result<(), DensityError> {
    if !value.is_finite() {
        return Err(DensityError::NonFiniteValue);
    }
    if value <= 0.0 {
        return Err(DensityError::NonPositiveValue);
    }
    Ok(())
}

/// Refuse a row height outside its public bounds.
fn check_row_height(value: f64) -> Result<(), DensityError> {
    check_finite_positive(value)?;
    if value < MIN_ROW_HEIGHT || value > MAX_ROW_HEIGHT {
        return Err(DensityError::ValueOutOfRange);
    }
    Ok(())
}

/// Refuse a font scale outside its public bounds.
fn check_font_scale(value: f64) -> Result<(), DensityError> {
    check_finite_positive(value)?;
    if value < MIN_FONT_SCALE || value > MAX_FONT_SCALE {
        return Err(DensityError::ValueOutOfRange);
    }
    Ok(())
}

/// Bring a scaled spacing into the row height bounds. A product that left
/// the range of `f64` counts as the largest allowed row height, so the
/// result is always finite and at least [`MIN_ROW_HEIGHT`].
fn clamp_row_height(value: f64) -> f64 {
    if !value.is_finite() {
        return MAX_ROW_HEIGHT;
    }
    if value < MIN_ROW_HEIGHT {
        return MIN_ROW_HEIGHT;
    }
    if value > MAX_ROW_HEIGHT {
        return MAX_ROW_HEIGHT;
    }
    value
}

/// The number of a field of a document: `null` becomes `None`, a number
/// becomes `Some`, anything else is a type error.
fn optional_number(field: &Value) -> Result<Option<f64>, DensityError> {
    if field.is_null() {
        return Ok(None);
    }
    if !field.is_number() {
        return Err(DensityError::WrongType);
    }
    let number = field.as_f64().ok_or(DensityError::WrongType)?;
    if !number.is_finite() {
        return Err(DensityError::NonFiniteValue);
    }
    Ok(Some(number))
}

/// The text of a number in a document. Rust writes a finite `f64` in
/// plain decimal notation, never in exponent form, and the shortest form
/// that reads back as the same number.
fn number_text(value: f64) -> String {
    value.to_string()
}

/// The deepest nesting of the JSON text, counting the brackets outside
/// strings. Used to refuse a document before it is parsed.
fn nesting_depth(text: &str) -> usize {
    let mut depth = 0usize;
    let mut deepest = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for byte in text.bytes() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'[' | b'{' => {
                depth += 1;
                if depth > deepest {
                    deepest = depth;
                }
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    deepest
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two numbers that must be the same up to rounding.
    fn near(left: f64, right: f64) -> bool {
        (left - right).abs() < 1e-9
    }

    /// A version 1 document with the given raw field texts.
    fn doc(version: &str, density: &str, row_height: &str, font_scale: &str) -> String {
        format!(
            "{{\"version\":{version},\"density\":\"{density}\",\"row_height\":{row_height},\"font_scale\":{font_scale}}}"
        )
    }

    #[test]
    fn the_default_density_is_standard() {
        assert_eq!(Density::default(), Density::Standard);
        let settings = DensitySettings::new();
        assert_eq!(settings.density(), Density::Standard);
        assert_eq!(settings.custom_row_height(), None);
        assert_eq!(settings.custom_font_scale(), None);
        assert_eq!(settings, DensitySettings::default());
        assert_eq!(settings.validate(), Ok(()));
    }

    #[test]
    fn all_lists_the_levels_in_order_and_the_ids_round_trip() {
        assert_eq!(
            Density::ALL,
            [Density::Compact, Density::Standard, Density::Comfortable]
        );
        assert_eq!(Density::ALL.len(), 3);
        for level in Density::ALL {
            let id = level.id();
            assert!(!id.is_empty());
            assert!(id.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
            assert_eq!(Density::parse(id), Some(level));
        }
        assert_eq!(Density::Compact.id(), "compact");
        assert_eq!(Density::Standard.id(), "standard");
        assert_eq!(Density::Comfortable.id(), "comfortable");
    }

    #[test]
    fn an_unknown_density_id_is_refused() {
        assert_eq!(Density::parse("roomy"), None);
        assert_eq!(Density::parse(""), None);
        assert_eq!(Density::parse("Standard"), None);
        assert_eq!(Density::parse(" standard"), None);
        assert_eq!(Density::parse("standard "), None);
        let mut settings = DensitySettings::new();
        let text = doc("1", "roomy", "null", "null");
        assert_eq!(
            settings.import_json(&text),
            Err(DensityError::UnknownDensity)
        );
        assert_eq!(settings.density(), Density::Standard);
    }

    #[test]
    fn every_level_has_finite_positive_tokens() {
        for level in Density::ALL {
            let tokens = level.tokens();
            assert!(tokens.is_usable(), "{level:?} tokens are not usable");
            assert!(tokens.row_height.is_finite() && tokens.row_height > 0.0);
            assert!(tokens.control_spacing.is_finite() && tokens.control_spacing > 0.0);
            assert!(tokens.padding.is_finite() && tokens.padding > 0.0);
            assert!(tokens.font_scale.is_finite() && tokens.font_scale > 0.0);
            // The canonical table stays inside the public bounds.
            assert!(tokens.row_height >= MIN_ROW_HEIGHT && tokens.row_height <= MAX_ROW_HEIGHT);
            assert!(tokens.font_scale >= MIN_FONT_SCALE && tokens.font_scale <= MAX_FONT_SCALE);
        }
    }

    #[test]
    fn compact_is_tighter_and_comfortable_is_looser_for_every_token() {
        let compact = Density::Compact.tokens();
        let standard = Density::Standard.tokens();
        let comfortable = Density::Comfortable.tokens();
        assert!(compact.row_height < standard.row_height);
        assert!(standard.row_height < comfortable.row_height);
        assert!(compact.control_spacing < standard.control_spacing);
        assert!(standard.control_spacing < comfortable.control_spacing);
        assert!(compact.padding < standard.padding);
        assert!(standard.padding < comfortable.padding);
        assert!(compact.font_scale < standard.font_scale);
        assert!(standard.font_scale < comfortable.font_scale);
    }

    #[test]
    fn the_proportions_match_the_documented_multipliers() {
        for level in Density::ALL {
            let tokens = level.tokens();
            assert!(near(
                tokens.row_height / BASE_ROW_HEIGHT,
                level.row_multiplier()
            ));
            assert!(near(
                tokens.control_spacing / BASE_CONTROL_SPACING,
                level.control_multiplier()
            ));
            assert!(near(
                tokens.padding / BASE_PADDING,
                level.padding_multiplier()
            ));
            assert!(near(
                tokens.font_scale / BASE_FONT_SCALE,
                level.font_multiplier()
            ));
        }
        assert!(near(
            Density::Compact.tokens().row_height,
            BASE_ROW_HEIGHT * COMPACT_ROW_MULTIPLIER
        ));
        assert!(near(
            Density::Comfortable.tokens().row_height,
            BASE_ROW_HEIGHT * COMFORTABLE_ROW_MULTIPLIER
        ));
        assert!(near(
            Density::Standard.tokens().control_spacing,
            BASE_CONTROL_SPACING
        ));
        // The standard level is the base table itself.
        let standard = Density::Standard.tokens();
        assert!(near(standard.row_height, BASE_ROW_HEIGHT));
        assert!(near(standard.padding, BASE_PADDING));
        assert!(near(standard.font_scale, BASE_FONT_SCALE));
    }

    #[test]
    fn set_density_changes_only_the_density() {
        let mut settings = DensitySettings::new();
        assert_eq!(settings.set_row_height(30.0), Ok(()));
        assert_eq!(settings.set_font_scale(1.2), Ok(()));
        let before = settings.tokens();
        settings.set_density(Density::Compact);
        assert_eq!(settings.density(), Density::Compact);
        assert_eq!(settings.custom_row_height(), Some(30.0));
        assert_eq!(settings.custom_font_scale(), Some(1.2));
        // The overrides stay, the other tokens follow the new level.
        let after = settings.tokens();
        assert!(near(after.row_height, before.row_height));
        assert!(near(after.font_scale, before.font_scale));
        assert!(near(
            after.control_spacing,
            Density::Compact.tokens().control_spacing
        ));
        settings.set_density(Density::Comfortable);
        assert_eq!(settings.density(), Density::Comfortable);
        assert_eq!(settings.custom_row_height(), Some(30.0));
        assert_eq!(settings.custom_font_scale(), Some(1.2));
    }

    #[test]
    fn custom_values_outside_the_bounds_are_refused_and_never_stored() {
        let mut settings = DensitySettings::new();
        assert_eq!(settings.set_row_height(f64::NAN), Err(DensityError::NonFiniteValue));
        assert_eq!(
            settings.set_row_height(f64::INFINITY),
            Err(DensityError::NonFiniteValue)
        );
        assert_eq!(
            settings.set_row_height(f64::NEG_INFINITY),
            Err(DensityError::NonFiniteValue)
        );
        assert_eq!(settings.set_row_height(0.0), Err(DensityError::NonPositiveValue));
        assert_eq!(settings.set_row_height(-1.0), Err(DensityError::NonPositiveValue));
        assert_eq!(
            settings.set_row_height(MIN_ROW_HEIGHT - 0.5),
            Err(DensityError::ValueOutOfRange)
        );
        assert_eq!(
            settings.set_row_height(MAX_ROW_HEIGHT + 0.5),
            Err(DensityError::ValueOutOfRange)
        );
        assert_eq!(settings.set_font_scale(f64::NAN), Err(DensityError::NonFiniteValue));
        assert_eq!(
            settings.set_font_scale(f64::INFINITY),
            Err(DensityError::NonFiniteValue)
        );
        assert_eq!(settings.set_font_scale(0.0), Err(DensityError::NonPositiveValue));
        assert_eq!(settings.set_font_scale(-2.0), Err(DensityError::NonPositiveValue));
        assert_eq!(
            settings.set_font_scale(MIN_FONT_SCALE - 0.01),
            Err(DensityError::ValueOutOfRange)
        );
        assert_eq!(
            settings.set_font_scale(MAX_FONT_SCALE + 0.01),
            Err(DensityError::ValueOutOfRange)
        );
        // Nothing of the refused values was stored.
        assert_eq!(settings.custom_row_height(), None);
        assert_eq!(settings.custom_font_scale(), None);
        assert_eq!(settings, DensitySettings::new());
        assert_eq!(settings.validate(), Ok(()));
        // The bounds themselves are accepted.
        assert_eq!(settings.set_row_height(MIN_ROW_HEIGHT), Ok(()));
        assert_eq!(settings.set_row_height(MAX_ROW_HEIGHT), Ok(()));
        assert_eq!(settings.set_font_scale(MIN_FONT_SCALE), Ok(()));
        assert_eq!(settings.set_font_scale(MAX_FONT_SCALE), Ok(()));
        assert_eq!(settings.validate(), Ok(()));
        // A value that was stored is kept when a later one is refused.
        assert!(settings.set_row_height(-4.0).is_err());
        assert_eq!(settings.custom_row_height(), Some(MAX_ROW_HEIGHT));
        settings.clear_row_height();
        settings.clear_font_scale();
        assert_eq!(settings, DensitySettings::new());
    }

    #[test]
    fn apply_clamps_and_never_returns_a_non_finite_value() {
        let settings = DensitySettings::with_density(Density::Comfortable);
        // A base inside the bounds is scaled by the level.
        let scaled = settings.apply(24.0);
        assert!(scaled.is_ok());
        let value = match scaled {
            Ok(v) => v,
            Err(e) => panic!("apply refused a good base: {e}"),
        };
        assert!(near(value, 24.0 * COMFORTABLE_ROW_MULTIPLIER));
        assert!(value.is_finite() && value > 0.0);
        // A base below the bounds is lifted, one above is cut down.
        for level in Density::ALL {
            for base in [0.001, 1.0, 12.0, 24.0, 1_000.0, f64::MAX] {
                let result = level.apply(base);
                assert!(result.is_ok(), "{level:?} refused {base}");
                let number = match result {
                    Ok(v) => v,
                    Err(e) => panic!("apply refused {base}: {e}"),
                };
                assert!(number.is_finite(), "{level:?} gave a non-finite value");
                assert!(number >= MIN_ROW_HEIGHT, "{level:?} gave a value below the bound");
                assert!(number <= MAX_ROW_HEIGHT, "{level:?} gave a value above the bound");
            }
        }
        // A base that is not finite and positive is refused, never applied.
        assert_eq!(settings.apply(f64::NAN), Err(DensityError::NonFiniteValue));
        assert_eq!(
            settings.apply(f64::INFINITY),
            Err(DensityError::NonFiniteValue)
        );
        assert_eq!(
            settings.apply(f64::NEG_INFINITY),
            Err(DensityError::NonFiniteValue)
        );
        assert_eq!(settings.apply(0.0), Err(DensityError::NonPositiveValue));
        assert_eq!(settings.apply(-8.0), Err(DensityError::NonPositiveValue));
        assert_eq!(
            settings.apply(f64::MIN_POSITIVE),
            Ok(MIN_ROW_HEIGHT)
        );
    }

    #[test]
    fn export_and_import_round_trip_keeps_the_level_and_the_overrides() {
        for level in Density::ALL {
            let settings = DensitySettings::with_density(level);
            let text = settings.export_json();
            assert!(text.len() <= MAX_EXPORT_BYTES);
            let mut read_back = DensitySettings::new();
            assert_eq!(read_back.import_json(&text), Ok(()));
            assert_eq!(read_back, settings);
            assert_eq!(read_back.density(), level);
            assert!(read_back.tokens().is_usable());
        }
        let mut settings = DensitySettings::with_density(Density::Compact);
        assert_eq!(settings.set_row_height(27.5), Ok(()));
        assert_eq!(settings.set_font_scale(0.85), Ok(()));
        let text = settings.export_json();
        assert!(text.len() <= MAX_EXPORT_BYTES);
        let mut read_back = DensitySettings::new();
        assert_eq!(read_back.import_json(&text), Ok(()));
        assert_eq!(read_back, settings);
        assert_eq!(read_back.density(), Density::Compact);
        assert_eq!(read_back.custom_row_height(), Some(27.5));
        assert_eq!(read_back.custom_font_scale(), Some(0.85));
        // The default document is the one the format documents.
        assert_eq!(
            DensitySettings::new().export_json(),
            "{\"version\":1,\"density\":\"standard\",\"row_height\":null,\"font_scale\":null}"
        );
        // Exporting twice gives the same text.
        assert_eq!(settings.export_json(), text);
    }

    #[test]
    fn a_strict_import_refuses_and_leaves_the_settings_untouched() {
        let mut settings = DensitySettings::with_density(Density::Compact);
        assert_eq!(settings.set_row_height(30.0), Ok(()));
        assert_eq!(settings.set_font_scale(1.1), Ok(()));
        let before = settings.clone();

        let unknown_field = format!(
            "{{\"version\":1,\"density\":\"comfortable\",\"row_height\":null,\"font_scale\":null,\"extra\":1}}"
        );
        assert_eq!(
            settings.import_json(&unknown_field),
            Err(DensityError::UnknownField)
        );
        assert_eq!(settings, before);

        let wrong_version = doc("2", "comfortable", "null", "null");
        assert_eq!(
            settings.import_json(&wrong_version),
            Err(DensityError::UnsupportedVersion)
        );
        assert_eq!(settings, before);

        let float_version = doc("1.5", "comfortable", "null", "null");
        assert_eq!(
            settings.import_json(&float_version),
            Err(DensityError::UnsupportedVersion)
        );
        assert_eq!(settings, before);

        let wrong_type = doc("\"1\"", "comfortable", "null", "null");
        assert_eq!(
            settings.import_json(&wrong_type),
            Err(DensityError::WrongType)
        );
        assert_eq!(settings, before);

        let density_type =
            "{\"version\":1,\"density\":3,\"row_height\":null,\"font_scale\":null}";
        assert_eq!(
            settings.import_json(density_type),
            Err(DensityError::WrongType)
        );
        assert_eq!(settings, before);

        let row_type = doc("1", "comfortable", "\"30\"", "null");
        assert_eq!(settings.import_json(&row_type), Err(DensityError::WrongType));
        assert_eq!(settings, before);

        let missing_field = "{\"version\":1,\"density\":\"comfortable\",\"row_height\":null}";
        assert_eq!(
            settings.import_json(missing_field),
            Err(DensityError::MissingField)
        );
        assert_eq!(settings, before);

        let unknown_density = doc("1", "roomy", "null", "null");
        assert_eq!(
            settings.import_json(&unknown_density),
            Err(DensityError::UnknownDensity)
        );
        assert_eq!(settings, before);

        let out_of_range = doc("1", "comfortable", "1000", "null");
        assert_eq!(
            settings.import_json(&out_of_range),
            Err(DensityError::ValueOutOfRange)
        );
        assert_eq!(settings, before);

        let negative = doc("1", "comfortable", "null", "-1");
        assert_eq!(
            settings.import_json(&negative),
            Err(DensityError::NonPositiveValue)
        );
        assert_eq!(settings, before);

        let not_an_object = "[1,2,3]";
        assert_eq!(
            settings.import_json(not_an_object),
            Err(DensityError::NotAnObject)
        );
        assert_eq!(settings, before);

        let malformed = "{\"version\":1,";
        assert_eq!(
            settings.import_json(malformed),
            Err(DensityError::MalformedDocument)
        );
        assert_eq!(settings, before);

        let oversized = " ".repeat(MAX_EXPORT_BYTES + 1);
        assert_eq!(
            settings.import_json(&oversized),
            Err(DensityError::DocumentTooLarge)
        );
        assert_eq!(settings, before);

        let too_deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
        assert_eq!(
            settings.import_json(&too_deep),
            Err(DensityError::DocumentTooDeep)
        );
        assert_eq!(settings, before);

        // A good document still reads after all those refusals.
        let good = doc("1", "comfortable", "null", "null");
        assert_eq!(settings.import_json(&good), Ok(()));
        assert_eq!(settings.density(), Density::Comfortable);
        assert_eq!(settings.custom_row_height(), None);
        assert_eq!(settings.custom_font_scale(), None);
    }

    #[test]
    fn error_codes_are_unique_and_the_messages_are_fixed_english() {
        let mut seen: Vec<&str> = Vec::new();
        for error in DensityError::ALL {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(code
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_'));
            assert!(!seen.contains(&code), "the code {code} is used twice");
            seen.push(code);
            let text = error.to_string();
            assert!(!text.is_empty());
            assert!(text.is_ascii());
            // The message never repeats the refused input.
            assert!(!text.contains('{') && !text.contains('}'));
            let as_error: &dyn std::error::Error = &error;
            assert_eq!(as_error.to_string(), text);
        }
        assert_eq!(seen.len(), DensityError::ALL.len());
        assert_eq!(
            DensityError::UnknownDensity.code(),
            "unknown_density"
        );
        assert_eq!(
            DensityError::UnsupportedVersion.to_string(),
            "the panel density document version is not supported"
        );
    }

    #[test]
    fn extreme_and_malformed_inputs_never_panic() {
        let mut settings = DensitySettings::new();
        let inputs = [
            "",
            " ",
            "{",
            "}",
            "null",
            "true",
            "0",
            "\"standard\"",
            "{\"version\":1}",
            "{\"density\":\"standard\"}",
            "{\"version\":1,\"density\":\"standard\",\"row_height\":null,\"font_scale\":null",
            "{\"version\":1,\"density\":\"standard\",\"row_height\":1e999,\"font_scale\":null}",
            "{\"version\":1,\"density\":\"standard\",\"row_height\":null,\"font_scale\":null,\"extra\":[]}",
            "{\"version\":1,\"density\":\"standard\",\"row_height\":null,\"font_scale\":null} trailing",
            "{\"version\":-1,\"density\":\"standard\",\"row_height\":null,\"font_scale\":null}",
            "{\"version\":18446744073709551616,\"density\":\"standard\",\"row_height\":null,\"font_scale\":null}",
            "{\"version\":1,\"density\":\"standard\",\"row_height\":{},\"font_scale\":null}",
            "\u{0}\u{1}\u{2}",
            "{\"version\":1,\"density\":\"\\u0000\",\"row_height\":null,\"font_scale\":null}",
            "[\"[\",\"{\"]",
        ];
        for text in inputs {
            let result = settings.import_json(text);
            assert!(result.is_err(), "the document {text:?} was accepted");
        }
        assert_eq!(settings, DensitySettings::new());

        // Extreme numbers never panic and never leave the bounds.
        for level in Density::ALL {
            for base in [
                f64::NAN,
                f64::INFINITY,
                f64::NEG_INFINITY,
                0.0,
                -0.0,
                f64::MIN,
                f64::MAX,
                f64::MIN_POSITIVE,
                f64::EPSILON,
            ] {
                match level.apply(base) {
                    Ok(value) => {
                        assert!(value.is_finite());
                        assert!(value >= MIN_ROW_HEIGHT);
                        assert!(value <= MAX_ROW_HEIGHT);
                    }
                    Err(error) => {
                        assert!(matches!(
                            error,
                            DensityError::NonFiniteValue | DensityError::NonPositiveValue
                        ));
                    }
                }
            }
        }

        // The nesting scan counts brackets outside strings only.
        assert_eq!(nesting_depth("{}"), 1);
        assert_eq!(nesting_depth("{\"a\":\"[[[[\"}"), 1);
        assert_eq!(nesting_depth("[[[]]]"), 3);
        assert_eq!(nesting_depth(""), 0);
        assert_eq!(nesting_depth("\"\\\""), 0);
    }

    #[test]
    fn an_override_never_leaves_the_tokens_outside_the_bounds() {
        let mut settings = DensitySettings::with_density(Density::Comfortable);
        assert_eq!(settings.set_row_height(MIN_ROW_HEIGHT), Ok(()));
        assert_eq!(settings.set_font_scale(MAX_FONT_SCALE), Ok(()));
        let tokens = settings.tokens();
        assert!(tokens.is_usable());
        assert!(near(tokens.row_height, MIN_ROW_HEIGHT));
        assert!(near(tokens.font_scale, MAX_FONT_SCALE));
        assert_eq!(settings.validate(), Ok(()));
        // A validated pair round trips through the document.
        let text = settings.export_json();
        let mut read_back = DensitySettings::new();
        assert_eq!(read_back.import_json(&text), Ok(()));
        assert_eq!(read_back, settings);
        assert_eq!(read_back.validate(), Ok(()));
    }
}
