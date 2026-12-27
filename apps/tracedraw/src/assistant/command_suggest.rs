//! Assistant suggestion overlay logic (E66).
//!
//! This module holds the pure rules behind the assistant input box's
//! suggestion overlay: which trigger is active at the cursor, how the
//! suggestions are filtered and ranked, and the keyboard selection state
//! machine with an input-method-editor (IME) composing guard.
//!
//! The module never invents catalogue entries. The host supplies the
//! candidates through a [`SuggestionSource`] (or a plain `&[Suggestion]`)
//! and the caller feeds the ranked list to [`SuggestState`]. There is no
//! interface rendering, no network, no clock and no file access here, so
//! it builds for `wasm32` unchanged. Every input is bounded: the query is
//! cut to [`MAX_QUERY_CHARS`] characters, the candidates to
//! [`MAX_SUGGESTIONS`], and every suggestion field has its own limit.

use std::error::Error;
use std::fmt;
use std::ops::Range;

/// The largest query accepted by [`detect_trigger`], in characters. A
/// longer typed token is cut on a character boundary and the reported
/// range still covers the whole token so a chosen suggestion replaces
/// everything the user typed after the trigger.
pub const MAX_QUERY_CHARS: usize = 64;

/// The most suggestions one ranking pass returns. Extra matches are
/// dropped from the end of the sorted list.
pub const MAX_SUGGESTIONS: usize = 8;

/// The largest suggestion id, in characters.
pub const MAX_ID_CHARS: usize = 64;

/// The largest suggestion label, in characters.
pub const MAX_LABEL_CHARS: usize = 120;

/// The largest suggestion detail, in characters.
pub const MAX_DETAIL_CHARS: usize = 160;

/// The largest suggestion replacement text, in characters.
pub const MAX_REPLACEMENT_CHARS: usize = 256;

/// What opened the suggestion overlay at the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SuggestTrigger {
    /// The user typed `/` to ask for commands.
    Slash,
    /// The user typed `@` to reference an object.
    At,
    /// The user typed a plain keyword to search objects and layers.
    Keyword,
}

impl SuggestTrigger {
    /// A stable snake_case code for the trigger, safe to store or send.
    pub fn code(&self) -> &'static str {
        match self {
            SuggestTrigger::Slash => "slash",
            SuggestTrigger::At => "at",
            SuggestTrigger::Keyword => "keyword",
        }
    }
}

/// The group a suggestion is shown under.
///
/// The declaration order is the display order: commands first, then
/// objects, then layers. Ranking breaks ties by this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SuggestGroup {
    /// A command the assistant can run.
    Command,
    /// An object in the drawing.
    Object,
    /// A layer in the drawing.
    Layer,
}

impl SuggestGroup {
    /// A stable snake_case code for the group, safe to store or send.
    pub fn code(&self) -> &'static str {
        match self {
            SuggestGroup::Command => "command",
            SuggestGroup::Object => "object",
            SuggestGroup::Layer => "layer",
        }
    }
}

/// One candidate suggestion supplied by the host.
///
/// Values are bounded by the `MAX_*_CHARS` constants; [`Suggestion::new`]
/// and [`Suggestion::with_detail`] reject anything that is empty where it
/// must not be, too long, or holds a control character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// The stable identifier the host uses to recognise the item.
    pub id: String,
    /// The short text shown in the overlay.
    pub label: String,
    /// An optional second line of text.
    pub detail: Option<String>,
    /// The group the item is shown under.
    pub group: SuggestGroup,
    /// The text that replaces the trigger token when the item is
    /// confirmed.
    pub replacement: String,
}

