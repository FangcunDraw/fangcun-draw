//! Text and background contrast on the WCAG 2.1 scale (E80, issue #297).
//!
//! This module is pure logic. It takes two 8-bit sRGB colours, computes the
//! relative luminance and the contrast ratio the Web Content Accessibility
//! Guidelines 2.1 define, grades the pair (AAA, AA, AA for large text or
//! fail) and, when a pair falls short, offers the nearest foreground colour
//! that reaches the wanted level. The suggestion keeps the hue and the
//! saturation of the colour it starts from and moves the lightness only.
//!
//! Nothing here touches a drawing. The module never changes a document and
//! never reads a file, the clock, the environment, the network or a thread,
//! so it compiles for the browser build as it stands. Adopting a
//! [`Suggestion`] is a host action: the host applies the colour itself, as
//! one edit with one undo step, after the user asks for it. The badge and
//! the "adopt suggestion" button come in a later pull request.
//!
//! The formula, as the guidelines give it:
//!
//! - each channel `c` of 255 becomes `c / 255`;
//! - a channel at or below `0.03928` is linearised as `c / 12.92`, above it
//!   as `((c + 0.055) / 1.055) ^ 2.4`;
//! - the relative luminance is `0.2126 R + 0.7152 G + 0.0722 B`;
//! - the contrast ratio is `(Lmax + 0.05) / (Lmin + 0.05)`, from 1.0 (one
//!   colour on itself) to 21.0 (black on white).

// Nothing in this module is wired into the interface yet (the badge and the
// adopt button come later), so every item is unused for now.
#![allow(dead_code)]

use std::fmt;

/// The ratio normal text needs for the AAA level.
pub const AAA_NORMAL: f64 = 7.0;
/// The ratio normal text needs for the AA level.
pub const AA_NORMAL: f64 = 4.5;
/// The ratio large text needs for the AA level.
pub const AA_LARGE: f64 = 3.0;

/// The longest colour text [`parse_hex`] accepts, in bytes: `#rrggbb`.
pub const MAX_HEX_TEXT_LEN: usize = 7;

/// How many lightness steps a suggestion may take away from the colour it
/// starts from, in each direction. With [`LIGHTNESS_STEP`] this bounds the
/// search at 0.48 of the lightness range; a target that no colour inside
/// the bound reaches gives `None`.
pub const MAX_SUGGESTION_STEPS: u32 = 48;

/// One step of the suggestion search, in HSL lightness (0 to 1).
pub const LIGHTNESS_STEP: f64 = 1.0 / 100.0;

/// An 8-bit sRGB colour, the input and the output of this module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    /// Black.
    pub const BLACK: Rgb = Rgb { r: 0, g: 0, b: 0 };
    /// White.
    pub const WHITE: Rgb = Rgb {
        r: 255,
        g: 255,
        b: 255,
    };

    /// The colour with the given channels.
    pub const fn new(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }

    /// Strict `#rrggbb` and `#rgb` parsing, the same as [`parse_hex`].
    pub fn parse(text: &str) -> Result<Rgb, ContrastError> {
        parse_hex(text)
    }

    /// The colour as lower-case `#rrggbb`.
    pub fn to_hex(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

/// Strict parsing of `#rrggbb` and `#rgb`.
///
/// The text starts with a hash sign and holds exactly 3 or 6 hexadecimal
/// digits, in either case. Empty text, a missing hash sign, a wrong number
/// of digits, a character that is not a hexadecimal digit, a space, another
/// whitespace character, a control character and text longer than
/// [`MAX_HEX_TEXT_LEN`] bytes are each refused with their own
/// [`ContrastError`]. The refused text is never echoed back.
pub fn parse_hex(text: &str) -> Result<Rgb, ContrastError> {
    if text.is_empty() {
        return Err(ContrastError::Empty);
    }
    let Some(body) = text.strip_prefix('#') else {
        return Err(ContrastError::MissingHash);
    };
    if text.len() > MAX_HEX_TEXT_LEN {
        return Err(ContrastError::TooLong);
    }
    if body.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return Err(ContrastError::ForbiddenCharacter);
    }
    let nibbles: Vec<u8> = match body.chars().map(hex_digit).collect::<Option<Vec<u8>>>() {
        Some(values) => values,
        None => return Err(ContrastError::NotHex),
    };
    match nibbles.as_slice() {
        [r, g, b] => Ok(Rgb::new(*r * 17, *g * 17, *b * 17)),
        [r1, r2, g1, g2, b1, b2] => Ok(Rgb::new(
            *r1 * 16 + *r2,
            *g1 * 16 + *g2,
            *b1 * 16 + *b2,
        )),
        _ => Err(ContrastError::WrongLength),
    }
}

