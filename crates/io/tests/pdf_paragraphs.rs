//! Paragraph text through a PDF and back (#2323): a text that flows from
//! a frame at the end of one page into a frame at the top of the next,
//! published to PDF, comes back as two paragraph frames marked as one
//! chain, each holding the words it held, laid out on the same lines.
//! A test binary of its own: it lays text out with the real text engine.
//!
//! #799 re-checks the page-boundary link for the original text (with
//! "a PDF") and the Beta text (with "a PDF file") at 95, 100 and 105 mm
//! wide first frames. For each it prints the room left on the last line
//! and the width of the next word that did not fit, the geometry the PDF
//! reader uses to tell a real continuation from two short paragraphs.

use tracedraw_core::{
    document::{text_outline::TextRequest, Layer, Page},
    Color, Document, Fill, ParagraphStyle, Point, Shape, ShapeKind, Size, TextAlign, TextSpan,
};
use tracedraw_io::pdf_import::{parse_with_options, ImportOptions};
use tracedraw_io::pdf_paragraphs::FLOW_KEY;

// The line that crosses the page boundary depends on the face metrics.
// Use a bundled face, so a missing system font cannot move that break.
const FONT: &str = "Selawik";
const REGULAR: &[u8] = include_bytes!("../../../apps/tracedraw/assets/fonts/Selawik-Regular.ttf");
const SIZE_PT: f64 = 11.0;

// The original main-line sample, with "a PDF", whose boundary is being
// re-verified here.
const TEXT: &str = "TraceDraw reads the lines of a PDF back into paragraph text, so that \
a word typed in the middle of a page pushes the words after it along the lines and on \
into the next frame, as it does in the drawing the file was published from. The lines \
of body text stand one under the other in the same font, size and spacing, lined up on \
the left; a line that ends short ends its paragraph. Every frame is laid out again before \
it replaces its lines, and only when its lines break where the file broke them.";

// The Beta branch sample, with "a PDF file".
const TEXT_WITH_FILE: &str = "TraceDraw reads the lines of a PDF file back into paragraph text, so that \
a word typed in the middle of a page pushes the words after it along the lines and on \
into the next frame, as it does in the drawing the file was published from. The lines \
of body text stand one under the other in the same font, size and spacing, lined up on \
the left; a line that ends short ends its paragraph. Every frame is laid out again before \
it replaces its lines, and only when its lines break where the file broke them.";

fn fonts() -> &'static tracedraw_text::FontSystem {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        assert!(tracedraw_text::add_font_data(REGULAR.to_vec()));
        tracedraw_text::install();
        assert!(tracedraw_text::fonts().has_family(FONT));
    });
    tracedraw_text::fonts()
}

fn frame(doc: &mut Document, text: &str, origin: Point, size: Size) -> Shape {
    let id = doc.ids_mut().shape();
    let mut s = Shape::new(
        id,
        ShapeKind::Text {
            spans: vec![TextSpan::new(text, FONT, SIZE_PT)],
            origin,
            frame: Some(size),
            align: TextAlign::Left,
            para: ParagraphStyle::default(),
            on_path: None,
        },
    );
    s.fill = Fill::Solid(Color::BLACK);
    s.stroke = None;
    s
}

fn text_of(s: &Shape) -> String {
    match &s.kind {
        ShapeKind::Text { spans, .. } => spans.iter().map(|s| s.text.as_str()).collect(),
        _ => String::new(),
    }
}

fn flow_of(s: &Shape) -> Option<String> {
    s.data
        .iter()
        .find(|(k, _)| k == FLOW_KEY)
        .map(|(_, v)| v.clone())
}

#[test]
fn text_flowing_over_a_page_comes_back_as_linked_frames() {
    // The last line must be full for the PDF reader to detect a
    // continuation. Exercise both samples at three first-frame widths.
    for (label, text) in [
        ("original a PDF", TEXT),
        ("modified a PDF file", TEXT_WITH_FILE),
    ] {
        for width in [95.0, 100.0, 105.0] {
            check_linked_frames(label, text, width);
        }
    }
}

