//! The panel design tokens (E51).
//!
//! Panels share one small set of design tokens: spacing, corner radius,
//! border width, font size and colour roles. This module is the pure logic
//! behind that set. It keeps the
//! canonical values in bounded tables, validates every value against public
//! minimum and maximum bounds, looks values up by role and persists the whole
//! set as versioned, strictly checked text.
//!
//! What it offers:
//! - Five role enums, each with a stable snake_case [`SpacingRole::id`] and an
//!   [`SpacingRole::ALL`] slice: [`SpacingRole`], [`RadiusRole`],
//!   [`BorderRole`], [`FontRole`] and [`ColourRole`]. A role id can be parsed
//!   back with the matching `from_id` for a clean round trip.
//! - [`DesignTokens`]: the canonical tables plus optional bounded overrides.
//!   Every canonical value is finite, positive and within its public bounds
//!   ([`SPACING_MIN`] and friends). The only way to change a value is a
//!   bounded setter, so an out-of-bounds value is refused instead of stored.
//!   Look values up with [`DesignTokens::spacing`],
//!   [`DesignTokens::radius`], [`DesignTokens::border`],
//!   [`DesignTokens::font_size`] and [`DesignTokens::colour`].
//! - [`DesignTokens::validate`]: a defensive pass that checks every value
//!   again and returns a typed [`TokenError`] for a non-finite or
//!   out-of-range value.
//! - [`DesignTokens::export_text`] and [`DesignTokens::import_text`]: a small
//!   versioned text form. The import is strict (unknown groups and roles,
//!   wrong types, a wrong version, out-of-range values, duplicates and
//!   missing roles are all refused) and leaves the tokens untouched when it
//!   fails.
//! - [`TokenError`]: a typed error, each variant with a unique stable
//!   snake_case [`TokenError::code`], an English [`Display`](std::fmt::Display)
//!   and [`std::error::Error`].
//!
//! The module does no file, network, clock, environment, process or thread
//! access and is safe for the browser build. It holds no user interface and no
//! language pack. See ui/panel_style.rs for the presentation layer.

use std::collections::BTreeSet;
use std::fmt;

/// Three steps shared by the radius and icon spacing preferences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlLevel {
    Small,
    Large,
    #[default]
    #[serde(other)]
    Medium,
}

/// Stored separately from the effective values so contrast mode is reversible.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ControlGeometry {
    pub corners: ControlLevel,
    pub spacing: ControlLevel,
}

impl ControlGeometry {
    pub fn effective(self, high_contrast: bool) -> Self {
        if high_contrast {
            Self::default()
        } else {
            self
        }
    }

    pub fn radius(self) -> f32 {
        RadiusTable::canonical().get(match self.corners {
            ControlLevel::Small => RadiusRole::Sm,
            ControlLevel::Medium => RadiusRole::Md,
            ControlLevel::Large => RadiusRole::Lg,
        })
    }

    /// Keep the icon on whole pixels and leave at least two points per side.
    pub fn button(self, side: f32) -> f32 {
        match self.spacing {
            ControlLevel::Small => side - 2.0,
            ControlLevel::Medium => side,
            ControlLevel::Large => side + 4.0,
        }
    }
}

/// The smallest spacing value a panel may use, in interface points. Kept above
/// zero so a spacing token always separates two things.
pub const SPACING_MIN: f32 = 1.0;

/// The largest spacing value a panel may use, in interface points.
pub const SPACING_MAX: f32 = 96.0;

/// The smallest corner radius a panel may use, in interface points.
pub const RADIUS_MIN: f32 = 1.0;

/// The largest corner radius a panel may use, in interface points.
pub const RADIUS_MAX: f32 = 64.0;

/// The smallest border width a panel may use, in interface points.
pub const BORDER_MIN: f32 = 0.5;

/// The largest border width a panel may use, in interface points.
pub const BORDER_MAX: f32 = 8.0;

/// The smallest font size a panel may use, in points.
pub const FONT_MIN: f32 = 6.0;

/// The largest font size a panel may use, in points.
pub const FONT_MAX: f32 = 72.0;

/// The smallest colour value, `0x000000`.
pub const COLOUR_MIN: u32 = 0x000000;

/// The largest colour value, `0xFFFFFF`. Colours are plain `0xRRGGBB`, so the
/// high byte stays zero and no alpha channel is stored.
pub const COLOUR_MAX: u32 = 0xFFFFFF;

/// The most bytes an exported token text may have. The import refuses a text
/// longer than this so a hostile or truncated file cannot grow without bound.
pub const MAX_EXPORT_BYTES: usize = 4096;

/// The kind word at the start of the text form.
const HEADER_KIND: &str = "tdraw-design-tokens";

/// The version word this module writes and accepts.
const VERSION_TOKEN: &str = "1";

/// The whole header line the export writes first.
const HEADER_LINE: &str = "tdraw-design-tokens 1";

