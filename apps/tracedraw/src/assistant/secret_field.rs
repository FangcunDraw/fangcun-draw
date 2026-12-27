//! The secure key input field's state and rules (E72).
//!
//! One text box in the connection manager holds an API key. This module
//! is the pure logic behind that box; it draws nothing and wires nothing:
//! - The value is kept as [`Secret`] from `provider`, whose `Debug` and
//!   `Display` print `***`, so a stray log line or panic message cannot
//!   show the key. Only [`SecretField::revealed`] hands the value out,
//!   and only while the field is visible.
//! - The field starts hidden. [`SecretField::toggle_visible`],
//!   [`SecretField::set_visible`] and [`SecretField::is_visible`] are the
//!   whole show/hide state machine; [`SecretField::set_value`],
//!   [`SecretField::paste`] and [`SecretField::clear`] never change it.
//! - [`SecretField::masked_text`] is a fixed-shape mask of
//!   [`MASK_CHARS`] bullets whatever the value is, so the drawn box never
//!   leaks the real length. Presence is asked with
//!   [`SecretField::has_value`].
//! - [`SecretField::shape_hint`] is a weak, conservative hint
//!   ([`KeyShape`]) that only says whether the text has the shape of a
//!   key. It never returns, logs or formats any part of the value.
//! - [`SecretField::local_only_notice`], [`SecretField::a11y_label`],
//!   [`SecretField::a11y_toggle_label`] and
//!   [`SecretField::accessibility_hint`] are fixed English strings for
//!   the interface and the screen reader; none of them contains the
//!   value.
//! - Validation is bounded and typed: [`SecretFieldError`] carries a
//!   stable snake_case `code()` and a fixed English message that never
//!   echoes the input.
//!
//! The module does no file, network, clock, environment, process or
//! thread access and is safe for the browser build. The icon buttons,
//! the panel wiring and the 24 language packs come in a later change.

use crate::assistant::provider::Secret;
use crate::assistant::provider_profiles::SECRET_RUN_LEN;
use std::fmt;

/// The longest key value the field accepts, in bytes. Reused from
/// `provider_profiles` so both modules agree on the bound.
pub use crate::assistant::provider_profiles::MAX_SECRET_LEN;

/// The number of bullets [`SecretField::masked_text`] always returns.
/// The mask has this length whatever the value is, so it never leaks
/// the real length.
pub const MASK_CHARS: usize = 12;

/// The shortest text that may be hinted as anything other than
/// [`KeyShape::TooShort`], counted in characters.
pub const MIN_KEY_LEN: usize = 12;

/// The character the mask is made of.
const MASK_CHAR: char = '\u{2022}';

/// The provider prefixes that make a text look like a key. Compared
/// case-insensitively against the start of the value.
const KEY_PREFIXES: [&str; 3] = ["sk-", "bearer", "key-"];

/// Why a value was refused. Every variant is a fixed English sentence
/// in `Display`; none of them carries the value or any part of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretFieldError {
    /// Nothing but whitespace was given; use [`SecretField::clear`] to
    /// empty the field.
    EmptyValue,
    /// The text contains a line break, so it is not one key.
    ContainsNewline,
    /// The text contains a control character.
    ContainsControlChar,
    /// The trimmed text is longer than [`MAX_SECRET_LEN`] bytes.
    TooLong,
}

impl SecretFieldError {
    /// A stable snake_case code for the error.
    pub fn code(self) -> &'static str {
        match self {
            SecretFieldError::EmptyValue => "empty_value",
            SecretFieldError::ContainsNewline => "contains_newline",
            SecretFieldError::ContainsControlChar => "contains_control_char",
            SecretFieldError::TooLong => "too_long",
        }
    }
}

impl fmt::Display for SecretFieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SecretFieldError::EmptyValue => {
                f.write_str("the key is empty, type or paste a key first")
            }
            SecretFieldError::ContainsNewline => {
                f.write_str("the key must be a single line without line breaks")
            }
            SecretFieldError::ContainsControlChar => {
                f.write_str("the key contains a control character that is not allowed")
            }
            SecretFieldError::TooLong => f.write_str("the key is longer than the allowed limit"),
        }
    }
}

impl std::error::Error for SecretFieldError {}

/// What the field's text looks like. The hint is weak: it says nothing
/// about whether a key works, and it never exposes any part of the
/// value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyShape {
    /// No value is stored.
    Empty,
    /// A value is stored, it has no known key prefix and no long
    /// alphanumeric run, and it is shorter than [`MIN_KEY_LEN`].
    TooShort,
    /// The value starts with a known provider prefix or contains a run
    /// of at least `SECRET_RUN_LEN` ASCII alphanumerics.
    LooksLikeKey,
    /// A value is stored and nothing else is known about it.
    Unknown,
}

