//! The shared save dialog template model (E168).
//!
//! The Save and Save As dialogs are the same window with the same parts: a
//! path line, a type/format list, a collapsible options section and a fixed
//! button row whose primary action sits last. This module is the single
//! template both dialogs derive from, so the two cannot drift apart. It is
//! built on the generic dialog skeleton in [`crate::dialog_model`] and reuses
//! the export format catalogue in [`crate::export_options`]; it is neither a
//! second skeleton nor a second format list.
//!
//! What it offers:
//! - [`SaveKind`]: `Save` and `SaveAs`, each with a stable snake_case id, an
//!   i18n label key and the ordered formats it offers.
//! - [`SaveOption`]: the format dependent options a save can carry, each with
//!   a stable id and a label key, offered only where the selected format
//!   supports it (read from the export format's own capabilities).
//! - [`SaveButton`]: the fixed button row, with the primary button always in
//!   the last position and never the destructive one.
//! - [`SaveDialogTemplate`]: the model itself, holding the kind, the
//!   directory, the file name, the selected format, the options section state
//!   and the enabled options. It formats a bounded path display, selects and
//!   validates the format, remembers the options section across format
//!   changes and validates the whole dialog.
//! - [`SaveError`]: the typed first-problem refusals, each with a unique
//!   snake_case code, an English [`Display`](std::fmt::Display) and
//!   [`std::error::Error`].
//!
//! Everything is pure logic: no interface, no file system, no environment,
//! no process, no clock, no thread, no network. The module only formats and
//! validates strings, so it compiles for wasm32. It never echoes the text a
//! caller passed: the path display is cut at a character boundary and the
//! errors carry fixed English messages that never repeat the value.

#![allow(dead_code)]

use std::fmt;

use crate::export_options::ExportFormat;

/// The most characters a file name may have before [`SaveError::NameTooLong`]
/// is reported.
pub const MAX_NAME_CHARS: usize = 120;

/// The most characters a whole path may have before [`SaveError::PathTooLong`]
/// is reported, and the most the path display keeps.
pub const MAX_PATH_CHARS: usize = 512;

/// An upper bound on the number of formats a save kind may offer.
pub const MAX_FORMATS: usize = 8;

/// An upper bound on the number of options a save may offer at once.
pub const MAX_OPTIONS: usize = 4;

/// The number of trailing directory characters a shortened path display keeps.
const DIR_TAIL_CHARS: usize = 48;

/// The separator the path display uses. It is a display character only; the
/// module never touches the file system, so it does not depend on the host's
/// separator.
const DISPLAY_SEPARATOR: char = '/';

/// The formats a quick Save offers, in the order the list shows them. This is
/// a compact subset of [`ExportFormat::ALL`]; the interface wires the exact
/// list later, the model only fixes its order and its bound.
static SAVE_FORMATS: [ExportFormat; 2] = [ExportFormat::Pdf, ExportFormat::Cdr];

/// The formats Save As offers: the full export catalogue, in its own order.
static SAVE_AS_FORMATS: [ExportFormat; 5] = [
    ExportFormat::Pdf,
    ExportFormat::Svg,
    ExportFormat::Png,
    ExportFormat::Tiff,
    ExportFormat::Cdr,
];

/// Which save dialog a template models. The kind decides the offered formats,
/// the dialog title key and the default format, so both dialogs are derived
/// from one set of rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SaveKind {
    /// The quick Save: writes over the current file.
    Save,
    /// Save As: writes to a new path with a chosen format.
    SaveAs,
}

impl SaveKind {
    /// Every kind, in a fixed order, for a table or a test.
    pub const ALL: [SaveKind; 2] = [SaveKind::Save, SaveKind::SaveAs];