/// The number of roles across all five tables (5 + 4 + 4 + 4 + 7). An import
/// must supply exactly this many roles.
const TOTAL_ROLES: usize = 24;

/// The spacing scale roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpacingRole {
    /// The tightest spacing.
    Xs,
    /// A small spacing.
    Sm,
    /// The default spacing.
    Md,
    /// A large spacing.
    Lg,
    /// The widest spacing.
    Xl,
}

impl SpacingRole {
    /// Every spacing role, in scale order.
    pub const ALL: [SpacingRole; 5] = [
        SpacingRole::Xs,
        SpacingRole::Sm,
        SpacingRole::Md,
        SpacingRole::Lg,
        SpacingRole::Xl,
    ];

    /// A stable snake_case id for the role.
    pub fn id(self) -> &'static str {
        match self {
            SpacingRole::Xs => "xs",
            SpacingRole::Sm => "sm",
            SpacingRole::Md => "md",
            SpacingRole::Lg => "lg",
            SpacingRole::Xl => "xl",
        }
    }

    /// Parse a role from its stable id, or `None` when the id is unknown.
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "xs" => Some(SpacingRole::Xs),
            "sm" => Some(SpacingRole::Sm),
            "md" => Some(SpacingRole::Md),
            "lg" => Some(SpacingRole::Lg),
            "xl" => Some(SpacingRole::Xl),
            _ => None,
        }
    }
}

/// The corner radius roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadiusRole {
    /// A small radius.
    Sm,
    /// The default radius.
    Md,
    /// A large radius.
    Lg,
    /// A pill radius for fully rounded ends.
    Pill,
}

impl RadiusRole {
    /// Every radius role, in scale order.
    pub const ALL: [RadiusRole; 4] = [
        RadiusRole::Sm,
        RadiusRole::Md,
        RadiusRole::Lg,
        RadiusRole::Pill,
    ];

    /// A stable snake_case id for the role.
    pub fn id(self) -> &'static str {
        match self {
            RadiusRole::Sm => "sm",
            RadiusRole::Md => "md",
            RadiusRole::Lg => "lg",
            RadiusRole::Pill => "pill",
        }
    }

    /// Parse a role from its stable id, or `None` when the id is unknown.
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "sm" => Some(RadiusRole::Sm),
            "md" => Some(RadiusRole::Md),
            "lg" => Some(RadiusRole::Lg),
            "pill" => Some(RadiusRole::Pill),
            _ => None,
        }
    }
}

/// The border width roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BorderRole {
    /// The thinnest visible border.
    Hairline,
    /// A thin border.
    Thin,
    /// The default border.
    Medium,
    /// A thick border.
    Thick,
}

impl BorderRole {
    /// Every border role, in width order.
    pub const ALL: [BorderRole; 4] = [
        BorderRole::Hairline,
        BorderRole::Thin,
        BorderRole::Medium,
        BorderRole::Thick,
    ];

    /// A stable snake_case id for the role.
    pub fn id(self) -> &'static str {
        match self {
            BorderRole::Hairline => "hairline",
            BorderRole::Thin => "thin",
            BorderRole::Medium => "medium",
            BorderRole::Thick => "thick",
        }
    }

    /// Parse a role from its stable id, or `None` when the id is unknown.
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "hairline" => Some(BorderRole::Hairline),
            "thin" => Some(BorderRole::Thin),
            "medium" => Some(BorderRole::Medium),
            "thick" => Some(BorderRole::Thick),
            _ => None,
        }
    }
}

/// The font size roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontRole {
    /// Small text.
    Caption,
    /// The default body text.
    Body,
    /// A section title.
    Title,
    /// A panel heading.
    Heading,
}

impl FontRole {
    /// Every font role, in size order.
    pub const ALL: [FontRole; 4] = [
        FontRole::Caption,
        FontRole::Body,
        FontRole::Title,
        FontRole::Heading,
    ];

    /// A stable snake_case id for the role.
    pub fn id(self) -> &'static str {
        match self {
            FontRole::Caption => "caption",
            FontRole::Body => "body",
            FontRole::Title => "title",
            FontRole::Heading => "heading",
        }
    }

    /// Parse a role from its stable id, or `None` when the id is unknown.
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "caption" => Some(FontRole::Caption),
            "body" => Some(FontRole::Body),
            "title" => Some(FontRole::Title),
            "heading" => Some(FontRole::Heading),
            _ => None,
        }
    }
}

/// The colour roles of a panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColourRole {
    /// Foreground text.
    Text,
    /// The panel background.
    Panel,
    /// The surface of a control on the panel.
    Surface,
    /// Lines and separators.
    Border,
    /// The highlighted, selected or active colour.
    Accent,
    /// A destructive or failing action.
    Danger,
    /// Secondary or disabled text.
    Muted,
}