impl KeyShape {
    /// A stable snake_case code for the shape.
    pub fn code(self) -> &'static str {
        match self {
            KeyShape::Empty => "empty",
            KeyShape::TooShort => "too_short",
            KeyShape::LooksLikeKey => "looks_like_key",
            KeyShape::Unknown => "unknown",
        }
    }
}

/// One secure key input field: the stored value plus its visibility.
#[derive(Clone)]
pub struct SecretField {
    secret: Secret,
    visible: bool,
}

impl SecretField {
    /// An empty field that is hidden.
    pub fn new() -> SecretField {
        SecretField {
            secret: Secret::new(String::new()),
            visible: false,
        }
    }

    /// Replace the value with `text`.
    ///
    /// The raw text is checked before anything else: a line break
    /// (`\n` or `\r`) is refused as [`SecretFieldError::ContainsNewline`]
    /// and any other control character as
    /// [`SecretFieldError::ContainsControlChar`], even when it only
    /// sits at the end. Surrounding whitespace is then trimmed; a text
    /// that is empty after trimming is refused as
    /// [`SecretFieldError::EmptyValue`], and a trimmed text longer than
    /// [`MAX_SECRET_LEN`] bytes as [`SecretFieldError::TooLong`]. On
    /// error the stored value is left untouched. Visibility is never
    /// changed here, so setting the same value again is allowed.
    pub fn set_value(&mut self, text: &str) -> Result<(), SecretFieldError> {
        let value = validated(text)?;
        self.secret = Secret::new(value);
        Ok(())
    }

    /// Replace the value with the pasted `text`. Pasting is validated
    /// exactly like typing, so a clipboard with a line break or a
    /// control character is refused and the field keeps its value.
    pub fn paste(&mut self, text: &str) -> Result<(), SecretFieldError> {
        self.set_value(text)
    }

    /// Empty the field. Visibility stays as it is.
    pub fn clear(&mut self) {
        self.secret = Secret::new(String::new());
    }

    /// Flip the visibility.
    pub fn toggle_visible(&mut self) {
        self.visible = !self.visible;
    }

    /// Show or hide the value.
    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    /// Whether the value is currently shown.
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Whether a value is stored.
    pub fn has_value(&self) -> bool {
        !self.secret.is_empty()
    }

    /// The stored value's length in bytes.
    pub fn len(&self) -> usize {
        self.secret.expose().len()
    }

    /// Whether no value is stored.
    pub fn is_empty(&self) -> bool {
        self.secret.expose().is_empty()
    }

    /// The stored value, but only while the field is visible and a value
    /// is stored; `None` otherwise. Never log or show what this returns.
    pub fn revealed(&self) -> Option<&str> {
        if !self.visible {
            return None;
        }
        let value = self.secret.expose();
        if value.is_empty() {
            return None;
        }
        Some(value)
    }

    /// The mask the box draws: always [`MASK_CHARS`] bullets, whatever
    /// the value is, so the drawn mask never leaks the real length.
    pub fn masked_text(&self) -> String {
        mask_shape()
    }

    /// The weak shape hint for the stored value. It never returns any
    /// part of the value.
    pub fn shape_hint(&self) -> KeyShape {
        classify(self.secret.expose())
    }

    /// The fixed sentence stating that the key stays on this device.
    pub fn local_only_notice(&self) -> &'static str {
        LOCAL_ONLY_NOTICE
    }

    /// The fixed label of the field for a screen reader.
    pub fn a11y_label(&self) -> &'static str {
        "API key"
    }

    /// The fixed label of the show/hide button, matching the current
    /// visibility.
    pub fn a11y_toggle_label(&self) -> &'static str {
        if self.visible {
            "Hide the API key"
        } else {
            "Show the API key"
        }
    }

    /// The fixed hint describing the current state for a screen reader.
    pub fn accessibility_hint(&self) -> &'static str {
        if !self.has_value() {
            "No API key is entered."
        } else if self.visible {
            "The API key is visible on screen. Press the toggle to hide it."
        } else {
            "The API key is hidden and shown as dots. Press the toggle to show it."
        }
    }
}

impl Default for SecretField {
    fn default() -> Self {
        SecretField::new()
    }
}

impl fmt::Debug for SecretField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretField")
            .field("visible", &self.visible)
            .field("has_value", &self.has_value())
            .field("mask", &mask_shape())
            .finish()
    }
}

