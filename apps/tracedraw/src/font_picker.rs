//! Text panel font picker rules (E81, issue #298).
//!
//! This module is pure logic. It models the list of fonts a text panel shows,
//! the recently used and favourite sets that sit above the full catalogue,
//! the name search, the availability flag, the preview sample and the bounded
//! rows a picker widget paints. It keeps no drawing and no interface: a host
//! builds a [`FontPicker`] from a bounded catalogue it already has, asks it
//! what to show, and turns a chosen key back into a font on its own.
//!
//! Nothing here reads the system fonts. The catalogue arrives from the host
//! as [`FontFace`] values; this module never opens a file, the clock, the
//! environment, the network or a thread, so it compiles for the browser build
//! as it stands. Picking a face is a host action: the host applies the font to
//! the text itself, as one edit with one undo step, after the user asks for it.
//! This module never changes a document.
//!
//! The rules, in short:
//!
//! - a face is a family name plus a [`FontStyle`]; the pair is its unique key;
//! - the catalogue is bounded by [`MAX_FONTS`], the family name by
//!   [`MAX_FAMILY_CHARS`], the preview sample by [`MAX_PREVIEW_CHARS`] and the
//!   search text by [`MAX_QUERY_CHARS`];
//! - the search is ASCII case-insensitive and matches a Chinese substring on
//!   the family name, and returns at most [`MAX_RESULTS`] faces;
//! - the recent set keeps the last [`MAX_RECENT`] keys, most recent first,
//!   without duplicates, so a repeat use moves a key back to the front;
//! - the visible rows put favourites first, then recent, then the rest of the
//!   catalogue, each key once, when the filter is [`FontFilter::All`].

// Retain the full surface for hosts and tests that exercise it directly.
#![allow(dead_code)]

use std::collections::HashSet;
use std::fmt;

/// The most faces a catalogue may hold.
pub const MAX_FONTS: usize = 256;
/// The most keys the recent set keeps.
pub const MAX_RECENT: usize = 8;
/// The most faces a search returns.
pub const MAX_RESULTS: usize = 32;
/// The longest search text, in characters, that is looked at.
pub const MAX_QUERY_CHARS: usize = 40;
/// The longest preview sample, in characters.
pub const MAX_PREVIEW_CHARS: usize = 40;
/// The longest family name, in characters.
pub const MAX_FAMILY_CHARS: usize = 80;

/// The sample the preview shows before the host sets its own. It is ASCII and
/// Chinese only, short and valid under [`MAX_PREVIEW_CHARS`].
pub const DEFAULT_PREVIEW: &str = "AaBbCc 0123 字体预览";

/// The character between the family name and the style code in a key. A
/// family name never holds a control character, so this unit separator cannot
/// appear inside one and the key is unambiguous.
const KEY_SEPARATOR: char = '\u{1f}';

/// Whether `ch` is a CJK unified ideograph, the Chinese range the preview and
/// the family name may hold.
fn is_cjk(ch: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&ch)
}

/// The weight and slant of a face. The four combinations a simple text panel
/// offers, each with a stable snake_case code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontStyle {
    /// Upright, normal weight.
    Regular,
    /// Upright, bold weight.
    Bold,
    /// Slanted, normal weight.
    Italic,
    /// Slanted, bold weight.
    BoldItalic,
}

impl FontStyle {
    /// Every style, in the order a menu lists them.
    pub const ALL: [FontStyle; 4] = [
        FontStyle::Regular,
        FontStyle::Bold,
        FontStyle::Italic,
        FontStyle::BoldItalic,
    ];

    /// A stable snake_case code, for logs, tests and keys.
    pub fn code(self) -> &'static str {
        match self {
            FontStyle::Regular => "regular",
            FontStyle::Bold => "bold",
            FontStyle::Italic => "italic",
            FontStyle::BoldItalic => "bold_italic",
        }
    }
}