impl ColourRole {
    /// Every colour role, in a fixed order.
    pub const ALL: [ColourRole; 7] = [
        ColourRole::Text,
        ColourRole::Panel,
        ColourRole::Surface,
        ColourRole::Border,
        ColourRole::Accent,
        ColourRole::Danger,
        ColourRole::Muted,
    ];

    /// A stable snake_case id for the role.
    pub fn id(self) -> &'static str {
        match self {
            ColourRole::Text => "text",
            ColourRole::Panel => "panel",
            ColourRole::Surface => "surface",
            ColourRole::Border => "border",
            ColourRole::Accent => "accent",
            ColourRole::Danger => "danger",
            ColourRole::Muted => "muted",
        }
    }

    /// Parse a role from its stable id, or `None` when the id is unknown.
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "text" => Some(ColourRole::Text),
            "panel" => Some(ColourRole::Panel),
            "surface" => Some(ColourRole::Surface),
            "border" => Some(ColourRole::Border),
            "accent" => Some(ColourRole::Accent),
            "danger" => Some(ColourRole::Danger),
            "muted" => Some(ColourRole::Muted),
            _ => None,
        }
    }
}

/// The canonical spacing table.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SpacingTable {
    xs: f32,
    sm: f32,
    md: f32,
    lg: f32,
    xl: f32,
}

impl SpacingTable {
    fn canonical() -> Self {
        SpacingTable {
            xs: 4.0,
            sm: 8.0,
            md: 12.0,
            lg: 20.0,
            xl: 32.0,
        }
    }

    fn get(&self, role: SpacingRole) -> f32 {
        match role {
            SpacingRole::Xs => self.xs,
            SpacingRole::Sm => self.sm,
            SpacingRole::Md => self.md,
            SpacingRole::Lg => self.lg,
            SpacingRole::Xl => self.xl,
        }
    }

    fn set(&mut self, role: SpacingRole, value: f32) {
        match role {
            SpacingRole::Xs => self.xs = value,
            SpacingRole::Sm => self.sm = value,
            SpacingRole::Md => self.md = value,
            SpacingRole::Lg => self.lg = value,
            SpacingRole::Xl => self.xl = value,
        }
    }
}

/// The canonical radius table.
#[derive(Clone, Copy, Debug, PartialEq)]
struct RadiusTable {
    sm: f32,
    md: f32,
    lg: f32,
    pill: f32,
}

impl RadiusTable {
    fn canonical() -> Self {
        RadiusTable {
            sm: 3.0,
            md: 6.0,
            lg: 12.0,
            pill: 32.0,
        }
    }

    fn get(&self, role: RadiusRole) -> f32 {
        match role {
            RadiusRole::Sm => self.sm,
            RadiusRole::Md => self.md,
            RadiusRole::Lg => self.lg,
            RadiusRole::Pill => self.pill,
        }
    }

    fn set(&mut self, role: RadiusRole, value: f32) {
        match role {
            RadiusRole::Sm => self.sm = value,
            RadiusRole::Md => self.md = value,
            RadiusRole::Lg => self.lg = value,
            RadiusRole::Pill => self.pill = value,
        }
    }
}

/// The canonical border width table.
#[derive(Clone, Copy, Debug, PartialEq)]
struct BorderTable {
    hairline: f32,
    thin: f32,
    medium: f32,
    thick: f32,
}

impl BorderTable {
    fn canonical() -> Self {
        BorderTable {
            hairline: 0.5,
            thin: 1.0,
            medium: 1.5,
            thick: 2.0,
        }
    }

    fn get(&self, role: BorderRole) -> f32 {
        match role {
            BorderRole::Hairline => self.hairline,
            BorderRole::Thin => self.thin,
            BorderRole::Medium => self.medium,
            BorderRole::Thick => self.thick,
        }
    }

    fn set(&mut self, role: BorderRole, value: f32) {
        match role {
            BorderRole::Hairline => self.hairline = value,
            BorderRole::Thin => self.thin = value,
            BorderRole::Medium => self.medium = value,
            BorderRole::Thick => self.thick = value,
        }
    }
}

/// The canonical font size table.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FontTable {
    caption: f32,
    body: f32,
    title: f32,
    heading: f32,
}

impl FontTable {
    fn canonical() -> Self {
        FontTable {
            caption: 10.0,
            body: 12.0,
            title: 16.0,
            heading: 22.0,
        }
    }

    fn get(&self, role: FontRole) -> f32 {
        match role {
            FontRole::Caption => self.caption,
            FontRole::Body => self.body,
            FontRole::Title => self.title,
            FontRole::Heading => self.heading,
        }
    }

    fn set(&mut self, role: FontRole, value: f32) {
        match role {
            FontRole::Caption => self.caption = value,
            FontRole::Body => self.body = value,
            FontRole::Title => self.title = value,
            FontRole::Heading => self.heading = value,
        }
    }
}

/// The canonical colour table, each value a plain `0xRRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ColourTable {
    text: u32,
    panel: u32,
    surface: u32,
    border: u32,
    accent: u32,
    danger: u32,
    muted: u32,
}

