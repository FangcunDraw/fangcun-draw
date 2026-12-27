//! Local session summaries. The persisted format cannot represent a prompt,
//! a document name, a provider setting, a script or a preview target.
use super::history_drawer::{
    DeleteToken, HistoryDrawer, SessionRow, MAX_SESSIONS, MAX_TITLE_CHARS,
};
use super::intent::Intent;
use super::movement::MoveDirection;
use super::panel_input::{self, SubmitOutcome};
use crate::app::App;
use crate::i18n::tr;
use serde::{Deserialize, Serialize};

const MAX_TURNS: usize = 32;

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Summary {
    Up,
    Down,
    Left,
    Right,
    Font,
    Sequence,
    Clarification,
    Cancelled,
    Failed,
}

impl Summary {
    pub(crate) fn label(self) -> String {
        let direction = match self {
            Self::Up => MoveDirection::Up,
            Self::Down => MoveDirection::Down,
            Self::Left => MoveDirection::Left,
            Self::Right => MoveDirection::Right,
            Self::Font => return tr("assistant.font_choice"),
            Self::Sequence => return tr("assistant.history_plan"),
            Self::Clarification => return tr("assistant.clarify"),
            Self::Cancelled => return tr("assistant.history_no_change"),
            Self::Failed => return tr("sessions.failed"),
        };
        // Chinese direction labels already include the verb.
        let label = tr(direction.name_key());
        if crate::i18n::language().starts_with("zh") {
            label
        } else {
            format!("{} {label}", tr("assistant.move_apply"))
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct Session {
    pub id: u64,
    pub updated_ms: u64,
    pub pinned: bool,
    pub turns: Vec<Summary>,
}

impl Session {
    pub(crate) fn title(&self) -> String {
        self.turns
            .iter()
            .map(|s| s.label())
            .collect::<Vec<_>>()
            .join(" · ")
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_TITLE_CHARS)
            .collect()
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub(crate) struct Store {
    pub paused: bool,
    pub entries: Vec<Session>,
}

// A damaged entry must not discard the other sessions or the user's settings.
impl<'de> Deserialize<'de> for Store {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = serde_json::Value::deserialize(d)?;
        let mut store = Store::default();
        store.paused = raw
            .get("paused")
            .and_then(|v| v.as_bool())
            .unwrap_or_default();
        if let Some(entries) = raw.get("entries").and_then(|v| v.as_array()) {
            for value in entries {
                if store.entries.len() >= MAX_SESSIONS {
                    break;
                }
                let Ok(row) = serde_json::from_value::<Session>(value.clone()) else {
                    continue;
                };
                if !row.turns.is_empty()
                    && row.turns.len() <= MAX_TURNS
                    && i64::try_from(row.updated_ms)
                        .ok()
                        .and_then(|v| jiff::Timestamp::from_millisecond(v).ok())
                        .is_some()
                    && !store.entries.iter().any(|r| r.id == row.id)
                {
                    store.entries.push(row);
                }
            }
        }
        Ok(store)
    }
}

impl Store {
    pub(crate) fn is_default(&self) -> bool {
        !self.paused && self.entries.is_empty()
    }

    pub(crate) fn model(&self) -> HistoryDrawer {
        let mut model = HistoryDrawer::new();
        for item in &self.entries {
            if let Ok(row) = SessionRow::new(
                &item.id.to_string(),
                &item.title(),
                item.updated_ms,
                item.pinned,
                item.turns.len() as u32,
            ) {
                let _ = model.add(row);
            }
        }
        model
    }

    fn record(&mut self, active: Option<u64>, kind: Summary, now: u64) -> Option<u64> {
        if let Some(item) = self
            .entries
            .iter_mut()
            .find(|item| Some(item.id) == active && item.turns.len() < MAX_TURNS)
        {
            item.updated_ms = now;
            item.turns.push(kind);
            return Some(item.id);
        }
        // Never silently evict an older session, even at capacity.
        if self.entries.len() >= MAX_SESSIONS {
            return None;
        }
        let last = self.entries.iter().map(|e| e.id).max().unwrap_or_default();
        let id = now.max(last.checked_add(1)?);
        self.entries.push(Session {
            id,
            updated_ms: now,
            pinned: false,
            turns: vec![kind],
        });
        Some(id)
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Pending {
    Delete(HistoryDrawer, DeleteToken),
    Pin(u64, bool),
    Clear,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct State {
    pub open: bool,
    pub query: String,
    pub expanded: Option<u64>,
    pub pending: Option<Pending>,
    // Live drawing identity only. A new drawing cannot continue an old thread.
    active: Option<(u64, u64)>,
    // Only this turn's classification, before a pending preview is merged.
    turn: Option<(bool, Summary)>,
}

impl State {
    pub(super) fn parsed(&mut self, follow: bool, intents: &[Intent]) {
        let summary = match intents {
            [Intent::Move { direction, distance_mm }] => match (*direction, *distance_mm < 0.0) {
                (MoveDirection::Up, false) | (MoveDirection::Down, true) => Summary::Up,
                (MoveDirection::Down, false) | (MoveDirection::Up, true) => Summary::Down,
                (MoveDirection::Left, false) | (MoveDirection::Right, true) => Summary::Left,
                (MoveDirection::Right, false) | (MoveDirection::Left, true) => Summary::Right,
            },
            [Intent::ScaleFont { .. }] => Summary::Font,
            _ => Summary::Sequence,
        };
        self.turn = Some((follow, summary));
    }

    pub(crate) fn pause(&mut self) {
        self.active = None;
    }

    pub(crate) fn cancel(&mut self) {
        if let Some(Pending::Delete(mut model, token)) = self.pending.take() {
            let _ = model.cancel_delete(&token);
        }
    }

    pub(crate) fn confirm(&mut self, store: &mut Store) {
        match self.pending.take() {
            Some(Pending::Delete(mut model, token)) => {
                if let Ok(row) = model.confirm_delete(&token) {
                    store.entries.retain(|s| s.id.to_string() != row.id);
                    self.expanded = None;
                }
            }
            Some(Pending::Pin(id, pin)) => {
                if let Some(item) = store.entries.iter_mut().find(|e| e.id == id) {
                    item.pinned = pin;
                }
            }
            Some(Pending::Clear) => {
                store.entries.clear();
                self.expanded = None;
                self.active = None;
                self.query.clear();
            }
            None => {}
        }
    }
}

/// One normal instruction starts a session. A valid follow-up stays with
/// that session. Only operation types survive; opening history is read-only.
pub(crate) fn submit(app: &mut App) -> SubmitOutcome {
    let result = panel_input::submit(app);
    let turn = app.assistant_panel.sessions.turn.take();
    if app.settings.assistant_sessions.paused || result == SubmitOutcome::Empty {
        return result;
    }
    let (follow, kind) = match result {
        SubmitOutcome::NeedsClarification => (false, Summary::Clarification),
        SubmitOutcome::Previewed { steps: 0, .. } => (true, Summary::Cancelled),
        SubmitOutcome::Previewed { .. } => turn.unwrap_or((false, Summary::Sequence)),
        _ => (false, Summary::Failed),
    };
    let instance = app.engine.instance();
    let state = &mut app.assistant_panel.sessions;
    state.cancel();
    let active = state
        .active
        .filter(|(current, _)| *current == instance && follow)
        .map(|(_, id)| id);
    let now = u64::try_from(jiff::Timestamp::now().as_millisecond()).unwrap_or_default();
    let id = app.settings.assistant_sessions.record(active, kind, now);
    // Failed and ambiguous instructions get their own summaries, but the
    // previous valid batch remains the one the user can still continue.
    if let SubmitOutcome::Previewed { steps, .. } = result {
        state.active = id.filter(|_| steps != 0).map(|id| (instance, id));
    }
    if id.is_some() {
        app.settings.save();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follow_up_keeps_the_valid_session_and_its_own_direction() {
        let mut app = App::headless();
        app.add_page_frame();
        app.assistant_panel.input = "上移 3 毫米".into();
        assert!(matches!(submit(&mut app), SubmitOutcome::Previewed { .. }));
        app.assistant_panel.input = "fictional private note".into();
        assert!(matches!(submit(&mut app), SubmitOutcome::Unparsed(_)));
        app.assistant_panel.input = "再往下 2 毫米".into();
        assert_eq!(submit(&mut app), SubmitOutcome::Previewed { steps: 1, merged: true });
        let rows = &app.settings.assistant_sessions.entries;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].turns, [Summary::Up, Summary::Down]);
        assert_eq!(rows[1].turns, [Summary::Failed]);
        let merged = app.assistant_sequence.as_ref().expect("net preview");
        assert_eq!(merged.steps[0].intent, Intent::Move {
            direction: MoveDirection::Up, distance_mm: 1.0,
        });

        app.assistant_panel.input = "放大".into();
        assert_eq!(submit(&mut app), SubmitOutcome::NeedsClarification);
        app.assistant_panel.input = "再往上 -1 毫米".into();
        assert_eq!(submit(&mut app), SubmitOutcome::Previewed { steps: 0, merged: true });
        let rows = &app.settings.assistant_sessions.entries;
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].turns, [Summary::Up, Summary::Down, Summary::Cancelled]);
        assert_eq!(rows[2].turns, [Summary::Clarification]);
        assert_eq!(app.assistant_panel.sessions.active, None);
    }
}
