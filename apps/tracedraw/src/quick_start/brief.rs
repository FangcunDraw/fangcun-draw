use super::{OrderDraft, ProductKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Table,
    Manual,
    Image,
}

#[derive(Default)]
pub(crate) struct Brief {
    pub sizes: Vec<(u32, u32)>,
    pub kinds: Vec<ProductKind>,
    pub quantities: Vec<u32>,
    pub sources: Vec<Source>,
}

fn insert<T: PartialEq>(values: &mut Vec<T>, value: T) {
    if !values.contains(&value) {
        values.push(value);
    }
}

fn number(text: &str) -> Option<(u32, &str)> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (digits, rest) = text.split_at(end);
    let value = digits.parse::<u32>().ok()?;
    (value > 0).then_some((value, rest.trim_start()))
}

fn dimension(text: &str) -> Option<(u32, &str)> {
    let (n, rest) = number(text)?;
    let rest = rest
        .strip_prefix("mm")
        .or_else(|| rest.strip_prefix("毫米"))
        .unwrap_or(rest);
    (n <= 100_000).then_some((n, rest.trim_start()))
}

fn size(text: &str) -> Option<((u32, u32), &str)> {
    let (width, rest) = dimension(text)?;
    let (height, rest) = dimension(rest.strip_prefix(['x', '×', '*', '乘'])?.trim_start())?;
    if rest.starts_with(['.', '厘', '米', '英', '寸'])
        || rest.starts_with(|c: char| c.is_ascii_alphabetic())
    {
        return None;
    }
    Some(((width, height), rest))
}

fn after_count(text: &str) -> Option<&str> {
    let (n, unit) = number(text)?;
    if n > 1_000_000 {
        return None;
    }
    unit.strip_prefix(['张', '份', '枚', '件']).map(str::trim_start)
}

fn size_only(text: &str) -> bool {
    size(text).is_some_and(|(_, rest)| rest.is_empty())
}

/// Only recognise an A4 poster as the finished product. A model number
/// or the sheet used to print several items is not their trim size.
fn a4_poster(text: &str, digits: &str) -> Option<Vec<(u32, u32)>> {
    // Keep any preceding digits in the same clause, including model codes.
    let before = text
        .get(..text.len().checked_sub(digits.len())?)?
        .strip_suffix('a')?;
    let boundary = ['，', ',', '。', '；', ';', '\n', '、', '或'];
    let head = before.rsplit(boundary).next()?;
    let sentence = digits
        .strip_prefix('4')?
        .split(['。', '；', ';', '\n'])
        .next()?;
    let mut parts = sentence.split(['，', ',', '、', '或']);
    let tail = parts.next()?.trim().trim_end_matches(['）', ')']);
    // A measurement and a count can follow the poster in either order.
    let tail = if let Some(at) = tail.find(|c: char| c.is_ascii_digit()) {
        let (words, values) = tail.split_at(at);
        if let Some((_, rest)) = size(values) {
            if !rest.is_empty() && after_count(rest) != Some("") {
                return None;
            }
        } else {
            let rest = after_count(values)?;
            if !rest.is_empty() && !size_only(rest) {
                return None;
            }
        }
        words
    } else {
        tail
    };
    let separator = |c: char| c.is_whitespace() || matches!(c, '（' | '(' | '）' | ')');
    let phrase = head
        .split_whitespace()
        .chain(["a4"])
        .chain(tail.split(separator))
        .collect::<String>();
    let product = phrase
        .strip_prefix("制作")
        .or_else(|| phrase.strip_prefix('做'))
        .unwrap_or(&phrase);
    let product = if let Some((_, tail)) = number(product) {
        tail.strip_prefix(['张', '份', '枚', '件'])?
    } else {
        product.strip_prefix("一张").unwrap_or(product)
    };
    const PORTRAIT: (u32, u32) = (210, 297);
    const LANDSCAPE: (u32, u32) = (297, 210);
    let mut sizes = Vec::new();
    match product {
        "a4海报" | "海报a4" => {}
        "竖版a4海报" | "a4竖版海报" | "海报竖版a4" | "a4海报竖版" | "海报a4竖版" => {
            sizes.push(PORTRAIT)
        }
        "横版a4海报" | "a4横版海报" | "海报横版a4" | "a4海报横版" | "海报a4横版" => {
            sizes.push(LANDSCAPE)
        }
        _ => return None,
    }
    // Keep both choices for clarification. Stop at the first unrelated phrase.
    for part in parts.map(str::trim) {
        if part.contains("拼版") || part.contains("打印到") {
            return None;
        }
        // An orientation can sit on either side of a single count.
        let direction = if let Some(at) = part.find(|c: char| c.is_ascii_digit()) {
            let (words, count) = part.split_at(at);
            match (words.trim_end(), after_count(count)) {
                ("", Some("")) => continue,
                ("", Some(suffix)) => suffix,
                (prefix, Some("")) => prefix,
                _ => break,
            }
        } else {
            part
        };
        match direction {
            "横版" => insert(&mut sizes, LANDSCAPE),
            "竖版" => insert(&mut sizes, PORTRAIT),
            _ => break,
        }
    }
    if sizes.is_empty() && product == "a4海报" {
        sizes.push(PORTRAIT);
    }
    Some(sizes)
}