impl ColourTable {
    fn canonical() -> Self {
        ColourTable {
            text: 0x1A1A1A,
            panel: 0xF5F5F5,
            surface: 0xFFFFFF,
            border: 0xD0D0D0,
            accent: 0x2F6FEB,
            danger: 0xC0392B,
            muted: 0x808080,
        }
    }

    fn get(&self, role: ColourRole) -> u32 {
        match role {
            ColourRole::Text => self.text,
            ColourRole::Panel => self.panel,
            ColourRole::Surface => self.surface,
            ColourRole::Border => self.border,
            ColourRole::Accent => self.accent,
            ColourRole::Danger => self.danger,
            ColourRole::Muted => self.muted,
        }
    }

    fn set(&mut self, role: ColourRole, value: u32) {
        match role {
            ColourRole::Text => self.text = value,
            ColourRole::Panel => self.panel = value,
            ColourRole::Surface => self.surface = value,
            ColourRole::Border => self.border = value,
            ColourRole::Accent => self.accent = value,
            ColourRole::Danger => self.danger = value,
            ColourRole::Muted => self.muted = value,
        }
    }
}

/// Check one numeric value against a lower and an upper bound.
fn check_number(value: f32, min: f32, max: f32) -> Result<(), TokenError> {
    if !value.is_finite() {
        return Err(TokenError::NonFinite);
    }
    if !(min..=max).contains(&value) {
        return Err(TokenError::OutOfRange);
    }
    Ok(())
}

/// Parse one decimal number for a numeric token.
fn parse_number(text: &str) -> Result<f32, TokenError> {
    text.parse::<f32>().map_err(|_| TokenError::WrongType)
}

/// Parse one `0xRRGGBB` colour for a colour token.
fn parse_colour(text: &str) -> Result<u32, TokenError> {
    let hex = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .ok_or(TokenError::WrongType)?;
    u32::from_str_radix(hex, 16).map_err(|_| TokenError::WrongType)
}

/// The panel token set: bounded, canonical tables with optional overrides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DesignTokens {
    spacing_table: SpacingTable,
    radius_table: RadiusTable,
    border_table: BorderTable,
    font_table: FontTable,
    colour_table: ColourTable,
}

impl DesignTokens {
    /// The canonical token set. Every value is finite, positive and within its
    /// public bounds.
    pub fn canonical() -> Self {
        DesignTokens {
            spacing_table: SpacingTable::canonical(),
            radius_table: RadiusTable::canonical(),
            border_table: BorderTable::canonical(),
            font_table: FontTable::canonical(),
            colour_table: ColourTable::canonical(),
        }
    }

    /// The canonical token set, the same as [`DesignTokens::canonical`].
    pub fn new() -> Self {
        DesignTokens::canonical()
    }

    /// The spacing value of a role, in interface points.
    pub fn spacing(&self, role: SpacingRole) -> f32 {
        self.spacing_table.get(role)
    }

    /// The corner radius of a role, in interface points.
    pub fn radius(&self, role: RadiusRole) -> f32 {
        self.radius_table.get(role)
    }

    /// The border width of a role, in interface points.
    pub fn border(&self, role: BorderRole) -> f32 {
        self.border_table.get(role)
    }

    /// The font size of a role, in points.
    pub fn font_size(&self, role: FontRole) -> f32 {
        self.font_table.get(role)
    }

    /// The `0xRRGGBB` colour of a role.
    pub fn colour(&self, role: ColourRole) -> u32 {
        self.colour_table.get(role)
    }

    /// Override one spacing value within [`SPACING_MIN`] and [`SPACING_MAX`].
    /// A non-finite or out-of-range value is refused and nothing changes.
    pub fn set_spacing(&mut self, role: SpacingRole, value: f32) -> Result<(), TokenError> {
        check_number(value, SPACING_MIN, SPACING_MAX)?;
        self.spacing_table.set(role, value);
        Ok(())
    }

    /// Override one corner radius within [`RADIUS_MIN`] and [`RADIUS_MAX`].
    /// A non-finite or out-of-range value is refused and nothing changes.
    pub fn set_radius(&mut self, role: RadiusRole, value: f32) -> Result<(), TokenError> {
        check_number(value, RADIUS_MIN, RADIUS_MAX)?;
        self.radius_table.set(role, value);
        Ok(())
    }

    /// Override one border width within [`BORDER_MIN`] and [`BORDER_MAX`].
    /// A non-finite or out-of-range value is refused and nothing changes.
    pub fn set_border(&mut self, role: BorderRole, value: f32) -> Result<(), TokenError> {
        check_number(value, BORDER_MIN, BORDER_MAX)?;
        self.border_table.set(role, value);
        Ok(())
    }

    /// Override one font size within [`FONT_MIN`] and [`FONT_MAX`].
    /// A non-finite or out-of-range value is refused and nothing changes.
    pub fn set_font_size(&mut self, role: FontRole, value: f32) -> Result<(), TokenError> {
        check_number(value, FONT_MIN, FONT_MAX)?;
        self.font_table.set(role, value);
        Ok(())
    }