impl fmt::Display for SecretField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&mask_shape())
    }
}

/// The fixed sentence about local storage.
const LOCAL_ONLY_NOTICE: &str =
    "This key is stored on this device only and is never sent anywhere by this module.";

/// The fixed mask of [`MASK_CHARS`] bullets.
fn mask_shape() -> String {
    String::from(MASK_CHAR).repeat(MASK_CHARS)
}

/// Check `text` and return the trimmed value to store.
fn validated(text: &str) -> Result<String, SecretFieldError> {
    if text.contains('\n') || text.contains('\r') {
        return Err(SecretFieldError::ContainsNewline);
    }
    if text.chars().any(char::is_control) {
        return Err(SecretFieldError::ContainsControlChar);
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(SecretFieldError::EmptyValue);
    }
    if trimmed.len() > MAX_SECRET_LEN {
        return Err(SecretFieldError::TooLong);
    }
    Ok(trimmed.to_string())
}

/// The weak shape hint of `value`. `value` is never returned or logged.
fn classify(value: &str) -> KeyShape {
    if value.is_empty() {
        return KeyShape::Empty;
    }
    if has_key_prefix(value) || has_long_run(value) {
        return KeyShape::LooksLikeKey;
    }
    if value.chars().count() < MIN_KEY_LEN {
        return KeyShape::TooShort;
    }
    KeyShape::Unknown
}

/// Whether `value` starts with one of the known provider prefixes.
fn has_key_prefix(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    KEY_PREFIXES.iter().any(|prefix| lower.starts_with(*prefix))
}