/// The value of one hexadecimal digit, `None` for anything else.
fn hex_digit(ch: char) -> Option<u8> {
    match ch {
        '0'..='9' => Some(ch as u8 - b'0'),
        'a'..='f' => Some(ch as u8 - b'a' + 10),
        'A'..='F' => Some(ch as u8 - b'A' + 10),
        _ => None,
    }
}

/// The relative luminance of `color`, 0 (black) to 1 (white).
pub fn relative_luminance(color: Rgb) -> f64 {
    let r = linearise(color.r);
    let g = linearise(color.g);
    let b = linearise(color.b);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// One 8-bit channel as a linear light value.
fn linearise(channel: u8) -> f64 {
    let c = f64::from(channel) / 255.0;
    if c <= 0.03928 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// The contrast ratio of `foreground` on `background`, 1.0 to 21.0.
///
/// The order of the two colours does not matter. The result is clamped into
/// that range and is never a number that is not a number.
pub fn contrast_ratio(foreground: Rgb, background: Rgb) -> f64 {
    let a = relative_luminance(foreground);
    let b = relative_luminance(background);
    let (lighter, darker) = if a >= b { (a, b) } else { (b, a) };
    let ratio = (lighter + 0.05) / (darker + 0.05);
    if !ratio.is_finite() {
        return 1.0;
    }
    ratio.clamp(1.0, 21.0)
}

/// How a contrast ratio reads against the thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContrastGrade {
    /// At least [`AAA_NORMAL`]: the strictest level.
    Aaa,
    /// At least [`AA_NORMAL`]: normal text passes.
    Aa,
    /// At least [`AA_LARGE`]: only large text passes.
    AaLarge,
    /// Below [`AA_LARGE`].
    Fail,
}

impl ContrastGrade {
    /// Every grade, best first.
    pub const ALL: [ContrastGrade; 4] = [
        ContrastGrade::Aaa,
        ContrastGrade::Aa,
        ContrastGrade::AaLarge,
        ContrastGrade::Fail,
    ];

    /// A stable snake_case code, for logs, tests and the interface.
    pub fn code(self) -> &'static str {
        match self {
            ContrastGrade::Aaa => "aaa",
            ContrastGrade::Aa => "aa",
            ContrastGrade::AaLarge => "aa_large",
            ContrastGrade::Fail => "fail",
        }
    }

    /// Whether the grade passes any level.
    pub fn passes(self) -> bool {
        !matches!(self, ContrastGrade::Fail)
    }
}

/// The grade of `ratio`. A ratio exactly at a threshold passes it; a ratio
/// that is not a number fails.
pub fn grade(ratio: f64) -> ContrastGrade {
    if ratio >= AAA_NORMAL {
        ContrastGrade::Aaa
    } else if ratio >= AA_NORMAL {
        ContrastGrade::Aa
    } else if ratio >= AA_LARGE {
        ContrastGrade::AaLarge
    } else {
        ContrastGrade::Fail
    }
}

/// The level a suggestion aims for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContrastTarget {
    /// [`AA_NORMAL`], the level for normal text.
    Aa,
    /// [`AA_LARGE`], the level for large text.
    AaLarge,
}

impl ContrastTarget {
    /// Every target.
    pub const ALL: [ContrastTarget; 2] = [ContrastTarget::Aa, ContrastTarget::AaLarge];

    /// The ratio the target asks for.
    pub fn ratio(self) -> f64 {
        match self {
            ContrastTarget::Aa => AA_NORMAL,
            ContrastTarget::AaLarge => AA_LARGE,
        }
    }

    /// A stable snake_case code, for logs, tests and the interface.
    pub fn code(self) -> &'static str {
        match self {
            ContrastTarget::Aa => "aa",
            ContrastTarget::AaLarge => "aa_large",
        }
    }
}

/// What [`report`] says about one pair of colours.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContrastReport {
    /// The contrast ratio of the pair, 1.0 to 21.0.
    pub ratio: f64,
    /// The grade of `ratio`.
    pub grade: ContrastGrade,
    /// The text colour.
    pub foreground: Rgb,
    /// The colour behind the text.
    pub background: Rgb,
}

