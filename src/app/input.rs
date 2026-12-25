//! Mouse, touch and keyboard input.

use super::*;
use crate::gesture::Action;
use crate::layout::Rect;
use crate::view::Point;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_RBUTTON, MK_SHIFT};
use windows::Win32::UI::Input::Pointer::GetPointerType;

/// How long a press has to last to open the loupe.
const HOLD_MS: u32 = 500;
/// The zoom of one wheel notch or key press.
pub const ZOOM_STEP: f32 = 1.25;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Press {
    #[default]
    None,
    /// The button is down, and it is still open what this becomes.
    Click,
    Slider,
    Move,
    Rotate,
    Zoom,
    Loupe,
}

#[derive(Default)]
pub struct Mouse {
    press: Press,
    is_left: bool,
    start: Point,
    last: Point,
    /// The wheel was used while the right button was down, so releasing it does nothing.
    right_used: bool,
    wheel: i32,
}

impl Mouse {
    pub fn is_pressed(&self) -> bool {
        self.press != Press::None
    }

    pub fn is_on_slider(&self) -> bool {
        self.press == Press::Slider
    }
}

/// How far a click or a tap may stray, in pixels.
fn slop(hwnd: HWND) -> f32 {
    6.0 * dpi_scale(hwnd)
}

fn point(lparam: LPARAM) -> Point {
    // The coordinates are signed: a captured mouse can be left of or above the window.
    (lparam.0 as i16 as f32, (lparam.0 >> 16) as i16 as f32)
}

/// Some messages give the position on the screen instead of in the window.
fn point_from_screen(hwnd: HWND, lparam: LPARAM) -> Point {
    let (x, y) = point(lparam);
    let mut p = POINT { x: x as i32, y: y as i32 };
    let _ = unsafe { ScreenToClient(hwnd, &mut p) };
    (p.x as f32, p.y as f32)
}

fn start_hold(hwnd: HWND) {
    unsafe { SetTimer(Some(hwnd), TIMER_HOLD, HOLD_MS, None) };
}

fn stop_hold(hwnd: HWND) {
    // Fails if the timer is not running, which is fine.
    let _ = unsafe { KillTimer(Some(hwnd), TIMER_HOLD) };
}

fn is_on_shelf_button(at: Point) -> bool {
    with_app(|app| app.layout().shelf_button.contains(at.0, at.1)) == Some(true)
}

pub fn button_down(hwnd: HWND, lparam: LPARAM, is_left: bool) {
    let at = point(lparam);
    if is_left && is_on_shelf_button(at) {
        command(hwnd, menu::BOOKSHELF);
        return;
    }
    let press = with_app(|app| {
        if app.mouse.is_pressed() {
            return Press::None;
        }
        let on_slider =
            is_left && app.is_slider_visible() && app.layout().slider.contains(at.0, at.1);
        let press = if on_slider { Press::Slider } else { Press::Click };
        app.mouse = Mouse { press, is_left, start: at, last: at, ..std::mem::take(&mut app.mouse) };
        press
    });
    match press {
        Some(Press::Slider) => {
            unsafe { SetCapture(hwnd) };
            drag_slider(hwnd, at.0);
        }
        Some(Press::Click) => {
            unsafe { SetCapture(hwnd) };
            if is_left {
                start_hold(hwnd);
            }
        }
        _ => {}
    }
}

