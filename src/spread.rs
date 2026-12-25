//! Decides which pages are shown together.

use std::ops::Range;

/// Where the reader is, before the sizes of the pages around are known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    /// Show this page and what follows it.
    StartingAt(usize),
    /// Show this page and what precedes it. Used when paging back.
    EndingAt(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub two_pages: bool,
    /// Show the first page, usually the cover, on its own.
    pub first_alone: bool,
}

/// Finds the pages to show. `wide` tells whether a page takes a whole spread on its own.
/// It returns `None` for a page that has to be decoded first, which is passed on as `Err`.
pub fn resolve(
    anchor: Anchor,
    count: usize,
    options: Options,
    wide: impl Fn(usize) -> Option<bool>,
) -> Result<Range<usize>, usize> {
    let (first, second) = match anchor {
        Anchor::StartingAt(i) => (Some(i), i + 1),
        Anchor::EndingAt(i) => (i.checked_sub(1), i),
    };
    let own = match anchor {
        Anchor::StartingAt(i) | Anchor::EndingAt(i) => i,
    };
    let alone = own..(own + 1).min(count);
    let Some(first) = first else { return Ok(alone) };
    if !options.two_pages || second >= count || (options.first_alone && first == 0) {
        return Ok(alone);
    }
    // Look at the page itself before its neighbor, which may not be needed.
    let other = first + second - own;
    for page in [own, other] {
        if wide(page).ok_or(page)? {
            return Ok(alone);
        }
    }
    Ok(first..second + 1)
}

/// The first page to show after moving by a single page, unless the book ends there.
pub fn shifted(anchor: Anchor, count: usize, two_pages: bool, forward: bool) -> Option<usize> {
    let start = match anchor {
        Anchor::StartingAt(i) => i,
        // While the pages are still loading, assume that they are a full spread.
        Anchor::EndingAt(i) => i.saturating_sub(usize::from(two_pages)),
    };
    if forward { Some(start + 1).filter(|i| *i < count) } else { start.checked_sub(1) }
}

/// Pages worth decoding, most urgent first: the current ones, two spreads ahead, one behind.
pub fn wanted(anchor: Anchor, count: usize, two_pages: bool) -> Vec<usize> {
    let step = if two_pages { 2 } else { 1 };
    let (start, own_first) = match anchor {
        Anchor::StartingAt(i) => (i, true),
        Anchor::EndingAt(i) => ((i + 1).saturating_sub(step), false),
    };
    let mut current: Vec<usize> = (start..start + step).collect();
    if !own_first {
        current.reverse();
    }
    let ahead = start + step..start + step * 3;
    let behind = (start.saturating_sub(step)..start).rev();
    current.into_iter().chain(ahead).chain(behind).filter(|i| *i < count).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Anchor::*;

    const TWO: Options = Options { two_pages: true, first_alone: false };
    const COVER: Options = Options { two_pages: true, first_alone: true };
    const ONE: Options = Options { two_pages: false, first_alone: true };

    /// Page 4 is wide, and page 7 has not been decoded.
    fn wide(page: usize) -> Option<bool> {
        (page != 7).then_some(page == 4)
    }

    #[test]
    fn single_page_mode_never_needs_sizes() {
        assert_eq!(resolve(StartingAt(7), 10, ONE, wide), Ok(7..8));
        assert_eq!(resolve(EndingAt(7), 10, ONE, wide), Ok(7..8));
    }

    #[test]
    fn pairs_portrait_pages() {
        assert_eq!(resolve(StartingAt(0), 10, TWO, wide), Ok(0..2));
        assert_eq!(resolve(EndingAt(3), 10, TWO, wide), Ok(2..4));
    }

    #[test]
    fn wide_pages_stay_alone() {
        assert_eq!(resolve(StartingAt(3), 10, TWO, wide), Ok(3..4));
        assert_eq!(resolve(StartingAt(4), 10, TWO, wide), Ok(4..5));
        assert_eq!(resolve(EndingAt(5), 10, TWO, wide), Ok(5..6));
    }

    #[test]
    fn first_page_can_stay_alone() {
        assert_eq!(resolve(StartingAt(0), 10, COVER, wide), Ok(0..1));
        assert_eq!(resolve(EndingAt(1), 10, COVER, wide), Ok(1..2));
        assert_eq!(resolve(StartingAt(1), 10, COVER, wide), Ok(1..3));
    }

    #[test]
    fn asks_for_pages_that_are_needed() {
        assert_eq!(resolve(StartingAt(6), 10, TWO, wide), Err(7));
        assert_eq!(resolve(EndingAt(8), 10, TWO, wide), Err(7));
        assert_eq!(resolve(StartingAt(4), 10, TWO, |p| (p == 4).then_some(true)), Ok(4..5));
    }

    #[test]
    fn handles_the_ends_of_the_book() {
        assert_eq!(resolve(StartingAt(9), 10, TWO, wide), Ok(9..10));
        assert_eq!(resolve(EndingAt(0), 10, TWO, wide), Ok(0..1));
        assert_eq!(resolve(StartingAt(0), 0, TWO, wide), Ok(0..0));
    }

    #[test]
    fn shifts_by_one_page() {
        assert_eq!(shifted(StartingAt(4), 10, true, true), Some(5));
        assert_eq!(shifted(StartingAt(4), 10, true, false), Some(3));
        assert_eq!(shifted(EndingAt(5), 10, true, true), Some(5));
        assert_eq!(shifted(EndingAt(5), 10, false, false), Some(4));
        assert_eq!(shifted(StartingAt(9), 10, true, true), None);
        assert_eq!(shifted(StartingAt(0), 10, true, false), None);
        assert_eq!(shifted(StartingAt(0), 0, true, true), None);
    }

    #[test]
    fn prefetches_around_the_current_pages() {
        assert_eq!(wanted(StartingAt(4), 20, true), [4, 5, 6, 7, 8, 9, 3, 2]);
        assert_eq!(wanted(EndingAt(5), 20, true), [5, 4, 6, 7, 8, 9, 3, 2]);
        assert_eq!(wanted(StartingAt(0), 2, false), [0, 1]);
        assert_eq!(wanted(EndingAt(0), 1, true), [0]);
        assert!(wanted(StartingAt(0), 0, true).is_empty());
    }
}