/// One font a picker may show: a family name, a style and whether the host can
/// actually use it now.
///
/// The fields are private so a face always comes from [`FontFace::new`], which
/// bounds the family name. A catalogue built from a list of faces validates
/// each one again, so a face built some other way is refused too.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontFace {
    family: String,
    style: FontStyle,
    available: bool,
}

impl FontFace {
    /// A face with the given family, style and availability.
    ///
    /// The family name must not be empty, must be at most [`MAX_FAMILY_CHARS`]
    /// characters and must hold no control character; anything else is
    /// refused with its own [`FontError`]. A Chinese family name is fine.
    pub fn new(
        family: impl Into<String>,
        style: FontStyle,
        available: bool,
    ) -> Result<FontFace, FontError> {
        let candidate = FontFace {
            family: family.into(),
            style,
            available,
        };
        candidate.validate()?;
        Ok(candidate)
    }

    /// The family name as written.
    pub fn family(&self) -> &str {
        &self.family
    }

    /// The weight and slant.
    pub fn style(&self) -> FontStyle {
        self.style
    }

    /// Whether the host can use this face now.
    pub fn available(&self) -> bool {
        self.available
    }

    /// The unique key of the face: its family name and style code, joined by a
    /// separator that the family name cannot hold.
    pub fn key(&self) -> String {
        let mut key = String::with_capacity(self.family.len() + 1 + self.style.code().len());
        key.push_str(&self.family);
        key.push(KEY_SEPARATOR);
        key.push_str(self.style.code());
        key
    }

    /// Whether the family name is inside the bounds. A face from
    /// [`FontFace::new`] always passes; the check runs again when a catalogue
    /// is built, as a guard against a face made another way.
    fn validate(&self) -> Result<(), FontError> {
        if self.family.is_empty() {
            return Err(FontError::EmptyFamily);
        }
        let mut count = 0usize;
        for ch in self.family.chars() {
            count += 1;
            if count > MAX_FAMILY_CHARS {
                return Err(FontError::FamilyTooLong);
            }
            if ch.is_control() {
                return Err(FontError::ForbiddenFamilyCharacter);
            }
        }
        Ok(())
    }
}

/// Which rows the picker shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontFilter {
    /// Favourites first, then recent, then the rest of the catalogue.
    All,
    /// The recent set, most recent first.
    Recent,
    /// The favourite set, in the order they were favourited.
    Favourites,
    /// The faces the host can use now, in catalogue order.
    Available,
}

impl FontFilter {
    /// Every filter, in the order a control offers them.
    pub const ALL: [FontFilter; 4] = [
        FontFilter::All,
        FontFilter::Recent,
        FontFilter::Favourites,
        FontFilter::Available,
    ];

    /// A stable snake_case code, for logs, tests and the interface.
    pub fn code(self) -> &'static str {
        match self {
            FontFilter::All => "all",
            FontFilter::Recent => "recent",
            FontFilter::Favourites => "favourites",
            FontFilter::Available => "available",
        }
    }
}

/// A catalogue of faces with its recent set, favourite set, current selection
/// and preview sample.
///
/// The catalogue itself never changes after [`FontPicker::new`]. The recent
/// set, the favourite set, the selection and the preview change only through
/// the methods below, each of which either keeps the bounds or refuses the
/// input with a [`FontError`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontPicker {
    faces: Vec<FontFace>,
    recent: Vec<String>,
    favourites: Vec<String>,
    selected: Option<String>,
    preview: String,
}

impl FontPicker {
    /// A picker over `faces`.
    ///
    /// The list is refused with [`FontError::TooManyFonts`] when it holds more
    /// than [`MAX_FONTS`] faces, with [`FontError::DuplicateFont`] when two
    /// faces share a family and style, and with the matching [`FontError`]
    /// when a face is itself outside the bounds. The order of the list becomes
    /// the catalogue order that the search and the rows follow.
    pub fn new(faces: Vec<FontFace>) -> Result<FontPicker, FontError> {
        if faces.len() > MAX_FONTS {
            return Err(FontError::TooManyFonts);
        }
        let mut seen: HashSet<String> = HashSet::with_capacity(faces.len());
        for face in &faces {
            face.validate()?;
            if !seen.insert(face.key()) {
                return Err(FontError::DuplicateFont);
            }
        }
        Ok(FontPicker {
            faces,
            recent: Vec::new(),
            favourites: Vec::new(),
            selected: None,
            preview: DEFAULT_PREVIEW.to_string(),
        })
    }