pub fn mouse_moved(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let at = point(lparam);
    let slop = slop(hwnd);
    let press = with_app(|app| {
        app.hover(at);
        let mouse = &mut app.mouse;
        let distance = (at.0 - mouse.start.0).hypot(at.1 - mouse.start.1);
        if mouse.press == Press::Click && distance > slop {
            let held = |key: u32| wparam.0 as u32 & key != 0;
            mouse.press = if held(MK_SHIFT.0) {
                Press::Rotate
            } else if held(MK_CONTROL.0) {
                Press::Zoom
            } else {
                Press::Move
            };
        }
        let (start, last) = (mouse.start, std::mem::replace(&mut mouse.last, at));
        match mouse.press {
            Press::Move => app.change_view(|view, _, _| view.pan((at.0 - last.0, at.1 - last.1))),
            Press::Rotate => app.change_view(|view, _, area| {
                let center = (area.x + area.w / 2.0, area.y + area.h / 2.0);
                let angle = |p: Point| (p.1 - center.1).atan2(p.0 - center.0);
                view.rotate_at(center, angle(at) - angle(last), area);
            }),
            Press::Zoom => app.change_view(|view, _, area| {
                view.zoom_at(start, ((last.1 - at.1) / 150.0).exp(), area);
            }),
            Press::Loupe => app.set_loupe(Some(at)),
            _ => {}
        }
        app.mouse.press
    });
    match press {
        Some(Press::Slider) => drag_slider(hwnd, at.0),
        Some(Press::Move | Press::Rotate | Press::Zoom) => stop_hold(hwnd),
        _ => {}
    }
}

pub fn button_up(hwnd: HWND, is_left: bool) {
    let press = with_app(|app| {
        if app.mouse.is_left != is_left {
            return Press::None;
        }
        app.release_mouse()
    });
    if matches!(press, None | Some(Press::None)) {
        return;
    }
    stop_hold(hwnd);
    let _ = unsafe { ReleaseCapture() };
    if press == Some(Press::Click) && is_left && !with_video(hwnd, |video| video.toggle()) {
        command(hwnd, menu::NEXT);
    }
}

pub fn capture_lost(hwnd: HWND) {
    stop_hold(hwnd);
    with_app(App::release_mouse);
}

pub fn right_down() {
    with_app(|app| app.mouse.right_used = false);
}

pub fn right_up(hwnd: HWND) {
    if with_app(|app| std::mem::take(&mut app.mouse.right_used)) == Some(false) {
        command(hwnd, menu::PREV);
    }
}

pub fn wheel(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let at = point_from_screen(hwnd, lparam);
    let delta = (wparam.0 >> 16) as i16 as i32;
    let held = |key: u32| wparam.0 as u32 & key != 0;
    let notches = with_app(|app| {
        if held(MK_RBUTTON.0) || held(MK_CONTROL.0) {
            app.mouse.right_used = held(MK_RBUTTON.0);
            let factor = ZOOM_STEP.powf(delta as f32 / WHEEL_DELTA as f32);
            app.change_view(|view, _, area| view.zoom_at(at, factor, area));
            return 0;
        }
        // Precision touchpads send fractions of a notch, so add them up.
        app.mouse.wheel += delta;
        let notches = app.mouse.wheel / WHEEL_DELTA as i32;
        app.mouse.wheel -= notches * WHEEL_DELTA as i32;
        if app.loupe.is_some() {
            app.loupe_zoom = (app.loupe_zoom + notches as f32).clamp(2.0, 10.0);
            app.set_loupe(app.loupe);
            return 0;
        }
        notches
    });
    let notches = notches.unwrap_or(0);
    if notches != 0 && with_video(hwnd, |video| video.change_volume(notches as f64 * 0.1)) {
        return;
    }
    for _ in 0..notches.abs() {
        command(hwnd, if notches > 0 { menu::PREV } else { menu::NEXT });
    }
}

/// A press has lasted long enough to become the loupe.
pub fn held(hwnd: HWND) {
    stop_hold(hwnd);
    let action = with_app(|app| {
        if app.mouse.press == Press::Click {
            app.mouse.press = Press::Loupe;
            app.set_loupe(Some(app.mouse.last));
        }
        app.touch.held()
    });
    perform(hwnd, action.unwrap_or(Action::None));
}

