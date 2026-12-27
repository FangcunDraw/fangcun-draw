//! The options model of the export and print dialog (E95).
//!
//! The export and print dialog gathers the choices a user makes before a file
//! is produced: the output [`ExportFormat`], the [`PageRange`], the resolution,
//! the bleed, the [`ColourSpace`], whether bleed marks are drawn and whether the
//! artwork is flattened. This module is that model and nothing else: it never
//! touches the interface, never writes a file, never reads the clock, the
//! environment, the process, the network or a thread, so it compiles for wasm32
//! and can be tested without a running app. It does not change the existing
//! export code. The live dialogs reuse format metadata, the print resolution
//! recommendation and the adaptive layout while the writers keep their own
//! format-specific validation and page list semantics.
//!
//! What it offers:
//! - [`ExportFormat`]: `Pdf`, `Svg`, `Png`, `Tiff`, `Cdr`, each with a stable
//!   snake_case [`ExportFormat::id`] and a [`FormatCapabilities`] record that
//!   says whether the format keeps vector data, writes raster pixels, honours a
//!   bleed and applies a resolution.
//! - [`PageRange`]: `All`, `Current`, `Single` and `Range`, validated against
//!   the real page count.
//! - [`ColourSpace`]: `Rgb`, `Cmyk` and `Gray`, each with a stable snake_case
//!   [`ColourSpace::code`] and a channel count.
//! - [`ExportOptions`]: the raw choices a dialog holds, with [`Default`] and a
//!   per-format constructor. The bounds [`MIN_DPI`], [`MAX_DPI`],
//!   [`MAX_BLEED_MM`] and [`MAX_PAGES`] are the accepted limits.
//! - [`ExportOptions::validate`]: turns the raw choices into a
//!   [`ValidatedExport`] or refuses them with a typed [`ExportError`]. The
//!   validated value carries a bounded English summary, a bounded effective page
//!   list, a [`ValidatedExport::print_ready`] decision and bounded warnings.
//! - [`ExportError`]: the refusals, each with a unique stable snake_case
//!   [`ExportError::code`], an English [`Display`](std::fmt::Display) and
//!   [`std::error::Error`].
//!
//! The model never echoes unbounded input in its summary or warnings: every
//! text it builds passes through a character-boundary cut, so a strange number
//! can never grow the text without limit.

// The standalone validation API also covers formats outside File > Export.
#![allow(dead_code)]

/// Keep the summary and action buttons outside the scrolling options.
pub(crate) struct OutputLayout {
    pub stacked: bool,
    pub preview_width: f32,
    pub body_height: f32,
}

impl OutputLayout {
    pub(crate) fn new(width: f32, height: f32, printing: bool) -> Self {
        let (preview, options) = if printing { (300., 580.) } else { (248., 422.) };
        let stacked = width < preview + options + 12.;
        let footer = if width < 175. { 102. } else { 74. };
        Self {
            stacked,
            preview_width: if stacked { width.min(preview) } else { preview },
            body_height: (height - footer).max(1.),
        }
    }
}

/// The lowest resolution, in dots per inch, any format accepts. A value below
/// this is refused as out of bounds.
pub const MIN_DPI: u32 = 36;

/// The highest resolution, in dots per inch, any format accepts. A value above
/// this is refused as out of bounds.
pub const MAX_DPI: u32 = 2400;

/// The largest bleed, in millimetres, that may be asked for. A value above this
/// is refused as out of bounds.
pub const MAX_BLEED_MM: f32 = 20.0;

/// The largest page count a document may have to be exported. A document with
/// more pages is refused, and it also caps the number of effective pages a
/// validated export stores.
pub const MAX_PAGES: usize = 1000;

/// The resolution a print job should reach. Below this, a validated print is
/// flagged as not print ready and a warning is added.
pub const PRINT_MIN_DPI: u32 = 300;

/// The most characters a validated export summary keeps.
pub const MAX_SUMMARY_CHARS: usize = 240;

/// The most warnings a validated export keeps.
pub const MAX_WARNINGS: usize = 8;

/// The most characters a single warning keeps.
pub const MAX_WARNING_CHARS: usize = 160;

/// An output format the export dialog can produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExportFormat {
    /// Vector pages with embedded raster images, a common print format.
    Pdf,
    /// Scalable vector graphics, vector only.
    Svg,
    /// A raster image, lossless.
    Png,
    /// A raster image with options for print, lossless.
    Tiff,
    /// The native vector document format.
    Cdr,
}

impl ExportFormat {
    pub(crate) fn for_extension(ext: &str) -> Option<Self> {
        let id = if ext == "tif" { "tiff" } else { ext };
        Self::ALL.into_iter().find(|format| format.id() == id)
    }

    /// Every format, in the order the dialog lists them.
    pub const ALL: [ExportFormat; 5] = [
        ExportFormat::Pdf,
        ExportFormat::Svg,
        ExportFormat::Png,
        ExportFormat::Tiff,
        ExportFormat::Cdr,
    ];

