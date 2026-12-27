//! A unified modal dialog template model (E98).
//!
//! TraceDraw shows many small modal dialogs: a confirmation ("Continue?"), a
//! destructive confirmation ("Delete this preset?") and a text input
//! ("Rename the page"). Today each of them is hand built in the interface, so
//! the button order, the Escape and Enter meaning, the initial focus and the
//! behaviour of a click on the background mask are decided again and again,
//! sometimes differently. This module is the shared, pure logic template that
//! those dialogs will migrate to. It renders nothing, opens nothing and knows
//! no language: it only answers "what happens when the user does X".
//!
//! What it offers:
//! - [`DialogKind`]: `Confirm`, `DestructiveConfirm` and `TextInput`, each with
//!   a stable snake_case [`DialogKind::id`] and [`DialogKind::ALL`].
//! - [`DialogButton`]: `Primary`, `Secondary` and `Cancel`, each with a stable
//!   snake_case [`DialogButton::code`]. A template always places exactly one
//!   primary and one secondary button, in that fixed order; a destructive
//!   template paints its primary as the danger action.
//! - [`DialogIcon`]: `None`, `Info`, `Question`, `Warning` and `Danger`, the
//!   small mark in the title bar, each with a stable [`DialogIcon::id`].
//! - [`BodyScroll`] and [`BodyWindow`]: the bounded scrolling of the body in a
//!   narrow window, driven by [`MAX_VISIBLE_BODY_LINES`].
//! - [`TextInputSpec`]: the bounded description of a text input (label,
//!   initial text, maximum characters, whether an empty value is allowed and an
//!   optional [`PatternHint`]).
//! - [`DialogModel`]: the template itself, holding a bounded title, body and
//!   icon, the ordered buttons, the initial focus (always the safe button) and
//!   an optional [`TextInputSpec`]. Its methods answer Escape, Enter, a mask
//!   click, focus cycling and input validation.
//! - [`DialogError`]: the typed refusals of [`DialogModel::validate_input`],
//!   each with a unique stable snake_case [`DialogError::code`], an English
//!   [`Display`](std::fmt::Display) and [`std::error::Error`].
//!
//! Everything is pure logic: no interface, no file system, no environment, no
//! process, no clock, no threads and no network, so the module compiles for
//! wasm32 and its rules are tested without a running app. The module never
//! echoes unbounded input: a title or body is cut to its bound at a character
//! boundary and the errors carry fixed English messages that never repeat the
//! value the caller passed.

// The model is a library the interface will call once the dialogs migrate;
// not every accessor has a caller yet.
#![allow(dead_code)]

use std::fmt;

/// The most characters a dialog keeps for its title. A longer title is cut at a
/// character boundary, never in the middle of a multibyte character.
pub const MAX_TITLE_CHARS: usize = 80;

/// The most characters a dialog keeps for its body text.
pub const MAX_BODY_CHARS: usize = 2000;

/// The most characters a text input keeps, both for its initial text and for a
/// value validated by [`DialogModel::validate_input`].
pub const MAX_INPUT_CHARS: usize = 1024;

/// The most body lines shown at once in a narrow window. A body that needs more
/// lines becomes scrollable and [`BodyScroll`] windows it to this many lines.
pub const MAX_VISIBLE_BODY_LINES: usize = 12;

/// The template button order shared by every dialog kind: the primary button
/// first, the secondary button second. The order never changes with the kind,
/// so a window lays the buttons out the same way for every dialog.
const TEMPLATE_BUTTONS: [DialogButton; 2] = [DialogButton::Primary, DialogButton::Secondary];

/// The kind of a modal dialog. The kind decides the button template, the
/// behaviour of a mask click and the default icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DialogKind {
    /// A plain confirmation with a primary (continue) and a secondary (the safe
    /// alternative) button. A mask click dismisses it.
    Confirm,
    /// A destructive confirmation. Its primary button is the danger action and
    /// a mask click is ignored, so the user must choose a button on purpose.
    DestructiveConfirm,
    /// A text input dialog: the same two buttons plus a bounded
    /// [`TextInputSpec`] describing the field.
    TextInput,
}

impl DialogKind {
    /// Every kind, in a fixed order, for a table or a test.
    pub const ALL: [DialogKind; 3] = [
        DialogKind::Confirm,
        DialogKind::DestructiveConfirm,
        DialogKind::TextInput,
    ];