fn check_linked_frames(label: &str, text: &str, width: f64) {
    let fonts = fonts();
    let page = Size::new(150.0, 120.0);
    let size_a = Size::new(width, 22.0);
    let spans = [TextSpan::new(text, FONT, SIZE_PT)];
    let para = ParagraphStyle::default();
    let layout = fonts.layout(&TextRequest {
        spans: &spans,
        frame: Some(size_a),
        align: TextAlign::Left,
        para: &para,
        on_path: None,
    });
    let fitted = layout.fitted_chars;
    let total = text.chars().count();
    assert!(fitted > 0 && fitted < total, "[{label}] {width}: {fitted} of {total}");

    // The last line that fits the 22 mm high first frame: its next line
    // is the first that overflows, so it starts at `fitted`.
    let last = layout
        .lines
        .iter()
        .find(|l| l.start_char < fitted && l.end_char == fitted)
        .unwrap_or_else(|| panic!("[{label}] {width}: no line ends at char {fitted}"));

    // The room left on that line. The frame is one column with no indent
    // (ParagraphStyle::default), so its content is exactly `width` wide.
    // A wrapped line keeps the space before the next word in `trailing`,
    // out of `edges`, so the line's advance ends at its last glyph. These
    // are the layout numbers before the file is published; the reader sees
    // the rounded PDF copy, so they are the geometry the rule is built on,
    // not a bit-exact prediction of the file.
    let used =
        last.edges.last().copied().unwrap_or(0.0) - last.edges.first().copied().unwrap_or(0.0);
    let remaining = width - used;

    // The next word that did not fit, and the space that would have stood
    // before it: together they are what the line would have needed.
    let tail: String = text.chars().skip(fitted).collect();
    let next_word: String = tail.chars().take_while(|c| !c.is_whitespace()).collect();
    let word_width = fonts.measure(
        &TextSpan::new(next_word.as_str(), FONT, SIZE_PT),
        next_word.as_str(),
    );
    let space_width = fonts.measure(&TextSpan::new(" ", FONT, SIZE_PT), " ");
    let needed = space_width + word_width;
    // The reader (`pdf_paragraphs::links_between`) links a frame whose
    // last line leaves no more room than the next word needs; it sizes
    // that need as (0.65 letters + 0.35) em, which includes the space and
    // errs wide, so a last line that is full by the measured geometry
    // below always links too. When the room is under the measured need
    // the next word could not have fitted, so a link is required.
    let line_is_full = remaining < needed;
    println!(
        "[{label}] {width} mm: room on last line {remaining:.3} mm, next word \
         {next_word:?} {word_width:.3} mm, space {space_width:.3} mm, need {needed:.3} mm, \
         full {line_is_full}"
    );

    let head: String = text.chars().take(fitted).collect();
    let mut doc = Document::new("t", page);
    let a = frame(&mut doc, &head, Point::new(20.0, 10.0), size_a);
    let b = frame(
        &mut doc,
        &tail,
        Point::new(20.0, 40.0),
        Size::new(width, 70.0),
    );
    let layer = doc.pages[0].layers[0].id;
    doc.layer_mut(layer).expect("layer").shapes.push(a);
    let pid = doc.ids_mut().page();
    let lid = doc.ids_mut().layer();
    let mut l2 = Layer::new(lid, "Layer 1");
    l2.shapes.push(b);
    doc.pages.push(Page {
        id: pid,
        name: "Page 2".into(),
        size: page,
        layers: vec![l2],
        guides: Vec::new(),
        background: None,
    });
    let bytes = tracedraw_io::pdf::document_to_pdf(&doc);

    let options = ImportOptions {
        text_as_paragraphs: true,
        ..ImportOptions::default()
    };
    let mut ids = tracedraw_core::id::IdSource::default();
    let imp = parse_with_options(&bytes, &mut ids, "", options).expect("reads");
    assert_eq!(imp.pages.len(), 2);
    let texts = |p: usize| -> Vec<&Shape> {
        imp.pages[p]
            .shapes
            .iter()
            .filter(|s| matches!(s.kind, ShapeKind::Text { .. }))
            .collect()
    };
    let (p1, p2) = (texts(0), texts(1));
    assert_eq!(
        p1.len(),
        1,
        "[{label}] {width}: {:?}",
        p1.iter().map(|s| text_of(s)).collect::<Vec<_>>()
    );
    assert_eq!(
        p2.len(),
        1,
        "[{label}] {width}: {:?}",
        p2.iter().map(|s| text_of(s)).collect::<Vec<_>>()
    );
    let (fa, fb) = (p1[0], p2[0]);
    assert!(matches!(fa.kind, ShapeKind::Text { frame: Some(_), .. }));
    assert!(matches!(fb.kind, ShapeKind::Text { frame: Some(_), .. }));
    // The words each frame held stay intact whatever the link does.
    assert_eq!(text_of(fa).trim_end(), head.trim_end(), "[{label}] {width}");
    assert_eq!(text_of(fb), tail, "[{label}] {width}");

    if line_is_full {
        // A full last line must come back as one chain: the space that
        // joined the frames, the two places, and the first frame's
        // left-top corner where the published one stood.
        assert!(
            text_of(fa).ends_with(' '),
            "[{label}] {width}: room {remaining:.3} mm, need {needed:.3} mm, {:?}",
            text_of(fa)
        );
        assert_eq!(
            flow_of(fa).as_deref(),
            Some("0:0"),
            "[{label}] {width}: room {remaining:.3} mm, need {needed:.3} mm"
        );
        assert_eq!(
            flow_of(fb).as_deref(),
            Some("0:1"),
            "[{label}] {width}: room {remaining:.3} mm, need {needed:.3} mm"
        );

        // Flowed as one chain, the first frame keeps the same words.
        let ShapeKind::Text {
            frame: Some(fsize),
            align,
            para,
            ..
        } = &fa.kind
        else {
            unreachable!()
        };
        let mut all = match &fa.kind {
            ShapeKind::Text { spans, .. } => spans.clone(),
            _ => unreachable!(),
        };
        if let ShapeKind::Text { spans, .. } = &fb.kind {
            all.extend(spans.iter().cloned());
        }
        let again = fonts.layout(&TextRequest {
            spans: &all,
            frame: Some(*fsize),
            align: *align,
            para,
            on_path: None,
        });
        assert_eq!(
            again.fitted_chars,
            text_of(fa).chars().count(),
            "[{label}] {width}"
        );

        // The frame's top left stands where the published one's stood.
        let corner = fa.transform * Point::new(0.0, fsize.height);
        assert!((corner.x - 20.0).abs() < 0.5, "[{label}] {width}: {corner:?}");
        assert!((corner.y - 32.0).abs() < 0.5, "[{label}] {width}: {corner:?}");
    }
    // When `line_is_full` is false the room on the last line covers what
    // the next word needs, so the line is short and the measured geometry
    // does not make the two frames one paragraph. A link is not asserted
    // then: the reader may still join a borderline case with its wider
    // estimate, so what this run settles is only the room and the word
    // width printed above, not the link. The anti-false-link control below
    // covers the must-not direction.
}

