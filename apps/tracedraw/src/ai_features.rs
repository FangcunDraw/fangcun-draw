//! Pure models for the AI image panel's workflow features.
//! These types keep user-visible state deterministic and are usable by the
//! egui panel as well as headless tests.
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptCategory { Poster, Ecommerce, Illustration, Retouch }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptTemplate { pub category: PromptCategory, pub name: &'static str, pub summary: &'static str, pub prompt: &'static str }
pub const PROMPT_TEMPLATES: &[PromptTemplate] = &[
    PromptTemplate { category: PromptCategory::Poster, name: "Clean poster", summary: "Clear hierarchy and a strong headline", prompt: "A clean poster with clear hierarchy and a strong headline" },
    PromptTemplate { category: PromptCategory::Ecommerce, name: "Product hero", summary: "Studio product image with soft light", prompt: "A studio product hero image with soft light and a clean background" },
    PromptTemplate { category: PromptCategory::Illustration, name: "Editorial illustration", summary: "Expressive shapes with a limited palette", prompt: "An editorial illustration with expressive shapes and a limited palette" },
    PromptTemplate { category: PromptCategory::Retouch, name: "Photo cleanup", summary: "Natural cleanup with preserved details", prompt: "Retouch the photo naturally, preserving important details" },
];
pub fn apply_template(prompt: &mut String, template: &str, append: bool) { if append && !prompt.trim().is_empty() { if !prompt.split("\n\n").any(|p| p.trim() == template.trim()) { prompt.push_str("\n\n"); prompt.push_str(template.trim()); } } else { *prompt = template.trim().to_string(); } }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NegativePrompt { pub text: String, pub expanded: bool, pub supported: bool }
impl Default for NegativePrompt { fn default() -> Self { Self { text: String::new(), expanded: false, supported: true } } }
impl NegativePrompt { pub fn add_chip(&mut self, chip: &str) { let c = chip.trim(); if c.is_empty() { return; } let mut terms: Vec<String> = self.text.split(',').map(str::trim).filter(|s| !s.is_empty()).map(ToOwned::to_owned).collect(); if !terms.iter().any(|s| s.eq_ignore_ascii_case(c)) { terms.push(c.to_string()); } self.text = terms.join(", "); } pub fn request_value(&self) -> Option<&str> { self.supported.then_some(self.text.trim()).filter(|s| !s.is_empty()) } }
pub fn negative_request_fields(negative: &NegativePrompt) -> Vec<(&'static str, String)> { negative.request_value().map(|v| vec![("negative_prompt", v.to_string())]).unwrap_or_default() }

#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum QueueStatus { Queued, Generating, Complete, Failed }
#[derive(Debug, Clone, PartialEq, Eq)] pub struct QueueItem { pub id: u64, pub prompt: String, pub status: QueueStatus, pub error: Option<String> }
#[derive(Debug, Default, Clone, PartialEq, Eq)] pub struct GenerationQueue { pub items: Vec<QueueItem> }
impl GenerationQueue { pub fn enqueue(&mut self, id: u64, prompt: impl Into<String>) { self.items.push(QueueItem { id, prompt: prompt.into(), status: QueueStatus::Queued, error: None }); } pub fn cancel(&mut self, id: u64) -> bool { let before = self.items.len(); self.items.retain(|i| !(i.id == id && i.status == QueueStatus::Queued)); before != self.items.len() } pub fn clear_completed(&mut self) { self.items.retain(|i| !matches!(i.status, QueueStatus::Complete)); } pub fn grouped(&self) -> [Vec<&QueueItem>; 4] { let mut out: [Vec<&QueueItem>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()]; for item in &self.items { let i = match item.status { QueueStatus::Queued => 0, QueueStatus::Generating => 1, QueueStatus::Complete => 2, QueueStatus::Failed => 3 }; out[i].push(item); } out } }

#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum EditCapability { Inpaint, Outpaint, Upscale }
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub struct Capability { pub inpaint: bool, pub outpaint: bool, pub upscale: bool }
impl Capability { pub fn supports(self, c: EditCapability) -> bool { match c { EditCapability::Inpaint => self.inpaint, EditCapability::Outpaint => self.outpaint, EditCapability::Upscale => self.upscale } } }
pub fn capability_message(cap: Capability, c: EditCapability) -> Option<&'static str> { (!cap.supports(c)).then_some(match c { EditCapability::Inpaint => "Service does not support local redraw", EditCapability::Outpaint => "Service does not support expand", EditCapability::Upscale => "Service does not support upscaling" }) }
#[derive(Debug, Clone, PartialEq, Eq)] pub struct UpscaleRequest { pub source_id: u64, pub scale: u8 }
pub fn make_upscale_request(cap: Capability, source_id: u64, scale: u8) -> Result<UpscaleRequest, &'static str> { if !cap.upscale { return Err("Service does not support upscaling"); } Ok(UpscaleRequest { source_id, scale: scale.clamp(2, 4) }) }

#[derive(Debug, Clone, PartialEq, Eq, Default)] pub struct StylePalettePreview { pub styles: Vec<String>, pub palettes: Vec<String> }
impl StylePalettePreview { pub fn remove_style(&mut self, name: &str) { self.styles.retain(|s| s != name); } pub fn remove_palette(&mut self, name: &str) { self.palettes.retain(|s| s != name); } pub fn summary(&self, prompt: &str) -> String { let mut parts = vec![prompt.trim().to_string()]; parts.extend(self.styles.iter().cloned()); parts.extend(self.palettes.iter().cloned()); parts.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ") } }

#[derive(Debug, Clone, PartialEq, Eq)] pub struct HistoryParameters { pub prompt: String, pub model: String, pub aspect: String, pub resolution: String, pub count: u8 }
pub fn should_confirm_overwrite(current_draft: &str, saved: &HistoryParameters) -> bool { !current_draft.trim().is_empty() && current_draft.trim() != saved.prompt.trim() }

#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum PanelShortcut { Generate, Cancel, Previous, Next, Ignore }
pub fn panel_shortcut(key: &str, ctrl: bool, input_focused: bool) -> PanelShortcut { if input_focused { return PanelShortcut::Ignore; } match (key, ctrl) { ("Enter", true) | ("Enter", false) => PanelShortcut::Generate, ("Escape", _) => PanelShortcut::Cancel, ("ArrowLeft", _) => PanelShortcut::Previous, ("ArrowRight", _) => PanelShortcut::Next, _ => PanelShortcut::Ignore } }

pub fn recommended_aspect(has_reference: bool, reference_width: u32, reference_height: u32) -> Option<(u32, u32)> { if has_reference && reference_width > 0 && reference_height > 0 { Some((reference_width, reference_height)) } else { None } }
#[derive(Debug, Clone, PartialEq, Eq)] pub struct ResultMetadata { pub model: String, pub width: u32, pub height: u32, pub seed: Option<u64>, pub elapsed_ms: u64 }
impl ResultMetadata { pub fn badges(&self, compact: bool) -> Vec<String> { let mut out = Vec::new(); if compact { out.push(self.model.clone()); out.push(format!("{}x{}", self.width, self.height)); } else { out.push(format!("Model: {}", self.model)); out.push(format!("Size: {}x{}", self.width, self.height)); if let Some(seed) = self.seed { out.push(format!("Seed: {seed}")); } out.push(format!("Time: {} ms", self.elapsed_ms)); } out } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn templates_replace_and_append_without_duplicates() { let mut p = String::from("base"); apply_template(&mut p, "x", true); apply_template(&mut p, "x", true); assert_eq!(p, "base\n\nx"); apply_template(&mut p, "y", false); assert_eq!(p, "y"); }
    #[test] fn negative_chips_are_unique_and_disabled_is_omitted() { let mut n = NegativePrompt::default(); n.add_chip("watermark"); n.add_chip(" Watermark "); assert_eq!(n.text, "watermark"); assert_eq!(negative_request_fields(&n)[0].1, "watermark"); n.supported = false; assert!(negative_request_fields(&n).is_empty()); }
    #[test] fn queue_cancel_and_clear_only_touch_expected_items() { let mut q = GenerationQueue::default(); q.enqueue(1, "a"); q.enqueue(2, "b"); q.items[1].status = QueueStatus::Complete; assert!(q.cancel(1)); assert!(!q.cancel(2)); q.clear_completed(); assert!(q.items.is_empty()); }
    #[test] fn capabilities_gate_operations_and_clamp_scale() { let c = Capability { inpaint: true, outpaint: false, upscale: true }; assert!(capability_message(c, EditCapability::Outpaint).is_some()); assert_eq!(make_upscale_request(c, 7, 9).unwrap().scale, 4); }
    #[test] fn preview_and_history_are_deterministic() { let mut p = StylePalettePreview { styles: vec!["ink".into()], palettes: vec!["warm".into()] }; assert_eq!(p.summary("fox"), "fox, ink, warm"); p.remove_style("ink"); assert!(should_confirm_overwrite("draft", &HistoryParameters { prompt: "saved".into(), model: String::new(), aspect: String::new(), resolution: String::new(), count: 1 })); }
    #[test] fn shortcuts_do_not_steal_text_input() { assert_eq!(panel_shortcut("Enter", false, true), PanelShortcut::Ignore); assert_eq!(panel_shortcut("Escape", false, false), PanelShortcut::Cancel); }
    #[test] fn metadata_compacts_for_narrow_cards() { let m = ResultMetadata { model: "model".into(), width: 512, height: 768, seed: Some(3), elapsed_ms: 44 }; assert_eq!(m.badges(true), vec!["model", "512x768"]); assert_eq!(m.badges(false).len(), 4); }
}