    /// The kind as a stable snake_case id, for the interface table and for
    /// tests.
    pub fn id(self) -> &'static str {
        match self {
            DialogKind::Confirm => "confirm",
            DialogKind::DestructiveConfirm => "destructive_confirm",
            DialogKind::TextInput => "text_input",
        }
    }

    /// The kind for a stable id, or `None` for an unknown id.
    pub fn from_id(id: &str) -> Option<DialogKind> {
        DialogKind::ALL.iter().copied().find(|kind| kind.id() == id)
    }

    /// The ordered buttons of this kind: always exactly one primary and one
    /// secondary, in the fixed [`TEMPLATE_BUTTONS`] order.
    pub fn buttons(self) -> &'static [DialogButton] {
        &TEMPLATE_BUTTONS
    }

    /// The button that takes the initial focus: always the safe button, which
    /// is the secondary button, never the primary one.
    pub fn safe_button(self) -> DialogButton {
        DialogButton::Secondary
    }

    /// Whether this kind is a destructive confirmation.
    pub fn is_destructive(self) -> bool {
        matches!(self, DialogKind::DestructiveConfirm)
    }

    /// Whether this kind carries a text input.
    pub fn is_text_input(self) -> bool {
        matches!(self, DialogKind::TextInput)
    }

    /// The icon a fresh dialog of this kind starts with.
    pub fn default_icon(self) -> DialogIcon {
        match self {
            DialogKind::DestructiveConfirm => DialogIcon::Danger,
            DialogKind::Confirm | DialogKind::TextInput => DialogIcon::Question,
        }
    }
}

/// A button role of a dialog template. Every template places a primary and a
/// secondary button; `Cancel` is the token that Escape, and a mask click on a
/// non-destructive dialog, resolve to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DialogButton {
    /// The affirmative button. On a destructive template it is the danger
    /// action.
    Primary,
    /// The secondary, safe alternative button. It takes the initial focus.
    Secondary,
    /// The dismissal the Escape key and a mask click resolve to.
    Cancel,
}

impl DialogButton {
    /// Every button role, in a fixed order, for a table or a test.
    pub const ALL: [DialogButton; 3] = [
        DialogButton::Primary,
        DialogButton::Secondary,
        DialogButton::Cancel,
    ];

    /// The button as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            DialogButton::Primary => "primary",
            DialogButton::Secondary => "secondary",
            DialogButton::Cancel => "cancel",
        }
    }

    /// The button for a stable code, or `None` for an unknown code.
    pub fn from_code(code: &str) -> Option<DialogButton> {
        DialogButton::ALL
            .iter()
            .copied()
            .find(|button| button.code() == code)
    }

    /// Whether this is the primary button.
    pub fn is_primary(self) -> bool {
        matches!(self, DialogButton::Primary)
    }
}

/// The small mark shown at the start of a dialog title bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DialogIcon {
    /// No mark.
    None,
    /// A neutral information mark.
    Info,
    /// A question mark, for a choice.
    Question,
    /// A warning mark, for a risky but reversible action.
    Warning,
    /// A danger mark, for a destructive action.
    Danger,
}

impl DialogIcon {
    /// Every icon, in a fixed order, for a table or a test.
    pub const ALL: [DialogIcon; 5] = [
        DialogIcon::None,
        DialogIcon::Info,
        DialogIcon::Question,
        DialogIcon::Warning,
        DialogIcon::Danger,
    ];

    /// The icon as a stable snake_case id.
    pub fn id(self) -> &'static str {
        match self {
            DialogIcon::None => "none",
            DialogIcon::Info => "info",
            DialogIcon::Question => "question",
            DialogIcon::Warning => "warning",
            DialogIcon::Danger => "danger",
        }
    }

    /// The icon for a stable id, or `None` for an unknown id.
    pub fn from_id(id: &str) -> Option<DialogIcon> {
        DialogIcon::ALL.iter().copied().find(|icon| icon.id() == id)
    }
}

/// A simple, deterministic required pattern a text input can ask for. The
/// pattern doubles as the placeholder hint shown in the field, so a caller never
/// has to supply a separate format string and the check never needs a regular
/// expression dependency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PatternHint {
    /// The text may contain no whitespace character.
    NoWhitespace,
    /// The text may contain only ASCII letters and digits.
    Alphanumeric,
    /// The text may contain only ASCII digits.
    DigitsOnly,
    /// The text may contain only ASCII letters.
    LettersOnly,
}

impl PatternHint {
    /// Every pattern, in a fixed order, for a table or a test.
    pub const ALL: [PatternHint; 4] = [
        PatternHint::NoWhitespace,
        PatternHint::Alphanumeric,
        PatternHint::DigitsOnly,
        PatternHint::LettersOnly,
    ];