    /// Override one colour within [`COLOUR_MIN`] and [`COLOUR_MAX`].
    /// A value above `0xFFFFFF` is refused and nothing changes.
    pub fn set_colour(&mut self, role: ColourRole, value: u32) -> Result<(), TokenError> {
        if value > COLOUR_MAX {
            return Err(TokenError::OutOfRange);
        }
        self.colour_table.set(role, value);
        Ok(())
    }

    /// Check every value again and return the first problem, if any. A token
    /// set built through the setters and the import always passes.
    pub fn validate(&self) -> Result<(), TokenError> {
        for role in SpacingRole::ALL {
            check_number(self.spacing(role), SPACING_MIN, SPACING_MAX)?;
        }
        for role in RadiusRole::ALL {
            check_number(self.radius(role), RADIUS_MIN, RADIUS_MAX)?;
        }
        for role in BorderRole::ALL {
            check_number(self.border(role), BORDER_MIN, BORDER_MAX)?;
        }
        for role in FontRole::ALL {
            check_number(self.font_size(role), FONT_MIN, FONT_MAX)?;
        }
        for role in ColourRole::ALL {
            if self.colour(role) > COLOUR_MAX {
                return Err(TokenError::OutOfRange);
            }
        }
        Ok(())
    }

    /// Write the whole token set as versioned text. The result is bounded by
    /// [`MAX_EXPORT_BYTES`].
    pub fn export_text(&self) -> String {
        let mut out = String::new();
        out.push_str(HEADER_LINE);
        out.push('\n');
        for role in SpacingRole::ALL {
            let value = self.spacing(role);
            out.push_str(&format!("spacing {}={}\n", role.id(), value));
        }
        for role in RadiusRole::ALL {
            let value = self.radius(role);
            out.push_str(&format!("radius {}={}\n", role.id(), value));
        }
        for role in BorderRole::ALL {
            let value = self.border(role);
            out.push_str(&format!("border {}={}\n", role.id(), value));
        }
        for role in FontRole::ALL {
            let value = self.font_size(role);
            out.push_str(&format!("font {}={}\n", role.id(), value));
        }
        for role in ColourRole::ALL {
            let value = self.colour(role);
            out.push_str(&format!("colour {}={:#08X}\n", role.id(), value));
        }
        out
    }

    /// Read the whole token set from versioned text. The parse is strict: an
    /// unknown group or role, a wrong type, a wrong version, an out-of-range
    /// value, a duplicate role, a missing role or a text longer than
    /// [`MAX_EXPORT_BYTES`] is refused, and a failed parse leaves the current
    /// tokens unchanged.
    pub fn import_text(&mut self, text: &str) -> Result<(), TokenError> {
        if text.len() > MAX_EXPORT_BYTES {
            return Err(TokenError::TooLarge);
        }

        let mut lines = text.lines().filter(|line| !line.trim().is_empty());

        let header = lines.next().ok_or(TokenError::MissingHeader)?;
        let mut header_parts = header.split_whitespace();
        let kind = header_parts.next().ok_or(TokenError::MissingHeader)?;
        if kind != HEADER_KIND {
            return Err(TokenError::MissingHeader);
        }
        let version = header_parts.next().ok_or(TokenError::MissingHeader)?;
        if version != VERSION_TOKEN {
            return Err(TokenError::UnsupportedVersion);
        }
        if header_parts.next().is_some() {
            return Err(TokenError::WrongType);
        }

        let mut parsed = DesignTokens::canonical();
        let mut seen: BTreeSet<String> = BTreeSet::new();

        for line in lines {
            let mut tokens = line.split_whitespace();
            let group = tokens.next().ok_or(TokenError::WrongType)?;
            let spec = tokens.next().ok_or(TokenError::WrongType)?;
            if tokens.next().is_some() {
                return Err(TokenError::WrongType);
            }
            let (role_id, value_text) = spec.split_once('=').ok_or(TokenError::WrongType)?;

            let known = matches!(group, "spacing" | "radius" | "border" | "font" | "colour");
            if !known {
                return Err(TokenError::UnknownGroup);
            }

            let key = format!("{group}:{role_id}");
            if !seen.insert(key) {
                return Err(TokenError::DuplicateRole);
            }

            match group {
                "spacing" => {
                    let role = SpacingRole::from_id(role_id).ok_or(TokenError::UnknownRole)?;
                    let value = parse_number(value_text)?;
                    parsed.set_spacing(role, value)?;
                }
                "radius" => {
                    let role = RadiusRole::from_id(role_id).ok_or(TokenError::UnknownRole)?;
                    let value = parse_number(value_text)?;
                    parsed.set_radius(role, value)?;
                }
                "border" => {
                    let role = BorderRole::from_id(role_id).ok_or(TokenError::UnknownRole)?;
                    let value = parse_number(value_text)?;
                    parsed.set_border(role, value)?;
                }
                "font" => {
                    let role = FontRole::from_id(role_id).ok_or(TokenError::UnknownRole)?;
                    let value = parse_number(value_text)?;
                    parsed.set_font_size(role, value)?;
                }
                "colour" => {
                    let role = ColourRole::from_id(role_id).ok_or(TokenError::UnknownRole)?;
                    let value = parse_colour(value_text)?;
                    parsed.set_colour(role, value)?;
                }
                _ => return Err(TokenError::UnknownGroup),
            }
        }

        if seen.len() != TOTAL_ROLES {
            return Err(TokenError::MissingRole);
        }

        *self = parsed;
        Ok(())
    }
}