impl Brief {
    pub fn parse(note: &str) -> Self {
        let mut result = Self::default();
        let text = note.to_ascii_lowercase();
        for (word, kind) in [
            ("名片", ProductKind::Card),
            ("海报", ProductKind::Poster),
            ("标签", ProductKind::Label),
            ("贴纸", ProductKind::Label),
        ] {
            if text.contains(word) {
                insert(&mut result.kinds, kind);
            }
        }
        for (word, source) in [
            ("表格", Source::Table),
            ("csv", Source::Table),
            ("excel", Source::Table),
            ("手动", Source::Manual),
            ("手填", Source::Manual),
            ("图片", Source::Image),
            ("照片", Source::Image),
        ] {
            if text.contains(word) {
                insert(&mut result.sources, source);
            }
        }
        let mut rest = text.as_str();
        while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
            let (prefix, digits) = rest.split_at(start);
            rest = digits.trim_start_matches(|c: char| c.is_ascii_digit());
            if prefix.ends_with('a') && digits.starts_with('4') && digits.len() == rest.len() + 1 {
                // Only treat A as an option label for two explicit, like-for-like choices.
                let options = prefix.trim() == "方案a"
                    && digits.split_once('或').is_some_and(|(a, b)| {
                        let b = b.trim_start();
                        (size_only(a) && size_only(b))
                            || (after_count(a) == Some("") && after_count(b) == Some(""))
                    });
                if !options {
                    if let Some(pairs) = a4_poster(&text, digits) {
                        for pair in pairs {
                            insert(&mut result.sizes, pair);
                        }
                    }
                    // The 4 in A4 is neither a quantity nor a numeric width.
                    continue;
                }
            }
            if prefix.ends_with(['-', '.', '−']) {
                continue;
            }
            if let Some((pair, tail)) = size(digits) {
                insert(&mut result.sizes, pair);
                rest = tail;
            } else if let Some((n, tail)) = number(digits) {
                if n <= 1_000_000 && tail.starts_with(['张', '份', '枚', '件']) {
                    insert(&mut result.quantities, n);
                }
            }
        }
        result
    }

    pub fn empty(&self) -> bool {
        self.sizes.is_empty()
            && self.kinds.is_empty()
            && self.quantities.is_empty()
            && self.sources.is_empty()
    }

    pub fn conflicts(&self) -> bool {
        self.sizes.len() > 1
            || self.kinds.len() > 1
            || self.quantities.len() > 1
            || self.sources.len() > 1
    }

    pub fn apply(&self, draft: &mut OrderDraft) -> bool {
        if self.empty() || self.conflicts() {
            return false;
        }
        if let Some(&pair) = self.sizes.first() {
            (draft.width_mm, draft.height_mm) = pair;
        }
        if let Some(&kind) = self.kinds.first() {
            draft.kind = kind;
        }
        if let Some(&quantity) = self.quantities.first() {
            draft.quantity = quantity;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_card_without_saving_note_or_source() {
        let brief = Brief::parse(r"90×54 mm 名片 200 张，数据来自表格 C:\sample\mock.csv");
        assert_eq!(brief.sources, [Source::Table]);
        let mut draft = OrderDraft::default();
        assert!(brief.apply(&mut draft));
        assert_eq!(draft.kind, ProductKind::Card);
        assert_eq!(
            (draft.width_mm, draft.height_mm, draft.quantity),
            (90, 54, 200)
        );
        assert_eq!(
            serde_json::to_value(draft).expect("draft"),
            serde_json::json!({"version":1,"kind":"card","width_mm":90,"height_mm":54,"quantity":200})
        );
    }

    #[test]
    fn choices_must_be_resolved_before_any_field_changes() {
        let mut brief = Brief::parse("海报 90x54 或 100 × 60毫米，名片 20份或30张，来自图片或表格");
        let mut draft = OrderDraft::default();
        assert_eq!(brief.sizes, [(90, 54), (100, 60)]);
        assert!(!brief.apply(&mut draft));
        brief.sizes.retain(|&s| s == (100, 60));
        assert!(!brief.apply(&mut draft));
        brief.kinds.truncate(1);
        assert!(!brief.apply(&mut draft));
        brief.quantities.truncate(1);
        assert!(!brief.apply(&mut draft));
        assert_eq!(draft, OrderDraft::default());
        brief.sources.truncate(1);
        assert!(brief.apply(&mut draft));
        assert_eq!((draft.width_mm, draft.height_mm), (100, 60));
    }

    #[test]
    fn equivalent_mentions_preserve_unspecified_fields() {
        let brief = Brief::parse("标签贴纸 30 mm X 40 mm，30*40，手动填写");
        let mut draft = OrderDraft {
            quantity: 50,
            ..Default::default()
        };
        assert!(brief.apply(&mut draft));
        assert_eq!(draft.quantity, 50);
        assert_eq!(draft.kind, ProductKind::Label);
        assert_eq!(brief.sources, [Source::Manual]);
        assert_eq!(brief.sizes, [(30, 40)]);
    }

    #[test]
    fn a4_poster_fills_the_trim_without_inventing_a_quantity() {
        let mut draft = OrderDraft {
            quantity: 12,
            ..Default::default()
        };
        let brief = Brief::parse("周末花市，竖版 A4 海报");
        assert!(brief.apply(&mut draft));
        assert_eq!(
            (draft.width_mm, draft.height_mm, draft.quantity),
            (210, 297, 12)
        );
        let brief = Brief::parse("做 30 张 a4 横版海报");
        assert_eq!(brief.sizes, [(297, 210)]);
        assert!(brief.apply(&mut draft));
        assert_eq!(
            (draft.width_mm, draft.height_mm, draft.quantity),
            (297, 210, 30)
        );
        let brief = Brief::parse("制作一张竖版A4海报，印 20 份");
        assert_eq!(brief.sizes, [(210, 297)]);
        assert_eq!(brief.quantities, [20]);
        let brief = Brief::parse("A4 海报（210 × 297 毫米）");
        assert_eq!(brief.sizes, [(210, 297)]);
    }

    #[test]
    fn a4_poster_orientation_can_follow_the_product() {
        for note in [
            "A4海报（横版）",
            "A4海报（横版 297×210mm）",
            "A4 海报，横版",
            "A4 海报(横版) 30张",
        ] {
            assert_eq!(Brief::parse(note).sizes, [(297, 210)], "{note}");
        }
        let brief = Brief::parse("海报 A4 横版，30张");
        assert_eq!(brief.sizes, [(297, 210)]);
        assert_eq!(brief.quantities, [30]);
    }

    #[test]
    fn a4_orientation_can_follow_a_count_but_not_another_product() {
        for note in [
            "A4海报，30张，横版",
            "A4海报，横版30张",
            "A4海报，横版 30 张",
            "A4海报，30张横版",
            "A4海报，30 张 横版",
        ] {
            let brief = Brief::parse(note);
            let mut draft = OrderDraft::default();
            assert!(brief.apply(&mut draft), "{note}");
            assert_eq!(
                (draft.width_mm, draft.height_mm, draft.quantity),
                (297, 210, 30),
                "{note}"
            );
        }
        for note in [
            "A4海报，30张，名片，横版",
            "A4海报，30张。横版，名片",
            "A4海报，横版30张名片",
            "A4海报，横版型号30张",
        ] {
            assert_eq!(Brief::parse(note).sizes, [(210, 297)], "{note}");
        }
    }

    #[test]
    fn a4_orientation_choices_leave_the_draft_untouched() {
        for note in [
            "A4海报，横版或竖版",
            "A4横版海报或竖版",
            "A4海报，30张，横版或竖版",
            "A4横版海报或竖版30张",
            "A4横版海报或竖版 30 张",
        ] {
            let brief = Brief::parse(note);
            assert_eq!(brief.sizes, [(297, 210), (210, 297)], "{note}");
            let mut draft = OrderDraft::default();
            assert!(!brief.apply(&mut draft));
            assert_eq!(draft, OrderDraft::default());
        }
    }

    #[test]
    fn inline_measurement_and_count_keep_the_poster_orientation_in_both_orders() {
        for note in [
            "横版 A4 海报 210×297 mm 30张",
            "横版 A4 海报 30张 210×297 mm",
        ] {
            let brief = Brief::parse(note);
            assert_eq!(brief.sizes, [(297, 210), (210, 297)], "{note}");
            assert_eq!(brief.quantities, [30]);
            let mut draft = OrderDraft::default();
            assert!(!brief.apply(&mut draft));
            assert_eq!(draft, OrderDraft::default());
        }
        let brief = Brief::parse("横版 A4 海报 30张 297×210 mm");
        assert_eq!(brief.sizes, [(297, 210)]);
        assert_eq!(brief.quantities, [30]);
        assert!(!brief.conflicts());
    }

    #[test]
    fn four_after_an_explicit_option_label_can_be_a_width_or_count() {
        let sizes = Brief::parse("方案A4×6 mm 或 5×7 mm");
        assert_eq!(sizes.sizes, [(4, 6), (5, 7)]);
        assert!(sizes.conflicts());
        let copies = Brief::parse("方案A4张或30张");
        assert_eq!(copies.quantities, [4, 30]);
        assert!(copies.conflicts());
        assert!(Brief::parse("方案A4张").quantities.is_empty());
        assert_eq!(Brief::parse("型号A4张或30张").quantities, [30]);
    }

    #[test]
    fn numbers_after_an_option_letter_still_require_clarification() {
        let sizes = Brief::parse("方案A420×594 mm 或 210×297 mm");
        assert_eq!(sizes.sizes, [(420, 594), (210, 297)]);
        assert!(sizes.conflicts());
        let copies = Brief::parse("方案A40张或30张");
        assert_eq!(copies.quantities, [40, 30]);
        assert!(copies.conflicts());
    }

    #[test]
    fn conflicting_poster_sizes_need_a_choice_before_updating_the_draft() {
        for note in ["横版 A4 海报或竖版 A4 海报", "横版 A4 海报，210×297 mm"] {
            let brief = Brief::parse(note);
            assert_eq!(brief.sizes, [(297, 210), (210, 297)]);
            let mut draft = OrderDraft::default();
            assert!(!brief.apply(&mut draft));
            assert_eq!(draft, OrderDraft::default());
        }
    }

    #[test]
    fn a4_models_and_output_sheets_are_not_order_dimensions_or_counts() {
        for note in [
            "型号 A4 海报",
            "XA4 海报",
            "X2A4 海报",
            "A40 海报",
            "海报 A4S",
            "A4张",
            "A4 海报拼版",
            "A4海报2拼版",
            "A4海报，2拼版",
            "海报打印到 A4",
            "打印到竖版 A4 海报纸",
        ] {
            let brief = Brief::parse(note);
            assert!(brief.sizes.is_empty() && brief.quantities.is_empty(), "{note}");
        }
        let brief = Brief::parse("30 张 90×54 mm 名片，拼到 A4");
        assert_eq!(brief.sizes, [(90, 54)]);
        assert_eq!(brief.quantities, [30]);
    }

    #[test]
    fn rejects_invalid_and_unsupported_numbers() {
        let brief =
            Brief::parse("0×20 10×0 100001×1 9×5cm 9.5×6 -3份 0张 1000001份 99999999999999999张");
        assert!(brief.empty());
    }
}
