//! AI images: pictures made, remixed or cut out by the AI service the
//! user sets up with their own key (Tools > Options > AI > Service), when
//! that service can make pictures. TraceDraw has no AI of its own;
//! nothing is sent until the user asks.
//!
//! Two kinds of image API are spoken to: Google's Gemini API
//! (`generateContent` with an image model) and the OpenAI Images API
//! (`images/generations` and `images/edits`), which other services and
//! local servers also offer at an address of the user's. Which one, and
//! where, follows from the one service (`AiPrefs::image_prefs`). Replies carry
//! the pictures as base64; they become bitmap objects on the page. See
//! docs/behavior/ai-generate.md.

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::app::App;
use crate::connections::{LocalRate, SessionUsage};
use crate::i18n::{tr, trf};
use crate::net::{HttpRequest, HttpResponse, HttpResult};
use tracedraw_core::document::{Shape, ShapeKind};
use tracedraw_core::{Command, Rect, ShapeId};

pub(crate) mod comparison;
mod generation;
pub(crate) mod rounds;
pub(crate) mod sizing;

/// The kinds of image service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageProvider {
    /// Google's Gemini API.
    #[default]
    Gemini,
    /// The OpenAI Images API (also offered by other services).
    OpenAi,
    /// OpenRouter: pictures come from its chat address, asked for with
    /// the image output (#4296), from the image models of many makers.
    OpenRouter,
}

impl ImageProvider {
    /// Stable settings key, independent of the display language.
    pub fn settings_key(self) -> &'static str {
        match self {
            Self::Gemini => "gemini",
            Self::OpenAi => "openai",
            Self::OpenRouter => "openrouter",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            ImageProvider::Gemini => "aiimg.provider_gemini",
            ImageProvider::OpenAi => "aiimg.provider_openai",
            ImageProvider::OpenRouter => "aiimg.provider_openrouter",
        }
    }

    /// The service's base address when none is set.
    pub fn default_endpoint(self) -> &'static str {
        match self {
            ImageProvider::Gemini => "https://generativelanguage.googleapis.com/v1beta",
            ImageProvider::OpenAi => "https://api.openai.com/v1",
            ImageProvider::OpenRouter => OPENROUTER_BASE,
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            ImageProvider::Gemini => "gemini-2.5-flash-image",
            ImageProvider::OpenAi => "gpt-image-1",
            ImageProvider::OpenRouter => "google/gemini-2.5-flash-image",
        }
    }

    /// Models offered before the service's own list is fetched.
    pub fn preset_models(self) -> &'static [&'static str] {
        match self {
            ImageProvider::Gemini => &["gemini-2.5-flash-image", "gemini-3-pro-image-preview"],
            ImageProvider::OpenAi => &["gpt-image-1", "gpt-image-1-mini", "dall-e-3"],
            ImageProvider::OpenRouter => &[
                "google/gemini-2.5-flash-image",
                "openai/gpt-5-image",
                "openai/gpt-5-image-mini",
            ],
        }
    }
}

/// OpenRouter's API base (#4296).
pub const OPENROUTER_BASE: &str = "https://openrouter.ai/api/v1";

/// An image service: derived from the one AI service
/// (`AiPrefs::image_prefs`, with no key: the service's key goes with each
/// request), and the shape of the separate image service older versions
/// saved (read once and folded into the one service, see
/// `settings::migrate_ai`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ImagePrefs {
    pub provider: ImageProvider,
    /// Empty: the provider's usual address.
    pub endpoint: String,
    /// Empty: the provider's usual model.
    pub model: String,
    pub key: String,
    pub remember_key: bool,
}

impl ImagePrefs {
    pub fn endpoint(&self) -> String {
        let e = self.endpoint.trim().trim_end_matches('/');
        if e.is_empty() {
            self.provider.default_endpoint().to_string()
        } else {
            e.to_string()
        }
    }

    pub fn model(&self) -> String {
        let m = self.model.trim();
        if m.is_empty() {
            self.provider.default_model().to_string()
        } else {
            m.to_string()
        }
    }

    /// A service at an address of the user's may take no key.
    pub fn needs_key(&self) -> bool {
        self.endpoint.trim().is_empty()
    }
}

/// The picture's shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Aspect {
    #[default]
    Square,
    Landscape43,
    Landscape32,
    Wide169,
    Portrait34,
    Portrait23,
    Tall916,
    Landscape54,
    Portrait45,
    Ultrawide219,
    /// The reference image's own shape.
    MatchSource,
}

impl Aspect {
    pub const ALL: [Aspect; 10] = [
        Aspect::Square,
        Aspect::Landscape54,
        Aspect::Landscape43,
        Aspect::Landscape32,
        Aspect::Wide169,
        Aspect::Ultrawide219,
        Aspect::Portrait45,
        Aspect::Portrait34,
        Aspect::Portrait23,
        Aspect::Tall916,
    ];

    /// The ratio nearest to a `w` by `h` picture.
    pub fn nearest(w: u32, h: u32) -> Aspect {
        let r = (w.max(1) as f64 / h.max(1) as f64).ln();
        Aspect::ALL
            .into_iter()
            .min_by(|a, b| {
                let d = |x: Aspect| (x.value().ln() - r).abs();
                d(*a).total_cmp(&d(*b))
            })
            .unwrap_or_default()
    }

    /// Width over height.
    fn value(self) -> f64 {
        let (w, h) = self.ratio().split_once(':').unwrap_or(("1", "1"));
        w.parse::<f64>().unwrap_or(1.0) / h.parse::<f64>().unwrap_or(1.0).max(1e-9)
    }

    pub fn key(self) -> &'static str {
        match self {
            Aspect::Square => "aiimg.aspect_square",
            Aspect::Landscape43 => "aiimg.aspect_43",
            Aspect::Landscape32 => "aiimg.aspect_32",
            Aspect::Wide169 => "aiimg.aspect_169",
            Aspect::Portrait34 => "aiimg.aspect_34",
            Aspect::Portrait23 => "aiimg.aspect_23",
            Aspect::Tall916 => "aiimg.aspect_916",
            Aspect::Landscape54 => "aiimg.aspect_54",
            Aspect::Portrait45 => "aiimg.aspect_45",
            Aspect::Ultrawide219 => "aiimg.aspect_219",
            Aspect::MatchSource => "aiimg.aspect_match",
        }
    }

    /// The ratio as the Gemini API names it.
    pub fn ratio(self) -> &'static str {
        match self {
            Aspect::Square => "1:1",
            Aspect::Landscape43 => "4:3",
            Aspect::Landscape32 => "3:2",
            Aspect::Wide169 => "16:9",
            Aspect::Portrait34 => "3:4",
            Aspect::Portrait23 => "2:3",
            Aspect::Tall916 => "9:16",
            Aspect::Landscape54 => "5:4",
            Aspect::Portrait45 => "4:5",
            Aspect::Ultrawide219 => "21:9",
            Aspect::MatchSource => "1:1",
        }
    }

    /// Exact ratios within the original 512 by 384 sample's pixel budget.
    fn mock_dimensions(self) -> (u32, u32) {
        match self {
            Self::Square | Self::MatchSource => (384, 384),
            Self::Landscape54 => (480, 384),
            Self::Landscape43 => (512, 384),
            Self::Landscape32 => (510, 340),
            Self::Wide169 => (512, 288),
            Self::Ultrawide219 => (504, 216),
            Self::Portrait45 => (384, 480),
            Self::Portrait34 => (384, 512),
            Self::Portrait23 => (340, 510),
            Self::Tall916 => (288, 512),
        }
    }

    fn landscape(self) -> Option<bool> {
        match self {
            Aspect::Square | Aspect::MatchSource => None,
            Aspect::Landscape43
            | Aspect::Landscape32
            | Aspect::Wide169
            | Aspect::Landscape54
            | Aspect::Ultrawide219 => Some(true),
            _ => Some(false),
        }
    }

    /// The nearest size the OpenAI Images API offers for `model`.
    pub fn openai_size(self, model: &str) -> &'static str {
        let dalle3 = model.starts_with("dall-e-3");
        if model.starts_with("dall-e-2") {
            return "1024x1024";
        }
        match (self.landscape(), dalle3) {
            (None, _) => "1024x1024",
            (Some(true), false) => "1536x1024",
            (Some(false), false) => "1024x1536",
            (Some(true), true) => "1792x1024",
            (Some(false), true) => "1024x1792",
        }
    }
}

/// Style presets: the i18n key of the name and the words added to the
/// prompt.
pub const STYLES: [(&str, &str); 6] = [
    (
        "aiimg.style_photo",
        "Photorealistic, natural light, sharp detail.",
    ),
    (
        "aiimg.style_line_art",
        "Black line art on white, clean even lines, no shading.",
    ),
    (
        "aiimg.style_watercolor",
        "Watercolour painting on textured paper, soft washes.",
    ),
    (
        "aiimg.style_illustration",
        "Flat editorial illustration, bold shapes.",
    ),
    (
        "aiimg.style_3d",
        "3D render, soft studio lighting, smooth materials.",
    ),
    (
        "aiimg.style_pop_art",
        "Pop art, bold outlines, halftone dots, saturated colours.",
    ),
];

/// Styles of Create vectors: the i18n key of the name and the words
/// added to the prompt.
pub const VECTOR_STYLES: [(&str, &str); 6] = [
    (
        "aiimg.vstyle_flat",
        "Flat illustration with clean geometric shapes.",
    ),
    (
        "aiimg.vstyle_line",
        "Line art: even black strokes, no fills.",
    ),
    (
        "aiimg.vstyle_comic",
        "Comic book style: bold black outlines, flat cel colours.",
    ),
    (
        "aiimg.vstyle_icon",
        "A simple icon: few shapes, thick strokes, centred.",
    ),
    (
        "aiimg.vstyle_hand",
        "Hand drawn: slightly irregular organic lines and shapes.",
    ),
    (
        "aiimg.vstyle_kawaii",
        "Kawaii poster: cute rounded characters, pastel colours, playful shapes.",
    ),
];

/// Ready-made remix requests (the workflows remixing is good at): the
/// i18n key of the name and the prompt it fills in.
/// Image > AI Art Styles: the picture repainted in a style, keeping
/// what it shows (i18n key, request).
pub const ART_STYLES: [(&str, &str); 8] = [
    ("aiimg.art_oil", "Repaint this picture as an oil painting with thick, visible brush strokes and rich colour. Keep its subject and composition exactly."),
    ("aiimg.art_watercolor", "Repaint this picture as a loose watercolour painting on textured paper, with soft washes and bleeding edges. Keep its subject and composition exactly."),
    ("aiimg.art_pencil", "Redraw this picture as a detailed graphite pencil sketch with shading and cross-hatching on white paper. Keep its subject and composition exactly."),
    ("aiimg.art_ink", "Redraw this picture as a black ink drawing with bold outlines and hatching. Keep its subject and composition exactly."),
    ("aiimg.art_pastel", "Repaint this picture as a soft chalk pastel drawing on toned paper. Keep its subject and composition exactly."),
    ("aiimg.art_pop", "Repaint this picture as pop art with flat bright colours, thick outlines and halftone dots. Keep its subject and composition exactly."),
    ("aiimg.art_woodcut", "Redraw this picture as a woodcut print with carved lines in two colours. Keep its subject and composition exactly."),
    ("aiimg.art_mosaic", "Recreate this picture as a stained glass mosaic with lead lines between coloured pieces. Keep its subject and composition exactly."),
];

pub const REMIX_IDEAS: [(&str, &str); 6] = [
    ("aiimg.remix_mockup", "Use this design to decorate a photorealistic mockup of a mug, a notebook and a folded standing menu on a cafe table."),
    ("aiimg.remix_restore", "Restore this old photo as if it was taken today with a high-resolution camera: repair scratches and tears, fill in missing areas, clean and sharpen it, keep the faces unchanged."),
    ("aiimg.remix_colorize", "Colorize this sketch as a natural watercolour painting, complete the unfinished parts and add a soft summer landscape background."),
    ("aiimg.remix_background", "Replace the background with a peaceful sunlit forest, keep the subject exactly as it is."),
    ("aiimg.remix_season", "Turn this scene into winter: snow on the ground, cold light, winter clothing, keep the composition."),
    ("aiimg.remix_recolor", "Recolour the design with a light beige background, yellow and red accents and deep blue details, keep every shape."),
];

/// Quick presets under the prompt (Create image): the i18n key of the
/// name and the prompt template a click puts into the prompt box. They
/// only fill the prompt; nothing is sent until Generate is pressed.
pub const QUICK_PRESETS: [(&str, &str); 6] = [
    (
        "aigen.preset_landscape_portrait",
        "Change this landscape image to a portrait composition: keep the subject and style, recompose the scene for a vertical frame, and extend or remove the background as needed.",
    ),
    (
        "aigen.preset_text_fix",
        "Fix the text in this image: correct misspelled or garbled characters, keep the intended wording, and match the original font style, size and placement.",
    ),
    (
        "aigen.preset_old_photo",
        "Restore this old photo as if it was taken today with a high-resolution camera: repair scratches and tears, fill in missing areas, clean and sharpen it, keep the faces unchanged.",
    ),
    (
        "aigen.preset_cutout_redraw",
        "Cut out the main subject from the background and redraw it as a clean, high-resolution image on a plain white background, keeping its shape and colours.",
    ),
    (
        "aigen.preset_blur_hd",
        "Restore this blurry image to high definition: sharpen the edges, recover fine details and textures, remove noise and blur, keep the original composition and colours.",
    ),
    (
        "aigen.preset_web_to_design",
        "Redraw this web image as a clean, professional design: simplify the details, use crisp shapes and a harmonious modern colour palette, and keep the main subject.",
    ),
];

/// Prompts Inspire Me picks from.
pub const IDEAS: [&str; 12] = [
    "A lighthouse on a rocky coast at dawn, seagulls, calm sea",
    "A cosy reading corner with plants and warm lamp light",
    "A fox in a snowy forest, looking over its shoulder",
    "A retro bicycle with a basket of flowers against a pastel wall",
    "A mountain cabin under a starry sky with the northern lights",
    "A bowl of ramen seen from above on a wooden table",
    "A hot air balloon flying above layered mountains and forested hills, soft clouds",
    "A friendly robot watering plants in a greenhouse",
    "A cheerful yeti caricature dancing in the Himalayas, big glasses, red t-shirt",
    "An astronaut woman with a striking helmet visor on a purple planet",
    "Folk art heart of flowers, cats and birds in bright colours",
    "A futuristic treehouse in a redwood forest, glass walls, morning mist",
];

/// The instructions of Create vectors with the drawing service: the
/// reply is an SVG document.
pub const SVG_PROMPT: &str = "You are a vector illustrator. Reply with one complete, valid SVG document and nothing else: an <svg> element with xmlns=\"http://www.w3.org/2000/svg\" and a viewBox, made only of path, rect, circle, ellipse, polygon, polyline, line and g elements with solid fill and stroke colours (linear and radial gradients allowed). No text, no images, no scripts, no external references, no CSS classes. Use clean, closed shapes in a pleasing composition and keep it under 400 elements.";

/// Colour palette presets: the i18n key of the name, the words added to
/// the prompt and the colours of its swatch.
pub const PALETTES: [(&str, &str, [u32; 3]); 8] = [
    (
        "aiimg.palette_full",
        "Use the full colour spectrum.",
        [0xE53935, 0x43A047, 0x1E88E5],
    ),
    (
        "aiimg.palette_gray",
        "Only shades of grey.",
        [0x111111, 0x888888, 0xEEEEEE],
    ),
    (
        "aiimg.palette_warm",
        "A warm palette of reds, oranges and yellows.",
        [0xC62828, 0xEF6C00, 0xFDD835],
    ),
    (
        "aiimg.palette_cool",
        "A cool palette of blues, teals and violets.",
        [0x1A237E, 0x00897B, 0x7E57C2],
    ),
    (
        "aiimg.palette_pastel",
        "Soft pastel colours.",
        [0xF8BBD0, 0xB3E5FC, 0xC8E6C9],
    ),
    (
        "aiimg.palette_neon",
        "Vivid neon colours on dark tones.",
        [0xFF00E5, 0x00E5FF, 0x76FF03],
    ),
    (
        "aiimg.palette_earth",
        "Earthy browns, olives and sand.",
        [0x5D4037, 0x827717, 0xD7CCC8],
    ),
    (
        "aiimg.palette_mono_blue",
        "Shades of a single blue.",
        [0x0D47A1, 0x42A5F5, 0xBBDEFB],
    ),
];

/// The words that make a picture fit for tracing into vectors.
const VECTOR_PROMPT: &str = "Flat vector illustration: clean simple shapes, a few solid colours, no gradients, no textures, no shadows, on a plain white background.";
/// Remove Background, for services that can answer with transparency.
const CUTOUT_PROMPT: &str = "Remove the background completely and keep only the main subject, unchanged, at the same size and position, on a transparent background.";
/// Remove Background, for services that cannot: a flat key colour is
/// asked for and keyed out here.
const CHROMA_PROMPT: &str = "Keep the main subject exactly as it is, at the same size and position, and replace everything else with a flat, even, pure green background (#00FF00) with no shadows or gradients.";
/// Offline mock: the fixed sample drawing for a vector request. Its shapes
/// and colours are original and its output never varies.
const MOCK_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="240" viewBox="0 0 320 240"><rect x="20" y="20" width="280" height="200" fill="#2f6fd0"/><circle cx="120" cy="110" r="55" fill="#f2b632"/><rect x="170" y="120" width="110" height="70" fill="#48a86b"/></svg>"##;

/// The longest prompt sent, in characters.
pub const MAX_PROMPT: usize = 4000;
/// Pictures asked for at a time.
pub const MAX_COUNT: u8 = 4;

/// How many request rounds one Create run makes (E112, #428): the
/// pictures asked for split over rounds of `per_round` pictures each.
/// The service bills per request, so this is the local estimate of what
/// a run costs; the service's own pricing is never queried.
pub fn estimate_rounds(count: u8, per_round: u8) -> usize {
    let count = count.clamp(1, MAX_COUNT) as usize;
    let per = per_round.clamp(1, MAX_COUNT) as usize;
    count.div_ceil(per)
}
/// Request count can differ from the number of output slots.
pub(crate) fn picture_requests(provider: ImageProvider, reference: bool, count: u8) -> usize {
    match (provider, reference) {
        (ImageProvider::OpenAi, false) => 1,
        _ => count.clamp(1, MAX_COUNT) as usize,
    }
}

#[test]
fn request_count_tracks_batched_images_and_edits() {
    assert_eq!(picture_requests(ImageProvider::OpenAi, false, 4), 1);
    assert_eq!(picture_requests(ImageProvider::OpenAi, true, 4), 4);
    assert_eq!(picture_requests(ImageProvider::Gemini, false, 4), 4);
    assert_eq!(picture_requests(ImageProvider::OpenRouter, false, 1), 1);
}
/// Results kept in the docker.
pub(crate) const MAX_RESULTS: usize = 12;
/// Largest reply taken, in bytes (pictures come as base64).
const MAX_REPLY: u64 = 64 * 1024 * 1024;
/// The undo steps.
const LABEL_GENERATE: &str = "AI Generate";
const LABEL_CUTOUT: &str = "Remove Background";

/// The full prompt: the user's words, then the style and palette.
pub fn compose_prompt(
    prompt: &str,
    style: Option<usize>,
    palette: Option<usize>,
    vector: bool,
) -> String {
    let mut out = String::new();
    if vector {
        out.push_str(VECTOR_PROMPT);
        out.push(' ');
    }
    out.push_str(prompt.trim());
    if let Some((_, words)) = style.and_then(|i| STYLES.get(i)) {
        if !vector {
            out.push_str("\n\nStyle: ");
            out.push_str(words);
        }
    }
    if let Some((_, words, _)) = palette.and_then(|i| PALETTES.get(i)) {
        out.push_str("\n\nColours: ");
        out.push_str(words);
    }
    out.chars().take(MAX_PROMPT).collect()
}

/// Puts a quick preset's template into `prompt`: fills an empty prompt,
/// else adds it as a new paragraph unless the prompt already holds it.
/// The result is cut at [`MAX_PROMPT`] characters. Only the prompt is
/// changed; no request is sent.
pub fn apply_prompt_preset(prompt: &mut String, template: &str) {
    let template = template.trim();
    if template.is_empty() {
        return;
    }
    let kept = prompt.trim_end();
    if kept.contains(template) {
        return;
    }
    let mut out = String::new();
    if !kept.is_empty() {
        out.push_str(kept);
        out.push_str("\n\n");
    }
    out.push_str(template);
    *prompt = out.chars().take(MAX_PROMPT).collect();
}

fn headers(prefs: &ImagePrefs, key: &str, json: bool) -> Vec<(String, String)> {
    let key = key.trim();
    let mut h = Vec::new();
    if json {
        h.push(("content-type".to_string(), "application/json".to_string()));
    }
    if !key.is_empty() {
        match prefs.provider {
            ImageProvider::Gemini => h.push(("x-goog-api-key".to_string(), key.to_string())),
            ImageProvider::OpenAi | ImageProvider::OpenRouter => {
                h.push(("authorization".to_string(), format!("Bearer {key}")))
            }
        }
    }
    h
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// The request for a new picture (Gemini makes one per request; the
/// OpenAI API `count`).
#[cfg(test)]
pub fn build_generate(
    prefs: &ImagePrefs,
    key: &str,
    prompt: &str,
    aspect: Aspect,
    count: u8,
) -> HttpRequest {
    build_generate_sized(prefs, key, prompt, aspect, count, None, None)
}

fn build_generate_sized(
    prefs: &ImagePrefs,
    key: &str,
    prompt: &str,
    aspect: Aspect,
    count: u8,
    size: Option<&sizing::SizePlan>,
    seed: Option<u64>,
) -> HttpRequest {
    match prefs.provider {
        ImageProvider::Gemini => gemini_request(prefs, key, prompt, None, Some(aspect), size, seed),
        ImageProvider::OpenRouter => {
            openrouter_request(prefs, key, prompt, None, Some(aspect), size, seed)
        }
        // The images address of OpenAI takes no seed; the seed is kept
        // in the session and shown, but not sent.
        ImageProvider::OpenAi => {
            let model = prefs.model();
            let mut body = json!({
                "model": model,
                "prompt": prompt,
                "n": count.clamp(1, MAX_COUNT),
                "size": size.and_then(|s| s.pixels.as_deref()).unwrap_or_else(|| aspect.openai_size(&model)),
            });
            if model.starts_with("dall-e") {
                body["response_format"] = json!("b64_json");
            }
            HttpRequest {
                method: "POST",
                url: format!("{}/images/generations", prefs.endpoint()),
                headers: headers(prefs, key, true),
                body: body.to_string(),
                bytes: Vec::new(),
            }
        }
    }
}

/// The request for a changed picture: `png` with `prompt`; `cutout` asks
/// for a transparent background where the service can give one.
pub fn build_edit(
    prefs: &ImagePrefs,
    key: &str,
    prompt: &str,
    png: &[u8],
    cutout: bool,
) -> HttpRequest {
    build_edit_sized(prefs, key, prompt, png, cutout, None)
}

fn build_edit_sized(
    prefs: &ImagePrefs,
    key: &str,
    prompt: &str,
    png: &[u8],
    cutout: bool,
    size: Option<&str>,
) -> HttpRequest {
    match prefs.provider {
        ImageProvider::Gemini => gemini_request(prefs, key, prompt, Some(png), None, None, None),
        ImageProvider::OpenRouter => {
            openrouter_request(prefs, key, prompt, Some(png), None, None, None)
        }
        ImageProvider::OpenAi => {
            let boundary = "tracedraw-ai-image-boundary-7f3a9c";
            let mut fields = vec![
                ("model", prefs.model()),
                ("prompt", prompt.to_string()),
                ("n", "1".to_string()),
            ];
            if let Some(size) = size {
                fields.push(("size", size.to_string()));
            }
            if cutout {
                fields.push(("background", "transparent".to_string()));
                fields.push(("output_format", "png".to_string()));
            }
            let mut body = Vec::new();
            for (name, value) in fields {
                body.extend_from_slice(
                    format!(
                        "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
                    )
                    .as_bytes(),
                );
            }
            body.extend_from_slice(
                format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"image.png\"\r\nContent-Type: image/png\r\n\r\n"
                )
                .as_bytes(),
            );
            body.extend_from_slice(png);
            body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
            let mut h = headers(prefs, key, false);
            h.push((
                "content-type".to_string(),
                format!("multipart/form-data; boundary={boundary}"),
            ));
            HttpRequest {
                method: "POST",
                url: format!("{}/images/edits", prefs.endpoint()),
                headers: h,
                body: String::new(),
                bytes: body,
            }
        }
    }
}

