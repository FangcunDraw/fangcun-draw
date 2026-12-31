//! File > New: the Create a New Document dialog and the settings it keeps
//! for the next drawing (see docs/behavior/new-document.md).
//!
//! Layout: a General section (name,
//! destination preset with a menu to save or delete presets, number of
//! pages, primary colour mode), a Dimensions section (page size, width
//! with the drawing units, height with the orientation buttons,
//! resolution) and a collapsed Color settings section (profiles and
//! rendering intent). Under them a help button, "Do not show this dialog
//! again", OK and Cancel.

use crate::app::{App, Units};
use crate::color_policy::{FoundProfile, Space};
use crate::i18n::tr;
use crate::theme::Tokens;
use crate::ui::tips::RichTip;
use egui::{Context, Ui};
use serde::{Deserialize, Serialize};
use tracedraw_core::geometry::Size;
use tracedraw_core::Document;

/// Built-in destination presets, in the order of the Preset list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    Default,
    Cmyk,
    Rgb,
    Web,
}

impl Destination {
    pub const ALL: [Destination; 4] = [
        Destination::Default,
        Destination::Cmyk,
        Destination::Rgb,
        Destination::Web,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Destination::Default => "default",
            Destination::Cmyk => "cmyk",
            Destination::Rgb => "rgb",
            Destination::Web => "web",
        }
    }

    pub fn label(self) -> String {
        tr(match self {
            Destination::Default => "newdoc.preset_default",
            Destination::Cmyk => "newdoc.preset_cmyk",
            Destination::Rgb => "newdoc.preset_rgb",
            Destination::Web => "newdoc.preset_web",
        })
    }

    /// The settings a preset stands for.
    pub fn values(self) -> PresetValues {
        let a4 = tracedraw_core::document::paper::A4;
        match self {
            Destination::Default | Destination::Cmyk => PresetValues {
                rgb: false,
                page_size: "A4".into(),
                width_mm: a4.width,
                height_mm: a4.height,
                units: "mm".into(),
                dpi: 300.0,
            },
            Destination::Rgb => PresetValues {
                rgb: true,
                page_size: "A4".into(),
                width_mm: a4.width,
                height_mm: a4.height,
                units: "mm".into(),
                dpi: 300.0,
            },
            Destination::Web => PresetValues {
                rgb: true,
                page_size: CUSTOM.into(),
                width_mm: 1920.0 * 25.4 / 72.0,
                height_mm: 1080.0 * 25.4 / 72.0,
                units: "px".into(),
                dpi: 72.0,
            },
        }
    }
}

/// Name used for a page size or preset that matches no list entry.
pub const CUSTOM: &str = "Custom";

/// What a destination preset sets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PresetValues {
    pub rgb: bool,
    pub page_size: String,
    pub width_mm: f64,
    pub height_mm: f64,
    pub units: String,
    pub dpi: f64,
}

impl Default for PresetValues {
    fn default() -> Self {
        Destination::Default.values()
    }
}

/// A preset saved by the user from the dialog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SavedPreset {
    pub name: String,
    pub values: PresetValues,
}

/// A name alone cannot distinguish the Web destination from a saved "web".
enum PresetChoice {
    BuiltIn(Destination),
    Saved(usize),
}

/// The dialog's last used settings, kept in the settings file so the next
/// drawing (with or without the dialog) starts from them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NewDocSettings {
    /// A built-in preset id, a saved preset's name, or [`CUSTOM`].
    pub preset: String,
    /// Confirm the saved row against its name and values before using it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_preset_index: Option<usize>,
    pub pages: u32,
    pub bleed_mm: f64,
    /// Most recently created trim sizes in millimetres, orientation included.
    pub recent_sizes: Vec<[f64; 2]>,
    pub values: PresetValues,
    pub rgb_profile: String,
    pub cmyk_profile: String,
    pub gray_profile: String,
    pub intent: String,
    pub saved_presets: Vec<SavedPreset>,
    /// Color settings was left open: the next dialog shows it open (#4058).
    pub color_settings_open: bool,
}

impl Default for NewDocSettings {
    fn default() -> Self {
        NewDocSettings {
            preset: Destination::Default.id().into(),
            saved_preset_index: None,
            pages: 1,
            bleed_mm: 0.0,
            recent_sizes: Vec::new(),
            values: PresetValues::default(),
            rgb_profile: "sRGB IEC61966-2.1".into(),
            cmyk_profile: "Generic CMYK (open)".into(),
            gray_profile: GRAY_PROFILES[0].into(),
            intent: INTENTS[1].into(),
            saved_presets: Vec::new(),
            color_settings_open: false,
        }
    }
}

/// The built-in grayscale profiles: the dot gains a press may need
/// (#4561) and plain gamma.
pub const GRAY_PROFILES: [&str; 6] = [
    "Dot Gain 20%",
    "Dot Gain 10%",
    "Dot Gain 15%",
    "Dot Gain 25%",
    "Dot Gain 30%",
    "Gray Gamma 2.2",
];
const INTENTS: [&str; 4] = [
    "Perceptual",
    "Relative colorimetric",
    "Saturation",
    "Absolute colorimetric",
];
const RESOLUTIONS: [f64; 9] = [
    72.0, 96.0, 150.0, 200.0, 300.0, 400.0, 600.0, 1200.0, 2400.0,
];
const MIN_PAGE_MM: f64 = 1.0;

impl NewDocSettings {
    fn remember_size(&mut self, size: Size) {
        let entry = [size.width, size.height];
        self.recent_sizes
            .retain(|&[w, h]| (w - size.width).abs() > 0.001 || (h - size.height).abs() > 0.001);
        self.recent_sizes.insert(0, entry);
        self.recent_sizes.truncate(4);
    }

    /// A drawing with these settings.
    pub fn build(&self, name: String) -> Document {
        let size = Size::new(
            self.values.width_mm.max(MIN_PAGE_MM),
            self.values.height_mm.max(MIN_PAGE_MM),
        );
        let mut doc = App::localized_document(name, size);
        doc.metadata.bleed = self.bleed_mm.max(0.0);
        let extra = self.pages.clamp(1, 999) - 1;
        for _ in 0..extra {
            let n = doc.pages.len() + 1;
            let add = tracedraw_core::Command::AddPage {
                name: Some(crate::i18n::trf("doc.page_n", &[("n", &n.to_string())])),
                size,
                layer: None,
            };
            if add.apply(&mut doc).is_err() {
                break;
            }
            if let Some(p) = doc.pages.last_mut() {
                for (k, l) in p.layers.iter_mut().enumerate() {
                    l.name = crate::i18n::trf("docker.layer_n", &[("n", &(k + 1).to_string())]);
                }
            }
        }
        // The master page's desktop layer: objects put on it, beside the
        // pages or on them, show and can be picked from every page
        // (#1161, #1775). New objects still go to the page's own layer.
        let id = doc.ids_mut().layer();
        let mut desktop = tracedraw_core::Layer::master(
            id,
            crate::i18n::tr("docker.desktop_layer"),
            tracedraw_core::MasterScope::All,
        );
        desktop.desktop = true;
        doc.master.push(desktop);
        let m = &mut doc.metadata;
        m.resolution_dpi = self.values.dpi;
        m.rgb_profile = self.rgb_profile.clone();
        m.cmyk_profile = self.cmyk_profile.clone();
        m.gray_profile = self.gray_profile.clone();
        m.primary_color_mode = if self.values.rgb {
            tracedraw_core::document::PrimaryColorMode::Rgb
        } else {
            tracedraw_core::document::PrimaryColorMode::Cmyk
        };
        doc
    }

    fn matches_builtin(&self) -> bool {
        Destination::ALL
            .iter()
            .any(|d| d.id() == self.preset && d.values() == self.values)
    }

    fn preset_label(&self) -> String {
        if self.selected_saved_index().is_some() {
            return self.preset.clone();
        }
        Destination::ALL
            .iter()
            .find(|d| d.id() == self.preset)
            .map(|d| d.label())
            .unwrap_or_else(|| {
                if self.preset == CUSTOM {
                    tr("newdoc.preset_custom")
                } else {
                    self.preset.clone()
                }
            })
    }

    fn selected_saved_index(&self) -> Option<usize> {
        let index = self.saved_preset_index?;
        let p = self.saved_presets.get(index)?;
        (p.name == self.preset && p.values == self.values).then_some(index)
    }

    /// An order or an edit is a custom choice, even when a saved preset
    /// called "Custom" happens to have exactly the same dimensions.
    pub(crate) fn mark_custom(&mut self) {
        self.preset = CUSTOM.into();
        self.saved_preset_index = None;
    }

    fn delete_saved_preset(&mut self) {
        if let Some(index) = self.selected_saved_index() {
            self.saved_presets.remove(index);
            self.mark_custom();
        }
    }

    /// After an edit: the preset still applies only if every value matches.
    fn refresh_preset(&mut self) {
        if self.selected_saved_index().is_none()
            && (self.saved_preset_index.is_some() || !self.matches_builtin())
        {
            self.mark_custom();
        }
    }
}

/// The open dialog.
#[derive(Debug, Clone, PartialEq)]
pub struct NewDocState {
    pub name: String,
    pub settings: NewDocSettings,
    pub dont_show: bool,
    pub color_settings_open: bool,
    /// Typing a name for Save Preset (Some while the field is shown).
    pub saving_preset: Option<String>,
    /// The ICC profiles installed on this computer, looked up once the
    /// colour settings are first shown (#1033).
    pub found: Option<Vec<FoundProfile>>,
    /// The Width box takes the keyboard when the dialog shows (#3886).
    pub focus_width: bool,
    /// Clear pending numeric text once, independently of the focus retries.
    first_frame: bool,
}

impl NewDocState {
    pub fn from_settings(settings: &NewDocSettings, name: String) -> Self {
        let mut settings = settings.clone();
        // Old files used the raw name. Recover a colliding saved choice
        // only when the values distinguish it from the built-in.
        settings.saved_preset_index = settings.selected_saved_index();
        if settings.saved_preset_index.is_none()
            && settings.preset != CUSTOM
            && !settings.matches_builtin()
        {
            settings.saved_preset_index = settings
                .saved_presets
                .iter()
                .position(|p| p.name == settings.preset && p.values == settings.values);
        }
        NewDocState {
            name,
            dont_show: false,
            color_settings_open: settings.color_settings_open,
            settings,
            saving_preset: None,
            found: None,
            focus_width: true,
            first_frame: true,
        }
    }

