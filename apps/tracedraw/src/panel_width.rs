//! Dock panel widths (E56).
//!
//! The rules for how wide a dock panel or the left toolbox may be: the
//! minimum and maximum of each panel, the default a double click on the
//! drag handle goes back to, the width remembered per panel, and a
//! versioned strict export and import that brings the widths back after
//! a restart without letting them exceed the window.
//!
//! The module is pure logic: no interface, no file system, no clock, no
//! environment, no network and no threads, so the browser build gets it
//! unchanged. The host calls [`PanelWidths::set`] while a drag handle
//! moves, [`PanelWidths::reset`] on a double click, [`PanelWidths::fit`]
//! for the widths to draw with in the current window, and
//! [`PanelWidths::export_json`] together with [`PanelWidths::import_json`]
//! when the settings are written and read.
//!
//! Nothing here panics on bad input. A requested width that is not a
//! finite number or is negative is refused with a [`WidthError`], and an
//! import that fails leaves the registry exactly as it was.
//!
//! # The window rule
//!
//! A window of `window_width` points keeps at least
//! [`MIN_CANVAS_WIDTH`] points for the canvas, so the panels together
//! may use at most `window_width - MIN_CANVAS_WIDTH` points (never less
//! than zero). Every panel first gets its own minimum, or less when it
//! asked for less; what is left over is then handed out in the order of
//! [`PanelId::ALL`], each panel taking what it asked for until nothing
//! is left. When the window is too narrow even for the minimum of every
//! panel, the panels take what is left in the order of [`PanelId::ALL`]
//! and the later ones collapse to zero. A window width that is not a
//! finite positive number counts as zero. The rule is deterministic, it
//! never panics, and it never yields a negative or non-finite width.
//!
//! The remembered widths are never changed by the window rule: `set`
//! remembers the width clamped to the panel's own bounds and returns
//! the width that fits the window, and [`PanelWidths::fit`] answers the
//! same question for every panel without touching what is remembered.

// The standalone import/export API is also available to layout tools.
#![allow(dead_code)]

use std::fmt;

use serde_json::{Map, Value};

/// The narrowest any panel may be, in points.
pub const MIN_PANEL_WIDTH: f64 = 48.0;

/// The widest any panel may be, in points.
pub const MAX_PANEL_WIDTH: f64 = 720.0;

/// The default width of the left toolbox, in points.
pub const DEFAULT_TOOLBOX_WIDTH: f64 = 72.0;

/// The width the canvas keeps in a window, in points. The panels
/// together may use what is left of the window above this.
pub const MIN_CANVAS_WIDTH: f64 = 240.0;

/// How many panels [`PanelId::ALL`] holds. An import that names more
/// panels than this is refused.
pub const MAX_PANELS: usize = 9;

/// The longest document [`PanelWidths::import_json`] reads, in bytes.
pub const MAX_EXPORT_BYTES: usize = 4096;

/// The version [`PanelWidths::export_json`] writes and
/// [`PanelWidths::import_json`] requires.
pub const EXPORT_VERSION: u64 = 1;

/// The two fields a version 1 document may carry.
const ALLOWED_FIELDS: [&str; 2] = ["version", "panels"];

/// A dockable panel of the window, or the left toolbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PanelId {
    /// The properties of the selected object.
    Properties,
    /// The layer tree.
    Layers,
    /// The pages of the drawing.
    Pages,
    /// The undo history.
    History,
    /// The colour docker.
    Color,
    /// The assistant panel.
    Assistant,
    /// The AI Generate panel.
    AiGenerate,
    /// The connections panel.
    Connections,
    /// The toolbox on the left.
    Toolbox,
}

impl PanelId {
    /// Every panel, in the order the window rule and the exported
    /// document use.
    pub const ALL: [PanelId; 9] = [
        PanelId::Properties,
        PanelId::Layers,
        PanelId::Pages,
        PanelId::History,
        PanelId::Color,
        PanelId::Assistant,
        PanelId::AiGenerate,
        PanelId::Connections,
        PanelId::Toolbox,
    ];