/// A picture asked of OpenRouter's chat address (#4296): the prompt, with
/// `png` to change or follow, and the image output asked for.
fn openrouter_request(
    prefs: &ImagePrefs,
    key: &str,
    prompt: &str,
    png: Option<&[u8]>,
    aspect: Option<Aspect>,
    size: Option<&sizing::SizePlan>,
    seed: Option<u64>,
) -> HttpRequest {
    let mut content = vec![json!({"type": "text", "text": prompt})];
    if let Some(png) = png {
        content.push(json!({
            "type": "image_url",
            "image_url": {"url": format!("data:image/png;base64,{}", b64(png))},
        }));
    }
    let mut body = json!({
        "model": prefs.model(),
        "messages": [{"role": "user", "content": content}],
        "modalities": ["image", "text"],
    });
    if let Some(a) = aspect {
        body["image_config"] = json!({"aspect_ratio": a.ratio()});
        if let Some(tier) = size.and_then(|s| s.tier) {
            body["image_config"]["resolution"] = json!(tier);
        }
    }
    if let Some(seed) = seed {
        body["seed"] = json!(seed);
    }
    HttpRequest {
        method: "POST",
        url: format!("{}/chat/completions", prefs.endpoint()),
        headers: headers(prefs, key, true),
        body: body.to_string(),
        bytes: Vec::new(),
    }
}

fn gemini_request(
    prefs: &ImagePrefs,
    key: &str,
    prompt: &str,
    png: Option<&[u8]>,
    aspect: Option<Aspect>,
    size: Option<&sizing::SizePlan>,
    seed: Option<u64>,
) -> HttpRequest {
    let mut parts = Vec::new();
    if let Some(png) = png {
        parts.push(json!({"inline_data": {"mime_type": "image/png", "data": b64(png)}}));
    }
    parts.push(json!({"text": prompt}));
    let mut config = json!({"responseModalities": ["TEXT", "IMAGE"]});
    if let Some(a) = aspect {
        config["imageConfig"] = json!({"aspectRatio": a.ratio()});
        if let Some(tier) = size.and_then(|s| s.tier) {
            config["imageConfig"]["imageSize"] = json!(tier);
        }
    }
    if let Some(seed) = seed {
        config["seed"] = json!(seed);
    }
    let body = json!({
        "contents": [{"role": "user", "parts": parts}],
        "generationConfig": config,
    });
    HttpRequest {
        method: "POST",
        url: format!(
            "{}/models/{}:generateContent",
            prefs.endpoint(),
            prefs.model()
        ),
        headers: headers(prefs, key, true),
        body: body.to_string(),
        bytes: Vec::new(),
    }
}

/// The request for new pictures that follow a reference picture.
fn build_reference_sized(
    prefs: &ImagePrefs,
    key: &str,
    prompt: &str,
    png: &[u8],
    aspect: Aspect,
    size: Option<&sizing::SizePlan>,
    seed: Option<u64>,
) -> HttpRequest {
    match prefs.provider {
        ImageProvider::Gemini => {
            gemini_request(prefs, key, prompt, Some(png), Some(aspect), size, seed)
        }
        ImageProvider::OpenRouter => {
            openrouter_request(prefs, key, prompt, Some(png), Some(aspect), size, seed)
        }
        // The edits address of OpenAI takes no seed.
        ImageProvider::OpenAi => build_edit_sized(
            prefs,
            key,
            prompt,
            png,
            false,
            size.and_then(|s| s.pixels.as_deref()),
        ),
    }
}

/// The SVG document in a reply: an ```svg block, else the first
/// `<svg ...>...</svg>`.
pub fn extract_svg(reply: &str) -> Option<String> {
    let start = reply.find("<svg")?;
    let end = reply[start..].rfind("</svg>")? + start + "</svg>".len();
    let svg = reply.get(start..end)?.trim().to_string();
    (svg.len() <= 2 * 1024 * 1024).then_some(svg)
}

/// The request for the service's models.
pub fn build_models(prefs: &ImagePrefs, key: &str) -> HttpRequest {
    // The Gemini API lists 50 models a page unless asked for more: its
    // image models past the first page never showed.
    let url = match prefs.provider {
        ImageProvider::Gemini => format!("{}/models?pageSize=1000", prefs.endpoint()),
        ImageProvider::OpenAi | ImageProvider::OpenRouter => format!("{}/models", prefs.endpoint()),
    };
    HttpRequest {
        method: "GET",
        url,
        headers: headers(prefs, key, false),
        body: String::new(),
        bytes: Vec::new(),
    }
}

/// An error reply said plainly, as for drawings ([`crate::ai::http_error`]).
fn http_error(r: &HttpResponse, v: Option<&Value>) -> String {
    crate::ai::http_error(r, v)
}

/// True when `words` (lower case) hold "limit: 0" as a whole number: a
/// quota of nothing, not one of 0.5 or 05.
fn names_a_zero_limit(words: &str) -> bool {
    const MARK: &str = "limit: 0";
    words.match_indices(MARK).any(|(at, _)| {
        !words[at + MARK.len()..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit() || c == '.')
    })
}

/// Why the image model cannot be used, said plainly with what to do
/// (#2042), for the two error replies that say so; `None` for any other
/// reply, which keeps its usual message ([`crate::ai::http_error`]).
///
/// - 429 whose message names a limit of 0: the plan of the key gives the
///   model no quota at all, which is how Google's free keys answer for
///   the image models. The usual message for 429 ("wait a little and try
///   again") sent the user round in circles.
/// - 400 or 404 whose message says the model does not make pictures (it
///   takes no image output, or does not answer `generateContent`).
///
/// The service's own words follow, as in the other messages.
pub fn image_model_error(model: &str, r: &HttpResponse) -> Option<String> {
    if (200..300).contains(&r.status) {
        return None;
    }
    let v: Option<Value> = serde_json::from_str(&r.body).ok();
    let said = crate::ai::service_words(r, v.as_ref());
    let lower = said.to_ascii_lowercase();
    let key = match r.status {
        429 if names_a_zero_limit(&lower) => "aiimg.error_no_quota",
        400 | 404
            if lower.contains("modalit")
                || lower.contains("not supported for generatecontent")
                || lower.contains("only supports text")
                || lower.contains("does not support image") =>
        {
            "aiimg.error_not_image_model"
        }
        _ => return None,
    };
    let mut out = trf(key, &[("model", model), ("status", &r.status.to_string())]);
    if !said.is_empty() {
        out.push(' ');
        out.push_str(&trf("ai.error_said", &[("message", &said)]));
    }
    Some(out)
}

/// The image models a service lists.
pub fn parse_models(provider: ImageProvider, r: &HttpResponse) -> Result<Vec<String>, String> {
    let v: Option<Value> = serde_json::from_str(&r.body).ok();
    if !(200..300).contains(&r.status) {
        return Err(http_error(r, v.as_ref()));
    }
    let v = v.ok_or_else(|| tr("ai.unreadable_reply"))?;
    let all: Vec<String> = match provider {
        ImageProvider::Gemini => v
            .get("models")
            .and_then(|m| m.as_array())
            .map(|l| {
                l.iter()
                    // Pictures are asked for with `generateContent`: a
                    // model the service says does not answer it (the
                    // Imagen models, which take `predict`) only fails
                    // when picked (#2039).
                    .filter(|m| {
                        match m
                            .get("supportedGenerationMethods")
                            .and_then(|s| s.as_array())
                        {
                            Some(methods) => methods
                                .iter()
                                .any(|x| x.as_str() == Some("generateContent")),
                            None => true,
                        }
                    })
                    .filter_map(|m| m.get("name").and_then(|n| n.as_str()))
                    .map(|n| n.trim_start_matches("models/").to_string())
                    .collect()
            })
            .unwrap_or_default(),
        ImageProvider::OpenAi => v
            .get("data")
            .and_then(|d| d.as_array())
            .map(|l| {
                l.iter()
                    .filter_map(|m| m.get("id").and_then(|i| i.as_str()))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        // OpenRouter says which models give pictures (#4296).
        ImageProvider::OpenRouter => v
            .get("data")
            .and_then(|d| d.as_array())
            .map(|l| {
                l.iter()
                    .filter(|m| {
                        m.pointer("/architecture/output_modalities")
                            .and_then(|o| o.as_array())
                            .is_some_and(|o| o.iter().any(|x| x.as_str() == Some("image")))
                    })
                    .filter_map(|m| m.get("id").and_then(|i| i.as_str()))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
    };
    // The image models among them, told by their names; a service whose
    // image models have other names (a server of the user's) offers them
    // all, rather than none.
    let images: Vec<String> = all
        .iter()
        .filter(|i| i.contains("image") || i.starts_with("dall-e"))
        .cloned()
        .collect();
    let ids = if images.is_empty() { all } else { images };
    if ids.is_empty() {
        return Err(tr("ai.no_models"));
    }
    Ok(ids)
}

/// The pictures of a reply (as the bytes of their files), or why there
/// are none.
pub fn parse_images(provider: ImageProvider, r: &HttpResponse) -> Result<Vec<Vec<u8>>, String> {
    let v: Option<Value> = serde_json::from_str(&r.body).ok();
    if !(200..300).contains(&r.status) {
        return Err(http_error(r, v.as_ref()));
    }
    let v = v.ok_or_else(|| tr("ai.unreadable_reply"))?;
    let mut encoded: Vec<&str> = Vec::new();
    // Pictures the model made while thinking, oldest first.
    let mut drafts: Vec<&str> = Vec::new();
    let mut said = String::new();
    match provider {
        ImageProvider::Gemini => {
            if let Some(reason) = v
                .pointer("/promptFeedback/blockReason")
                .and_then(|b| b.as_str())
            {
                return Err(trf("aiimg.refused", &[("why", reason)]));
            }
            for c in v
                .get("candidates")
                .and_then(|c| c.as_array())
                .into_iter()
                .flatten()
            {
                for p in c
                    .pointer("/content/parts")
                    .and_then(|p| p.as_array())
                    .into_iter()
                    .flatten()
                {
                    // What a thinking model made on its way (parts marked
                    // `thought`: its notes and the drafts of the picture)
                    // is not the answer: the Gemini Pro image model sends
                    // them before the final picture, and they were placed
                    // and traced like it (#2042).
                    let thought = p.get("thought").and_then(|t| t.as_bool()) == Some(true);
                    let data = p
                        .get("inlineData")
                        .or_else(|| p.get("inline_data"))
                        .and_then(|d| d.get("data"))
                        .and_then(|d| d.as_str());
                    if let Some(d) = data {
                        if thought {
                            drafts.push(d);
                        } else {
                            encoded.push(d);
                        }
                    } else if let Some(t) = p.get("text").and_then(|t| t.as_str()) {
                        if !thought {
                            said.push_str(t);
                        }
                    }
                }
            }
            // A reply with drafts only: the last one is the picture.
            if encoded.is_empty() {
                encoded.extend(drafts.last());
            }
        }
        ImageProvider::OpenAi => {
            for d in v
                .get("data")
                .and_then(|d| d.as_array())
                .into_iter()
                .flatten()
            {
                // Services that copy this API send an empty `b64_json`
                // beside a link (#4973): read as no picture, not as one
                // that cannot be read.
                if let Some(s) = d
                    .get("b64_json")
                    .and_then(|s| s.as_str())
                    .filter(|s| !s.trim().is_empty())
                {
                    encoded.push(s);
                } else if d.get("url").and_then(|u| u.as_str()).is_some_and(|u| !u.is_empty()) {
                    return Err(tr("aiimg.url_reply"));
                }
            }
        }
        // The pictures of the chat reply, as `data:` addresses (#4296).
        ImageProvider::OpenRouter => {
            for c in v
                .get("choices")
                .and_then(|c| c.as_array())
                .into_iter()
                .flatten()
            {
                let Some(m) = c.get("message") else {
                    continue;
                };
                for i in m.get("images").and_then(|i| i.as_array()).into_iter().flatten() {
                    if let Some(u) = i.pointer("/image_url/url").and_then(|u| u.as_str()) {
                        if u.starts_with("http") {
                            return Err(tr("aiimg.url_reply"));
                        }
                        encoded.push(u);
                    }
                }
                if let Some(t) = m.get("content").and_then(|t| t.as_str()) {
                    said.push_str(t);
                }
            }
        }
    }
    let images: Vec<Vec<u8>> = encoded.into_iter().filter_map(decode_picture).collect();
    if images.is_empty() {
        let said = said.trim();
        return Err(if said.is_empty() {
            tr("aiimg.no_image")
        } else {
            trf(
                "aiimg.no_image_said",
                &[("text", &said.chars().take(300).collect::<String>())],
            )
        });
    }
    Ok(images)
}

/// The bytes of a picture sent as text: plain base64, or the way other
/// services send it (#4973): as a `data:` address, with line breaks, in
/// the URL alphabet or without the closing `=`.
fn decode_picture(s: &str) -> Option<Vec<u8>> {
    use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
    let s = s.trim();
    let s = match s.strip_prefix("data:") {
        Some(rest) => rest.split_once(',').map_or(rest, |(_, data)| data),
        None => s,
    };
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if s.is_empty() {
        return None;
    }
    [STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD]
        .iter()
        .find_map(|e| e.decode(&s).ok())
        .filter(|b| !b.is_empty())
}

/// Why the picture file `bytes` cannot be read, naming its kind when it
/// is one TraceDraw does not read (#4973).
pub fn unreadable_picture(bytes: &[u8]) -> String {
    let kind = if bytes.len() > 12 && &bytes[4..8] == b"ftyp" {
        match &bytes[8..12] {
            b"avif" | b"avis" => Some("AVIF"),
            b"heic" | b"heix" | b"mif1" | b"msf1" => Some("HEIC"),
            _ => None,
        }
    } else if bytes.starts_with(&[0xFF, 0x0A]) || bytes.starts_with(b"\0\0\0\x0CJXL ") {
        Some("JPEG XL")
    } else {
        None
    };
    match kind {
        Some(k) => trf("aiimg.unreadable_kind", &[("kind", k)]),
        None => tr("aiimg.unreadable_image"),
    }
}

/// A picture file (PNG, JPEG or WebP) as PNG with its size.
pub fn to_png(bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    Some((crate::bitmap_fx::encode(&img)?, w, h))
}

/// Make the pure green a service painted behind the subject transparent:
/// full green goes, colours far from it stay, and edges in between keep
/// part of their opacity with the green taken out of them.
pub fn chroma_key(img: &mut image::RgbaImage) {
    const LOW: f32 = 40.0;
    const HIGH: f32 = 120.0;
    for p in img.pixels_mut() {
        let [r, g, b, a] = p.0;
        let others = r.max(b) as f32;
        let green = g as f32 - others;
        if green <= LOW {
            continue;
        }
        let keep = ((HIGH - green) / (HIGH - LOW)).clamp(0.0, 1.0);
        // Take the green spill out of what stays.
        let g2 = (g as f32).min(others).round() as u8;
        p.0 = [r, g2, b, (a as f32 * keep).round() as u8];
    }
}

/// The picture already has see-through parts.
pub(crate) fn has_transparency(img: &image::RgbaImage) -> bool {
    img.pixels().any(|p| p.0[3] < 250)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResultMeta {
    pub model: Option<String>,
    pub seed: Option<u64>,
    pub elapsed_ms: Option<u64>,
}

/// One timer per dispatched request, including retries and linked downloads.
struct ResultRequest {
    model: Option<String>,
    seed: Option<u64>,
    started: web_time::Instant,
}

impl ResultRequest {
    fn new(prefs: &ImagePrefs, seed: Option<u64>) -> Self {
        Self {
            model: Some(prefs.model()),
            seed: if prefs.provider == ImageProvider::OpenAi { None } else { seed },
            started: web_time::Instant::now(),
        }
    }

    fn completed(&self) -> ResultMeta {
        ResultMeta {
            model: self.model.clone(),
            seed: self.seed,
            elapsed_ms: Some(self.started.elapsed().as_millis() as u64),
        }
    }
}

/// A picture the service made.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GenImage {
    pub meta: ResultMeta,
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl GenImage {
    /// Both Insert and a drag start with the same aspect-preserving size.
    pub(crate) fn placement_size(&self, page: tracedraw_core::Size) -> tracedraw_core::Size {
        let scale = (page.width * 0.8 / self.width as f64)
            .min(page.height * 0.8 / self.height as f64);
        tracedraw_core::Size::new(self.width as f64 * scale, self.height as f64 * scale)
    }
}

/// A reference picture: the source of Remix, an example for Create.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceImage {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// The bitmap it came from, for a remix to go over it.
    pub shape: Option<ShapeId>,
}

/// How Create vectors makes its curves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VectorEngine {
    /// A flat picture from the image service, traced into curves.
    #[default]
    Trace,
    /// An SVG drawing written by the drawing service.
    Svg,
}

/// What the docker makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Create,
    Remix,
    Vector,
    /// Draw and change the drawing's objects from a request in words,
    /// through the drawing service (see `ai.rs`).
    Draw,
}

/// The most reference pictures the new panel takes.
pub const MAX_REFERENCES: usize = 4;

/// The resolution asked for in the new panel (a hint for services that
/// take one; the classic providers size by aspect alone).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageResolution {
    #[default]
    K1,
    K2,
    K4,
}

impl ImageResolution {
    pub const ALL: [ImageResolution; 3] = [
        ImageResolution::K1,
        ImageResolution::K2,
        ImageResolution::K4,
    ];

    pub fn key(self) -> &'static str {
        match self {
            ImageResolution::K1 => "aigen.res_1k",
            ImageResolution::K2 => "aigen.res_2k",
            ImageResolution::K4 => "aigen.res_4k",
        }
    }
}

/// How the pictures of one order are sent: all at once or round by round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageGenMode {
    #[default]
    Concurrent,
    Sequential,
}

impl ImageGenMode {
    pub const ALL: [ImageGenMode; 2] = [ImageGenMode::Concurrent, ImageGenMode::Sequential];

    pub fn key(self) -> &'static str {
        match self {
            ImageGenMode::Concurrent => "aigen.mode_concurrent",
            ImageGenMode::Sequential => "aigen.mode_sequential",
        }
    }
}

/// Which results the gallery shows (E105): every attempt, only the
/// pictures that were made, or only the failed ones. Filtering changes
/// what the panel draws, never the data: the failed entries stay in the
/// list until they are thrown away by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResultFilter {
    #[default]
    All,
    Ok,
    Failed,
}

impl ResultFilter {
    pub const ALL: [ResultFilter; 3] = [
        ResultFilter::All,
        ResultFilter::Ok,
        ResultFilter::Failed,
    ];

    pub fn key(self) -> &'static str {
        match self {
            ResultFilter::All => "aigen.results_filter_all",
            ResultFilter::Ok => "aigen.results_filter_ok",
            ResultFilter::Failed => "aigen.results_filter_failed",
        }
    }

    /// Whether the failed attempts are in the view.
    pub fn shows_failed(self) -> bool {
        matches!(self, ResultFilter::All | ResultFilter::Failed)
    }

    /// Whether the pictures made are in the view.
    pub fn shows_pictures(self) -> bool {
        matches!(self, ResultFilter::All | ResultFilter::Ok)
    }
}

/// The order the gallery draws the results in (E105): newest first, as
/// the list keeps them, or largest first. Sorting changes only the
/// order the cards are drawn in, never the list itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResultSort {
    #[default]
    Newest,
    Largest,
}

impl ResultSort {
    pub const ALL: [ResultSort; 2] = [ResultSort::Newest, ResultSort::Largest];

    pub fn key(self) -> &'static str {
        match self {
            ResultSort::Newest => "aigen.results_sort_new",
            ResultSort::Largest => "aigen.results_sort_size",
        }
    }
}

/// Where the requests stand.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum ImageStatus {
    #[default]
    Idle,
    /// `done` of `total` answers are in.
    Waiting {
        done: usize,
        total: usize,
    },
    /// This many pictures were made.
    Done(usize),
    Listed(usize),
    Failed(String),
}

pub(crate) enum Job {
    Generate { vector: bool },
    Compare(crate::ai_model_compare::Side),
    Svg,
    Remix { source: Option<ShapeId> },
    Cutout { shape: ShapeId, chroma: bool },
    Models,
    /// Turn Object in 3D (`ai_photo.rs`).
    Turn { source: ShapeId, transparent: bool },
    /// Depth Map (`ai_photo.rs`).
    Depth { shape: ShapeId, place: bool },
    /// Sketch to Curves (`ai_photo.rs`).
    Sketch { source: ShapeId },
    /// Remove Object (`ai_photo.rs`).
    RemoveObject { shape: ShapeId },
    /// Edit Selection with AI (`ai_photo.rs`, #4171): the part sent, the
    /// picture's size and the selection.
    EditArea {
        shape: ShapeId,
        area: [u32; 4],
        size: (u32, u32),
        sel: Box<image::GrayImage>,
    },
}

/// A request on its way, with its further tries while the service is
/// busy (`ai_retry.rs`).
struct Pending {
    request: Option<ResultRequest>,
    call: crate::ai_retry::Call,
    job: Job,
    model_scope: Option<(ImageProvider, String)>,
}

/// A picture link of an answer, being downloaded (E10).
///
/// The download runs on its own thread, so the window keeps answering
/// while the picture comes. The job the picture belongs to travels with
/// it, so the picture that comes is placed as the job asks.
struct PendingLink {
    request: Option<ResultRequest>,
    params: crate::ai_candidates::CandidateParams,
    job: LinkJob,
    rx: std::sync::mpsc::Receiver<Result<Vec<Vec<u8>>, String>>,
}

/// What to do with a picture that came from a link.
///
/// The link answer of a Generate or a Remix goes into the drawing as the
/// picture itself does; any other job keeps the picture in the results.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinkJob {
    Generate { vector: bool },
    Compare(crate::ai_model_compare::Side),
    Remix { source: Option<ShapeId> },
    Other,
}

impl LinkJob {
    /// The job a picture link belongs to.
    fn of(job: &Job) -> LinkJob {
        match job {
            Job::Generate { vector } => LinkJob::Generate { vector: *vector },
            Job::Compare(side) => LinkJob::Compare(*side),
            Job::Remix { source } => LinkJob::Remix { source: *source },
            _ => LinkJob::Other,
        }
    }
}