/// Handles touch and pen input. Returns false for other pointers, which Windows then turns
/// into mouse messages.
pub fn pointer(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
    let id = wparam.0 as u32 & 0xffff;
    let mut kind = POINTER_INPUT_TYPE::default();
    let known = unsafe { GetPointerType(id, &mut kind) }.is_ok();
    if !known || !matches!(kind, PT_TOUCH | PT_PEN) {
        return false;
    }
    let at = point_from_screen(hwnd, lparam);
    let slop = slop(hwnd);
    // The rest of this touch is ignored, because its start was never registered.
    if msg == WM_POINTERDOWN && is_on_shelf_button(at) {
        command(hwnd, menu::BOOKSHELF);
        return true;
    }
    let result = with_app(|app| {
        if msg == WM_POINTERDOWN && !app.touch.is_active() && app.touch_on_slider.is_none() {
            let on_slider = app.is_slider_visible() && app.layout().slider.contains(at.0, at.1);
            app.touch_on_slider = on_slider.then_some(id);
        }
        if app.touch_on_slider == Some(id) {
            if matches!(msg, WM_POINTERUP | WM_POINTERCAPTURECHANGED) {
                app.touch_on_slider = None;
            }
            return (Action::None, true);
        }
        let action = match msg {
            WM_POINTERDOWN => {
                app.touch.down(id, at);
                Action::None
            }
            WM_POINTERUPDATE => app.touch.moved(id, at, slop),
            WM_POINTERUP => app.touch.up(id),
            _ => app.touch.cancel(),
        };
        (action, false)
    });
    let Some((action, on_slider)) = result else { return true };
    if on_slider {
        if msg != WM_POINTERCAPTURECHANGED {
            drag_slider(hwnd, at.0);
        }
        return true;
    }
    if with_app(|app| app.touch.is_pressed()) != Some(true) {
        if with_app(|app| app.mouse.is_pressed()) != Some(true) {
            stop_hold(hwnd);
        }
    } else if msg == WM_POINTERDOWN {
        start_hold(hwnd);
    }
    perform(hwnd, action);
    true
}

fn perform(hwnd: HWND, action: Action) {
    let id = with_app(|app| app.perform(action)).flatten();
    if let Some(id) = id {
        command(hwnd, id);
    }
}

impl App {
    /// Shows the slider in fullscreen while the mouse is over it.
    fn hover(&mut self, at: Point) {
        let hovered = self.layout().slider.contains(at.0, at.1);
        let changed = std::mem::replace(&mut self.slider_hovered, hovered) != hovered;
        if changed && self.fullscreen.is_some() {
            redraw(self.hwnd);
        }
    }

    fn release_mouse(&mut self) -> Press {
        let press = std::mem::take(&mut self.mouse.press);
        match press {
            Press::Loupe => self.set_loupe(None),
            Press::Rotate => self.change_view(|view, _, _| view.snap()),
            Press::Slider => redraw(self.hwnd),
            _ => {}
        }
        press
    }

    /// Carries out a touch gesture. Returns a command to run afterwards.
    fn perform(&mut self, action: Action) -> Option<u32> {
        // The side on which the next page lies depends on the reading direction.
        let right_to_left = self.reader.settings.right_to_left;
        let page_at_left = |left: bool| if left == right_to_left { menu::NEXT } else { menu::PREV };
        match action {
            Action::None => {}
            Action::Tap(_) if self.video.is_some() => {
                let was_playing = self.video.as_ref().is_some_and(Video::is_playing);
                self.video.iter().for_each(Video::toggle);
                // Without a mouse, this is the way to the slider in fullscreen.
                self.slider_pinned = was_playing;
                redraw(self.hwnd);
            }
            Action::Tap((x, _)) => {
                let Rect { w, .. } = self.layout().image;
                if x < w / 3.0 {
                    return Some(page_at_left(true));
                } else if x > w * 2.0 / 3.0 {
                    return Some(page_at_left(false));
                } else if self.fullscreen.is_some() {
                    self.slider_pinned = !self.slider_pinned;
                    redraw(self.hwnd);
                }
            }
            Action::Drag(by) => {
                if self.overflows() {
                    self.change_view(|view, _, _| view.pan(by));
                }
            }
            Action::DragEnd((x, y)) => {
                let is_swipe = x.abs() > 50.0 * dpi_scale(self.hwnd) && x.abs() > y.abs() * 1.5;
                if is_swipe && !self.overflows() {
                    // Moving the finger to the right pulls in the page from the left.
                    return Some(page_at_left(x > 0.0));
                }
            }
            Action::Pinch { at, zoom, angle, pan } => self.change_view(|view, _, area| {
                view.zoom_at(at, zoom, area);
                view.rotate_at(at, angle, area);
                view.pan(pan);
            }),
            Action::PinchEnd => self.change_view(|view, _, _| view.snap()),
            Action::Loupe(at) => self.set_loupe(Some(at)),
            Action::LoupeEnd => self.set_loupe(None),
        }
        None
    }
}

