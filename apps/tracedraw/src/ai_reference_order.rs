//! The order of the reference pictures of Create image (#174).
//!
//! The reference pictures stand in a row: the first one is the picture
//! the service takes as the example, the others follow it. The order is
//! the user's own, so it can be changed: a picture can be put at
//! another place, one place earlier or one place later.
//!
//! This module holds that order as plain rules, with no drawing and no
//! state of its own: the pictures come in as a list and go out in the
//! new order. Every rule refuses a place that is not there and leaves
//! the list as it was, so a wrong number from the interface can do no
//! harm.
//!
//! See docs/fangcun/e04-reference-order.md.

use crate::ai_image::SourceImage;

/// Move the picture at `from` to the place `to`: it takes the place of
/// the picture that was there, and the others keep their order.
///
/// False when a place is not there, or when both places are the same;
/// the list is then left as it was.
///
/// The interface calls this with the two places of a drag: the picture
/// the user took hold of, and the picture it was let go over.
pub fn move_reference(references: &mut Vec<SourceImage>, from: usize, to: usize) -> bool {
    if from == to {
        return false;
    }
    // Both places must be there; `get` says so without touching the
    // data.
    if references.get(from).is_none() || references.get(to).is_none() {
        return false;
    }
    // The picture leaves its place and goes to the new one; the others
    // slide over it and keep their order.
    let picture = references.remove(from);
    references.insert(to, picture);
    true
}

/// Put the picture at `index` one place earlier.
///
/// False when the picture is the first one already, or when there is no
/// picture at that place; the list is then left as it was.
pub fn move_reference_up(references: &mut Vec<SourceImage>, index: usize) -> bool {
    if index == 0 {
        return false;
    }
    move_reference(references, index, index - 1)
}

/// Put the picture at `index` one place later.
///
/// False when the picture is the last one already, or when there is no
/// picture at that place; the list is then left as it was.
pub fn move_reference_down(references: &mut Vec<SourceImage>, index: usize) -> bool {
    // A place that is not there has no place later either. This is
    // checked before the sum below, so a very large index cannot
    // overflow it.
    if index >= references.len() {
        return false;
    }
    // The last picture has no place later.
    if index + 1 >= references.len() {
        return false;
    }
    move_reference(references, index, index + 1)
}

