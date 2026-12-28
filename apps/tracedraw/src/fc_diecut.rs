//! Die lines as geometry only: the rounded frame a die line draws round a
//! selection's boxes, with the bleed outside them.

use tracedraw_core::geometry::{BezPath, Rect, RoundedRect, Shape as _};

/// The farthest a die line may reach outside its object, mm.
pub(crate) const MAX_BLEED: f64 = 20.0;
/// The widest corner a die line may turn, mm.
pub(crate) const MAX_RADIUS: f64 = 500.0;

/// The die line round `boxes` grown by `bleed` on every side, its corners
/// turned with `radius`: one frame round all the boxes together. The
/// radius never exceeds half the shorter side (a full round there), and
/// the bleed and the radius are kept to their limits. A bleed that is not
/// a finite non-negative number, or no finite box, gives None.
pub(crate) fn frame(boxes: &[Rect], bleed: f64, radius: f64) -> Option<BezPath> {
    if bleed < 0.0 {
        return None;
    }
    offset_frame(boxes, bleed, radius)
}

/// Negative offsets inset the unified frame. Reject collapsed contours.
pub(crate) fn offset_frame(boxes: &[Rect], bleed: f64, radius: f64) -> Option<BezPath> {
    if !bleed.is_finite() {
        return None;
    }
    let mut all: Option<Rect> = None;
    for b in boxes {
        if !b.is_finite() {
            continue;
        }
        all = Some(match all {
            Some(a) => a.union(*b),
            None => *b,
        });
    }
    let b = all?;
    if bleed < 0.0 && -2.0 * bleed >= b.width().min(b.height()) {
        return None;
    }
    let bleed = bleed.min(MAX_BLEED);
    let radius = if radius.is_finite() {
        radius.max(0.0).min(MAX_RADIUS)
    } else {
        0.0
    };
    let outer = Rect::new(b.x0 - bleed, b.y0 - bleed, b.x1 + bleed, b.y1 + bleed);
    let radius = radius.min(outer.width().min(outer.height()) / 2.0);
    Some(RoundedRect::from_rect(outer, radius).to_path(0.01))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracedraw_core::geometry::PathEl;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn the_frame_grows_the_box_and_turns_its_corners() {
        let path = frame(&[Rect::new(0.0, 0.0, 100.0, 50.0)], 2.0, 5.0).unwrap();
        let b = path.bounding_box();
        assert!(
            close(b.x0, -2.0) && close(b.y0, -2.0) && close(b.x1, 102.0) && close(b.y1, 52.0),
            "{b:?}"
        );
        // A rounded corner is made of curves; a sharp one of lines only.
        assert!(path
            .elements()
            .iter()
            .any(|e| matches!(e, PathEl::CurveTo(..))));
    }

    #[test]
    fn a_sharp_frame_stays_on_its_corners() {
        let path = frame(&[Rect::new(0.0, 0.0, 100.0, 50.0)], 2.0, 0.0).unwrap();
        // kurbo writes even a sharp corner as a (degenerate) curve, so
        // check the points: each is one of the frame's four corners.
        let corners = [(-2.0, -2.0), (102.0, -2.0), (102.0, 52.0), (-2.0, 52.0)];
        for el in path.elements() {
            let p = match el {
                PathEl::MoveTo(p) | PathEl::LineTo(p) | PathEl::CurveTo(_, _, p) => *p,
                PathEl::QuadTo(_, p) => *p,
                PathEl::ClosePath => continue,
            };
            let on = corners
                .iter()
                .any(|c| (p.x - c.0).abs() < 1e-3 && (p.y - c.1).abs() < 1e-3);
            assert!(on, "{p:?}");
        }
    }

    #[test]
    fn several_boxes_merge_into_one_frame() {
        let path = frame(
            &[
                Rect::new(0.0, 0.0, 10.0, 10.0),
                Rect::new(90.0, 40.0, 100.0, 50.0),
            ],
            0.0,
            0.0,
        )
        .unwrap();
        let b = path.bounding_box();
        assert!(
            close(b.x0, 0.0) && close(b.y0, 0.0) && close(b.x1, 100.0) && close(b.y1, 50.0),
            "{b:?}"
        );
    }

    #[test]
    fn a_wide_radius_stays_within_the_frame() {
        let path = frame(&[Rect::new(0.0, 0.0, 100.0, 10.0)], 0.0, 500.0).unwrap();
        let b = path.bounding_box();
        assert!(
            close(b.x0, 0.0) && close(b.y0, 0.0) && close(b.x1, 100.0) && close(b.y1, 10.0),
            "{b:?}"
        );
    }

    #[test]
    fn the_bleed_and_radius_are_kept_to_their_limits() {
        let path = frame(&[Rect::new(0.0, 0.0, 100.0, 100.0)], 1e9, 1e9).unwrap();
        let b = path.bounding_box();
        assert!(
            close(b.x0, -MAX_BLEED) && close(b.x1, 100.0 + MAX_BLEED),
            "{b:?}"
        );
    }

    #[test]
    fn insets_must_leave_a_positive_frame() {
        let boxes = [Rect::new(1.0, 2.0, 31.0, 12.0)];
        assert!(offset_frame(&boxes, -5.0, 1.0).is_none());
        assert!(offset_frame(&boxes, -50.0, 1.0).is_none());
        assert!(close(
            offset_frame(&boxes, -3.0, 200.0)
                .unwrap()
                .bounding_box()
                .height(),
            4.0
        ));
    }

    #[test]
    fn bad_input_makes_no_frame() {
        let box_ = [Rect::new(0.0, 0.0, 10.0, 10.0)];
        assert!(frame(&[], 1.0, 1.0).is_none());
        assert!(frame(&box_, f64::NAN, 1.0).is_none());
        assert!(frame(&box_, -1.0, 1.0).is_none());
        assert!(frame(&[Rect::new(f64::INFINITY, 0.0, 10.0, 10.0)], 1.0, 1.0).is_none());
        // A radius that is not a number makes sharp corners, not nothing.
        assert!(frame(&box_, 1.0, f64::NAN).is_some());
    }
}