    fn units(&self) -> Units {
        Units::from_id(&self.settings.values.units)
    }

    fn set_page_size(&mut self, name: &str, size: Size) {
        let v = &mut self.settings.values;
        let landscape = v.width_mm > v.height_mm;
        v.page_size = name.to_string();
        // A new paper size keeps the chosen orientation.
        let (w, h) = (size.width.min(size.height), size.width.max(size.height));
        (v.width_mm, v.height_mm) = if landscape { (h, w) } else { (w, h) };
        self.settings.refresh_preset();
    }

    /// After a typed width or height: the page size name that matches, in
    /// either orientation, or Custom.
    fn match_page_size(&mut self, saved: &[crate::settings::PageSizePreset]) {
        let v = &mut self.settings.values;
        v.page_size = crate::ui::dialogs::paper_name(Size::new(v.width_mm, v.height_mm), saved)
            .unwrap_or_else(|| CUSTOM.into());
        self.settings.refresh_preset();
    }

    fn recall_size(&mut self, [w, h]: [f64; 2], saved: &[crate::settings::PageSizePreset]) {
        self.settings.values.width_mm = w;
        self.settings.values.height_mm = h;
        self.match_page_size(saved);
    }

    fn set_resolution(&mut self, dpi: f64, saved: &[crate::settings::PageSizePreset]) {
        let pixels = self.units() == Units::Pixels;
        let v = &mut self.settings.values;
        let ratio = v.dpi / dpi;
        v.dpi = dpi;
        if pixels {
            // Keep the pixel dimensions and match the new physical size.
            v.width_mm *= ratio;
            v.height_mm *= ratio;
            self.match_page_size(saved);
        } else {
            self.settings.refresh_preset();
        }
    }

    fn apply_preset(&mut self, choice: &PresetChoice) {
        let settings = &mut self.settings;
        match *choice {
            PresetChoice::BuiltIn(d) => {
                settings.preset = d.id().into();
                settings.values = d.values();
                settings.saved_preset_index = None;
            }
            PresetChoice::Saved(index) => {
                if let Some(p) = settings.saved_presets.get(index) {
                    settings.preset = p.name.clone();
                    settings.values = p.values.clone();
                    settings.saved_preset_index = Some(index);
                }
            }
        }
    }

    /// Drop pending typed dimensions before a size or preset is applied
    /// elsewhere. When the choice keeps one dimension's value and unit
    /// unchanged, the stale edit would otherwise commit on focus loss and
    /// override the chosen size (#481).
    fn discard_pending_dimensions(&self, ctx: &Context) {
        crate::ui::chrome::discard_pending_number(ctx, "newdoc_width");
        crate::ui::chrome::discard_pending_number(ctx, "newdoc_height");
    }
}

/// Dialog geometry, in pixels from the dialog's left edge and from the
/// top of its body (under the title bar): labels end at 190, fields
/// start at 195, rows 33 px apart.
const DIALOG_W: f32 = 480.0;
const LABEL_RIGHT: f32 = 190.0;
const FIELD_X: f32 = 195.0;
const WIDE: f32 = 231.0;
const NUMBER_W: f32 = 100.0;
const BODY_COLLAPSED: f32 = 474.0;
const COLOR_ROWS: f32 = 4.0;

const CARD_W: f32 = 202.0;

fn size_cards(
    ui: &mut Ui,
    st: &mut NewDocState,
    wide: bool,
    saved: &[crate::settings::PageSizePreset],
) {
    use crate::ui::chrome;
    let origin = ui.max_rect().min;
    let groups = [
        ("newdoc.iso_paper", [(210., 297.), (297., 420.)]),
        ("newdoc.na_paper", [(215.9, 279.4), (215.9, 355.6)]),
        ("newdoc.photo_sizes", [(100., 150.), (130., 180.)]),
    ];
    for (i, (key, sizes)) in groups.into_iter().enumerate() {
        let x = if wide { 14. } else { 10. + i as f32 * 155. };
        let y = if wide { 23. + i as f32 * 144. } else { 23. };
        chrome::heading(ui, origin + egui::vec2(x, y), &tr(key));
        for (j, (w, h)) in sizes.into_iter().enumerate() {
            let size = Size::new(w, h);
            let name = crate::ui::dialogs::paper_name(size, saved);
            let label = format!("{w} × {h} mm");
            let text = match &name {
                Some(n) if wide => format!("{n}\n{label}"),
                _ => label,
            };
            let rect = egui::Rect::from_min_size(
                origin + egui::vec2(x, y + 16. + j as f32 * 50.),
                egui::vec2(if wide { 180. } else { 148. }, 44.),
            );
            if chrome::button_at(ui, rect, &text)
                .rich_tip(format!("{} · {text}", tr(key)))
                .clicked()
            {
                st.discard_pending_dimensions(ui.ctx());
                st.set_page_size(name.as_deref().unwrap_or(CUSTOM), size);
            }
        }
    }
}

/// Draw the dialog; `close` is set when it should go away.
pub fn new_document_dialog(app: &mut App, ctx: &Context, st: &mut NewDocState, close: &mut bool) {
    dialog_with_help(app, ctx, st, close, App::open_dialog_help);
}