    /// The kind as a stable snake_case id.
    pub fn id(self) -> &'static str {
        match self {
            SaveKind::Save => "save",
            SaveKind::SaveAs => "save_as",
        }
    }

    /// The kind for a stable id, or `None` for an unknown id.
    pub fn from_id(id: &str) -> Option<SaveKind> {
        SaveKind::ALL.iter().copied().find(|kind| kind.id() == id)
    }

    /// The i18n label key of the dialog title.
    pub fn label_key(self) -> &'static str {
        match self {
            SaveKind::Save => "dialog.save",
            SaveKind::SaveAs => "dialog.save_as",
        }
    }

    /// The ordered formats the kind offers.
    pub fn formats(self) -> &'static [ExportFormat] {
        match self {
            SaveKind::Save => SAVE_FORMATS.as_slice(),
            SaveKind::SaveAs => SAVE_AS_FORMATS.as_slice(),
        }
    }

    /// The format the kind starts with: the first one it offers, or PDF when
    /// the list is somehow empty (it never is).
    pub fn default_format(self) -> ExportFormat {
        self.formats().first().copied().unwrap_or(ExportFormat::Pdf)
    }
}

/// Save Drawing writes native files or CDR. The export catalogue is not
/// a list of file types a document can be saved back to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawingVersion {
    Native(u32),
    Cdr(u16),
}

impl DrawingVersion {
    pub fn supported(self) -> bool {
        match self {
            // Older preferences are upgraded by the existing packed writer.
            Self::Native(v) => v <= tracedraw_core::document::TDRAW_FORMAT_VERSION,
            Self::Cdr(v) => (tracedraw_cdr::write::CHECKED_SINCE
                ..=tracedraw_cdr::write::NEWEST_VERSION)
                .contains(&v),
        }
    }
}

/// A format dependent option the options section can hold. Whether an option
/// is offered is read from the selected format's own capabilities, so the
/// option set follows the format and no separate catalogue is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SaveOption {
    /// The output resolution, offered where the format applies one.
    Resolution,
    /// The bleed margin, offered where the format supports a bleed.
    Bleed,
    /// Flattening the artwork, offered where the format writes raster.
    Flatten,
}

impl SaveOption {
    /// Every option, in the canonical order the section lists them.
    pub const ALL: [SaveOption; 3] = [
        SaveOption::Resolution,
        SaveOption::Bleed,
        SaveOption::Flatten,
    ];

    /// The option as a stable snake_case id.
    pub fn id(self) -> &'static str {
        match self {
            SaveOption::Resolution => "resolution",
            SaveOption::Bleed => "bleed",
            SaveOption::Flatten => "flatten",
        }
    }

    /// The i18n label key of the option.
    pub fn label_key(self) -> &'static str {
        match self {
            SaveOption::Resolution => "dialog.option_resolution",
            SaveOption::Bleed => "dialog.option_bleed",
            SaveOption::Flatten => "dialog.option_flatten",
        }
    }

    /// Whether `format` offers this option, read from the export format's own
    /// [`crate::export_options::FormatCapabilities`].
    pub fn applies_to(self, format: ExportFormat) -> bool {
        let capabilities = format.capabilities();
        match self {
            SaveOption::Resolution => capabilities.dpi,
            SaveOption::Bleed => capabilities.bleed,
            SaveOption::Flatten => capabilities.raster,
        }
    }
}

/// A button of the fixed save button row. The primary button is always Save
/// and always last; the destructive button, when present, is Discard and never
/// the primary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SaveButton {
    /// Opens or closes the options section. Secondary.
    Options,
    /// Discards the work. Destructive and never the primary button.
    Discard,
    /// Dismisses the dialog. Secondary.
    Cancel,
    /// Performs the save. Always the primary button and always last.
    Save,
}

impl SaveButton {
    /// Every button, in a fixed order with the primary (Save) last.
    pub const ALL: [SaveButton; 4] = [
        SaveButton::Options,
        SaveButton::Discard,
        SaveButton::Cancel,
        SaveButton::Save,
    ];

