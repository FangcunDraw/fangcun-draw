//! E15: the Fangcun Assistant panel's collapsible sections and their
//! status badges (GitHub Issue #185).
//!
//! The panel shows many blocks: the drawing context, the instruction
//! box, the quick presets, the selected objects, the edit check, the
//! exact move, the instruction preview, the isolated preview, the
//! recent actions and the connection manager. Every block is a section
//! that can be folded away, so the panel stays short in a narrow
//! docker.
//!
//! Two rules shape this module:
//!
//! - The fold state belongs to the panel's own state
//!   ([`crate::assistant::panel_input::PanelState`]), never to a
//!   global variable, so it survives switching pages, closing the
//!   panel and reopening it inside the same session.
//! - A badge never carries a number of its own. It reads the live
//!   state (the selection, the guard report, the preview, the
//!   connections) and reports what it found, so the badge and the
//!   block below it can never disagree.
//!
//! Everything here is plain logic: the interface only asks what a
//! section's badge says and whether the section is folded.

use crate::i18n::{tr, trf};

/// One collapsible block of the assistant panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SectionId {
    /// The selected objects.
    Selection,
    /// The instruction box with the status line.
    Instruction,
    /// The quick instruction presets.
    Presets,
    /// The edit check: why the selection cannot be edited yet.
    Guard,
    /// The exact move form and the teaching buttons.
    Move,
    /// The instruction preview with its steps.
    Sequence,
    /// The isolated preview of a single move.
    Preview,
    /// The proof copy: saving the page as a PDF.
    Proof,
    /// The recent assistant actions and their undo.
    History,
    /// The connection manager.
    Connections,
}

impl SectionId {
    /// Every section, in the order the panel draws them.
    pub const ALL: [SectionId; 10] = [
        SectionId::Instruction,
        SectionId::Presets,
        SectionId::Selection,
        SectionId::Guard,
        SectionId::Move,
        SectionId::Sequence,
        SectionId::Preview,
        SectionId::Proof,
        SectionId::History,
        SectionId::Connections,
    ];

    /// The section's name in the interface.
    pub fn key(self) -> &'static str {
        match self {
            SectionId::Selection => "assistant.objects",
            SectionId::Instruction => "assistant.input_section",
            SectionId::Presets => "preset.section",
            SectionId::Guard => "assistant.guard_section",
            SectionId::Move => "assistant.move_section",
            SectionId::Sequence => "assistant.sequence_section",
            SectionId::Preview => "assistant.preview_section",
            SectionId::Proof => "assistant.proof_section",
            SectionId::History => "assistant.history_section",
            SectionId::Connections => "conn.title",
        }
    }

    /// The section's name, translated.
    pub fn title(self) -> String {
        tr(self.key())
    }
}

/// Which sections start folded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoldDefaults {
    /// The instruction box is open: it is the panel's main purpose.
    pub instruction: bool,
    /// The presets are open: they are the quickest way in.
    pub presets: bool,
    /// The selected objects are open: the count matters.
    pub selection: bool,
    /// The edit check is folded: it explains itself when it blocks.
    pub guard: bool,
    /// The exact move is open: it is the panel's main tool.
    pub move_open: bool,
    /// The instruction preview is open: it appears only while a
    /// preview is pending, and its steps must be visible then.
    pub sequence: bool,
    /// The isolated preview is open: it appears only while a preview
    /// is pending, and its Apply and Cancel must be visible then.
    pub preview: bool,
    /// The proof copy is folded: it is a rarely used action.
    pub proof: bool,
    /// The recent actions are folded: they are read, not edited.
    pub history: bool,
    /// The connection manager is folded: it is a rarely used action.
    pub connections: bool,
}

impl Default for FoldDefaults {
    fn default() -> Self {
        Self {
            instruction: true,
            presets: true,
            selection: true,
            guard: false,
            move_open: true,
            sequence: true,
            preview: true,
            proof: false,
            history: false,
            connections: false,
        }
    }
}