    /// The pattern as a stable snake_case id.
    pub fn id(self) -> &'static str {
        match self {
            PatternHint::NoWhitespace => "no_whitespace",
            PatternHint::Alphanumeric => "alphanumeric",
            PatternHint::DigitsOnly => "digits_only",
            PatternHint::LettersOnly => "letters_only",
        }
    }

    /// The English placeholder hint shown in the field. No language pack is
    /// involved; a later translation turns these into interface strings.
    pub fn hint(self) -> &'static str {
        match self {
            PatternHint::NoWhitespace => "no spaces",
            PatternHint::Alphanumeric => "letters and digits only",
            PatternHint::DigitsOnly => "digits only",
            PatternHint::LettersOnly => "letters only",
        }
    }

    /// Whether `text` satisfies the pattern. An empty value satisfies every
    /// pattern vacuously; whether an empty value is allowed is a separate
    /// [`TextInputSpec`] rule.
    pub fn matches(self, text: &str) -> bool {
        match self {
            PatternHint::NoWhitespace => !text.chars().any(|c| c.is_whitespace()),
            PatternHint::Alphanumeric => text.chars().all(|c| c.is_ascii_alphanumeric()),
            PatternHint::DigitsOnly => text.chars().all(|c| c.is_ascii_digit()),
            PatternHint::LettersOnly => text.chars().all(|c| c.is_ascii_alphabetic()),
        }
    }
}

/// The bounded description of a text input field. Built through
/// [`TextInputSpec::new`] so the bounds always hold: the label is cut to
/// [`MAX_TITLE_CHARS`], the initial text to the field's maximum (itself capped
/// at [`MAX_INPUT_CHARS`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextInputSpec {
    label: String,
    initial: String,
    max_chars: usize,
    allow_empty: bool,
    required_pattern: Option<PatternHint>,
}

impl TextInputSpec {
    /// Build a spec. `max_chars` is clamped to [`MAX_INPUT_CHARS`]; the label is
    /// cut to [`MAX_TITLE_CHARS`] and the initial text to `max_chars`, each at a
    /// character boundary. The pattern starts unset.
    pub fn new(label: &str, initial: &str, max_chars: usize, allow_empty: bool) -> TextInputSpec {
        let bounded_max = max_chars.min(MAX_INPUT_CHARS);
        TextInputSpec {
            label: clip_chars(label, MAX_TITLE_CHARS),
            initial: clip_chars(initial, bounded_max),
            max_chars: bounded_max,
            allow_empty,
            required_pattern: None,
        }
    }

    /// Set the required pattern. The initial text is not re-checked; only
    /// [`DialogModel::validate_input`] applies the rule to a typed value.
    pub fn with_required_pattern(mut self, pattern: PatternHint) -> TextInputSpec {
        self.required_pattern = Some(pattern);
        self
    }

    /// The field label, bounded.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The text the field starts with, bounded to the field's maximum.
    pub fn initial_text(&self) -> &str {
        &self.initial
    }

    /// The most characters the field accepts.
    pub fn max_chars(&self) -> usize {
        self.max_chars
    }

    /// Whether an empty value is accepted.
    pub fn allow_empty(&self) -> bool {
        self.allow_empty
    }

    /// The required pattern, if any.
    pub fn required_pattern(&self) -> Option<PatternHint> {
        self.required_pattern
    }

    /// The placeholder hint of the required pattern, if any.
    pub fn pattern_hint(&self) -> Option<&'static str> {
        self.required_pattern.map(PatternHint::hint)
    }
}

/// The window of body lines shown at once. `first` is the index of the first
/// shown line and `end` is exclusive; when the body is shorter than the window
/// the window ends at the total line count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyWindow {
    first: usize,
    end: usize,
}

impl BodyWindow {
    /// The index of the first shown line.
    pub fn first(&self) -> usize {
        self.first
    }

    /// The exclusive end index of the shown window.
    pub fn end(&self) -> usize {
        self.end
    }

    /// How many lines the window shows.
    pub fn len(&self) -> usize {
        self.end.saturating_sub(self.first)
    }

    /// Whether the window shows no line.
    pub fn is_empty(&self) -> bool {
        self.first >= self.end
    }
}

/// The bounded scrolling of a body, computed from its total line count. The
/// visible height is capped at [`MAX_VISIBLE_BODY_LINES`]; a longer body is
/// scrollable and [`BodyScroll::window`] returns the visible window for a given
/// first line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyScroll {
    total_lines: usize,
    visible_lines: usize,
}

impl BodyScroll {
    /// The total number of body lines.
    pub fn total_lines(&self) -> usize {
        self.total_lines
    }