impl Default for DesignTokens {
    fn default() -> Self {
        DesignTokens::canonical()
    }
}

/// A typed refusal from validation or a strict import.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenError {
    /// The text does not start with a design token header.
    MissingHeader,
    /// The header names a version this module does not read.
    UnsupportedVersion,
    /// A line names a token group this module does not know.
    UnknownGroup,
    /// A line names a role this module does not know.
    UnknownRole,
    /// A line is malformed or a value has the wrong type.
    WrongType,
    /// A numeric value is not a finite number.
    NonFinite,
    /// A value is below its minimum or above its maximum.
    OutOfRange,
    /// A role appears more than once.
    DuplicateRole,
    /// A role is missing from the text.
    MissingRole,
    /// The text is longer than [`MAX_EXPORT_BYTES`].
    TooLarge,
}

impl TokenError {
    /// A stable snake_case code for the error.
    pub fn code(self) -> &'static str {
        match self {
            TokenError::MissingHeader => "missing_header",
            TokenError::UnsupportedVersion => "unsupported_version",
            TokenError::UnknownGroup => "unknown_group",
            TokenError::UnknownRole => "unknown_role",
            TokenError::WrongType => "wrong_type",
            TokenError::NonFinite => "non_finite",
            TokenError::OutOfRange => "out_of_range",
            TokenError::DuplicateRole => "duplicate_role",
            TokenError::MissingRole => "missing_role",
            TokenError::TooLarge => "too_large",
        }
    }
}

impl fmt::Display for TokenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TokenError::MissingHeader => {
                f.write_str("the text does not start with a design token header")
            }
            TokenError::UnsupportedVersion => {
                f.write_str("the design token version is not supported")
            }
            TokenError::UnknownGroup => f.write_str("the token group is not known"),
            TokenError::UnknownRole => f.write_str("the token role is not known"),
            TokenError::WrongType => f.write_str("the token value has the wrong type"),
            TokenError::NonFinite => f.write_str("the token value is not a finite number"),
            TokenError::OutOfRange => f.write_str("the token value is outside its allowed range"),
            TokenError::DuplicateRole => f.write_str("a token role appears more than once"),
            TokenError::MissingRole => f.write_str("a token role is missing"),
            TokenError::TooLarge => f.write_str("the text is larger than the allowed limit"),
        }
    }
}

impl std::error::Error for TokenError {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A full canonical export used as the base for strict import tests.
    fn sample_text() -> String {
        DesignTokens::canonical().export_text()
    }

    #[test]
    fn role_ids_round_trip() {
        for role in SpacingRole::ALL {
            assert_eq!(SpacingRole::from_id(role.id()), Some(role));
            assert!(!role.id().is_empty());
        }
        for role in RadiusRole::ALL {
            assert_eq!(RadiusRole::from_id(role.id()), Some(role));
            assert!(!role.id().is_empty());
        }
        for role in BorderRole::ALL {
            assert_eq!(BorderRole::from_id(role.id()), Some(role));
            assert!(!role.id().is_empty());
        }
        for role in FontRole::ALL {
            assert_eq!(FontRole::from_id(role.id()), Some(role));
            assert!(!role.id().is_empty());
        }
        for role in ColourRole::ALL {
            assert_eq!(ColourRole::from_id(role.id()), Some(role));
            assert!(!role.id().is_empty());
        }
        assert_eq!(SpacingRole::ALL.len() + RadiusRole::ALL.len() + BorderRole::ALL.len()
            + FontRole::ALL.len() + ColourRole::ALL.len(), TOTAL_ROLES);
    }

    #[test]
    fn canonical_values_within_bounds() {
        let tokens = DesignTokens::canonical();
        assert_eq!(tokens.validate(), Ok(()));
        for role in SpacingRole::ALL {
            assert!((SPACING_MIN..=SPACING_MAX).contains(&tokens.spacing(role)));
        }
        for role in RadiusRole::ALL {
            assert!((RADIUS_MIN..=RADIUS_MAX).contains(&tokens.radius(role)));
        }
        for role in BorderRole::ALL {
            assert!((BORDER_MIN..=BORDER_MAX).contains(&tokens.border(role)));
        }
        for role in FontRole::ALL {
            assert!((FONT_MIN..=FONT_MAX).contains(&tokens.font_size(role)));
        }
        for role in ColourRole::ALL {
            assert!(tokens.colour(role) <= COLOUR_MAX);
        }
    }