fn dialog_with_help(
    app: &mut App,
    ctx: &Context,
    st: &mut NewDocState,
    close: &mut bool,
    open_help: impl FnOnce(&mut App),
) {
    use crate::ui::chrome::{self, FIELD_H, ROW_PITCH};
    // Escape can dismiss the previous dialog before its focused field
    // sees the focus loss. Its unfinished text must not reach a new drawing.
    if std::mem::take(&mut st.first_frame) {
        st.discard_pending_dimensions(ctx);
        for id in ["newdoc_pages", "newdoc_dpi", "newdoc_bleed"] {
            chrome::discard_pending_number(ctx, id);
        }
    }
    // Pixel sizes in the dialog are at the dialog's resolution.
    let outer_dpi = crate::app::pixel_dpi();
    crate::app::set_pixel_dpi(st.settings.values.dpi);
    // A menu or Save Preset can close on this very Enter.
    let enter_in_form = st.saving_preset.is_none() && !egui::Popup::is_any_open(ctx);
    let mut ok = false;
    let saved_sizes = app.settings.page_sizes.clone();
    let extra = if st.color_settings_open {
        COLOR_ROWS * ROW_PITCH
    } else {
        0.0
    };
    // Saving a preset adds the name row under the preset.
    let saving = if st.saving_preset.is_some() {
        ROW_PITCH
    } else {
        0.0
    };
    let wide = ctx.content_rect().width() >= DIALOG_W + CARD_W + 16.;
    let side = if wide { CARD_W } else { 0. };
    let top = if wide { 0. } else { 140. };
    let recent = if st.settings.recent_sizes.is_empty() {
        0.
    } else {
        100.
    };
    let height = chrome::TITLE_BAR + BODY_COLLAPSED + extra + saving + top + recent + ROW_PITCH;
    let x_closed = chrome::dialog(
        ctx,
        "new_document_dialog",
        &tr("dialog.create_new_document"),
        egui::vec2(DIALOG_W + side, height),
        |ui| {
            size_cards(ui, st, wide, &saved_sizes);
            let mut body = ui.max_rect();
            body.min += egui::vec2(side, top);
            let at = |x: f32, y: f32| body.min + egui::vec2(x, y);
            let field = |x: f32, y: f32, w: f32| {
                egui::Rect::from_min_size(at(x, y), egui::vec2(w, FIELD_H))
            };
            let mut y = 39.0;
            chrome::heading(ui, at(14.0, 23.0), &tr("newdoc.general"));
            // Name.
            chrome::label_right(
                ui,
                body.left() + LABEL_RIGHT,
                at(0.0, y + 14.0).y,
                &tr("dialog.name"),
            );
            // A Hebrew or Arabic name reads right to left (#3885).
            crate::ui::save_as::name_edit_at(
                ui,
                field(FIELD_X, y, WIDE),
                &mut st.name,
                egui::Id::new("newdoc_name_field"),
            );
            tip(
                ui,
                field(FIELD_X, y, WIDE),
                "newdoc_name",
                &crate::ui::tips::pair("dialog.name", "newdoc.name_desc"),
            );
            y += ROW_PITCH;
            // Preset and its menu.
            chrome::label_right(
                ui,
                body.left() + LABEL_RIGHT,
                at(0.0, y + 14.0).y,
                &tr("newdoc.preset"),
            );
            preset_row(ui, st, field(FIELD_X, y, WIDE), at(FIELD_X + WIDE + 8.0, y));
            y += ROW_PITCH;
            if st.saving_preset.is_some() {
                chrome::label_right(
                    ui,
                    body.left() + LABEL_RIGHT,
                    at(0.0, y + 14.0).y,
                    &tr("newdoc.preset_name"),
                );
                let mut done = None;
                if let Some(name) = &mut st.saving_preset {
                    chrome::text_field(ui, field(FIELD_X, y, 160.0), name);
                    tip(
                        ui,
                        field(FIELD_X, y, 160.0),
                        "newdoc_preset_name",
                        &crate::ui::tips::keyed("newdoc.preset_name"),
                    );
                    if chrome::button_at(ui, field(FIELD_X + 166.0, y, 65.0), &tr("dialog.ok"))
                        .clicked()
                        && !name.trim().is_empty()
                    {
                        done = Some(name.trim().to_string());
                    }
                }
                if let Some(n) = done {
                    let values = st.settings.values.clone();
                    st.settings.saved_presets.retain(|p| p.name != n);
                    st.settings.saved_preset_index = Some(st.settings.saved_presets.len());
                    st.settings.saved_presets.push(SavedPreset {
                        name: n.clone(),
                        values,
                    });
                    st.settings.preset = n;
                    st.saving_preset = None;
                }
                y += ROW_PITCH;
            }
            // Number of pages.
            chrome::label_right(
                ui,
                body.left() + LABEL_RIGHT,
                at(0.0, y + 14.0).y,
                &tr("newdoc.pages"),
            );
            if let Some(v) = chrome::spin_field(
                ui,
                "newdoc_pages",
                field(FIELD_X, y, 62.0),
                st.settings.pages as f64,
                0,
                "",
                1.0,
                1.0..=999.0,
            ) {
                st.settings.pages = v.round() as u32;
            }
            tip(
                ui,
                field(FIELD_X, y, 62.0),
                "newdoc_pages",
                &crate::ui::tips::keyed("newdoc.pages"),
            );
            y += ROW_PITCH;
            // Primary colour mode.
            chrome::label_right(
                ui,
                body.left() + LABEL_RIGHT,
                at(0.0, y + 14.0).y,
                &tr("newdoc.color_mode"),
            );
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(field(FIELD_X, y, WIDE)),
                |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        let v = &mut st.settings.values;
                        let mut rgb = v.rgb;
                        ui.radio_value(&mut rgb, false, "CMYK")
                            .rich_tip(crate::ui::tips::pair("newdoc.cmyk_tip", "newdoc.cmyk_desc"));
                        ui.radio_value(&mut rgb, true, "RGB")
                            .rich_tip(crate::ui::tips::pair("newdoc.rgb_tip", "newdoc.rgb_desc"));
                        if rgb != v.rgb {
                            v.rgb = rgb;
                            st.settings.refresh_preset();
                        }
                    });
                },
            );
            y += ROW_PITCH + 42.0;
            chrome::heading(ui, at(14.0, y - 16.0), &tr("newdoc.dimensions"));
            dimensions(ui, st, body, y, &saved_sizes);
            y += 5.0 * ROW_PITCH;
            chrome::label_right(
                ui,
                body.left() + LABEL_RIGHT,
                at(0., y + 14.).y,
                &tr("options.bleed"),
            );
            let bleed = field(FIELD_X, y, NUMBER_W);
            if let Some(mm) = chrome::spin_field_with_unit(
                ui,
                "newdoc_bleed",
                bleed,
                st.settings.bleed_mm,
                2,
                "mm",
                0.1,
                0.0..=1.0e7,
                Some(1.0),
            ) {
                st.settings.bleed_mm = mm;
            }
            tip(
                ui,
                bleed,
                "newdoc_bleed",
                &crate::ui::tips::pair("options.bleed", "options.bleed_tip"),
            );
            y += ROW_PITCH + 26.0;
            // Colour settings: a bold header with a triangle; open, the
            // profiles and the intent.
            let header = egui::Rect::from_min_size(at(14.0, y - 10.0), egui::vec2(200.0, 22.0));
            let resp = ui.interact(
                header,
                egui::Id::new("newdoc_color_header"),
                egui::Sense::click(),
            );
            let tri = at(29.0, y + 1.0);
            let pts = if st.color_settings_open {
                vec![
                    tri + egui::vec2(-4.0, -2.0),
                    tri + egui::vec2(4.0, -2.0),
                    tri + egui::vec2(0.0, 3.0),
                ]
            } else {
                vec![
                    tri + egui::vec2(-2.0, -4.0),
                    tri + egui::vec2(3.0, 0.0),
                    tri + egui::vec2(-2.0, 4.0),
                ]
            };
            ui.painter().add(egui::epaint::PathShape::convex_polygon(
                pts,
                Tokens::text_dim(),
                egui::Stroke::NONE,
            ));
            chrome::heading(ui, at(45.0, y + 1.0), &tr("newdoc.color_settings"));
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .rich_tip(crate::ui::tips::keyed("newdoc.color_settings"))
                .clicked()
            {
                st.color_settings_open = !st.color_settings_open;
                // Remembered at once, OK or Cancel (#4058).
                st.settings.color_settings_open = st.color_settings_open;
                app.settings.new_document.color_settings_open = st.color_settings_open;
            }
            y += 29.0;
            if st.color_settings_open {
                color_settings(ui, st, body, y);
                y += COLOR_ROWS * ROW_PITCH;
            }
            if recent > 0. {
                chrome::heading(ui, at(14., y + 8.), &tr("newdoc.recent_sizes"));
                let sizes = st.settings.recent_sizes.iter().take(4).copied().collect::<Vec<_>>();
                for (i, [w, h]) in sizes.into_iter().enumerate() {
                    let label = format!("{w:.2} × {h:.2} mm");
                    let rect = field(
                        14. + (i % 2) as f32 * 228.,
                        y + 24. + (i / 2) as f32 * ROW_PITCH,
                        222.,
                    );
                    if chrome::button_at(ui, rect, &label)
                        .rich_tip(format!("{} · {label}", tr("newdoc.recent_sizes")))
                        .clicked()
                    {
                        st.discard_pending_dimensions(ui.ctx());
                        st.recall_size([w, h], &saved_sizes);
                    }
                }
                y += recent;
            }
            // The bottom row.
            let help = egui::Rect::from_min_size(at(14.0, y), egui::vec2(FIELD_H, FIELD_H));
            if chrome::button_at(ui, help, "?")
                .rich_tip(tr("menu.help.product_help"))
                .clicked()
            {
                open_help(app);
            }
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                    at(46.0, y),
                    egui::vec2(210.0, FIELD_H),
                )),
                |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.checkbox(&mut st.dont_show, tr("newdoc.dont_show"))
                            .rich_tip(crate::ui::tips::keyed("newdoc.dont_show"));
                    });
                },
            );
            if chrome::button_at(ui, field(263.0, y, 100.0), &tr("dialog.ok")).clicked() {
                ok = true;
            }
            if chrome::button_at(ui, field(366.0, y, 100.0), &tr("dialog.cancel")).clicked() {
                *close = true;
            }
            // Enter confirms from an edit or with no focus. A button or
            // checkbox handles Enter itself, including the OK button above.
            if enter_in_form
                && st.saving_preset.is_none()
                && crate::ui::dialogs::enter_pressed(ui)
                && ui
                    .memory(|m| m.focused())
                    .is_none_or(|id| egui::TextEdit::load_state(ui.ctx(), id).is_some())
            {
                ok = true;
            }
        },
    );
    if x_closed {
        *close = true;
    }
    crate::app::set_pixel_dpi(outer_dpi);
    if ok && !*close {
        *close = true;
        create(app, st);
        app.save_settings();
    }
}

/// OK: open the drawing and keep the settings for next time (the caller
/// writes them to disk).
pub fn create(app: &mut App, st: &NewDocState) {
    let name = if st.name.trim().is_empty() {
        app.peek_untitled_name()
    } else {
        st.name.trim().to_string()
    };
    let mut doc = st.settings.build(name);
    // A CMYK profile installed here goes with the drawing, so its colours
    // show through it (a built-in name only names the formulas).
    let found = st.found.clone().unwrap_or_else(|| {
        if st.settings.cmyk_profile == NewDocSettings::default().cmyk_profile {
            Vec::new()
        } else {
            crate::color_policy::system_profiles()
        }
    });
    doc.cmyk_profile = cmyk_profile_file(&st.settings.cmyk_profile, &found);
    app.settings.document_defaults.apply(&mut doc);
    crate::styles::start_with_library(&mut doc, &app.settings.object_style_library);
    // The name shown was the next Untitled-N: use it up.
    app.untitled_counter += 1;
    app.open_document(doc, None);
    app.units = Units::from_id(&st.settings.values.units);
    let mut saved = st.settings.clone();
    let size = app.page_size();
    // Switching DPI can take the physical size below the drawing minimum.
    // Remember the page we created, leaving live DPI changes reversible.
    if saved.values.width_mm < MIN_PAGE_MM || saved.values.height_mm < MIN_PAGE_MM {
        saved.values.width_mm = size.width;
        saved.values.height_mm = size.height;
        saved.values.page_size = crate::ui::dialogs::paper_name(size, &app.settings.page_sizes)
            .unwrap_or_else(|| CUSTOM.into());
        saved.refresh_preset();
    }
    saved.saved_preset_index = saved.selected_saved_index();
    saved.remember_size(size);
    app.settings.new_document = saved;
    if st.dont_show {
        app.settings.show_new_document_dialog = false;
    }
}

fn preset_row(ui: &mut Ui, st: &mut NewDocState, rect: egui::Rect, menu_at: egui::Pos2) {
    let current = st.settings.preset_label();
    let selected = st.settings.selected_saved_index();
    let mut chosen = None;
    let combo_rect = rect;
    crate::ui::chrome::combo(ui, "newdoc_preset", rect, current, |ui| {
        for d in Destination::ALL {
            if ui
                .selectable_label(selected.is_none() && st.settings.preset == d.id(), d.label())
                .clicked()
            {
                chosen = Some(PresetChoice::BuiltIn(d));
            }
        }
        if !st.settings.saved_presets.is_empty() {
            ui.separator();
        }
        for (index, p) in st.settings.saved_presets.iter().enumerate() {
            if ui
                .selectable_label(selected == Some(index), &p.name)
                .clicked()
            {
                chosen = Some(PresetChoice::Saved(index));
            }
        }
        ui.add_enabled(
            false,
            crate::ui::btn_icons::Ib::selectable(
                selected.is_none() && st.settings.preset == CUSTOM,
                "newdoc.preset_custom",
            ),
        );
    });
    if let Some(name) = chosen {
        st.discard_pending_dimensions(ui.ctx());
        // Unlike paper sizes, destination presets also set the resolution.
        crate::ui::chrome::discard_pending_number(ui.ctx(), "newdoc_dpi");
        st.apply_preset(&name);
        crate::app::set_pixel_dpi(st.settings.values.dpi);
    }
    tip(
        ui,
        combo_rect,
        "newdoc_preset",
        &crate::ui::tips::keyed("newdoc.preset"),
    );
    // The preset menu: three bold dots.
    let r = egui::Rect::from_min_size(menu_at, egui::vec2(24.0, crate::ui::chrome::FIELD_H));
    let resp = ui
        .interact(r, egui::Id::new("newdoc_preset_menu"), egui::Sense::click())
        .rich_tip(crate::ui::tips::keyed("newdoc.preset_menu"));
    if resp.hovered() {
        ui.painter()
            .rect_filled(r, 0.0, crate::theme::Tokens::tool_hover());
    }
    for i in -1..=1 {
        ui.painter().circle_filled(
            r.center() + egui::vec2(i as f32 * 6.0, 0.0),
            2.0,
            egui::Color32::from_gray(40),
        );
    }
    egui::Popup::menu(&resp)
        .id(egui::Id::new("newdoc_preset_menu_popup"))
        .style(crate::ui::menus::menu_popup_style)
        .show(|ui| {
            crate::ui::menus::body(ui, |ui| {
                if crate::ui::menus::item(ui, "newdoc.save_preset", "", true) {
                    st.saving_preset = Some(String::new());
                }
                let saved = st.settings.selected_saved_index().is_some();
                if crate::ui::menus::item(ui, "newdoc.delete_preset", "", saved) {
                    st.settings.delete_saved_preset();
                }
            })
        });
}