    /// How many faces the catalogue holds.
    pub fn face_count(&self) -> usize {
        self.faces.len()
    }

    /// The whole catalogue, in catalogue order.
    pub fn faces(&self) -> &[FontFace] {
        &self.faces
    }

    /// The face with `key`, if the catalogue holds it.
    fn face_for(&self, key: &str) -> Option<&FontFace> {
        self.faces.iter().find(|face| face.key() == key)
    }

    /// The faces whose family name holds `query`, in catalogue order, at most
    /// [`MAX_RESULTS`] of them.
    ///
    /// The match is ASCII case-insensitive and a Chinese substring on the
    /// family name, so `ari` finds `Arial` and `体` finds `宋体`. Only the
    /// family name is searched, never the style. The query is looked at up to
    /// [`MAX_QUERY_CHARS`] characters; an empty query matches every face.
    pub fn search(&self, query: &str) -> Vec<&FontFace> {
        let mut needle = String::with_capacity(query.len());
        for ch in query.chars().take(MAX_QUERY_CHARS) {
            needle.push(ch.to_ascii_lowercase());
        }
        let mut results: Vec<&FontFace> = Vec::new();
        for face in &self.faces {
            if results.len() >= MAX_RESULTS {
                break;
            }
            if name_matches(face.family(), &needle) {
                results.push(face);
            }
        }
        results
    }

    /// The recent faces, most recent first, without duplicates.
    pub fn recent(&self) -> Vec<&FontFace> {
        let mut rows: Vec<&FontFace> = Vec::new();
        for key in &self.recent {
            if let Some(face) = self.face_for(key) {
                rows.push(face);
            }
        }
        rows
    }

    /// Note that the face with `key` was just used.
    ///
    /// The key moves to the front of the recent set, a key already there moves
    /// rather than repeats, and the set stays at [`MAX_RECENT`] keys by
    /// dropping the least recent. A key not in the catalogue is refused with
    /// [`FontError::UnknownFont`].
    pub fn record_use(&mut self, key: &str) -> Result<(), FontError> {
        if self.face_for(key).is_none() {
            return Err(FontError::UnknownFont);
        }
        self.recent.retain(|existing| existing != key);
        self.recent.insert(0, key.to_string());
        if self.recent.len() > MAX_RECENT {
            self.recent.truncate(MAX_RECENT);
        }
        Ok(())
    }

    /// The favourite faces, in the order they were favourited.
    pub fn favourites(&self) -> Vec<&FontFace> {
        let mut rows: Vec<&FontFace> = Vec::new();
        for key in &self.favourites {
            if let Some(face) = self.face_for(key) {
                rows.push(face);
            }
        }
        rows
    }

    /// Whether the face with `key` is a favourite. A key not in the catalogue
    /// is not a favourite.
    pub fn is_favourite(&self, key: &str) -> bool {
        self.favourites.iter().any(|existing| existing == key)
    }

    /// Toggle the favourite state of the face with `key`, and give the new
    /// state: `true` when it is now a favourite, `false` when it is not. A key
    /// not in the catalogue is refused with [`FontError::UnknownFont`].
    pub fn toggle_favourite(&mut self, key: &str) -> Result<bool, FontError> {
        if self.face_for(key).is_none() {
            return Err(FontError::UnknownFont);
        }
        if let Some(index) = self.favourites.iter().position(|existing| existing == key) {
            self.favourites.remove(index);
            Ok(false)
        } else {
            self.favourites.push(key.to_string());
            Ok(true)
        }
    }