    #[test]
    fn scales_are_monotonic() {
        let tokens = DesignTokens::canonical();
        let spacing = [
            tokens.spacing(SpacingRole::Xs),
            tokens.spacing(SpacingRole::Sm),
            tokens.spacing(SpacingRole::Md),
            tokens.spacing(SpacingRole::Lg),
            tokens.spacing(SpacingRole::Xl),
        ];
        for pair in spacing.windows(2) {
            assert!(pair[0] < pair[1]);
        }
        let fonts = [
            tokens.font_size(FontRole::Caption),
            tokens.font_size(FontRole::Body),
            tokens.font_size(FontRole::Title),
            tokens.font_size(FontRole::Heading),
        ];
        for pair in fonts.windows(2) {
            assert!(pair[0] < pair[1]);
        }
    }

    #[test]
    fn colours_stay_within_rgb() {
        let tokens = DesignTokens::canonical();
        for role in ColourRole::ALL {
            assert!(tokens.colour(role) <= 0x00FF_FFFF);
        }
    }

    #[test]
    fn validate_rejects_bad_numbers() {
        let mut tokens = DesignTokens::canonical();
        tokens.spacing_table.xs = f32::NAN;
        assert_eq!(tokens.validate(), Err(TokenError::NonFinite));

        let mut tokens = DesignTokens::canonical();
        tokens.radius_table.md = f32::INFINITY;
        assert_eq!(tokens.validate(), Err(TokenError::NonFinite));

        let mut tokens = DesignTokens::canonical();
        tokens.border_table.thin = -1.0;
        assert_eq!(tokens.validate(), Err(TokenError::OutOfRange));

        let mut tokens = DesignTokens::canonical();
        tokens.font_table.heading = FONT_MAX + 1.0;
        assert_eq!(tokens.validate(), Err(TokenError::OutOfRange));

        let mut tokens = DesignTokens::canonical();
        tokens.colour_table.accent = 0x01FF_FFFF;
        assert_eq!(tokens.validate(), Err(TokenError::OutOfRange));
    }

    #[test]
    fn control_levels_use_canonical_radii_and_even_button_steps() {
        use ControlLevel::{Large, Medium, Small};
        let tokens = DesignTokens::canonical();
        for (level, role, side) in [
            (Small, RadiusRole::Sm, 30.0),
            (Medium, RadiusRole::Md, 32.0),
            (Large, RadiusRole::Lg, 36.0),
        ] {
            let saved = ControlGeometry {
                corners: level,
                spacing: level,
            };
            assert_eq!(saved.radius(), tokens.radius(role));
            assert_eq!(saved.button(32.0), side);
            assert_eq!(saved.effective(true), ControlGeometry::default());
            assert_eq!(saved.effective(false), saved);
        }
    }

    #[test]
    fn export_import_round_trip() {
        let mut original = DesignTokens::canonical();
        assert_eq!(original.set_spacing(SpacingRole::Md, 14.0), Ok(()));
        assert_eq!(original.set_radius(RadiusRole::Pill, 40.0), Ok(()));
        assert_eq!(original.set_colour(ColourRole::Accent, 0x123456), Ok(()));

        let text = original.export_text();
        assert!(text.len() <= MAX_EXPORT_BYTES);

        let mut restored = DesignTokens::canonical();
        assert_eq!(restored.set_colour(ColourRole::Accent, 0x000000), Ok(()));
        assert_eq!(restored.import_text(&text), Ok(()));
        assert_eq!(restored, original);
    }

    #[test]
    fn import_rejects_unknown_group() {
        let text = sample_text().replace("spacing xs=", "widget xs=");
        let mut tokens = DesignTokens::canonical();
        assert_eq!(tokens.import_text(&text), Err(TokenError::UnknownGroup));
    }

    #[test]
    fn import_rejects_unknown_role() {
        let text = sample_text().replace("spacing xs=", "spacing zz=");
        let mut tokens = DesignTokens::canonical();
        assert_eq!(tokens.import_text(&text), Err(TokenError::UnknownRole));
    }

    #[test]
    fn import_rejects_wrong_type() {
        let text = sample_text().replace("spacing xs=4", "spacing xs=wide");
        let mut tokens = DesignTokens::canonical();
        assert_eq!(tokens.import_text(&text), Err(TokenError::WrongType));

        let bad_colour = sample_text().replace("colour text=0x1A1A1A", "colour text=1A1A1A");
        let mut tokens = DesignTokens::canonical();
        assert_eq!(tokens.import_text(&bad_colour), Err(TokenError::WrongType));
    }