fn dimensions(
    ui: &mut Ui,
    st: &mut NewDocState,
    body: egui::Rect,
    top: f32,
    saved: &[crate::settings::PageSizePreset],
) {
    use crate::ui::chrome::{self, FIELD_H, ROW_PITCH};
    let units = st.units();
    let at = |x: f32, y: f32| body.min + egui::vec2(x, y);
    let field =
        |x: f32, y: f32, w: f32| egui::Rect::from_min_size(at(x, y), egui::vec2(w, FIELD_H));
    let label = |ui: &mut Ui, y: f32, key: &str| {
        chrome::label_right(ui, body.left() + LABEL_RIGHT, at(0.0, y + 14.0).y, &tr(key));
    };
    let mut y = top;
    // Page size.
    label(ui, y, "newdoc.page_size");
    let mut pick = None;
    let shown = if st.settings.values.page_size == CUSTOM {
        tr("newdoc.preset_custom")
    } else {
        st.settings.values.page_size.clone()
    };
    chrome::combo(
        ui,
        "newdoc_page_size",
        field(FIELD_X, y, WIDE),
        shown,
        |ui| {
            pick = crate::ui::dialogs::paper_preset_menu(ui, &st.settings.values.page_size, saved);
        },
    );
    if let Some((n, s)) = pick {
        st.discard_pending_dimensions(ui.ctx());
        st.set_page_size(&n, s);
    }
    tip(
        ui,
        field(FIELD_X, y, WIDE),
        "newdoc_page_size",
        &crate::ui::tips::keyed("newdoc.page_size"),
    );
    y += ROW_PITCH;
    // The dialog opens with Width taking the keyboard, and Tab goes from
    // Width straight to Height (Shift+Tab back), past the units, so a
    // page size is typed without the mouse (#3886).
    let (width_box, height_box) = (
        chrome::number_edit_id("newdoc_width"),
        chrome::number_edit_id("newdoc_height"),
    );
    // Retry after the window's sizing pass. Once Width held focus, let
    // controls drawn before it (including Save Preset's OK) take it.
    if st.focus_width {
        if ui.memory(|m| m.has_focus(width_box) || m.had_focus_last_frame(width_box)) {
            st.focus_width = false;
        } else {
            ui.memory_mut(|m| m.request_focus(width_box));
        }
    }
    // The key's own modifiers, as egui moves the focus by them.
    let (tab, shift_tab) = ui.input(|i| {
        i.events.iter().fold((false, false), |(t, st), e| match e {
            egui::Event::Key {
                key: egui::Key::Tab,
                pressed: true,
                modifiers,
                ..
            } => (t || !modifiers.any(), st || modifiers.shift_only()),
            _ => (t, st),
        })
    });
    ui.memory_mut(|m| {
        let to = if tab && m.has_focus(width_box) {
            Some(height_box)
        } else if shift_tab && m.has_focus(height_box) {
            Some(width_box)
        } else {
            None
        };
        if let Some(to) = to {
            m.move_focus(egui::FocusDirection::None);
            m.request_focus(to);
        }
    });
    // Width and the units.
    label(ui, y, "newdoc.width");
    if length(
        ui,
        "newdoc_width",
        field(FIELD_X, y, NUMBER_W),
        &mut st.settings.values.width_mm,
        units,
    ) {
        st.match_page_size(saved);
    }
    tip(
        ui,
        field(FIELD_X, y, NUMBER_W),
        "newdoc_width",
        &crate::ui::tips::keyed("newdoc.width"),
    );
    let mut u = units;
    chrome::combo(
        ui,
        "newdoc_units",
        field(300.0, y, 123.0),
        u.label(),
        |ui| {
            for x in Units::ALL {
                ui.selectable_value(&mut u, x, x.label());
            }
        },
    );
    tip(
        ui,
        field(300.0, y, 123.0),
        "newdoc_units",
        &crate::ui::tips::keyed("newdoc.units"),
    );
    if u != units {
        st.settings.values.units = u.id().into();
        st.settings.refresh_preset();
    }
    y += ROW_PITCH;
    // Height.
    label(ui, y, "newdoc.height");
    if length(
        ui,
        "newdoc_height",
        field(FIELD_X, y, NUMBER_W),
        &mut st.settings.values.height_mm,
        units,
    ) {
        st.match_page_size(saved);
    }
    tip(
        ui,
        field(FIELD_X, y, NUMBER_W),
        "newdoc_height",
        &crate::ui::tips::keyed("newdoc.height"),
    );
    y += ROW_PITCH;
    // Orientation.
    label(ui, y, "newdoc.orientation");
    let landscape = st.settings.values.width_mm > st.settings.values.height_mm;
    if orientation_button(ui, field(FIELD_X, y, FIELD_H), false, !landscape)
        .rich_tip(tr("dialog.portrait"))
        .clicked()
        && landscape
    {
        st.discard_pending_dimensions(ui.ctx());
        std::mem::swap(
            &mut st.settings.values.width_mm,
            &mut st.settings.values.height_mm,
        );
        st.settings.refresh_preset();
    }
    if orientation_button(ui, field(FIELD_X + 33.0, y, FIELD_H), true, landscape)
        .rich_tip(tr("dialog.landscape"))
        .clicked()
        && !landscape
    {
        st.discard_pending_dimensions(ui.ctx());
        std::mem::swap(
            &mut st.settings.values.width_mm,
            &mut st.settings.values.height_mm,
        );
        st.settings.refresh_preset();
    }
    y += ROW_PITCH;
    // Resolution: a list of the usual ones that also takes a typed value.
    label(ui, y, "newdoc.resolution");
    let v = &mut st.settings.values;
    let mut dpi = v.dpi;
    if let Some(d) = chrome::number_field(
        ui,
        "newdoc_dpi",
        field(FIELD_X, y, NUMBER_W - 22.0),
        dpi,
        0,
        "",
        36.0..=10000.0,
    ) {
        dpi = d;
    }
    chrome::combo(
        ui,
        "newdoc_dpi_list",
        field(FIELD_X + NUMBER_W - 23.0, y, 23.0),
        "",
        |ui| {
            for r in RESOLUTIONS {
                if ui
                    .selectable_value(&mut dpi, r, format!("{}", r as i64))
                    .clicked()
                {
                    chrome::discard_pending_number(ui.ctx(), "newdoc_dpi");
                }
            }
        },
    );
    tip(
        ui,
        field(FIELD_X, y, NUMBER_W),
        "newdoc_dpi",
        &crate::ui::tips::keyed("newdoc.resolution"),
    );
    chrome::label_at(
        ui,
        at(FIELD_X + NUMBER_W + 6.0, y + 14.0),
        &tr("newdoc.dpi"),
    );
    if dpi != v.dpi && dpi > 0.0 {
        st.set_resolution(dpi, saved);
        crate::app::set_pixel_dpi(dpi);
    }
}

/// The file of the CMYK profile `name` when it is installed here.
fn cmyk_profile_file(
    name: &str,
    found: &[FoundProfile],
) -> Option<tracedraw_core::DocumentProfile> {
    let p = found
        .iter()
        .find(|p| p.space == Space::Cmyk && p.name == name)?;
    let data = crate::files::read(std::path::Path::new(&p.path)).ok()?;
    tracedraw_core::icc::Profile::parse(&data).ok()?;
    Some(tracedraw_core::DocumentProfile::new(name.to_string(), data))
}

/// The choices of a profile list: the current one, the built-in ones,
/// then those of `space` installed on this computer.
fn profile_choices(
    current: &str,
    builtin: &[&str],
    found: &[FoundProfile],
    space: Space,
) -> Vec<String> {
    std::iter::once(current)
        .chain(builtin.iter().copied())
        .chain(
            found
                .iter()
                .filter(|p| p.space == space)
                .map(|p| p.name.as_str()),
        )
        .map(String::from)
        .collect()
}

fn color_settings(ui: &mut Ui, st: &mut NewDocState, body: egui::Rect, top: f32) {
    use crate::ui::chrome::{self, FIELD_H, ROW_PITCH};
    let at = |x: f32, y: f32| body.min + egui::vec2(x, y);
    let found = st
        .found
        .get_or_insert_with(crate::color_policy::system_profiles);
    let s = &mut st.settings;
    let rgb = profile_choices(&s.rgb_profile, &["sRGB IEC61966-2.1"], found, Space::Rgb);
    let cmyk = profile_choices(
        &s.cmyk_profile,
        &["Generic CMYK (open)"],
        found,
        Space::Cmyk,
    );
    let gray = profile_choices(&s.gray_profile, &GRAY_PROFILES, found, Space::Gray);
    let intents = INTENTS.map(String::from);
    let rows: [(&str, &str, &mut String, &[String]); 4] = [
        ("newdoc_rgb", "newdoc.rgb_profile", &mut s.rgb_profile, &rgb),
        (
            "newdoc_cmyk",
            "newdoc.cmyk_profile",
            &mut s.cmyk_profile,
            &cmyk,
        ),
        (
            "newdoc_gray",
            "newdoc.gray_profile",
            &mut s.gray_profile,
            &gray,
        ),
        ("newdoc_intent", "newdoc.intent", &mut s.intent, &intents),
    ];
    for (i, (id, key, value, options)) in rows.into_iter().enumerate() {
        let y = top + i as f32 * ROW_PITCH;
        chrome::label_right(ui, body.left() + LABEL_RIGHT, at(0.0, y + 14.0).y, &tr(key));
        let rect = egui::Rect::from_min_size(at(FIELD_X, y), egui::vec2(WIDE, FIELD_H));
        chrome::combo(ui, id, rect, value.clone(), |ui| {
            let mut seen: Vec<&String> = Vec::new();
            for o in options {
                if seen.contains(&o) {
                    continue;
                }
                seen.push(o);
                ui.selectable_value(value, o.clone(), o);
            }
        });
        tip(ui, rect, id, &crate::ui::tips::keyed(key));
    }
}

/// The tip over a field drawn at `rect` (its box, arrows and list).
fn tip(ui: &mut Ui, rect: egui::Rect, id: &str, tip: &str) {
    crate::ui::tips::cover(ui, rect, egui::Id::new((id, "tip")), tip);
}