    /// Whether the host can use the face with `key` now. A key not in the
    /// catalogue is refused with [`FontError::UnknownFont`].
    pub fn available(&self, key: &str) -> Result<bool, FontError> {
        match self.face_for(key) {
            Some(face) => Ok(face.available),
            None => Err(FontError::UnknownFont),
        }
    }

    /// Choose the face with `key`. A key not in the catalogue is refused with
    /// [`FontError::UnknownFont`] and the selection does not change.
    pub fn selected(&mut self, key: &str) -> Result<(), FontError> {
        if self.face_for(key).is_none() {
            return Err(FontError::UnknownFont);
        }
        self.selected = Some(key.to_string());
        Ok(())
    }

    /// The key of the current selection, if any.
    pub fn selected_key(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// The current selection, if any.
    pub fn selected_face(&self) -> Option<&FontFace> {
        match &self.selected {
            Some(key) => self.face_for(key),
            None => None,
        }
    }

    /// The current preview sample.
    pub fn preview_text(&self) -> &str {
        &self.preview
    }

    /// Replace the preview sample.
    ///
    /// The sample must not be empty, must be at most [`MAX_PREVIEW_CHARS`]
    /// characters and may hold only printable ASCII, the space and Chinese
    /// ideographs. Anything else is refused with its own [`FontError`] and the
    /// sample does not change.
    pub fn set_preview(&mut self, sample: &str) -> Result<(), FontError> {
        validate_preview(sample)?;
        self.preview = sample.to_string();
        Ok(())
    }

    /// The rows the picker shows for `filter`.
    ///
    /// [`FontFilter::All`] combines the sets: favourites in the order they
    /// were favourited, then recent, most recent first, then the rest of the
    /// catalogue, each key once. The other filters give just their own set, in
    /// the same per-set order.
    pub fn visible_rows(&self, filter: FontFilter) -> Vec<&FontFace> {
        match filter {
            FontFilter::All => self.all_rows(),
            FontFilter::Recent => self.recent(),
            FontFilter::Favourites => self.favourites(),
            FontFilter::Available => self
                .faces
                .iter()
                .filter(|face| face.available)
                .collect(),
        }
    }

    /// Favourites, then recent, then the rest of the catalogue, each key once.
    fn all_rows(&self) -> Vec<&FontFace> {
        let mut rows: Vec<&FontFace> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for key in &self.favourites {
            if let Some(face) = self.face_for(key) {
                if seen.insert(key.clone()) {
                    rows.push(face);
                }
            }
        }
        for key in &self.recent {
            if let Some(face) = self.face_for(key) {
                if seen.insert(key.clone()) {
                    rows.push(face);
                }
            }
        }
        for face in &self.faces {
            if seen.insert(face.key()) {
                rows.push(face);
            }
        }
        rows
    }
}

/// Whether `family` holds `needle`, ASCII case-insensitively and as a Chinese
/// substring. An empty needle matches every family.
fn name_matches(family: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let mut lowered = String::with_capacity(family.len());
    for ch in family.chars() {
        lowered.push(ch.to_ascii_lowercase());
    }
    lowered.contains(needle)
}

/// Whether `sample` is a valid preview: not empty, at most
/// [`MAX_PREVIEW_CHARS`] characters, and only printable ASCII, the space and
/// Chinese ideographs.
fn validate_preview(sample: &str) -> Result<(), FontError> {
    if sample.is_empty() {
        return Err(FontError::EmptyPreview);
    }
    let mut count = 0usize;
    for ch in sample.chars() {
        count += 1;
        if count > MAX_PREVIEW_CHARS {
            return Err(FontError::PreviewTooLong);
        }
        let allowed = ch == ' ' || ch.is_ascii_graphic() || is_cjk(ch);
        if !allowed {
            return Err(FontError::ForbiddenPreviewCharacter);
        }
    }
    Ok(())
}

/// Why a catalogue, a key or a preview sample was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontError {
    /// The family name is empty.
    EmptyFamily,
    /// The family name is longer than [`MAX_FAMILY_CHARS`] characters.
    FamilyTooLong,
    /// The family name holds a control character.
    ForbiddenFamilyCharacter,
    /// The catalogue holds more than [`MAX_FONTS`] faces.
    TooManyFonts,
    /// Two faces share a family and style.
    DuplicateFont,
    /// The key is not in the catalogue.
    UnknownFont,
    /// The preview sample is empty.
    EmptyPreview,
    /// The preview sample is longer than [`MAX_PREVIEW_CHARS`] characters.
    PreviewTooLong,
    /// The preview sample holds a character that is not printable ASCII, a
    /// space or a Chinese ideograph.
    ForbiddenPreviewCharacter,
}

