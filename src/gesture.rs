//! Turns raw touch contacts into gestures.

use crate::view::Point;

/// Fingers never turn exactly in parallel, so pinching only rotates past this angle.
const ROTATION_THRESHOLD: f32 = 0.26;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    None,
    Tap(Point),
    /// One finger moved by this distance.
    Drag(Point),
    /// The only finger was lifted after moving by this distance in total.
    DragEnd(Point),
    /// Two fingers moved: first zoom and rotate around `at`, then move by `pan`.
    Pinch {
        at: Point,
        zoom: f32,
        angle: f32,
        pan: Point,
    },
    PinchEnd,
    /// A finger was held still. It stays the loupe until it is lifted.
    Loupe(Point),
    LoupeEnd,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State {
    #[default]
    Idle,
    /// One finger is down and has not moved noticeably.
    Pressed,
    Dragging,
    Pinching,
    /// Fingers are left over from a pinch. They do nothing until all are lifted.
    Leftover,
    Loupe,
}

#[derive(Default)]
pub struct Touch {
    contacts: Vec<(u32, Point)>,
    start: Point,
    state: State,
    /// Rotation seen in this pinch, until it passes the threshold.
    held_back: f32,
    is_rotating: bool,
}

fn minus(a: Point, b: Point) -> Point {
    (a.0 - b.0, a.1 - b.1)
}

fn length(p: Point) -> f32 {
    p.0.hypot(p.1)
}

impl Touch {
    /// Whether a finger is waiting to become a tap, a drag or a loupe.
    pub fn is_pressed(&self) -> bool {
        self.state == State::Pressed
    }

    pub fn is_active(&self) -> bool {
        self.state != State::Idle
    }

    pub fn down(&mut self, id: u32, at: Point) {
        self.contacts.retain(|c| c.0 != id);
        self.contacts.push((id, at));
        match self.contacts.len() {
            1 => {
                self.start = at;
                self.state = State::Pressed;
            }
            2 if matches!(self.state, State::Pressed | State::Dragging) => {
                self.state = State::Pinching;
                self.held_back = 0.0;
                self.is_rotating = false;
            }
            _ => {}
        }
    }

    /// `slop` is how far a finger may stray and still count as not moving.
    pub fn moved(&mut self, id: u32, at: Point, slop: f32) -> Action {
        let Some(index) = self.contacts.iter().position(|c| c.0 == id) else {
            return Action::None;
        };
        let before = self.contacts[index].1;
        match self.state {
            State::Pressed => {
                let distance = minus(at, self.start);
                if length(distance) <= slop {
                    return Action::None;
                }
                self.state = State::Dragging;
                self.contacts[index].1 = at;
                Action::Drag(distance)
            }
            State::Dragging => {
                self.contacts[index].1 = at;
                Action::Drag(minus(at, before))
            }
            State::Pinching if index < 2 => {
                let (a, b) = (self.contacts[0].1, self.contacts[1].1);
                self.contacts[index].1 = at;
                self.pinch((a, b), (self.contacts[0].1, self.contacts[1].1))
            }
            State::Loupe if index == 0 => {
                self.contacts[index].1 = at;
                Action::Loupe(at)
            }
            _ => Action::None,
        }
    }

    fn pinch(&mut self, old: (Point, Point), new: (Point, Point)) -> Action {
        let middle = |(a, b): (Point, Point)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let (from, to) = (minus(old.1, old.0), minus(new.1, new.0));
        // Fingers this close together give no usable direction.
        let is_usable = length(from) > 1.0 && length(to) > 1.0;
        let (mut zoom, mut angle) = (1.0, 0.0);
        if is_usable {
            zoom = length(to) / length(from);
            angle = (from.0 * to.1 - from.1 * to.0).atan2(from.0 * to.0 + from.1 * to.1);
        }
        if !self.is_rotating {
            self.held_back += angle;
            self.is_rotating = self.held_back.abs() > ROTATION_THRESHOLD;
            angle = 0.0;
        }
        Action::Pinch { at: middle(old), zoom, angle, pan: minus(middle(new), middle(old)) }
    }

