//! Pure geometry: where the image and the page slider go.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// The size at which an image fits inside an area. A smaller image only grows with `enlarge`.
pub fn fit_size(image: (u32, u32), area: (u32, u32), enlarge: bool) -> (u32, u32) {
    let (iw, ih) = (image.0.max(1) as f64, image.1.max(1) as f64);
    let scale = (area.0 as f64 / iw).min(area.1 as f64 / ih);
    let scale = if enlarge { scale } else { scale.min(1.0) };
    let side = |v: f64| ((v * scale).round() as u32).max(1);
    (side(iw), side(ih))
}

/// The size to treat a vector image as. It has no pixels of its own, so it always fills the
/// area that it has to fit in, and stays sharp for a good while when it is magnified.
pub fn vector_size(width: f32, height: f32) -> (u32, u32) {
    const LONG_SIDE: f32 = 8192.0;
    let scale = LONG_SIDE / width.max(height).max(f32::MIN_POSITIVE);
    let side = |v: f32| ((v * scale).round() as u32).max(1);
    (side(width), side(height))
}

/// Wide pages take a whole spread on their own.
pub fn is_wide(image: (u32, u32)) -> bool {
    image.0 > image.1
}

/// The space that pages have to fit in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fit {
    pub area: (u32, u32),
    pub two_pages: bool,
    /// Whether images smaller than the space grow to fill it.
    pub enlarge: bool,
}

impl Fit {
    /// The size at which one page is shown.
    pub fn page_size(&self, image: (u32, u32)) -> (u32, u32) {
        let (width, height) = self.area;
        let halved = self.two_pages && !is_wide(image);
        fit_size(image, (if halved { width / 2 } else { width }, height), self.enlarge)
    }

    /// The size to decode a page at, when it is magnified up to `detail` times. This is never
    /// more than the image has, because enlarging is left to the graphics card.
    pub fn decode_size(&self, image: (u32, u32), detail: u32) -> (u32, u32) {
        // The largest texture that every Direct3D 11 GPU supports.
        const MAX_SIDE: u32 = 16384;
        // Keeps huge images from using up the memory. This is 160 MB per page.
        const MAX_PIXELS: f64 = 40e6;
        let (width, height) = self.page_size(image);
        let grow = |side: u32| side.saturating_mul(detail).min(MAX_SIDE);
        let size = fit_size(image, (grow(width), grow(height)), false);
        let excess = size.0 as f64 * size.1 as f64 / MAX_PIXELS;
        if detail == 1 || excess <= 1.0 {
            return size;
        }
        let shrink = |side: u32| (side as f64 / excess.sqrt()) as u32;
        fit_size(image, (shrink(size.0), shrink(size.1)), false)
    }
}

/// Places pages of the given sizes side by side in the middle of the area. They are put on
/// whole pixels so that they stay sharp.
pub fn place(sizes: &[(u32, u32)], area: Rect, right_to_left: bool) -> Vec<Rect> {
    let total: u32 = sizes.iter().map(|s| s.0).sum();
    let left = (area.x + (area.w - total as f32) / 2.0).floor();
    let mut offset = 0.0;
    let place_one = |&(w, h): &(u32, u32)| {
        let (w, h) = (w as f32, h as f32);
        let x = if right_to_left { left + total as f32 - offset - w } else { left + offset };
        offset += w;
        Rect { x, y: (area.y + (area.h - h) / 2.0).floor(), w, h }
    };
    sizes.iter().map(place_one).collect()
}

/// The window's client area, split into the image area and the slider below it.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub image: Rect,
    pub slider: Rect,
    /// Shows or hides the bookshelf, which does not exist in fullscreen.
    pub shelf_button: Rect,
    pub track: Rect,
    pub label: Rect,
    right_to_left: bool,
}

impl Layout {
    /// In fullscreen the pages use the whole window, and the slider covers them when shown.
    pub fn new(
        width: f32,
        height: f32,
        dpi_scale: f32,
        fullscreen: bool,
        right_to_left: bool,
    ) -> Self {
        let bar = (28.0 * dpi_scale).min(height);
        let pad = 14.0 * dpi_scale;
        let label = 110.0 * dpi_scale;
        let top = height - bar;
        let button = if fullscreen { 0.0 } else { (36.0 * dpi_scale).min(width) };
        let left = button + pad;
        Self {
            image: Rect { x: 0.0, y: 0.0, w: width, h: if fullscreen { height } else { top } },
            slider: Rect { x: 0.0, y: top, w: width, h: bar },
            shelf_button: Rect { x: 0.0, y: top, w: button, h: bar },
            track: Rect {
                x: left,
                y: top + bar / 2.0 - dpi_scale,
                w: (width - label - pad - left).max(1.0),
                h: 2.0 * dpi_scale,
            },
            label: Rect { x: (width - label).max(0.0), y: top, w: label.min(width), h: bar },
            right_to_left,
        }
    }