    /// The number of lines the window shows at once, at most
    /// [`MAX_VISIBLE_BODY_LINES`].
    pub fn visible_lines(&self) -> usize {
        self.visible_lines
    }

    /// Whether the body needs scrolling, that is, it has more lines than the
    /// window shows at once.
    pub fn is_scrollable(&self) -> bool {
        self.total_lines > self.visible_lines
    }

    /// The largest valid first line, so the window stays inside the body.
    pub fn max_first_line(&self) -> usize {
        self.total_lines.saturating_sub(self.visible_lines)
    }

    /// The visible window for a requested first line. `first_line` is clamped to
    /// [`BodyScroll::max_first_line`], so a too-large or stale offset still
    /// yields a window inside the body.
    pub fn window(&self, first_line: usize) -> BodyWindow {
        let first = first_line.min(self.max_first_line());
        let end = first.saturating_add(self.visible_lines).min(self.total_lines);
        BodyWindow { first, end }
    }
}

/// A modal dialog template: a bounded title with an icon, a bounded body, the
/// ordered buttons, the initial focus and, for a text input dialog, a bounded
/// [`TextInputSpec`].
///
/// The fields are private and set through the constructors, so the bounds and
/// the button template always hold. Nothing here draws or opens a window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogModel {
    kind: DialogKind,
    title: String,
    body: String,
    icon: DialogIcon,
    buttons: Vec<DialogButton>,
    initial_focus: DialogButton,
    input: Option<TextInputSpec>,
}

impl DialogModel {
    /// A plain confirmation with the default question icon.
    pub fn confirm(title: &str, body: &str) -> DialogModel {
        DialogModel::build(
            DialogKind::Confirm,
            title,
            body,
            DialogKind::Confirm.default_icon(),
            None,
        )
    }

    /// A destructive confirmation with the default danger icon. Its primary
    /// button is the danger action and a mask click is ignored.
    pub fn destructive_confirm(title: &str, body: &str) -> DialogModel {
        DialogModel::build(
            DialogKind::DestructiveConfirm,
            title,
            body,
            DialogKind::DestructiveConfirm.default_icon(),
            None,
        )
    }

    /// A text input dialog with the default question icon and `spec`.
    pub fn text_input(title: &str, body: &str, spec: TextInputSpec) -> DialogModel {
        DialogModel::build(
            DialogKind::TextInput,
            title,
            body,
            DialogKind::TextInput.default_icon(),
            Some(spec),
        )
    }

    /// Build a template, bounding the texts and fixing the button template and
    /// the initial focus.
    fn build(
        kind: DialogKind,
        title: &str,
        body: &str,
        icon: DialogIcon,
        input: Option<TextInputSpec>,
    ) -> DialogModel {
        DialogModel {
            kind,
            title: clip_chars(title, MAX_TITLE_CHARS),
            body: clip_chars(body, MAX_BODY_CHARS),
            icon,
            buttons: kind.buttons().to_vec(),
            initial_focus: kind.safe_button(),
            input,
        }
    }

    /// Replace the icon, for a caller that wants a specific mark.
    pub fn with_icon(mut self, icon: DialogIcon) -> DialogModel {
        self.icon = icon;
        self
    }

    /// The kind of the dialog.
    pub fn kind(&self) -> DialogKind {
        self.kind
    }

    /// The title, bounded to [`MAX_TITLE_CHARS`].
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The body, bounded to [`MAX_BODY_CHARS`].
    pub fn body(&self) -> &str {
        &self.body
    }

    /// The icon shown in the title bar.
    pub fn icon(&self) -> DialogIcon {
        self.icon
    }

    /// The ordered buttons: exactly one primary and one secondary, in the fixed
    /// order.
    pub fn buttons(&self) -> &[DialogButton] {
        &self.buttons
    }

    /// The button that takes the initial focus: always the safe button.
    pub fn initial_focus(&self) -> DialogButton {
        self.initial_focus
    }

    /// The text input spec, if this is a text input dialog.
    pub fn input(&self) -> Option<&TextInputSpec> {
        self.input.as_ref()
    }

    /// Whether `button` is drawn as the danger action. Only the primary button
    /// of a destructive confirmation is dangerous.
    pub fn is_danger(&self, button: DialogButton) -> bool {
        self.kind.is_destructive() && button == DialogButton::Primary
    }

    /// What the Escape key resolves to: dismissing the dialog, that is the
    /// [`DialogButton::Cancel`] token, whatever the kind. Escape never performs
    /// the primary action, so even a destructive confirmation is safe to close.
    pub fn escape_result(&self) -> DialogButton {
        DialogButton::Cancel
    }

