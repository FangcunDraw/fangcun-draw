use crate::{i18n::tr, ui::btn_icons::Ib};

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Material {
    name: String,
    by_roll: bool,
    price: f64,
    width: f64,
    // Older presets leave the current currency unchanged.
    currency: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Library {
    #[serde(skip)]
    name: String,
    items: Vec<Material>,
}

impl Library {
    pub(super) fn same_prices(&self, other: &Self) -> bool {
        self.items == other.items
    }
}

pub(super) fn show(
    ui: &mut egui::Ui,
    s: &mut crate::tracecut_nest::CostSettings,
    lib: &mut Library,
) {
    const MAX_NAME_CHARS: usize = 64;
    ui.strong(tr("fc_mat.title"));
    if !lib.items.is_empty() {
        crate::ui::keynav::ComboBox::from_id_salt("fc_materials")
            .selected_text(
                lib.items
                    .iter()
                    .find(|m| m.name == lib.name.trim())
                    .map(|m| m.name.clone())
                    .unwrap_or_else(|| tr("fc_mat.name")),
            )
            .show_ui(ui, |ui| {
                for m in &lib.items {
                    let unit = if m.by_roll {
                        tr("tracecut.cost_by_roll")
                    } else {
                        tr("tracecut.cost_by_area")
                    };
                    let mut label = format!("{} · {} {}", m.name, m.price, unit);
                    if m.by_roll {
                        label.push_str(&format!(" · {} mm", m.width));
                    }
                    ui.selectable_value(&mut lib.name, m.name.clone(), label);
                }
            });
    }
    ui.add(
        egui::TextEdit::singleline(&mut lib.name)
            .char_limit(MAX_NAME_CHARS)
            .hint_text(tr("fc_mat.name")),
    );
    let name = lib.name.trim().to_owned();
    let index = lib.items.iter().position(|m| m.name == name);
    let full = lib.items.len() >= 30 && index.is_none();
    ui.horizontal_wrapped(|ui| {
        let action = if index.is_some() {
            tr("fc_mat.update")
        } else {
            tr("fc_mat.save")
        };
        if ui
            .add_enabled(
                !name.is_empty() && !full && name.chars().count() <= MAX_NAME_CHARS,
                Ib::with_text("menu.file.save", action),
            )
            .clicked()
        {
            let material = Material {
                name,
                by_roll: s.by_roll,
                price: s.material_price,
                width: s.roll_width,
                currency: Some(s.currency.clone()),
            };
            if let Some(i) = index {
                lib.items[i] = material;
            } else {
                lib.items.push(material);
            }
        }
        if let Some(i) = index {
            if ui
                .add(Ib::with_text("menu.edit.paste", tr("fc_mat.apply")))
                .clicked()
            {
                let m = &lib.items[i];
                s.by_roll = m.by_roll;
                s.material_price = m.price;
                s.roll_width = m.width;
                if let Some(currency) = &m.currency {
                    s.currency.clone_from(currency);
                }
            }
            if ui
                .add(Ib::with_text("menu.edit.delete", tr("fc_mat.remove")))
                .clicked()
            {
                lib.items.remove(i);
                lib.name.clear();
            }
        }
    });
    if full {
        ui.label(tr("fc_mat.full"));
    }
}