    /// The panel's stable snake_case name, as stored in a document.
    pub fn id(self) -> &'static str {
        match self {
            PanelId::Properties => "properties",
            PanelId::Layers => "layers",
            PanelId::Pages => "pages",
            PanelId::History => "history",
            PanelId::Color => "color",
            PanelId::Assistant => "assistant",
            PanelId::AiGenerate => "ai_generate",
            PanelId::Connections => "connections",
            PanelId::Toolbox => "toolbox",
        }
    }

    /// The panel named `name`, if it is one of [`PanelId::ALL`]. The
    /// comparison is exact: case and surrounding spaces matter.
    pub fn parse(name: &str) -> Option<PanelId> {
        PanelId::ALL.into_iter().find(|panel| panel.id() == name)
    }

    /// The width a double click goes back to, in points.
    pub fn default_width(self) -> f64 {
        match self {
            PanelId::Properties => 260.0,
            PanelId::Layers => 240.0,
            PanelId::Pages => 220.0,
            PanelId::History => 240.0,
            PanelId::Color => 220.0,
            PanelId::Assistant => 320.0,
            PanelId::AiGenerate => 320.0,
            PanelId::Connections => 260.0,
            PanelId::Toolbox => DEFAULT_TOOLBOX_WIDTH,
        }
    }

    /// The narrowest this panel may be, in points.
    pub fn min_width(self) -> f64 {
        match self {
            PanelId::Properties | PanelId::Layers | PanelId::Connections => 180.0,
            PanelId::Pages | PanelId::History | PanelId::Color => 160.0,
            PanelId::Assistant | PanelId::AiGenerate => 200.0,
            PanelId::Toolbox => MIN_PANEL_WIDTH,
        }
    }

    /// The widest this panel may be, in points.
    pub fn max_width(self) -> f64 {
        match self {
            PanelId::Properties | PanelId::Layers | PanelId::Connections => 480.0,
            PanelId::Pages | PanelId::History | PanelId::Color => 420.0,
            PanelId::Assistant | PanelId::AiGenerate => 560.0,
            PanelId::Toolbox => 240.0,
        }
    }

    /// The panel's own bounds: `(min_width, max_width)`.
    pub fn bounds(self) -> (f64, f64) {
        (self.min_width(), self.max_width())
    }

    /// Only the active page of a column occupies space. Reserve canvas
    /// room without counting all the other (inactive) tabs as open.
    pub fn column_bounds(self, room: f32, natural: f32) -> std::ops::RangeInclusive<f32> {
        let (low, high) = self.bounds();
        // Toolbox captions need their full width even at a larger icon size.
        let floor = if self == Self::Toolbox { natural } else { low as f32 };
        let available = (room - MIN_CANVAS_WIDTH as f32).max(0.0);
        let upper = available.min((high as f32).max(floor));
        floor.min(upper)..=upper
    }

    /// The panel's place in [`PanelId::ALL`].
    fn index(self) -> usize {
        match self {
            PanelId::Properties => 0,
            PanelId::Layers => 1,
            PanelId::Pages => 2,
            PanelId::History => 3,
            PanelId::Color => 4,
            PanelId::Assistant => 5,
            PanelId::AiGenerate => 6,
            PanelId::Connections => 7,
            PanelId::Toolbox => 8,
        }
    }
}

/// Why a width was refused or a document could not be read. The
/// messages are fixed English sentences: no input is echoed back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WidthError {
    /// The width is NaN or an infinity.
    NotFinite,
    /// The width is below zero.
    NegativeWidth,
    /// The document is longer than [`MAX_EXPORT_BYTES`].
    DocumentTooLarge,
    /// The document is not valid JSON.
    InvalidJson,
    /// The document is valid JSON, but not an object.
    NotObject,
    /// A required field is absent.
    MissingField,
    /// A field has the wrong JSON type.
    WrongType,
    /// The document has a field this version does not define.
    UnknownField,
    /// The document's version is not [`EXPORT_VERSION`].
    UnsupportedVersion,
    /// The document names more panels than [`MAX_PANELS`].
    TooManyPanels,
    /// The document names a panel that does not exist.
    UnknownPanel,
    /// A stored width lies outside the panel's own bounds.
    ValueOutOfRange,
}

impl WidthError {
    /// Every error, for a table of the codes.
    pub const ALL: [WidthError; 12] = [
        WidthError::NotFinite,
        WidthError::NegativeWidth,
        WidthError::DocumentTooLarge,
        WidthError::InvalidJson,
        WidthError::NotObject,
        WidthError::MissingField,
        WidthError::WrongType,
        WidthError::UnknownField,
        WidthError::UnsupportedVersion,
        WidthError::TooManyPanels,
        WidthError::UnknownPanel,
        WidthError::ValueOutOfRange,
    ];

    /// A stable snake_case code for logs and tests.
    pub fn code(self) -> &'static str {
        match self {
            WidthError::NotFinite => "not_finite",
            WidthError::NegativeWidth => "negative_width",
            WidthError::DocumentTooLarge => "document_too_large",
            WidthError::InvalidJson => "invalid_json",
            WidthError::NotObject => "not_object",
            WidthError::MissingField => "missing_field",
            WidthError::WrongType => "wrong_type",
            WidthError::UnknownField => "unknown_field",
            WidthError::UnsupportedVersion => "unsupported_version",
            WidthError::TooManyPanels => "too_many_panels",
            WidthError::UnknownPanel => "unknown_panel",
            WidthError::ValueOutOfRange => "value_out_of_range",
        }
    }
}