    /// The format as a stable snake_case id, for the interface and for tests.
    pub fn id(self) -> &'static str {
        match self {
            ExportFormat::Pdf => "pdf",
            ExportFormat::Svg => "svg",
            ExportFormat::Png => "png",
            ExportFormat::Tiff => "tiff",
            ExportFormat::Cdr => "cdr",
        }
    }

    /// The format as a short English label for a list.
    pub fn label(self) -> &'static str {
        match self {
            ExportFormat::Pdf => "PDF",
            ExportFormat::Svg => "SVG",
            ExportFormat::Png => "PNG",
            ExportFormat::Tiff => "TIFF",
            ExportFormat::Cdr => "CDR",
        }
    }

    /// What the format can carry. See [`FormatCapabilities`].
    pub fn capabilities(self) -> FormatCapabilities {
        match self {
            ExportFormat::Pdf => FormatCapabilities {
                vector: true,
                raster: true,
                bleed: true,
                dpi: true,
            },
            ExportFormat::Svg => FormatCapabilities {
                vector: true,
                raster: false,
                bleed: false,
                dpi: false,
            },
            ExportFormat::Png => FormatCapabilities {
                vector: false,
                raster: true,
                bleed: false,
                dpi: true,
            },
            ExportFormat::Tiff => FormatCapabilities {
                vector: false,
                raster: true,
                bleed: true,
                dpi: true,
            },
            ExportFormat::Cdr => FormatCapabilities {
                vector: true,
                raster: true,
                bleed: true,
                dpi: true,
            },
        }
    }

    /// Whether the format applies a resolution.
    pub fn supports_dpi(self) -> bool {
        self.capabilities().dpi
    }

    /// Whether the format honours a bleed and bleed marks.
    pub fn supports_bleed(self) -> bool {
        self.capabilities().bleed
    }

    /// The default resolution for the format, if it applies one. A format that
    /// does not apply a resolution keeps the option value, which is then
    /// ignored in the summary.
    pub fn default_dpi(self) -> Option<u32> {
        if self.capabilities().dpi {
            Some(PRINT_MIN_DPI)
        } else {
            None
        }
    }

    /// The colour spaces the format can store, in the order the dialog lists
    /// them.
    pub fn supported_colour_spaces(self) -> &'static [ColourSpace] {
        match self {
            ExportFormat::Pdf => &[ColourSpace::Rgb, ColourSpace::Cmyk, ColourSpace::Gray],
            ExportFormat::Svg => &[ColourSpace::Rgb, ColourSpace::Gray],
            ExportFormat::Png => &[ColourSpace::Rgb, ColourSpace::Gray],
            ExportFormat::Tiff => &[ColourSpace::Rgb, ColourSpace::Cmyk, ColourSpace::Gray],
            ExportFormat::Cdr => &[ColourSpace::Rgb, ColourSpace::Cmyk, ColourSpace::Gray],
        }
    }

    /// Whether the format can store `colour_space`.
    pub fn supports_colour(self, colour_space: ColourSpace) -> bool {
        self.supported_colour_spaces().contains(&colour_space)
    }
}

/// What an [`ExportFormat`] can carry. Each flag is independent so the dialog
/// and the validation can ask one question at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatCapabilities {
    /// The format keeps geometry as vectors.
    pub vector: bool,
    /// The format writes raster pixels or can embed them.
    pub raster: bool,
    /// The format honours a bleed and bleed marks.
    pub bleed: bool,
    /// The format applies a resolution.
    pub dpi: bool,
}

/// The colour space of the produced artwork.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColourSpace {
    /// Red, green and blue, three channels.
    Rgb,
    /// Cyan, magenta, yellow and key, four channels.
    Cmyk,
    /// A single grey channel.
    Gray,
}

impl ColourSpace {
    /// The colour space as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            ColourSpace::Rgb => "rgb",
            ColourSpace::Cmyk => "cmyk",
            ColourSpace::Gray => "gray",
        }
    }

    /// The number of channels the colour space stores.
    pub fn channels(self) -> u8 {
        match self {
            ColourSpace::Rgb => 3,
            ColourSpace::Cmyk => 4,
            ColourSpace::Gray => 1,
        }
    }

    /// The colour space as a short uppercase label.
    pub fn label(self) -> &'static str {
        match self {
            ColourSpace::Rgb => "RGB",
            ColourSpace::Cmyk => "CMYK",
            ColourSpace::Gray => "Gray",
        }
    }
}

/// Which pages an export covers. Page numbers are one based; `Current` carries
/// the number of the page that was current in the dialog so the range can be
/// validated from the page count alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageRange {
    /// Every page of the document.
    All,
    /// The single page that was current, given as a one based number.
    Current(usize),
    /// One named page, given as a one based number.
    Single(usize),
    /// An inclusive one based span of pages.
    Range { start: usize, end: usize },
}