impl Suggestion {
    /// Build a suggestion, checking the id, label and replacement.
    ///
    /// The detail starts empty; set it with [`Suggestion::with_detail`].
    pub fn new(
        id: &str,
        label: &str,
        group: SuggestGroup,
        replacement: &str,
    ) -> Result<Suggestion, SuggestError> {
        if id.trim().is_empty() {
            return Err(SuggestError::EmptyId);
        }
        if id.chars().count() > MAX_ID_CHARS {
            return Err(SuggestError::IdTooLong);
        }
        if label.trim().is_empty() {
            return Err(SuggestError::EmptyLabel);
        }
        if label.chars().count() > MAX_LABEL_CHARS {
            return Err(SuggestError::LabelTooLong);
        }
        if replacement.chars().count() > MAX_REPLACEMENT_CHARS {
            return Err(SuggestError::ReplacementTooLong);
        }
        if has_control(id) || has_control(label) || has_control(replacement) {
            return Err(SuggestError::ControlCharacter);
        }
        Ok(Suggestion {
            id: id.to_string(),
            label: label.to_string(),
            detail: None,
            group,
            replacement: replacement.to_string(),
        })
    }

    /// Attach the optional detail line, bounded by [`MAX_DETAIL_CHARS`].
    pub fn with_detail(mut self, detail: &str) -> Result<Suggestion, SuggestError> {
        if detail.chars().count() > MAX_DETAIL_CHARS {
            return Err(SuggestError::DetailTooLong);
        }
        if has_control(detail) {
            return Err(SuggestError::ControlCharacter);
        }
        self.detail = Some(detail.to_string());
        Ok(self)
    }
}

/// A host-supplied catalogue of suggestions per trigger.
///
/// The module stays independent of the panel: the host implements this
/// trait (or simply passes a `&[Suggestion]` to [`filter_and_rank`]) and
/// the module never invents entries of its own.
pub trait SuggestionSource {
    /// Return the candidates the host offers for `trigger`.
    fn candidates(&self, trigger: SuggestTrigger) -> Vec<Suggestion>;
}

/// The active query at the cursor, as found by [`detect_trigger`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestQuery {
    /// Which trigger opened the overlay.
    pub trigger: SuggestTrigger,
    /// The text typed after the trigger, cut to [`MAX_QUERY_CHARS`].
    pub query: String,
    /// The byte range in the source text that a confirmed suggestion
    /// replaces, from the trigger to the cursor.
    pub range: Range<usize>,
}

/// Detect the active suggestion trigger at `cursor` in `text`.
///
/// The token is the run of non-whitespace characters that ends at the
/// cursor (a cursor past the end is clamped to the end, and a cursor in
/// the middle of a character is moved back to the previous boundary).
/// The first character of the token decides the trigger:
///
/// - `/` gives [`SuggestTrigger::Slash`], the query is the rest of the
///   token (possibly empty, so a bare `/` lists commands).
/// - `@` gives [`SuggestTrigger::At`], the query is the rest of the
///   token (possibly empty, so a bare `@` lists objects).
/// - anything else gives [`SuggestTrigger::Keyword`] with the whole token
///   as the query; an empty token (cursor after whitespace or at the
///   start) gives no trigger.
///
/// Whitespace ends a token, so typing a space after `/cm` closes the
/// overlay and typing `/cm x` opens a fresh keyword query `x`. A cursor
/// placed before the trigger (for example at index 0 of `/cm`) sees no
/// token and gives `None`. A token that holds any control character is
/// refused with `None`. The query is cut to [`MAX_QUERY_CHARS`], while
/// the returned range covers the whole typed token so a confirm replaces
/// everything after the trigger.
pub fn detect_trigger(text: &str, cursor: usize) -> Option<SuggestQuery> {
    let clamped = clamp_cursor(text, cursor);
    let head = text.get(..clamped)?;
    let mut token_start = 0usize;
    for (idx, ch) in head.char_indices().rev() {
        if ch.is_whitespace() {
            token_start = idx + ch.len_utf8();
            break;
        }
    }
    let token = head.get(token_start..)?;
    let first = token.chars().next()?;
    let (trigger, raw_query) = match first {
        '/' => (SuggestTrigger::Slash, token.get(first.len_utf8()..)?),
        '@' => (SuggestTrigger::At, token.get(first.len_utf8()..)?),
        _ => (SuggestTrigger::Keyword, token),
    };
    if raw_query.chars().any(|c| c.is_control()) {
        return None;
    }
    let query = bound_chars(raw_query, MAX_QUERY_CHARS);
    Some(SuggestQuery {
        trigger,
        query,
        range: token_start..clamped,
    })
}