    pub fn page_at(&self, x: f32, pages: usize) -> usize {
        let last = pages.saturating_sub(1) as f32;
        let position = ((x - self.track.x) / self.track.w).clamp(0.0, 1.0);
        let position = if self.right_to_left { 1.0 - position } else { position };
        (position * last).round() as usize
    }

    pub fn thumb_x(&self, index: usize, pages: usize) -> f32 {
        let position = index as f32 / pages.saturating_sub(1).max(1) as f32;
        let position = if self.right_to_left { 1.0 - position } else { position };
        self.track.x + self.track.w * position
    }

    /// The part of the track that has been read.
    pub fn read_part(&self, index: usize, pages: usize) -> Rect {
        let x = self.thumb_x(index, pages);
        let end = self.track.x + self.track.w;
        if self.right_to_left {
            Rect { x, w: end - x, ..self.track }
        } else {
            Rect { w: x - self.track.x, ..self.track }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn fits_inside_the_area() {
        assert_eq!(fit_size((1600, 600), (800, 600), false), (800, 300));
        assert_eq!(fit_size((600, 1200), (800, 600), true), (300, 600));
        assert_eq!(fit_size((101, 100), (800, 600), false), (101, 100));
        assert_eq!(fit_size((101, 100), (800, 600), true), (606, 600));
        assert_eq!(fit_size((1, 1), (800, 600), true), (600, 600));
        assert_eq!(fit_size((100_000, 1), (800, 600), false), (800, 1));
    }

    #[test]
    fn halves_the_area_for_portrait_pages_only() {
        let fit = Fit { area: (800, 600), two_pages: true, enlarge: false };
        assert_eq!(fit.page_size((1000, 1000)), (400, 400));
        assert_eq!(fit.page_size((1600, 600)), (800, 300));
        let fit = Fit { two_pages: false, ..fit };
        assert_eq!(fit.page_size((1000, 1000)), (600, 600));
    }

    #[test]
    fn enlarged_images_are_decoded_at_their_own_size() {
        let fit = Fit { area: (800, 600), two_pages: true, enlarge: true };
        // Pages of different sizes end up equally tall in a spread.
        assert_eq!(fit.page_size((100, 200)), (300, 600));
        assert_eq!(fit.page_size((150, 300)), (300, 600));
        assert_eq!(fit.decode_size((100, 200), 1), (100, 200));
        assert_eq!(fit.decode_size((100, 200), 8), (100, 200));
    }

    #[test]
    fn decodes_more_pixels_when_magnified() {
        let fit = Fit { area: (800, 600), two_pages: false, enlarge: false };
        assert_eq!(fit.decode_size((6000, 4000), 1), fit.page_size((6000, 4000)));
        assert_eq!(fit.decode_size((6000, 4000), 2), (1599, 1066));
        // Never more than the image has, or than fits into memory.
        assert_eq!(fit.decode_size((1000, 1000), 8), (1000, 1000));
        let (width, height) = fit.decode_size((30_000, 20_000), 64);
        assert!(width * height <= 40_000_000 && width > 7000, "{width}x{height}");
        assert!(fit.decode_size((100_000, 1000), 64).0 <= 16384);
    }

    #[test]
    fn centers_a_single_page() {
        assert_eq!(place(&[(101, 100)], AREA, true), [rect(349.0, 250.0, 101.0, 100.0)]);
    }

    #[test]
    fn puts_two_pages_side_by_side() {
        let sizes = [(200, 600), (300, 500)];
        assert_eq!(
            place(&sizes, AREA, false),
            [rect(150.0, 0.0, 200.0, 600.0), rect(350.0, 50.0, 300.0, 500.0)]
        );
        assert_eq!(
            place(&sizes, AREA, true),
            [rect(450.0, 0.0, 200.0, 600.0), rect(150.0, 50.0, 300.0, 500.0)]
        );
    }

    #[test]
    fn slider_positions_round_trip() {
        for right_to_left in [false, true] {
            let layout = Layout::new(1000.0, 700.0, 1.5, false, right_to_left);
            for page in 0..37 {
                assert_eq!(layout.page_at(layout.thumb_x(page, 37), 37), page);
            }
            let (left, right) = if right_to_left { (36, 0) } else { (0, 36) };
            assert_eq!(layout.page_at(-50.0, 37), left);
            assert_eq!(layout.page_at(9999.0, 37), right);
            assert_eq!(layout.page_at(10.0, 0), 0);
            assert_eq!(layout.read_part(0, 37).w, 0.0);
            assert_eq!(layout.read_part(36, 37), layout.track);
        }
    }

    #[test]
    fn fullscreen_uses_the_whole_window() {
        let layout = Layout::new(800.0, 600.0, 1.0, true, true);
        assert_eq!(layout.image, AREA);
        assert!(!layout.shelf_button.contains(0.0, 599.0));
    }

    #[test]
    fn survives_a_tiny_window() {
        let layout = Layout::new(1.0, 1.0, 2.0, false, true);
        assert!(layout.image.h >= 0.0 && layout.track.w > 0.0);
    }
}