impl ContrastReport {
    /// One stable English line: both colours as hex, the ratio with two
    /// decimals and the grade code. Nothing but the two hex colours of the
    /// pair goes into it, so its length is bounded.
    pub fn summary(&self) -> String {
        format!(
            "{} on {}: contrast {:.2} ({})",
            self.foreground.to_hex(),
            self.background.to_hex(),
            self.ratio,
            self.grade.code()
        )
    }
}

/// The contrast of `foreground` on `background`.
pub fn report(foreground: Rgb, background: Rgb) -> ContrastReport {
    let ratio = contrast_ratio(foreground, background);
    ContrastReport {
        ratio,
        grade: grade(ratio),
        foreground,
        background,
    }
}

/// A foreground colour that reaches the wanted target on a background.
///
/// Adopting it is a host action: the host applies `color` to the text
/// itself, as one edit with one undo step, once the user asks for it. This
/// module never changes a document.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Suggestion {
    /// The foreground to use instead of the one asked about.
    pub color: Rgb,
    /// The contrast ratio of `color` on the background.
    pub ratio: f64,
    /// The grade of `ratio`.
    pub grade: ContrastGrade,
}

/// The nearest foreground colour that reaches `target` on `background`.
///
/// The search keeps the hue and the saturation of `foreground` and moves
/// the HSL lightness only, [`LIGHTNESS_STEP`] at a time, at most
/// [`MAX_SUGGESTION_STEPS`] steps darker and the same number lighter. The
/// first step that reaches the target wins, the darker side before the
/// lighter one at the same step, so the answer is the smallest change and
/// comes out the same on every run.
///
/// `None` comes back when the pair already reaches the target and when no
/// colour inside the bound does.
pub fn suggest_foreground(
    foreground: Rgb,
    background: Rgb,
    target: ContrastTarget,
) -> Option<Suggestion> {
    let wanted = target.ratio();
    if contrast_ratio(foreground, background) >= wanted {
        return None;
    }
    for step in 1..=MAX_SUGGESTION_STEPS {
        for darker in [true, false] {
            let Some(candidate) = shifted(foreground, darker, step) else {
                continue;
            };
            let ratio = contrast_ratio(candidate, background);
            if ratio >= wanted {
                return Some(Suggestion {
                    color: candidate,
                    ratio,
                    grade: grade(ratio),
                });
            }
        }
    }
    None
}

/// `color` with its lightness moved `steps` steps of [`LIGHTNESS_STEP`]
/// towards black (`darker`) or towards white, hue and saturation kept.
/// `None` when the new lightness leaves 0 to 1 or when the colour would not
/// change at all.
fn shifted(color: Rgb, darker: bool, steps: u32) -> Option<Rgb> {
    if steps == 0 {
        return None;
    }
    let (hue, saturation, lightness) = to_hsl(color);
    let moved = if darker {
        lightness - LIGHTNESS_STEP * f64::from(steps)
    } else {
        lightness + LIGHTNESS_STEP * f64::from(steps)
    };
    if !(0.0..=1.0).contains(&moved) {
        return None;
    }
    let candidate = from_hsl(hue, saturation, moved);
    if candidate == color {
        None
    } else {
        Some(candidate)
    }
}

/// The HSL triple of `color`: hue 0 to 360, saturation and lightness 0 to 1.
fn to_hsl(color: Rgb) -> (f64, f64, f64) {
    let r = f64::from(color.r) / 255.0;
    let g = f64::from(color.g) / 255.0;
    let b = f64::from(color.b) / 255.0;
    let largest = r.max(g).max(b);
    let smallest = r.min(g).min(b);
    let lightness = (largest + smallest) / 2.0;
    let spread = largest - smallest;
    if spread <= 0.0 {
        return (0.0, 0.0, lightness);
    }
    let room = 1.0 - (2.0 * lightness - 1.0).abs();
    let saturation = if room <= 0.0 { 0.0 } else { spread / room };
    let hue = if largest == r {
        60.0 * (((g - b) / spread) % 6.0)
    } else if largest == g {
        60.0 * ((b - r) / spread + 2.0)
    } else {
        60.0 * ((r - g) / spread + 4.0)
    };
    (hue.rem_euclid(360.0), saturation, lightness)
}