/// Filter `candidates` against `query` and return them best first.
///
/// Matching is on the label, case-insensitive for ASCII and by plain
/// substring for other scripts, so Chinese text matches as a substring.
/// Results are ranked by tier and then by group order and candidate
/// order, giving the same list for the same input:
///
/// - tier 0: the label equals the query (any script);
/// - tier 1: the label starts with the query;
/// - tier 2: the label contains the query elsewhere.
///
/// An empty query lists every candidate (all at tier 0, so the group and
/// candidate order decide). The list is cut to [`MAX_SUGGESTIONS`] after
/// sorting.
pub fn filter_and_rank(candidates: &[Suggestion], query: &SuggestQuery) -> Vec<Suggestion> {
    let needle = query.query.to_lowercase();
    let mut scored: Vec<(u8, SuggestGroup, usize, &Suggestion)> = Vec::new();
    for (index, cand) in candidates.iter().enumerate() {
        if let Some(tier) = match_tier(&cand.label, &needle) {
            scored.push((tier, cand.group, index, cand));
        }
    }
    scored.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.cmp(&right.1))
            .then_with(|| left.2.cmp(&right.2))
    });
    scored
        .into_iter()
        .take(MAX_SUGGESTIONS)
        .map(|(_, _, _, cand)| cand.clone())
        .collect()
}

/// The keyboard selection state of the overlay.
///
/// The host calls [`SuggestState::set_candidates`] with the ranked list,
/// then forwards key presses: [`SuggestState::move_up`] and
/// [`SuggestState::move_down`] (both wrap), [`SuggestState::confirm`]
/// (Enter) and [`SuggestState::close`] (Esc). While an IME composition is
/// active every key and confirm call is ignored and the state does not
/// change; the host sets the flag with [`SuggestState::set_composing`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SuggestState {
    open: bool,
    selected: Option<usize>,
    candidates: Vec<Suggestion>,
    composing: bool,
}

impl SuggestState {
    /// A closed overlay with no candidates and no composition.
    pub fn new() -> SuggestState {
        SuggestState {
            open: false,
            selected: None,
            candidates: Vec::new(),
            composing: false,
        }
    }

    /// Whether the overlay is showing candidates.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The selected candidate index, if any.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// The current candidates, in display order.
    pub fn candidates(&self) -> &[Suggestion] {
        &self.candidates
    }

    /// Whether an IME composition is active.
    pub fn is_composing(&self) -> bool {
        self.composing
    }

    /// Set the IME composition flag. While it is true every key and
    /// confirm call is ignored and the state does not change.
    pub fn set_composing(&mut self, composing: bool) {
        self.composing = composing;
    }

    /// Replace the candidates and reset the selection.
    ///
    /// The list is cut to [`MAX_SUGGESTIONS`]. A non-empty list opens the
    /// overlay and selects the first item; an empty list closes it and
    /// clears the selection.
    pub fn set_candidates(&mut self, mut candidates: Vec<Suggestion>) {
        if candidates.len() > MAX_SUGGESTIONS {
            candidates.truncate(MAX_SUGGESTIONS);
        }
        self.open = !candidates.is_empty();
        self.selected = if candidates.is_empty() {
            None
        } else {
            Some(0)
        };
        self.candidates = candidates;
    }

    /// Move the selection up one, wrapping from the first to the last.
    ///
    /// With no selection the last item is chosen; with the overlay closed
    /// or empty nothing changes.
    pub fn move_up(&mut self) {
        if self.composing || !self.open {
            return;
        }
        let len = self.candidates.len();
        if len == 0 {
            return;
        }
        self.selected = Some(match self.selected {
            Some(0) | None => len - 1,
            Some(index) => index - 1,
        });
    }