impl FoldDefaults {
    /// Whether the section starts open.
    pub fn open(self, section: SectionId) -> bool {
        match section {
            SectionId::Instruction => self.instruction,
            SectionId::Presets => self.presets,
            SectionId::Selection => self.selection,
            SectionId::Guard => self.guard,
            SectionId::Move => self.move_open,
            SectionId::Sequence => self.sequence,
            SectionId::Preview => self.preview,
            SectionId::Proof => self.proof,
            SectionId::History => self.history,
            SectionId::Connections => self.connections,
        }
    }
}

/// How a badge reads: the ink it uses and the meaning of its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeTone {
    /// All is well.
    Good,
    /// Nothing to report.
    Idle,
    /// Something needs attention.
    Warn,
}

impl BadgeTone {
    /// The tone's name in the interface, for screen readers.
    pub fn key(self) -> &'static str {
        match self {
            BadgeTone::Good => "assistant.badge_tone_good",
            BadgeTone::Idle => "assistant.badge_tone_idle",
            BadgeTone::Warn => "assistant.badge_tone_warn",
        }
    }
}

/// What a section's badge says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Badge {
    /// The short text drawn in the badge.
    pub text: String,
    /// The tone of the badge.
    pub tone: BadgeTone,
    /// The full sentence a screen reader reads instead.
    pub description: String,
}

impl Badge {
    /// A badge with a tone and a description.
    fn new(tone: BadgeTone, text: String, description: String) -> Self {
        Self {
            text,
            tone,
            description,
        }
    }

    /// The badge of a section that has nothing to report.
    fn idle() -> Self {
        Self::new(
            BadgeTone::Idle,
            tr("assistant.badge_none"),
            tr("assistant.badge_none_desc"),
        )
    }

    /// The badge of a section that is ready.
    fn good() -> Self {
        Self::new(
            BadgeTone::Good,
            tr("assistant.badge_ok"),
            tr("assistant.badge_ready_desc"),
        )
    }
}

/// The state the badges are computed from. Every field is read from
/// the live application state; nothing here is a stored number.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BadgeState {
    /// How many objects are selected.
    pub selected: usize,
    /// How many selected objects cannot be edited yet.
    pub blocked: usize,
    /// Whether the edit check found the selection editable.
    pub ready: bool,
    /// How many objects the pending preview would move.
    pub preview_count: usize,
    /// Whether a preview is waiting for a confirmation.
    pub preview_ready: bool,
    /// Whether a preview exists but can no longer be applied.
    pub preview_stale: bool,
    /// How many instructions are waiting for a clarification.
    pub needs_clarification: bool,
    /// How many quick presets are on offer.
    pub presets: usize,
    /// How many recent actions can be undone.
    pub history: usize,
    /// Whether the page can be saved as a proof copy.
    pub can_save_proof: bool,
    /// How many connections are set up and valid.
    pub connections_ready: usize,
    /// How many connections there are.
    pub connections_total: usize,
    /// Whether the connection manager is doing work right now.
    pub connections_busy: bool,
}

/// The badge of the selected objects block: how many are selected.
pub fn selection_badge(state: &BadgeState) -> Badge {
    let text = state.selected.to_string();
    let description = trf("assistant.badge_selected_desc", &[("n", &text)]);
    let tone = if state.selected == 0 {
        BadgeTone::Warn
    } else {
        BadgeTone::Good
    };
    Badge::new(tone, text, description)
}

/// The badge of the instruction block: the state of the panel itself.
pub fn instruction_badge(state: &BadgeState) -> Badge {
    if state.needs_clarification {
        return Badge::new(
            BadgeTone::Warn,
            tr("assistant.badge_attention"),
            tr("assistant.badge_attention_desc"),
        );
    }
    if state.preview_stale {
        return Badge::new(
            BadgeTone::Warn,
            tr("assistant.badge_stale"),
            tr("assistant.badge_stale_desc"),
        );
    }
    if state.preview_ready {
        let text = state.preview_count.to_string();
        let description = trf("assistant.badge_preview_desc", &[("n", &text)]);
        return Badge::new(BadgeTone::Good, text, description);
    }
    let text = state.selected.to_string();
    let description = trf("assistant.badge_selected_desc", &[("n", &text)]);
    Badge::new(BadgeTone::Idle, text, description)
}