/// Whether `value` holds a run of at least `SECRET_RUN_LEN` ASCII
/// alphanumerics.
fn has_long_run(value: &str) -> bool {
    let mut run = 0usize;
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            run += 1;
            if run >= SECRET_RUN_LEN {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE: &str = "sk-test-0000000000000000";

    fn field_with(value: &str) -> SecretField {
        let mut field = SecretField::new();
        field.set_value(value).expect("a valid fake key");
        field
    }

    #[test]
    fn a_new_field_is_empty_and_hidden() {
        let field = SecretField::new();
        assert!(field.is_empty());
        assert!(!field.has_value());
        assert_eq!(field.len(), 0);
        assert!(!field.is_visible());
        assert_eq!(field.revealed(), None);
        assert_eq!(field.shape_hint(), KeyShape::Empty);
        assert_eq!(field.shape_hint().code(), "empty");
        assert_eq!(SecretField::default().len(), 0);
    }

    #[test]
    fn visibility_toggles_both_ways() {
        let mut field = field_with(FAKE);
        assert!(!field.is_visible());
        field.toggle_visible();
        assert!(field.is_visible());
        field.toggle_visible();
        assert!(!field.is_visible());
        field.set_visible(true);
        assert!(field.is_visible());
        field.set_visible(false);
        assert!(!field.is_visible());
    }

    #[test]
    fn the_value_is_revealed_only_while_visible() {
        let mut field = field_with(FAKE);
        assert_eq!(field.revealed(), None);
        field.toggle_visible();
        assert_eq!(field.revealed(), Some(FAKE));
        field.set_visible(false);
        assert_eq!(field.revealed(), None);

        let empty = SecretField::new();
        assert_eq!(empty.revealed(), None);
    }

    #[test]
    fn the_mask_has_a_constant_length_whatever_the_value() {
        let empty = SecretField::new();
        let short = field_with("abc");
        let long = field_with(&"x".repeat(MAX_SECRET_LEN));
        for field in [&empty, &short, &long] {
            let mask = field.masked_text();
            assert_eq!(mask.chars().count(), MASK_CHARS);
            assert_eq!(mask, empty.masked_text());
            assert!(!mask.contains("sk-"));
        }
        assert_eq!(long.len(), MAX_SECRET_LEN);
        assert_eq!(empty.masked_text(), format!("{}", empty));
    }

    #[test]
    fn clear_empties_the_field_and_keeps_visibility() {
        let mut field = field_with(FAKE);
        field.set_visible(true);
        field.clear();
        assert!(field.is_empty());
        assert!(!field.has_value());
        assert_eq!(field.len(), 0);
        assert!(field.is_visible());
        assert_eq!(field.revealed(), None);
        assert_eq!(field.shape_hint(), KeyShape::Empty);
        field.clear();
        assert!(field.is_empty());
    }

    #[test]
    fn setting_the_same_value_again_keeps_visibility() {
        let mut field = field_with(FAKE);
        field.set_visible(true);
        field.set_value(FAKE).expect("the same value is allowed");
        assert!(field.is_visible());
        assert_eq!(field.len(), FAKE.len());
        field.paste(FAKE).expect("the same value pastes");
        assert!(field.is_visible());
        field.set_visible(false);
        field.set_value(FAKE).expect("the same value is allowed");
        assert!(!field.is_visible());
    }

    #[test]
    fn control_characters_and_line_breaks_are_refused() {
        let mut field = field_with(FAKE);
        for bad in ["sk-test\nmore", "sk-test\r\nmore", "\n", "\r"] {
            assert_eq!(
                field.set_value(bad),
                Err(SecretFieldError::ContainsNewline),
                "{bad:?}"
            );
            assert_eq!(
                field.paste(bad),
                Err(SecretFieldError::ContainsNewline),
                "{bad:?}"
            );
        }
        for bad in ["sk-test\u{0}more", "sk-test\u{7}more", "sk-test\tmore", "sk-\u{1b}[0m"] {
            assert_eq!(
                field.set_value(bad),
                Err(SecretFieldError::ContainsControlChar),
                "{bad:?}"
            );
            assert_eq!(
                field.paste(bad),
                Err(SecretFieldError::ContainsControlChar),
                "{bad:?}"
            );
        }
        // A refused value leaves the stored one untouched.
        assert_eq!(field.len(), FAKE.len());
        assert_eq!(field.revealed(), None);
    }

    #[test]
    fn empty_whitespace_only_and_oversized_values_are_refused() {
        let mut field = SecretField::new();
        for bad in ["", " ", "   ", "\u{3000}"] {
            assert_eq!(field.set_value(bad), Err(SecretFieldError::EmptyValue), "{bad:?}");
            assert_eq!(field.paste(bad), Err(SecretFieldError::EmptyValue), "{bad:?}");
        }
        assert!(field.is_empty());

        let oversized = "x".repeat(MAX_SECRET_LEN + 1);
        assert_eq!(field.set_value(&oversized), Err(SecretFieldError::TooLong));
        assert_eq!(field.paste(&oversized), Err(SecretFieldError::TooLong));
        assert!(field.is_empty());

        // The bound itself is accepted.
        let exact = "x".repeat(MAX_SECRET_LEN);
        assert_eq!(field.set_value(&exact), Ok(()));
        assert_eq!(field.len(), MAX_SECRET_LEN);
    }

    #[test]
    fn surrounding_whitespace_is_trimmed() {
        let mut field = SecretField::new();
        field.set_value("   sk-test-0000000000000000  ").expect("trimmed");
        assert_eq!(field.len(), FAKE.len());
        field.set_visible(true);
        assert_eq!(field.revealed(), Some(FAKE));
        field.paste("\u{3000}sk-test-0000000000000000\u{3000}").expect("trimmed");
        assert_eq!(field.revealed(), Some(FAKE));
    }

    #[test]
    fn the_shape_hint_is_weak_and_never_echoes_the_value() {
        assert_eq!(SecretField::new().shape_hint(), KeyShape::Empty);
        assert_eq!(field_with("abc").shape_hint(), KeyShape::TooShort);
        assert_eq!(field_with(FAKE).shape_hint(), KeyShape::LooksLikeKey);
        assert_eq!(field_with("Bearer fake-token").shape_hint(), KeyShape::LooksLikeKey);
        assert_eq!(field_with("key-fake-value-01").shape_hint(), KeyShape::LooksLikeKey);
        assert_eq!(
            field_with("abcdefghijklmnopqrstuvwxyz").shape_hint(),
            KeyShape::LooksLikeKey
        );
        assert_eq!(field_with("not a key at all").shape_hint(), KeyShape::Unknown);

        assert_eq!(KeyShape::Empty.code(), "empty");
        assert_eq!(KeyShape::TooShort.code(), "too_short");
        assert_eq!(KeyShape::LooksLikeKey.code(), "looks_like_key");
        assert_eq!(KeyShape::Unknown.code(), "unknown");
    }

    #[test]
    fn debug_output_never_contains_the_value() {
        let mut field = field_with(FAKE);
        for visible in [false, true] {
            field.set_visible(visible);
            let debug = format!("{:?}", field);
            assert!(!debug.contains("sk-"), "{debug}");
            assert!(!debug.contains("test"), "{debug}");
            assert!(!debug.contains("0000"), "{debug}");
            assert!(!debug.contains(&FAKE.len().to_string()), "{debug}");
            assert!(debug.contains("SecretField"), "{debug}");
        }
        let shown = format!("{}", field);
        assert!(!shown.contains("sk-"), "{shown}");
        assert_eq!(shown.chars().count(), MASK_CHARS);
    }

    #[test]
    fn error_messages_never_contain_the_value() {
        let errors = [
            SecretFieldError::EmptyValue,
            SecretFieldError::ContainsNewline,
            SecretFieldError::ContainsControlChar,
            SecretFieldError::TooLong,
        ];
        for error in errors {
            let text = format!("{}", error);
            let debug = format!("{:?}", error);
            for needle in ["sk-", "test", "0000", FAKE] {
                assert!(!text.contains(needle), "{text}");
                assert!(!debug.contains(needle), "{debug}");
            }
            assert!(!text.is_empty());
        }
        // The errors of a refused value carrying the fake key are clean.
        let mut field = SecretField::new();
        let with_newline = format!("{FAKE}\n");
        let error = field.paste(&with_newline).expect_err("a line break is refused");
        assert!(!format!("{}", error).contains("sk-"));
        assert!(!format!("{:?}", error).contains("sk-"));
    }

    #[test]
    fn error_codes_are_unique_and_stable() {
        let errors = [
            SecretFieldError::EmptyValue,
            SecretFieldError::ContainsNewline,
            SecretFieldError::ContainsControlChar,
            SecretFieldError::TooLong,
        ];
        let mut codes: Vec<&'static str> = errors.iter().map(|e| e.code()).collect();
        for code in &codes {
            assert!(!code.is_empty());
            assert!(code
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '_'), "{code}");
        }
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), errors.len());
        assert_eq!(SecretFieldError::EmptyValue.code(), "empty_value");
        assert_eq!(SecretFieldError::ContainsNewline.code(), "contains_newline");
        assert_eq!(
            SecretFieldError::ContainsControlChar.code(),
            "contains_control_char"
        );
        assert_eq!(SecretFieldError::TooLong.code(), "too_long");

        let boxed: Box<dyn std::error::Error> = Box::new(SecretFieldError::TooLong);
        assert!(!boxed.to_string().is_empty());
    }

    #[test]
    fn the_notice_and_the_labels_are_fixed_and_value_free() {
        let mut field = field_with(FAKE);
        let notice = field.local_only_notice();
        assert!(notice.contains("this device only"));
        assert!(notice.contains("never sent anywhere"));
        assert!(!notice.is_empty());
        assert!(!notice.contains("sk-"));

        for visible in [false, true] {
            field.set_visible(visible);
            for text in [
                field.a11y_label(),
                field.a11y_toggle_label(),
                field.accessibility_hint(),
                field.local_only_notice(),
            ] {
                assert!(!text.is_empty());
                assert!(!text.contains("sk-"), "{text}");
                assert!(!text.contains("0000"), "{text}");
            }
        }
        field.set_visible(false);
        assert_eq!(field.a11y_label(), "API key");
        assert_eq!(field.a11y_toggle_label(), "Show the API key");
        field.set_visible(true);
        assert_eq!(field.a11y_toggle_label(), "Hide the API key");
    }

    #[test]
    fn the_stored_secret_stays_masked() {
        let field = field_with(FAKE);
        let secret = Secret::new(FAKE);
        assert_eq!(format!("{:?}", secret), "Secret(***)");
        assert_eq!(format!("{}", secret), "***");
        assert!(!secret.is_empty());
        assert_eq!(secret.expose(), FAKE);
        // The field hands the value out only through `revealed`.
        assert_eq!(field.revealed(), None);
        assert_eq!(field.has_value(), !secret.is_empty());
    }

    #[test]
    fn extreme_inputs_do_not_panic() {
        let mut field = SecretField::new();
        let huge = "x".repeat(MAX_SECRET_LEN * 4);
        assert_eq!(field.set_value(&huge), Err(SecretFieldError::TooLong));
        let huge_with_newline = format!("{}\n", "x".repeat(MAX_SECRET_LEN * 4));
        assert_eq!(
            field.paste(&huge_with_newline),
            Err(SecretFieldError::ContainsNewline)
        );
        assert!(field.is_empty());

        // Unicode is accepted and measured in bytes.
        let unicode = "\u{94a5}\u{5319}-\u{6d4b}\u{8bd5}-0000000000000000";
        field.set_value(unicode).expect("unicode is accepted");
        assert_eq!(field.len(), unicode.len());
        assert!(field.len() > unicode.chars().count());
        field.set_visible(true);
        assert_eq!(field.revealed(), Some(unicode));
        assert_eq!(field.masked_text().chars().count(), MASK_CHARS);
    }
}