/// The image service's state for the session.
pub struct ImageSession {
    pub(crate) usage: SessionUsage,
    pub mode: Mode,
    pub(crate) compare: comparison::Comparison,
    pub prompt: String,
    pub negative_prompt: crate::ai_features::NegativePrompt,
    pub remix_prompt: String,
    pub aspect: Aspect,
    pub style: Option<usize>,
    pub palette: Option<usize>,
    pub vector_style: Option<usize>,
    pub vector_engine: VectorEngine,
    pub count: u8,
    /// Reference pictures of Create (up to [`MAX_REFERENCES`]).
    pub references: Vec<SourceImage>,
    /// The picker owns this token until cancellation or the last file.
    /// Importing must not start the service's progress or polling loop.
    reference_pick: std::sync::Weak<()>,
    /// Resolution and batching chosen in the new panel.
    pub resolution: ImageResolution,
    pub gen_mode: ImageGenMode,
    pub per_round: u8,
    /// The random seed of the last and next generation, shown in the
    /// panel and reused while [`ImageSession::seed_locked`] holds
    /// (#419). None: the next generation draws one.
    pub seed: Option<u64>,
    /// Whether `seed` stays for the next generation instead of being
    /// redrawn.
    pub seed_locked: bool,
    /// The reference picture (Remix needs one; Create may use one).
    pub source: Option<SourceImage>,
    /// Pictures go into the drawing as they come (else only to Results).
    pub auto_place: bool,
    /// The settings are folded away to show the results.
    pub folded: bool,
    /// The information page shows instead of the settings.
    pub info: bool,
    pub status: ImageStatus,
    /// Newest first.
    pub results: Vec<GenImage>,
    /// Per drawing. Two starts can share a clock tick or produce identical pixels.
    pub(crate) picture_batch: u64,
    pub(crate) generation_started: Option<web_time::Instant>,
    /// The drawing and page an automatic insertion was requested on.
    placement_target: Option<(u64, tracedraw_core::PageId)>,
    pub(crate) queue_summary: String,
    /// The candidate previewed in Results. Previewing never changes the drawing.
    pub result_index: usize,
    /// Which results the gallery shows (E105): every attempt, only the
    /// pictures made, or only the failed ones. View only.
    pub result_filter: ResultFilter,
    /// The order the gallery draws the results in (E105). View only.
    pub result_sort: ResultSort,
    pub(crate) enlargement: Option<(u64, std::sync::mpsc::Receiver<(GenImage, Option<GenImage>)>)>,
    /// The last replacement and its persistent identity, so switching candidates
    /// can reuse it without hiding another original or touching another drawing.
    replacement: Option<(ShapeId, tracedraw_core::document::Uid)>,
    pub models: Vec<String>,
    pub(crate) models_scope: Option<(ImageProvider, String)>,
    /// A failed model lookup leaves the built-in choices available.
    pub models_fallback: bool,
    /// Turn Object in 3D's last settings (`ai_photo.rs`).
    pub turn: crate::ai_photo::TurnState,
    /// Sketch to Curves' last request.
    pub sketch: crate::ai_photo::SketchState,
    /// The last depth map that came, for its bitmap (255 nearest), until
    /// the photo editor takes it (`App::ai_take_depth`).
    pub depth: Option<(ShapeId, image::GrayImage)>,
    pending: Vec<Pending>,
    /// Picture count is independent of the number of HTTP requests.
    pub(crate) progress: Option<crate::ai_progress::Progress>,
    samples: Option<generation::Samples>,
    order: Option<rounds::Order>,
    pub(crate) outcome: Option<rounds::Outcome>,
    /// The picture links being downloaded, each on its own thread.
    pending_links: Vec<PendingLink>,
    total: usize,
    /// Pictures completed by the current order. Placing an existing result
    /// again must not add work to the generation queue.
    pub(crate) made: usize,
    pub(crate) errors: Vec<String>,
    /// Tests: answers requests at once instead of the network.
    pub fake: Option<fn(&HttpRequest) -> HttpResult>,
    /// Tests: the requests sent, newest last.
    pub sent: Vec<HttpRequest>,
    /// Tests: the wait before a request is sent again, in place of the
    /// real waits (none: every try at once).
    pub fake_wait: std::time::Duration,
}

/// The next random seed (#419): the current one is stepped through a
/// linear congruential generator, a missing one comes from the clock, so
/// the seed for a generation is always there and never the input again.
/// The chain is deterministic: the same seed always asks for the same
/// next seed, and the offline mock turns the seed into the same picture.
pub fn next_seed(current: Option<u64>) -> Option<u64> {
    Some(match current {
        Some(seed) => seed_step(seed),
        None => clock_seed(),
    })
}

/// One step of the generator from the Numerical Recipes book (the MMIX
/// constants): the whole 64-bit circle, no panic, no dependency.
fn seed_step(seed: u64) -> u64 {
    seed.wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407)
}

/// A seed from the clock. The web build reads the time through
/// `web_time`, and a clock without a readable epoch (some test and
/// sandbox environments) still gives a fixed seed instead of failing.
fn clock_seed() -> u64 {
    let nanos = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    seed_step(nanos ^ (nanos >> 32))
}

impl Default for ImageSession {
    fn default() -> Self {
        ImageSession {
            usage: SessionUsage::default(),
            mode: Mode::default(),
            compare: Default::default(),
            prompt: String::new(),
            negative_prompt: Default::default(),
            remix_prompt: String::new(),
            aspect: Aspect::default(),
            style: None,
            palette: None,
            vector_style: None,
            vector_engine: VectorEngine::Trace,
            count: 1,
            references: Vec::new(),
            reference_pick: Default::default(),
            resolution: ImageResolution::default(),
            gen_mode: ImageGenMode::default(),
            per_round: 1,
            seed: None,
            seed_locked: false,
            source: None,
            auto_place: true,
            folded: false,
            info: false,
            status: ImageStatus::default(),
            results: Vec::new(),
            picture_batch: 0,
            generation_started: None,
            placement_target: None,
            queue_summary: String::new(),
            result_index: 0,
            result_filter: ResultFilter::default(),
            result_sort: ResultSort::default(),
            enlargement: None,
            replacement: None,
            models: Vec::new(),
            models_scope: None,
            models_fallback: false,
            turn: Default::default(),
            sketch: Default::default(),
            depth: None,
            pending: Vec::new(),
            progress: None,
            samples: None,
            order: None,
            outcome: None,
            pending_links: Vec::new(),
            total: 0,
            made: 0,
            errors: Vec::new(),
            fake: None,
            sent: Vec::new(),
            fake_wait: std::time::Duration::ZERO,
        }
    }
}

impl ImageSession {
    pub(crate) fn picking_references(&self) -> bool {
        self.reference_pick.strong_count() != 0
    }

    pub(crate) fn cancel_reference_pick(&mut self) {
        self.reference_pick = Default::default();
    }

    /// A single picture selected in Remix or Vector is not a Create attachment.
    pub(crate) fn choose_mode(&mut self, mode: Mode) {
        if mode != self.mode {
            self.cancel_reference_pick();
        }
        if mode == Mode::Create && self.mode != Mode::Create {
            self.source = self.references.first().cloned();
        }
        self.mode = mode;
    }

    pub(crate) fn forget_model_list(&mut self) {
        self.models.clear();
        self.models_scope = None;
        self.models_fallback = false;
        let count = self.pending.len();
        self.pending.retain(|p| !matches!(p.job, Job::Models));
        if !self.busy()
            && (self.pending.len() != count
                || matches!(self.status, ImageStatus::Listed(_) | ImageStatus::Failed(_)))
        {
            self.status = ImageStatus::Idle;
        }
    }

    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
            || !self.pending_links.is_empty()
            || self.samples.as_ref().is_some_and(|s| !s.jobs.is_empty())
            || self.round_queued()
    }

    /// The note to show while a request waits to be sent again because
    /// the service was busy (#2037); none while every request is out.
    pub fn retry_note(&self) -> Option<String> {
        self.pending
            .iter()
            .find_map(|p| p.call.retrying())
            .map(crate::ai_retry::note)
    }

    /// Keep `sent` to its newest eight.
    fn remember_sent(&mut self, http: HttpRequest) {
        self.sent.push(http);
        if self.sent.len() > 8 {
            self.sent.remove(0);
        }
    }
}