    /// The button as a stable snake_case id.
    pub fn id(self) -> &'static str {
        match self {
            SaveButton::Options => "options",
            SaveButton::Discard => "discard",
            SaveButton::Cancel => "cancel",
            SaveButton::Save => "save",
        }
    }

    /// The i18n label key of the button.
    pub fn label_key(self) -> &'static str {
        match self {
            SaveButton::Options => "dialog.options",
            SaveButton::Discard => "dialog.discard",
            SaveButton::Cancel => "dialog.cancel",
            SaveButton::Save => "dialog.save",
        }
    }

    /// Whether this is the primary button. Only Save is.
    pub fn is_primary(self) -> bool {
        matches!(self, SaveButton::Save)
    }

    /// Whether this is the destructive button. Only Discard is, so the primary
    /// button is never destructive.
    pub fn is_destructive(self) -> bool {
        matches!(self, SaveButton::Discard)
    }
}

/// The resolved button row for a template. Discard is inserted before Cancel
/// when it is present, so Save stays last in either case.
fn resolve_buttons(allow_discard: bool) -> Vec<SaveButton> {
    if allow_discard {
        vec![
            SaveButton::Options,
            SaveButton::Discard,
            SaveButton::Cancel,
            SaveButton::Save,
        ]
    } else {
        vec![SaveButton::Options, SaveButton::Cancel, SaveButton::Save]
    }
}

/// The single template both the Save and the Save As dialog are built from.
///
/// The fields are private and set through the constructors and setters, so the
/// bounds, the button order and the option invariants always hold. Nothing here
/// draws a window, opens a file or touches a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveDialogTemplate {
    kind: SaveKind,
    dir: String,
    name: String,
    format: ExportFormat,
    options_open: bool,
    enabled_options: Vec<SaveOption>,
    allow_discard: bool,
    buttons: Vec<SaveButton>,
}

impl SaveDialogTemplate {
    /// A template of `kind` for `dir` and `name`, starting at the kind's
    /// default format, with the options section closed and no option enabled.
    pub fn new(kind: SaveKind, dir: &str, name: &str) -> SaveDialogTemplate {
        SaveDialogTemplate {
            kind,
            dir: dir.to_string(),
            name: name.to_string(),
            format: kind.default_format(),
            options_open: false,
            enabled_options: Vec::new(),
            allow_discard: false,
            buttons: resolve_buttons(false),
        }
    }

    /// Add or remove the destructive Discard button. The primary button stays
    /// Save, last in the row, whether or not Discard is present.
    pub fn with_discard(mut self, allow_discard: bool) -> SaveDialogTemplate {
        self.allow_discard = allow_discard;
        self.buttons = resolve_buttons(allow_discard);
        self
    }

    /// The kind of dialog.
    pub fn kind(&self) -> SaveKind {
        self.kind
    }

    /// The directory as typed, kept as the caller's editing buffer.
    pub fn dir(&self) -> &str {
        &self.dir
    }

    /// The file name as typed, kept as the caller's editing buffer.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The selected format.
    pub fn format(&self) -> ExportFormat {
        self.format
    }