impl fmt::Display for WidthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WidthError::NotFinite => write!(f, "the panel width is not a finite number"),
            WidthError::NegativeWidth => write!(f, "the panel width is below zero"),
            WidthError::DocumentTooLarge => write!(f, "the stored panel widths are too long"),
            WidthError::InvalidJson => write!(f, "the stored panel widths are not valid JSON"),
            WidthError::NotObject => {
                write!(f, "the stored panel widths are not a JSON object")
            }
            WidthError::MissingField => {
                write!(f, "the stored panel widths miss a required field")
            }
            WidthError::WrongType => {
                write!(f, "a field of the stored panel widths has the wrong type")
            }
            WidthError::UnknownField => {
                write!(f, "the stored panel widths have an unknown field")
            }
            WidthError::UnsupportedVersion => {
                write!(f, "the stored panel widths have an unsupported version")
            }
            WidthError::TooManyPanels => {
                write!(f, "the stored panel widths name too many panels")
            }
            WidthError::UnknownPanel => {
                write!(f, "the stored panel widths name an unknown panel")
            }
            WidthError::ValueOutOfRange => {
                write!(f, "a stored panel width lies outside its bounds")
            }
        }
    }
}

impl std::error::Error for WidthError {}

/// Keep `value` inside `low..=high`. A value that is not finite falls
/// back to `low`, so the result is always a finite number inside the
/// bounds.
fn clamp_value(value: f64, low: f64, high: f64) -> f64 {
    if !value.is_finite() || value < low {
        low
    } else if value > high {
        high
    } else {
        value
    }
}

/// Round a width to whole points. A negative zero becomes a plain
/// zero, so a stored width is always written the same way.
fn round_points(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    let rounded = value.round();
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

/// The whole number of points a stored width is written with.
fn points_text(value: f64) -> String {
    let whole = round_points(value) as i64;
    whole.to_string()
}

/// The window width the rule works with: zero for anything that is not
/// a finite positive number.
fn sane_window(window_width: f64) -> f64 {
    if window_width.is_finite() && window_width > 0.0 {
        window_width
    } else {
        0.0
    }
}

/// Read one slot of a width table.
fn slot_of(widths: &[f64; MAX_PANELS], panel: PanelId) -> f64 {
    widths.get(panel.index()).copied().unwrap_or(0.0)
}

/// Write one slot of a width table.
fn slot_set(widths: &mut [f64; MAX_PANELS], panel: PanelId, value: f64) {
    if let Some(slot) = widths.get_mut(panel.index()) {
        *slot = value;
    }
}

/// The width of every panel in one window, as [`PanelWidths::fit`]
/// answers it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelFit {
    /// The width of every panel, in the order of [`PanelId::ALL`].
    widths: [f64; MAX_PANELS],
    /// The window the widths were worked out for, sanitised.
    window: f64,
}

impl PanelFit {
    /// The width of `panel` in this window, in points.
    pub fn width(&self, panel: PanelId) -> f64 {
        slot_of(&self.widths, panel)
    }

    /// Every width, in the order of [`PanelId::ALL`].
    pub fn widths(&self) -> [f64; MAX_PANELS] {
        self.widths
    }

    /// What the panels take together, in points.
    pub fn total(&self) -> f64 {
        self.widths.iter().sum()
    }

    /// What the canvas keeps, in points; never below zero.
    pub fn canvas(&self) -> f64 {
        (self.window - self.total()).max(0.0)
    }

    /// The window the widths were worked out for, in points.
    pub fn window(&self) -> f64 {
        self.window
    }
}

/// The widths remembered for the panels of one window.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PanelWidths {
    /// The remembered width of every panel, in the order of
    /// [`PanelId::ALL`]; `None` where the panel is at its default.
    overrides: [Option<f64>; MAX_PANELS],
}

impl PanelWidths {
    /// A registry with every panel at its default width.
    pub fn new() -> PanelWidths {
        PanelWidths {
            overrides: [None; MAX_PANELS],
        }
    }

    /// The width remembered for `panel`, in points: what the user last
    /// asked for, clamped to the panel's own bounds, or the default.
    /// The window plays no part here; use [`PanelWidths::fit`] for the
    /// width to draw with.
    pub fn width(&self, panel: PanelId) -> f64 {
        self.remembered_or_default(panel)
    }

    /// The remembered width of `panel`, if it differs from the default.
    pub fn remembered(&self, panel: PanelId) -> Option<f64> {
        self.overrides.get(panel.index()).copied().flatten()
    }

    /// Whether `panel` is at its default width, that is, whether no
    /// width is remembered for it.
    pub fn is_default(&self, panel: PanelId) -> bool {
        self.remembered(panel).is_none()
    }