impl FontError {
    /// Every error, for tests and documentation.
    pub const ALL: [FontError; 9] = [
        FontError::EmptyFamily,
        FontError::FamilyTooLong,
        FontError::ForbiddenFamilyCharacter,
        FontError::TooManyFonts,
        FontError::DuplicateFont,
        FontError::UnknownFont,
        FontError::EmptyPreview,
        FontError::PreviewTooLong,
        FontError::ForbiddenPreviewCharacter,
    ];

    /// A stable snake_case code, for logs and tests.
    pub fn code(&self) -> &'static str {
        match self {
            FontError::EmptyFamily => "empty_family",
            FontError::FamilyTooLong => "family_too_long",
            FontError::ForbiddenFamilyCharacter => "forbidden_family_character",
            FontError::TooManyFonts => "too_many_fonts",
            FontError::DuplicateFont => "duplicate_font",
            FontError::UnknownFont => "unknown_font",
            FontError::EmptyPreview => "empty_preview",
            FontError::PreviewTooLong => "preview_too_long",
            FontError::ForbiddenPreviewCharacter => "forbidden_preview_character",
        }
    }
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FontError::EmptyFamily => write!(f, "the font family is empty"),
            FontError::FamilyTooLong => {
                write!(f, "the font family is longer than {MAX_FAMILY_CHARS} characters")
            }
            FontError::ForbiddenFamilyCharacter => {
                write!(f, "the font family holds a control character")
            }
            FontError::TooManyFonts => {
                write!(f, "the font catalogue holds more than {MAX_FONTS} faces")
            }
            FontError::DuplicateFont => {
                write!(f, "the font catalogue repeats a family and style pair")
            }
            FontError::UnknownFont => write!(f, "the font key is not in the catalogue"),
            FontError::EmptyPreview => write!(f, "the preview sample is empty"),
            FontError::PreviewTooLong => {
                write!(f, "the preview sample is longer than {MAX_PREVIEW_CHARS} characters")
            }
            FontError::ForbiddenPreviewCharacter => write!(
                f,
                "the preview sample holds a character that is not printable ASCII, a space or a Chinese ideograph"
            ),
        }
    }
}

impl std::error::Error for FontError {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A face that is known to build.
    fn make_face(family: &str, style: FontStyle, available: bool) -> FontFace {
        match FontFace::new(family, style, available) {
            Ok(face) => face,
            Err(error) => panic!("{family:?} should build, got {error}"),
        }
    }

    /// A picker that is known to build.
    fn make_picker(faces: Vec<FontFace>) -> FontPicker {
        match FontPicker::new(faces) {
            Ok(font_picker) => font_picker,
            Err(error) => panic!("the catalogue should build, got {error}"),
        }
    }

    /// The family names of `rows`, in order.
    fn family_list(rows: &[&FontFace]) -> Vec<String> {
        rows.iter().map(|row| row.family().to_string()).collect()
    }