    /// The ordered formats the kind offers.
    pub fn formats(&self) -> &'static [ExportFormat] {
        self.kind.formats()
    }

    /// Whether the Discard button is present.
    pub fn allow_discard(&self) -> bool {
        self.allow_discard
    }

    /// Replace the directory editing buffer.
    pub fn set_dir(&mut self, dir: &str) {
        self.dir = dir.to_string();
    }

    /// Replace the file name editing buffer.
    pub fn set_name(&mut self, name: &str) {
        self.name = name.to_string();
    }

    /// The bounded, deterministic path display: the file name plus a shortened
    /// tail of the directory. Control characters and a file name too large to
    /// fit are refused; a long directory is shortened, never split.
    pub fn display_path(&self) -> Result<String, SaveError> {
        display_path(&self.dir, &self.name)
    }

    /// Select `format`. A format the kind does not offer is refused and the
    /// selection is left as it was. On success the options that no longer
    /// apply are dropped, the rest keep their canonical order, and the options
    /// section state is untouched.
    pub fn select_format(&mut self, format: ExportFormat) -> Result<(), SaveError> {
        if !self.kind.formats().contains(&format) {
            return Err(SaveError::UnsupportedFormat);
        }
        self.format = format;
        let available = self.available_options();
        let previous = std::mem::take(&mut self.enabled_options);
        self.enabled_options = available
            .into_iter()
            .filter(|option| previous.contains(option))
            .collect();
        Ok(())
    }

    /// The options the selected format offers, in canonical order, at most
    /// [`MAX_OPTIONS`].
    pub fn available_options(&self) -> Vec<SaveOption> {
        SaveOption::ALL
            .iter()
            .copied()
            .filter(|option| option.applies_to(self.format))
            .take(MAX_OPTIONS)
            .collect()
    }

    /// The options currently enabled, in canonical order.
    pub fn enabled_options(&self) -> &[SaveOption] {
        &self.enabled_options
    }

    /// Whether the options section is expanded.
    pub fn options_open(&self) -> bool {
        self.options_open
    }

    /// Open or close the options section. The state is kept across format
    /// changes.
    pub fn set_options_open(&mut self, open: bool) {
        self.options_open = open;
    }

    /// Toggle the options section and return the new state.
    pub fn toggle_options(&mut self) -> bool {
        self.options_open = !self.options_open;
        self.options_open
    }

    /// Enable or disable `option`. An option the selected format does not offer
    /// is ignored (returns false). Returns whether the set changed.
    pub fn set_option(&mut self, option: SaveOption, on: bool) -> bool {
        if !option.applies_to(self.format) {
            return false;
        }
        let currently = self.enabled_options.contains(&option);
        if currently == on {
            return false;
        }
        let mut next: Vec<SaveOption> = Vec::new();
        for candidate in self.available_options() {
            let selected = if candidate == option {
                on
            } else {
                self.enabled_options.contains(&candidate)
            };
            if selected {
                next.push(candidate);
            }
        }
        next.truncate(MAX_OPTIONS);
        self.enabled_options = next;
        true
    }

    /// The resolved button row, in its fixed order.
    pub fn buttons(&self) -> &[SaveButton] {
        &self.buttons
    }

    /// The primary button, always Save.
    pub fn primary_button(&self) -> SaveButton {
        self.buttons
            .iter()
            .copied()
            .find(|button| button.is_primary())
            .unwrap_or(SaveButton::Save)
    }

    /// Whether the primary button is in the last position.
    pub fn primary_is_last(&self) -> bool {
        self.buttons
            .last()
            .map(|button| button.is_primary())
            .unwrap_or(false)
    }

    /// Whether the primary button is destructive. Always false: the primary is
    /// Save, the destructive action is Discard.
    pub fn primary_is_destructive(&self) -> bool {
        self.primary_button().is_destructive()
    }

    /// Validate the dialog and report the first problem, in a fixed order:
    /// 1. an empty name;
    /// 2. a control character in the name;
    /// 3. an invalid character (a path separator) in the name;
    /// 4. an oversized name;
    /// 5. a format the kind does not offer;
    /// 6. an oversized path.
    pub fn validate(&self) -> Result<(), SaveError> {
        if self.name.trim().is_empty() {
            return Err(SaveError::EmptyName);
        }
        if self.name.chars().any(|c| c.is_control()) {
            return Err(SaveError::ControlCharacter);
        }
        if self.name.chars().any(|c| c == '/' || c == '\\') {
            return Err(SaveError::InvalidCharacter);
        }
        if self.name.chars().count() > MAX_NAME_CHARS {
            return Err(SaveError::NameTooLong);
        }
        if !self.kind.formats().contains(&self.format) {
            return Err(SaveError::UnsupportedFormat);
        }
        let path_len = self
            .dir
            .chars()
            .count()
            .saturating_add(1)
            .saturating_add(self.name.chars().count());
        if path_len > MAX_PATH_CHARS {
            return Err(SaveError::PathTooLong);
        }
        Ok(())
    }
}

/// The typed refusal of the save dialog template, each with a unique stable
/// snake_case code and a fixed English message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveError {
    /// The file name is empty or only whitespace.
    EmptyName,
    /// The text contains a control character.
    ControlCharacter,
    /// The file name contains an invalid character, a path separator.
    InvalidCharacter,
    /// The file name is longer than [`MAX_NAME_CHARS`].
    NameTooLong,
    /// The selected format is not one the kind offers.
    UnsupportedFormat,
    /// The path is longer than [`MAX_PATH_CHARS`].
    PathTooLong,
}