    /// Move the selection down one, wrapping from the last to the first.
    ///
    /// With no selection the first item is chosen; with the overlay
    /// closed or empty nothing changes.
    pub fn move_down(&mut self) {
        if self.composing || !self.open {
            return;
        }
        let len = self.candidates.len();
        if len == 0 {
            return;
        }
        self.selected = Some(match self.selected {
            None => 0,
            Some(index) => (index + 1) % len,
        });
    }

    /// Confirm the selected item (Enter), returning a copy of it.
    ///
    /// Returns `None` while composing, when the overlay is closed, or
    /// when nothing is selected.
    pub fn confirm(&mut self) -> Option<Suggestion> {
        if self.composing || !self.open {
            return None;
        }
        let index = self.selected?;
        self.candidates.get(index).cloned()
    }

    /// Close the overlay (Esc), clearing the selection and candidates.
    ///
    /// Ignored while composing, so an in-progress composition never
    /// dismisses the overlay.
    pub fn close(&mut self) {
        if self.composing {
            return;
        }
        self.open = false;
        self.selected = None;
        self.candidates.clear();
    }
}

/// Why a suggestion could not be built.
///
/// Each variant has a stable snake_case [`SuggestError::code`] and a
/// fixed English [`fmt::Display`]; the message never echoes the offending
/// input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestError {
    /// The id is empty after trimming.
    EmptyId,
    /// The id is past [`MAX_ID_CHARS`].
    IdTooLong,
    /// The label is empty after trimming.
    EmptyLabel,
    /// The label is past [`MAX_LABEL_CHARS`].
    LabelTooLong,
    /// The detail is past [`MAX_DETAIL_CHARS`].
    DetailTooLong,
    /// The replacement is past [`MAX_REPLACEMENT_CHARS`].
    ReplacementTooLong,
    /// A field holds a control character.
    ControlCharacter,
}

impl SuggestError {
    /// A stable snake_case code for the error.
    pub fn code(&self) -> &'static str {
        match self {
            SuggestError::EmptyId => "empty_id",
            SuggestError::IdTooLong => "id_too_long",
            SuggestError::EmptyLabel => "empty_label",
            SuggestError::LabelTooLong => "label_too_long",
            SuggestError::DetailTooLong => "detail_too_long",
            SuggestError::ReplacementTooLong => "replacement_too_long",
            SuggestError::ControlCharacter => "control_character",
        }
    }
}

impl fmt::Display for SuggestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SuggestError::EmptyId => write!(f, "the suggestion id is empty"),
            SuggestError::IdTooLong => {
                write!(f, "the suggestion id is past {MAX_ID_CHARS} characters")
            }
            SuggestError::EmptyLabel => write!(f, "the suggestion label is empty"),
            SuggestError::LabelTooLong => {
                write!(f, "the suggestion label is past {MAX_LABEL_CHARS} characters")
            }
            SuggestError::DetailTooLong => {
                write!(f, "the suggestion detail is past {MAX_DETAIL_CHARS} characters")
            }
            SuggestError::ReplacementTooLong => {
                write!(
                    f,
                    "the suggestion replacement is past {MAX_REPLACEMENT_CHARS} characters"
                )
            }
            SuggestError::ControlCharacter => {
                write!(f, "a suggestion field holds a control character")
            }
        }
    }
}

impl Error for SuggestError {}

fn clamp_cursor(text: &str, cursor: usize) -> usize {
    let mut clamped = cursor;
    if clamped > text.len() {
        clamped = text.len();
    }
    while clamped > 0 && !text.is_char_boundary(clamped) {
        clamped -= 1;
    }
    clamped
}

fn bound_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

fn has_control(text: &str) -> bool {
    text.chars().any(|c| c.is_control())
}