/// The raw choices of the export and print dialog. The dialog fills the fields;
/// [`ExportOptions::validate`] decides whether they may be used. Holding an
/// out of bounds value in the struct is harmless; validation refuses it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExportOptions {
    /// The output format.
    pub format: ExportFormat,
    /// The pages to export.
    pub range: PageRange,
    /// The resolution in dots per inch.
    pub dpi: u32,
    /// The bleed in millimetres, zero for no bleed.
    pub bleed_mm: f32,
    /// The colour space.
    pub colour_space: ColourSpace,
    /// Whether bleed marks are drawn around each page.
    pub include_bleed_marks: bool,
    /// Whether the artwork is flattened into one raster layer.
    pub flatten: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        ExportOptions {
            format: ExportFormat::Pdf,
            range: PageRange::All,
            dpi: PRINT_MIN_DPI,
            bleed_mm: 0.0,
            colour_space: ColourSpace::Rgb,
            include_bleed_marks: false,
            flatten: false,
        }
    }
}

impl ExportOptions {
    /// The default choices for `format`, everything else as [`Default`].
    pub fn for_format(format: ExportFormat) -> Self {
        ExportOptions {
            format,
            ..ExportOptions::default()
        }
    }

    /// Check the choices against `page_count` and, if they hold, return a
    /// [`ValidatedExport`]. The checks run in a fixed order so a refusal is
    /// deterministic:
    /// 1. no pages, or more pages than [`MAX_PAGES`];
    /// 2. the page range against the page count;
    /// 3. the resolution against [`MIN_DPI`] and [`MAX_DPI`];
    /// 4. the bleed against [`MAX_BLEED_MM`], finite and not negative;
    /// 5. the colour space against the format;
    /// 6. a positive bleed on a format without bleed support;
    /// 7. bleed marks on a format without bleed support;
    /// 8. flattening on a vector only format.
    pub fn validate(&self, page_count: usize) -> Result<ValidatedExport, ExportError> {
        if page_count == 0 {
            return Err(ExportError::NoPages);
        }
        if page_count > MAX_PAGES {
            return Err(ExportError::TooManyPages);
        }
        if !self.range_fits(page_count) {
            return Err(ExportError::RangeOutOfBounds);
        }
        if !(MIN_DPI..=MAX_DPI).contains(&self.dpi) {
            return Err(ExportError::DpiOutOfBounds);
        }
        if !self.bleed_is_in_bounds() {
            return Err(ExportError::BleedOutOfBounds);
        }
        let capabilities = self.format.capabilities();
        if !self.format.supports_colour(self.colour_space) {
            return Err(ExportError::ColourSpaceUnsupported);
        }
        if self.bleed_mm > 0.0 && !capabilities.bleed {
            return Err(ExportError::BleedUnsupported);
        }
        if self.include_bleed_marks && !capabilities.bleed {
            return Err(ExportError::BleedMarksUnsupported);
        }
        if self.flatten && !capabilities.raster {
            return Err(ExportError::FlattenUnsupported);
        }

        let pages = self.effective_pages(page_count);
        let warnings = self.collect_warnings();
        let summary = self.build_summary(page_count, pages.len());
        Ok(ValidatedExport {
            format: self.format,
            pages,
            dpi: self.dpi,
            bleed_mm: self.bleed_mm,
            colour_space: self.colour_space,
            include_bleed_marks: self.include_bleed_marks,
            flatten: self.flatten,
            summary,
            warnings,
        })
    }

    /// Whether the page range refers only to pages that exist.
    fn range_fits(&self, page_count: usize) -> bool {
        match self.range {
            PageRange::All => true,
            PageRange::Current(page) | PageRange::Single(page) => {
                page != 0 && page <= page_count
            }
            PageRange::Range { start, end } => {
                start != 0 && start <= end && end <= page_count
            }
        }
    }

    /// Whether the bleed is a finite value inside `0.0 ..= MAX_BLEED_MM`.
    fn bleed_is_in_bounds(&self) -> bool {
        self.bleed_mm.is_finite() && (0.0..=MAX_BLEED_MM).contains(&self.bleed_mm)
    }

    /// The one based page numbers the export covers. Called only after the
    /// range passed [`ExportOptions::range_fits`], so every number is valid and
    /// the list never exceeds [`MAX_PAGES`].
    fn effective_pages(&self, page_count: usize) -> Vec<usize> {
        match self.range {
            PageRange::All => (1..=page_count).collect(),
            PageRange::Current(page) => vec![page],
            PageRange::Single(page) => vec![page],
            PageRange::Range { start, end } => (start..=end).collect(),
        }
    }