/// Passes on a key that was pressed in the bookshelf, unless its controls need it.
/// Returns whether it was used.
pub fn key_from_panel(hwnd: HWND, control: HWND, pressed: VIRTUAL_KEY) -> bool {
    let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
    if pressed == VK_ESCAPE {
        let _ = unsafe { SetFocus(Some(hwnd)) };
        return true;
    }
    let is_ours = if ctrl {
        matches!(pressed, VK_O | VK_1 | VK_2 | VK_0 | VK_L | VK_R)
    } else {
        matches!(pressed, VK_F5 | VK_F11) || (pressed == VK_B && !panel::is_search(control))
    };
    if is_ours {
        key(hwnd, pressed);
    }
    is_ours
}

/// The default keys follow NeeView where it has any.
pub fn key(hwnd: HWND, key: VIRTUAL_KEY) {
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
    let (ctrl, shift) = (down(VK_CONTROL), down(VK_SHIFT));
    let state = with_app(|app| {
        (app.reader.settings.right_to_left, app.fullscreen.is_some(), app.slideshow)
    });
    let Some((right_to_left, fullscreen, slideshow)) = state else { return };
    let used_by_video = matches!(key, VK_LEFT | VK_RIGHT | VK_SPACE)
        && with_video(hwnd, |video| match key {
            VK_LEFT => video.skip(-5.0),
            VK_RIGHT => video.skip(5.0),
            _ => video.toggle(),
        });
    if used_by_video {
        return;
    }
    let id = match key {
        VK_LEFT | VK_RIGHT => match ((key == VK_LEFT) == right_to_left, ctrl) {
            (true, false) if shift => menu::NEXT_ONE,
            (true, false) => menu::NEXT,
            (true, true) => menu::LAST,
            (false, false) if shift => menu::PREV_ONE,
            (false, false) => menu::PREV,
            (false, true) => menu::FIRST,
        },
        VK_UP => menu::PREV_BOOK,
        VK_DOWN => menu::NEXT_BOOK,
        VK_B if !ctrl => menu::BOOKSHELF,
        VK_F5 => menu::SLIDESHOW,
        VK_F11 => menu::FULLSCREEN,
        VK_ESCAPE if slideshow => menu::SLIDESHOW,
        VK_ESCAPE if fullscreen => menu::FULLSCREEN,
        VK_O if ctrl && shift => menu::OPEN_FOLDER,
        _ if !ctrl => return,
        VK_O => menu::OPEN,
        VK_1 => menu::ONE_PAGE,
        VK_2 => menu::TWO_PAGES,
        VK_0 | VK_NUMPAD0 => menu::RESET_VIEW,
        VK_OEM_PLUS | VK_ADD => menu::ZOOM_IN,
        VK_OEM_MINUS | VK_SUBTRACT => menu::ZOOM_OUT,
        VK_L => menu::ROTATE_LEFT,
        VK_R => menu::ROTATE_RIGHT,
        _ => return,
    };
    command(hwnd, id);
}