/// Trade the places of two pictures.
///
/// False when a place is not there, or when both places are the same;
/// the list is then left as it was.
pub fn swap_reference(references: &mut Vec<SourceImage>, a: usize, b: usize) -> bool {
    if a == b {
        return false;
    }
    if references.get(a).is_none() || references.get(b).is_none() {
        return false;
    }
    references.swap(a, b);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture that is told apart by its first byte.
    fn picture(n: u8) -> SourceImage {
        SourceImage {
            png: vec![n, n, n],
            width: u32::from(n),
            height: 1,
            shape: None,
        }
    }

    /// The list of pictures as their first bytes, to compare at a
    /// glance.
    fn marks(references: &[SourceImage]) -> Vec<u8> {
        references
            .iter()
            .map(|r| r.png.first().copied().unwrap_or(0))
            .collect()
    }

    /// A list of four pictures.
    fn four() -> Vec<SourceImage> {
        vec![picture(1), picture(2), picture(3), picture(4)]
    }

    #[test]
    fn a_picture_takes_the_place_it_is_dropped_on() {
        let mut refs = four();
        assert!(move_reference(&mut refs, 0, 2));
        assert_eq!(marks(&refs), vec![2, 3, 1, 4]);
    }

    #[test]
    fn a_picture_moves_backwards_too() {
        let mut refs = four();
        assert!(move_reference(&mut refs, 3, 0));
        assert_eq!(marks(&refs), vec![4, 1, 2, 3]);
    }

    #[test]
    fn a_picture_moves_to_the_last_place() {
        let mut refs = four();
        assert!(move_reference(&mut refs, 0, 3));
        assert_eq!(marks(&refs), vec![2, 3, 4, 1]);
    }

    #[test]
    fn a_place_that_is_not_there_leaves_the_list_alone() {
        let mut refs = four();
        assert!(!move_reference(&mut refs, 4, 0));
        assert_eq!(marks(&refs), vec![1, 2, 3, 4]);
        assert!(!move_reference(&mut refs, 0, 4));
        assert_eq!(marks(&refs), vec![1, 2, 3, 4]);
        assert!(!move_reference(&mut refs, 9, 9));
        assert_eq!(marks(&refs), vec![1, 2, 3, 4]);
    }

    #[test]
    fn a_picture_moved_to_its_own_place_changes_nothing() {
        let mut refs = four();
        assert!(!move_reference(&mut refs, 1, 1));
        assert_eq!(marks(&refs), vec![1, 2, 3, 4]);
    }

    #[test]
    fn an_empty_list_cannot_be_reordered() {
        let mut refs: Vec<SourceImage> = Vec::new();
        assert!(!move_reference(&mut refs, 0, 0));
        assert!(!move_reference_up(&mut refs, 0));
        assert!(!move_reference_down(&mut refs, 0));
        assert!(!swap_reference(&mut refs, 0, 1));
        assert!(refs.is_empty());
    }

    #[test]
    fn a_picture_goes_one_place_earlier() {
        let mut refs = four();
        assert!(move_reference_up(&mut refs, 2));
        assert_eq!(marks(&refs), vec![1, 3, 2, 4]);
    }

    #[test]
    fn a_picture_goes_one_place_later() {
        let mut refs = four();
        assert!(move_reference_down(&mut refs, 1));
        assert_eq!(marks(&refs), vec![1, 3, 2, 4]);
    }

    #[test]
    fn the_first_picture_cannot_go_earlier() {
        let mut refs = four();
        assert!(!move_reference_up(&mut refs, 0));
        assert_eq!(marks(&refs), vec![1, 2, 3, 4]);
    }

    #[test]
    fn the_last_picture_cannot_go_later() {
        let mut refs = four();
        assert!(!move_reference_down(&mut refs, 3));
        assert_eq!(marks(&refs), vec![1, 2, 3, 4]);
    }

    #[test]
    fn a_place_that_is_not_there_cannot_go_earlier_or_later() {
        let mut refs = four();
        assert!(!move_reference_up(&mut refs, 4));
        assert!(!move_reference_down(&mut refs, 4));
        assert!(!move_reference_up(&mut refs, 99));
        assert!(!move_reference_down(&mut refs, 99));
        assert_eq!(marks(&refs), vec![1, 2, 3, 4]);
    }

    #[test]
    fn a_very_large_place_cannot_go_earlier_or_later() {
        // The largest number there is: the place is not there, and the
        // sum that follows it must not overflow.
        let mut refs = four();
        assert!(!move_reference_up(&mut refs, usize::MAX));
        assert!(!move_reference_down(&mut refs, usize::MAX));
        assert!(!move_reference(&mut refs, usize::MAX, 0));
        assert!(!move_reference(&mut refs, 0, usize::MAX));
        assert_eq!(marks(&refs), vec![1, 2, 3, 4]);
    }

    #[test]
    fn two_pictures_trade_their_places() {
        let mut refs = four();
        assert!(swap_reference(&mut refs, 0, 3));
        assert_eq!(marks(&refs), vec![4, 2, 3, 1]);
    }

    #[test]
    fn trading_a_place_that_is_not_there_leaves_the_list_alone() {
        let mut refs = four();
        assert!(!swap_reference(&mut refs, 0, 4));
        assert_eq!(marks(&refs), vec![1, 2, 3, 4]);
        assert!(!swap_reference(&mut refs, 2, 2));
        assert_eq!(marks(&refs), vec![1, 2, 3, 4]);
    }

    #[test]
    fn a_moved_picture_keeps_its_own_data() {
        let mut refs = vec![picture(1), picture(2)];
        let moved = refs.get(0).cloned();
        assert!(move_reference(&mut refs, 0, 1));
        let after = refs.get(1).cloned();
        // The picture is compared by reference: `after` is used again
        // below, and taking it by value would move it.
        assert_eq!(moved.as_ref(), after.as_ref());
        assert_eq!(after.as_ref().map(|p| p.width), Some(1));
        assert_eq!(after.as_ref().map(|p| p.png.len()), Some(3));
    }

    #[test]
    fn a_picture_comes_back_to_its_place() {
        let mut refs = four();
        assert!(move_reference(&mut refs, 0, 3));
        assert!(move_reference(&mut refs, 3, 0));
        assert_eq!(marks(&refs), vec![1, 2, 3, 4]);
    }

    #[test]
    fn every_place_of_a_list_can_be_moved_to_every_other() {
        let mut refs = four();
        let start = marks(&refs);
        for from in 0..refs.len() {
            for to in 0..refs.len() {
                let mut copy = refs.clone();
                let moved = move_reference(&mut copy, from, to);
                assert_eq!(moved, from != to, "from {from} to {to}");
                if from != to {
                    // The picture moved is at the place it was dropped
                    // on, and every picture is still there once.
                    let m = marks(&copy);
                    assert_eq!(m.len(), start.len());
                    assert_eq!(m[to], start[from]);
                    let mut sorted: Vec<u8> = m.clone();
                    sorted.sort_unstable();
                    let mut wanted = start.clone();
                    wanted.sort_unstable();
                    assert_eq!(sorted, wanted);
                } else {
                    assert_eq!(marks(&copy), start);
                }
            }
        }
        assert_eq!(marks(&refs), start);
    }
}