    /// How many panels have a remembered width.
    pub fn len(&self) -> usize {
        self.overrides.iter().filter(|slot| slot.is_some()).count()
    }

    /// Whether no panel has a remembered width.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Ask for `requested` points for `panel`, as a drag of the panel's
    /// handle does. The width is refused when it is NaN, an infinity or
    /// below zero; otherwise it is clamped to the panel's own bounds,
    /// rounded to whole points and remembered. A width equal to the
    /// default is not remembered, so the panel counts as default again.
    /// The width returned is the one that fits `window_width` (see the
    /// module documentation); what is remembered does not depend on the
    /// window.
    pub fn set(
        &mut self,
        panel: PanelId,
        requested: f64,
        window_width: f64,
    ) -> Result<f64, WidthError> {
        if !requested.is_finite() {
            return Err(WidthError::NotFinite);
        }
        if requested < 0.0 {
            return Err(WidthError::NegativeWidth);
        }
        let (low, high) = panel.bounds();
        let stored = round_points(clamp_value(requested, low, high));
        self.store(panel, stored);
        Ok(self.fit(window_width).width(panel))
    }

    /// The double click on the handle of `panel`: the panel goes back
    /// to its default width, nothing is remembered for it any more, and
    /// the width that fits `window_width` is returned.
    pub fn reset(&mut self, panel: PanelId, window_width: f64) -> f64 {
        if let Some(slot) = self.overrides.get_mut(panel.index()) {
            *slot = None;
        }
        self.fit(window_width).width(panel)
    }

    /// Every panel back to its default width. The widths that fit
    /// `window_width` are returned.
    pub fn reset_all(&mut self, window_width: f64) -> PanelFit {
        for slot in self.overrides.iter_mut() {
            *slot = None;
        }
        self.fit(window_width)
    }

    /// The width of every panel in a window of `window_width` points,
    /// worked out from what is remembered without changing it.
    pub fn fit(&self, window_width: f64) -> PanelFit {
        PanelFit {
            widths: self.fitted_widths(window_width),
            window: sane_window(window_width),
        }
    }

    /// The versioned document of the remembered widths, one entry for
    /// every panel in the order of [`PanelId::ALL`], each rounded to
    /// whole points.
    pub fn export_json(&self) -> String {
        let mut text = String::new();
        text.push_str("{\"version\":");
        text.push_str(&EXPORT_VERSION.to_string());
        text.push_str(",\"panels\":{");
        let mut first = true;
        for panel in PanelId::ALL {
            if !first {
                text.push(',');
            }
            first = false;
            text.push('"');
            text.push_str(panel.id());
            text.push_str("\":");
            text.push_str(&points_text(self.remembered_or_default(panel)));
        }
        text.push_str("}}");
        text
    }

    /// Read a document written by [`PanelWidths::export_json`] and
    /// replace every remembered width with it. The document is refused
    /// unless it is at most [`MAX_EXPORT_BYTES`] long, is a JSON object
    /// with no field beyond `version` and `panels`, carries version
    /// [`EXPORT_VERSION`], and names at most [`MAX_PANELS`] known panels
    /// with finite numbers inside the bounds of each. A panel the
    /// document leaves out goes back to its default. A refused document
    /// leaves the registry exactly as it was.
    pub fn import_json(&mut self, text: &str) -> Result<(), WidthError> {
        if text.len() > MAX_EXPORT_BYTES {
            return Err(WidthError::DocumentTooLarge);
        }
        let value: Value = serde_json::from_str(text).map_err(|_| WidthError::InvalidJson)?;
        let object = value.as_object().ok_or(WidthError::NotObject)?;
        for key in object.keys() {
            if !ALLOWED_FIELDS.contains(&key.as_str()) {
                return Err(WidthError::UnknownField);
            }
        }
        let version = object_field(object, "version")?
            .as_u64()
            .ok_or(WidthError::WrongType)?;
        if version != EXPORT_VERSION {
            return Err(WidthError::UnsupportedVersion);
        }
        let panels = object_field(object, "panels")?
            .as_object()
            .ok_or(WidthError::WrongType)?;
        if panels.len() > MAX_PANELS {
            return Err(WidthError::TooManyPanels);
        }
        // Everything is checked before the first width is replaced.
        let mut staged: Vec<(PanelId, f64)> = Vec::new();
        for (key, entry) in panels {
            let panel = PanelId::parse(key).ok_or(WidthError::UnknownPanel)?;
            let number = entry.as_f64().ok_or(WidthError::WrongType)?;
            if !number.is_finite() {
                return Err(WidthError::NotFinite);
            }
            let (low, high) = panel.bounds();
            if !(low..=high).contains(&number) {
                return Err(WidthError::ValueOutOfRange);
            }
            staged.push((panel, round_points(number)));
        }
        for slot in self.overrides.iter_mut() {
            *slot = None;
        }
        for (panel, width) in staged {
            self.store(panel, width);
        }
        Ok(())
    }