    #[test]
    fn build_refuses_an_invalid_family() {
        let empty = FontFace {
            family: String::new(),
            style: FontStyle::Regular,
            available: true,
        };
        assert_eq!(FontPicker::new(vec![empty]).err(), Some(FontError::EmptyFamily));

        let long = FontFace {
            family: "a".repeat(MAX_FAMILY_CHARS + 1),
            style: FontStyle::Regular,
            available: true,
        };
        assert_eq!(FontPicker::new(vec![long]).err(), Some(FontError::FamilyTooLong));

        let control = FontFace {
            family: "Ari\u{7}al".to_string(),
            style: FontStyle::Regular,
            available: true,
        };
        assert_eq!(
            FontPicker::new(vec![control]).err(),
            Some(FontError::ForbiddenFamilyCharacter)
        );

        // The constructor refuses the same inputs.
        assert!(FontFace::new("", FontStyle::Regular, true).is_err());
        assert!(FontFace::new("a".repeat(MAX_FAMILY_CHARS + 1), FontStyle::Regular, true).is_err());
        assert!(FontFace::new("Ari\u{7}al", FontStyle::Regular, true).is_err());
        // A Chinese family name is fine.
        assert!(FontFace::new("字体", FontStyle::Regular, true).is_ok());
    }

    #[test]
    fn build_refuses_a_duplicate_key() {
        let first = make_face("Arial", FontStyle::Regular, true);
        let second = make_face("Arial", FontStyle::Regular, false);
        assert_eq!(
            FontPicker::new(vec![first, second]).err(),
            Some(FontError::DuplicateFont)
        );

        // The same family with a different style is a different key.
        let regular = make_face("Arial", FontStyle::Regular, true);
        let bold = make_face("Arial", FontStyle::Bold, true);
        let catalogue = make_picker(vec![regular, bold]);
        assert_eq!(catalogue.face_count(), 2);
    }

    #[test]
    fn build_refuses_too_many_faces() {
        let mut faces: Vec<FontFace> = Vec::new();
        for index in 0..=MAX_FONTS {
            faces.push(make_face(&format!("Font{index}"), FontStyle::Regular, true));
        }
        assert_eq!(FontPicker::new(faces).err(), Some(FontError::TooManyFonts));
    }

    #[test]
    fn search_matches_ascii_case_insensitively_and_chinese() {
        let catalogue = make_picker(vec![
            make_face("Arial", FontStyle::Regular, true),
            make_face("Helvetica", FontStyle::Bold, true),
            make_face("宋体", FontStyle::Regular, true),
            make_face("黑体", FontStyle::Bold, true),
        ]);

        assert_eq!(family_list(&catalogue.search("arial")), vec!["Arial".to_string()]);
        assert_eq!(family_list(&catalogue.search("ARIAL")), vec!["Arial".to_string()]);
        assert_eq!(
            family_list(&catalogue.search("体")),
            vec!["宋体".to_string(), "黑体".to_string()]
        );
        // Only the family is searched: a style word matches no family.
        assert!(catalogue.search("bold").is_empty());
        assert!(catalogue.search("missing").is_empty());
        // An empty query matches every face.
        assert_eq!(catalogue.search("").len(), 4);
    }

    #[test]
    fn search_results_are_bounded() {
        let mut faces: Vec<FontFace> = Vec::new();
        for index in 0..(MAX_RESULTS + 5) {
            faces.push(make_face(&format!("Fam{index}"), FontStyle::Regular, true));
        }
        let catalogue = make_picker(faces);
        let hits = catalogue.search("fam");
        assert_eq!(hits.len(), MAX_RESULTS);
    }

    #[test]
    fn recent_is_most_recent_first_without_duplicates() {
        let face_a = make_face("A", FontStyle::Regular, true);
        let face_b = make_face("B", FontStyle::Regular, true);
        let face_c = make_face("C", FontStyle::Regular, true);
        let key_a = face_a.key();
        let key_b = face_b.key();
        let key_c = face_c.key();
        let mut catalogue = make_picker(vec![face_a, face_b, face_c]);

        assert!(catalogue.record_use(&key_b).is_ok());
        assert!(catalogue.record_use(&key_a).is_ok());
        assert!(catalogue.record_use(&key_c).is_ok());
        assert_eq!(family_list(&catalogue.recent()), vec!["C", "A", "B"]);

        // Using A again moves it to the front, it does not repeat.
        assert!(catalogue.record_use(&key_a).is_ok());
        assert_eq!(family_list(&catalogue.recent()), vec!["A", "C", "B"]);
        assert_eq!(catalogue.recent().len(), 3);
    }