/// Show millimetre precision without trailing zeros only when the
/// usual one decimal place would turn a large-unit length into zero.
fn length_decimals(units: Units, value: f64) -> usize {
    if units == Units::Pixels {
        return 0;
    }
    if !(value > 0.0 && value < 0.05) {
        return 1;
    }
    let precision = match units {
        Units::Feet | Units::Yards | Units::Meters => 3,
        Units::Kilometers => 6,
        Units::Miles => 7,
        _ => return 1,
    };
    crate::ui::field::format_number(value, false, 1, Some(precision))
        .split_once('.')
        .map_or(1, |(_, digits)| digits.len())
}

/// A length field in the drawing units with its spin arrows; true when
/// edited.
fn length(ui: &mut Ui, id: &str, rect: egui::Rect, mm: &mut f64, units: Units) -> bool {
    let v = units.from_mm(*mm);
    let decimals = length_decimals(units, v);
    let step = if units == Units::Pixels { 1.0 } else { 0.1 };
    match crate::ui::chrome::spin_field_with_unit(
        ui,
        id,
        rect,
        v,
        decimals,
        units.short(),
        step,
        units.from_mm(MIN_PAGE_MM)..=1.0e7,
        Some(units.mm()),
    ) {
        Some(nv) => {
            *mm = units.to_mm(nv).max(MIN_PAGE_MM);
            true
        }
        None => false,
    }
}

/// Portrait or landscape button: a small page outline, framed when it is
/// the page's orientation.
fn orientation_button(
    ui: &mut Ui,
    rect: egui::Rect,
    landscape: bool,
    selected: bool,
) -> egui::Response {
    let id = egui::Id::new(("newdoc_orientation", landscape));
    let resp = ui.interact(rect, id, egui::Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect(
            rect,
            0.0,
            egui::Color32::WHITE,
            egui::Stroke::new(1.0, crate::theme::Tokens::control_border()),
            egui::StrokeKind::Inside,
        );
    } else if resp.hovered() {
        painter.rect_filled(rect, 0.0, crate::theme::Tokens::tool_hover());
    }
    let size = if landscape {
        egui::vec2(16.0, 12.0)
    } else {
        egui::vec2(10.0, 16.0)
    };
    let page = egui::Rect::from_center_size(rect.center(), size);
    painter.rect_stroke(
        page,
        0.0,
        egui::Stroke::new(1.0, page_outline(selected)),
        egui::StrokeKind::Inside,
    );
    resp
}