fn match_tier(label: &str, needle: &str) -> Option<u8> {
    if needle.is_empty() {
        return Some(0);
    }
    let label_lower = label.to_lowercase();
    if label_lower == needle {
        return Some(0);
    }
    if label_lower.starts_with(needle) {
        return Some(1);
    }
    if label_lower.contains(needle) {
        return Some(2);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    fn sug(id: &str, label: &str, group: SuggestGroup, replacement: &str) -> Suggestion {
        Suggestion::new(id, label, group, replacement).expect("a valid suggestion")
    }

    fn query_of(text: &str, cursor: usize) -> SuggestQuery {
        detect_trigger(text, cursor).expect("a trigger")
    }

    // 1
    #[test]
    fn slash_trigger_reads_the_token_after_the_slash() {
        let q = query_of("/reb", 4);
        assert_eq!(q.trigger, SuggestTrigger::Slash);
        assert_eq!(q.query, "reb");
        assert_eq!(q.range, 0..4);
        // A bare slash lists commands with an empty query.
        let bare = query_of("/", 1);
        assert_eq!(bare.trigger, SuggestTrigger::Slash);
        assert_eq!(bare.query, "");
        assert_eq!(bare.range, 0..1);
    }

    // 2
    #[test]
    fn at_trigger_reads_the_token_after_the_at_sign() {
        let q = query_of("hello @rect", 11);
        assert_eq!(q.trigger, SuggestTrigger::At);
        assert_eq!(q.query, "rect");
        assert_eq!(q.range, 6..11);
    }

    // 3
    #[test]
    fn keyword_trigger_reads_the_whole_token() {
        let q = query_of("circle", 6);
        assert_eq!(q.trigger, SuggestTrigger::Keyword);
        assert_eq!(q.query, "circle");
        assert_eq!(q.range, 0..6);
        let after_space = query_of("draw line", 9);
        assert_eq!(after_space.trigger, SuggestTrigger::Keyword);
        assert_eq!(after_space.query, "line");
        assert_eq!(after_space.range, 5..9);
    }

    // 4
    #[test]
    fn empty_text_and_blank_text_give_no_trigger() {
        assert!(detect_trigger("", 0).is_none());
        assert!(detect_trigger("   ", 3).is_none());
        assert!(detect_trigger("/cmd ", 5).is_none());
    }

    // 5
    #[test]
    fn cursor_positions_are_deterministic() {
        // Cursor before the trigger sees no token.
        assert!(detect_trigger("/abc", 0).is_none());
        // Cursor right after the slash gives an empty slash query.
        let just_after = query_of("/abc", 1);
        assert_eq!(just_after.trigger, SuggestTrigger::Slash);
        assert_eq!(just_after.query, "");
        // Cursor inside a multibyte character moves back to the boundary.
        assert!(detect_trigger("汉字", 1).is_none());
        // Cursor past the end is clamped to the end.
        let past = query_of("abc", usize::MAX);
        assert_eq!(past.query, "abc");
    }

    // 6
    #[test]
    fn whitespace_ends_the_token() {
        let closed = detect_trigger("/cmd x", 6);
        let Some(closed) = closed else {
            panic!("expected a keyword query after the space");
        };
        assert_eq!(closed.trigger, SuggestTrigger::Keyword);
        assert_eq!(closed.query, "x");
        // A tab after the token closes the overlay.
        assert!(detect_trigger("@obj\t", 5).is_none());
    }

    // 7
    #[test]
    fn the_query_is_bounded_to_the_character_limit() {
        let long = format!("/{}", "a".repeat(MAX_QUERY_CHARS + 20));
        let len = long.len();
        let q = query_of(&long, len);
        assert_eq!(q.query.chars().count(), MAX_QUERY_CHARS);
        // The range still covers the whole typed token.
        assert_eq!(q.range, 0..len);
    }

    // 8
    #[test]
    fn control_characters_are_refused() {
        assert!(detect_trigger("/a\u{0001}b", 4).is_none());
        assert!(detect_trigger("a\u{007f}b", 3).is_none());
        assert!(detect_trigger("@\u{0000}", 2).is_none());
    }

    // 9
    #[test]
    fn prefix_matches_rank_above_substring_matches() {
        let candidates = vec![
            sug("direct", "direct", SuggestGroup::Command, "x"),
            sug("rectangle", "rectangle", SuggestGroup::Command, "x"),
            sug("rec", "rec", SuggestGroup::Command, "x"),
        ];
        let q = query_of("/rec", 4);
        let ranked = filter_and_rank(&candidates, &q);
        let ids: Vec<&str> = ranked.iter().map(|s| s.id.as_str()).collect();
        // Exact first, then the prefix, then the inner substring.
        assert_eq!(ids, vec!["rec", "rectangle", "direct"]);
    }

    // 10
    #[test]
    fn exact_matches_rank_above_chinese_prefix_and_substring() {
        let candidates = vec![
            sug("inner", "椭圆", SuggestGroup::Object, "x"),
            sug("prefix", "圆形", SuggestGroup::Object, "x"),
            sug("exact", "圆", SuggestGroup::Object, "x"),
        ];
        let q = query_of("/圆", "/圆".len());
        let ranked = filter_and_rank(&candidates, &q);
        let ids: Vec<&str> = ranked.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["exact", "prefix", "inner"]);
    }

    // 11
    #[test]
    fn chinese_text_matches_as_a_substring() {
        let candidates = vec![
            sug("a", "长方形矩形", SuggestGroup::Object, "x"),
            sug("b", "circle", SuggestGroup::Object, "x"),
        ];
        let q = query_of("矩", 3);
        let ranked = filter_and_rank(&candidates, &q);
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked.first().map(|s| s.id.as_str()), Some("a"));
    }

    // 12
    #[test]
    fn ties_break_by_group_then_candidate_order() {
        let candidates = vec![
            sug("l1", "item layer", SuggestGroup::Layer, "x"),
            sug("o1", "item object", SuggestGroup::Object, "x"),
            sug("c1", "item command", SuggestGroup::Command, "x"),
            sug("c2", "item command two", SuggestGroup::Command, "x"),
        ];
        let q = query_of("item", 4);
        let ranked = filter_and_rank(&candidates, &q);
        let ids: Vec<&str> = ranked.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["c1", "c2", "o1", "l1"]);
    }

    // 13
    #[test]
    fn results_are_truncated_to_the_limit() {
        let mut candidates = Vec::new();
        for index in 0..(MAX_SUGGESTIONS + 5) {
            candidates.push(sug(
                &format!("c{index}"),
                &format!("cmd{index}"),
                SuggestGroup::Command,
                "x",
            ));
        }
        let q = query_of("/cmd", 4);
        let ranked = filter_and_rank(&candidates, &q);
        assert_eq!(ranked.len(), MAX_SUGGESTIONS);
        assert_eq!(ranked.first().map(|s| s.id.as_str()), Some("c0"));
    }

    // 14
    #[test]
    fn an_empty_candidate_list_ranks_to_nothing() {
        let q = query_of("/x", 2);
        let ranked = filter_and_rank(&[], &q);
        assert!(ranked.is_empty());
    }

    // 15
    #[test]
    fn move_up_and_down_wrap_and_clamp() {
        let mut state = SuggestState::new();
        state.set_candidates(vec![
            sug("a", "a", SuggestGroup::Command, "x"),
            sug("b", "b", SuggestGroup::Command, "x"),
            sug("c", "c", SuggestGroup::Command, "x"),
        ]);
        assert!(state.is_open());
        assert_eq!(state.selected(), Some(0));
        state.move_up();
        assert_eq!(state.selected(), Some(2));
        state.move_down();
        assert_eq!(state.selected(), Some(0));
        state.move_down();
        assert_eq!(state.selected(), Some(1));

        // Empty candidates: moves do nothing.
        let mut empty = SuggestState::new();
        empty.set_candidates(Vec::new());
        assert!(!empty.is_open());
        empty.move_down();
        empty.move_up();
        assert_eq!(empty.selected(), None);
    }

    // 16
    #[test]
    fn enter_confirms_the_selected_item() {
        let mut state = SuggestState::new();
        state.set_candidates(vec![
            sug("a", "alpha", SuggestGroup::Command, "x"),
            sug("b", "beta", SuggestGroup::Command, "x"),
        ]);
        state.move_down();
        let confirmed = state.confirm();
        assert_eq!(confirmed.map(|s| s.id), Some("b".to_string()));
    }

    // 17
    #[test]
    fn esc_closes_and_resets_the_overlay() {
        let mut state = SuggestState::new();
        state.set_candidates(vec![sug("a", "alpha", SuggestGroup::Command, "x")]);
        assert!(state.is_open());
        state.close();
        assert!(!state.is_open());
        assert_eq!(state.selected(), None);
        assert!(state.candidates().is_empty());
    }

    // 18
    #[test]
    fn enter_without_a_selection_returns_none() {
        let mut fresh = SuggestState::new();
        assert!(fresh.confirm().is_none());
        let mut closed = SuggestState::new();
        closed.set_candidates(vec![sug("a", "alpha", SuggestGroup::Command, "x")]);
        closed.close();
        assert!(closed.confirm().is_none());
        let mut empty = SuggestState::new();
        empty.set_candidates(Vec::new());
        assert!(empty.confirm().is_none());
    }

    // 19
    #[test]
    fn composing_blocks_every_key_and_confirm() {
        let mut state = SuggestState::new();
        state.set_candidates(vec![
            sug("a", "alpha", SuggestGroup::Command, "x"),
            sug("b", "beta", SuggestGroup::Command, "x"),
        ]);
        state.set_composing(true);
        assert!(state.is_composing());
        let before = state.clone();
        state.move_down();
        state.move_up();
        assert!(state.confirm().is_none());
        state.close();
        assert_eq!(state, before);
        // Releasing the composition lets the keys work again.
        state.set_composing(false);
        state.move_down();
        assert_eq!(state.selected(), Some(1));
    }

    // 20
    #[test]
    fn codes_and_group_codes_are_stable() {
        assert_eq!(SuggestTrigger::Slash.code(), "slash");
        assert_eq!(SuggestTrigger::At.code(), "at");
        assert_eq!(SuggestTrigger::Keyword.code(), "keyword");
        assert_eq!(SuggestGroup::Command.code(), "command");
        assert_eq!(SuggestGroup::Object.code(), "object");
        assert_eq!(SuggestGroup::Layer.code(), "layer");
    }

    // 21
    #[test]
    fn error_codes_are_unique_and_snake_case() {
        let errors = [
            SuggestError::EmptyId,
            SuggestError::IdTooLong,
            SuggestError::EmptyLabel,
            SuggestError::LabelTooLong,
            SuggestError::DetailTooLong,
            SuggestError::ReplacementTooLong,
            SuggestError::ControlCharacter,
        ];
        let mut seen = std::collections::HashSet::new();
        for error in errors {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(code
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '_'));
            assert!(seen.insert(code), "duplicate code {code}");
        }
        assert_eq!(seen.len(), errors.len());
    }

    // 22
    #[test]
    fn error_display_and_error_trait_are_fixed_english() {
        let error = SuggestError::LabelTooLong;
        let message = format!("{error}");
        assert!(!message.is_empty());
        assert!(message.contains("label"));
        // It behaves as a standard error and never echoes the input.
        fn assert_is_error(value: &dyn Error) -> String {
            format!("{value}")
        }
        assert_eq!(assert_is_error(&error), message);
        assert!(error.source().is_none());
    }

    // 23
    #[test]
    fn extreme_inputs_never_panic() {
        let huge = "a".repeat(100_000);
        assert_eq!(
            detect_trigger(&huge, huge.len()).map(|q| q.query.chars().count()),
            Some(MAX_QUERY_CHARS)
        );
        assert!(detect_trigger("", 0).is_none());
        assert!(detect_trigger("abc", usize::MAX).is_some());
        assert!(detect_trigger("汉字", 100).is_some());
        let q = query_of("/cmd", 4);
        let mut state = SuggestState::new();
        state.set_candidates(Vec::new());
        state.move_up();
        state.move_down();
        assert!(filter_and_rank(&[], &q).is_empty());
    }
}