/// The colour of an HSL triple, each channel rounded to 8 bits.
fn from_hsl(hue: f64, saturation: f64, lightness: f64) -> Rgb {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = hue.rem_euclid(360.0) / 60.0;
    let second = chroma * (1.0 - (sector.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match (sector.floor() as i32).rem_euclid(6) {
        0 => (chroma, second, 0.0),
        1 => (second, chroma, 0.0),
        2 => (0.0, chroma, second),
        3 => (0.0, second, chroma),
        4 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let lift = lightness - chroma / 2.0;
    Rgb::new(quantise(r + lift), quantise(g + lift), quantise(b + lift))
}

/// A channel value 0 to 1 as 8 bits, clamped; a value that is not a number
/// becomes 0.
fn quantise(value: f64) -> u8 {
    if !value.is_finite() {
        return 0;
    }
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Why a colour text was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContrastError {
    /// The text is empty.
    Empty,
    /// The text does not start with a hash sign.
    MissingHash,
    /// The text is longer than [`MAX_HEX_TEXT_LEN`] bytes.
    TooLong,
    /// The text holds a space, another whitespace character or a control
    /// character.
    ForbiddenCharacter,
    /// The text holds a character that is not a hexadecimal digit.
    NotHex,
    /// The text holds neither 3 nor 6 hexadecimal digits.
    WrongLength,
}

impl ContrastError {
    /// Every error, for tests and documentation.
    pub const ALL: [ContrastError; 6] = [
        ContrastError::Empty,
        ContrastError::MissingHash,
        ContrastError::TooLong,
        ContrastError::ForbiddenCharacter,
        ContrastError::NotHex,
        ContrastError::WrongLength,
    ];

    /// A stable snake_case code, for logs and tests.
    pub fn code(&self) -> &'static str {
        match self {
            ContrastError::Empty => "empty_text",
            ContrastError::MissingHash => "missing_hash",
            ContrastError::TooLong => "text_too_long",
            ContrastError::ForbiddenCharacter => "forbidden_character",
            ContrastError::NotHex => "not_hexadecimal",
            ContrastError::WrongLength => "wrong_length",
        }
    }
}

impl fmt::Display for ContrastError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ContrastError::Empty => write!(f, "the colour text is empty"),
            ContrastError::MissingHash => {
                write!(f, "the colour text does not start with a hash sign")
            }
            ContrastError::TooLong => write!(
                f,
                "the colour text is longer than {} bytes",
                MAX_HEX_TEXT_LEN
            ),
            ContrastError::ForbiddenCharacter => write!(
                f,
                "the colour text holds a space, another whitespace character or a control character"
            ),
            ContrastError::NotHex => write!(
                f,
                "the colour text holds a character that is not a hexadecimal digit"
            ),
            ContrastError::WrongLength => {
                write!(f, "the colour text needs 3 or 6 hexadecimal digits")
            }
        }
    }
}

impl std::error::Error for ContrastError {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A colour that is known to parse.
    fn hex(text: &str) -> Rgb {
        match parse_hex(text) {
            Ok(color) => color,
            Err(error) => panic!("{text} should parse, got {error}"),
        }
    }

    /// The channel (0 red, 1 green, 2 blue) with the highest value.
    fn dominant(color: Rgb) -> u8 {
        if color.r >= color.g && color.r >= color.b {
            0
        } else if color.g >= color.b {
            1
        } else {
            2
        }
    }

