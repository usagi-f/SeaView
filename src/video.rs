//! Video playback with Media Foundation, in a window of its own on top of the canvas.

use std::path::Path;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{
    BLACK_BRUSH, BeginPaint, EndPaint, FillRect, GetStockObject, HBRUSH, PAINTSTRUCT,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BSTR, HRESULT, Interface, PCSTR, Result, implement, s, w};

/// Posted to the canvas on every event of a video: the event, and the ID of the video.
pub const WM_VIDEO: u32 = WM_APP + 3;

/// The positions on the slider, which is made for pages.
const STEPS: usize = 10_000;

/// Passes events, which arrive on other threads, on to the canvas.
#[implement(IMFMediaEngineNotify)]
struct Notify {
    canvas: usize,
    id: isize,
}

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, _: usize, _: u32) -> Result<()> {
        let canvas = HWND(self.canvas as *mut _);
        unsafe { PostMessageW(Some(canvas), WM_VIDEO, WPARAM(event as usize), LPARAM(self.id)) }
    }
}

pub struct Video {
    pub id: isize,
    engine: IMFMediaEngineEx,
    window: HWND,
    place: RECT,
    /// Shown instead of the time for a moment.
    volume_shown_at: Option<Instant>,
}

/// Starts Media Foundation and creates a set of attributes.
///
/// The library is loaded here instead of being linked, so that it does not slow down the start
/// of the program, and because some editions of Windows come without it.
fn attributes() -> Result<IMFAttributes> {
    type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
    type CreateAttributes = unsafe extern "system" fn(*mut Option<IMFAttributes>, u32) -> HRESULT;
    unsafe {
        let library = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let find = |name: PCSTR| GetProcAddress(library, name).ok_or(E_NOTIMPL);
        let startup: Startup = std::mem::transmute(find(s!("MFStartup"))?);
        let create: CreateAttributes = std::mem::transmute(find(s!("MFCreateAttributes"))?);
        startup(MF_VERSION, MFSTARTUP_FULL).ok()?;
        let mut attributes = None;
        create(&mut attributes, 2).ok()?;
        attributes.ok_or(E_FAIL.into())
    }
}

impl Video {
    /// Opens a video and starts to play it as soon as it is ready.
    pub fn open(canvas: HWND, path: &Path, id: isize) -> Result<Self> {
        unsafe {
            let attributes = attributes()?;
            let window = create_window(canvas)?;
            let open = || -> Result<IMFMediaEngineEx> {
                let notify: IMFMediaEngineNotify = Notify { canvas: canvas.0 as usize, id }.into();
                attributes.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
                attributes.SetUINT64(&MF_MEDIA_ENGINE_PLAYBACK_HWND, window.0 as u64)?;
                let factory: IMFMediaEngineClassFactory =
                    CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
                let engine: IMFMediaEngineEx = factory.CreateInstance(0, &attributes)?.cast()?;
                engine.SetAutoPlay(true)?;
                engine.SetSource(&BSTR::from_wide(&windows::core::HSTRING::from(path)))?;
                Ok(engine)
            };
            match open() {
                Ok(engine) => {
                    let place = RECT::default();
                    Ok(Self { id, engine, window, place, volume_shown_at: None })
                }
                Err(error) => {
                    let _ = DestroyWindow(window);
                    Err(error)
                }
            }
        }
    }

    /// Puts the video at a place on the canvas. It keeps its proportions in there.
    pub fn put(&mut self, place: RECT) {
        if self.place == place {
            return;
        }
        self.place = place;
        let (width, height) = (place.right - place.left, place.bottom - place.top);
        let all = RECT { left: 0, top: 0, right: width, bottom: height };
        unsafe {
            let _ = MoveWindow(self.window, place.left, place.top, width, height, true);
            // Fails while there is no picture yet. The first one is drawn at the right size.
            let _ = self.engine.UpdateVideoStream(None, Some(&all), None);
        }
    }

    pub fn is_playing(&self) -> bool {
        unsafe { !self.engine.IsPaused().as_bool() && !self.engine.IsEnded().as_bool() }
    }

    /// Pauses or goes on. A video that has ended starts again.
    pub fn toggle(&self) {
        let _ = unsafe { if self.is_playing() { self.engine.Pause() } else { self.engine.Play() } };
    }

    /// The length in seconds, or 0 while it is unknown.
    fn duration(&self) -> f64 {
        let duration = unsafe { self.engine.GetDuration() };
        if duration.is_finite() { duration.max(0.0) } else { 0.0 }
    }

    fn time(&self) -> f64 {
        unsafe { self.engine.GetCurrentTime() }
    }

    fn seek(&self, time: f64) {
        let _ = unsafe { self.engine.SetCurrentTime(time.clamp(0.0, self.duration())) };
    }

    pub fn skip(&self, seconds: f64) {
        self.seek(self.time() + seconds);
    }

    pub fn change_volume(&mut self, by: f64) {
        let volume = unsafe { self.engine.GetVolume() } + by;
        let _ = unsafe { self.engine.SetVolume(volume.clamp(0.0, 1.0)) };
        self.volume_shown_at = Some(Instant::now());
    }

    /// Goes to a position on the slider, see `position`.
    pub fn go_to(&self, position: usize) {
        self.seek(self.duration() * position as f64 / STEPS as f64);
    }

    /// The position on the slider, their number, and the text next to it.
    pub fn position(&self) -> (usize, usize, String) {
        let (time, duration) = (self.time(), self.duration());
        let position = if duration > 0.0 { time / duration * STEPS as f64 } else { 0.0 };
        let is_volume_shown =
            self.volume_shown_at.is_some_and(|at| at.elapsed() < Duration::from_secs(1));
        let label = if is_volume_shown {
            format!("♪ {:.0}%", unsafe { self.engine.GetVolume() } * 100.0)
        } else {
            format!("{} / {}", clock(time), clock(duration))
        };
        ((position as usize).min(STEPS), STEPS + 1, label)
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        unsafe {
            let _ = self.engine.Shutdown();
            let _ = DestroyWindow(self.window);
        }
    }
}

fn clock(seconds: f64) -> String {
    let seconds = seconds as u64;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

fn create_window(canvas: HWND) -> Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(video_proc),
            hInstance: instance,
            lpszClassName: w!("SeaViewVideo"),
            ..Default::default()
        };
        // Fails from the second video on, because the class exists by then.
        RegisterClassW(&class);
        let style = WS_CHILD | WS_VISIBLE;
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.lpszClassName,
            None,
            style,
            0,
            0,
            0,
            0,
            Some(canvas),
            None,
            Some(instance),
            None,
        )
    }
}

extern "system" fn video_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        // Leaves the mouse and touch to the canvas below.
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe {
                let dc = BeginPaint(hwnd, &mut ps);
                FillRect(dc, &ps.rcPaint, HBRUSH(GetStockObject(BLACK_BRUSH).0));
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_times() {
        assert_eq!(clock(5.9), "0:05");
        assert_eq!(clock(754.0), "12:34");
        assert_eq!(clock(3725.0), "1:02:05");
    }
}