    /// The remembered width of `panel`, kept inside the panel's bounds,
    /// or its default when nothing is remembered.
    fn remembered_or_default(&self, panel: PanelId) -> f64 {
        let (low, high) = panel.bounds();
        match self.remembered(panel) {
            Some(value) => clamp_value(value, low, high),
            None => clamp_value(panel.default_width(), low, high),
        }
    }

    /// Remember `value` for `panel`, unless it is the default width.
    fn store(&mut self, panel: PanelId, value: f64) {
        let kept = if value == panel.default_width() {
            None
        } else {
            Some(value)
        };
        if let Some(slot) = self.overrides.get_mut(panel.index()) {
            *slot = kept;
        }
    }

    /// The window rule of the module documentation, for every panel.
    fn fitted_widths(&self, window_width: f64) -> [f64; MAX_PANELS] {
        let window = sane_window(window_width);
        let budget = (window - MIN_CANVAS_WIDTH).max(0.0);
        let mut widths = [0.0f64; MAX_PANELS];
        let mut base_total = 0.0f64;
        for panel in PanelId::ALL {
            let wanted = self.remembered_or_default(panel);
            let floor = if wanted < panel.min_width() {
                wanted
            } else {
                panel.min_width()
            };
            slot_set(&mut widths, panel, floor);
            base_total += floor;
        }
        if base_total >= budget {
            // The window cannot hold the minimum of every panel: the
            // panels take what is left in the order of PanelId::ALL and
            // the later ones collapse to zero.
            let mut remaining = budget;
            for panel in PanelId::ALL {
                let floor = slot_of(&widths, panel);
                let value = if floor < remaining { floor } else { remaining };
                slot_set(&mut widths, panel, value);
                remaining = (remaining - value).max(0.0);
            }
        } else {
            // Every panel has its minimum; what is left goes to the
            // panels in the order of PanelId::ALL, up to what each one
            // asked for.
            let mut leftover = budget - base_total;
            for panel in PanelId::ALL {
                let floor = slot_of(&widths, panel);
                let wanted = self.remembered_or_default(panel);
                let room = (wanted - floor).max(0.0);
                let extra = if room < leftover { room } else { leftover };
                slot_set(&mut widths, panel, floor + extra);
                leftover -= extra;
            }
        }
        widths
    }
}