    /// The bounded warnings for a set of choices that already passed the hard
    /// checks. Warnings never block the export; they only inform.
    fn collect_warnings(&self) -> Vec<String> {
        let capabilities = self.format.capabilities();
        let mut warnings: Vec<String> = Vec::new();
        if capabilities.dpi && self.dpi < PRINT_MIN_DPI {
            warnings.push(format!(
                "resolution {} dpi is below the print minimum of {} dpi",
                self.dpi, PRINT_MIN_DPI
            ));
        }
        if capabilities.bleed && self.bleed_mm == 0.0 {
            warnings.push("no bleed is configured for a print format".to_string());
        }
        if self.include_bleed_marks && self.bleed_mm == 0.0 {
            warnings.push("bleed marks are set without any bleed".to_string());
        }
        if capabilities.bleed && self.colour_space != ColourSpace::Cmyk {
            warnings.push("print formats usually use CMYK".to_string());
        }
        if !capabilities.bleed {
            warnings.push("this format does not support bleed or print marks".to_string());
        }
        for warning in warnings.iter_mut() {
            let bounded = bounded_text(warning.as_str(), MAX_WARNING_CHARS);
            *warning = bounded;
        }
        warnings.truncate(MAX_WARNINGS);
        warnings
    }

    /// The bounded English summary of the choices.
    fn build_summary(&self, page_count: usize, effective: usize) -> String {
        let capabilities = self.format.capabilities();
        let range_text = match self.range {
            PageRange::All => format!("all {} pages", page_count),
            PageRange::Current(page) => format!("current page {}", page),
            PageRange::Single(page) => format!("page {}", page),
            PageRange::Range { start, end } => format!("pages {}-{}", start, end),
        };
        let resolution_text = if capabilities.dpi {
            format!("{} dpi", self.dpi)
        } else {
            "resolution not applicable".to_string()
        };
        let bleed_text = if capabilities.bleed {
            format!("bleed {:.1} mm", self.bleed_mm)
        } else {
            "no bleed".to_string()
        };
        let flatten_text = if self.flatten {
            "flatten on"
        } else {
            "flatten off"
        };
        let summary = format!(
            "{}: {} ({} selected), {}, {}, {}, {}",
            self.format.id(),
            range_text,
            effective,
            resolution_text,
            self.colour_space.code(),
            bleed_text,
            flatten_text
        );
        bounded_text(&summary, MAX_SUMMARY_CHARS)
    }
}

/// The outcome of a successful [`ExportOptions::validate`]: the choices as they
/// will be used, with the effective page list, a bounded summary, bounded
/// warnings and the print ready decision.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedExport {
    format: ExportFormat,
    pages: Vec<usize>,
    dpi: u32,
    bleed_mm: f32,
    colour_space: ColourSpace,
    include_bleed_marks: bool,
    flatten: bool,
    summary: String,
    warnings: Vec<String>,
}

impl ValidatedExport {
    /// The output format.
    pub fn format(&self) -> ExportFormat {
        self.format
    }

    /// The one based page numbers the export covers, in ascending order. Its
    /// length never exceeds [`MAX_PAGES`].
    pub fn effective_pages(&self) -> &[usize] {
        &self.pages
    }

    /// The number of pages the export covers.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// The resolution in dots per inch.
    pub fn dpi(&self) -> u32 {
        self.dpi
    }

    /// The bleed in millimetres.
    pub fn bleed_mm(&self) -> f32 {
        self.bleed_mm
    }

    /// The colour space.
    pub fn colour_space(&self) -> ColourSpace {
        self.colour_space
    }

    /// Whether bleed marks are drawn.
    pub fn include_bleed_marks(&self) -> bool {
        self.include_bleed_marks
    }

    /// Whether the artwork is flattened.
    pub fn flatten(&self) -> bool {
        self.flatten
    }

    /// The bounded English summary of the choices.
    pub fn summary(&self) -> &str {
        &self.summary
    }

    /// The bounded warnings, in a fixed order.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Whether the choices are ready for print production: the format honours a
    /// bleed, a positive bleed is set, the colour space is CMYK and the
    /// resolution reaches [`PRINT_MIN_DPI`].
    pub fn print_ready(&self) -> bool {
        let capabilities = self.format.capabilities();
        capabilities.bleed
            && self.bleed_mm > 0.0
            && self.colour_space == ColourSpace::Cmyk
            && self.dpi >= PRINT_MIN_DPI
    }
}

/// The refusal of [`ExportOptions::validate`], each with a unique stable code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportError {
    /// The document has no pages.
    NoPages,
    /// The document has more pages than [`MAX_PAGES`].
    TooManyPages,
    /// The page range refers to a page that does not exist, or is reversed.
    RangeOutOfBounds,
    /// The resolution is outside [`MIN_DPI`] and [`MAX_DPI`].
    DpiOutOfBounds,
    /// The bleed is not finite, is negative or exceeds [`MAX_BLEED_MM`].
    BleedOutOfBounds,
    /// The colour space is not one the format can store.
    ColourSpaceUnsupported,
    /// A positive bleed was asked of a format that has no bleed support.
    BleedUnsupported,
    /// Bleed marks were asked of a format that has no bleed support.
    BleedMarksUnsupported,
    /// Flattening was asked of a vector only format.
    FlattenUnsupported,
}