    /// What Enter resolves to for the given `focused` button: activating that
    /// button when it is a template button, otherwise the initial focus. So
    /// Enter with the focus on the safe button stays safe.
    pub fn enter_result(&self, focused: DialogButton) -> DialogButton {
        if self.buttons.contains(&focused) {
            focused
        } else {
            self.initial_focus
        }
    }

    /// What a click on the background mask resolves to. A non-destructive
    /// dialog dismisses ([`DialogButton::Cancel`]); a destructive dialog ignores
    /// the click (`None`), so the user must choose a button on purpose.
    pub fn mask_click_result(&self) -> Option<DialogButton> {
        if self.kind.is_destructive() {
            None
        } else {
            Some(DialogButton::Cancel)
        }
    }

    /// The button that takes focus after moving forward from `current`, cycling
    /// through the template buttons. `current` outside the template starts at
    /// the first button.
    pub fn focus_next(&self, current: DialogButton) -> DialogButton {
        cycle_focus(&self.buttons, current, true).unwrap_or(self.initial_focus)
    }

    /// The button that takes focus after moving backward from `current`,
    /// cycling through the template buttons. `current` outside the template
    /// starts at the last button.
    pub fn focus_prev(&self, current: DialogButton) -> DialogButton {
        cycle_focus(&self.buttons, current, false).unwrap_or(self.initial_focus)
    }

    /// The bounded scrolling of a body with `total_lines` lines.
    pub fn body_scroll(&self, total_lines: usize) -> BodyScroll {
        BodyScroll {
            total_lines,
            visible_lines: total_lines.min(MAX_VISIBLE_BODY_LINES),
        }
    }

    /// Whether a body with `total_lines` lines needs scrolling.
    pub fn body_is_scrollable(&self, total_lines: usize) -> bool {
        total_lines > MAX_VISIBLE_BODY_LINES
    }

    /// Validate a typed value against the text input spec.
    ///
    /// The checks run in a fixed order: control characters first, then the
    /// maximum length, then the empty rule, then the required pattern. The
    /// refusals are typed [`DialogError`]s with fixed messages that never echo
    /// the value.
    pub fn validate_input(&self, text: &str) -> Result<(), DialogError> {
        let Some(spec) = self.input.as_ref() else {
            return Err(DialogError::NotTextInput);
        };
        if text.chars().any(|c| c.is_control()) {
            return Err(DialogError::InputHasControlChars);
        }
        if text.chars().count() > spec.max_chars() {
            return Err(DialogError::InputTooLong);
        }
        if text.is_empty() && !spec.allow_empty() {
            return Err(DialogError::InputEmpty);
        }
        if let Some(pattern) = spec.required_pattern() {
            if !pattern.matches(text) {
                return Err(DialogError::PatternHintUnmet);
            }
        }
        Ok(())
    }
}

/// The typed refusal of [`DialogModel::validate_input`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogError {
    /// The value is longer than the field's maximum.
    InputTooLong,
    /// The value contains a control character.
    InputHasControlChars,
    /// The value is empty and the field does not allow an empty value.
    InputEmpty,
    /// The value does not satisfy the required pattern.
    PatternHintUnmet,
    /// The dialog has no text input to validate.
    NotTextInput,
}

impl DialogError {
    /// The refusal as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            DialogError::InputTooLong => "input_too_long",
            DialogError::InputHasControlChars => "input_has_control_chars",
            DialogError::InputEmpty => "input_is_empty",
            DialogError::PatternHintUnmet => "pattern_hint_unmet",
            DialogError::NotTextInput => "not_text_input",
        }
    }
}

impl std::fmt::Display for DialogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            DialogError::InputTooLong => "input exceeds the maximum length",
            DialogError::InputHasControlChars => "input contains control characters",
            DialogError::InputEmpty => "input is empty but a value is required",
            DialogError::PatternHintUnmet => "input does not match the required pattern",
            DialogError::NotTextInput => "the dialog has no text input to validate",
        };
        f.write_str(message)
    }
}

impl std::error::Error for DialogError {}