/// A required field of the stored document.
fn object_field<'a>(
    object: &'a Map<String, Value>,
    field: &'static str,
) -> Result<&'a Value, WidthError> {
    object.get(field).ok_or(WidthError::MissingField)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window wide enough for every panel at its default width.
    const ROOMY: f64 = 8000.0;

    #[test]
    fn a_visible_column_keeps_the_canvas_and_honors_tool_captions() {
        for id in PanelId::ALL {
            for room in [140.0, 420.0, 640.0, 1400.0] {
                let bounds = id.column_bounds(room, 74.0);
                assert!(bounds.start() <= bounds.end());
                assert!(*bounds.end() <= (room - MIN_CANVAS_WIDTH as f32).max(0.0));
                assert!(*bounds.end() <= id.max_width() as f32);
            }
        }
        assert_eq!(PanelId::Toolbox.column_bounds(700.0, 76.0), 76.0..=240.0);
    }

    #[test]
    fn the_panel_table_is_consistent() {
        assert_eq!(PanelId::ALL.len(), MAX_PANELS);
        assert_eq!(WidthError::ALL.len(), 12);
        let mut seen: Vec<&str> = Vec::new();
        for (position, panel) in PanelId::ALL.into_iter().enumerate() {
            assert_eq!(panel.index(), position);
            assert!(!seen.contains(&panel.id()));
            seen.push(panel.id());
            assert_eq!(PanelId::parse(panel.id()), Some(panel));
            let (low, high) = panel.bounds();
            assert!(low >= MIN_PANEL_WIDTH);
            assert!(high <= MAX_PANEL_WIDTH);
            assert!(low <= panel.default_width());
            assert!(panel.default_width() <= high);
            assert_eq!(panel.default_width(), panel.default_width().round());
        }
        assert_eq!(PanelId::Toolbox.default_width(), DEFAULT_TOOLBOX_WIDTH);
    }

    #[test]
    fn a_new_registry_holds_the_defaults_and_no_overrides() {
        let widths = PanelWidths::new();
        assert!(widths.is_empty());
        assert_eq!(widths.len(), 0);
        for panel in PanelId::ALL {
            assert_eq!(widths.width(panel), panel.default_width());
            assert!(widths.is_default(panel));
            assert_eq!(widths.remembered(panel), None);
        }
        assert_eq!(PanelWidths::default(), widths);
    }

    #[test]
    fn a_request_below_the_minimum_lands_on_the_minimum() {
        let mut widths = PanelWidths::new();
        let applied = widths.set(PanelId::Properties, 10.0, ROOMY);
        assert_eq!(applied, Ok(PanelId::Properties.min_width()));
        assert_eq!(widths.width(PanelId::Properties), 180.0);
        assert!(!widths.is_default(PanelId::Properties));
        // The toolbox has its own, narrower bounds.
        assert_eq!(
            widths.set(PanelId::Toolbox, 1.0, ROOMY),
            Ok(PanelId::Toolbox.min_width())
        );
    }

    #[test]
    fn a_request_above_the_maximum_lands_on_the_maximum() {
        let mut widths = PanelWidths::new();
        let applied = widths.set(PanelId::Properties, 5000.0, ROOMY);
        assert_eq!(applied, Ok(PanelId::Properties.max_width()));
        assert_eq!(widths.width(PanelId::Properties), 480.0);
        assert_eq!(
            widths.set(PanelId::Toolbox, 5000.0, ROOMY),
            Ok(PanelId::Toolbox.max_width())
        );
    }

    #[test]
    fn a_narrow_window_shrinks_the_panels_and_keeps_the_canvas() {
        let mut widths = PanelWidths::new();
        let window = 600.0;
        let applied = widths.set(PanelId::Properties, 400.0, window).unwrap();
        // The window rule wins for the width in use, not for what is
        // remembered.
        assert!(applied < 400.0);
        assert_eq!(widths.width(PanelId::Properties), 400.0);
        let fit = widths.fit(window);
        assert!(fit.total() <= window - MIN_CANVAS_WIDTH + 1e-9);
        assert!(fit.canvas() >= MIN_CANVAS_WIDTH - 1e-9);
        assert_eq!(fit.window(), window);
    }

    #[test]
    fn a_window_too_narrow_for_every_panel_shares_in_all_order() {
        let widths = PanelWidths::new();
        // 900 points leave 660 for the panels, less than the sum of the
        // minimums, so the later panels collapse.
        let fit = widths.fit(900.0);
        assert_eq!(fit.width(PanelId::Properties), 180.0);
        assert_eq!(fit.width(PanelId::Layers), 180.0);
        assert_eq!(fit.width(PanelId::Pages), 160.0);
        assert_eq!(fit.width(PanelId::History), 140.0);
        assert_eq!(fit.width(PanelId::Color), 0.0);
        assert_eq!(fit.width(PanelId::Toolbox), 0.0);
        assert!((fit.total() - 660.0).abs() < 1e-9);
        assert!((fit.canvas() - MIN_CANVAS_WIDTH).abs() < 1e-9);
        // The same window always gives the same answer.
        assert_eq!(fit, widths.fit(900.0));
    }

    #[test]
    fn a_wide_window_hands_the_leftover_out_in_all_order() {
        let widths = PanelWidths::new();
        let fit = widths.fit(2000.0);
        assert_eq!(fit.width(PanelId::Properties), 260.0);
        assert_eq!(fit.width(PanelId::Layers), 240.0);
        assert_eq!(fit.width(PanelId::Pages), 220.0);
        assert_eq!(fit.width(PanelId::History), 240.0);
        // The leftover ran out here: the panel keeps its minimum.
        assert_eq!(fit.width(PanelId::Color), 172.0);
        assert_eq!(fit.width(PanelId::Assistant), 200.0);
        assert_eq!(fit.width(PanelId::Toolbox), 48.0);
        assert!((fit.total() - 1760.0).abs() < 1e-9);
    }

    #[test]
    fn set_refuses_a_nan_an_infinite_and_a_negative_request() {
        let mut widths = PanelWidths::new();
        assert_eq!(
            widths.set(PanelId::Layers, f64::NAN, ROOMY),
            Err(WidthError::NotFinite)
        );
        assert_eq!(
            widths.set(PanelId::Layers, f64::INFINITY, ROOMY),
            Err(WidthError::NotFinite)
        );
        assert_eq!(
            widths.set(PanelId::Layers, f64::NEG_INFINITY, ROOMY),
            Err(WidthError::NotFinite)
        );
        assert_eq!(
            widths.set(PanelId::Layers, -1.0, ROOMY),
            Err(WidthError::NegativeWidth)
        );
        // Nothing was remembered by the refused requests.
        assert!(widths.is_empty());
        assert!(widths.is_default(PanelId::Layers));
    }

    #[test]
    fn a_double_click_reset_goes_back_to_the_default() {
        let mut widths = PanelWidths::new();
        assert!(widths.set(PanelId::Pages, 400.0, ROOMY).is_ok());
        assert!(!widths.is_default(PanelId::Pages));
        assert_eq!(widths.reset(PanelId::Pages, ROOMY), 220.0);
        assert!(widths.is_default(PanelId::Pages));
        assert_eq!(widths.width(PanelId::Pages), PanelId::Pages.default_width());
        assert!(widths.is_empty());
        // A reset in a narrow window is still clamped for the window.
        assert!(widths.set(PanelId::Pages, 400.0, ROOMY).is_ok());
        let narrow = widths.reset(PanelId::Pages, 600.0);
        assert!(narrow.is_finite());
        assert!(narrow <= PanelId::Pages.default_width());
    }

    #[test]
    fn reset_all_clears_every_override() {
        let mut widths = PanelWidths::new();
        for panel in PanelId::ALL {
            assert!(widths.set(panel, panel.max_width(), ROOMY).is_ok());
        }
        assert_eq!(widths.len(), MAX_PANELS);
        let fit = widths.reset_all(ROOMY);
        assert!(widths.is_empty());
        for panel in PanelId::ALL {
            assert!(widths.is_default(panel));
            assert_eq!(widths.width(panel), panel.default_width());
            assert_eq!(fit.width(panel), panel.default_width());
        }
    }

    #[test]
    fn the_override_count_follows_the_remembered_panels() {
        let mut widths = PanelWidths::new();
        assert!(widths.set(PanelId::History, 300.0, ROOMY).is_ok());
        assert!(widths.set(PanelId::Color, 300.0, ROOMY).is_ok());
        assert_eq!(widths.len(), 2);
        assert!(!widths.is_empty());
        assert!(!widths.is_default(PanelId::History));
        assert!(widths.is_default(PanelId::Pages));
        // A width equal to the default is not remembered.
        assert!(widths
            .set(PanelId::Pages, PanelId::Pages.default_width(), ROOMY)
            .is_ok());
        assert!(widths.is_default(PanelId::Pages));
        assert_eq!(widths.len(), 2);
    }

    #[test]
    fn fit_does_not_change_the_remembered_widths() {
        let mut widths = PanelWidths::new();
        assert!(widths.set(PanelId::Assistant, 560.0, ROOMY).is_ok());
        let before = widths.clone();
        let fit = widths.fit(500.0);
        assert_eq!(widths, before);
        assert_eq!(widths.width(PanelId::Assistant), 560.0);
        assert!(fit.width(PanelId::Assistant) < 560.0);
        assert_eq!(fit.widths().len(), MAX_PANELS);
    }

    #[test]
    fn stored_widths_are_whole_points() {
        let mut widths = PanelWidths::new();
        assert!(widths.set(PanelId::Properties, 333.4, ROOMY).is_ok());
        assert_eq!(widths.width(PanelId::Properties), 333.0);
        let text = widths.export_json();
        assert!(text.contains("\"properties\":333"));
        // A fractional stored width comes back rounded, and the second
        // round trip is the same document.
        let mut other = PanelWidths::new();
        assert!(other
            .import_json("{\"version\":1,\"panels\":{\"properties\":333.4}}")
            .is_ok());
        assert_eq!(other.width(PanelId::Properties), 333.0);
        assert_eq!(other.export_json(), text);
    }

    #[test]
    fn export_and_import_round_trip_keeps_the_widths_and_the_defaults() {
        let mut source = PanelWidths::new();
        assert!(source.set(PanelId::Properties, 333.0, ROOMY).is_ok());
        assert!(source.set(PanelId::Toolbox, 96.0, ROOMY).is_ok());
        let text = source.export_json();
        assert!(text.starts_with("{\"version\":1,\"panels\":{"));
        let mut target = PanelWidths::new();
        assert!(target.set(PanelId::History, 300.0, ROOMY).is_ok());
        assert!(target.import_json(&text).is_ok());
        for panel in PanelId::ALL {
            assert_eq!(target.width(panel), source.width(panel));
            assert_eq!(target.is_default(panel), source.is_default(panel));
        }
        assert_eq!(target.len(), source.len());
        assert_eq!(target.export_json(), text);
    }

    #[test]
    fn an_import_of_a_subset_keeps_the_other_panels_at_their_defaults() {
        let mut widths = PanelWidths::new();
        assert!(widths.set(PanelId::Pages, 400.0, ROOMY).is_ok());
        assert!(widths
            .import_json("{\"version\":1,\"panels\":{\"layers\":300}}")
            .is_ok());
        assert_eq!(widths.width(PanelId::Layers), 300.0);
        assert!(widths.is_default(PanelId::Pages));
        assert_eq!(widths.len(), 1);
    }

    #[test]
    fn a_strict_import_refusal_leaves_the_registry_untouched() {
        let mut widths = PanelWidths::new();
        assert!(widths.set(PanelId::Layers, 300.0, ROOMY).is_ok());
        let before = widths.clone();
        let oversized = format!(
            "{{\"version\":1,\"panels\":{{\"layers\":300}},\"pad\":\"{}\"}}",
            "x".repeat(MAX_EXPORT_BYTES)
        );
        assert!(oversized.len() > MAX_EXPORT_BYTES);
        let refused = [
            "{\"version\":1,\"panels\":{},\"extra\":1}",
            "{\"version\":2,\"panels\":{}}",
            "{\"version\":1,\"panels\":{\"nope\":240}}",
            "{\"version\":1,\"panels\":{\"layers\":5000}}",
            "{\"version\":1,\"panels\":{\"layers\":10}}",
            "{\"version\":1,\"panels\":{\"layers\":\"240\"}}",
            "{\"version\":1,\"panels\":{\"layers\":null}}",
            "{\"version\":1,\"panels\":{\"layers\":1e999}}",
            "{\"version\":1,\"panels\":{\"layers\":NaN}}",
            "{\"version\":1}",
            "{\"version\":\"1\",\"panels\":{}}",
            "{\"version\":1,\"panels\":[]}",
            "not json",
            "[1,2]",
            "",
            oversized.as_str(),
        ];
        for text in refused {
            let outcome = widths.import_json(text);
            assert!(outcome.is_err(), "accepted {text}");
            assert_eq!(widths, before);
        }
        // Each refusal has its own reason.
        assert_eq!(
            widths.import_json("{\"version\":1,\"panels\":{},\"extra\":1}"),
            Err(WidthError::UnknownField)
        );
        assert_eq!(
            widths.import_json("{\"version\":2,\"panels\":{}}"),
            Err(WidthError::UnsupportedVersion)
        );
        assert_eq!(
            widths.import_json("{\"version\":1,\"panels\":{\"nope\":240}}"),
            Err(WidthError::UnknownPanel)
        );
        assert_eq!(
            widths.import_json("{\"version\":1,\"panels\":{\"layers\":5000}}"),
            Err(WidthError::ValueOutOfRange)
        );
        assert_eq!(
            widths.import_json("{\"version\":1,\"panels\":{\"layers\":\"240\"}}"),
            Err(WidthError::WrongType)
        );
        assert_eq!(
            widths.import_json("{\"version\":1}"),
            Err(WidthError::MissingField)
        );
        assert_eq!(widths.import_json("not json"), Err(WidthError::InvalidJson));
        assert_eq!(widths.import_json("[1,2]"), Err(WidthError::NotObject));
        assert_eq!(
            widths.import_json(oversized.as_str()),
            Err(WidthError::DocumentTooLarge)
        );
        assert_eq!(widths, before);
    }

    #[test]
    fn unknown_panel_ids_do_not_parse() {
        for name in ["", "Properties", "properties ", " properties", "nope", "tool_box"] {
            assert_eq!(PanelId::parse(name), None);
        }
        for panel in PanelId::ALL {
            assert_eq!(PanelId::parse(panel.id()), Some(panel));
        }
    }

    #[test]
    fn the_error_codes_are_unique_and_the_messages_are_english() {
        let mut codes: Vec<&str> = Vec::new();
        for error in WidthError::ALL {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(code
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch == '_'));
            assert!(!codes.contains(&code));
            codes.push(code);
            let text = error.to_string();
            assert!(!text.is_empty());
            assert!(text.is_ascii());
            let as_error: &dyn std::error::Error = &error;
            assert!(!as_error.to_string().is_empty());
        }
        assert_eq!(codes.len(), WidthError::ALL.len());
    }

    #[test]
    fn extreme_window_widths_never_panic_and_stay_finite() {
        let mut widths = PanelWidths::new();
        assert!(widths.set(PanelId::Color, 200.0, ROOMY).is_ok());
        let windows = [
            0.0,
            -1.0,
            -1e9,
            1.0,
            240.0,
            1e300,
            f64::MAX,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
        ];
        for window in windows {
            let fit = widths.fit(window);
            for panel in PanelId::ALL {
                let value = fit.width(panel);
                assert!(value.is_finite());
                assert!(value >= 0.0);
                assert!(value <= MAX_PANEL_WIDTH);
            }
            assert!(fit.total().is_finite());
            assert!(fit.canvas().is_finite());
            assert!(fit.canvas() >= 0.0);
            let applied = widths.set(PanelId::Color, 260.0, window).unwrap();
            assert!(applied.is_finite());
            assert!(applied >= 0.0);
            let back = widths.reset(PanelId::Color, window);
            assert!(back.is_finite());
            assert!(back >= 0.0);
            let all = widths.reset_all(window);
            assert!(all.total().is_finite());
        }
    }
}