impl App {
    /// Download the picture link of an answer on its own thread, so the
    /// window keeps answering while the picture comes.
    ///
    /// The download is made by [`crate::ai_image_result::ingest_result`]
    /// with the real fetcher, so every hop of the link is checked before
    /// it is asked for and a hop to a refused place stops the download.
    fn ai_image_start_link(
        &mut self,
        request: Option<ResultRequest>,
        body: String,
        params: crate::ai_candidates::CandidateParams,
        job: Job,
    ) {
        let (tx, rx) = std::sync::mpsc::channel();
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::thread::spawn(move || {
                let fetcher = crate::ai_image_result::NetFetcher;
                let result = crate::ai_image_result::ingest_result(&fetcher, &body)
                    .map(|images| {
                        images
                            .into_iter()
                            .map(|image| image.bytes)
                            .collect::<Vec<Vec<u8>>>()
                    })
                    .map_err(|e| crate::ai_candidates::redact_message(&crate::ai_candidates::ingest_message(&e)));
                let _ = tx.send(result);
            });
        }
        // The browser build has no synchronous fetcher: a link cannot be
        // downloaded there.
        #[cfg(target_arch = "wasm32")]
        {
            let _ = body;
            let _ = tx.send(Err(crate::i18n::tr("aigen.cand_error_fetch")));
        }
        self.ai_image.pending_links.push(PendingLink {
            request,
            params,
            job: LinkJob::of(&job),
            rx,
        });
    }

    /// Take in the picture links that came. True while some are still on
    /// their way.
    pub fn ai_image_poll_links(&mut self) -> bool {
        if !self.ai_image.pending_links.is_empty() && self.cancel_stale_placement() {
            return false;
        }
        let mut index = 0;
        let mut came = false;
        while index < self.ai_image.pending_links.len() {
            let done = match self.ai_image.pending_links[index].rx.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Some(Err(crate::i18n::tr("aigen.cand_error_fetch")))
                }
            };
            let Some(result) = done else {
                index += 1;
                continue;
            };
            let link = self.ai_image.pending_links.remove(index);
            let meta = link.request.as_ref().map(ResultRequest::completed).unwrap_or_default();
            came = true;
            match result {
                Ok(mut files) => {
                    self.ai_image.limit_pictures(&mut files);
                    if let LinkJob::Compare(_) = link.job {
                        let before = self.ai_image.made;
                        for file in &files {
                            if let Some((png, width, height)) = to_png(file) {
                                self.ai_place_linked_picture(
                                    GenImage { meta: meta.clone(), png, width, height },
                                    link.job,
                                );
                            }
                        }
                        if self.ai_image.made == before {
                            self.ai_image.errors.push(tr("aiimg.unreadable_image"));
                        }
                        self.record_image_reply(self.ai_image.made > before, LocalRate::Picture);
                        continue;
                    }
                    // The pictures go into the candidate pool (E10) and
                    // into the results, and are placed as they come.
                    let pictures = crate::ai_candidates::pictures_into_pool(
                        &files,
                        &link.params,
                        &mut self.ai_candidates,
                        crate::ai_image_result::ImageSource::Url,
                    );
                    self.record_image_reply(!pictures.is_empty(), LocalRate::Picture);
                    if pictures.is_empty() {
                        self.ai_image
                            .errors
                            .push(crate::i18n::tr("aiimg.unreadable_image"));
                    } else {
                        for mut picture in pictures {
                            picture.meta = meta.clone();
                            self.ai_place_linked_picture(picture, link.job.clone());
                        }
                    }
                }
                Err(message) => {
                    self.record_image_reply(false, LocalRate::Picture);
                    self.ai_image.errors.push(crate::ai_candidates::redact_message(&message));
                }
            }
        }
        if came {
            // The pictures that came are in the drawing now: the status
            // says how many were made.
            let done = self.ai_image.total - self.ai_image.pending.len();
            self.ai_image_finish(done);
        }
        !self.ai_image.pending_links.is_empty()
    }

    /// Put a picture that came from a link into the drawing, as a picture
    /// that came in the answer itself is put in.
    fn ai_place_linked_picture(&mut self, img: GenImage, job: LinkJob) {
        match job {
            LinkJob::Generate { vector } => {
                self.receive_picture(&img, None, vector);
                self.ai_keep_result(img);
            }
            LinkJob::Remix { source } => {
                self.receive_picture(&img, source, false);
                self.ai_keep_result(img);
            }
            LinkJob::Compare(side) => {
                self.ai_image.keep_comparison(side, img, crate::ai_image_result::ImageSource::Url);
            }
            LinkJob::Other => {
                self.ai_image.made += 1;
                self.ai_keep_result(img);
            }
        }
    }

    /// AI features are on (Tools > Options > AI).
    pub fn ai_features_on(&self) -> bool {
        self.settings.ai_enabled
    }

    /// The image calls of the AI service, when it can make pictures.
    pub fn ai_image_prefs(&self) -> Option<ImagePrefs> {
        self.settings.ai.image_prefs()
    }

    /// The image models to choose from: the service's image models once
    /// fetched, else the usual ones, with the image model set up first
    /// when it is in neither (see [`crate::ai::model_choices`]). None when
    /// the service makes no pictures.
    pub fn ai_image_model_choices(&self) -> Vec<String> {
        let Some(prefs) = self.ai_image_prefs() else {
            return Vec::new();
        };
        crate::ai::model_choices(
            &[prefs.model()],
            self.ai_image_listed_models(),
            prefs.provider.preset_models(),
        )
    }

    /// A list belongs to the endpoint that returned it.
    pub fn ai_image_listed_models(&self) -> &[String] {
        let scope = self.ai_image_prefs().map(|p| (p.provider, p.endpoint()));
        if scope.is_some() && self.ai_image.models_scope == scope {
            &self.ai_image.models
        } else {
            &[]
        }
    }

    /// The AI service makes pictures (it can, has a model and its key
    /// where one is needed) and AI features are on. The offline mock needs
    /// no service, model or key; AI features being on is enough.
    pub fn ai_image_ready(&self) -> bool {
        if self.settings.ai.mock {
            return self.ai_features_on();
        }
        let Some(p) = self.ai_image_prefs() else {
            return false;
        };
        self.ai_features_on()
            && !p.model().is_empty()
            && (!p.needs_key() || !self.ai.key.trim().is_empty())
    }

    /// Why the picture commands are greyed, for their hover tips: AI
    /// turned off, a service that makes drawings only, or one not set up.
    /// None when they can run.
    pub fn ai_image_tip(&self) -> Option<String> {
        if !self.ai_features_on() {
            Some(tr("aiimg.off"))
        } else if self.settings.ai.mock {
            None
        } else if !self.settings.ai.can_make_pictures() {
            Some(tr("aiui.drawings_only_tip"))
        } else if !self.ai_image_ready() {
            Some(tr("aiui.set_up_tip"))
        } else {
            None
        }
    }

    /// The drawing service (AI Drawing) is set up and AI features are on.
    pub fn ai_drawing_ready(&self) -> bool {
        self.ai_features_on() && self.ai_ready()
    }

    /// The one bitmap selected, for Remix and Remove Background.
    pub fn ai_source_bitmap(&self) -> Option<(ShapeId, tracedraw_core::SharedBytes)> {
        let sel = self.selected_shapes();
        let [s] = sel.as_slice() else {
            return None;
        };
        match &s.kind {
            ShapeKind::Bitmap { png, .. } => Some((s.id, png.clone())),
            _ => None,
        }
    }

    pub(crate) fn ai_image_problem(&self) -> Option<String> {
        if !self.ai_features_on() {
            Some(tr("aiimg.off"))
        } else if self.settings.ai.mock {
            // Offline mock: no service, key or model needed; a document is.
            if self.has_document() {
                None
            } else {
                Some(tr("ai.need_document"))
            }
        } else if !self.settings.ai.can_make_pictures() {
            Some(tr("aiui.drawings_only_tip"))
        } else if !self.ai_image_ready() {
            Some(tr("aiimg.not_set_up"))
        } else if !self.has_document() {
            Some(tr("ai.need_document"))
        } else {
            None
        }
    }

    /// Send `http` for `job`. A service that is busy for the moment is
    /// asked again by itself, a few times (`ai_retry.rs`, #2037).
    pub(crate) fn ai_image_send(&mut self, http: HttpRequest, job: Job) {
        self.send_with_metadata(http, job, None);
    }

    fn send_with_metadata(&mut self, http: HttpRequest, job: Job, request: Option<ResultRequest>) {
        if !self.ai_features_on() {
            self.ai_image.status = ImageStatus::Failed(tr("aiimg.off"));
            return;
        }
        // Offline mock: fixed-seed sample pictures, no network, no key, nothing sent.
        if self.settings.ai.mock {
            if let Some(queue) = &mut self.ai_image.samples {
                queue.jobs.push_back(job);
            } else {
                self.ai_image_mock(job);
                self.usage_record_mock();
            }
            return;
        }
        // A late reply can still start a picture download. Keep the original
        // target through both stages, independent of the visible docker tab.
        let places = match job {
            Job::Generate { vector } => vector || self.ai_image.auto_place,
            Job::Remix { .. } => self.ai_image.auto_place,
            Job::Svg | Job::Sketch { .. } | Job::Turn { .. } => true,
            Job::Depth { place, .. } => place,
            Job::Compare(_)
            | Job::Cutout { .. }
            | Job::Models
            | Job::RemoveObject { .. }
            | Job::EditArea { .. } => false,
        };
        if places {
            self.ai_image.placement_target = Some((self.engine.instance(), self.page));
        }
        self.ai_image.remember_sent(http.clone());
        let call = crate::ai_retry::Call::start(http, MAX_REPLY, self.ai_image.fake);
        let model_scope = if matches!(job, Job::Models) {
            self.ai_image_prefs().map(|p| (p.provider, p.endpoint()))
        } else {
            None
        };
        self.ai_image.pending.push(Pending { call, job, model_scope, request });
    }

    /// A request nothing is sent for: the offline mock reads only the job.
    fn mock_request() -> HttpRequest {
        HttpRequest {
            method: "POST",
            url: String::new(),
            headers: Vec::new(),
            body: String::new(),
            bytes: Vec::new(),
        }
    }

    /// Offline mock: fixed-seed sample pictures, no network, no key, nothing
    /// sent. Generate and Remix make a deterministic sample PNG; vector
    /// drawings a fixed sample SVG; every other job fails with a message
    /// saying the mock cannot do it.
    fn ai_image_mock(&mut self, job: Job) {
        // Panel orders can span several frames and rounds. Script calls
        // finish synchronously, while Remix and tracing keep their sample.
        let aspect = match &job {
            Job::Generate { vector: false } | Job::Compare(_) => self
                .ai_image
                .order
                .as_ref()
                .and_then(|order| order.mock_aspect)
                .unwrap_or_else(|| self.ai_aspect()),
            _ => Aspect::Landscape43,
        };
        match job {
            Job::Compare(side) => {
                let seed = self.ai_image.seed.unwrap_or(0xF00D_CAFE);
                let seed = match side {
                    crate::ai_model_compare::Side::A => seed,
                    crate::ai_model_compare::Side::B => seed.rotate_left(17) ^ 0x1357_9BDF,
                };
                let seed = seed.wrapping_add(self.ai_image.made as u64);
                let Some(img) = self.mock_picture(seed, aspect) else {
                    return;
                };
                self.ai_image.keep_comparison(side, img, crate::ai_image_result::ImageSource::Base64);
            }
            Job::Generate { vector } => {
                // The session seed (its default when none was drawn)
                // picks the sample, so a locked seed gives the same
                // picture every time (#419).
                let seed = self.ai_image.seed.unwrap_or(0xF00D_CAFE);
                let Some(img) = self.mock_picture(seed, aspect) else {
                    return;
                };
                self.receive_picture(&img, None, vector);
                self.ai_keep_result(img);
            }
            Job::Remix { source } => {
                let Some(img) = self.mock_picture(0xC0FF_EE, aspect) else {
                    return;
                };
                self.receive_picture(&img, source, false);
                self.ai_keep_result(img);
            }
            Job::Svg => {
                self.ai_place_svg(MOCK_SVG);
            }
            _ => {
                self.ai_image.errors.push(tr("aigen.mock_unsupported"));
                self.ai_image.status = ImageStatus::Failed(tr("aigen.mock_unsupported"));
                return;
            }
        }
        // A placement that failed made nothing and left its reason in `errors`.
        if self.ai_image.made == 0 {
            if let Some(e) = self.ai_image.errors.first().cloned() {
                self.ai_image.status = ImageStatus::Failed(e);
                return;
            }
        }
        self.ai_image.status = ImageStatus::Done(self.ai_image.made);
    }

    /// E136: the mock answered, so count it like any other answered
    /// request, by how it ended.
    fn usage_record_mock(&mut self) {
        let ok = matches!(self.ai_image.status, ImageStatus::Done(_));
        self.record_image_reply(ok, LocalRate::Unpriced);
    }

    /// Count the final service reply once, after retries. Downloading a
    /// returned link or placing the result never adds another request.
    fn record_image_reply(&mut self, ok: bool, rate: LocalRate) {
        self.ai_image
            .usage
            .record(&mut self.settings.connections.usage, ok, rate);
    }

    /// The sample picture for `seed`, or records why none was made.
    fn mock_picture(&mut self, seed: u64, aspect: Aspect) -> Option<GenImage> {
        let started = web_time::Instant::now();
        match Self::mock_png(seed, aspect) {
            Some(mut img) => {
                img.meta.seed = Some(seed);
                img.meta.elapsed_ms = Some(started.elapsed().as_millis() as u64);
                Some(img)
            }
            None => {
                self.ai_image.errors.push(tr("aiimg.no_image"));
                self.ai_image.status = ImageStatus::Failed(tr("aiimg.no_image"));
                None
            }
        }
    }

    /// The same seed and dimensions always produce the same sample PNG.
    fn mock_png(seed: u64, aspect: Aspect) -> Option<GenImage> {
        let (width, height) = aspect.mock_dimensions();
        let mut px = Vec::with_capacity((width * height * 4) as usize);
        let mut s = seed;
        for y in 0..height {
            for x in 0..width {
                s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
                let v = (s >> 33) as u8;
                let r = v.wrapping_add(x as u8).wrapping_mul(3);
                let g = v.wrapping_add(y as u8).wrapping_mul(5);
                let b = v.wrapping_mul(7);
                px.extend_from_slice(&[r, g, b, 255]);
            }
        }
        let img = image::RgbaImage::from_raw(width, height, px)?;
        let png = crate::bitmap_fx::encode(&img)?;
        Some(GenImage { meta: ResultMeta::default(), png, width, height })
    }

    pub(crate) fn ai_image_begin(&mut self, total: usize) {
        self.ai_image.generation_started = None;
        self.ai_image.placement_target = None;
        self.ai_image.queue_summary.clear();
        self.ai_image.progress = None;
        self.ai_image.outcome = None;
        self.ai_image.result_index = 0;
        self.ai_image.total = total;
        self.ai_image.made = 0;
        self.ai_image.errors.clear();
        self.ai_image.status = ImageStatus::Waiting { done: 0, total };
    }

    /// The docker's Generate, for its mode.
    pub fn ai_generate(&mut self) {
        self.ai_generate_order(false);
    }

    fn ai_generate_order(&mut self, panel: bool) {
        if self.ai_image.mode == Mode::Create && self.ai_image.picking_references() {
            return;
        }
        if self.ai_image.mode != Mode::Draw && self.ai_image.busy() {
            return;
        }
        self.ai_image.outcome = None;
        // The gallery keeps the parameters of this order, so the
        // pictures that come can be made again the same way (#179).
        // Remix first resolves its reference, including selections from the menu.
        if self.ai_image.mode != Mode::Remix && (!panel || !self.ai_image.comparing()) {
            crate::ai_gallery::gallery_mut(|g| g.begin_order(crate::ai_gallery::panel_params(self)));
        }
        match self.ai_image.mode {
            Mode::Create => self.ai_create_order(false, panel),
            Mode::Vector => self.ai_create(true),
            Mode::Remix => self.ai_remix(),
            Mode::Draw => self.ai_draw(),
        }
    }

    /// The reference picture from the selection: the selected bitmap as
    /// it is, or the selected objects drawn as a picture.
    pub fn ai_source_from_selection(&mut self) {
        if let Some((id, png)) = self.ai_source_bitmap() {
            if let Some(img) = crate::bitmap_fx::decode(&png) {
                self.ai_image.source = Some(SourceImage {
                    png: png.to_vec(),
                    width: img.width(),
                    height: img.height(),
                    shape: Some(id),
                });
                return;
            }
        }
        // Objects of any kind: drawn at a size the services take.
        let Some(b) = self.selection_bounds() else {
            self.ai_image.status = ImageStatus::Failed(tr("aiimg.need_selection"));
            return;
        };
        let longer_in = b.width().max(b.height()).max(0.1) / 25.4;
        let dpi = (1024.0 / longer_in).clamp(10.0, 1200.0);
        match self.render_selection_png(dpi, false) {
            Some((png, w, h, _)) => {
                self.ai_image.source = Some(SourceImage {
                    png,
                    width: w,
                    height: h,
                    shape: None,
                })
            }
            None => self.ai_image.status = ImageStatus::Failed(tr("aiimg.need_selection")),
        }
    }

    /// The reference picture from a file's bytes.
    pub fn ai_source_from_bytes(&mut self, bytes: &[u8]) {
        self.ai_import_picture(bytes, false);
    }

    fn ai_import_picture(&mut self, bytes: &[u8], add_reference: bool) {
        // The list may have filled while the picker was open.
        if add_reference && self.ai_image.references.len() >= MAX_REFERENCES {
            self.ai_image.status = ImageStatus::Failed(tr("aigen.refs_full"));
            return;
        }
        match to_png(bytes) {
            Some((png, width, height)) => {
                let img = SourceImage {
                    png,
                    width,
                    height,
                    shape: None,
                };
                if add_reference {
                    self.ai_image.references.push(img);
                    self.ai_image.source = self.ai_image.references.first().cloned();
                } else {
                    self.ai_image.source = Some(img);
                }
            }
            None => {
                self.ai_image.status = ImageStatus::Failed(tr("aiimg.unreadable_image"));
            }
        }
    }

    /// Pick a picture file as the reference picture.
    pub fn ai_source_from_file(&mut self) {
        self.ai_pick_picture(false);
    }

    // The picker drops its callback on cancellation. Keep the destination
    // with that callback so the next import cannot inherit it.
    fn ai_pick_picture(&mut self, add_reference: bool) {
        let batch = add_reference.then(|| {
            let token = std::sync::Arc::new(());
            self.ai_image.reference_pick = std::sync::Arc::downgrade(&token);
            token
        });
        let drawing = self.engine.instance();
        let mode = self.ai_image.mode;
        let picker = crate::files::Dialog::new().add_filter(
            tr("aiimg.picture_files"),
            &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff"],
        );
        let visit = move |app: &mut App, path: &std::path::Path| {
            if app.engine.instance() != drawing
                || app.ai_image.mode != mode
                || batch.as_ref().is_some_and(|token| {
                    app.ai_image.busy()
                        || !app.ai_image.reference_pick.ptr_eq(&std::sync::Arc::downgrade(token))
                })
            {
                return false;
            }
            match crate::files::read(path) {
                Ok(bytes) if add_reference => app.ai_import_picture(&bytes, true),
                Ok(bytes) => app.ai_source_from_bytes(&bytes),
                Err(e) => app.ai_image.status = ImageStatus::Failed(e.to_string()),
            }
            // A bad picture does not consume a slot or stop the rest.
            app.ai_image.references.len() < MAX_REFERENCES
        };
        if add_reference {
            picker.pick_files_while(self, visit);
        } else {
            picker.pick_file(self, move |app, path| {
                visit(app, &path);
            });
        }
    }

    /// Switch the picture service from the new panel's provider list:
    /// the shared AI endpoint and its picture model go with it.
    pub fn ai_image_set_provider(&mut self, provider: ImageProvider) {
        use crate::ai::Provider as ChatProvider;
        let previous = match self.settings.ai.image_support() {
            crate::ai::ImageSupport::OpenAi => Some(ImageProvider::OpenAi),
            crate::ai::ImageSupport::Gemini => Some(ImageProvider::Gemini),
            crate::ai::ImageSupport::OpenRouter => Some(ImageProvider::OpenRouter),
            _ => None,
        };
        if previous == Some(provider) {
            return;
        }
        if let Some(previous) = previous {
            let model = self.settings.ai.image_model.trim();
            if !model.is_empty() {
                self.settings.ai.image_models_by_provider
                    .insert(previous.settings_key().to_string(), model.to_string());
            }
        }
        self.settings.ai.provider = ChatProvider::OpenAiCompatible;
        self.settings.ai.endpoint = match provider {
            ImageProvider::OpenAi => "https://api.openai.com/v1/chat/completions".to_string(),
            ImageProvider::Gemini => {
                "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions"
                    .to_string()
            }
            ImageProvider::OpenRouter => format!("{OPENROUTER_BASE}/chat/completions"),
        };
        self.settings.ai.image_model = self.settings.ai.image_models_by_provider
            .get(provider.settings_key())
            .cloned()
            .unwrap_or_else(|| provider.default_model().to_string());
        self.ai_forget_service();
    }

    /// Add the selected picture (or the selection drawn as one) to the
    /// new panel's reference list, up to [`MAX_REFERENCES`].
    pub fn ai_reference_from_selection(&mut self) {
        if self.ai_image.picking_references() {
            return;
        }
        if self.ai_image.references.len() >= MAX_REFERENCES {
            self.ai_image.status = ImageStatus::Failed(tr("aigen.refs_full"));
            return;
        }
        self.ai_image.source = None;
        self.ai_source_from_selection();
        if let Some(img) = self.ai_image.source.take() {
            self.ai_image.references.push(img);
        }
        self.ai_image.source = self.ai_image.references.first().cloned();
    }

    /// Append picked pictures in order until the Create list is full.
    pub fn ai_reference_from_file(&mut self) {
        if self.ai_image.picking_references() || self.ai_image.busy() {
            return;
        }
        if self.ai_image.references.len() >= MAX_REFERENCES {
            self.ai_image.status = ImageStatus::Failed(tr("aigen.refs_full"));
            return;
        }
        self.ai_pick_picture(true);
    }

    /// Take one reference picture out of the new panel's list.
    pub fn ai_remove_reference(&mut self, index: usize) {
        if index < self.ai_image.references.len() {
            self.ai_image.references.remove(index);
            self.ai_image.source = self.ai_image.references.first().cloned();
        }
    }

    /// Put the reference picture at `from` at the place `to`: the order
    /// of the reference materials is the user's own (#174).
    ///
    /// The first picture of the list is the one the service takes as the
    /// example, so the list and the reference picture the panel shows
    /// are put back in step with each other. The picture at the new
    /// first place is copied once, as the panel shows it on its own;
    /// the pictures themselves are not copied, they only change their
    /// place in the list.
    ///
    /// False when a place is not there, or when both places are the
    /// same; nothing changes then.
    ///
    /// The panel calls this with the two places of a drag (see
    /// `ui/ai_reference_order_ui.rs`).
    pub fn ai_move_reference(&mut self, from: usize, to: usize) -> bool {
        if !crate::ai_reference_order::move_reference(
            &mut self.ai_image.references,
            from,
            to,
        ) {
            return false;
        }
        self.ai_image.source = self.ai_image.references.first().cloned();
        true
    }

    /// Put the reference picture at `index` one place earlier.
    ///
    /// False when the picture is the first one already, or when there
    /// is no picture at that place; nothing changes then.
    pub fn ai_move_reference_up(&mut self, index: usize) -> bool {
        if !crate::ai_reference_order::move_reference_up(&mut self.ai_image.references, index) {
            return false;
        }
        self.ai_image.source = self.ai_image.references.first().cloned();
        true
    }

    /// Put the reference picture at `index` one place later.
    ///
    /// False when the picture is the last one already, or when there is
    /// no picture at that place; nothing changes then.
    pub fn ai_move_reference_down(&mut self, index: usize) -> bool {
        if !crate::ai_reference_order::move_reference_down(&mut self.ai_image.references, index) {
            return false;
        }
        self.ai_image.source = self.ai_image.references.first().cloned();
        true
    }

    /// Trade the places of two reference pictures.
    ///
    /// False when a place is not there, or when both places are the
    /// same; nothing changes then.
    ///
    /// The panel has no button for this yet: it drags a picture onto
    /// another one instead, which is a move and not a trade.
    #[allow(dead_code)]
    pub fn ai_swap_reference(&mut self, a: usize, b: usize) -> bool {
        if !crate::ai_reference_order::swap_reference(&mut self.ai_image.references, a, b) {
            return false;
        }
        self.ai_image.source = self.ai_image.references.first().cloned();
        true
    }

    /// The aspect ratio asked for: the reference picture's when matching.
    fn ai_aspect(&self) -> Aspect {
        match (self.ai_image.aspect, &self.ai_image.source) {
            (Aspect::MatchSource, Some(src)) => Aspect::nearest(src.width, src.height),
            (Aspect::MatchSource, None) => Aspect::Square,
            (a, _) => a,
        }
    }

    /// Create image (or vectors): pictures from the prompt, with the
    /// reference picture when there is one, placed on the page.
    pub fn ai_create(&mut self, vector: bool) {
        self.ai_create_order(vector, false);
    }

    /// The preview and the outgoing request share the exact same text.
    pub(crate) fn panel_prompt(&self, mode: Mode) -> String {
        let s = &self.ai_image;
        let vector = mode == Mode::Vector;
        let words = if mode == Mode::Remix {
            s.remix_prompt.trim()
        } else {
            s.prompt.trim()
        };
        if vector && s.vector_engine == VectorEngine::Svg {
            let mut request = format!("Draw: {words}");
            if let Some((_, w)) = self
                .ai_image
                .vector_style
                .and_then(|i| VECTOR_STYLES.get(i))
            {
                request.push_str("\nStyle: ");
                request.push_str(w);
            }
            if let Some((_, w, _)) = self.ai_image.palette.and_then(|i| PALETTES.get(i)) {
                request.push_str("\nColours: ");
                request.push_str(w);
            }
            let a = self.ai_aspect();
            request.push_str(&format!("\nAspect ratio: {}", a.ratio()));
            return request;
        }
        let style = if vector { None } else { s.style };
        let mut prompt = compose_prompt(words, style, s.palette, vector);
        if let Some((_, w)) = s
            .vector_style
            .filter(|_| vector)
            .and_then(|i| VECTOR_STYLES.get(i))
        {
            prompt.push_str("\n\nStyle: ");
            prompt.push_str(w);
        }
        if let Some(negative) = s.negative_prompt.request_value() {
            prompt.push_str("\n\nAvoid: ");
            prompt.push_str(negative);
        }
        if mode != Mode::Remix && s.source.is_some() {
            prompt = format!("Use the attached picture as the reference.\n\n{prompt}");
        }
        prompt
    }

    fn ai_create_order(&mut self, vector: bool, panel: bool) {
        if self.ai_image.busy() {
            return;
        }
        let words = self.ai_image.prompt.trim();
        if vector && self.ai_image.vector_engine == VectorEngine::Svg {
            self.ai_create_svg();
            return;
        }
        if let Some(p) = self.ai_image_problem() {
            self.ai_image.status = ImageStatus::Failed(p);
            return;
        }
        if words.is_empty() {
            self.ai_image.status = ImageStatus::Failed(tr("aiimg.need_prompt"));
            return;
        }
        // An unlocked seed is redrawn for every generation, so the value
        // shown in the panel is the one the pictures asked with; a
        // locked seed goes into every request unchanged (#419).
        if !self.ai_image.seed_locked {
            self.ai_image.seed = next_seed(self.ai_image.seed);
        }
        let comparing = panel && self.ai_image.comparing();
        if comparing {
            if let Err(key) = self.prepare_comparison() {
                self.ai_image.status = ImageStatus::Failed(tr(key));
                return;
            }
        }
        let s = &self.ai_image;
        let prompt = self.panel_prompt(if vector { Mode::Vector } else { Mode::Create });
        if self.settings.ai.mock {
            self.start_create(None, vector, panel);
            return;
        }
        let Some(prefs) = self.ai_image_prefs() else {
            return;
        };
        let aspect = self.ai_aspect();
        let size = if comparing {
            let Some(run) = &s.compare.last else { return };
            run.size(crate::ai_model_compare::Side::A).clone()
        } else {
            match sizing::plan(prefs.provider, &prefs.model(), aspect, self.ai_image.resolution) {
                Ok(size) => size,
                Err(message) => {
                    self.ai_image.status = ImageStatus::Failed(tr(message));
                    return;
                }
            }
        };
        let reference = self.ai_image.source.as_ref().map(|s| s.png.clone());
        let request = rounds::PictureRequest {
            prefs,
            prompt,
            reference,
            aspect,
            size,
            seed: s.seed,
        };
        self.start_create(Some(request), vector, panel);
    }

    /// Create vectors with the drawing service: an SVG drawing imported
    /// as editable shapes.
    fn ai_create_svg(&mut self) {
        let words = self.ai_image.prompt.trim();
        if self.settings.ai.mock {
            // Offline mock: a fixed sample drawing, no service, key or model.
            if !self.ai_features_on() {
                self.ai_image.status = ImageStatus::Failed(tr("aiimg.off"));
                return;
            }
            if !self.has_document() {
                self.ai_image.status = ImageStatus::Failed(tr("ai.need_document"));
                return;
            }
            if words.is_empty() {
                self.ai_image.status = ImageStatus::Failed(tr("aiimg.need_prompt"));
                return;
            }
            self.begin_pictures(1, 1);
            self.ai_image.results.clear();
            self.ai_image_send(Self::mock_request(), Job::Svg);
            return;
        }
        let problem = if !self.ai_features_on() {
            Some(tr("aiimg.off"))
        } else if !self.ai_drawing_ready() {
            Some(tr("aiimg.svg_needs_drawing"))
        } else if !self.has_document() {
            Some(tr("ai.need_document"))
        } else if words.is_empty() {
            Some(tr("aiimg.need_prompt"))
        } else {
            None
        };
        if let Some(p) = problem {
            self.ai_image.status = ImageStatus::Failed(p);
            return;
        }
        let request = self.panel_prompt(Mode::Vector);
        let http = crate::ai::build_request_with(
            &self.settings.ai,
            &self.ai.key,
            SVG_PROMPT,
            &[(crate::ai::Role::User, request)],
        );
        self.begin_pictures(1, 1);
        self.ai_image.results.clear();
        self.ai_image_send(http, Job::Svg);
        self.poll_ai_image();
    }

    // Both the panel and Art Styles reach here after validating the order.
    fn begin_remix(&mut self, count: u8) {
        let mut params = crate::ai_gallery::panel_params(self);
        params.mode = Mode::Remix;
        params.count = count;
        crate::ai_gallery::gallery_mut(|g| g.begin_order(params));
        self.begin_pictures(usize::from(count), count);
        self.ai_image.results.clear();
        // Each Remix replaces the candidates as well (E10).
        self.ai_candidates.clear();
    }

    /// Remix image: the reference picture (or the selected bitmap) changed
    /// as the prompt says; the result goes over the bitmap it came from.
    pub fn ai_remix(&mut self) {
        if self.ai_image.busy() {
            return;
        }
        if let Some(p) = self.ai_image_problem() {
            self.ai_image.status = ImageStatus::Failed(p);
            return;
        }
        if self.ai_image.source.is_none() {
            self.ai_source_from_selection();
            if self.ai_image.source.is_none() {
                self.ai_image.status = ImageStatus::Failed(tr("aiimg.need_bitmap"));
                return;
            }
        }
        let Some(src) = self.ai_image.source.as_ref() else {
            return;
        };
        let words = self.ai_image.remix_prompt.trim();
        if words.is_empty() {
            self.ai_image.status = ImageStatus::Failed(tr("aiimg.need_prompt"));
            return;
        }
        let prompt = self.panel_prompt(Mode::Remix);
        let count = self.ai_image.count.clamp(1, MAX_COUNT);
        if self.settings.ai.mock {
            // Offline mock: sample pictures need no service, key or model.
            let source = src.shape;
            self.begin_remix(count);
            for _ in 0..count {
                self.ai_image_send(Self::mock_request(), Job::Remix { source });
            }
            return;
        }
        let Some(prefs) = self.ai_image_prefs() else {
            return;
        };
        let src = src.clone();
        self.begin_remix(count);
        for _ in 0..count {
            let http = build_edit(&prefs, &self.ai.key, &prompt, &src.png, false);
            self.send_with_metadata(http, Job::Remix { source: src.shape }, Some(ResultRequest::new(&prefs, None)));
        }
        self.poll_ai_image();
    }

    /// Image > AI Art Styles: remix the selection with the request of
    /// style `i` (the AI Generate docker shows it and the results).
    pub fn ai_art_style(&mut self, i: usize) {
        let Some((_, words)) = ART_STYLES.get(i) else {
            return;
        };
        self.ai_image.mode = Mode::Remix;
        self.ai_image.info = false;
        self.ai_image.remix_prompt = (*words).to_string();
        self.ai_image.style = None;
        self.ai_image.palette = None;
        // The picture picked now, not one chosen before.
        self.ai_image.source = None;
        self.open_ai_generate();
        self.ai_remix();
    }

    /// Image > Remove Background: the selected bitmap's subject kept,
    /// the rest made transparent, as one undo step.
    pub fn ai_remove_background(&mut self) {
        if self.ai_image.busy() {
            return;
        }
        if let Some(p) = self.ai_image_problem() {
            self.status = p.clone();
            self.ai_image.status = ImageStatus::Failed(p);
            return;
        }
        let Some((shape, png)) = self.ai_source_bitmap() else {
            self.status = tr("aiimg.need_bitmap");
            return;
        };
        if self.settings.ai.mock {
            self.ai_image_begin(1);
            self.ai_image_send(Self::mock_request(), Job::Cutout { shape, chroma: false });
            return;
        }
        let Some(prefs) = self.ai_image_prefs() else {
            return;
        };
        let chroma = prefs.provider == ImageProvider::Gemini;
        let prompt = if chroma { CHROMA_PROMPT } else { CUTOUT_PROMPT };
        let http = build_edit(&prefs, &self.ai.key, prompt, &png, !chroma);
        self.ai_image_begin(1);
        self.status = tr("aiimg.removing_background");
        self.ai_image_send(http, Job::Cutout { shape, chroma });
        self.poll_ai_image();
    }

    /// Fetch the service's image models (nothing when it makes drawings
    /// only).
    pub fn ai_image_fetch_models(&mut self) {
        if !self.ai_features_on() {
            self.status = tr("aiimg.off");
            return;
        }
        if self.ai_image.busy() {
            return;
        }
        self.ai_image.models_fallback = false;
        if self.settings.ai.mock {
            self.ai_image_begin(1);
            self.ai_image_send(Self::mock_request(), Job::Models);
            return;
        }
        let Some(prefs) = self.ai_image_prefs() else {
            return;
        };
        if prefs.needs_key() && self.ai.key.trim().is_empty() {
            self.ai_image.models.clear();
            self.ai_image.models_scope = None;
            self.ai_image.models_fallback = true;
            self.ai_image.status = ImageStatus::Failed(tr("ai.need_key"));
            return;
        }
        let http = build_models(&prefs, &self.ai.key);
        self.ai_image_begin(1);
        self.ai_image_send(http, Job::Models);
        self.poll_ai_image();
    }

    /// Stop waiting (answers are dropped when they come).
    pub fn ai_image_cancel(&mut self) {
        self.ai_image.cancel_reference_pick();
        if self.ai_image.busy() {
            self.ai_image.end_order(true);
            self.ai_image.pending.clear();
            self.ai_image.pending_links.clear();
            self.ai_image.placement_target = None;
            self.ai_image.samples = None;
            if let Some(mut progress) = self.ai_image.progress.take() {
                progress.cancel();
            }
            self.ai_image.status = ImageStatus::Idle;
        }
    }

    /// Take in answers that arrived. True while some are still on their
    /// way.
    pub fn poll_ai_image(&mut self) -> bool {
        if !self.ai_features_on() {
            self.ai_image_cancel();
            return false;
        }
        if !self.advance_create_order() {
            return false;
        }
        if self.ai_image.samples.is_some() {
            return self.poll_samples();
        }
        if !self.ai_image.pending.is_empty() && self.cancel_stale_placement() {
            return false;
        }
        use crate::ai_retry::Polled;
        let (fake, fake_wait) = (self.ai_image.fake, self.ai_image.fake_wait);
        let mut i = 0;
        while i < self.ai_image.pending.len() {
            let mut again = Vec::new();
            let polled = self.ai_image.pending[i]
                .call
                .poll(fake, fake_wait, &mut again);
            for http in again {
                self.ai_image.remember_sent(http);
            }
            let got = match polled {
                Polled::Pending => None,
                Polled::Lost => Some(Err(tr("ai.connection_lost"))),
                Polled::Done(Err(e), _) => Some(Err(crate::ai::network_error(e))),
                // Still busy after every try: said as such.
                Polled::Done(Ok(r), tries) => Some(match crate::ai_retry::gave_up(&r, tries) {
                    Some(e) => Err(e),
                    None => Ok(r),
                }),
            };
            match got {
                Some(result) => {
                    let p = self.ai_image.pending.remove(i);
                    if matches!(p.job, Job::Models)
                        && p.model_scope
                            != self.ai_image_prefs().map(|prefs| (prefs.provider, prefs.endpoint()))
                    {
                        // Ignore a superseded lookup, just as for a cancellation.
                        self.ai_image.status = ImageStatus::Idle;
                        continue;
                    }
                    self.ai_image.note_response(&result);
                    self.ai_image_receive(result, p.job, p.request);
                }
                None => i += 1,
            }
        }
        // The picture links of the answers that came (E10): the pictures
        // come in on their own threads and are put in the candidate pool
        // when they arrive.
        let links_waiting = self.ai_image_poll_links();
        if links_waiting {
            return true;
        }
        self.ai_image.busy()
    }

    fn ai_image_receive(&mut self, result: HttpResult, job: Job, request: Option<ResultRequest>) {
        let provider = self
            .ai_image_prefs()
            .map(|p| p.provider)
            .unwrap_or_default();
        let done = self.ai_image.total - self.ai_image.pending.len();
        if let Job::Models = job {
            let models = result.and_then(|r| parse_models(provider, &r));
            self.record_image_reply(models.is_ok(), LocalRate::Unpriced);
            match models {
                Ok(m) => {
                    self.ai_image.status = ImageStatus::Listed(m.len());
                    self.ai_image.models_fallback = m.is_empty();
                    self.ai_image.models_scope = self.ai_image_prefs().map(|p| (p.provider, p.endpoint()));
                    self.ai_image.models = m;
                }
                Err(e) => {
                    self.ai_image.models.clear();
                    self.ai_image.models_scope = None;
                    self.ai_image.models_fallback = true;
                    self.ai_image.status = ImageStatus::Failed(e);
                }
            }
            return;
        }
        if let Job::Svg = job {
            let svg = result
                .and_then(|r| crate::ai::parse_reply(self.settings.ai.provider, &r))
                .and_then(|reply| extract_svg(&reply).ok_or_else(|| tr("aiimg.no_svg")));
            let before = self.ai_image.made;
            match svg {
                Ok(svg) => self.ai_place_svg(&svg),
                Err(e) => self.ai_image.errors.push(e),
            }
            self.record_image_reply(self.ai_image.made > before, LocalRate::Svg);
            self.ai_image_finish(done);
            return;
        }
        // A model that cannot be used says so in words of its own
        // (#2042); every other reply is read as before.
        let model = match (&job, &self.ai_image.compare.last) {
            (Job::Compare(side), Some(run)) => run.session.side(*side).model().to_owned(),
            _ => self.ai_image_prefs().map(|p| p.model()).unwrap_or_default(),
        };
        // The answer, kept for the candidate pool: it says where the
        // pictures came from (base64 in the answer, a `data:` address, or
        // a link).
        let answer_body = rounds::success_body(&result);
        // An answer that carries its pictures as base64 or as a link
        // comes through the candidate pool (E10): a link is downloaded
        // there, with every hop of it checked before it is asked for, and
        // a refused hop leaves the pool as it was.
        if crate::ai_candidates::answer_has_link(&answer_body) {
            // A URL is not a finished reply. The link poller counts it
            // only when the download and image validation finish.
            let params = crate::ai_candidates::current_params(self);
            self.ai_image_start_link(request, answer_body.clone(), params, job);
            self.ai_image_finish(done);
            return;
        }
        let images = result
            .and_then(|r| match image_model_error(&model, &r) {
                Some(e) => Err(e),
                None => parse_images(provider, &r),
            })
            .and_then(|mut files| {
                self.ai_image.limit_pictures(&mut files);
                let meta = request.as_ref().map(ResultRequest::completed).unwrap_or_default();
                let pngs: Vec<GenImage> = files
                    .iter()
                    .filter_map(|f| to_png(f))
                    .map(|(png, width, height)| GenImage { meta: meta.clone(), png, width, height })
                    .collect();
                if pngs.is_empty() {
                    Err(files
                        .first()
                        .map_or_else(|| tr("aiimg.unreadable_image"), |f| unreadable_picture(f)))
                } else {
                    Ok(pngs)
                }
            });
        self.record_image_reply(images.is_ok(), LocalRate::Picture);
        match images {
            Err(e) => self.ai_image.errors.push(e),
            Ok(images) => match job {
                Job::Compare(side) => {
                    let source = crate::ai_candidates::answer_source(&answer_body)
                        .unwrap_or(crate::ai_image_result::ImageSource::Base64);
                    for img in images {
                        self.ai_image.keep_comparison(side, img, source);
                    }
                }
                Job::Generate { vector } => {
                    // The pictures go into the candidate pool as well, so
                    // they can be placed again later (E10).
                    let params = crate::ai_candidates::current_params(self);
                    let source = crate::ai_candidates::answer_source(&answer_body)
                        .unwrap_or(crate::ai_image_result::ImageSource::Base64);
                    for img in images {
                        self.receive_picture(&img, None, vector);
                        self.ai_candidates.push_made(&img, source, params.clone());
                        self.ai_keep_result(img);
                    }
                }
                Job::Remix { source } => {
                    if let Some(img) = images.into_iter().next() {
                        self.receive_picture(&img, source, false);
                        // The picture goes into the candidate pool too, so
                        // it can be placed again later (E10).
                        let params = crate::ai_candidates::current_params(self);
                        let source_kind = crate::ai_candidates::answer_source(&answer_body)
                            .unwrap_or(crate::ai_image_result::ImageSource::Base64);
                        self.ai_candidates.push_made(&img, source_kind, params);
                        self.ai_keep_result(img);
                    }
                }
                Job::Cutout { shape, chroma } => {
                    if let Some(img) = images.into_iter().next() {
                        self.ai_apply_cutout(shape, img, chroma);
                    }
                }
                Job::Turn {
                    source,
                    transparent,
                } => {
                    if let Some(img) = images.into_iter().next() {
                        self.ai_receive_turn(source, img, transparent);
                    }
                }
                Job::Depth { shape, place } => {
                    if let Some(img) = images.into_iter().next() {
                        self.ai_receive_depth(shape, img, place);
                    }
                }
                Job::Sketch { source } => {
                    if let Some(img) = images.into_iter().next() {
                        self.receive_picture(&img, Some(source), true);
                    }
                }
                Job::RemoveObject { shape } => {
                    if let Some(img) = images.into_iter().next() {
                        self.ai_receive_removed(shape, img);
                    }
                }
                Job::EditArea {
                    shape,
                    area,
                    size,
                    sel,
                } => {
                    if let Some(img) = images.into_iter().next() {
                        self.ai_receive_area(shape, area, size, &sel, img);
                    }
                }
                Job::Models | Job::Svg => {}
            },
        }
        self.ai_image_finish(done);
    }

    fn ai_image_finish(&mut self, done: usize) {
        let done = self.ai_image.finish_round(done);
        self.ai_image.update_progress();
        self.ai_image.status = if self.ai_image.busy() {
            ImageStatus::Waiting {
                done,
                total: self.ai_image.total,
            }
        } else if self.ai_image.made == 0 {
            ImageStatus::Failed(
                self.ai_image
                    .errors
                    .first()
                    .cloned()
                    .unwrap_or_else(|| tr("aiimg.no_image")),
            )
        } else {
            ImageStatus::Done(self.ai_image.made)
        };
    }

    fn ai_keep_result(&mut self, img: GenImage) {
        self.ai_image.results.push(img);
        self.ai_image.results.truncate(MAX_RESULTS);
    }

    /// Put a candidate in place of the selected bitmap. The first replacement
    /// hides the original in its own position in the object stack. Subsequent
    /// candidates change only that replacement. Each action is one undo step.
    pub fn ai_replace_selected_image(&mut self, img: &GenImage) -> bool {
        if img.width == 0 || img.height == 0 || img.png.is_empty() {
            return false;
        }
        let selected = self.selected_shapes();
        let [src] = selected.as_slice() else {
            return false;
        };
        let ShapeKind::Bitmap { rect, fx, .. } = &src.kind else {
            return false;
        };
        use crate::assistant::guard::{check_app, GuardPolicy};
        let policy = GuardPolicy::default();
        // As with safe image replacement, never flatten effects or linked
        // pixels, edit a protected object, or replace a clip frame's outline.
        if self.engine.in_preview()
            || !check_app(self, &policy).can_apply()
            || !self.doc().ancestors(src.id).is_empty()
            || fx.is_some()
            || src.raster_fx.is_some()
            || !src.effects.is_empty()
            || !src.parked_effects.is_empty()
            || src.shadow.is_some()
            || src.data.iter().any(|(key, _)| key == crate::package::LINK_KEY)
            || src.cmyk_bitmap
            || src.picture_inks.is_some()
            || src.opacity_mask.is_some()
            || src.bitmap_alpha_fill
        {
            self.status = tr("aigen.replace_unavailable");
            return false;
        }
        let kind = ShapeKind::Bitmap {
            rect: *rect,
            width_px: img.width,
            height_px: img.height,
            png: img.png.as_slice().into(),
            fx: None,
        };
        let switching = self
            .ai_image
            .replacement
            .is_some_and(|(id, uid)| id == src.id && src.uid == Some(uid));
        let (id, cmds) = if switching {
            (src.id, vec![Command::SetShapeKind { shape: src.id, kind }])
        } else {
            let Some(mut copy) = self.doc().shape_on_page(src.id) else {
                return false;
            };
            let Some(layer) = self.active_layer() else {
                return false;
            };
            let id = self.engine.new_shape_id();
            copy.id = id;
            copy.uid = None;
            copy.kind = kind;
            (
                id,
                vec![
                    Command::AddShape { layer, shape: copy },
                    Command::PlaceBeside {
                        shapes: vec![id],
                        reference: src.id,
                        in_front: true,
                    },
                    Command::SetVisible {
                        shapes: vec![src.id],
                        visible: false,
                    },
                ],
            )
        };
        match self.engine.run_batch(LABEL_GENERATE, &cmds) {
            Ok(()) => {
                self.ai_image.replacement = self
                    .doc()
                    .find_shape(id)
                    .and_then(|s| s.uid.map(|uid| (id, uid)));
                self.select(vec![id]);
                self.status = tr("status.bitmap_replaced");
                true
            }
            Err(e) => {
                self.ai_image.errors.push(e.to_string());
                false
            }
        }
    }

    /// An SVG drawing as one group of editable shapes, centred on the page
    /// within four fifths of it, as one undo step.
    pub fn ai_place_svg(&mut self, svg: &str) {
        use tracedraw_core::geometry::Shape as _;
        let Some(layer) = self.active_layer() else {
            return;
        };
        let parsed =
            tracedraw_io::svg_import::parse(svg, &mut tracedraw_core::id::IdSource::default());
        let shapes = match parsed {
            Ok(p) if !p.shapes.is_empty() => p.shapes,
            Ok(_) => {
                self.ai_image.errors.push(tr("aiimg.no_svg"));
                return;
            }
            Err(e) => {
                self.ai_image
                    .errors
                    .push(trf("aiimg.bad_svg", &[("e", &e)]));
                return;
            }
        };
        let gid = self.engine.new_shape_id();
        let children: Vec<Shape> = shapes
            .into_iter()
            .map(|s| {
                let id = self.engine.new_shape_id();
                crate::app::reid_pub(s, id, &mut self.engine)
            })
            .collect();
        let mut group = Shape::new(gid, ShapeKind::Group { children });
        group.name = Some(tr("aiimg.vector_name"));
        let b = group.page_path().bounding_box();
        if b.width() > 1e-9 && b.height() > 1e-9 {
            let page = self.page_size();
            let k = (page.width * 0.8 / b.width()).min(page.height * 0.8 / b.height());
            let c = b.center();
            group.transform = tracedraw_core::Affine::translate(tracedraw_core::Vec2::new(
                page.width / 2.0,
                page.height / 2.0,
            )) * tracedraw_core::Affine::scale(k)
                * tracedraw_core::Affine::translate(-c.to_vec2());
        }
        if let Err(e) = self.engine.run_batch(
            LABEL_GENERATE,
            &[Command::AddShape {
                layer,
                shape: group,
            }],
        ) {
            self.ai_image.errors.push(e.to_string());
            return;
        }
        self.ai_image.made += 1;
        self.select(vec![gid]);
        self.status = trf(
            "status.ai_image_placed",
            &[("n", &self.ai_image.made.to_string())],
        );
    }

    /// Count each new picture once, after any required placement succeeds.
    fn receive_picture(&mut self, img: &GenImage, over: Option<ShapeId>, vector: bool) {
        let place = self.ai_image.auto_place || vector;
        if place {
            let (rect, transform) = self.image_placement(img, over);
            if let Err(message) = self.add_image_at(img, rect, transform, vector) {
                self.ai_image.errors.push(message);
                return;
            }
        }
        self.ai_image.made += 1;
        if place {
            self.report_placed(self.ai_image.made);
        }
    }

    /// Over the source of a remix, or centred within four fifths of the page.
    fn image_placement(
        &self,
        img: &GenImage,
        over: Option<ShapeId>,
    ) -> (Rect, tracedraw_core::Affine) {
        let (rect, transform) = match over.and_then(|id| self.doc().find_shape(id).cloned()) {
            Some(src) => match &src.kind {
                ShapeKind::Bitmap { rect, .. } => (*rect, src.transform),
                _ => (Rect::ZERO, tracedraw_core::Affine::IDENTITY),
            },
            None => (Rect::ZERO, tracedraw_core::Affine::IDENTITY),
        };
        let rect = if rect.area() > 0.0 {
            // A remix keeps the source's height and its own proportions.
            let w = rect.height() * img.width as f64 / img.height.max(1) as f64;
            Rect::new(rect.x0, rect.y0, rect.x0 + w, rect.y1)
        } else {
            let page = self.page_size();
            let size = img.placement_size(page);
            let (w, h) = (size.width, size.height);
            let (x, y) = ((page.width - w) / 2.0, (page.height - h) / 2.0);
            Rect::new(x, y, x + w, y + h)
        };
        (rect, transform)
    }

    /// Insert a result that the order already counted.
    pub fn ai_place_image(&mut self, img: &GenImage, over: Option<ShapeId>, vector: bool) {
        let (rect, transform) = self.image_placement(img, over);
        self.ai_place_image_at(img, rect, transform, vector);
    }

    fn report_placed(&mut self, count: usize) {
        self.status = trf("status.ai_image_placed", &[("n", &count.to_string())]);
    }

    fn image_shape(
        id: ShapeId,
        img: &GenImage,
        rect: Rect,
        transform: tracedraw_core::Affine,
    ) -> Shape {
        let mut shape = Shape::new(
            id,
            ShapeKind::Bitmap {
                rect,
                width_px: img.width,
                height_px: img.height,
                png: img.png.as_slice().into(),
                fx: None,
            },
        );
        shape.transform = transform;
        shape.fill = tracedraw_core::Fill::None;
        shape.stroke = None;
        shape.name = Some(tr("aiimg.object_name"));
        shape
    }

    pub(crate) fn place_results(&mut self, indices: &[usize]) -> bool {
        let Some(layer) = self.active_layer() else {
            self.status = tr("shelf.no_layer");
            return false;
        };
        if indices.is_empty() {
            return false;
        }
        let page = self.page_size();
        let cell = page.width / indices.len() as f64;
        let mut commands = Vec::new();
        let mut ids = Vec::new();
        for (position, &index) in indices.iter().enumerate() {
            let Some(img) = self.ai_image.results.get(index) else {
                return false;
            };
            if img.width == 0 || img.height == 0 {
                return false;
            }
            let size = img.placement_size(page);
            let scale = (cell * 0.95 / size.width).min(1.0);
            let w = size.width * scale;
            let h = size.height * scale;
            let x = (position as f64 + 0.5) * cell - w / 2.;
            let y = (page.height - h) / 2.;
            let id = self.engine.new_shape_id();
            let shape = Self::image_shape(
                id,
                img,
                Rect::new(x, y, x + w, y + h),
                tracedraw_core::Affine::IDENTITY,
            );
            commands.push(Command::AddShape { layer, shape });
            ids.push(id);
        }
        if let Err(error) = self.engine.run_batch(LABEL_GENERATE, &commands) {
            self.status = error.to_string();
            return false;
        }
        let placed = ids.len();
        self.select(ids);
        self.report_placed(placed);
        true
    }

    /// A drop supplies its final rectangle before the first undoable change.
    pub(crate) fn ai_place_image_at(
        &mut self,
        img: &GenImage,
        rect: Rect,
        transform: tracedraw_core::Affine,
        vector: bool,
    ) {
        match self.add_image_at(img, rect, transform, vector) {
            Ok(()) => self.report_placed(1),
            Err(message) => self.status = message,
        }
    }

    fn add_image_at(
        &mut self,
        img: &GenImage,
        rect: Rect,
        transform: tracedraw_core::Affine,
        vector: bool,
    ) -> Result<(), String> {
        let layer = self.active_layer().ok_or_else(|| tr("shelf.no_layer"))?;
        let id = self.engine.new_shape_id();
        let shape = Self::image_shape(id, img, rect, transform);
        // Keep the intermediate bitmap, trace and name in one undo step per
        // picture. Close the group even when the layer refuses the bitmap.
        let group = vector.then(|| self.engine.begin_group());
        let added = self
            .engine
            .run_batch(LABEL_GENERATE, &[Command::AddShape { layer, shape }]);
        if added.is_ok() {
            self.select(vec![id]);
        }
        if vector && added.is_ok() {
            let mut settings = self
                .settings
                .tracing
                .settings(crate::trace::Preset::Clipart);
            settings.delete_original = true;
            self.trace_bitmaps(&settings);
            let traced = self.selection.clone();
            let mut cmds = Vec::new();
            for id in traced {
                cmds.push(Command::SetShapeName {
                    shape: id,
                    name: Some(tr("aiimg.vector_name")),
                });
            }
            let _ = self.engine.run_batch(LABEL_GENERATE, &cmds);
        }
        if let Some(mark) = group {
            self.engine.end_group(mark, LABEL_GENERATE);
        }
        added.map_err(|error| error.to_string())
    }

    fn ai_apply_cutout(&mut self, shape: ShapeId, img: GenImage, chroma: bool) {
        let Some(src) = self.doc().find_shape(shape).cloned() else {
            self.ai_image.errors.push(tr("aiimg.source_gone"));
            return;
        };
        let ShapeKind::Bitmap { rect, .. } = &src.kind else {
            self.ai_image.errors.push(tr("aiimg.source_gone"));
            return;
        };
        let Some(mut out) = crate::bitmap_fx::decode(&img.png) else {
            self.ai_image.errors.push(tr("aiimg.unreadable_image"));
            return;
        };
        if chroma || !has_transparency(&out) {
            chroma_key(&mut out);
        }
        let Some(png) = crate::bitmap_fx::encode(&out) else {
            return;
        };
        let cmd = Command::SetShapeKind {
            shape,
            kind: ShapeKind::Bitmap {
                rect: *rect,
                width_px: out.width(),
                height_px: out.height(),
                png: png.into(),
                fx: None,
            },
        };
        match self.engine.run_batch(LABEL_CUTOUT, &[cmd]) {
            Ok(_) => {
                self.ai_image.made += 1;
                self.status = tr("status.background_removed");
            }
            Err(e) => self.ai_image.errors.push(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn estimate_rounds_splits_the_count_over_rounds() {
        assert_eq!(estimate_rounds(4, 4), 1);
        assert_eq!(estimate_rounds(3, 2), 2);
        assert_eq!(estimate_rounds(4, 3), 2);
        assert_eq!(estimate_rounds(1, 4), 1);
    }

    #[test]
    fn estimate_rounds_clamps_its_inputs() {
        // Zero or over the cap never makes zero rounds or a huge count.
        assert_eq!(estimate_rounds(0, 4), 1);
        assert_eq!(estimate_rounds(9, 4), 1);
        assert_eq!(estimate_rounds(4, 0), 4);
        assert_eq!(estimate_rounds(4, 9), 1);
    }

    #[test]
    fn selected_sizes_reach_each_provider_request() {
        let cases = [
            (ImageProvider::Gemini, "gemini-3-pro-image-preview"),
            (ImageProvider::OpenRouter, "google/gemini-3-pro-image"),
            (ImageProvider::OpenAi, "gpt-image-2"),
        ];
        for (provider, model) in cases {
            let prefs = ImagePrefs {
                provider,
                model: model.to_string(),
                ..ImagePrefs::default()
            };
            let plan = sizing::plan(provider, model, Aspect::Wide169, ImageResolution::K2)
                .expect("supported size");
            let request =
                build_generate_sized(&prefs, "", "test", Aspect::Wide169, 1, Some(&plan), None);
            let body: Value = serde_json::from_str(&request.body).expect("request JSON");
            match provider {
                ImageProvider::Gemini => {
                    assert_eq!(body.pointer("/generationConfig/imageConfig/aspectRatio"), Some(&json!("16:9")));
                    assert_eq!(body.pointer("/generationConfig/imageConfig/imageSize"), Some(&json!("2K")));
                }
                ImageProvider::OpenRouter => {
                    assert_eq!(body.pointer("/image_config/aspect_ratio"), Some(&json!("16:9")));
                    assert_eq!(body.pointer("/image_config/resolution"), Some(&json!("2K")));
                }
                ImageProvider::OpenAi => {
                    assert_eq!(body.get("size").and_then(Value::as_str), plan.pixels.as_deref());
                    let edit = build_reference_sized(
                        &prefs,
                        "",
                        "test",
                        b"PNG",
                        Aspect::Wide169,
                        Some(&plan),
                        None,
                    );
                    let multipart = String::from_utf8_lossy(&edit.bytes);
                    assert!(multipart.contains(&format!("name=\"size\"\r\n\r\n{}", plan.pixels.as_deref().unwrap_or(""))));
                }
            }
            let reference = build_reference_sized(
                &prefs,
                "",
                "test",
                b"PNG",
                Aspect::Wide169,
                Some(&plan),
                None,
            );
            if provider != ImageProvider::OpenAi {
                let ref_body: Value = serde_json::from_str(&reference.body).expect("reference JSON");
                let path = if provider == ImageProvider::Gemini {
                    "/generationConfig/imageConfig/imageSize"
                } else {
                    "/image_config/resolution"
                };
                assert_eq!(ref_body.pointer(path), Some(&json!("2K")));
            }
        }
    }

    /// The seed rides along to the services that take one and stays out
    /// of the request of the one that does not (#419).
    #[test]
    fn the_seed_reaches_the_requests_of_the_services_that_take_it() {
        let cases = [
            (ImageProvider::Gemini, "/generationConfig/seed"),
            (ImageProvider::OpenRouter, "/seed"),
        ];
        for (provider, path) in cases {
            let prefs = ImagePrefs {
                provider,
                ..ImagePrefs::default()
            };
            let request =
                build_generate_sized(&prefs, "", "test", Aspect::Wide169, 1, None, Some(42));
            let body: Value = serde_json::from_str(&request.body).expect("request JSON");
            assert_eq!(body.pointer(path), Some(&json!(42)), "{provider:?}");
            let meta = ResultRequest::new(&prefs, Some(42)).completed();
            assert_eq!(meta.seed, body.pointer(path).and_then(Value::as_u64));
            assert_eq!(meta.model, Some(prefs.model()));
            // Without a seed the field is left out, not sent as null.
            let plain = build_generate_sized(&prefs, "", "test", Aspect::Wide169, 1, None, None);
            let body: Value = serde_json::from_str(&plain.body).expect("request JSON");
            assert_eq!(body.pointer(path), None, "{provider:?}");
        }
        // The OpenAI images address takes no seed: the request stays as
        // it was.
        let prefs = ImagePrefs {
            provider: ImageProvider::OpenAi,
            ..ImagePrefs::default()
        };
        let request = build_generate_sized(&prefs, "", "test", Aspect::Wide169, 1, None, Some(42));
        let body: Value = serde_json::from_str(&request.body).expect("request JSON");
        assert!(body.get("seed").is_none(), "OpenAI takes no seed");
    }

    fn png(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let img = RgbaImage::from_fn(w, h, |x, y| Rgba(f(x, y)));
        crate::bitmap_fx::encode(&img).expect("png")
    }

    fn gemini_reply(png: &[u8]) -> HttpResult {
        Ok(HttpResponse {
            retry_after: None,
            status: 200,
            body: json!({"candidates": [{"content": {"parts": [
                {"text": "Here it is"},
                {"inlineData": {"mimeType": "image/png", "data": b64(png)}}
            ]}}]})
            .to_string(),
        })
    }

    /// The one AI service at the preset of `provider` (Gemini or OpenAI),
    /// with a key.
    fn ready_app(provider: ImageProvider) -> App {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        let preset = match provider {
            ImageProvider::Gemini => "aipreset.gemini",
            ImageProvider::OpenAi => "aipreset.openai",
            ImageProvider::OpenRouter => "aipreset.openrouter",
        };
        let (_, kind, endpoint) = crate::ai::PRESETS
            .iter()
            .find(|(k, _, _)| *k == preset)
            .copied()
            .expect("preset");
        app.settings.ai.provider = kind;
        app.settings.ai.endpoint = endpoint.to_string();
        app.ai.key = "k".into();
        app
    }

    #[test]
    fn result_view_defaults_to_every_picture_newest_first() {
        let session = ImageSession::default();
        assert_eq!(session.result_filter, ResultFilter::All);
        assert_eq!(session.result_sort, ResultSort::Newest);
        assert!(session.result_filter.shows_pictures());
        assert!(session.result_filter.shows_failed());
        assert!(!ResultFilter::Ok.shows_failed());
        assert!(ResultFilter::Ok.shows_pictures());
        assert!(ResultFilter::Failed.shows_failed());
        assert!(!ResultFilter::Failed.shows_pictures());
        assert_eq!(
            ResultFilter::ALL.map(ResultFilter::key),
            [
                "aigen.results_filter_all",
                "aigen.results_filter_ok",
                "aigen.results_filter_failed",
            ]
        );
        assert_eq!(
            ResultSort::ALL.map(ResultSort::key),
            ["aigen.results_sort_new", "aigen.results_sort_size"]
        );
    }

    #[test]
    fn image_provider_switches_remember_models_without_reusing_keys() {
        let mut app = ready_app(ImageProvider::Gemini);
        app.settings.ai.image_model = "custom-gemini".into();
        app.settings.ai.key = "saved-test-key".into();
        app.ai_image_set_provider(ImageProvider::OpenAi);
        assert!(app.ai.key.is_empty() && app.settings.ai.key.is_empty());
        assert_eq!(app.settings.ai.image_model, ImageProvider::OpenAi.default_model());
        app.settings.ai.image_model = "custom-openai".into();
        app.ai_image_set_provider(ImageProvider::Gemini);
        assert_eq!(app.settings.ai.image_model, "custom-gemini");
        let saved = serde_json::to_string(&app.settings.ai).expect("serialize settings");
        let restored: crate::ai::AiPrefs = serde_json::from_str(&saved).expect("read settings");
        assert_eq!(
            restored.image_models_by_provider.get("openai").map(String::as_str),
            Some("custom-openai")
        );
        app.ai_image_set_provider(ImageProvider::OpenAi);
        assert_eq!(app.settings.ai.image_model, "custom-openai");
    }

    #[test]
    fn failed_model_lookup_uses_provider_presets_and_keeps_selection() {
        let mut app = ready_app(ImageProvider::OpenAi);
        app.settings.ai.image_model = "custom-model".into();
        app.ai_image.models = vec!["old-list".into()];
        app.ai_image_receive(Err("offline".into()), Job::Models, None);
        assert!(app.ai_image.models_fallback);
        let choices = app.ai_image_model_choices();
        assert!(choices.iter().any(|m| m == "custom-model"));
        assert!(choices.iter().any(|m| m == "gpt-image-1"));
        assert!(!choices.iter().any(|m| m == "old-list"));
        assert!(matches!(app.ai_image.status, ImageStatus::Failed(_)));
    }

    #[test]
    fn model_reply_for_previous_provider_is_discarded() {
        let mut app = ready_app(ImageProvider::Gemini);
        app.ai_image.fake = Some(|_| {
            Ok(HttpResponse {
                retry_after: None,
                status: 200,
                body: json!({"models": [{"name": "models/old-model"}]}).to_string(),
            })
        });
        app.ai_image_send(App::mock_request(), Job::Models);
        app.ai_image_set_provider(ImageProvider::OpenAi);
        app.poll_ai_image();
        assert!(app.ai_image.models.is_empty());
        assert_eq!(app.ai_image.status, ImageStatus::Idle);
    }

    #[test]
    fn pictures_come_from_the_one_service_when_it_can_make_them() {
        let mut app = ready_app(ImageProvider::Gemini);
        let p = app.ai_image_prefs().expect("gemini makes pictures");
        assert_eq!(p.provider, ImageProvider::Gemini);
        assert_eq!(p.model(), "gemini-2.5-flash-image");
        // Gemini's chat address is its OpenAI-compatible one; pictures go
        // to its own API.
        let r = build_generate(&p, &app.ai.key, "a cat", Aspect::Square, 1);
        assert!(r.url.starts_with(
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash-image"
        ));
        assert!(app.ai_image_ready() && app.ai_image_tip().is_none());
        let mut app2 = ready_app(ImageProvider::OpenAi);
        let p = app2.ai_image_prefs().expect("openai makes pictures");
        assert_eq!(
            (p.provider, p.model()),
            (ImageProvider::OpenAi, "gpt-image-1".into())
        );
        assert_eq!(p.endpoint(), "https://api.openai.com/v1");
        app2.settings.ai.image_model = "dall-e-3".into();
        assert_eq!(
            app2.ai_image_prefs().map(|p| p.model()),
            Some("dall-e-3".into())
        );
        // Anthropic and the local chat-only servers make drawings only.
        app.settings.ai = crate::ai::AiPrefs::default();
        assert!(app.ai_image_prefs().is_none() && !app.ai_image_ready());
        assert_eq!(app.ai_image_tip(), Some(tr("aiui.drawings_only_tip")));
        for key in [
            "aipreset.ollama",
            "aipreset.lm_studio",
            "aipreset.llama_cpp",
            "aipreset.vllm",
        ] {
            let (_, kind, endpoint) = crate::ai::PRESETS
                .iter()
                .find(|(k, _, _)| *k == key)
                .copied()
                .expect("preset");
            app.settings.ai.provider = kind;
            app.settings.ai.endpoint = endpoint.to_string();
            app.settings.ai.image_model = "anything".into();
            assert!(!app.settings.ai.can_make_pictures(), "{key}");
            assert!(app.ai_image_prefs().is_none(), "{key}");
        }
        // An address of the user's: pictures at the same base when an
        // image model is given, and no key needed.
        app.settings.ai.endpoint = "http://my-box:9000/v1/chat/completions".into();
        app.settings.ai.image_model.clear();
        assert!(app.settings.ai.can_make_pictures());
        assert!(
            app.ai_image_prefs().is_none(),
            "no image model: no pictures"
        );
        assert_eq!(app.ai_image_tip(), Some(tr("aiui.set_up_tip")));
        app.settings.ai.image_model = "sd-xl".into();
        app.ai.key.clear();
        let p = app.ai_image_prefs().expect("custom");
        assert_eq!(p.endpoint(), "http://my-box:9000/v1");
        assert!(app.ai_image_ready());
        // AI turned off greys everything.
        app.settings.ai_enabled = false;
        assert_eq!(app.ai_image_tip(), Some(tr("aiimg.off")));
    }

    #[test]
    fn requests_are_built_for_both_kinds_of_service() {
        let mut p = ImagePrefs::default();
        let r = build_generate(&p, "key1", "a cat", Aspect::Wide169, 2);
        assert_eq!(
            r.url,
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash-image:generateContent"
        );
        assert!(r
            .headers
            .contains(&("x-goog-api-key".into(), "key1".into())));
        let v: Value = serde_json::from_str(&r.body).expect("json");
        assert_eq!(
            v.pointer("/contents/0/parts/0/text")
                .and_then(|t| t.as_str()),
            Some("a cat")
        );
        assert_eq!(
            v.pointer("/generationConfig/imageConfig/aspectRatio")
                .and_then(|t| t.as_str()),
            Some("16:9")
        );
        let e = build_edit(&p, "key1", "make it blue", b"PNG", false);
        let v: Value = serde_json::from_str(&e.body).expect("json");
        assert_eq!(
            v.pointer("/contents/0/parts/0/inline_data/data")
                .and_then(|t| t.as_str()),
            Some(b64(b"PNG").as_str())
        );
        p.provider = ImageProvider::OpenAi;
        let r = build_generate(&p, "key2", "a dog", Aspect::Portrait23, 9);
        assert_eq!(r.url, "https://api.openai.com/v1/images/generations");
        assert!(r
            .headers
            .contains(&("authorization".into(), "Bearer key2".into())));
        let v: Value = serde_json::from_str(&r.body).expect("json");
        assert_eq!(v["n"], 4, "at most four at a time");
        assert_eq!(v["size"], "1024x1536");
        assert!(v.get("response_format").is_none());
        p.model = "dall-e-3".into();
        let v: Value = serde_json::from_str(&build_generate(&p, "", "x", Aspect::Wide169, 1).body)
            .expect("json");
        assert_eq!(
            (v["size"].as_str(), v["response_format"].as_str()),
            (Some("1792x1024"), Some("b64_json"))
        );
        p.model.clear();
        let e = build_edit(&p, "key2", "cut", b"\x89PNGDATA", true);
        assert_eq!(e.url, "https://api.openai.com/v1/images/edits");
        assert!(e.body.is_empty() && !e.bytes.is_empty());
        let text = String::from_utf8_lossy(&e.bytes);
        assert!(text.contains("name=\"background\"\r\n\r\ntransparent"));
        assert!(text.contains("filename=\"image.png\"") && text.contains("PNGDATA"));
        assert!(e
            .headers
            .iter()
            .any(|(k, v)| k == "content-type" && v.starts_with("multipart/form-data; boundary=")));
        // A service at the user's own address may take no key.
        p.endpoint = "http://localhost:8080/v1/".into();
        assert!(!p.needs_key());
        let r = build_generate(&p, "", "x", Aspect::Square, 1);
        assert_eq!(r.url, "http://localhost:8080/v1/images/generations");
        assert!(!r.headers.iter().any(|(k, _)| k == "authorization"));
    }

    #[test]
    fn prompts_carry_style_palette_and_vector_words() {
        let p = compose_prompt("  a fox ", Some(2), Some(1), false);
        assert!(p.starts_with("a fox") && p.contains("Watercolour") && p.contains("grey"));
        let v = compose_prompt("a fox", Some(0), None, true);
        assert!(v.starts_with("Flat vector") && !v.contains("Photorealistic"));
        assert_eq!(
            compose_prompt(&"x".repeat(9000), None, None, false)
                .chars()
                .count(),
            MAX_PROMPT
        );
    }

    /// The six quick presets have a name key and template each, and a
    /// click fills an empty prompt, adds to one already typed, never
    /// repeats a template and stays within the prompt limit.
    #[test]
    fn quick_presets_fill_and_extend_the_prompt_without_duplicates() {
        assert_eq!(QUICK_PRESETS.len(), 6);
        let keys: Vec<_> = QUICK_PRESETS.iter().map(|(key, _)| *key).collect();
        for (i, key) in keys.iter().enumerate() {
            assert!(key.starts_with("aigen.preset_"), "{key}");
            assert!(!keys[..i].contains(key), "{key} is listed twice");
        }
        for (key, template) in QUICK_PRESETS {
            assert!(template.len() > 40, "{key}: {}", template.len());
            let mut prompt = String::new();
            apply_prompt_preset(&mut prompt, template);
            assert_eq!(prompt, template);
            // A second click of the same preset leaves the prompt as it is.
            apply_prompt_preset(&mut prompt, template);
            assert_eq!(prompt, template);
            // Another preset joins it as a paragraph after what was typed.
            let mut typed = "a fox".to_string();
            apply_prompt_preset(&mut typed, template);
            assert!(typed.starts_with("a fox\n\n"));
            assert!(typed.contains(template));
            apply_prompt_preset(&mut typed, template);
            assert!(typed.starts_with("a fox\n\n"));
            // Nothing is cut while under the limit; a long prompt is cut
            // at the limit.
            let mut long = "x".repeat(MAX_PROMPT);
            apply_prompt_preset(&mut long, template);
            assert_eq!(long.chars().count(), MAX_PROMPT);
        }
        let mut prompt = "a fox".to_string();
        apply_prompt_preset(&mut prompt, "   ");
        assert_eq!(prompt, "a fox");
    }

    #[test]
    fn replies_and_errors_are_read() {
        let one = png(2, 2, |_, _| [1, 2, 3, 255]);
        let r = gemini_reply(&one).expect("reply");
        assert_eq!(
            parse_images(ImageProvider::Gemini, &r).expect("images"),
            vec![one.clone()]
        );
        let r = HttpResponse {
            retry_after: None,
            status: 200,
            body: json!({"data": [{"b64_json": b64(&one)}, {"b64_json": b64(&one)}]}).to_string(),
        };
        assert_eq!(
            parse_images(ImageProvider::OpenAi, &r)
                .expect("images")
                .len(),
            2
        );
        let bad = HttpResponse {
            retry_after: None,
            status: 401,
            body: json!({"error": {"message": "Incorrect API key"}}).to_string(),
        };
        assert!(parse_images(ImageProvider::OpenAi, &bad)
            .unwrap_err()
            .contains("Incorrect API key"));
        let blocked = HttpResponse {
            retry_after: None,
            status: 200,
            body: json!({"promptFeedback": {"blockReason": "SAFETY"}}).to_string(),
        };
        assert!(parse_images(ImageProvider::Gemini, &blocked)
            .unwrap_err()
            .contains("SAFETY"));
        let words = HttpResponse {
            retry_after: None,
            status: 200,
            body: json!({"candidates": [{"content": {"parts": [{"text": "I cannot draw that"}]}}]})
                .to_string(),
        };
        assert!(parse_images(ImageProvider::Gemini, &words)
            .unwrap_err()
            .contains("I cannot draw that"));
        let url = HttpResponse {
            retry_after: None,
            status: 200,
            body: json!({"data": [{"url": "https://x"}]}).to_string(),
        };
        assert!(parse_images(ImageProvider::OpenAi, &url).is_err());
        // #4973: pictures as other services send them are read.
        let one = png(3, 2, |_, _| [9, 9, 9, 255]);
        let plain = b64(&one);
        let url_safe = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&one);
        for sent in [
            format!("data:image/png;base64,{plain}"),
            format!("{}\n{}", &plain[..10], &plain[10..]),
            url_safe,
        ] {
            let r = HttpResponse {
                retry_after: None,
                status: 200,
                body: json!({"data": [{"b64_json": sent}]}).to_string(),
            };
            assert_eq!(parse_images(ImageProvider::OpenAi, &r).expect("read"), vec![one.clone()]);
        }
        // An empty picture beside a link is the link, not a broken file.
        let empty = HttpResponse {
            retry_after: None,
            status: 200,
            body: json!({"data": [{"b64_json": "", "url": "https://x"}]}).to_string(),
        };
        assert_eq!(
            parse_images(ImageProvider::OpenAi, &empty).unwrap_err(),
            tr("aiimg.url_reply")
        );
        // A kind TraceDraw does not read is named.
        let avif = b"\0\0\0\x1cftypavif\0\0\0\0avifmif1";
        assert!(to_png(avif).is_none());
        assert!(unreadable_picture(avif).contains("AVIF"));
        assert_eq!(unreadable_picture(b"junk"), tr("aiimg.unreadable_image"));
        let junk = HttpResponse {
            retry_after: None,
            status: 200,
            body: "not json".into(),
        };
        assert!(parse_images(ImageProvider::Gemini, &junk).is_err());
        assert!(to_png(b"not a picture").is_none());
        let models = HttpResponse {
            retry_after: None,
            status: 200,
            body: json!({"models": [{"name": "models/gemini-2.5-flash"}, {"name": "models/gemini-2.5-flash-image"}]}).to_string(),
        };
        assert_eq!(
            parse_models(ImageProvider::Gemini, &models).expect("models"),
            vec!["gemini-2.5-flash-image"]
        );
    }

    #[test]
    fn green_is_keyed_out_and_edges_keep_part_of_their_opacity() {
        let mut img = RgbaImage::from_fn(4, 1, |x, _| {
            Rgba(match x {
                0 => [0, 255, 0, 255],
                1 => [200, 30, 40, 255],
                2 => [90, 170, 90, 255],
                _ => [250, 250, 250, 255],
            })
        });
        chroma_key(&mut img);
        assert_eq!(img.get_pixel(0, 0).0[3], 0);
        assert_eq!(img.get_pixel(1, 0).0, [200, 30, 40, 255]);
        let edge = img.get_pixel(2, 0).0;
        assert!(edge[3] > 0 && edge[3] < 255, "{edge:?}");
        assert!(edge[1] <= 90, "green spill taken out: {edge:?}");
        assert_eq!(img.get_pixel(3, 0).0[3], 255);
    }

    #[test]
    fn nothing_is_sent_while_ai_is_off_or_not_set_up() {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.ai_image.fake = Some(|_| panic!("nothing may be sent"));
        app.ai_image.prompt = "a cat".into();
        // The usual service makes drawings only.
        app.ai.key = "k".into();
        app.ai_create(false);
        assert_eq!(
            app.ai_image.status,
            ImageStatus::Failed(tr("aiui.drawings_only_tip"))
        );
        let mut app = ready_app(ImageProvider::Gemini);
        app.ai_image.fake = Some(|_| panic!("nothing may be sent"));
        app.ai_image.prompt = "a cat".into();
        app.settings.ai_enabled = false;
        app.ai_create(false);
        assert_eq!(app.ai_image.status, ImageStatus::Failed(tr("aiimg.off")));
        app.settings.ai_enabled = true;
        app.ai.key.clear();
        assert!(!app.ai_image_ready());
        app.ai_create(false);
        assert_eq!(
            app.ai_image.status,
            ImageStatus::Failed(tr("aiimg.not_set_up"))
        );
        app.ai.key = "k".into();
        app.ai_image.prompt.clear();
        app.ai_create(false);
        assert_eq!(
            app.ai_image.status,
            ImageStatus::Failed(tr("aiimg.need_prompt"))
        );
        app.ai_remove_background();
        assert!(app.ai_image.sent.is_empty());
    }

    fn count_bitmaps(app: &App) -> usize {
        app.doc()
            .all_layers()
            .flat_map(|l| l.shapes.iter())
            .filter(|s| matches!(s.kind, ShapeKind::Bitmap { .. }))
            .count()
    }

    #[test]
    fn candidates_replace_only_the_selected_bitmap_and_undo_keeps_the_original() {
        use tracedraw_core::document::TextSpan;
        let mut app = App::headless();
        let original = png(8, 8, |_, _| [255, 255, 255, 255]);
        let background = app.new_shape(ShapeKind::Bitmap {
            rect: Rect::new(10.0, 20.0, 50.0, 60.0),
            width_px: 8,
            height_px: 8,
            png: original.clone().into(),
            fx: None,
        }).expect("background");
        let text = app.new_shape(ShapeKind::Text {
            spans: vec![TextSpan::new("Hello", "Selawik", 24.0)],
            origin: tracedraw_core::geometry::Point::new(12.0, 30.0),
            frame: None,
            align: tracedraw_core::TextAlign::Left,
            para: Default::default(),
            on_path: None,
        }).expect("text");
        let text_kind = app.doc().find_shape(text).expect("text").kind.clone();
        let candidate = |color| GenImage {
            meta: Default::default(),
            png: png(4, 4, |_, _| color),
            width: 4,
            height: 4,
        };
        let first = candidate([220, 20, 20, 255]);
        let second = candidate([20, 20, 220, 255]);
        app.select(vec![text]);
        let before = app.engine.undo_len();
        assert!(!app.ai_replace_selected_image(&first), "text is never replaced");
        assert_eq!(app.engine.undo_len(), before);

        app.select(vec![background]);
        assert!(app.ai_replace_selected_image(&first));
        let replacement = app.selected_shapes().first().expect("replacement").id;
        assert_ne!(replacement, background);
        let source = app.doc().find_shape(background).expect("original");
        assert!(!source.visible);
        assert!(matches!(&source.kind, ShapeKind::Bitmap { png, .. } if png.as_ref() == original.as_slice()));
        let layer = app.doc().all_layers().find(|l| l.shapes.iter().any(|s| s.id == background)).expect("layer");
        let order: Vec<_> = layer.shapes.iter().map(|s| s.id).collect();
        let source_index = order.iter().position(|id| *id == background).expect("original");
        let replacement_index = order.iter().position(|id| *id == replacement).expect("replacement");
        let text_index = order.iter().position(|id| *id == text).expect("text");
        assert_eq!(replacement_index, source_index + 1);
        assert!(replacement_index < text_index, "text stays above the background");
        assert_eq!(app.doc().find_shape(text).expect("text").kind, text_kind);
        assert!(app.ai_replace_selected_image(&second));
        assert_eq!(app.selected_shapes().first().expect("replacement").id, replacement);
        assert_eq!(count_bitmaps(&app), 2, "switching does not add another image");
        let changed = app.doc().find_shape(replacement).expect("replacement");
        assert!(matches!(&changed.kind, ShapeKind::Bitmap { png, rect, .. }
            if png.as_ref() == second.png.as_slice() && *rect == Rect::new(10.0, 20.0, 50.0, 60.0)));
        assert_eq!(app.doc().find_shape(text).expect("text").kind, text_kind);

        app.engine.undo().expect("undo switch");
        let changed = app.doc().find_shape(replacement).expect("first candidate");
        assert!(matches!(&changed.kind, ShapeKind::Bitmap { png, .. } if png.as_ref() == first.png.as_slice()));
        app.engine.undo().expect("undo replacement");
        assert!(app.doc().find_shape(background).expect("original").visible);
        assert!(app.doc().find_shape(replacement).is_none());
        assert_eq!(app.doc().find_shape(text).expect("text").kind, text_kind);
        app.engine.redo().expect("redo replacement");
        assert!(!app.doc().find_shape(background).expect("original").visible);
        assert!(app.doc().find_shape(replacement).is_some());
    }

    #[test]
    fn created_pictures_go_on_the_page_one_undo_step_each() {
        let mut app = ready_app(ImageProvider::Gemini);
        app.ai_image.fake = Some(|_| gemini_reply(&png(40, 20, |_, _| [200, 10, 10, 255])));
        app.ai_image.prompt = "a red banner".into();
        app.ai_image.count = 2;
        app.ai_create(false);
        assert_eq!(app.ai_image.sent.len(), 2, "Gemini: one request a picture");
        assert_eq!(app.ai_image.status, ImageStatus::Done(2));
        assert_eq!(count_bitmaps(&app), 2);
        assert_eq!(app.ai_image.results.len(), 2);
        // Centred on the page within four fifths of its width.
        let s = app.selected_shapes().pop().expect("selected");
        let ShapeKind::Bitmap { rect, .. } = s.kind else {
            panic!()
        };
        let page = app.page_size();
        assert!((rect.width() - page.width * 0.8).abs() < 1e-6);
        assert!(((rect.x0 + rect.x1) / 2.0 - page.width / 2.0).abs() < 1e-6);
        app.undo();
        assert_eq!(count_bitmaps(&app), 1);
    }

    fn result_picture() -> GenImage {
        GenImage {
            width: 8,
            height: 8,
            png: png(8, 8, |_, _| [10, 20, 30, 255]),
            ..Default::default()
        }
    }

    #[test]
    fn placing_existing_results_does_not_recount_a_completed_order() {
        crate::i18n::with_thread_language("en", || {
            let mut app = App::headless();
            app.ai_image.auto_place = false;
            app.begin_pictures(3, 3);
            let image = result_picture();
            for _ in 0..3 {
                app.ai_place_linked_picture(image.clone(), LinkJob::Generate { vector: false });
            }
            app.ai_image_finish(3);
            assert_eq!(app.ai_image.status, ImageStatus::Done(3));
            assert_eq!(count_bitmaps(&app), 0);
            let cleared = app.ai_image.made;
            assert_eq!(cleared, 3);

            assert!(app.place_results(&[2, 0]));
            assert_eq!(app.status, trf("status.ai_image_placed", &[("n", "2")]));
            assert_eq!(count_bitmaps(&app), 2);
            assert_eq!(app.ai_image.made, cleared);
            app.undo();
            assert_eq!(count_bitmaps(&app), 0);
            app.ai_place_image(&image, None, false);
            assert_eq!(app.status, trf("status.ai_image_placed", &[("n", "1")]));
            assert_eq!(app.ai_image.made, cleared);
            app.ai_place_image_at(
                &image,
                Rect::new(2., 3., 10., 11.),
                tracedraw_core::Affine::IDENTITY,
                false,
            );
            assert_eq!(app.status, trf("status.ai_image_placed", &[("n", "1")]));
            assert_eq!(count_bitmaps(&app), 2);
            assert_eq!(app.ai_image.made, cleared);
            app.undo();
            assert_eq!(count_bitmaps(&app), 1);
            assert_eq!(app.ai_image.results.len(), 3);
            assert_eq!(app.ai_image.made, cleared);
            assert!(app.ai_image.sent.is_empty());
        });
    }

    #[test]
    fn a_blocked_automatic_placement_keeps_the_result_without_counting_a_placement() {
        let mut app = App::headless();
        let layer = app.active_layer().expect("layer");
        app.run(Command::SetLayerLocked { layer, locked: true });
        assert!(app.active_layer().is_none());
        let before = app.engine.last_step_id();
        let image = result_picture();
        app.ai_image_begin(1);
        app.ai_place_linked_picture(image.clone(), LinkJob::Generate { vector: true });
        app.ai_image_finish(1);
        assert_eq!(app.ai_image.status, ImageStatus::Failed(tr("shelf.no_layer")));
        assert_eq!(app.ai_image.made, 0);
        assert_eq!(app.engine.last_step_id(), before);
        assert_eq!(app.ai_image.results.len(), 1);
        app.ai_place_image(&image, None, false);
        assert_eq!(app.status, tr("shelf.no_layer"));
        assert!(!app.place_results(&[0]));
        assert_eq!(app.ai_image.errors, vec![tr("shelf.no_layer")]);
        assert_eq!(app.engine.last_step_id(), before);
        app.undo();
        app.ai_image.auto_place = true;
        app.ai_image_begin(1);
        app.ai_place_linked_picture(image, LinkJob::Remix { source: None });
        app.ai_image_finish(1);
        assert_eq!(app.ai_image.status, ImageStatus::Done(1));
        assert_eq!(app.ai_image.made, 1);
        assert_eq!(count_bitmaps(&app), 1);
        assert_eq!(app.ai_image.results.len(), 2);
    }

    #[test]
    fn vectors_are_traced_from_the_picture() {
        let mut app = ready_app(ImageProvider::Gemini);
        let prior = app
            .new_shape(ShapeKind::Rect {
                rect: Rect::new(1., 1., 10., 10.),
                radius: 0.,
                corners: None,
            })
            .expect("existing object");
        let before = app.engine.undo_len();
        app.ai_image.fake = Some(|_| {
            gemini_reply(&png(64, 64, |x, y| {
                if (x as i32 - 32).pow(2) + (y as i32 - 32).pow(2) < 400 {
                    [20, 60, 200, 255]
                } else {
                    [255, 255, 255, 255]
                }
            }))
        });
        app.ai_image.mode = Mode::Vector;
        app.ai_image.prompt = "a blue dot".into();
        app.ai_generate();
        assert_eq!(app.ai_image.status, ImageStatus::Done(1));
        assert_eq!(
            count_bitmaps(&app),
            0,
            "the picture is replaced by its trace"
        );
        let groups = app
            .doc()
            .all_layers()
            .flat_map(|l| l.shapes.iter())
            .filter(|s| matches!(s.kind, ShapeKind::Group { .. }))
            .count();
        assert_eq!(groups, 1);
        assert_eq!(app.engine.undo_len(), before + 1);
        assert_eq!(app.engine.undo_label(), Some(LABEL_GENERATE));
        let vector = app.selected_shapes().pop().expect("selected group");
        assert!(matches!(vector.kind, ShapeKind::Group { .. }));
        app.undo();
        assert!(app.doc().find_shape(prior).is_some());
        assert!(app.doc().find_shape(vector.id).is_none());
        assert_eq!(count_bitmaps(&app), 0);
        assert_eq!(app.engine.undo_len(), before);
        app.redo();
        assert!(app.doc().find_shape(prior).is_some());
        let restored = app.doc().find_shape(vector.id).expect("restored group");
        assert!(matches!(restored.kind, ShapeKind::Group { .. }));
        assert_eq!(restored.name, vector.name);
        assert_eq!(count_bitmaps(&app), 0);
        assert_eq!(app.ai_image.made, 1);
        // An unclosed group would still be suppressing history trimming.
        app.engine.set_max_history(1);
        assert_eq!(app.engine.undo_len(), 1);
    }

    /// Create vectors with Picture + trace (#2042) through the Gemini
    /// Pro image model: its reply holds the pictures it made while
    /// thinking (parts marked `thought`) before the final one. Only the
    /// final picture is taken and traced: one group of curves, no bitmap.
    #[test]
    fn the_pictures_a_model_thought_with_are_not_placed() {
        let mut app = ready_app(ImageProvider::Gemini);
        app.settings.ai.image_model = "gemini-3-pro-image-preview".into();
        app.ai_image.fake = Some(|req| {
            assert!(req
                .url
                .ends_with("/v1beta/models/gemini-3-pro-image-preview:generateContent"));
            let draft = png(32, 32, |x, _| {
                if x < 16 {
                    [200, 30, 30, 255]
                } else {
                    [255, 255, 255, 255]
                }
            });
            let last = png(64, 64, |x, y| {
                if (x as i32 - 32).pow(2) + (y as i32 - 32).pow(2) < 400 {
                    [20, 60, 200, 255]
                } else {
                    [255, 255, 255, 255]
                }
            });
            Ok(HttpResponse {
                retry_after: None,
                status: 200,
                body: json!({"candidates": [{"content": {"parts": [
                    {"text": "Planning the cross.", "thought": true},
                    {"inlineData": {"mimeType": "image/png", "data": b64(&draft)}, "thought": true},
                    {"inlineData": {"mimeType": "image/png", "data": b64(&last)}, "thoughtSignature": "abc"},
                ]}}]})
                .to_string(),
            })
        });
        app.ai_image.mode = Mode::Vector;
        app.ai_image.vector_engine = VectorEngine::Trace;
        app.ai_image.vector_style = Some(0);
        app.ai_image.prompt = "Minimalist Maltese cross logo".into();
        app.ai_generate();
        assert_eq!(app.ai_image.status, ImageStatus::Done(1));
        assert_eq!(app.ai_image.results.len(), 1);
        assert_eq!(app.ai_image.results[0].width, 64, "the final picture");
        assert_eq!(count_bitmaps(&app), 0);
        let groups = app
            .doc()
            .all_layers()
            .flat_map(|l| l.shapes.iter())
            .filter(|s| matches!(s.kind, ShapeKind::Group { .. }))
            .count();
        assert_eq!(groups, 1);
    }

    /// When the image model cannot be used (#2042), the panel says why
    /// and what to do instead of the service's bare error: a key whose
    /// plan has no quota for the model (free keys and image models), and
    /// a model that makes no pictures.
    #[test]
    fn an_image_model_that_cannot_be_used_is_said_plainly() {
        let mut app = ready_app(ImageProvider::Gemini);
        app.settings.ai.image_model = "gemini-3-pro-image-preview".into();
        app.ai_image.mode = Mode::Vector;
        app.ai_image.prompt = "Minimalist Maltese cross logo".into();
        let failed = |app: &mut App| {
            app.ai_image.sent.clear();
            app.ai_generate();
            assert_eq!(app.ai_image.sent.len(), 1, "not sent again");
            match &app.ai_image.status {
                ImageStatus::Failed(e) => e.clone(),
                s => panic!("{s:?}"),
            }
        };
        // A free key: the quota of the model is zero.
        app.ai_image.fake = Some(|_| {
            Ok(HttpResponse {
                retry_after: None,
                status: 429,
                body: json!({"error": {"code": 429, "status": "RESOURCE_EXHAUSTED", "message": "You exceeded your current quota, please check your plan and billing details. * Quota exceeded for metric: generativelanguage.googleapis.com/generate_content_free_tier_requests, limit: 0, model: gemini-3-pro-image"}}).to_string(),
            })
        });
        let e = failed(&mut app);
        assert!(
            e.starts_with(&trf(
                "aiimg.error_no_quota",
                &[("model", "gemini-3-pro-image-preview"), ("status", "429")]
            )),
            "{e}"
        );
        assert!(e.contains("SVG"), "the way that needs no image model: {e}");
        assert!(e.contains("limit: 0"), "the service's words follow: {e}");
        // A quota that is used up, not zero, reads as before.
        app.ai_image.fake = Some(|_| {
            Ok(HttpResponse {
                retry_after: None,
                status: 429,
                body:
                    json!({"error": {"message": "Quota exceeded, limit: 100, please retry in 30s"}})
                        .to_string(),
            })
        });
        let e = failed(&mut app);
        assert!(
            e.starts_with(&trf("ai.error_rate_limited", &[("status", "429")])),
            "{e}"
        );
        // A model that writes text only.
        app.settings.ai.image_model = "gemini-2.5-flash".into();
        app.ai_image.fake = Some(|_| {
            Ok(HttpResponse {
                retry_after: None,
                status: 400,
                body: json!({"error": {"code": 400, "status": "INVALID_ARGUMENT", "message": "The requested combination of response modalities (TEXT, IMAGE) is not supported by the model. models/gemini-2.5-flash accepts the following combination of response modalities: * TEXT"}}).to_string(),
            })
        });
        let e = failed(&mut app);
        assert!(
            e.starts_with(&trf(
                "aiimg.error_not_image_model",
                &[("model", "gemini-2.5-flash"), ("status", "400")]
            )),
            "{e}"
        );
        // It answered with words and no picture.
        app.ai_image.fake = Some(|_| {
            Ok(HttpResponse {
                retry_after: None,
                status: 200,
                body: json!({"candidates": [{"content": {"parts": [{"text": "Here is a description of a Maltese cross."}]}}]}).to_string(),
            })
        });
        let e = failed(&mut app);
        assert!(e.contains("Here is a description"), "{e}");
        assert_eq!(count_bitmaps(&app), 0);
    }

    #[test]
    fn remix_and_remove_background_work_on_the_selected_bitmap() {
        let mut app = ready_app(ImageProvider::Gemini);
        let src = png(8, 8, |_, _| [255, 255, 255, 255]);
        let id = app
            .new_shape(ShapeKind::Bitmap {
                rect: Rect::new(10.0, 10.0, 50.0, 50.0),
                width_px: 8,
                height_px: 8,
                png: src.into(),
                fx: None,
            })
            .expect("bitmap");
        app.select(vec![id]);
        // Remove Background through a service that paints the back green.
        app.ai_image.fake = Some(|_| {
            gemini_reply(&png(8, 8, |x, _| {
                if x < 4 {
                    [0, 255, 0, 255]
                } else {
                    [180, 40, 40, 255]
                }
            }))
        });
        app.ai_remove_background();
        assert_eq!(app.ai_image.status, ImageStatus::Done(1));
        let body: Value = serde_json::from_str(&app.ai_image.sent[0].body).expect("json");
        assert!(body.to_string().contains("#00FF00"));
        let s = app.doc().find_shape(id).cloned().expect("shape");
        let ShapeKind::Bitmap { png: out, rect, .. } = &s.kind else {
            panic!()
        };
        assert_eq!(*rect, Rect::new(10.0, 10.0, 50.0, 50.0), "stays in place");
        let img = crate::bitmap_fx::decode(out).expect("png");
        assert_eq!(img.get_pixel(0, 0).0[3], 0);
        assert_eq!(img.get_pixel(7, 0).0[3], 255);
        app.undo();
        let s = app.doc().find_shape(id).cloned().expect("shape");
        let ShapeKind::Bitmap { png: back, .. } = &s.kind else {
            panic!()
        };
        assert_eq!(
            crate::bitmap_fx::decode(back)
                .expect("png")
                .get_pixel(0, 0)
                .0,
            [255, 255, 255, 255]
        );
        // Remix adds the changed picture over the source.
        app.select(vec![id]);
        app.ai_image.mode = Mode::Remix;
        app.ai_image.remix_prompt = "make it red".into();
        app.ai_image.fake = Some(|_| gemini_reply(&png(16, 8, |_, _| [255, 0, 0, 255])));
        app.ai_generate();
        assert_eq!(count_bitmaps(&app), 2);
        let s = app.selected_shapes().pop().expect("remix");
        let ShapeKind::Bitmap { rect, .. } = s.kind else {
            panic!()
        };
        assert!((rect.height() - 40.0).abs() < 1e-9 && (rect.width() - 80.0).abs() < 1e-9);
    }

    #[test]
    fn art_styles_remix_the_selection_with_their_request() {
        let mut app = ready_app(ImageProvider::Gemini);
        let pic = png(8, 8, |_, _| [255, 255, 255, 255]);
        let layer = app.active_layer().expect("a layer");
        let id = app.engine.new_shape_id();
        let mut s = Shape::new(
            id,
            ShapeKind::Bitmap {
                rect: Rect::new(10.0, 10.0, 50.0, 50.0),
                width_px: 8,
                height_px: 8,
                png: pic.into(),
                fx: Default::default(),
            },
        );
        s.fill = tracedraw_core::Fill::None;
        app.run(tracedraw_core::Command::AddShape { layer, shape: s });
        app.select(vec![id]);
        app.ai_image.style = Some(0);
        app.ai_image.fake = Some(|_| gemini_reply(&png(8, 8, |_, _| [0, 0, 255, 255])));
        app.ai_art_style(2);
        assert_eq!(app.ai_image.mode, Mode::Remix);
        assert_eq!(app.ai_image.style, None);
        assert_eq!(app.ai_image.remix_prompt, ART_STYLES[2].1);
        assert!(app.ai_image.sent[0].body.contains("pencil sketch"));
        assert_eq!(app.docker_tab, crate::app::DockerTab::AiGenerate);
        assert_eq!(count_bitmaps(&app), 2);
        // Every style has its menu name.
        for (key, words) in ART_STYLES {
            assert_ne!(crate::i18n::tr(key), key);
            assert!(words.contains("Keep its subject"));
        }
    }

    fn select_remix_bitmap(app: &mut App, red: u8) -> SourceImage {
        let bytes = png(2, 2, |_, _| [red, 0, 0, 255]);
        let id = app
            .new_shape(ShapeKind::Bitmap {
                rect: Rect::new(10., 10., 30., 30.),
                width_px: 2,
                height_px: 2,
                png: bytes.clone().into(),
                fx: None,
            })
            .expect("source bitmap");
        app.select(vec![id]);
        SourceImage {
            png: bytes,
            width: 2,
            height: 2,
            shape: Some(id),
        }
    }

    #[test]
    fn art_styles_refresh_the_prompt_and_source_even_for_identical_results() {
        crate::ai_gallery::reset();
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image.auto_place = false;
        let first = select_remix_bitmap(&mut app, 10);
        app.ai_art_style(0);
        let image = app.ai_image.results[0].png.clone();
        crate::ai_gallery::gallery_mut(|g| {
            g.sync(&app);
            assert_eq!(g.params_for(0).source, Some(first));
            assert_eq!(g.params_for(0).remix_prompt, ART_STYLES[0].1);
        });

        let second = select_remix_bitmap(&mut app, 20);
        app.ai_art_style(1);
        assert_eq!(app.ai_image.results[0].png, image);
        let batch = app.ai_image.picture_batch;
        // A later menu action without a selection cannot claim the result.
        app.select(Vec::new());
        app.ai_art_style(2);
        assert!(matches!(app.ai_image.status, ImageStatus::Failed(_)));
        assert_eq!(app.ai_image.picture_batch, batch);
        assert_eq!(app.ai_image.results[0].png, image);
        crate::ai_gallery::gallery_mut(|g| {
            g.sync(&app);
            let params = g.params_for(0);
            assert_eq!(params.mode, Mode::Remix);
            assert_eq!(params.source, Some(second));
            assert_eq!(params.remix_prompt, ART_STYLES[1].1);
        });
        assert!(app.ai_image.sent.is_empty());
    }

    #[test]
    fn panel_remix_captures_the_selection_before_a_rejected_retry() {
        crate::ai_gallery::reset();
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image.auto_place = false;
        let source = select_remix_bitmap(&mut app, 30);
        app.ai_image.mode = Mode::Remix;
        app.ai_image.remix_prompt = "brighter".into();
        assert!(app.ai_image.source.is_none());
        app.generate_from_panel();
        assert!(app.poll_ai_image());
        assert!(!app.poll_ai_image());
        assert_eq!(app.ai_image.results.len(), 1);
        let batch = app.ai_image.picture_batch;
        app.ai_image.remix_prompt.clear();
        app.generate_from_panel();
        assert!(matches!(app.ai_image.status, ImageStatus::Failed(_)));
        assert_eq!(app.ai_image.picture_batch, batch);
        assert_eq!(app.ai_image.results.len(), 1);
        crate::ai_gallery::gallery_mut(|g| {
            g.sync(&app);
            let params = g.params_for(0);
            assert_eq!(params.source, Some(source));
            assert_eq!(params.remix_prompt, "brighter");
        });
        assert!(app.ai_image.sent.is_empty());
    }

    thread_local! {
        /// How many more requests the test service answers "busy".
        static BUSY: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    /// A busy image service (503, #2037) is asked again by itself, and
    /// the picture comes.
    #[test]
    fn a_busy_image_service_is_asked_again() {
        let mut app = ready_app(ImageProvider::Gemini);
        BUSY.with(|b| b.set(2));
        app.ai_image.fake = Some(|_| {
            let left = BUSY.with(|b| b.get());
            if left > 0 {
                BUSY.with(|b| b.set(left - 1));
                return Ok(HttpResponse {
                    retry_after: None,
                    status: 503,
                    body: json!({"error": {"code": 503, "message": "The model is overloaded.", "status": "UNAVAILABLE"}}).to_string(),
                });
            }
            gemini_reply(&png(8, 8, |_, _| [200, 30, 30, 255]))
        });
        app.ai_image.prompt = "a red square".into();
        app.ai_create(false);
        assert_eq!(app.ai_image.sent.len(), 3);
        assert_eq!(app.ai_image.status, ImageStatus::Done(1));
        assert_eq!(count_bitmaps(&app), 1);
        // One that stays busy: every try, then the plain message.
        BUSY.with(|b| b.set(100));
        app.ai_image.sent.clear();
        app.ai_create(false);
        assert_eq!(app.ai_image.sent.len(), 4);
        match &app.ai_image.status {
            ImageStatus::Failed(e) => assert!(
                e.starts_with(&trf(
                    "ai.error_busy_retried",
                    &[("status", "503"), ("n", "4")]
                )) && e.contains("The model is overloaded"),
                "{e}"
            ),
            s => panic!("{s:?}"),
        }
        assert!(!app.ai_image.busy());
    }

    #[test]
    fn errors_of_the_service_are_shown_and_nothing_is_placed() {
        let mut app = ready_app(ImageProvider::OpenAi);
        app.ai_image.fake = Some(|_| {
            Ok(HttpResponse {
                retry_after: None,
                status: 429,
                body: json!({"error": {"message": "Rate limit reached"}}).to_string(),
            })
        });
        app.ai_image.prompt = "x".into();
        app.ai_create(false);
        match &app.ai_image.status {
            ImageStatus::Failed(e) => assert!(e.contains("429") && e.contains("Rate limit")),
            s => panic!("{s:?}"),
        }
        assert_eq!(count_bitmaps(&app), 0);
        app.ai_image.fake = Some(|_| Err("network down".into()));
        app.ai_create(false);
        assert_eq!(
            app.ai_image.status,
            ImageStatus::Failed(trf("ai.network_error", &[("e", "network down")]))
        );
    }

    #[test]
    fn aspect_ratios_match_the_reference_picture() {
        assert_eq!(Aspect::nearest(1600, 900), Aspect::Wide169);
        assert_eq!(Aspect::nearest(1000, 1000), Aspect::Square);
        assert_eq!(Aspect::nearest(800, 1000), Aspect::Portrait45);
        assert_eq!(Aspect::nearest(2100, 900), Aspect::Ultrawide219);
        let mut app = ready_app(ImageProvider::Gemini);
        app.ai_image.aspect = Aspect::MatchSource;
        assert_eq!(app.ai_aspect(), Aspect::Square, "no reference: square");
        app.ai_source_from_bytes(&png(30, 20, |_, _| [1, 2, 3, 255]));
        assert_eq!(app.ai_aspect(), Aspect::Landscape32);
        app.ai_source_from_bytes(b"junk");
        assert!(matches!(app.ai_image.status, ImageStatus::Failed(_)));
    }

    #[test]
    fn an_example_image_goes_with_the_prompt() {
        let mut app = ready_app(ImageProvider::Gemini);
        app.ai_image.fake = Some(|_| gemini_reply(&png(8, 8, |_, _| [9, 9, 9, 255])));
        app.ai_source_from_bytes(&png(4, 4, |_, _| [200, 0, 0, 255]));
        app.ai_image.prompt = "the same in blue".into();
        app.ai_create(false);
        let body: Value = serde_json::from_str(&app.ai_image.sent[0].body).expect("json");
        assert!(body
            .pointer("/contents/0/parts/0/inline_data/data")
            .is_some());
        assert!(body.to_string().contains("reference"));
        // With the OpenAI API the example is edited.
        let mut app = ready_app(ImageProvider::OpenAi);
        app.ai_image.fake = Some(|_| {
            Ok(HttpResponse {
                retry_after: None,
                status: 200,
                body: json!({"data": [{"b64_json": b64(&png(4, 4, |_, _| [1, 1, 1, 255]))}]})
                    .to_string(),
            })
        });
        app.ai_source_from_bytes(&png(4, 4, |_, _| [200, 0, 0, 255]));
        app.ai_image.prompt = "x".into();
        app.ai_image.count = 2;
        app.ai_create(false);
        assert_eq!(app.ai_image.sent.len(), 2);
        assert!(app
            .ai_image
            .sent
            .iter()
            .all(|r| r.url.ends_with("/images/edits")));
    }

    #[test]
    fn results_replace_the_last_ones_and_can_stay_out_of_the_drawing() {
        let mut app = ready_app(ImageProvider::Gemini);
        app.ai_image.fake = Some(|_| gemini_reply(&png(8, 8, |_, _| [9, 9, 9, 255])));
        app.ai_image.prompt = "x".into();
        app.ai_image.count = 3;
        app.ai_create(false);
        assert_eq!(app.ai_image.results.len(), 3);
        app.ai_image.auto_place = false;
        app.ai_image.count = 1;
        app.ai_create(false);
        assert_eq!(
            app.ai_image.results.len(),
            1,
            "a new Generate replaces them"
        );
        assert_eq!(count_bitmaps(&app), 3, "not inserted");
        assert_eq!(app.ai_image.status, ImageStatus::Done(1));
    }

    #[test]
    fn svg_vectors_come_from_the_drawing_service_as_shapes() {
        assert_eq!(
            extract_svg(
                "Here:\n```svg\n<svg viewBox='0 0 10 10'><rect width='5' height='5'/></svg>\n```"
            ),
            Some("<svg viewBox='0 0 10 10'><rect width='5' height='5'/></svg>".to_string())
        );
        assert_eq!(extract_svg("no drawing"), None);
        // The usual service (Messages API), without a key: nothing is sent.
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.ai_image.mode = Mode::Vector;
        app.ai_image.vector_engine = VectorEngine::Svg;
        app.ai_image.prompt = "a red square and a blue circle".into();
        app.ai_generate();
        assert_eq!(
            app.ai_image.status,
            ImageStatus::Failed(tr("aiimg.svg_needs_drawing"))
        );
        app.ai.key = "k".into();
        app.ai_image.fake = Some(|_| {
            Ok(HttpResponse {
                retry_after: None,
                status: 200,
                body: json!({
                    "content": [{"type": "text", "text": "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 50'><rect x='0' y='0' width='40' height='40' fill='#ff0000'/><circle cx='75' cy='25' r='20' fill='#0000ff'/></svg>"}],
                    "stop_reason": "end_turn"
                })
                .to_string(),
            })
        });
        app.ai_generate();
        assert_eq!(app.ai_image.status, ImageStatus::Done(1));
        let body: Value = serde_json::from_str(&app.ai_image.sent[0].body).expect("json");
        assert!(body["system"].as_str().is_some_and(|t| t.contains("SVG")));
        let g = app.selected_shapes().pop().expect("group");
        let ShapeKind::Group { children } = &g.kind else {
            panic!("a group");
        };
        assert_eq!(children.len(), 2);
        assert_eq!(g.name.as_deref(), Some(tr("aiimg.vector_name").as_str()));
        // Fitted to four fifths of the page width.
        use tracedraw_core::geometry::Shape as _;
        let b = g.page_path().bounding_box();
        assert!(
            (b.width() - app.page_size().width * 0.8).abs() < 0.5,
            "{}",
            b.width()
        );
        app.undo();
        assert!(app.doc().all_layers().all(|l| l.shapes.is_empty()));
    }

    #[test]
    fn usage_rejects_http_errors_and_broken_picture_replies_without_pricing_them() {
        let mut app = ready_app(ImageProvider::Gemini);
        for status in [403, 200] {
            app.ai_image_begin(1);
            let response = HttpResponse {
                status,
                body: "{}".into(),
                retry_after: None,
            };
            app.ai_image_receive(Ok(response), Job::Generate { vector: false }, None);
        }
        assert_eq!(app.ai_image.usage.counts.failed, 2);
        assert_eq!(app.ai_image.usage.estimated_fen, 0);
        app.ai_image_begin(1);
        let reply = gemini_reply(&png(8, 8, |_, _| [1, 2, 3, 255]));
        app.ai_image_receive(reply, Job::Generate { vector: false }, None);
        assert_eq!(app.ai_image.usage.counts.ok, 1);
        assert_eq!(app.ai_image.usage.estimated_fen, LocalRate::Picture.fen());
        assert_eq!(app.settings.connections.usage, app.ai_image.usage.counts);
    }

    #[test]
    fn downloaded_images_are_counted_once_per_finished_reply() {
        let mut app = ready_app(ImageProvider::OpenAi);
        let image = png(8, 8, |_, _| [1, 2, 3, 255]);
        for reply in [
            Err("download failed".to_owned()),
            Ok(vec![b"broken".to_vec()]),
            Ok(vec![image.clone(), image]),
        ] {
            app.ai_image_begin(1);
            let (tx, rx) = std::sync::mpsc::channel();
            let params = crate::ai_candidates::current_params(&app);
            app.ai_image.pending_links.push(PendingLink { request: None, params, job: LinkJob::Other, rx });
            let before = app.ai_image.usage;
            assert!(app.ai_image_poll_links());
            assert_eq!(before, app.ai_image.usage);
            tx.send(reply).expect("test reply");
            assert!(!app.ai_image_poll_links());
        }
        let usage = app.ai_image.usage;
        assert_eq!((usage.counts.requests, usage.counts.ok, usage.counts.failed), (3, 1, 2));
        assert_eq!(usage.estimated_fen, LocalRate::Picture.fen());
    }

    #[test]
    fn only_a_usable_svg_counts_towards_the_estimate() {
        let mut app = ready_app(ImageProvider::OpenAi);
        for svg in ["<svg></svg>", MOCK_SVG] {
            app.ai_image_begin(1);
            let reply = HttpResponse {
                status: 200,
                body: json!({"choices": [{"message": {"content": svg}}]}).to_string(),
                retry_after: None,
            };
            app.ai_image_receive(Ok(reply), Job::Svg, None);
        }
        let usage = app.ai_image.usage;
        assert_eq!((usage.counts.ok, usage.counts.failed), (1, 1));
        assert_eq!(usage.estimated_fen, LocalRate::Svg.fen());
    }

    #[test]
    fn offline_image_replies_update_counts_but_not_the_estimate() {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image.prompt = "sample".into();
        app.ai_create(false);
        assert_eq!(app.ai_image.usage.counts.ok, 1);
        assert_eq!(app.ai_image.usage.estimated_fen, 0);
        assert!(app.ai_image.sent.is_empty());
    }

    #[test]
    fn mock_sizes_match_every_panel_ratio_within_the_sample_budget() {
        for aspect in Aspect::ALL {
            let (w, h) = aspect.mock_dimensions();
            assert!((1..=512).contains(&w) && (1..=512).contains(&h));
            assert!(w * h <= 512 * 384);
            let ratio = f64::from(w) / f64::from(h);
            assert!((ratio - aspect.value()).abs() < f64::EPSILON, "{aspect:?}");
        }
    }

    #[test]
    fn mock_png_matches_the_default_selected_and_reference_aspects() {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image.auto_place = false;
        app.ai_image.prompt = "a cat".into();
        let check = |app: &mut App, expected| {
            app.ai_create(false);
            assert_eq!(app.ai_image.status, ImageStatus::Done(1));
            assert!(app.ai_image.sent.is_empty());
            let image = &app.ai_image.results[0];
            assert_eq!((image.width, image.height), expected);
            let png = crate::bitmap_fx::decode(&image.png).expect("sample PNG");
            assert_eq!(png.dimensions(), expected);
        };
        check(&mut app, (384, 384));
        app.ai_image.aspect = Aspect::Wide169;
        check(&mut app, (512, 288));
        app.ai_image.aspect = Aspect::Square;
        check(&mut app, (384, 384));
        app.ai_image.aspect = Aspect::MatchSource;
        check(&mut app, (384, 384));
        app.ai_source_from_bytes(&png(9, 16, |_, _| [10, 20, 30, 255]));
        check(&mut app, (288, 512));
    }

    #[test]
    fn mock_generate_needs_no_key_and_repeats_exactly() {
        // The default service makes no pictures and no key is set: the
        // mock still runs generate, result and placement.
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai.key.clear();
        assert!(app.ai_image_ready());
        assert!(app.ai_image_tip().is_none());
        assert!(app.ai_image_problem().is_none());
        // Keep the original 4:3 sample and lock its seed for both runs.
        app.ai_image.aspect = Aspect::Landscape43;
        app.ai_image.seed = Some(0xF00D_CAFE);
        app.ai_image.seed_locked = true;
        app.ai_image.prompt = "a cat".into();
        app.ai_create(false);
        assert_eq!(app.ai_image.status, ImageStatus::Done(1));
        assert_eq!(count_bitmaps(&app), 1, "auto-place puts it on the page");
        assert!(app.ai_image.sent.is_empty(), "nothing was sent");
        let first = app.ai_image.results[0].clone();
        assert_eq!((first.width, first.height), (512, 384));
        assert!(!first.png.is_empty());
        // A second run with the same seed gives the very same bytes.
        let mut again = App::headless();
        again.settings.ai_enabled = true;
        again.settings.ai.mock = true;
        again.ai_image.aspect = Aspect::Landscape43;
        again.ai_image.seed = Some(0xF00D_CAFE);
        again.ai_image.seed_locked = true;
        again.ai_image.prompt = "a cat".into();
        again.ai_create(false);
        assert_eq!(again.ai_image.results[0].png, first.png);
        // One undo step takes the placed sample back off.
        app.undo();
        assert_eq!(count_bitmaps(&app), 0);
    }

    /// The seed the panel shows is the one the pictures asked with: an
    /// unlocked seed is redrawn for every generation, a locked one goes
    /// into every generation unchanged (#419).
    #[test]
    fn the_seed_is_redrawn_when_unlocked_and_kept_when_locked() {
        assert_ne!(next_seed(Some(7)), Some(7), "the seed never sticks");
        assert_eq!(
            next_seed(Some(7)),
            next_seed(Some(7)),
            "the chain is deterministic"
        );
        assert!(next_seed(None).is_some(), "a missing seed is drawn");

        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image.seed = Some(7);
        app.ai_image.prompt = "a cat".into();
        app.ai_create(false);
        assert_eq!(app.ai_image.seed, next_seed(Some(7)), "redrawn, not kept");
        let unlocked = app.ai_image.results[0].png.clone();

        // Locked: the same seed twice, the same picture twice.
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image.seed = Some(7);
        app.ai_image.seed_locked = true;
        app.ai_image.prompt = "a cat".into();
        app.ai_create(false);
        assert_eq!(app.ai_image.seed, Some(7), "a locked seed is kept");
        let locked_once = app.ai_image.results[0].png.clone();
        app.ai_image.results.clear();
        app.ai_create(false);
        assert_eq!(app.ai_image.seed, Some(7));
        assert_eq!(app.ai_image.results[0].png, locked_once);
        assert_ne!(locked_once, unlocked, "another seed, another picture");
    }

    #[test]
    fn mock_remix_makes_its_own_fixed_sample() {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image.source = Some(SourceImage {
            png: png(16, 16, |_, _| [10, 20, 30, 255]),
            width: 16,
            height: 16,
            shape: None,
        });
        app.ai_image.remix_prompt = "make it brighter".into();
        app.ai_remix();
        assert_eq!(app.ai_image.status, ImageStatus::Done(1));
        assert_eq!(app.ai_image.results.len(), 1);
        assert_eq!(count_bitmaps(&app), 1);
        assert!(app.ai_image.sent.is_empty(), "nothing was sent");
        // Compare equal sizes so a different seed is what changes the PNG.
        let remix = &app.ai_image.results[0];
        assert_eq!((remix.width, remix.height), (512, 384));
        let mut gen = App::headless();
        gen.settings.ai_enabled = true;
        gen.settings.ai.mock = true;
        gen.ai_image.aspect = Aspect::Landscape43;
        gen.ai_image.prompt = "a cat".into();
        gen.ai_create(false);
        assert_ne!(gen.ai_image.results[0].png, app.ai_image.results[0].png);
    }

    #[test]
    fn mock_svg_vector_draws_a_fixed_sample_group() {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image.mode = Mode::Vector;
        app.ai_image.vector_engine = VectorEngine::Svg;
        app.ai_image.prompt = "a poster".into();
        app.ai_generate();
        assert_eq!(app.ai_image.status, ImageStatus::Done(1));
        assert!(app.ai_image.sent.is_empty(), "nothing was sent");
        assert_eq!(count_bitmaps(&app), 0);
        let g = app.selected_shapes().pop().expect("group");
        assert!(matches!(&g.kind, ShapeKind::Group { .. }));
        assert_eq!(g.name.as_deref(), Some(tr("aiimg.vector_name").as_str()));
        app.undo();
        assert!(app.doc().all_layers().all(|l| l.shapes.is_empty()));
    }

    #[test]
    fn mock_off_by_default_uses_the_normal_path() {
        let mut app = ready_app(ImageProvider::Gemini);
        assert!(!app.settings.ai.mock, "real mode is the default");
        assert!(!crate::ai::AiPrefs::default().mock);
        app.ai_image.fake =
            Some(|_| gemini_reply(&png(8, 8, |x, y| [x as u8, y as u8, 0, 255])));
        app.ai_image.prompt = "a cat".into();
        app.ai_create(false);
        // The real send path ran: a request was made and its reply read.
        assert!(!app.ai_image.sent.is_empty());
        assert_eq!(app.ai_image.results.len(), 1);
        assert_eq!(
            (app.ai_image.results[0].width, app.ai_image.results[0].height),
            (8, 8)
        );
    }

    /// The reference pictures of an app, told apart by their width.
    fn reference_app(n: u32) -> App {
        let mut app = App::headless();
        for i in 0..n {
            app.ai_image.references.push(SourceImage {
                png: vec![i as u8],
                width: i + 1,
                height: 1,
                shape: None,
            });
        }
        app.ai_image.source = app.ai_image.references.first().cloned();
        app
    }

    /// The widths of the reference pictures, to see their order.
    fn widths(app: &App) -> Vec<u32> {
        app.ai_image.references.iter().map(|r| r.width).collect()
    }

    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    mod picture_picker {
        use super::*;
        use crate::files::{test_pick, test_save};
        use std::path::PathBuf;

        fn picture() -> PathBuf {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testdata/palette.png")
        }

        #[test]
        fn partial_reference_batch_blocks_another_pick_and_generation() {
            let mut app = reference_app(0);
            app.settings.ai_enabled = true;
            app.settings.ai.mock = true;
            app.ai_image.prompt = "Sample".into();
            let jpeg = picture().with_file_name("progressive-rgb.jpg");
            test_pick::answer(vec![jpeg]);
            app.ai_reference_from_file();
            // Model a web frame after the first picture arrived, with
            // the remaining callback still owned by the picker.
            app.ai_import_picture(&crate::files::read(picture()).expect("png"), true);
            assert!(app.ai_image.picking_references());
            test_pick::answer(vec![picture()]);
            app.ai_reference_from_file();
            app.ai_reference_from_selection();
            app.generate_from_panel();
            assert!(!app.ai_image.busy() && app.ai_image.sent.is_empty());
            test_save::finish(&mut app);
            assert_eq!(widths(&app), [8, 24]);
            assert!(!app.ai_image.picking_references());
            // The blocked click did not consume the next picker answer.
            app.ai_reference_from_file();
            test_save::finish(&mut app);
            assert_eq!(widths(&app), [8, 24, 8]);
        }

        #[test]
        fn cancelling_a_batch_disowns_late_answers_even_after_a_new_pick() {
            let mut app = reference_app(1);
            test_pick::answer(vec![picture()]);
            app.ai_reference_from_file();
            app.ai_image.cancel_reference_pick();
            assert!(!app.ai_image.picking_references());
            test_pick::answer(vec![picture().with_file_name("progressive-rgb.jpg")]);
            app.ai_reference_from_file();
            test_save::finish(&mut app);
            assert_eq!(widths(&app), [1, 24]);
            assert!(!app.ai_image.picking_references());
        }

        #[test]
        fn reference_picker_appends_four_in_order_but_remix_stays_single() {
            let mut app = reference_app(0);
            let jpeg = picture().with_file_name("progressive-rgb.jpg");
            test_pick::answer(vec![picture(), jpeg.clone(), picture(), jpeg.clone(), PathBuf::new()]);
            app.ai_reference_from_file();
            assert!(app.ai_image.references.is_empty());
            test_save::finish(&mut app);
            assert_eq!(widths(&app), [8, 24, 8, 24]);
            assert_eq!(app.ai_image.source.as_ref(), app.ai_image.references.first());
            assert!(!matches!(app.ai_image.status, ImageStatus::Failed(_)));

            app.ai_image.choose_mode(Mode::Remix);
            test_pick::answer(vec![jpeg, picture()]);
            app.ai_source_from_file();
            test_save::finish(&mut app);
            assert_eq!(app.ai_image.source.as_ref().map(|s| s.width), Some(24));
            assert_eq!(widths(&app), [8, 24, 8, 24]);
        }

        #[test]
        fn unreadable_and_invalid_pictures_leave_room_for_later_references() {
            let mut app = reference_app(2);
            // The browser passes a rejected read to the same decoder as
            // an empty file. It must leave both remaining slots available.
            app.ai_import_picture(&[], true);
            assert!(matches!(app.ai_image.status, ImageStatus::Failed(ref message)
                if message == &tr("aiimg.unreadable_image")));
            assert_eq!(widths(&app), [1, 2]);
            assert_eq!(app.ai_image.source.as_ref(), app.ai_image.references.first());
            test_pick::answer(vec![
                PathBuf::new(),
                picture(),
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
                picture().with_file_name("progressive-rgb.jpg"),
                picture(),
            ]);
            app.ai_reference_from_file();
            test_save::finish(&mut app);
            assert_eq!(widths(&app), [1, 2, 8, 24]);
            assert!(!app.ai_image.picking_references());
            assert_eq!(app.ai_image.source.as_ref(), app.ai_image.references.first());
            assert!(matches!(app.ai_image.status, ImageStatus::Failed(ref message)
                if message == &tr("aiimg.unreadable_image")));
        }

        #[test]
        fn multiple_references_do_not_follow_the_user_into_another_drawing() {
            let mut app = reference_app(0);
            let mut other = reference_app(1);
            test_pick::answer(vec![picture(), picture()]);
            app.ai_reference_from_file();
            test_save::finish(&mut other);
            assert_eq!(widths(&other), [1]);
            assert_eq!(other.ai_image.source.as_ref(), other.ai_image.references.first());
        }

        #[test]
        fn cancelled_or_unreadable_reference_does_not_redirect_the_next_source() {
            for paths in [Vec::new(), vec![PathBuf::new()]] {
                let mut app = reference_app(1);
                test_pick::answer(paths);
                app.ai_reference_from_file();
                test_save::finish(&mut app);
                assert_eq!(widths(&app), vec![1]);
                assert!(!app.ai_image.picking_references());

                app.ai_image.mode = Mode::Remix;
                test_pick::answer(vec![picture()]);
                app.ai_source_from_file();
                assert!(!app.ai_image.picking_references());
                test_save::finish(&mut app);
                assert_eq!(widths(&app), vec![1]);
                assert_eq!(app.ai_image.source.as_ref().map(|s| s.width), Some(8));
            }
        }

        #[test]
        fn reference_pick_keeps_the_first_picture_and_rechecks_capacity() {
            let mut app = reference_app(1);
            test_pick::answer(vec![picture()]);
            app.ai_reference_from_file();
            test_save::finish(&mut app);
            assert_eq!(widths(&app), vec![1, 8]);
            assert_eq!(app.ai_image.source.as_ref().map(|s| s.width), Some(1));

            test_pick::answer(vec![picture()]);
            app.ai_reference_from_file();
            let extra = app.ai_image.references[1].clone();
            app.ai_image.references.resize(MAX_REFERENCES, extra);
            let full = widths(&app);
            test_save::finish(&mut app);
            assert_eq!(widths(&app), full);
            assert_eq!(app.ai_image.source.as_ref().map(|s| s.width), Some(1));
            assert!(matches!(app.ai_image.status, ImageStatus::Failed(_)));
        }

        #[test]
        fn late_pick_does_not_change_another_mode_or_drawing() {
            let mut app = reference_app(1);
            test_pick::answer(vec![picture()]);
            app.ai_reference_from_file();
            app.ai_image.mode = Mode::Remix;
            test_save::finish(&mut app);
            assert_eq!(widths(&app), vec![1]);

            let mut other = reference_app(2);
            other.ai_image.mode = Mode::Remix;
            test_pick::answer(vec![picture()]);
            app.ai_source_from_file();
            test_save::finish(&mut other);
            assert_eq!(other.ai_image.source.as_ref().map(|s| s.width), Some(1));
        }
    }

    #[test]
    fn returning_to_create_uses_only_the_visible_first_reference() {
        for mode in [Mode::Remix, Mode::Vector] {
            for n in [0, 2] {
                let mut app = reference_app(n);
                let original = app.ai_image.references.clone();
                app.ai_image.choose_mode(mode);
                app.ai_image.source = Some(SourceImage {
                    png: vec![99],
                    width: 960,
                    height: 480,
                    shape: None,
                });
                app.ai_image.choose_mode(Mode::Create);
                assert_eq!(app.ai_image.references, original);
                assert_eq!(app.ai_image.source.as_ref(), original.first());
                assert_eq!(
                    app.panel_prompt(Mode::Create).contains("Use the attached picture"),
                    n > 0
                );
                assert!(app.ai_image.sent.is_empty());
            }
        }
    }

    #[test]
    fn a_reference_picture_moves_to_another_place() {
        let mut app = reference_app(4);
        assert!(app.ai_move_reference(0, 2));
        assert_eq!(widths(&app), vec![2, 3, 1, 4]);
    }

    #[test]
    fn the_reference_picture_follows_the_first_of_the_list() {
        let mut app = reference_app(3);
        assert!(app.ai_move_reference(0, 2));
        assert_eq!(widths(&app), vec![2, 3, 1]);
        // The picture the service takes as the example is the first of
        // the list, so it is the one that was moved there.
        assert_eq!(app.ai_image.source.as_ref().map(|s| s.width), Some(2));
    }

    #[test]
    fn a_place_that_is_not_there_leaves_the_list_and_the_picture_alone() {
        let mut app = reference_app(3);
        assert!(!app.ai_move_reference(0, 5));
        assert_eq!(widths(&app), vec![1, 2, 3]);
        assert_eq!(app.ai_image.source.as_ref().map(|s| s.width), Some(1));
        assert!(!app.ai_move_reference(5, 0));
        assert_eq!(widths(&app), vec![1, 2, 3]);
        assert_eq!(app.ai_image.source.as_ref().map(|s| s.width), Some(1));
    }

    #[test]
    fn a_reference_picture_goes_one_place_earlier_or_later() {
        let mut app = reference_app(4);
        assert!(app.ai_move_reference_up(2));
        assert_eq!(widths(&app), vec![1, 3, 2, 4]);
        assert!(app.ai_move_reference_down(0));
        assert_eq!(widths(&app), vec![3, 1, 2, 4]);
        // The first picture is the example again.
        assert_eq!(app.ai_image.source.as_ref().map(|s| s.width), Some(3));
    }

    #[test]
    fn the_first_picture_cannot_go_earlier_and_the_last_cannot_go_later() {
        let mut app = reference_app(3);
        assert!(!app.ai_move_reference_up(0));
        assert_eq!(widths(&app), vec![1, 2, 3]);
        assert!(!app.ai_move_reference_down(2));
        assert_eq!(widths(&app), vec![1, 2, 3]);
        assert_eq!(app.ai_image.source.as_ref().map(|s| s.width), Some(1));
    }

    #[test]
    fn two_reference_pictures_trade_their_places() {
        let mut app = reference_app(3);
        assert!(app.ai_swap_reference(0, 2));
        assert_eq!(widths(&app), vec![3, 2, 1]);
        assert_eq!(app.ai_image.source.as_ref().map(|s| s.width), Some(3));
    }

    #[test]
    fn an_empty_list_cannot_be_reordered() {
        let mut app = reference_app(0);
        assert!(!app.ai_move_reference(0, 0));
        assert!(!app.ai_move_reference_up(0));
        assert!(!app.ai_move_reference_down(0));
        assert!(app.ai_image.references.is_empty());
        assert!(app.ai_image.source.is_none());
    }

    #[test]
    fn mock_unsupported_job_fails_without_network() {
        let mut app = App::headless();
        app.settings.ai_enabled = true;
        app.settings.ai.mock = true;
        app.ai_image_send(App::mock_request(), Job::Models);
        assert_eq!(
            app.ai_image.status,
            ImageStatus::Failed(tr("aigen.mock_unsupported"))
        );
        assert!(app.ai_image.sent.is_empty(), "nothing was sent");
        // The same failure through the panel's own entry point.
        app.ai_image_fetch_models();
        assert_eq!(
            app.ai_image.status,
            ImageStatus::Failed(tr("aigen.mock_unsupported"))
        );
        assert!(app.ai_image.sent.is_empty(), "nothing was sent");
    }
}