    #[test]
    fn recent_is_bounded() {
        let mut faces: Vec<FontFace> = Vec::new();
        for index in 0..(MAX_RECENT + 3) {
            faces.push(make_face(&format!("R{index}"), FontStyle::Regular, true));
        }
        let keys: Vec<String> = faces.iter().map(|face| face.key()).collect();
        let mut catalogue = make_picker(faces);
        for key in &keys {
            assert!(catalogue.record_use(key).is_ok());
        }
        assert_eq!(catalogue.recent().len(), MAX_RECENT);
        // The newest key is first, the oldest uses have dropped out.
        let first = catalogue.recent().first().map(|face| face.family().to_string());
        assert_eq!(first, Some(format!("R{}", MAX_RECENT + 2)));
        // No duplicates survived the bound.
        let mut seen: Vec<String> = Vec::new();
        for row in catalogue.recent() {
            let family = row.family().to_string();
            assert!(!seen.contains(&family), "{family}");
            seen.push(family);
        }
    }

    #[test]
    fn favourites_toggle_on_and_off() {
        let face_a = make_face("A", FontStyle::Regular, true);
        let face_b = make_face("B", FontStyle::Regular, true);
        let key_a = face_a.key();
        let mut catalogue = make_picker(vec![face_a, face_b]);

        assert_eq!(catalogue.toggle_favourite(&key_a), Ok(true));
        assert!(catalogue.is_favourite(&key_a));
        assert_eq!(family_list(&catalogue.favourites()), vec!["A".to_string()]);

        assert_eq!(catalogue.toggle_favourite(&key_a), Ok(false));
        assert!(!catalogue.is_favourite(&key_a));
        assert!(catalogue.favourites().is_empty());
    }

    #[test]
    fn availability_flag_and_filter() {
        let present = make_face("A", FontStyle::Regular, true);
        let absent = make_face("B", FontStyle::Bold, false);
        let key_present = present.key();
        let key_absent = absent.key();
        let catalogue = make_picker(vec![present, absent]);

        assert_eq!(catalogue.available(&key_present), Ok(true));
        assert_eq!(catalogue.available(&key_absent), Ok(false));
        assert_eq!(
            family_list(&catalogue.visible_rows(FontFilter::Available)),
            vec!["A".to_string()]
        );
    }

    #[test]
    fn preview_bounds_and_character_rules() {
        let mut catalogue = make_picker(vec![make_face("A", FontStyle::Regular, true)]);
        assert_eq!(catalogue.preview_text(), DEFAULT_PREVIEW);

        assert!(catalogue.set_preview("Abc 汉字 123").is_ok());
        assert_eq!(catalogue.preview_text(), "Abc 汉字 123");

        assert_eq!(catalogue.set_preview(""), Err(FontError::EmptyPreview));
        let long = "a".repeat(MAX_PREVIEW_CHARS + 1);
        assert_eq!(catalogue.set_preview(&long), Err(FontError::PreviewTooLong));
        assert_eq!(
            catalogue.set_preview("bad\u{7}char"),
            Err(FontError::ForbiddenPreviewCharacter)
        );
        assert_eq!(
            catalogue.set_preview("smile \u{1f600}"),
            Err(FontError::ForbiddenPreviewCharacter)
        );
        // The default sample is itself valid and comes back unchanged.
        assert!(catalogue.set_preview(DEFAULT_PREVIEW).is_ok());
        assert_eq!(catalogue.preview_text(), DEFAULT_PREVIEW);
    }