impl SaveError {
    /// Every refusal, for the unique code test and for a dialog that lists the
    /// possible reasons.
    pub const ALL: [SaveError; 6] = [
        SaveError::EmptyName,
        SaveError::ControlCharacter,
        SaveError::InvalidCharacter,
        SaveError::NameTooLong,
        SaveError::UnsupportedFormat,
        SaveError::PathTooLong,
    ];

    /// The refusal as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            SaveError::EmptyName => "empty_name",
            SaveError::ControlCharacter => "control_character",
            SaveError::InvalidCharacter => "invalid_character",
            SaveError::NameTooLong => "name_too_long",
            SaveError::UnsupportedFormat => "unsupported_format",
            SaveError::PathTooLong => "path_too_long",
        }
    }
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            SaveError::EmptyName => "the file name is empty",
            SaveError::ControlCharacter => "the text contains a control character",
            SaveError::InvalidCharacter => "the file name contains an invalid character",
            SaveError::NameTooLong => "the file name exceeds the maximum length",
            SaveError::UnsupportedFormat => "the format is not offered by this dialog",
            SaveError::PathTooLong => "the path exceeds the maximum length",
        };
        f.write_str(message)
    }
}

impl std::error::Error for SaveError {}

/// The first `max_chars` characters of `text`, never splitting a character.
fn clip_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        text.chars().take(max_chars).collect()
    }
}

/// Whether `text` contains a control character.
fn has_control(text: &str) -> bool {
    text.chars().any(|c| c.is_control())
}

/// The last `keep` characters of `text`, never splitting a character.
fn shorten_tail(text: &str, keep: usize) -> String {
    let count = text.chars().count();
    if count <= keep {
        text.to_string()
    } else {
        text.chars().skip(count - keep).collect()
    }
}

