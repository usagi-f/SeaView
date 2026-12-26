//! How the pages are moved, zoomed and turned on screen.

use crate::layout::Rect;

pub type Point = (f32, f32);

const MIN_ZOOM: f32 = 0.1;
const MAX_ZOOM: f32 = 40.0;
/// Content may be this much larger than the area, in pixels, and still count as fitting.
const ROUNDING: f32 = 1.0;

/// Maps a point `p` of the untouched layout to `center + offset + zoom * rotate(p - center)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub zoom: f32,
    /// Clockwise, in radians.
    angle: f32,
    offset: Point,
}

impl Default for View {
    fn default() -> Self {
        Self { zoom: 1.0, angle: 0.0, offset: (0.0, 0.0) }
    }
}

fn center(area: Rect) -> Point {
    (area.x + area.w / 2.0, area.y + area.h / 2.0)
}

fn rotate((x, y): Point, angle: f32) -> Point {
    let (sin, cos) = angle.sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
}

impl View {
    /// The transformation as the matrix rows m11, m12, m21, m22, m31, m32.
    pub fn matrix(&self, area: Rect) -> [f32; 6] {
        let (sin, cos) = (self.angle.sin() * self.zoom, self.angle.cos() * self.zoom);
        let (x, y) = self.apply((0.0, 0.0), area);
        [cos, sin, -sin, cos, x, y]
    }

    fn apply(&self, p: Point, area: Rect) -> Point {
        let c = center(area);
        let (x, y) = rotate((p.0 - c.0, p.1 - c.1), self.angle);
        (c.0 + self.offset.0 + x * self.zoom, c.1 + self.offset.1 + y * self.zoom)
    }