    #[test]
    fn visible_rows_put_favourites_then_recent_then_the_rest() {
        let face_a = make_face("A", FontStyle::Regular, true);
        let face_b = make_face("B", FontStyle::Regular, true);
        let face_c = make_face("C", FontStyle::Regular, true);
        let face_d = make_face("D", FontStyle::Regular, true);
        let key_b = face_b.key();
        let key_c = face_c.key();
        let key_d = face_d.key();
        let mut catalogue = make_picker(vec![face_a, face_b, face_c, face_d]);

        assert!(catalogue.toggle_favourite(&key_c).is_ok());
        assert!(catalogue.record_use(&key_b).is_ok());
        assert!(catalogue.record_use(&key_d).is_ok());

        assert_eq!(
            family_list(&catalogue.visible_rows(FontFilter::All)),
            vec!["C", "D", "B", "A"]
        );
        assert_eq!(
            family_list(&catalogue.visible_rows(FontFilter::Recent)),
            vec!["D", "B"]
        );
        assert_eq!(
            family_list(&catalogue.visible_rows(FontFilter::Favourites)),
            vec!["C"]
        );
    }

    #[test]
    fn unknown_key_is_refused_and_selection_round_trips() {
        let face_a = make_face("A", FontStyle::Regular, true);
        let key_a = face_a.key();
        let mut catalogue = make_picker(vec![face_a]);
        let missing = "not-a-key";

        assert_eq!(catalogue.record_use(missing), Err(FontError::UnknownFont));
        assert_eq!(catalogue.available(missing), Err(FontError::UnknownFont));
        assert_eq!(catalogue.toggle_favourite(missing), Err(FontError::UnknownFont));
        assert_eq!(catalogue.selected(missing), Err(FontError::UnknownFont));
        assert!(catalogue.selected_key().is_none());
        assert!(catalogue.selected_face().is_none());

        assert!(catalogue.selected(&key_a).is_ok());
        assert_eq!(catalogue.selected_key(), Some(key_a.as_str()));
        assert_eq!(
            catalogue.selected_face().map(|face| face.family().to_string()),
            Some("A".to_string())
        );
    }

    #[test]
    fn error_codes_are_unique_and_messages_are_english() {
        let mut codes: Vec<&str> = Vec::new();
        for error in FontError::ALL {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(
                code.chars().all(|ch| ch.is_ascii_lowercase() || ch == '_'),
                "{code}"
            );
            assert!(!codes.contains(&code), "{code}");
            codes.push(code);

            let message = error.to_string();
            assert!(!message.is_empty());
            assert!(message.is_ascii(), "{message}");
            let as_error: &dyn std::error::Error = &error;
            assert!(std::error::Error::source(as_error).is_none());
        }
        assert_eq!(codes.len(), FontError::ALL.len());
        assert_eq!(FontError::UnknownFont.code(), "unknown_font");
        assert_eq!(FontError::EmptyFamily.to_string(), "the font family is empty");
    }

    #[test]
    fn extreme_input_never_panics() {
        let mut catalogue = make_picker(vec![
            make_face("A", FontStyle::Regular, true),
            make_face("B", FontStyle::Bold, false),
            make_face("字体", FontStyle::Italic, true),
        ]);

        // Long and odd queries never panic.
        assert!(catalogue.search(&"a".repeat(4096)).len() <= MAX_RESULTS);
        assert!(catalogue.search("").len() <= 3);
        let _ = catalogue.search("\u{0}\u{1f}\u{1f}");

        // Recording or favouriting an unknown key is refused, never a panic.
        for bad in ["", " ", "\u{0}", "not-a-key"] {
            assert!(catalogue.record_use(bad).is_err());
            assert!(catalogue.available(bad).is_err());
            assert!(catalogue.toggle_favourite(bad).is_err());
            assert!(catalogue.selected(bad).is_err());
        }

        // Extreme preview samples are refused, never a panic.
        assert!(catalogue.set_preview(&"a".repeat(4096)).is_err());
        assert!(catalogue.set_preview("").is_err());

        // Every filter returns rows without a panic and each key is non-empty.
        for filter in FontFilter::ALL {
            let rows = catalogue.visible_rows(filter);
            for row in &rows {
                assert!(!row.family().is_empty());
                assert!(!row.key().is_empty());
            }
        }
    }
}