/// The colour of the small page an orientation button draws: dark on the
/// white of the chosen one, the text colour on the panel for the other,
/// so that one shows in the dark themes too; it was dark on the dark
/// panel and looked switched off (#6348).
fn page_outline(selected: bool) -> egui::Color32 {
    if selected {
        egui::Color32::from_gray(40)
    } else {
        crate::theme::Tokens::text()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The orientation button not chosen shows its page against the
    /// panel in every theme (#6348): in the dark ones its page was dark on
    /// dark.
    #[test]
    fn the_orientation_not_chosen_shows_in_every_theme() {
        use crate::theme::{set_theme, Theme, Tokens};
        let light = |c: egui::Color32| {
            (0.2126 * f32::from(c.r()) + 0.7152 * f32::from(c.g()) + 0.0722 * f32::from(c.b()))
                / 255.0
        };
        for theme in [Theme::Light, Theme::MediumLight, Theme::MediumDark, Theme::Dark] {
            set_theme(theme);
            let (page, panel) = (page_outline(false), Tokens::panel());
            assert!(
                (light(page) - light(panel)).abs() >= 0.35,
                "{theme:?}: page {page:?} on panel {panel:?}"
            );
            let chosen = page_outline(true);
            assert!(light(egui::Color32::WHITE) - light(chosen) >= 0.5, "{theme:?}");
        }
        set_theme(Theme::Light);
    }

    /// Color settings opens as it was left, and the choice survives the
    /// settings file (#4058).
    #[test]
    fn color_settings_open_is_remembered() {
        let st = NewDocState::from_settings(&NewDocSettings::default(), "A".into());
        assert!(!st.color_settings_open);
        let saved = NewDocSettings {
            color_settings_open: true,
            ..NewDocSettings::default()
        };
        let back: NewDocSettings =
            serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        let st = NewDocState::from_settings(&back, "B".into());
        assert!(st.color_settings_open);
    }

    /// The dialog opens with Width taking the keyboard, its number
    /// selected; Tab goes straight to Height, its number selected too,
    /// so a page size is typed without the mouse (#3886).
    #[test]
    fn tab_goes_from_width_straight_to_height() {
        let ctx = crate::theme::ui_context();
        let mut app = App::headless();
        let mut st = NewDocState::from_settings(&NewDocSettings::default(), "Untitled".into());
        st.settings.values.units = Units::Millimeters.id().into();
        let mut close = false;
        let tab = |modifiers| egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let mut frame = |app: &mut App, st: &mut NewDocState, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400.0, 900.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                new_document_dialog(app, &ui.ctx().clone(), st, &mut close)
            });
            out.textures_delta.clear();
        };
        let width_box = crate::ui::chrome::number_edit_id("newdoc_width");
        let height_box = crate::ui::chrome::number_edit_id("newdoc_height");
        frame(&mut app, &mut st, Vec::new());
        frame(&mut app, &mut st, Vec::new());
        assert!(
            ctx.memory(|m| m.has_focus(width_box)),
            "Width has the keyboard"
        );
        frame(&mut app, &mut st, vec![egui::Event::Text("200".into())]);
        frame(&mut app, &mut st, vec![tab(egui::Modifiers::NONE)]);
        frame(&mut app, &mut st, Vec::new());
        assert!(ctx.memory(|m| m.has_focus(height_box)), "one Tab: Height");
        let width = st.settings.values.width_mm;
        assert!((width - 200.0).abs() < 1e-6, "{width}");
        frame(&mut app, &mut st, vec![egui::Event::Text("400".into())]);
        frame(&mut app, &mut st, vec![tab(egui::Modifiers::SHIFT)]);
        frame(&mut app, &mut st, Vec::new());
        assert!(
            ctx.memory(|m| m.has_focus(width_box)),
            "Shift+Tab: back to Width"
        );
        let height = st.settings.values.height_mm;
        assert!((height - 400.0).abs() < 1e-6, "{height}");
    }

    fn wizard_frame(
        ctx: &Context,
        app: &mut App,
        st: &mut NewDocState,
        events: Vec<egui::Event>,
    ) -> bool {
        wizard_output(ctx, app, st, events).0
    }

    fn wizard_output(
        ctx: &Context,
        app: &mut App,
        st: &mut NewDocState,
        events: Vec<egui::Event>,
    ) -> (bool, egui::FullOutput) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1400.0, 900.0),
            )),
            events,
            ..Default::default()
        };
        let mut close = false;
        let mut out = ctx.run_ui(input, |ui| new_document_dialog(app, ui.ctx(), st, &mut close));
        out.textures_delta.clear();
        (close, out)
    }

    fn press(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn escape_discards_uncommitted_width_before_the_next_drawing() {
        use crate::ui::chrome::number_edit_id;
        use crate::ui::dialogs::{self, Dialog};
        use egui::{Event, Key, Modifiers};

        let ctx = crate::theme::ui_context();
        let mut app = App::headless();
        app.show_welcome = false;
        app.settings.show_new_document_dialog = true;
        app.settings.new_document = NewDocSettings::default();
        app.settings.new_document.values.units = Units::Millimeters.id().into();
        let drawings = app.docs.len();
        let width = number_edit_id("newdoc_width");
        let height = number_edit_id("newdoc_height");
        let frame = |app: &mut App, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400., 900.),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                app.keyboard(ui.ctx());
                dialogs::show(app, ui.ctx());
            });
            out.textures_delta.clear();
        };
        let open = |app: &mut App| {
            app.request_new_document();
            frame(app, vec![]);
            frame(app, vec![]);
            assert!(ctx.memory(|m| m.has_focus(width)));
        };

        open(&mut app);
        frame(&mut app, vec![Event::Text("187".into())]);
        assert!(ctx.memory(|m| m.has_focus(width)));
        let buffer = egui::Id::new(("newdoc_width", "number_text"));
        assert!(ctx.data(|d| {
            d.get_temp::<(f64, f64, String, bool)>(buffer)
                .is_some_and(|(_, _, text, edited)| edited && text == "187")
        }));
        frame(&mut app, vec![press(Key::Escape, Modifiers::NONE)]);
        assert!(matches!(app.dialog, Dialog::None));
        assert_eq!(app.docs.len(), drawings);
        assert_eq!(app.settings.new_document.values.width_mm, 210.);
        assert!(app.settings.new_document.recent_sizes.is_empty());
        open(&mut app);
        frame(&mut app, vec![press(Key::Tab, Modifiers::NONE)]);
        frame(&mut app, vec![]);
        assert!(ctx.memory(|m| m.has_focus(height)));
        let Dialog::NewDocument(st) = &app.dialog else {
            panic!("the new drawing should still be open");
        };
        assert_eq!(st.settings.values.width_mm, 210.);
        frame(&mut app, vec![press(Key::Tab, Modifiers::SHIFT)]);
        frame(&mut app, vec![]);
        frame(&mut app, vec![Event::Text("193".into())]);
        frame(&mut app, vec![press(Key::Enter, Modifiers::NONE)]);
        assert!(matches!(app.dialog, Dialog::None));
        assert_eq!(app.docs.len(), drawings + 1);
        assert_eq!(app.page_size().width, 193.);
        assert_eq!(app.settings.new_document.recent_sizes[0][0], 193.);
    }

    #[test]
    fn only_choices_that_set_resolution_replace_pending_dpi() {
        use crate::ui::chrome::number_edit_id;
        use egui::accesskit::{Action, ActionRequest, Role, TreeId};
        use egui::Event;

        let choose = |shown: &str, choice: &str| {
            let ctx = crate::theme::ui_context();
            ctx.enable_accesskit();
            let mut app = App::headless();
            let mut st = NewDocState::from_settings(&NewDocSettings::default(), "DPI".into());
            let mut frame = |events| {
                wizard_output(&ctx, &mut app, &mut st, events)
                    .1
                    .platform_output
                    .accesskit_update
                    .unwrap()
            };
            let request = |action, target_node| {
                Event::AccessKitActionRequest(ActionRequest {
                    action,
                    target_node,
                    target_tree: TreeId::ROOT,
                    data: None,
                })
            };
            frame(vec![]);
            let opened = frame(vec![]);
            let width = number_edit_id("newdoc_width").accesskit_id();
            assert_eq!(opened.focus, width);
            // Let the wizard observe its initial Width focus before DPI
            // takes it. Changing memory between frames skips that step.
            let dpi = number_edit_id("newdoc_dpi");
            let focused = frame(vec![request(Action::Focus, dpi.accesskit_id())]);
            assert_eq!(focused.focus, dpi.accesskit_id());
            let tree = frame(vec![Event::Text("600".into())]);
            assert_eq!(tree.focus, dpi.accesskit_id());
            assert!(tree
                .nodes
                .iter()
                .any(|(id, n)| *id == dpi.accesskit_id() && n.value() == Some("600")));
            let list = tree
                .nodes
                .iter()
                .find(|(_, n)| n.role() == Role::ComboBox && n.value() == Some(shown))
                .expect("wizard list")
                .0;
            frame(vec![request(Action::Click, list)]);
            let tree = frame(vec![]);
            let row = tree
                .nodes
                .iter()
                .find(|(_, n)| n.role() == Role::Button && n.label() == Some(choice))
                .expect("list row")
                .0;
            // Accessibility clicks can leave the keyboard in the DPI box.
            // Commit the pending edit only after choosing the row.
            assert_eq!(tree.focus, dpi.accesskit_id());
            let selected = frame(vec![request(Action::Click, row)]);
            if choice == Destination::Web.label() {
                assert!(selected
                    .nodes
                    .iter()
                    .any(|(id, n)| *id == width && n.value() == Some("1920 px")));
            }
            let bleed = number_edit_id("newdoc_bleed").accesskit_id();
            let moved = frame(vec![request(Action::Focus, bleed)]);
            assert_eq!(moved.focus, bleed);
            // Bleed is drawn after DPI. Let DPI observe its focus loss.
            frame(vec![]);
            st.settings.values
        };
        crate::i18n::with_thread_language("en", || {
            let preset = Destination::Default.label();
            for dest in [Destination::Web, Destination::Rgb] {
                assert_eq!(choose(&preset, &dest.label()), dest.values());
            }
            assert_eq!(choose("", "150").dpi, 150.);
            // The resolution list can also reselect the original value.
            assert_eq!(choose("", "300").dpi, 300.);
            let paper = choose("A4", "A3");
            assert_eq!(paper.page_size, "A3");
            assert_eq!(paper.dpi, 600.);
        });
    }

    #[test]
    fn typed_units_reach_the_created_page_bleed_and_recent_size() {
        use egui::{Event, Key, Modifiers};
        let ctx = crate::theme::ui_context();
        let mut app = App::headless();
        let mut st = NewDocState::from_settings(&NewDocSettings::default(), "Mixed".into());
        st.apply_preset(&PresetChoice::BuiltIn(Destination::Web));
        let mut frame = |events| wizard_frame(&ctx, &mut app, &mut st, events);
        frame(vec![]);
        frame(vec![]);
        frame(vec![Event::Text("2 in".into())]);
        frame(vec![press(Key::Tab, Modifiers::NONE)]);
        frame(vec![]);
        frame(vec![Event::Text("4 cm".into())]);
        frame(vec![press(Key::Tab, Modifiers::SHIFT)]);
        frame(vec![]);
        let bleed = crate::ui::chrome::number_edit_id("newdoc_bleed");
        ctx.memory_mut(|m| m.request_focus(bleed));
        frame(vec![]);
        assert!(ctx.memory(|m| m.has_focus(bleed)));
        frame(vec![Event::Text("0.125 in".into())]);
        assert!(frame(vec![press(Key::Enter, Modifiers::NONE)]));
        assert_eq!(app.units, Units::Pixels);
        assert_eq!(app.doc().metadata.resolution_dpi, 72.);
        let size = app.page_size();
        assert!((size.width - 50.8).abs() < 1e-9);
        assert!((size.height - 40.).abs() < 1e-9);
        assert!((app.doc().metadata.bleed - 3.175).abs() < 1e-9);
        assert_eq!(
            app.settings.new_document.recent_sizes[0],
            [size.width, size.height]
        );
    }

    #[test]
    fn leaving_an_untouched_inch_field_preserves_paper_and_recalled_precision() {
        use egui::{Key, Modifiers};
        let ctx = crate::theme::ui_context();
        let mut app = App::headless();
        let mut st = NewDocState::from_settings(&NewDocSettings::default(), "Trim".into());
        st.settings.values.units = Units::Inches.id().into();
        let recent = [123.456, 98.765];
        st.settings.recent_sizes.push(recent);
        let mut frame = |st: &mut NewDocState, events| wizard_frame(&ctx, &mut app, st, events);
        frame(&mut st, vec![]);
        frame(&mut st, vec![]);
        frame(&mut st, vec![press(Key::Tab, Modifiers::NONE)]);
        assert_eq!(st.settings.values.width_mm, 210.);
        assert_eq!(st.settings.values.page_size, "A4");
        // Choosing a recent size replaces the pending height as well.
        frame(&mut st, vec![egui::Event::Text("22 in".into())]);
        st.recall_size(recent, &[]);
        frame(&mut st, vec![press(Key::Tab, Modifiers::SHIFT)]);
        assert_eq!(st.settings.values.height_mm, recent[1]);
        assert!(frame(&mut st, vec![press(Key::Enter, Modifiers::NONE)]));
        assert_eq!(app.page_size(), Size::new(recent[0], recent[1]));
        assert_eq!(app.settings.new_document.recent_sizes, vec![recent]);
    }

    #[test]
    fn explicitly_retyping_the_displayed_inches_changes_the_page() {
        let ctx = crate::theme::ui_context();
        let mut app = App::headless();
        let mut st = NewDocState::from_settings(&NewDocSettings::default(), "Trim".into());
        st.settings.values.units = Units::Inches.id().into();
        let mut frame = |events| wizard_frame(&ctx, &mut app, &mut st, events);
        frame(vec![]);
        frame(vec![]);
        let shown = crate::ui::chrome::format_number(8.3, 1, Units::Inches.short());
        frame(vec![egui::Event::Text(shown)]);
        assert!(frame(vec![press(egui::Key::Enter, egui::Modifiers::NONE)]));
        assert!((app.page_size().width - 210.82).abs() < 1e-9);
    }

    #[test]
    fn large_units_keep_small_dimensions_visible_without_extra_trailing_zeros() {
        let km = Units::Kilometers;
        let value = km.from_mm(210.);
        assert_eq!(
            crate::ui::chrome::format_number(value, length_decimals(km, value), km.short()),
            "0.00021 km"
        );
        assert_eq!(length_decimals(km, km.from_mm(1.)), 6);
        assert_eq!(length_decimals(Units::Meters, 0.21), 1);
        assert_eq!(length_decimals(Units::Millimeters, 0.01), 1);
        assert_eq!(length_decimals(Units::Pixels, 300.), 0);
    }

    #[test]
    fn page_dimensions_use_a_one_millimetre_minimum_and_allow_zero_bleed() {
        use egui::{Event, Key, Modifiers};
        for unit in [
            Units::Kilometers,
            Units::Miles,
            Units::Millimeters,
            Units::Inches,
        ] {
            let ctx = crate::theme::ui_context();
            let mut app = App::headless();
            let mut st = NewDocState::from_settings(&NewDocSettings::default(), "Trim".into());
            st.settings.values.units = unit.id().into();
            st.recall_size([100., 70.], &[]);
            st.settings.bleed_mm = 3.;
            let mut frame = |events| wizard_frame(&ctx, &mut app, &mut st, events);
            frame(vec![]);
            frame(vec![]);
            frame(vec![Event::Text("210 mm".into())]);
            frame(vec![press(Key::Tab, Modifiers::NONE)]);
            frame(vec![]);
            frame(vec![Event::Text("0.5 mm".into())]);
            frame(vec![press(Key::Tab, Modifiers::SHIFT)]);
            frame(vec![]);
            let bleed = crate::ui::chrome::number_edit_id("newdoc_bleed");
            ctx.memory_mut(|m| m.request_focus(bleed));
            frame(vec![]);
            frame(vec![Event::Text("0".into())]);
            assert!(frame(vec![press(Key::Enter, Modifiers::NONE)]));
            let saved = &app.settings.new_document;
            let size = app.page_size();
            assert!((size.width - 210.).abs() < 1e-9, "{unit:?}");
            assert!((size.height - 1.).abs() < 1e-9, "{unit:?}");
            assert_eq!(saved.values.width_mm, size.width);
            assert_eq!(saved.values.height_mm, size.height);
            assert_eq!(saved.recent_sizes[0], [size.width, size.height]);
            assert_eq!(app.doc().metadata.bleed, 0.);
        }
    }

    #[test]
    fn build_makes_the_pages_size_resolution_and_colour_mode() {
        let mut s = NewDocSettings {
            pages: 3,
            ..Default::default()
        };
        s.values.rgb = true;
        s.values.dpi = 150.0;
        let doc = s.build("Poster".into());
        assert_eq!(doc.title, "Poster");
        assert_eq!(doc.pages.len(), 3);
        assert!((doc.pages[2].size.width - 210.0).abs() < 1e-9);
        assert_eq!(doc.metadata.resolution_dpi, 150.0);
        assert_eq!(
            doc.metadata.primary_color_mode,
            tracedraw_core::document::PrimaryColorMode::Rgb
        );
    }

    #[test]
    fn the_profile_lists_offer_the_installed_profiles() {
        // #1033: profiles installed here are listed by their colour space.
        let found = vec![
            FoundProfile {
                name: "Coated FOGRA39".into(),
                path: "fogra39.icc".into(),
                space: Space::Cmyk,
            },
            FoundProfile {
                name: "Adobe RGB (1998)".into(),
                path: "adobergb.icc".into(),
                space: Space::Rgb,
            },
        ];
        let cmyk = profile_choices(
            "Generic CMYK (open)",
            &["Generic CMYK (open)"],
            &found,
            Space::Cmyk,
        );
        assert!(cmyk.iter().any(|n| n == "Coated FOGRA39"), "{cmyk:?}");
        assert!(!cmyk.iter().any(|n| n == "Adobe RGB (1998)"), "{cmyk:?}");
        let rgb = profile_choices(
            "sRGB IEC61966-2.1",
            &["sRGB IEC61966-2.1"],
            &found,
            Space::Rgb,
        );
        assert!(rgb.iter().any(|n| n == "Adobe RGB (1998)"), "{rgb:?}");
        // A profile that is not installed carries no file.
        assert!(cmyk_profile_file("Coated FOGRA39", &[]).is_none());
    }

    #[test]
    fn build_names_the_chosen_profiles() {
        let s = NewDocSettings {
            gray_profile: "Gray Gamma 2.2".into(),
            ..Default::default()
        };
        let doc = s.build("U".into());
        assert_eq!(doc.metadata.gray_profile, "Gray Gamma 2.2");
        assert_eq!(doc.metadata.cmyk_profile, "Generic CMYK (open)");
    }

    #[test]
    fn editing_a_value_turns_the_preset_into_custom() {
        let mut st = NewDocState::from_settings(&NewDocSettings::default(), "Untitled-1".into());
        assert_eq!(st.settings.preset, "default");
        st.settings.values.dpi = 600.0;
        st.settings.refresh_preset();
        assert_eq!(st.settings.preset, CUSTOM);
        st.apply_preset(&PresetChoice::BuiltIn(Destination::Web));
        assert_eq!(st.settings.values.units, "px");
        assert!(st.settings.values.rgb);
        assert_eq!(st.settings.values.dpi, 72.0);
        st.settings.refresh_preset();
        assert_eq!(st.settings.preset, "web");
    }

    #[test]
    fn page_sizes_keep_the_orientation_and_typed_sizes_find_their_name() {
        let mut st = NewDocState::from_settings(&NewDocSettings::default(), "U".into());
        let v = &mut st.settings.values;
        std::mem::swap(&mut v.width_mm, &mut v.height_mm);
        st.set_page_size("A3", tracedraw_core::document::paper::A3);
        assert!((st.settings.values.width_mm - 420.0).abs() < 1e-9);
        st.settings.values.width_mm = 279.4;
        st.settings.values.height_mm = 215.9;
        st.match_page_size(&[]);
        assert_eq!(st.settings.values.page_size, "Letter");
        st.settings.values.width_mm = 100.0;
        st.match_page_size(&[]);
        assert_eq!(st.settings.values.page_size, CUSTOM);
    }

    #[test]
    fn tiny_pixel_pages_remember_the_created_size_without_rounding_live_dpi_changes() {
        let mut app = App::headless();
        let mut st = NewDocState::from_settings(&NewDocSettings::default(), "Card".into());
        st.settings.values.units = Units::Pixels.id().into();
        st.settings.values.dpi = 300.;
        st.recall_size([4., 16.], &[]);
        st.set_resolution(2400., &[]);
        assert_eq!(st.settings.values.width_mm, 0.5);
        create(&mut app, &st);
        let saved = &app.settings.new_document;
        assert_eq!(app.page_size(), Size::new(1., 2.));
        assert_eq!(saved.values.width_mm, 1.);
        assert_eq!(saved.values.height_mm, 2.);
        assert_eq!(saved.recent_sizes[0], [1., 2.]);
        st.set_resolution(300., &[]);
        assert_eq!(st.settings.values.width_mm, 4.);
        assert_eq!(st.settings.values.height_mm, 16.);
    }

    #[test]
    fn pixel_resolution_matches_the_paper_used_for_creation_and_history() {
        let mut app = App::headless();
        let mut st = NewDocState::from_settings(&NewDocSettings::default(), "Card".into());
        let saved = [crate::settings::PageSizePreset {
            name: "Card".into(),
            width_mm: 157.5,
            height_mm: 222.75,
        }];
        st.settings.values.units = Units::Pixels.id().into();
        st.recall_size([297., 210.], &saved);
        assert_eq!(st.settings.values.page_size, "A4");
        st.set_resolution(400., &saved);
        assert_eq!(st.settings.values.page_size, "Card");
        create(&mut app, &st);
        assert_eq!(app.doc().metadata.resolution_dpi, 400.);
        assert_eq!(app.page_size().width, 222.75);
        assert_eq!(app.page_size().height, 157.5);
        assert_eq!(app.settings.new_document.recent_sizes, vec![[222.75, 157.5]]);
        st.set_resolution(300., &saved);
        assert_eq!(st.settings.values.page_size, "A4");
        st.settings.values.units = Units::Millimeters.id().into();
        st.set_resolution(400., &saved);
        assert_eq!(st.settings.values.width_mm, 297.);
        assert_eq!(st.settings.values.page_size, "A4");
    }

    #[test]
    fn wizard_remembers_created_sizes_without_overwriting_other_fields() {
        let mut app = App::headless();
        let old: NewDocSettings = serde_json::from_str("{}").unwrap();
        assert!(old.recent_sizes.is_empty());
        assert_eq!(old.bleed_mm, 0.0);
        let mut st = NewDocState::from_settings(&old, "Cards".into());
        st.set_page_size("A3", Size::new(297., 420.));
        st.settings.pages = 3;
        st.settings.bleed_mm = 3.5;
        create(&mut app, &st);
        assert_eq!(app.doc().metadata.bleed, 3.5);
        assert_eq!(app.doc().pages[2].size.width, 297.);
        let json = serde_json::to_string(&app.settings.new_document).unwrap();
        let mut loaded: NewDocSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.recent_sizes, vec![[297., 420.]]);
        for w in [123., 124., 125., 126., 124.] {
            loaded.remember_size(Size::new(w, 90.));
        }
        assert_eq!(loaded.recent_sizes.len(), 4);
        assert_eq!(loaded.recent_sizes[3], [123., 90.]);
        st.recall_size(loaded.recent_sizes[0], &[]);
        assert_eq!(st.settings.preset, CUSTOM);
        create(&mut app, &st);
        assert_eq!(app.doc().pages.len(), 3);
        assert_eq!(app.doc().metadata.bleed, 3.5);
        assert_eq!(app.page_size().width, 124.);
        assert_eq!(app.page_size().height, 90.);
    }

    // Press Enter on a real widget without launching the system browser.
    fn press_enter(app: &mut App, st: &mut NewDocState, label: Option<&str>) -> (bool, bool) {
        let ctx = crate::theme::ui_context();
        ctx.enable_accesskit();
        let focus_width = st.focus_width;
        let mut help = false;
        let mut close = false;
        let mut frame = |events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400., 900.),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                dialog_with_help(app, ui.ctx(), st, &mut close, |_| help = true)
            });
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        frame(vec![]);
        let tree = frame(vec![]);
        if let Some(label) = label {
            use egui::accesskit::Role;
            if focus_width {
                let width = crate::ui::chrome::number_edit_id("newdoc_width");
                assert_eq!(tree.focus, width.accesskit_id());
            }
            // Save Preset has its own OK button above the dialog's.
            let target = tree
                .nodes
                .iter()
                .filter(|(_, n)| {
                    matches!(n.role(), Role::Button | Role::CheckBox) && n.label() == Some(label)
                })
                .filter_map(|(id, n)| Some((*id, n.bounds()?.y0)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .expect("dialog control")
                .0;
            let focused = frame(vec![egui::Event::AccessKitActionRequest(
                egui::accesskit::ActionRequest {
                    action: egui::accesskit::Action::Focus,
                    target_node: target,
                    target_tree: egui::accesskit::TreeId::ROOT,
                    data: None,
                },
            )]);
            assert_eq!(focused.focus, target);
        } else if focus_width {
            let width = crate::ui::chrome::number_edit_id("newdoc_width");
            assert!(ctx.memory(|m| m.has_focus(width)));
            frame(vec![egui::Event::Text("187".into())]);
        } else {
            assert!(ctx.memory(|m| m.focused().is_none()));
        }
        frame(vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        (close, help)
    }

    #[test]
    fn enter_on_cancel_does_not_open_a_document_or_record_its_size() {
        let mut app = App::headless();
        let before = app.docs.len();
        let mut st = NewDocState::from_settings(&app.settings.new_document, "Draft".into());
        let cancel = tr("dialog.cancel");
        assert_eq!(press_enter(&mut app, &mut st, Some(&cancel)), (true, false));
        assert_eq!(app.docs.len(), before);
        assert!(app.settings.new_document.recent_sizes.is_empty());
    }

    #[test]
    fn enter_activates_help_history_or_the_checkbox_without_creating() {
        let mut app = App::headless();
        let before = app.docs.len();
        let mut st = NewDocState::from_settings(&app.settings.new_document, "Draft".into());
        st.settings.remember_size(Size::new(180., 130.));
        assert_eq!(press_enter(&mut app, &mut st, Some("?")), (false, true));
        let recent = "180.00 × 130.00 mm";
        assert_eq!(press_enter(&mut app, &mut st, Some(recent)), (false, false));
        assert_eq!(st.settings.values.width_mm, 180.);
        assert_eq!(st.settings.values.height_mm, 130.);
        let toggle = tr("newdoc.dont_show");
        assert_eq!(press_enter(&mut app, &mut st, Some(&toggle)), (false, false));
        assert!(st.dont_show);
        assert!(app.settings.show_new_document_dialog);
        assert_eq!(app.docs.len(), before);
        assert!(app.settings.new_document.recent_sizes.is_empty());
    }

    #[test]
    fn enter_saves_only_the_preset_when_its_own_ok_has_focus() {
        let mut app = App::headless();
        let before = app.docs.len();
        let mut st = NewDocState::from_settings(&app.settings.new_document, "Draft".into());
        st.saving_preset = Some("Print".into());
        let ok = tr("dialog.ok");
        assert_eq!(press_enter(&mut app, &mut st, Some(&ok)), (false, false));
        assert!(st.saving_preset.is_none());
        assert_eq!(st.settings.preset, "Print");
        assert!(st.settings.saved_presets.iter().any(|p| p.name == "Print"));
        assert_eq!(app.docs.len(), before);
        assert!(app.settings.new_document.recent_sizes.is_empty());
    }

    #[test]
    fn saving_and_reselecting_web_creates_the_saved_size_not_the_builtin() {
        let mut app = App::headless();
        let mut st = NewDocState::from_settings(&NewDocSettings::default(), "Card".into());
        st.recall_size([90., 54.], &[]);
        st.saving_preset = Some(" web ".into());
        let ok = tr("dialog.ok");
        assert_eq!(press_enter(&mut app, &mut st, Some(&ok)), (false, false));
        let saved = &st.settings.saved_presets[0];
        assert_eq!(saved.name, "web");
        assert_eq!(st.settings.preset, "web");
        assert_eq!(st.settings.preset_label(), "web");

        st.apply_preset(&PresetChoice::BuiltIn(Destination::Web));
        assert_eq!(st.settings.values, Destination::Web.values());
        assert_eq!(st.settings.selected_saved_index(), None);
        st.settings.delete_saved_preset();
        assert_eq!(st.settings.saved_presets.len(), 1);
        st.apply_preset(&PresetChoice::Saved(0));
        st.settings.refresh_preset();
        assert_eq!(st.settings.selected_saved_index(), Some(0));
        create(&mut app, &st);
        assert_eq!(app.page_size(), Size::new(90., 54.));
        assert_eq!(app.units, Units::Millimeters);
        assert_eq!(app.settings.new_document.recent_sizes, vec![[90., 54.]]);

        let json = serde_json::to_string(&app.settings.new_document).unwrap();
        let loaded = serde_json::from_str(&json).unwrap();
        let mut next = NewDocState::from_settings(&loaded, "Next".into());
        assert_eq!(next.settings.preset, "web");
        assert_eq!(next.settings.selected_saved_index(), Some(0));
        next.settings.delete_saved_preset();
        assert!(next.settings.saved_presets.is_empty());
        assert_eq!(next.settings.preset, CUSTOM);
        next.apply_preset(&PresetChoice::BuiltIn(Destination::Web));
        assert_eq!(next.settings.values, Destination::Web.values());
    }

    #[test]
    fn old_preset_names_and_custom_stay_independently_selectable() {
        let mut settings = NewDocSettings::default();
        for (i, name) in ["web", "saved:web", CUSTOM, "rgb", "cmyk", "default"]
            .into_iter()
            .enumerate()
        {
            let values = PresetValues {
                width_mm: 90. + i as f64,
                height_mm: 54.,
                page_size: CUSTOM.into(),
                ..Default::default()
            };
            settings.saved_presets.push(SavedPreset {
                name: name.into(),
                values,
            });
        }
        // An old literal "saved:web" remains distinct even with identical values.
        settings.saved_presets[1].values = settings.saved_presets[0].values.clone();
        // Older settings kept the raw name of the saved preset.
        settings.preset = "web".into();
        settings.values = settings.saved_presets[0].values.clone();
        let mut st = NewDocState::from_settings(&settings, "Card".into());
        assert_eq!(st.settings.selected_saved_index(), Some(0));
        for d in Destination::ALL {
            st.apply_preset(&PresetChoice::BuiltIn(d));
            assert_eq!(st.settings.values, d.values());
            assert_eq!(st.settings.selected_saved_index(), None);
        }
        for (i, saved) in settings.saved_presets.iter().enumerate() {
            st.apply_preset(&PresetChoice::Saved(i));
            assert_eq!(st.settings.preset_label(), saved.name);
            assert_eq!(st.settings.values, saved.values);
            assert_eq!(st.settings.selected_saved_index(), Some(i));
        }
        st.recall_size([120., 100.], &[]);
        assert_eq!(st.settings.preset, CUSTOM);
        assert_eq!(st.settings.selected_saved_index(), None);
        st.settings.delete_saved_preset();
        assert_eq!(st.settings.saved_presets, settings.saved_presets);
    }

    #[test]
    fn identical_legacy_web_choices_require_reselecting_the_saved_row_to_delete() {
        let settings = NewDocSettings {
            preset: "web".into(),
            values: Destination::Web.values(),
            saved_presets: vec![SavedPreset {
                name: "web".into(),
                values: Destination::Web.values(),
            }],
            ..Default::default()
        };
        let mut st = NewDocState::from_settings(&settings, "Web".into());
        assert_eq!(st.settings.selected_saved_index(), None);
        st.settings.delete_saved_preset();
        assert_eq!(st.settings.saved_presets, settings.saved_presets);
        st.apply_preset(&PresetChoice::Saved(0));
        let mut next = NewDocState::from_settings(&st.settings, "Web".into());
        assert_eq!(next.settings.selected_saved_index(), Some(0));
        // A quick-start order replaces the name and size outside the picker.
        next.settings.mark_custom();
        next.settings.values.width_mm = 100.;
        next.settings.delete_saved_preset();
        assert_eq!(next.settings.saved_presets, settings.saved_presets);
        st.settings.delete_saved_preset();
        assert!(st.settings.saved_presets.is_empty());
    }

    #[test]
    fn creating_an_order_of_the_same_size_releases_a_saved_custom_preset() {
        use egui::accesskit::{Action, ActionRequest, Role, TreeId};
        let mut app = App::headless();
        let mut st = NewDocState::from_settings(&NewDocSettings::default(), "Card".into());
        st.settings.saved_presets.push(SavedPreset {
            name: CUSTOM.into(),
            values: PresetValues {
                width_mm: 90.,
                height_mm: 54.,
                page_size: CUSTOM.into(),
                ..Default::default()
            },
        });
        st.apply_preset(&PresetChoice::Saved(0));
        assert_eq!(st.settings.selected_saved_index(), Some(0));
        app.settings.new_document = st.settings;
        app.welcome_tab = crate::app::WelcomeTab::GetStarted;
        app.quick.editing = true;
        app.quick.draft.width_mm = 90;
        app.quick.draft.height_mm = 54;

        let ctx = crate::theme::ui_context();
        ctx.enable_accesskit();
        let mut frame = |events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400., 900.),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| crate::ui::welcome::welcome_screen(&mut app, ui));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        frame(vec![]);
        let tree = frame(vec![]);
        let label = tr("welcome.create_order");
        let create = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Button && n.label() == Some(label.as_str()))
            .expect("Create to size")
            .0;
        frame(vec![egui::Event::AccessKitActionRequest(ActionRequest {
            action: Action::Click,
            target_node: create,
            target_tree: TreeId::ROOT,
            data: None,
        })]);
        let crate::ui::dialogs::Dialog::NewDocument(order) = &mut app.dialog else {
            panic!("order should open the wizard");
        };
        assert_eq!(order.settings.preset, CUSTOM);
        assert_eq!(order.settings.values, app.settings.new_document.values);
        assert_eq!(order.settings.saved_preset_index, None);
        order.settings.delete_saved_preset();
        assert_eq!(order.settings.saved_presets, app.settings.new_document.saved_presets);
    }

    #[test]
    fn enter_still_creates_from_width_no_focus_and_the_dialog_ok() {
        let ok = tr("dialog.ok");
        for (focus_width, label) in [(true, None), (false, None), (false, Some(ok.as_str()))] {
            let mut app = App::headless();
            let before = app.docs.len();
            let mut st = NewDocState::from_settings(&app.settings.new_document, "Draft".into());
            st.settings.values.units = Units::Millimeters.id().into();
            st.focus_width = focus_width;
            assert_eq!(press_enter(&mut app, &mut st, label), (true, false));
            assert_eq!(app.docs.len(), before + 1);
            assert_eq!(app.doc().title, "Draft");
            if focus_width {
                assert_eq!(app.page_size().width, 187.);
            }
        }
    }

    #[test]
    fn narrow_wizard_renders_history_without_recording_a_size() {
        let ctx = crate::theme::ui_context();
        let mut app = App::headless();
        let mut st = NewDocState::from_settings(&app.settings.new_document, "Draft".into());
        st.settings.remember_size(Size::new(180., 130.));
        let mut close = false;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(520., 640.),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            new_document_dialog(&mut app, &ui.ctx().clone(), &mut st, &mut close)
        });
        out.textures_delta.clear();
        assert!(!close);
        assert!(app.settings.new_document.recent_sizes.is_empty());
    }

    /// Picking a size card drops a width edit still being typed, so the
    /// stale value cannot commit on focus loss and override the chosen
    /// size (#481).
    #[test]
    fn choosing_a_size_card_discards_pending_typed_dimensions() {
        use egui::accesskit::{Action, ActionRequest, Role, TreeId};
        use egui::{Event, Modifiers, Pos2};
        let ctx = crate::theme::ui_context();
        ctx.enable_accesskit();
        let mut app = App::headless();
        let mut st = NewDocState::from_settings(&NewDocSettings::default(), "Card".into());
        let mut frame = |app: &mut App, st: &mut NewDocState, events: Vec<Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(1400., 900.),
                )),
                events,
                ..Default::default()
            };
            let mut close = false;
            let mut out = ctx.run_ui(input, |ui| {
                new_document_dialog(app, ui.ctx(), st, &mut close)
            });
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        frame(&mut app, &mut st, vec![]);
        frame(&mut app, &mut st, vec![]);
        // Width has the keyboard; type a value without committing it.
        frame(&mut app, &mut st, vec![Event::Text("250".into())]);
        assert_eq!(st.settings.values.width_mm, 210.);
        let tree = frame(&mut app, &mut st, vec![]);
        let a4 = tree
            .nodes
            .iter()
            .filter(|(_, n)| {
                matches!(n.role(), Role::Button)
                    && n.label().is_some_and(|l| l.contains("210 × 297 mm"))
            })
            .map(|(id, _)| *id)
            .next()
            .expect("A4 size card");
        // Click the card, then move the keyboard off Width. Without the
        // discard the pending 250 would commit on that focus loss and
        // replace A4's 210 mm.
        frame(
            &mut app,
            &mut st,
            vec![Event::AccessKitActionRequest(ActionRequest {
                action: Action::Click,
                target_node: a4,
                target_tree: TreeId::ROOT,
                data: None,
            })],
        );
        frame(
            &mut app,
            &mut st,
            vec![Event::Key {
                key: egui::Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        frame(&mut app, &mut st, vec![]);
        assert_eq!(st.settings.values.width_mm, 210.);
        assert_eq!(st.settings.values.height_mm, 297.);
        assert_eq!(st.settings.values.page_size, "A4");
    }

    #[test]
    fn ok_opens_a_new_tab_and_remembers_the_settings() {
        let mut app = App::headless();
        let before = app.docs.len();
        let mut st =
            NewDocState::from_settings(&app.settings.new_document, app.peek_untitled_name());
        st.apply_preset(&PresetChoice::BuiltIn(Destination::Web));
        st.dont_show = true;
        create(&mut app, &st);
        assert_eq!(app.docs.len(), before + 1);
        assert_eq!(app.units, Units::Pixels);
        assert_eq!(app.settings.new_document.preset, "web");
        assert!(!app.settings.show_new_document_dialog);
        // With the dialog off, New uses the remembered settings at once.
        app.request_new_document();
        assert_eq!(app.docs.len(), before + 2);
        assert!((app.page_size().width - 1920.0 * 25.4 / 72.0).abs() < 1e-6);
    }
}