/// Two short paragraphs, one per page, that end well before their frames
/// are full: the reader must not chain them. Without this control the
/// positive case above could pass just because any two frames link.
#[test]
fn two_short_paragraphs_on_separate_pages_do_not_link() {
    // The bundled face and the text engine are shared with the positive
    // test; make sure both are in place whichever test runs first.
    let _ = fonts();
    // Each wraps to one or two lines and ends short of the 100 mm width,
    // so no last line is full and the pages must stay apart.
    let first = "A short first paragraph, quite plain, that ends before it fills the line.";
    let second = "A short second paragraph, also plain, that ends before it fills its line.";
    let page = Size::new(150.0, 120.0);
    let mut doc = Document::new("t", page);
    let a = frame(
        &mut doc,
        first,
        Point::new(20.0, 10.0),
        Size::new(100.0, 22.0),
    );
    let b = frame(
        &mut doc,
        second,
        Point::new(20.0, 40.0),
        Size::new(100.0, 70.0),
    );
    let layer = doc.pages[0].layers[0].id;
    doc.layer_mut(layer).expect("layer").shapes.push(a);
    let pid = doc.ids_mut().page();
    let lid = doc.ids_mut().layer();
    let mut l2 = Layer::new(lid, "Layer 1");
    l2.shapes.push(b);
    doc.pages.push(Page {
        id: pid,
        name: "Page 2".into(),
        size: page,
        layers: vec![l2],
        guides: Vec::new(),
        background: None,
    });
    let bytes = tracedraw_io::pdf::document_to_pdf(&doc);

    let options = ImportOptions {
        text_as_paragraphs: true,
        ..ImportOptions::default()
    };
    let mut ids = tracedraw_core::id::IdSource::default();
    let imp = parse_with_options(&bytes, &mut ids, "", options).expect("reads");
    assert_eq!(imp.pages.len(), 2);
    for p in 0..2 {
        let ts: Vec<&Shape> = imp.pages[p]
            .shapes
            .iter()
            .filter(|s| matches!(s.kind, ShapeKind::Text { .. }))
            .collect();
        assert_eq!(
            ts.len(),
            1,
            "page {}: {:?}",
            p + 1,
            ts.iter().map(|s| text_of(s)).collect::<Vec<_>>()
        );
        // Neither page's text carries a flow key: the two are not one chain.
        assert_eq!(
            flow_of(ts[0]),
            None,
            "page {} must not be chained: {:?}",
            p + 1,
            text_of(ts[0])
        );
    }
}
