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

/// The size at which an image fits inside an area, without enlarging it.
pub fn fit_size(image: (u32, u32), area: (u32, u32)) -> (u32, u32) {
    let (iw, ih) = (image.0.max(1) as f64, image.1.max(1) as f64);
    let scale = (area.0 as f64 / iw).min(area.1 as f64 / ih).min(1.0);
    let side = |v: f64| ((v * scale).round() as u32).max(1);
    (side(iw), side(ih))
}

/// Places an image in the middle of the area, on whole pixels so that it stays sharp.
pub fn fit(image: (u32, u32), area: Rect) -> Rect {
    let (w, h) = fit_size(image, (area.w as u32, area.h as u32));
    let (w, h) = (w as f32, h as f32);
    Rect {
        x: (area.x + (area.w - w) / 2.0).floor(),
        y: (area.y + (area.h - h) / 2.0).floor(),
        w,
        h,
    }
}

/// The window's client area, split into the image area and the slider below it.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub image: Rect,
    pub slider: Rect,
    pub track: Rect,
    pub label: Rect,
}

impl Layout {
    pub fn new(width: f32, height: f32, dpi_scale: f32) -> Self {
        let bar = (28.0 * dpi_scale).min(height);
        let pad = 14.0 * dpi_scale;
        let label = 110.0 * dpi_scale;
        let top = height - bar;
        Self {
            image: Rect {
                x: 0.0,
                y: 0.0,
                w: width,
                h: top,
            },
            slider: Rect {
                x: 0.0,
                y: top,
                w: width,
                h: bar,
            },
            track: Rect {
                x: pad,
                y: top + bar / 2.0 - dpi_scale,
                w: (width - label - pad * 2.0).max(1.0),
                h: 2.0 * dpi_scale,
            },
            label: Rect {
                x: (width - label).max(0.0),
                y: top,
                w: label.min(width),
                h: bar,
            },
        }
    }

    /// The slider runs from right to left, like the default page keys.
    pub fn page_at(&self, x: f32, pages: usize) -> usize {
        let last = pages.saturating_sub(1) as f32;
        (((self.track.x + self.track.w - x) / self.track.w).clamp(0.0, 1.0) * last).round() as usize
    }

    pub fn thumb_x(&self, index: usize, pages: usize) -> f32 {
        let last = pages.saturating_sub(1).max(1) as f32;
        self.track.x + self.track.w * (1.0 - index as f32 / last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 800.0,
        h: 600.0,
    };

    #[test]
    fn shrinks_large_images_and_centers() {
        assert_eq!(
            fit((1600, 600), AREA),
            Rect {
                x: 0.0,
                y: 150.0,
                w: 800.0,
                h: 300.0
            }
        );
        assert_eq!(
            fit((600, 1200), AREA),
            Rect {
                x: 250.0,
                y: 0.0,
                w: 300.0,
                h: 600.0
            }
        );
    }

    #[test]
    fn keeps_small_images_at_original_size() {
        assert_eq!(
            fit((101, 100), AREA),
            Rect {
                x: 349.0,
                y: 250.0,
                w: 101.0,
                h: 100.0
            }
        );
    }

    #[test]
    fn slider_positions_round_trip() {
        let layout = Layout::new(1000.0, 700.0, 1.5);
        for page in 0..37 {
            assert_eq!(layout.page_at(layout.thumb_x(page, 37), 37), page);
        }
        assert_eq!(layout.page_at(-50.0, 37), 36);
        assert_eq!(layout.page_at(9999.0, 37), 0);
        assert_eq!(layout.page_at(10.0, 0), 0);
    }

    #[test]
    fn survives_a_tiny_window() {
        let layout = Layout::new(1.0, 1.0, 2.0);
        assert!(layout.image.h >= 0.0 && layout.track.w > 0.0);
    }
}