/// The badge of the presets block: how many presets are on offer.
pub fn presets_badge(state: &BadgeState) -> Badge {
    let text = state.presets.to_string();
    let description = trf("assistant.badge_presets_desc", &[("n", &text)]);
    Badge::new(BadgeTone::Idle, text, description)
}

/// The badge of the edit check: how many objects block the edit.
pub fn guard_badge(state: &BadgeState) -> Badge {
    if state.blocked > 0 {
        let text = state.blocked.to_string();
        let description = trf("assistant.badge_blocked_desc", &[("n", &text)]);
        return Badge::new(BadgeTone::Warn, text, description);
    }
    if state.ready {
        return Badge::good();
    }
    Badge::idle()
}

/// The badge of the exact move block: whether the move can run.
pub fn move_badge(state: &BadgeState) -> Badge {
    if state.ready && state.selected > 0 {
        Badge::good()
    } else {
        Badge::idle()
    }
}

/// The badge of the instruction preview: the steps it holds.
pub fn sequence_badge(state: &BadgeState) -> Badge {
    if state.preview_stale {
        return Badge::new(
            BadgeTone::Warn,
            tr("assistant.badge_stale"),
            tr("assistant.badge_stale_desc"),
        );
    }
    if state.preview_ready {
        let text = state.preview_count.to_string();
        let description = trf("assistant.badge_preview_desc", &[("n", &text)]);
        return Badge::new(BadgeTone::Good, text, description);
    }
    Badge::idle()
}

/// The badge of the isolated preview: whether it can still be applied.
pub fn preview_badge(state: &BadgeState) -> Badge {
    sequence_badge(state)
}

/// The badge of the proof copy block: whether a page can be saved.
pub fn proof_badge(state: &BadgeState) -> Badge {
    if state.can_save_proof {
        Badge::good()
    } else {
        Badge::idle()
    }
}

/// The badge of the recent actions block: how many actions can be undone.
pub fn history_badge(state: &BadgeState) -> Badge {
    let text = state.history.to_string();
    let description = trf("assistant.badge_history_desc", &[("n", &text)]);
    let tone = if state.history == 0 {
        BadgeTone::Idle
    } else {
        BadgeTone::Good
    };
    Badge::new(tone, text, description)
}

/// The badge of the connection manager: how many channels are set up.
pub fn connections_badge(state: &BadgeState) -> Badge {
    if state.connections_busy {
        return Badge::new(
            BadgeTone::Warn,
            tr("assistant.badge_busy"),
            tr("assistant.badge_busy_desc"),
        );
    }
    let ready = state.connections_ready;
    let total = state.connections_total;
    let text = format!("{ready}/{total}");
    let description = trf(
        "assistant.badge_connections_desc",
        &[("ready", &ready.to_string()), ("total", &total.to_string())],
    );
    let tone = if total > 0 && ready == total {
        BadgeTone::Good
    } else if ready > 0 {
        BadgeTone::Warn
    } else {
        BadgeTone::Idle
    };
    Badge::new(tone, text, description)
}

/// The badge of one section, computed from the live state.
pub fn badge_for(section: SectionId, state: &BadgeState) -> Badge {
    match section {
        SectionId::Selection => selection_badge(state),
        SectionId::Instruction => instruction_badge(state),
        SectionId::Presets => presets_badge(state),
        SectionId::Guard => guard_badge(state),
        SectionId::Move => move_badge(state),
        SectionId::Sequence => sequence_badge(state),
        SectionId::Preview => preview_badge(state),
        SectionId::Proof => proof_badge(state),
        SectionId::History => history_badge(state),
        SectionId::Connections => connections_badge(state),
    }
}

/// The fold state of the assistant panel's sections.
///
/// The folded sections are held by name, so a section that is added
/// later does not change the meaning of the ones already stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoldState {
    folded: Vec<SectionId>,
}