    #[test]
    fn import_rejects_bad_version_and_header() {
        let bytes = sample_text().replace(HEADER_LINE, "tdraw-design-tokens 2");
        let mut tokens = DesignTokens::canonical();
        assert_eq!(tokens.import_text(&bytes), Err(TokenError::UnsupportedVersion));

        let no_header = sample_text().replace(HEADER_LINE, "hello there");
        let mut tokens = DesignTokens::canonical();
        assert_eq!(tokens.import_text(&no_header), Err(TokenError::MissingHeader));
    }

    #[test]
    fn import_rejects_out_of_range() {
        let text = sample_text().replace("spacing xs=4", "spacing xs=9999");
        let mut tokens = DesignTokens::canonical();
        assert_eq!(tokens.import_text(&text), Err(TokenError::OutOfRange));

        let colour = sample_text().replace("colour text=0x1A1A1A", "colour text=0x1FFFFFF");
        let mut tokens = DesignTokens::canonical();
        assert_eq!(tokens.import_text(&colour), Err(TokenError::OutOfRange));
    }

    #[test]
    fn import_rejects_duplicate_and_missing_roles() {
        let mut duplicate = sample_text();
        duplicate.push_str("spacing xs=4\n");
        let mut tokens = DesignTokens::canonical();
        assert_eq!(tokens.import_text(&duplicate), Err(TokenError::DuplicateRole));

        let missing = sample_text().replace("spacing xl=32\n", "");
        let mut tokens = DesignTokens::canonical();
        assert_eq!(tokens.import_text(&missing), Err(TokenError::MissingRole));
    }

    #[test]
    fn import_rejects_oversized_text() {
        let oversized = "x".repeat(MAX_EXPORT_BYTES + 1);
        let mut tokens = DesignTokens::canonical();
        assert_eq!(tokens.import_text(&oversized), Err(TokenError::TooLarge));
    }

    #[test]
    fn failed_import_leaves_state() {
        let mut tokens = DesignTokens::canonical();
        assert_eq!(tokens.set_spacing(SpacingRole::Xs, 7.0), Ok(()));
        let before = tokens;
        let bad = sample_text().replace("spacing xs=4", "spacing xs=wide");
        assert_eq!(tokens.import_text(&bad), Err(TokenError::WrongType));
        assert_eq!(tokens, before);
    }

    #[test]
    fn overrides_are_bounded_and_lookup_works() {
        let mut tokens = DesignTokens::default();
        assert_eq!(tokens.set_spacing(SpacingRole::Xs, 6.0), Ok(()));
        assert_eq!(tokens.spacing(SpacingRole::Xs), 6.0);
        assert_eq!(tokens.set_spacing(SpacingRole::Xs, 0.0), Err(TokenError::OutOfRange));
        assert_eq!(tokens.spacing(SpacingRole::Xs), 6.0);
        assert_eq!(tokens.set_spacing(SpacingRole::Xs, f32::NAN), Err(TokenError::NonFinite));
        assert_eq!(tokens.set_colour(ColourRole::Accent, 0x01FF_FFFF), Err(TokenError::OutOfRange));
        assert_eq!(tokens.set_colour(ColourRole::Accent, 0x123456), Ok(()));
        assert_eq!(tokens.colour(ColourRole::Accent), 0x123456);
    }

    #[test]
    fn error_codes_are_unique() {
        let codes = [
            TokenError::MissingHeader.code(),
            TokenError::UnsupportedVersion.code(),
            TokenError::UnknownGroup.code(),
            TokenError::UnknownRole.code(),
            TokenError::WrongType.code(),
            TokenError::NonFinite.code(),
            TokenError::OutOfRange.code(),
            TokenError::DuplicateRole.code(),
            TokenError::MissingRole.code(),
            TokenError::TooLarge.code(),
        ];
        let unique: BTreeSet<&str> = codes.iter().copied().collect();
        assert_eq!(unique.len(), codes.len());
        for code in codes {
            assert!(!code.is_empty());
        }
    }

    #[test]
    fn error_display_and_std_error() {
        assert!(!format!("{}", TokenError::OutOfRange).is_empty());
        let boxed: Box<dyn std::error::Error> = Box::new(TokenError::WrongType);
        assert!(!boxed.to_string().is_empty());
    }

    #[test]
    fn extreme_inputs_never_panic() {
        let mut tokens = DesignTokens::canonical();
        assert_eq!(tokens.import_text(""), Err(TokenError::MissingHeader));
        assert_eq!(tokens.import_text(HEADER_LINE), Err(TokenError::MissingRole));
        assert_eq!(tokens.import_text(&"a".repeat(100_000)), Err(TokenError::TooLarge));
        assert!(tokens.import_text("tdraw-design-tokens 1\nspacing xs=\n").is_err());
        assert!(tokens.import_text("tdraw-design-tokens 1\nspacing XS=4\n").is_err());
        assert!(tokens.import_text(HEADER_LINE).is_err());
        assert_eq!(tokens.validate(), Ok(()));
    }
}