/// The first `max_chars` characters of `text`, never splitting a character.
fn clip_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// The button after `current` when moving forward or backward through
/// `buttons`, wrapping around. `None` when there are no buttons; a `current`
/// outside the list starts at the first (forward) or last (backward) button.
fn cycle_focus(
    buttons: &[DialogButton],
    current: DialogButton,
    forward: bool,
) -> Option<DialogButton> {
    let count = buttons.len();
    if count == 0 {
        return None;
    }
    let index = match buttons.iter().position(|button| *button == current) {
        Some(position) => {
            if forward {
                (position + 1) % count
            } else {
                (position + count - 1) % count
            }
        }
        None => {
            if forward {
                0
            } else {
                count - 1
            }
        }
    };
    buttons.get(index).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digits_spec(max_chars: usize, allow_empty: bool) -> TextInputSpec {
        TextInputSpec::new("Count", "", max_chars, allow_empty)
            .with_required_pattern(PatternHint::DigitsOnly)
    }

    #[test]
    fn kind_ids_and_all() {
        assert_eq!(DialogKind::ALL.len(), 3);
        assert_eq!(DialogKind::Confirm.id(), "confirm");
        assert_eq!(DialogKind::DestructiveConfirm.id(), "destructive_confirm");
        assert_eq!(DialogKind::TextInput.id(), "text_input");
        for kind in DialogKind::ALL {
            assert_eq!(DialogKind::from_id(kind.id()), Some(kind));
        }
        assert_eq!(DialogKind::from_id("bogus"), None);
        assert_eq!(DialogKind::from_id(""), None);
    }

    #[test]
    fn icon_ids_and_unknown() {
        assert_eq!(DialogIcon::ALL.len(), 5);
        for icon in DialogIcon::ALL {
            assert_eq!(DialogIcon::from_id(icon.id()), Some(icon));
        }
        assert_eq!(DialogIcon::Danger.id(), "danger");
        assert_eq!(DialogIcon::from_id("mystery"), None);
    }

    #[test]
    fn button_codes_and_unknown() {
        assert_eq!(DialogButton::ALL.len(), 3);
        assert_eq!(DialogButton::Primary.code(), "primary");
        assert_eq!(DialogButton::Secondary.code(), "secondary");
        assert_eq!(DialogButton::Cancel.code(), "cancel");
        for button in DialogButton::ALL {
            assert_eq!(DialogButton::from_code(button.code()), Some(button));
        }
        assert_eq!(DialogButton::from_code("sideways"), None);
        assert!(DialogButton::Primary.is_primary());
        assert!(!DialogButton::Cancel.is_primary());
    }

    #[test]
    fn pattern_ids_and_hints() {
        assert_eq!(PatternHint::ALL.len(), 4);
        for pattern in PatternHint::ALL {
            assert!(!pattern.hint().is_empty());
            assert!(!pattern.id().is_empty());
        }
        assert_eq!(PatternHint::DigitsOnly.id(), "digits_only");
    }

    #[test]
    fn buttons_and_focus_for_all_kinds() {
        let confirm = DialogModel::confirm("Continue?", "Do the thing.");
        let destructive = DialogModel::destructive_confirm("Delete?", "It cannot be undone.");
        let input = DialogModel::text_input("Rename", "Type a name.", TextInputSpec::new("Name", "", 40, false));

        for model in [&confirm, &destructive, &input] {
            let buttons = model.buttons();
            assert_eq!(buttons.len(), 2);
            let primary = buttons
                .iter()
                .filter(|b| **b == DialogButton::Primary)
                .count();
            let secondary = buttons
                .iter()
                .filter(|b| **b == DialogButton::Secondary)
                .count();
            assert_eq!(primary, 1);
            assert_eq!(secondary, 1);
            assert_eq!(buttons.first(), Some(&DialogButton::Primary));
            assert_eq!(buttons.last(), Some(&DialogButton::Secondary));
            assert_eq!(model.initial_focus(), DialogButton::Secondary);
        }

        assert!(destructive.is_danger(DialogButton::Primary));
        assert!(!destructive.is_danger(DialogButton::Secondary));
        assert!(!confirm.is_danger(DialogButton::Primary));
        assert!(!input.is_danger(DialogButton::Primary));

        assert_eq!(confirm.kind(), DialogKind::Confirm);
        assert_eq!(destructive.kind(), DialogKind::DestructiveConfirm);
        assert_eq!(input.kind(), DialogKind::TextInput);
        assert_eq!(destructive.icon(), DialogIcon::Danger);
        assert!(input.input().is_some());
        assert!(confirm.input().is_none());
    }

    #[test]
    fn title_and_body_are_bounded() {
        let long_title = "T".repeat(MAX_TITLE_CHARS + 40);
        let long_body = "B".repeat(MAX_BODY_CHARS + 40);
        let model = DialogModel::confirm(&long_title, &long_body);
        assert_eq!(model.title().chars().count(), MAX_TITLE_CHARS);
        assert_eq!(model.body().chars().count(), MAX_BODY_CHARS);

        // A multibyte body is cut at a character boundary, never mid-character.
        // U+00E9 (e with acute) is two bytes, so a byte-wise cut would corrupt it.
        let multibyte = "\u{00e9}".repeat(MAX_BODY_CHARS + 5);
        let model_mb = DialogModel::confirm("Title", &multibyte);
        assert_eq!(model_mb.body().chars().count(), MAX_BODY_CHARS);
        // The cut body is still valid UTF-8 and starts with the expected char.
        assert_eq!(model_mb.body().chars().next(), Some('\u{00e9}'));
    }

    #[test]
    fn initial_text_is_bounded_and_icon_can_change() {
        let spec = TextInputSpec::new("Label", "1234567890", 4, true);
        assert_eq!(spec.max_chars(), 4);
        assert_eq!(spec.initial_text(), "1234");
        let model = DialogModel::text_input("t", "b", spec).with_icon(DialogIcon::Warning);
        assert_eq!(model.icon(), DialogIcon::Warning);
    }

    #[test]
    fn escape_result_per_kind() {
        for kind in DialogKind::ALL {
            let model = match kind {
                DialogKind::Confirm => DialogModel::confirm("t", "b"),
                DialogKind::DestructiveConfirm => DialogModel::destructive_confirm("t", "b"),
                DialogKind::TextInput => {
                    DialogModel::text_input("t", "b", TextInputSpec::new("n", "", 10, true))
                }
            };
            assert_eq!(model.escape_result(), DialogButton::Cancel);
        }
    }

    #[test]
    fn enter_result_activates_focused_or_falls_back() {
        let model = DialogModel::confirm("t", "b");
        assert_eq!(model.enter_result(DialogButton::Primary), DialogButton::Primary);
        assert_eq!(
            model.enter_result(DialogButton::Secondary),
            DialogButton::Secondary
        );
        // Cancel is not a template button, so Enter over it falls back to the
        // safe initial focus.
        assert_eq!(model.enter_result(DialogButton::Cancel), DialogButton::Secondary);
    }

    #[test]
    fn mask_click_per_kind() {
        let confirm = DialogModel::confirm("t", "b");
        let input = DialogModel::text_input("t", "b", TextInputSpec::new("n", "", 10, true));
        let destructive = DialogModel::destructive_confirm("t", "b");
        assert_eq!(confirm.mask_click_result(), Some(DialogButton::Cancel));
        assert_eq!(input.mask_click_result(), Some(DialogButton::Cancel));
        assert_eq!(destructive.mask_click_result(), None);
    }

    #[test]
    fn focus_cycling_wraps() {
        let model = DialogModel::confirm("t", "b");
        assert_eq!(model.focus_next(DialogButton::Primary), DialogButton::Secondary);
        assert_eq!(model.focus_next(DialogButton::Secondary), DialogButton::Primary);
        assert_eq!(model.focus_prev(DialogButton::Primary), DialogButton::Secondary);
        assert_eq!(model.focus_prev(DialogButton::Secondary), DialogButton::Primary);
        // A focus outside the template starts at the first (forward) or last
        // (backward) button.
        assert_eq!(model.focus_next(DialogButton::Cancel), DialogButton::Primary);
        assert_eq!(model.focus_prev(DialogButton::Cancel), DialogButton::Secondary);
    }

    #[test]
    fn validate_input_cases() {
        let spec = TextInputSpec::new("Name", "", 5, false);
        let model = DialogModel::text_input("t", "b", spec);
        assert_eq!(model.validate_input("abc"), Ok(()));
        assert_eq!(model.validate_input(""), Err(DialogError::InputEmpty));
        assert_eq!(model.validate_input("abcdef"), Err(DialogError::InputTooLong));
        assert_eq!(
            model.validate_input("ab\n"),
            Err(DialogError::InputHasControlChars)
        );

        // An empty value is accepted when the field allows it.
        let optional = DialogModel::text_input("t", "b", TextInputSpec::new("Name", "", 5, true));
        assert_eq!(optional.validate_input(""), Ok(()));
    }

    #[test]
    fn validate_pattern_hint() {
        let model = DialogModel::text_input("t", "b", digits_spec(6, false));
        assert_eq!(model.validate_input("123456"), Ok(()));
        assert_eq!(
            model.validate_input("12a"),
            Err(DialogError::PatternHintUnmet)
        );
        // The placeholder hint is available for the interface.
        let spec = digits_spec(6, false);
        assert_eq!(spec.pattern_hint(), Some("digits only"));
        assert_eq!(spec.required_pattern(), Some(PatternHint::DigitsOnly));
        assert!(PatternHint::Alphanumeric.matches("abc123"));
        assert!(!PatternHint::Alphanumeric.matches("abc 123"));
        assert!(PatternHint::NoWhitespace.matches("abc"));
        assert!(!PatternHint::LettersOnly.matches("abc1"));
    }

    #[test]
    fn validate_rejects_non_text_input() {
        let model = DialogModel::confirm("t", "b");
        assert_eq!(model.validate_input("anything"), Err(DialogError::NotTextInput));
    }

    #[test]
    fn body_scroll_boundaries() {
        let model = DialogModel::confirm("t", "b");

        let empty = model.body_scroll(0);
        assert_eq!(empty.total_lines(), 0);
        assert_eq!(empty.visible_lines(), 0);
        assert!(!empty.is_scrollable());
        let empty_window = empty.window(5);
        assert!(empty_window.is_empty());

        let short = model.body_scroll(5);
        assert!(!short.is_scrollable());
        let short_window = short.window(0);
        assert_eq!(short_window.first(), 0);
        assert_eq!(short_window.end(), 5);
        assert_eq!(short_window.len(), 5);

        let exact = model.body_scroll(MAX_VISIBLE_BODY_LINES);
        assert!(!model.body_is_scrollable(MAX_VISIBLE_BODY_LINES));
        assert_eq!(exact.window(0).len(), MAX_VISIBLE_BODY_LINES);

        let long = model.body_scroll(MAX_VISIBLE_BODY_LINES + 3);
        assert!(long.is_scrollable());
        assert!(model.body_is_scrollable(MAX_VISIBLE_BODY_LINES + 3));
        assert_eq!(long.max_first_line(), 3);
        let top = long.window(0);
        assert_eq!(top.first(), 0);
        assert_eq!(top.end(), MAX_VISIBLE_BODY_LINES);
        // A stale or too-large offset is clamped into the body.
        let bottom = long.window(9999);
        assert_eq!(bottom.first(), 3);
        assert_eq!(bottom.end(), MAX_VISIBLE_BODY_LINES + 3);
        assert_eq!(bottom.len(), MAX_VISIBLE_BODY_LINES);
    }

    #[test]
    fn error_codes_are_unique_and_non_empty() {
        let mut codes: Vec<&'static str> = Vec::new();
        for error in [
            DialogError::InputTooLong,
            DialogError::InputHasControlChars,
            DialogError::InputEmpty,
            DialogError::PatternHintUnmet,
            DialogError::NotTextInput,
        ] {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(!codes.contains(&code));
            codes.push(code);
        }
        assert_eq!(codes.len(), 5);
    }

    #[test]
    fn error_display_and_trait_object() {
        assert_eq!(
            DialogError::InputTooLong.to_string(),
            "input exceeds the maximum length"
        );
        assert_eq!(
            DialogError::PatternHintUnmet.to_string(),
            "input does not match the required pattern"
        );
        let boxed: Box<dyn std::error::Error> = Box::new(DialogError::NotTextInput);
        assert_eq!(boxed.to_string(), "the dialog has no text input to validate");
    }

    #[test]
    fn extreme_input_never_panics() {
        // Empty title and body.
        let empty = DialogModel::confirm("", "");
        assert_eq!(empty.title(), "");
        assert_eq!(empty.body(), "");

        // A spec with the largest possible max: it is clamped, so a value at the
        // cap passes and one over it is refused, without panic.
        let spec = TextInputSpec::new("N", "", usize::MAX, false);
        let model = DialogModel::text_input("t", "b", spec);
        assert_eq!(model.input().map(|s| s.max_chars()), Some(MAX_INPUT_CHARS));
        let at_cap = "a".repeat(MAX_INPUT_CHARS);
        let over_cap = "a".repeat(MAX_INPUT_CHARS + 10);
        assert_eq!(model.validate_input(&at_cap), Ok(()));
        assert_eq!(model.validate_input(&over_cap), Err(DialogError::InputTooLong));

        // A zero-width field accepts only the empty string.
        let zero = DialogModel::text_input("t", "b", TextInputSpec::new("N", "", 0, true));
        assert_eq!(zero.validate_input(""), Ok(()));
        assert_eq!(zero.validate_input("a"), Err(DialogError::InputTooLong));

        // A huge line count windows without overflow.
        let scroll = model.body_scroll(usize::MAX);
        assert!(scroll.is_scrollable());
        let window = scroll.window(usize::MAX);
        assert_eq!(window.end(), usize::MAX);
    }
}