impl Default for FoldState {
    /// The panel's sections start in their default fold state: the
    /// blocks the user works with are open, the rarely used ones are
    /// folded away.
    fn default() -> Self {
        let defaults = FoldDefaults::default();
        Self {
            folded: SectionId::ALL
                .into_iter()
                .filter(|section| !defaults.open(*section))
                .collect(),
        }
    }
}

impl FoldState {
    /// Whether the section is folded.
    pub fn is_folded(&self, section: SectionId) -> bool {
        self.folded.contains(&section)
    }

    /// Fold the section, or unfold it when it was folded.
    pub fn toggle(&mut self, section: SectionId) {
        if let Some(at) = self.folded.iter().position(|s| *s == section) {
            self.folded.remove(at);
        } else {
            self.folded.push(section);
        }
    }

    /// Fold the section.
    pub fn fold(&mut self, section: SectionId) {
        if !self.is_folded(section) {
            self.folded.push(section);
        }
    }

    /// Unfold the section.
    pub fn unfold(&mut self, section: SectionId) {
        if let Some(at) = self.folded.iter().position(|s| *s == section) {
            self.folded.remove(at);
        }
    }

    /// The sections that are folded, in the order they were folded.
    pub fn folded_sections(&self) -> &[SectionId] {
        &self.folded
    }

    /// Fold every section.
    pub fn fold_all(&mut self) {
        for section in SectionId::ALL {
            self.fold(section);
        }
    }