    pub fn up(&mut self, id: u32) -> Action {
        let Some(index) = self.contacts.iter().position(|c| c.0 == id) else {
            return Action::None;
        };
        let (_, at) = self.contacts.remove(index);
        let action = match self.state {
            State::Pressed => Action::Tap(self.start),
            State::Dragging => Action::DragEnd(minus(at, self.start)),
            State::Pinching if index < 2 => {
                self.state = State::Leftover;
                Action::PinchEnd
            }
            State::Loupe if index == 0 => {
                self.state = State::Leftover;
                Action::LoupeEnd
            }
            _ => Action::None,
        };
        if self.contacts.is_empty() {
            self.state = State::Idle;
        }
        action
    }

    /// Called when a finger has been down for a while.
    pub fn held(&mut self) -> Action {
        if self.state != State::Pressed {
            return Action::None;
        }
        self.state = State::Loupe;
        Action::Loupe(self.start)
    }

    /// Forgets all contacts, for example when Windows takes the touch input away.
    pub fn cancel(&mut self) -> Action {
        self.contacts.clear();
        match std::mem::take(&mut self.state) {
            State::Loupe => Action::LoupeEnd,
            State::Pinching => Action::PinchEnd,
            _ => Action::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLOP: f32 = 10.0;

    #[test]
    fn a_short_touch_is_a_tap() {
        let mut touch = Touch::default();
        touch.down(1, (100.0, 100.0));
        assert!(touch.is_pressed());
        assert_eq!(touch.moved(1, (105.0, 103.0), SLOP), Action::None);
        assert_eq!(touch.up(1), Action::Tap((100.0, 100.0)));
        assert!(!touch.is_active());
    }

    #[test]
    fn drags_report_every_step_and_the_total() {
        let mut touch = Touch::default();
        touch.down(1, (100.0, 100.0));
        assert_eq!(touch.moved(1, (120.0, 100.0), SLOP), Action::Drag((20.0, 0.0)));
        assert_eq!(touch.moved(1, (125.0, 90.0), SLOP), Action::Drag((5.0, -10.0)));
        assert_eq!(touch.held(), Action::None);
        assert_eq!(touch.up(1), Action::DragEnd((25.0, -10.0)));
    }

    #[test]
    fn two_fingers_zoom_around_their_middle() {
        let mut touch = Touch::default();
        touch.down(1, (100.0, 100.0));
        touch.down(2, (200.0, 100.0));
        let action = touch.moved(2, (300.0, 100.0), SLOP);
        let expected =
            Action::Pinch { at: (150.0, 100.0), zoom: 2.0, angle: 0.0, pan: (50.0, 0.0) };
        assert_eq!(action, expected);
        assert_eq!(touch.up(1), Action::PinchEnd);
        // The other finger must not cause a tap or a swipe.
        assert_eq!(touch.moved(2, (0.0, 0.0), SLOP), Action::None);
        assert_eq!(touch.up(2), Action::None);
        assert!(!touch.is_active());
    }

    #[test]
    fn pinching_rotates_only_past_the_threshold() {
        let mut touch = Touch::default();
        touch.down(1, (0.0, 0.0));
        touch.down(2, (100.0, 0.0));
        let mut turn_to = |degrees: f32| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            match touch.moved(2, (100.0 * cos, 100.0 * sin), SLOP) {
                Action::Pinch { angle, .. } => angle.to_degrees(),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(turn_to(8.0), 0.0);
        assert_eq!(turn_to(16.0), 0.0);
        assert!((turn_to(20.0) - 4.0).abs() < 0.01);
    }

    #[test]
    fn holding_starts_the_loupe() {
        let mut touch = Touch::default();
        touch.down(1, (50.0, 60.0));
        assert_eq!(touch.held(), Action::Loupe((50.0, 60.0)));
        assert_eq!(touch.moved(1, (51.0, 60.0), SLOP), Action::Loupe((51.0, 60.0)));
        touch.down(2, (0.0, 0.0));
        assert_eq!(touch.moved(2, (9.0, 9.0), SLOP), Action::None);
        assert_eq!(touch.up(1), Action::LoupeEnd);
        assert_eq!(touch.up(2), Action::None);
        assert!(!touch.is_active());
    }

    #[test]
    fn cancelling_ends_what_was_going_on() {
        let mut touch = Touch::default();
        touch.down(1, (0.0, 0.0));
        assert_eq!(touch.cancel(), Action::None);
        touch.down(1, (0.0, 0.0));
        touch.held();
        assert_eq!(touch.cancel(), Action::LoupeEnd);
        assert_eq!(touch.up(1), Action::None);
    }
}