    /// The box around the content on screen.
    fn bounds(&self, content: Rect, area: Rect) -> Rect {
        let (x, y, w, h) = (content.x, content.y, content.w, content.h);
        let corners = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)].map(|p| self.apply(p, area));
        let min = corners.iter().fold((f32::MAX, f32::MAX), |m, p| (m.0.min(p.0), m.1.min(p.1)));
        let max = corners.iter().fold((f32::MIN, f32::MIN), |m, p| (m.0.max(p.0), m.1.max(p.1)));
        Rect { x: min.0, y: min.1, w: max.0 - min.0, h: max.1 - min.1 }
    }

    pub fn pan(&mut self, (dx, dy): Point) {
        self.offset = (self.offset.0 + dx, self.offset.1 + dy);
    }

    /// Zooms while keeping what is at `at` in place.
    pub fn zoom_at(&mut self, at: Point, factor: f32, area: Rect) {
        let factor = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM) / self.zoom;
        self.zoom *= factor;
        self.move_around(at, area, |(x, y)| (x * factor, y * factor));
    }

    /// Turns while keeping what is at `at` in place.
    pub fn rotate_at(&mut self, at: Point, angle: f32, area: Rect) {
        self.angle += angle;
        self.move_around(at, area, |p| rotate(p, angle));
    }

    fn move_around(&mut self, at: Point, area: Rect, change: impl Fn(Point) -> Point) {
        let c = center(area);
        let from = (at.0 - c.0, at.1 - c.1);
        let (x, y) = change((self.offset.0 - from.0, self.offset.1 - from.1));
        self.offset = (from.0 + x, from.1 + y);
    }

    /// Straightens pages that are almost upright or almost on their side.
    pub fn snap(&mut self) {
        let quarter = std::f32::consts::FRAC_PI_2;
        let nearest = (self.angle / quarter).round() * quarter;
        if (self.angle - nearest).abs() < 4f32.to_radians() {
            self.angle = nearest;
        }
    }

    /// Turns to the next multiple of 90 degrees and fits the result into the area.
    /// `max_zoom` is the zoom at which the pages have their original size.
    pub fn quarter_turn(&mut self, clockwise: bool, content: Rect, area: Rect, max_zoom: f32) {
        let quarter = std::f32::consts::FRAC_PI_2;
        let turns = (self.angle / quarter).round() + if clockwise { 1.0 } else { -1.0 };
        *self = Self { angle: turns.rem_euclid(4.0) * quarter, ..Self::default() };
        let bounds = self.bounds(content, area);
        let fit = (area.w / bounds.w.max(1.0)).min(area.h / bounds.h.max(1.0));
        self.zoom = fit.min(max_zoom.max(1.0)).clamp(MIN_ZOOM, MAX_ZOOM);
    }

    /// Keeps content that fits into the area in its middle, and lets larger content cover it.
    /// Width and height are looked at separately.
    pub fn clamp(&mut self, content: Rect, area: Rect) {
        let b = self.bounds(content, area);
        // The middle of the content instead of the area, because it is rounded to whole pixels.
        let middle = center(content);
        let shift = |start: f32, size: f32, middle: f32, area_start: f32, area_size: f32| {
            if size <= area_size + ROUNDING {
                return middle - (start + size / 2.0);
            }
            0f32.clamp(area_start + area_size - start - size, area_start - start)
        };
        let x = shift(b.x, b.w, middle.0, area.x, area.w);
        let y = shift(b.y, b.h, middle.1, area.y, area.h);
        self.pan((x, y));
    }

    /// Whether some of the content is outside of the area.
    pub fn overflows(&self, content: Rect, area: Rect) -> bool {
        let b = self.bounds(content, area);
        b.w > area.w + ROUNDING || b.h > area.h + ROUNDING
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
    /// A portrait page that fills the height.
    const PAGE: Rect = Rect { x: 200.0, y: 0.0, w: 400.0, h: 600.0 };

    fn assert_near(a: Point, b: Point) {
        assert!((a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05, "{a:?} != {b:?}");
    }

    #[test]
    fn default_changes_nothing() {
        assert_eq!(View::default().matrix(AREA), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        assert!(!View::default().overflows(PAGE, AREA));
    }

    #[test]
    fn matrix_agrees_with_apply() {
        let mut view = View::default();
        view.zoom_at((100.0, 50.0), 2.5, AREA);
        view.rotate_at((300.0, 200.0), 0.7, AREA);
        view.pan((12.0, -7.0));
        let [a, b, c, d, e, f] = view.matrix(AREA);
        let (x, y) = (321.0, 123.0);
        assert_near(view.apply((x, y), AREA), (x * a + y * c + e, x * b + y * d + f));
    }

    #[test]
    fn zooming_and_turning_keep_the_point_in_place() {
        let mut view = View::default();
        view.zoom_at((100.0, 50.0), 3.0, AREA);
        assert_near(view.apply((100.0, 50.0), AREA), (100.0, 50.0));
        view.rotate_at((100.0, 50.0), 1.0, AREA);
        assert_near(view.apply((100.0, 50.0), AREA), (100.0, 50.0));
        view.zoom_at((100.0, 50.0), 1e9, AREA);
        assert_eq!(view.zoom, MAX_ZOOM);
        assert_near(view.apply((100.0, 50.0), AREA), (100.0, 50.0));
    }

    #[test]
    fn quarter_turns_fit_the_window() {
        let mut view = View::default();
        view.quarter_turn(true, PAGE, AREA, 10.0);
        let b = view.bounds(PAGE, AREA);
        assert_near((b.w, b.h), (800.0, 533.33));
        assert!(!view.overflows(PAGE, AREA));
        // Clockwise: the top left corner moves to the top right.
        let corner = view.apply((PAGE.x, PAGE.y), AREA);
        assert_near(corner, (b.x + b.w, b.y));
        // A page already at its original size is not enlarged.
        view.quarter_turn(true, PAGE, AREA, 1.0);
        view.quarter_turn(true, PAGE, AREA, 1.0);
        assert_eq!(view.zoom, 1.0);
        view.quarter_turn(true, PAGE, AREA, 1.0);
        assert_eq!(view, View::default());
    }

    #[test]
    fn snaps_only_near_right_angles() {
        for (angle, snapped) in [(0.05, 0.0), (1.55, std::f32::consts::FRAC_PI_2), (0.3, 0.3)] {
            let mut view = View { angle, ..View::default() };
            view.snap();
            assert_eq!(view.angle, snapped);
        }
    }

    #[test]
    fn clamping_keeps_pages_in_reach() {
        let mut view = View::default();
        view.pan((5000.0, 5000.0));
        view.clamp(PAGE, AREA);
        assert_near(view.offset, (0.0, 0.0));

        // Too high now, but still narrower than the window: it only moves up and down.
        view.zoom_at((400.0, 300.0), 1.5, AREA);
        view.pan((50.0, 50.0));
        view.clamp(PAGE, AREA);
        assert_near(view.offset, (0.0, 50.0));

        let mut view = View::default();
        view.zoom_at((400.0, 300.0), 4.0, AREA);
        assert!(view.overflows(PAGE, AREA));
        view.pan((5000.0, -5000.0));
        view.clamp(PAGE, AREA);
        let b = view.bounds(PAGE, AREA);
        assert_near((b.x, b.y + b.h), (0.0, 600.0));
    }
}