/// A bounded, deterministic display of `dir` and `file`: the file name plus a
/// shortened tail of the directory. Control characters and a file name too
/// large to fit are refused; a long directory is shortened, never split. The
/// result never exceeds [`MAX_PATH_CHARS`] characters.
pub fn display_path(dir: &str, file: &str) -> Result<String, SaveError> {
    if has_control(dir) || has_control(file) {
        return Err(SaveError::ControlCharacter);
    }
    let file_chars = file.chars().count();
    if file_chars > MAX_PATH_CHARS {
        return Err(SaveError::PathTooLong);
    }
    if dir.is_empty() {
        return Ok(clip_chars(file, MAX_PATH_CHARS));
    }
    let dir_chars = dir.chars().count();
    let full_len = dir_chars.saturating_add(1).saturating_add(file_chars);
    let mut display = String::new();
    if full_len <= MAX_PATH_CHARS {
        display.push_str(dir);
        display.push(DISPLAY_SEPARATOR);
        display.push_str(file);
    } else {
        let tail = shorten_tail(dir, DIR_TAIL_CHARS);
        display.push_str("...");
        display.push(DISPLAY_SEPARATOR);
        display.push_str(&tail);
        display.push(DISPLAY_SEPARATOR);
        display.push_str(file);
    }
    Ok(clip_chars(&display, MAX_PATH_CHARS))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(kind: SaveKind) -> SaveDialogTemplate {
        SaveDialogTemplate::new(kind, "/home/me", "drawing.tdraw")
    }

    #[test]
    fn kind_ids_labels_and_all() {
        assert_eq!(SaveKind::ALL.len(), 2);
        assert_eq!(SaveKind::Save.id(), "save");
        assert_eq!(SaveKind::SaveAs.id(), "save_as");
        for kind in SaveKind::ALL {
            assert_eq!(SaveKind::from_id(kind.id()), Some(kind));
            assert!(!kind.label_key().is_empty());
        }
        assert_eq!(SaveKind::from_id("bogus"), None);
        assert_eq!(SaveKind::from_id(""), None);
    }

    #[test]
    fn both_kinds_share_default_format_and_bounds() {
        for kind in SaveKind::ALL {
            let formats = kind.formats();
            assert!(!formats.is_empty());
            assert!(formats.len() <= MAX_FORMATS);
            let model = template(kind);
            assert_eq!(model.kind(), kind);
            // The default format is the first offered, from the same rule.
            assert_eq!(formats.first().copied(), Some(model.format()));
            assert_eq!(model.format(), kind.default_format());
            // The primary button is the same for both kinds and sits last.
            assert_eq!(model.primary_button(), SaveButton::Save);
            assert!(model.primary_is_last());
            assert!(!model.options_open());
            assert!(model.enabled_options().is_empty());
        }
    }

    #[test]
    fn path_display_short_is_deterministic() {
        let shown = display_path("/home/me", "drawing.tdraw").expect("a short path displays");
        assert!(shown.contains("drawing.tdraw"));
        assert!(!shown.starts_with("..."));
        assert!(shown.chars().count() <= MAX_PATH_CHARS);
        // Calling it again gives the same string.
        assert_eq!(
            display_path("/home/me", "drawing.tdraw").expect("stable"),
            shown
        );
        // An empty directory shows just the file name.
        assert_eq!(display_path("", "a.tdraw").expect("no dir"), "a.tdraw");
    }

    #[test]
    fn path_display_long_dir_is_shortened() {
        let long_dir = "d".repeat(MAX_PATH_CHARS + 100);
        let shown = display_path(&long_dir, "a.tdraw").expect("a long directory is shortened");
        assert!(shown.starts_with("..."));
        assert!(shown.ends_with("a.tdraw"));
        assert!(shown.chars().count() <= MAX_PATH_CHARS);
    }

    #[test]
    fn path_display_rejects_bad_input() {
        assert_eq!(
            display_path("bad\u{0007}dir", "a.tdraw"),
            Err(SaveError::ControlCharacter)
        );
        assert_eq!(
            display_path("/home", "bad\nname"),
            Err(SaveError::ControlCharacter)
        );
        let huge = "a".repeat(MAX_PATH_CHARS + 1);
        assert_eq!(display_path("/x", &huge), Err(SaveError::PathTooLong));
    }

    #[test]
    fn validate_name_problems() {
        // Empty and whitespace only.
        let mut model = template(SaveKind::SaveAs);
        model.set_name("");
        assert_eq!(model.validate(), Err(SaveError::EmptyName));
        model.set_name("   ");
        assert_eq!(model.validate(), Err(SaveError::EmptyName));
        // A control character.
        model.set_name("a\tb");
        assert_eq!(model.validate(), Err(SaveError::ControlCharacter));
        // An invalid character, either separator.
        model.set_name("dir/file");
        assert_eq!(model.validate(), Err(SaveError::InvalidCharacter));
        model.set_name("dir\\file");
        assert_eq!(model.validate(), Err(SaveError::InvalidCharacter));
        // An oversized name.
        model.set_name(&"a".repeat(MAX_NAME_CHARS + 1));
        assert_eq!(model.validate(), Err(SaveError::NameTooLong));
        // A well formed name passes.
        model.set_name("drawing.tdraw");
        assert_eq!(model.validate(), Ok(()));
    }

    #[test]
    fn format_list_order_and_bound() {
        let save: Vec<&str> = SaveKind::Save.formats().iter().map(|f| f.id()).collect();
        assert_eq!(save, vec!["pdf", "cdr"]);
        let save_as: Vec<&str> = SaveKind::SaveAs.formats().iter().map(|f| f.id()).collect();
        let catalogue: Vec<&str> = ExportFormat::ALL.iter().map(|f| f.id()).collect();
        // Save As offers the whole existing export catalogue, in its order.
        assert_eq!(save_as, catalogue);
        assert!(SaveKind::Save.formats().len() <= MAX_FORMATS);
        assert!(SaveKind::SaveAs.formats().len() <= MAX_FORMATS);
    }

    #[test]
    fn selecting_format_validates_offer() {
        let mut model = template(SaveKind::SaveAs);
        // An offered format is accepted.
        assert_eq!(model.select_format(ExportFormat::Png), Ok(()));
        assert_eq!(model.format(), ExportFormat::Png);
        // A format the kind does not offer is refused and the selection stays.
        let mut quick = template(SaveKind::Save);
        let before = quick.format();
        assert_eq!(
            quick.select_format(ExportFormat::Svg),
            Err(SaveError::UnsupportedFormat)
        );
        assert_eq!(quick.format(), before);
    }

    #[test]
    fn options_default_closed_and_empty() {
        let mut model = template(SaveKind::SaveAs);
        assert!(!model.options_open());
        assert!(model.enabled_options().is_empty());
        assert!(model.toggle_options());
        assert!(model.options_open());
        model.set_options_open(false);
        assert!(!model.options_open());
        // A fresh Save As (PDF) offers resolution, bleed and flatten.
        let available = model.available_options();
        assert!(available.contains(&SaveOption::Resolution));
        assert!(available.contains(&SaveOption::Bleed));
        assert!(available.contains(&SaveOption::Flatten));
        assert!(available.len() <= MAX_OPTIONS);
    }

    #[test]
    fn options_state_remembered_across_format_change() {
        let mut model = template(SaveKind::SaveAs);
        model.set_options_open(true);
        // Change among formats: the section stays open.
        model.select_format(ExportFormat::Tiff).expect("tiff is offered");
        assert!(model.options_open());
        model.select_format(ExportFormat::Svg).expect("svg is offered");
        assert!(model.options_open());
    }

    #[test]
    fn options_dropped_when_they_no_longer_apply() {
        let mut model = template(SaveKind::SaveAs);
        assert_eq!(model.format(), ExportFormat::Pdf);
        assert!(model.set_option(SaveOption::Bleed, true));
        assert!(model.set_option(SaveOption::Resolution, true));
        // Canonical order follows SaveOption::ALL.
        assert_eq!(
            model.enabled_options(),
            &[SaveOption::Resolution, SaveOption::Bleed]
        );
        // PNG has no bleed: the bleed option is dropped, resolution kept.
        model.select_format(ExportFormat::Png).expect("png is offered");
        assert_eq!(model.enabled_options(), &[SaveOption::Resolution]);
        // SVG has no options at all: everything is dropped.
        model.select_format(ExportFormat::Svg).expect("svg is offered");
        assert!(model.enabled_options().is_empty());
    }

    #[test]
    fn set_option_ignores_unavailable_option() {
        let mut model = template(SaveKind::SaveAs);
        model.select_format(ExportFormat::Svg).expect("svg is offered");
        // SVG offers no option, so enabling one is ignored.
        assert!(!model.set_option(SaveOption::Bleed, true));
        assert!(model.enabled_options().is_empty());
        assert!(!model.set_option(SaveOption::Resolution, false));
        // Re-selecting the same format keeps the enabled options.
        let mut pdf = template(SaveKind::SaveAs);
        assert!(pdf.set_option(SaveOption::Resolution, true));
        pdf.select_format(ExportFormat::Pdf).expect("same format");
        assert_eq!(pdf.enabled_options(), &[SaveOption::Resolution]);
        // Eventual no-op returns false.
        assert!(!pdf.set_option(SaveOption::Resolution, true));
    }

    #[test]
    fn button_order_primary_last_and_not_destructive() {
        let model = template(SaveKind::SaveAs);
        let ids: Vec<&str> = model.buttons().iter().map(|b| b.id()).collect();
        assert_eq!(ids, vec!["options", "cancel", "save"]);
        assert_eq!(model.buttons().last().copied(), Some(SaveButton::Save));
        assert_eq!(model.primary_button(), SaveButton::Save);
        assert!(model.primary_is_last());
        assert!(!model.primary_is_destructive());
        for button in model.buttons() {
            assert!(!button.label_key().is_empty());
        }
    }

    #[test]
    fn primary_never_destructive_with_discard() {
        let model = template(SaveKind::Save).with_discard(true);
        assert!(model.allow_discard());
        let ids: Vec<&str> = model.buttons().iter().map(|b| b.id()).collect();
        assert_eq!(ids, vec!["options", "discard", "cancel", "save"]);
        // Save is still the primary and still last.
        assert!(model.primary_is_last());
        assert_eq!(model.primary_button(), SaveButton::Save);
        assert!(!model.primary_is_destructive());
        // The destructive button is Discard and is never the primary.
        let destructive = model
            .buttons()
            .iter()
            .copied()
            .find(|b| b.is_destructive());
        assert_eq!(destructive, Some(SaveButton::Discard));
        assert_ne!(destructive, Some(model.primary_button()));
        for button in model.buttons() {
            if button.is_primary() {
                assert!(!button.is_destructive());
            }
        }
    }

    #[test]
    fn first_problem_validation_order() {
        // A control character beats an oversized path.
        let long_dir = "d".repeat(MAX_PATH_CHARS + 10);
        let model = SaveDialogTemplate::new(SaveKind::SaveAs, &long_dir, "a\tb");
        assert_eq!(model.validate(), Err(SaveError::ControlCharacter));
        // An invalid character beats an oversized name.
        let model = SaveDialogTemplate::new(
            SaveKind::SaveAs,
            "/x",
            &format!("a/{}", "b".repeat(MAX_NAME_CHARS)),
        );
        assert_eq!(model.validate(), Err(SaveError::InvalidCharacter));
        // An oversized name beats an oversized path.
        let model =
            SaveDialogTemplate::new(SaveKind::SaveAs, "/x", &"a".repeat(MAX_NAME_CHARS + 10));
        assert_eq!(model.validate(), Err(SaveError::NameTooLong));
        // A valid name with a long directory reports the oversized path.
        let model = SaveDialogTemplate::new(SaveKind::SaveAs, &long_dir, "a.tdraw");
        assert_eq!(model.validate(), Err(SaveError::PathTooLong));
        // An empty name beats everything.
        let model = SaveDialogTemplate::new(SaveKind::SaveAs, &long_dir, "");
        assert_eq!(model.validate(), Err(SaveError::EmptyName));
        assert_eq!(model.kind(), SaveKind::SaveAs);
    }

    #[test]
    fn every_error_code_and_display() {
        let mut codes: Vec<&'static str> = Vec::new();
        for error in SaveError::ALL {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(!codes.contains(&code));
            codes.push(code);
            assert!(!error.to_string().is_empty());
        }
        assert_eq!(codes.len(), SaveError::ALL.len());
        assert_eq!(SaveError::EmptyName.to_string(), "the file name is empty");
        let boxed: Box<dyn std::error::Error> = Box::new(SaveError::PathTooLong);
        assert_eq!(boxed.to_string(), "the path exceeds the maximum length");
    }

    #[test]
    fn extreme_inputs_never_panic() {
        // Empty directory and empty name display without panic.
        assert!(display_path("", "").is_ok());
        // A multibyte directory and name stay bounded and unbroken.
        let dir = format!("/{}", "\u{00e9}".repeat(MAX_PATH_CHARS));
        let name = format!("{}.tdraw", "u".repeat(40));
        let shown = display_path(&dir, &name).expect("displays");
        assert!(shown.chars().count() <= MAX_PATH_CHARS);
        assert!(shown.ends_with(&name));
        // A file name too large to fit is refused, not panicked on.
        assert_eq!(
            display_path("/x", &"z".repeat(MAX_PATH_CHARS + 5)),
            Err(SaveError::PathTooLong)
        );
        // A huge name validates to NameTooLong without panic.
        let model = SaveDialogTemplate::new(
            SaveKind::SaveAs,
            "/x",
            &"z".repeat(MAX_NAME_CHARS + 5),
        );
        assert_eq!(model.validate(), Err(SaveError::NameTooLong));
        // Toggling every option on and off never panics.
        let mut model = template(SaveKind::SaveAs);
        for option in SaveOption::ALL {
            let _ = model.set_option(option, true);
        }
        for option in SaveOption::ALL {
            let _ = model.set_option(option, false);
        }
        assert!(model.enabled_options().is_empty());
    }
}