impl ExportError {
    /// Every refusal, for the unique code test and for a dialog that lists the
    /// possible reasons.
    pub const ALL: [ExportError; 9] = [
        ExportError::NoPages,
        ExportError::TooManyPages,
        ExportError::RangeOutOfBounds,
        ExportError::DpiOutOfBounds,
        ExportError::BleedOutOfBounds,
        ExportError::ColourSpaceUnsupported,
        ExportError::BleedUnsupported,
        ExportError::BleedMarksUnsupported,
        ExportError::FlattenUnsupported,
    ];

    /// The refusal as a stable snake_case code.
    pub fn code(self) -> &'static str {
        match self {
            ExportError::NoPages => "no_pages",
            ExportError::TooManyPages => "too_many_pages",
            ExportError::RangeOutOfBounds => "range_out_of_bounds",
            ExportError::DpiOutOfBounds => "dpi_out_of_bounds",
            ExportError::BleedOutOfBounds => "bleed_out_of_bounds",
            ExportError::ColourSpaceUnsupported => "colour_space_unsupported",
            ExportError::BleedUnsupported => "bleed_unsupported",
            ExportError::BleedMarksUnsupported => "bleed_marks_unsupported",
            ExportError::FlattenUnsupported => "flatten_unsupported",
        }
    }
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            ExportError::NoPages => "the document has no pages",
            ExportError::TooManyPages => "the document has too many pages to export",
            ExportError::RangeOutOfBounds => "the page range is outside the document",
            ExportError::DpiOutOfBounds => "the resolution is out of bounds",
            ExportError::BleedOutOfBounds => "the bleed is out of bounds",
            ExportError::ColourSpaceUnsupported => "the colour space is not supported by the format",
            ExportError::BleedUnsupported => "the format does not support a bleed",
            ExportError::BleedMarksUnsupported => "the format does not support bleed marks",
            ExportError::FlattenUnsupported => "the format does not support flattening",
        };
        f.write_str(message)
    }
}

impl std::error::Error for ExportError {}