    #[test]
    fn black_on_white_is_the_full_contrast() {
        let ratio = contrast_ratio(Rgb::BLACK, Rgb::WHITE);
        assert_eq!(ratio.to_bits(), 21.0f64.to_bits(), "{ratio}");
        // The order of the pair does not matter.
        let turned = contrast_ratio(Rgb::WHITE, Rgb::BLACK);
        assert_eq!(turned.to_bits(), 21.0f64.to_bits(), "{turned}");
        assert_eq!(grade(ratio), ContrastGrade::Aaa);
        // Luminance runs from exactly 0 to 1.
        assert_eq!(relative_luminance(Rgb::BLACK).to_bits(), 0.0f64.to_bits());
        assert!((relative_luminance(Rgb::WHITE) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn one_colour_on_itself_has_no_contrast() {
        let colors = [
            Rgb::BLACK,
            Rgb::WHITE,
            Rgb::new(118, 118, 118),
            Rgb::new(12, 200, 90),
        ];
        for color in colors {
            let ratio = contrast_ratio(color, color);
            assert_eq!(ratio.to_bits(), 1.0f64.to_bits(), "{color:?}");
            assert_eq!(grade(ratio), ContrastGrade::Fail);
        }
    }

    #[test]
    fn known_pairs_match_the_published_ratios() {
        // The grey levels the guidelines quote against white.
        let aa = contrast_ratio(hex("#767676"), Rgb::WHITE);
        assert!((aa - 4.54).abs() < 0.01, "{aa}");
        assert_eq!(grade(aa), ContrastGrade::Aa);

        let aaa = contrast_ratio(hex("#595959"), Rgb::WHITE);
        assert!((aaa - 7.0).abs() < 0.01, "{aaa}");
        assert_eq!(grade(aaa), ContrastGrade::Aaa);

        let large = contrast_ratio(hex("#949494"), Rgb::WHITE);
        assert!((large - 3.03).abs() < 0.01, "{large}");
        assert_eq!(grade(large), ContrastGrade::AaLarge);

        // The same grey on black just misses the large text level.
        let dark = contrast_ratio(hex("#595959"), Rgb::BLACK);
        assert!(dark > 2.9 && dark < AA_LARGE, "{dark}");
        assert_eq!(grade(dark), ContrastGrade::Fail);
    }

    #[test]
    fn the_grade_passes_exactly_at_the_thresholds() {
        assert_eq!(grade(AAA_NORMAL), ContrastGrade::Aaa);
        assert_eq!(grade(AA_NORMAL), ContrastGrade::Aa);
        assert_eq!(grade(AA_LARGE), ContrastGrade::AaLarge);
        assert_eq!(grade(AAA_NORMAL - 0.001), ContrastGrade::Aa);
        assert_eq!(grade(AA_NORMAL - 0.001), ContrastGrade::AaLarge);
        assert_eq!(grade(AA_LARGE - 0.001), ContrastGrade::Fail);
        assert_eq!(grade(21.0), ContrastGrade::Aaa);
        assert_eq!(grade(1.0), ContrastGrade::Fail);
        assert_eq!(grade(f64::NAN), ContrastGrade::Fail);
        // The codes are stable and every grade is listed once.
        assert_eq!(ContrastGrade::Aaa.code(), "aaa");
        assert_eq!(ContrastGrade::Aa.code(), "aa");
        assert_eq!(ContrastGrade::AaLarge.code(), "aa_large");
        assert_eq!(ContrastGrade::Fail.code(), "fail");
        assert!(ContrastGrade::Aaa.passes());
        assert!(!ContrastGrade::Fail.passes());
        assert_eq!(ContrastGrade::ALL.len(), 4);
    }

    #[test]
    fn the_shorthand_is_the_long_form_in_any_case() {
        assert_eq!(parse_hex("#abc"), parse_hex("#aabbcc"));
        assert_eq!(parse_hex("#ABC"), parse_hex("#AABBCC"));
        assert_eq!(parse_hex("#AbC"), Ok(Rgb::new(170, 187, 204)));
        assert_eq!(parse_hex("#f80"), Ok(Rgb::new(255, 136, 0)));
        assert_eq!(parse_hex("#ff8000"), Ok(Rgb::new(255, 128, 0)));
        assert_eq!(Rgb::parse("#FF8000"), parse_hex("#ff8000"));
    }

    #[test]
    fn bad_colour_text_is_refused_with_its_own_error() {
        assert_eq!(parse_hex(""), Err(ContrastError::Empty));
        assert_eq!(parse_hex("ffffff"), Err(ContrastError::MissingHash));
        assert_eq!(parse_hex("#ff"), Err(ContrastError::WrongLength));
        assert_eq!(parse_hex("#ffff"), Err(ContrastError::WrongLength));
        assert_eq!(parse_hex("#12345"), Err(ContrastError::WrongLength));
        assert_eq!(parse_hex("#gggggg"), Err(ContrastError::NotHex));
        assert_eq!(parse_hex("#\u{4e2d}\u{6587}"), Err(ContrastError::NotHex));
        assert_eq!(parse_hex("#ff ff"), Err(ContrastError::ForbiddenCharacter));
        assert_eq!(parse_hex("#ff\u{7}fff"), Err(ContrastError::ForbiddenCharacter));
        assert_eq!(parse_hex("#ffffff\n"), Err(ContrastError::TooLong));
        assert_eq!(parse_hex("#ffffffff"), Err(ContrastError::TooLong));
    }

    #[test]
    fn a_colour_goes_to_hex_and_back() {
        let color = Rgb::new(255, 128, 0);
        assert_eq!(color.to_hex(), "#ff8000");
        assert_eq!(parse_hex(&color.to_hex()), Ok(color));
        assert_eq!(Rgb::WHITE.to_hex(), "#ffffff");
        assert_eq!(Rgb::BLACK.to_hex(), "#000000");
        assert_eq!(Rgb::new(0, 9, 26).to_hex(), "#00091a");
    }

    #[test]
    fn the_report_holds_the_pair_and_summarises_in_one_line() {
        let foreground = hex("#767676");
        let background = Rgb::WHITE;
        let study = report(foreground, background);
        assert_eq!(study.foreground, foreground);
        assert_eq!(study.background, background);
        assert_eq!(study.grade, ContrastGrade::Aa);
        let expected = contrast_ratio(foreground, background);
        assert!((study.ratio - expected).abs() < 1e-12);

        let line = study.summary();
        assert!(!line.contains('\n'), "{line}");
        assert!(line.contains("#767676") && line.contains("#ffffff"), "{line}");
        assert!(line.contains("aa"), "{line}");
        assert!(line.len() <= 80, "{line}");
        // The same pair always reads the same way.
        assert_eq!(report(foreground, background).summary(), line);
    }

    #[test]
    fn a_suggestion_reaches_the_target_and_agrees_with_its_grade() {
        let foreground = hex("#999999");
        let Some(suggestion) = suggest_foreground(foreground, Rgb::WHITE, ContrastTarget::Aa)
        else {
            panic!("a suggestion was expected");
        };
        assert!(suggestion.ratio >= AA_NORMAL, "{}", suggestion.ratio);
        assert_eq!(suggestion.grade, grade(suggestion.ratio));
        assert_eq!(suggestion.grade, ContrastGrade::Aa);
        assert!(suggestion.color != foreground);
        let check = contrast_ratio(suggestion.color, Rgb::WHITE);
        assert!((check - suggestion.ratio).abs() < 1e-12, "{check}");
        // The large text target is met by a lighter colour than the
        // normal text one, or by the same.
        let large = suggest_foreground(foreground, Rgb::WHITE, ContrastTarget::AaLarge);
        assert!(large.is_some());
        assert_eq!(ContrastTarget::Aa.ratio(), AA_NORMAL);
        assert_eq!(ContrastTarget::AaLarge.ratio(), AA_LARGE);
        assert_eq!(ContrastTarget::Aa.code(), "aa");
        assert_eq!(ContrastTarget::AaLarge.code(), "aa_large");
    }

    #[test]
    fn the_suggestion_is_the_smallest_step_that_passes() {
        let foreground = hex("#999999");
        let background = Rgb::WHITE;
        let Some(suggestion) = suggest_foreground(foreground, background, ContrastTarget::Aa)
        else {
            panic!("a suggestion was expected");
        };
        let (hue, saturation, from) = to_hsl(foreground);
        let (_, _, to) = to_hsl(suggestion.color);
        // One step back towards the colour asked about is still short.
        let closer = if to < from {
            to + LIGHTNESS_STEP
        } else {
            to - LIGHTNESS_STEP
        };
        let nearer = from_hsl(hue, saturation, closer);
        let short = contrast_ratio(nearer, background);
        assert!(short < AA_NORMAL, "{short}");
        // And the answer never travels further than the bound allows.
        let bound = LIGHTNESS_STEP * f64::from(MAX_SUGGESTION_STEPS) + 0.01;
        assert!((to - from).abs() <= bound, "{} {}", to, from);
    }

    #[test]
    fn the_suggestion_keeps_the_hue() {
        let foreground = hex("#4a90d9");
        let Some(suggestion) = suggest_foreground(foreground, Rgb::WHITE, ContrastTarget::Aa)
        else {
            panic!("a suggestion was expected");
        };
        let color = suggestion.color;
        // The channel order and the dominant channel stay where they were.
        assert!(color.r < color.g && color.g < color.b, "{color:?}");
        assert_eq!(dominant(foreground), dominant(color));
        // Hue and saturation barely move.
        let (hue_from, saturation_from, _) = to_hsl(foreground);
        let (hue_to, saturation_to, _) = to_hsl(color);
        assert!((hue_from - hue_to).abs() < 2.0, "{hue_from} {hue_to}");
        let moved = (saturation_from - saturation_to).abs();
        assert!(moved < 0.05, "{moved}");

        // A warm colour on black goes the other way and keeps its order.
        let warm = hex("#c04020");
        let Some(other) = suggest_foreground(warm, Rgb::BLACK, ContrastTarget::Aa) else {
            panic!("a suggestion was expected");
        };
        assert!(other.color.r > other.color.g && other.color.g > other.color.b);
        assert_eq!(dominant(warm), dominant(other.color));
    }

    #[test]
    fn a_pair_that_already_passes_gets_no_suggestion() {
        assert!(suggest_foreground(hex("#767676"), Rgb::WHITE, ContrastTarget::Aa).is_none());
        assert!(suggest_foreground(Rgb::BLACK, Rgb::WHITE, ContrastTarget::AaLarge).is_none());
        // A pair that meets only the large text level is offered a change
        // for the normal text level and none for the large one.
        let grey = hex("#949494");
        assert!(suggest_foreground(grey, Rgb::WHITE, ContrastTarget::AaLarge).is_none());
        assert!(suggest_foreground(grey, Rgb::WHITE, ContrastTarget::Aa).is_some());
    }

    #[test]
    fn a_target_no_colour_in_the_bound_reaches_gives_nothing() {
        let background = hex("#757575");
        let foreground = hex("#808080");
        assert!(contrast_ratio(foreground, background) < AA_NORMAL);
        // The whole range the search may reach is still too close to the
        // background: black and white would pass, but not from here.
        for darker in [true, false] {
            let edge = shifted(foreground, darker, MAX_SUGGESTION_STEPS);
            let Some(edge) = edge else {
                panic!("the bound should still hold a colour");
            };
            let ratio = contrast_ratio(edge, background);
            assert!(ratio < AA_NORMAL, "{ratio}");
        }
        assert!(suggest_foreground(foreground, background, ContrastTarget::Aa).is_none());
    }

    #[test]
    fn the_error_codes_are_unique_and_the_messages_are_english() {
        let mut codes: Vec<&str> = Vec::new();
        for error in ContrastError::ALL {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(
                code.chars().all(|ch| ch.is_ascii_lowercase() || ch == '_'),
                "{code}"
            );
            assert!(!codes.contains(&code), "{code}");
            codes.push(code);
            let text = error.to_string();
            assert!(!text.is_empty());
            assert!(text.is_ascii(), "{text}");
            // The refused text never comes back.
            assert!(!text.contains('#'), "{text}");
            let as_error: &dyn std::error::Error = &error;
            assert!(std::error::Error::source(as_error).is_none());
        }
        assert_eq!(codes.len(), ContrastError::ALL.len());
        assert_eq!(ContrastError::MissingHash.code(), "missing_hash");
        assert_eq!(
            ContrastError::WrongLength.to_string(),
            "the colour text needs 3 or 6 hexadecimal digits"
        );
    }

    #[test]
    fn extreme_input_never_panics() {
        let colors = [
            Rgb::BLACK,
            Rgb::WHITE,
            Rgb::new(1, 1, 1),
            Rgb::new(254, 254, 254),
            Rgb::new(255, 0, 0),
            Rgb::new(0, 255, 0),
            Rgb::new(0, 0, 255),
            Rgb::new(118, 118, 118),
        ];
        for foreground in colors {
            for background in colors {
                let ratio = contrast_ratio(foreground, background);
                assert!(!ratio.is_nan());
                assert!((1.0..=21.0).contains(&ratio), "{ratio}");
                assert!(!report(foreground, background).summary().is_empty());
                for target in ContrastTarget::ALL {
                    if let Some(suggestion) = suggest_foreground(foreground, background, target) {
                        assert!(suggestion.ratio >= target.ratio());
                        assert_eq!(suggestion.grade, grade(suggestion.ratio));
                        assert!(suggestion.grade.passes());
                    }
                }
            }
        }
        // Nonsense text of every shape is refused, never a panic.
        for text in [
            "",
            "#",
            "##",
            "#1",
            "#12",
            "#1234",
            "#12345",
            "#1234567",
            "\u{0}",
            "#\u{0}\u{0}\u{0}",
            "#  ",
            "0xffffff",
            "#+12345",
        ] {
            assert!(parse_hex(text).is_err(), "{text:?}");
        }
        let long = "#".repeat(4096);
        assert!(parse_hex(&long).is_err());
    }
}