    /// Unfold every section.
    pub fn unfold_all(&mut self) {
        self.folded.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> BadgeState {
        BadgeState {
            selected: 3,
            blocked: 0,
            ready: true,
            preview_count: 2,
            preview_ready: true,
            preview_stale: false,
            needs_clarification: false,
            presets: 5,
            history: 1,
            can_save_proof: true,
            connections_ready: 1,
            connections_total: 2,
            connections_busy: false,
        }
    }

    #[test]
    fn the_fold_state_keeps_every_choice() {
        let mut folds = FoldState::default();
        // The edit check starts folded; unfolding it keeps the choice.
        assert!(folds.is_folded(SectionId::Guard));
        folds.toggle(SectionId::Guard);
        assert!(!folds.is_folded(SectionId::Guard));
        folds.toggle(SectionId::Guard);
        assert!(folds.is_folded(SectionId::Guard));
    }

    #[test]
    fn folding_twice_folds_a_section_only_once() {
        let mut folds = FoldState::default();
        folds.unfold(SectionId::Guard);
        folds.unfold(SectionId::History);
        folds.unfold(SectionId::Connections);
        folds.fold(SectionId::Proof);
        folds.fold(SectionId::Proof);
        assert_eq!(folds.folded_sections(), &[SectionId::Proof]);
        folds.unfold(SectionId::Proof);
        assert!(!folds.folded_sections().contains(&SectionId::Proof));
    }

    #[test]
    fn the_defaults_fold_the_rarely_used_blocks() {
        let folds = FoldState::default();
        assert!(!folds.is_folded(SectionId::Instruction));
        assert!(!folds.is_folded(SectionId::Move));
        assert!(folds.is_folded(SectionId::Guard));
        assert!(folds.is_folded(SectionId::Proof));
        assert!(folds.is_folded(SectionId::Connections));
    }

    #[test]
    fn the_defaults_keep_the_users_choices_of_other_sections() {
        let mut folds = FoldState::default();
        folds.unfold(SectionId::Guard);
        assert!(!folds.is_folded(SectionId::Guard));
    }

    #[test]
    fn folding_every_section_and_unfolding_it_again_works() {
        let mut folds = FoldState::default();
        folds.fold_all();
        for section in SectionId::ALL {
            assert!(folds.is_folded(section), "{section:?} is not folded");
        }
        folds.unfold_all();
        for section in SectionId::ALL {
            assert!(!folds.is_folded(section), "{section:?} is still folded");
        }
    }

    #[test]
    fn the_selection_badge_counts_the_selected_objects() {
        let badge = selection_badge(&state());
        assert_eq!(badge.text, "3");
        assert_eq!(badge.tone, BadgeTone::Good);
    }

    #[test]
    fn the_selection_badge_warns_without_a_selection() {
        let mut state = state();
        state.selected = 0;
        state.ready = false;
        let badge = selection_badge(&state);
        assert_eq!(badge.text, "0");
        assert_eq!(badge.tone, BadgeTone::Warn);
    }

    #[test]
    fn the_guard_badge_counts_the_blocked_objects() {
        let mut state = state();
        state.blocked = 2;
        let badge = guard_badge(&state);
        assert_eq!(badge.text, "2");
        assert_eq!(badge.tone, BadgeTone::Warn);
    }

    #[test]
    fn the_guard_badge_is_good_without_a_blocker() {
        let badge = guard_badge(&state());
        assert_eq!(badge.text, tr("assistant.badge_ok"));
        assert_eq!(badge.tone, BadgeTone::Good);
    }

    #[test]
    fn the_preview_badge_warns_when_the_preview_is_stale() {
        let mut state = state();
        state.preview_stale = true;
        let badge = preview_badge(&state);
        assert_eq!(badge.tone, BadgeTone::Warn);
        assert_ne!(badge.text, "2");
    }

    #[test]
    fn the_preview_badge_counts_the_objects_it_would_move() {
        let badge = preview_badge(&state());
        assert_eq!(badge.text, "2");
        assert_eq!(badge.tone, BadgeTone::Good);
    }

    #[test]
    fn the_connections_badge_shows_the_ready_channels() {
        let badge = connections_badge(&state());
        assert_eq!(badge.text, "1/2");
        assert_eq!(badge.tone, BadgeTone::Warn);
    }

    #[test]
    fn the_connections_badge_is_good_when_every_channel_is_ready() {
        let mut state = state();
        state.connections_ready = 2;
        let badge = connections_badge(&state);
        assert_eq!(badge.text, "2/2");
        assert_eq!(badge.tone, BadgeTone::Good);
    }

    #[test]
    fn the_connections_badge_says_busy_while_a_check_runs() {
        let mut state = state();
        state.connections_busy = true;
        let badge = connections_badge(&state);
        assert_eq!(badge.tone, BadgeTone::Warn);
        assert_ne!(badge.text, "1/2");
    }

    #[test]
    fn the_instruction_badge_warns_when_a_choice_is_needed() {
        let mut state = state();
        state.needs_clarification = true;
        let badge = instruction_badge(&state);
        assert_eq!(badge.tone, BadgeTone::Warn);
    }

    #[test]
    fn every_section_has_a_badge_and_a_title() {
        let state = state();
        for section in SectionId::ALL {
            let badge = badge_for(section, &state);
            assert!(!badge.text.is_empty(), "{section:?} has no badge text");
            assert!(
                !badge.description.is_empty(),
                "{section:?} has no badge description"
            );
            assert!(!section.title().is_empty(), "{section:?} has no title");
        }
    }

    #[test]
    fn a_folded_section_still_shows_its_badge() {
        // The badge is in the title, so a folded section still says how
        // many objects are blocked or how many are selected. That is the
        // point of folding a section: it takes less room, but the
        // state stays in sight.
        let mut state = state();
        state.blocked = 2;
        let mut folds = FoldState::default();
        folds.fold(SectionId::Selection);
        assert!(folds.is_folded(SectionId::Selection), "the section is folded");
        let badge = badge_for(SectionId::Selection, &state);
        assert_eq!(badge.text, "3", "the badge still counts the selection");
        let badge = badge_for(SectionId::Guard, &state);
        assert_eq!(badge.text, "2", "the badge still counts the blockers");
    }

    #[test]
    fn the_badge_of_a_section_follows_the_state_it_reads() {
        let mut state = state();
        state.selected = 7;
        let badge = badge_for(SectionId::Selection, &state);
        assert_eq!(badge.text, "7");
        state.selected = 1;
        let badge = badge_for(SectionId::Selection, &state);
        assert_eq!(badge.text, "1");
    }
}