/// `text` cut to at most `max_chars` characters, at a character boundary so a
/// multibyte character is never split.
fn bounded_text(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    text.chars().take(max_chars).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Options with an explicit, fully written set of fields, so no field is
    /// ever left out.
    fn options(
        format: ExportFormat,
        range: PageRange,
        dpi: u32,
        bleed_mm: f32,
        colour_space: ColourSpace,
        include_bleed_marks: bool,
        flatten: bool,
    ) -> ExportOptions {
        ExportOptions {
            format,
            range,
            dpi,
            bleed_mm,
            colour_space,
            include_bleed_marks,
            flatten,
        }
    }

    #[test]
    fn defaults_are_valid_and_not_print_ready() {
        let defaults = ExportOptions::default();
        assert_eq!(defaults.format, ExportFormat::Pdf);
        assert_eq!(defaults.range, PageRange::All);
        assert_eq!(defaults.dpi, PRINT_MIN_DPI);
        assert_eq!(defaults.bleed_mm, 0.0);
        assert_eq!(defaults.colour_space, ColourSpace::Rgb);
        assert!(!defaults.include_bleed_marks);
        assert!(!defaults.flatten);

        let validated = match defaults.validate(3) {
            Ok(value) => value,
            Err(error) => panic!("defaults must validate: {error}"),
        };
        assert_eq!(validated.page_count(), 3);
        assert!(!validated.print_ready());
        assert!(!validated.summary().is_empty());
        assert!(!validated.effective_pages().is_empty());
    }

    #[test]
    fn for_format_keeps_defaults() {
        let chosen = ExportOptions::for_format(ExportFormat::Tiff);
        assert_eq!(chosen.format, ExportFormat::Tiff);
        assert_eq!(chosen.dpi, ExportOptions::default().dpi);
        assert_eq!(chosen.range, PageRange::All);
    }

    #[test]
    fn format_ids_labels_and_capabilities() {
        let ids: Vec<&str> = ExportFormat::ALL.iter().map(|format| format.id()).collect();
        assert_eq!(ids, vec!["pdf", "svg", "png", "tiff", "cdr"]);
        for format in ExportFormat::ALL {
            assert!(!format.label().is_empty());
        }

        let pdf = ExportFormat::Pdf.capabilities();
        assert!(pdf.vector && pdf.raster && pdf.bleed && pdf.dpi);

        let svg = ExportFormat::Svg.capabilities();
        assert!(svg.vector);
        assert!(!svg.raster && !svg.bleed && !svg.dpi);

        let png = ExportFormat::Png.capabilities();
        assert!(!png.vector && png.raster && !png.bleed && png.dpi);

        let tiff = ExportFormat::Tiff.capabilities();
        assert!(!tiff.vector && tiff.raster && tiff.bleed && tiff.dpi);

        let cdr = ExportFormat::Cdr.capabilities();
        assert!(cdr.vector && cdr.raster && cdr.bleed && cdr.dpi);

        assert_eq!(ExportFormat::Svg.default_dpi(), None);
        assert_eq!(ExportFormat::Png.default_dpi(), Some(PRINT_MIN_DPI));
    }

    #[test]
    fn range_all_selects_every_page() {
        let validated = match options(
            ExportFormat::Pdf,
            PageRange::All,
            300,
            0.0,
            ColourSpace::Rgb,
            false,
            false,
        )
        .validate(5)
        {
            Ok(value) => value,
            Err(error) => panic!("all pages must validate: {error}"),
        };
        assert_eq!(validated.effective_pages(), &[1, 2, 3, 4, 5]);
        assert_eq!(validated.page_count(), 5);
    }

    #[test]
    fn range_current_and_single() {
        let current = options(
            ExportFormat::Pdf,
            PageRange::Current(2),
            300,
            0.0,
            ColourSpace::Rgb,
            false,
            false,
        );
        let current_valid = match current.validate(5) {
            Ok(value) => value,
            Err(error) => panic!("current page must validate: {error}"),
        };
        assert_eq!(current_valid.effective_pages(), &[2]);

        let single = options(
            ExportFormat::Pdf,
            PageRange::Single(4),
            300,
            0.0,
            ColourSpace::Rgb,
            false,
            false,
        );
        let single_valid = match single.validate(5) {
            Ok(value) => value,
            Err(error) => panic!("single page must validate: {error}"),
        };
        assert_eq!(single_valid.effective_pages(), &[4]);
    }

    #[test]
    fn range_explicit_span() {
        let validated = match options(
            ExportFormat::Pdf,
            PageRange::Range { start: 2, end: 4 },
            300,
            0.0,
            ColourSpace::Rgb,
            false,
            false,
        )
        .validate(5)
        {
            Ok(value) => value,
            Err(error) => panic!("explicit range must validate: {error}"),
        };
        assert_eq!(validated.effective_pages(), &[2, 3, 4]);
        assert_eq!(validated.page_count(), 3);
    }

    #[test]
    fn range_out_of_bounds_is_refused() {
        let bad_ranges = [
            PageRange::Single(0),
            PageRange::Single(6),
            PageRange::Current(0),
            PageRange::Current(6),
            PageRange::Range { start: 0, end: 2 },
            PageRange::Range { start: 4, end: 2 },
            PageRange::Range { start: 1, end: 6 },
        ];
        for range in bad_ranges {
            let candidate = options(
                ExportFormat::Pdf,
                range,
                300,
                0.0,
                ColourSpace::Rgb,
                false,
                false,
            );
            assert_eq!(
                candidate.validate(5),
                Err(ExportError::RangeOutOfBounds),
                "range {range:?} must be refused"
            );
        }
    }

    #[test]
    fn dpi_bounds_are_enforced() {
        let below = options(
            ExportFormat::Png,
            PageRange::All,
            MIN_DPI - 1,
            0.0,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert_eq!(below.validate(1), Err(ExportError::DpiOutOfBounds));

        let above = options(
            ExportFormat::Png,
            PageRange::All,
            MAX_DPI + 1,
            0.0,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert_eq!(above.validate(1), Err(ExportError::DpiOutOfBounds));

        let at_min = options(
            ExportFormat::Png,
            PageRange::All,
            MIN_DPI,
            0.0,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert!(at_min.validate(1).is_ok());

        let at_max = options(
            ExportFormat::Png,
            PageRange::All,
            MAX_DPI,
            0.0,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert!(at_max.validate(1).is_ok());
    }

    #[test]
    fn dpi_is_ignored_in_summary_for_vector_formats() {
        let validated = match options(
            ExportFormat::Svg,
            PageRange::All,
            600,
            0.0,
            ColourSpace::Rgb,
            false,
            false,
        )
        .validate(2)
        {
            Ok(value) => value,
            Err(error) => panic!("svg must validate: {error}"),
        };
        assert_eq!(validated.dpi(), 600);
        assert!(validated.summary().contains("resolution not applicable"));
        assert!(!validated.summary().contains("600 dpi"));
    }

    #[test]
    fn bleed_bounds_are_enforced() {
        let negative = options(
            ExportFormat::Pdf,
            PageRange::All,
            300,
            -1.0,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert_eq!(negative.validate(1), Err(ExportError::BleedOutOfBounds));

        let too_large = options(
            ExportFormat::Pdf,
            PageRange::All,
            300,
            MAX_BLEED_MM + 0.5,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert_eq!(too_large.validate(1), Err(ExportError::BleedOutOfBounds));

        let not_a_number = options(
            ExportFormat::Pdf,
            PageRange::All,
            300,
            f32::NAN,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert_eq!(
            not_a_number.validate(1),
            Err(ExportError::BleedOutOfBounds)
        );

        let infinite = options(
            ExportFormat::Pdf,
            PageRange::All,
            300,
            f32::INFINITY,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert_eq!(infinite.validate(1), Err(ExportError::BleedOutOfBounds));

        let at_max = options(
            ExportFormat::Pdf,
            PageRange::All,
            300,
            MAX_BLEED_MM,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert!(at_max.validate(1).is_ok());
    }

    #[test]
    fn bleed_unsupported_on_formats_without_bleed() {
        let svg_bleed = options(
            ExportFormat::Svg,
            PageRange::All,
            300,
            3.0,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert_eq!(svg_bleed.validate(1), Err(ExportError::BleedUnsupported));

        let pdf_bleed = options(
            ExportFormat::Pdf,
            PageRange::All,
            300,
            3.0,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert!(pdf_bleed.validate(1).is_ok());
    }

    #[test]
    fn bleed_marks_unsupported_without_bleed() {
        let svg_marks = options(
            ExportFormat::Svg,
            PageRange::All,
            300,
            0.0,
            ColourSpace::Rgb,
            true,
            false,
        );
        assert_eq!(
            svg_marks.validate(1),
            Err(ExportError::BleedMarksUnsupported)
        );

        let png_marks = options(
            ExportFormat::Png,
            PageRange::All,
            300,
            0.0,
            ColourSpace::Rgb,
            true,
            false,
        );
        assert_eq!(
            png_marks.validate(1),
            Err(ExportError::BleedMarksUnsupported)
        );
    }

    #[test]
    fn colour_space_codes_and_channels() {
        assert_eq!(ColourSpace::Rgb.code(), "rgb");
        assert_eq!(ColourSpace::Cmyk.code(), "cmyk");
        assert_eq!(ColourSpace::Gray.code(), "gray");
        assert_eq!(ColourSpace::Rgb.channels(), 3);
        assert_eq!(ColourSpace::Cmyk.channels(), 4);
        assert_eq!(ColourSpace::Gray.channels(), 1);
    }

    #[test]
    fn colour_space_is_checked_against_the_format() {
        let png_cmyk = options(
            ExportFormat::Png,
            PageRange::All,
            300,
            0.0,
            ColourSpace::Cmyk,
            false,
            false,
        );
        assert_eq!(
            png_cmyk.validate(1),
            Err(ExportError::ColourSpaceUnsupported)
        );

        let svg_cmyk = options(
            ExportFormat::Svg,
            PageRange::All,
            300,
            0.0,
            ColourSpace::Cmyk,
            false,
            false,
        );
        assert_eq!(
            svg_cmyk.validate(1),
            Err(ExportError::ColourSpaceUnsupported)
        );

        let pdf_cmyk = options(
            ExportFormat::Pdf,
            PageRange::All,
            300,
            0.0,
            ColourSpace::Cmyk,
            false,
            false,
        );
        assert!(pdf_cmyk.validate(1).is_ok());
    }

    #[test]
    fn flatten_unsupported_on_vector_only_formats() {
        let svg_flatten = options(
            ExportFormat::Svg,
            PageRange::All,
            300,
            0.0,
            ColourSpace::Rgb,
            false,
            true,
        );
        assert_eq!(
            svg_flatten.validate(1),
            Err(ExportError::FlattenUnsupported)
        );

        let png_flatten = options(
            ExportFormat::Png,
            PageRange::All,
            300,
            0.0,
            ColourSpace::Rgb,
            false,
            true,
        );
        assert!(png_flatten.validate(1).is_ok());
    }

    #[test]
    fn summary_is_bounded_and_readable() {
        let validated = match options(
            ExportFormat::Pdf,
            PageRange::Range { start: 2, end: 4 },
            600,
            3.0,
            ColourSpace::Cmyk,
            true,
            false,
        )
        .validate(5)
        {
            Ok(value) => value,
            Err(error) => panic!("print options must validate: {error}"),
        };
        assert!(validated.summary().chars().count() <= MAX_SUMMARY_CHARS);
        assert!(validated.summary().contains("pdf"));
        assert!(validated.summary().contains("600 dpi"));
        assert!(validated.summary().contains("cmyk"));
        assert!(validated.summary().contains("3 selected"));
    }

    #[test]
    fn effective_pages_are_bounded_by_max_pages() {
        let validated = match options(
            ExportFormat::Pdf,
            PageRange::All,
            300,
            0.0,
            ColourSpace::Rgb,
            false,
            false,
        )
        .validate(MAX_PAGES)
        {
            Ok(value) => value,
            Err(error) => panic!("max pages must validate: {error}"),
        };
        assert_eq!(validated.page_count(), MAX_PAGES);
        assert!(validated.effective_pages().len() <= MAX_PAGES);
    }

    #[test]
    fn too_many_pages_are_refused() {
        let candidate = options(
            ExportFormat::Pdf,
            PageRange::All,
            300,
            0.0,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert_eq!(
            candidate.validate(MAX_PAGES + 1),
            Err(ExportError::TooManyPages)
        );
        assert_eq!(candidate.validate(0), Err(ExportError::NoPages));
    }

    #[test]
    fn print_ready_cases() {
        let ready = options(
            ExportFormat::Pdf,
            PageRange::All,
            300,
            3.0,
            ColourSpace::Cmyk,
            true,
            false,
        );
        let ready_valid = match ready.validate(1) {
            Ok(value) => value,
            Err(error) => panic!("print ready options must validate: {error}"),
        };
        assert!(ready_valid.print_ready());

        let no_bleed = options(
            ExportFormat::Pdf,
            PageRange::All,
            300,
            0.0,
            ColourSpace::Cmyk,
            false,
            false,
        );
        assert!(!matches!(no_bleed.validate(1), Ok(value) if value.print_ready()));

        let rgb = options(
            ExportFormat::Pdf,
            PageRange::All,
            300,
            3.0,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert!(!matches!(rgb.validate(1), Ok(value) if value.print_ready()));

        let low_dpi = options(
            ExportFormat::Pdf,
            PageRange::All,
            PRINT_MIN_DPI - 1,
            3.0,
            ColourSpace::Cmyk,
            false,
            false,
        );
        assert!(!matches!(low_dpi.validate(1), Ok(value) if value.print_ready()));

        let tiff_ready = options(
            ExportFormat::Tiff,
            PageRange::All,
            300,
            3.0,
            ColourSpace::Cmyk,
            false,
            false,
        );
        assert!(matches!(tiff_ready.validate(1), Ok(value) if value.print_ready()));
    }

    #[test]
    fn invalid_combinations_report_the_first_fault() {
        let no_pages = options(
            ExportFormat::Pdf,
            PageRange::All,
            300,
            0.0,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert_eq!(no_pages.validate(0), Err(ExportError::NoPages));

        let range_before_dpi = options(
            ExportFormat::Pdf,
            PageRange::Single(9),
            0,
            0.0,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert_eq!(
            range_before_dpi.validate(2),
            Err(ExportError::RangeOutOfBounds)
        );

        let dpi_before_bleed = options(
            ExportFormat::Pdf,
            PageRange::All,
            MAX_DPI + 10,
            -5.0,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert_eq!(dpi_before_bleed.validate(1), Err(ExportError::DpiOutOfBounds));
    }

    #[test]
    fn error_codes_are_unique_and_non_empty() {
        let mut codes: Vec<&str> = ExportError::ALL.iter().map(|error| error.code()).collect();
        for code in &codes {
            assert!(!code.is_empty(), "a code must not be empty");
        }
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), ExportError::ALL.len(), "codes are unique: {codes:?}");
    }

    #[test]
    fn error_display_and_trait_object() {
        for error in ExportError::ALL {
            assert!(!error.to_string().is_empty());
        }
        assert_eq!(ExportError::NoPages.to_string(), "the document has no pages");
        let boxed: Box<dyn std::error::Error> = Box::new(ExportError::DpiOutOfBounds);
        assert!(!boxed.to_string().is_empty());
    }

    #[test]
    fn extreme_input_never_panics() {
        let extreme = options(
            ExportFormat::Svg,
            PageRange::Range {
                start: usize::MAX,
                end: usize::MAX,
            },
            u32::MAX,
            f32::MAX,
            ColourSpace::Cmyk,
            true,
            true,
        );
        assert!(extreme.validate(usize::MAX).is_err());
        assert!(extreme.validate(0).is_err());
        assert!(extreme.validate(1).is_err());

        let current_extreme = options(
            ExportFormat::Png,
            PageRange::Current(usize::MAX),
            300,
            0.0,
            ColourSpace::Rgb,
            false,
            false,
        );
        assert!(current_extreme.validate(1).is_err());

        let all_zero_or_max = options(
            ExportFormat::Cdr,
            PageRange::All,
            MIN_DPI,
            MAX_BLEED_MM,
            ColourSpace::Cmyk,
            true,
            true,
        );
        assert!(all_zero_or_max.validate(MAX_PAGES).is_ok());
    }

    #[test]
    fn warnings_are_bounded_and_capped() {
        let validated = match options(
            ExportFormat::Pdf,
            PageRange::All,
            72,
            0.0,
            ColourSpace::Rgb,
            true,
            false,
        )
        .validate(1)
        {
            Ok(value) => value,
            Err(error) => panic!("low quality options must validate: {error}"),
        };
        assert!(validated.warnings().len() <= MAX_WARNINGS);
        for warning in validated.warnings() {
            assert!(warning.chars().count() <= MAX_WARNING_CHARS);
        }
        assert!(validated.warnings().iter().any(|line| line.contains("below")));
        assert!(validated.warnings().iter().any(|line| line.contains("CMYK")));
    }
}
