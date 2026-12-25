//! The main window: input and painting.

use crate::archive;
use crate::bench::Bench;
use crate::book::{Book, Page, is_archive, neighbor};
use crate::i18n::Lang;
use crate::layout::{Layout, place};
use crate::loader::{Loader, WM_LOADED};
use crate::menu::{self, language};
use crate::reader::{Reader, Status};
use crate::render::{Renderer, Scene};
use crate::settings::Settings;
use crate::{sevenzip, temp};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow, PAINTSTRUCT,
};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

const FILE_FILTER: PCWSTR = w!(
    "*.bmp;*.dib;*.jpg;*.jpeg;*.jpe;*.jfif;*.gif;*.tif;*.tiff;*.png;*.ico;*.zip;*.cbz;*.rar;*.cbr;*.7z;*.cb7;*.lzh;*.lha"
);

/// Posted to the window when the thread that lists an archive has sent something.
const WM_LISTED: u32 = WM_APP + 2;

/// Sent by the thread that lists an archive.
enum Listed {
    Pages(Vec<Page>),
    Finished { ok: bool },
}

struct App {
    hwnd: HWND,
    reader: Reader,
    listed_tx: Sender<(u64, Listed)>,
    listed_rx: Receiver<(u64, Listed)>,
    renderer: Renderer,
    /// Identifies the pixels that the renderer holds: book, page, width and height.
    uploaded: Vec<(u64, usize, u32, u32)>,
    dragging_slider: bool,
    /// In fullscreen the slider appears while the mouse is over it.
    slider_hovered: bool,
    wheel: i32,
    /// The window placement to go back to, while in fullscreen.
    fullscreen: Option<WINDOWPLACEMENT>,
    bench: Option<Bench>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `f` on the app. Win32 calls that send messages back to the window must be made
/// outside of `f`; such nested messages find the app borrowed and are skipped here.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|app| app.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Runs the viewer until its window is closed. Returns the exit code.
pub fn run() -> Result<i32> {
    let mut args = std::env::args_os().skip(1);
    let (mut path, mut report) = (None, None);
    while let Some(arg) = args.next() {
        if arg == "--bench" {
            report = args.next().map(PathBuf::from);
        } else {
            path = Some(PathBuf::from(arg));
        }
    }

    unsafe {
        // Fails only if the awareness was already set, for example by a manifest.
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;

        let settings = Settings::load();
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("SeaViewMain"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let hwnd = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            class.lpszClassName,
            w!("SeaView"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            None,
            Some(menu::build(&settings)?),
            Some(instance),
            None,
        )?;

        let (listed_tx, listed_rx) = channel();
        let mut app = App {
            hwnd,
            reader: Reader::new(Loader::new(hwnd), settings),
            listed_tx,
            listed_rx,
            renderer: Renderer::new()?,
            uploaded: Vec::new(),
            dragging_slider: false,
            slider_hovered: false,
            wheel: 0,
            fullscreen: None,
            bench: report.map(Bench::new),
        };
        app.resize();
        APP.set(Some(app));
        if let Some(path) = path {
            open(hwnd, &path);
        }
        let _ = ShowWindow(hwnd, SW_SHOWDEFAULT);

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        // Release COM objects before the thread's destructors run.
        APP.set(None);
        temp::wait_until_removed();
        Ok(message.wParam.0 as i32)
    }
}

fn client_size(hwnd: HWND) -> (u32, u32) {
    let mut r = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut r) };
    (r.right.max(1) as u32, r.bottom.max(1) as u32)
}

fn dpi_scale(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0
}

fn redraw(hwnd: HWND) {
    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
}

impl App {
    fn layout(&self) -> Layout {
        let (width, height) = client_size(self.hwnd);
        Layout::new(
            width as f32,
            height as f32,
            dpi_scale(self.hwnd),
            self.fullscreen.is_some(),
            self.reader.settings.right_to_left,
        )
    }

    fn resize(&mut self) {
        let (width, height) = client_size(self.hwnd);
        self.renderer.resize(width, height);
        let area = self.layout().image;
        self.reader.resize((area.w as u32, area.h as u32));
    }

    fn receive_listing(&mut self) {
        while let Ok((book, listed)) = self.listed_rx.try_recv() {
            match listed {
                Listed::Pages(pages) => self.reader.add_pages(book, pages),
                Listed::Finished { ok } => self.reader.finish_listing(book, ok),
            }
        }
    }

    fn title(&self) -> String {
        let book = self.reader.book();
        match book.pages.get(self.reader.current()) {
            Some(page) => {
                let location = book
                    .location
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy();
                format!("{} - {location} - SeaView", page.name)
            }
            None => "SeaView".into(),
        }
    }

    /// Hands the shown pages to the renderer, unless it already has them.
    fn upload(&mut self) {
        let book = self.reader.book_id();
        let key = |(page, p): (usize, &crate::decode::Pixels)| (book, page, p.width, p.height);
        let shown: Vec<_> = self.reader.pixels().map(key).collect();
        if shown != self.uploaded {
            let pixels: Vec<_> = self.reader.pixels().map(|(_, p)| p).collect();
            if self.renderer.set_images(&pixels).is_err() {
                self.reader.status = Status::Broken;
            }
            self.uploaded = shown;
        }
    }

    /// The page to mark on the slider, and the text next to it.
    fn position(&self) -> (usize, String) {
        let (shown, count) = (self.reader.shown(), self.reader.count());
        if !self.reader.is_settled() {
            let page = self.reader.current();
            return (page, format!("{} / {count}", page + 1));
        }
        // The slider reaches its end with the last page, also when that is on a spread.
        let marked = if shown.end == count {
            count - 1
        } else {
            shown.start
        };
        if shown.len() > 1 {
            (
                marked,
                format!("{}-{} / {count}", shown.start + 1, shown.end),
            )
        } else {
            (marked, format!("{} / {count}", shown.end))
        }
    }

    fn paint(&mut self) {
        let (width, height) = client_size(self.hwnd);
        match self.renderer.prepare(self.hwnd, width, height) {
            Ok(true) => self.uploaded.clear(),
            Ok(false) => {}
            Err(_) => return,
        }
        self.upload();
        let t = language(&self.reader.settings).text();
        let message = match self.reader.status {
            Status::Empty => Some(t.hint),
            Status::Loading => Some(t.loading),
            Status::Pages => None,
            Status::Broken => Some(t.decode_failed),
            Status::NoImages => Some(t.no_images),
            Status::OpenFailed => Some(t.open_failed),
            Status::No7z => Some(t.no_7z),
        };
        let layout = self.layout();
        let right_to_left = self.reader.settings.right_to_left;
        let (marked, label) = self.position();
        let scene = Scene {
            layout,
            scale: dpi_scale(self.hwnd),
            message,
            places: &place(&self.reader.sizes(), layout.image, right_to_left),
            show_slider: self.is_slider_visible(),
            page: (marked, self.reader.count()),
            label: &label,
        };
        if let Ok(false) = self.renderer.draw(&scene) {
            redraw(self.hwnd);
        }
    }

    fn is_slider_visible(&self) -> bool {
        self.fullscreen.is_none() || self.slider_hovered || self.dragging_slider
    }

    /// Advances the benchmark after a frame. Returns whether to turn the page.
    fn bench_step(&mut self) -> bool {
        let Some(bench) = &mut self.bench else {
            return false;
        };
        let reader = &self.reader;
        if reader.is_settled() {
            bench.page_shown(reader.shown(), reader.status == Status::Pages);
            if reader.shown().end < reader.count() {
                bench.page_requested();
                return true;
            }
            if reader.book().is_listing {
                return false;
            }
        } else if matches!(
            reader.status,
            Status::Empty | Status::Loading | Status::Pages
        ) {
            return false;
        } else {
            bench.page_shown(0..0, false);
        }
        let failed = self
            .bench
            .take()
            .is_some_and(|mut bench| bench.finish().is_err());
        unsafe { PostQuitMessage(i32::from(failed)) };
        false
    }
}

fn open(hwnd: HWND, path: &Path) {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
    with_app(|app| {
        if is_archive(&path) && path.is_file() {
            open_archive(app, path);
            return;
        }
        match Book::open_folder(&path) {
            Ok((book, start)) => app.reader.open(book, start, Status::NoImages),
            // Keep the location, so that the next and previous book can still be found.
            Err(_) => {
                let book = Book {
                    location: path,
                    ..Book::default()
                };
                app.reader.open(book, 0, Status::OpenFailed);
            }
        }
    });
    page_changed(hwnd);
}

fn open_archive(app: &mut App, path: PathBuf) {
    let is_available = sevenzip::is_available();
    let book = Book {
        location: path.clone(),
        is_listing: is_available,
        ..Book::default()
    };
    if !is_available {
        app.reader.open(book, 0, Status::No7z);
        return;
    }
    let cancelled = book.cancel.0.clone();
    app.reader.open(book, 0, Status::Loading);

    let (id, tx) = (app.reader.book_id(), app.listed_tx.clone());
    let hwnd = app.hwnd.0 as usize;
    std::thread::spawn(move || {
        let send = |listed| {
            let _ = tx.send((id, listed));
            let hwnd = HWND(hwnd as *mut _);
            let _ = unsafe { PostMessageW(Some(hwnd), WM_LISTED, WPARAM(0), LPARAM(0)) };
        };
        let result = archive::list(&path, &cancelled, &mut |pages| send(Listed::Pages(pages)));
        send(Listed::Finished { ok: result.is_ok() });
    });
}

fn page_changed(hwnd: HWND) {
    if let Some(title) = with_app(|app| app.title()) {
        let _ = unsafe { SetWindowTextW(hwnd, &HSTRING::from(title)) };
    }
    redraw(hwnd);
}

/// Moves within the book and updates the window if that led to another page.
fn turn(hwnd: HWND, f: impl FnOnce(&mut Reader) -> bool) {
    if with_app(|app| f(&mut app.reader)) == Some(true) {
        page_changed(hwnd);
    }
}

fn drag_slider(hwnd: HWND, x: f32) {
    if let Some(layout) = with_app(|app| app.layout()) {
        turn(hwnd, |reader| {
            reader.go_to(layout.page_at(x, reader.count()))
        });
    }
}

fn open_neighbor(hwnd: HWND, forward: bool) {
    let location = with_app(|app| app.reader.book().location.clone()).unwrap_or_default();
    if let Some(path) = neighbor(&location, forward) {
        open(hwnd, &path);
    }
}

fn change_settings(hwnd: HWND, f: impl FnOnce(&mut Settings)) {
    let changed = with_app(|app| {
        app.reader.change_settings(f);
        app.reader.settings.save();
        (app.reader.settings, app.fullscreen.is_some())
    });
    // In fullscreen there is no menu. It is built again on the way back.
    if let Some((settings, false)) = changed {
        menu::replace(hwnd, Some(&settings));
    }
    page_changed(hwnd);
}

fn enter_fullscreen(hwnd: HWND) {
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let handle = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if GetWindowPlacement(hwnd, &mut placement).is_err()
            || !GetMonitorInfoW(handle, &mut monitor).as_bool()
        {
            return;
        }
        with_app(|app| app.fullscreen = Some(placement));
        menu::replace(hwnd, None);
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(hwnd, GWL_STYLE, style & !(WS_OVERLAPPEDWINDOW.0 as isize));
        let r = monitor.rcMonitor;
        let (width, height) = (r.right - r.left, r.bottom - r.top);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            r.left,
            r.top,
            width,
            height,
            SWP_FRAMECHANGED,
        );
    }
}

fn leave_fullscreen(hwnd: HWND, placement: &WINDOWPLACEMENT) {
    let settings = with_app(|app| {
        app.fullscreen = None;
        app.reader.settings
    });
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(hwnd, GWL_STYLE, style | WS_OVERLAPPEDWINDOW.0 as isize);
        menu::replace(hwnd, settings.as_ref());
        let _ = SetWindowPlacement(hwnd, placement);
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED;
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, flags);
    }
}

fn toggle_fullscreen(hwnd: HWND) {
    match with_app(|app| app.fullscreen) {
        Some(Some(placement)) => leave_fullscreen(hwnd, &placement),
        Some(None) => enter_fullscreen(hwnd),
        None => return,
    }
    // The client size can stay the same, in which case no WM_SIZE has done this.
    with_app(App::resize);
    redraw(hwnd);
}

fn command(hwnd: HWND, id: u32) {
    match id {
        menu::OPEN | menu::OPEN_FOLDER => {
            let lang = with_app(|app| language(&app.reader.settings)).unwrap_or(Lang::En);
            // An error here is almost always the user cancelling the dialog.
            if let Ok(path) = pick(hwnd, lang, id == menu::OPEN_FOLDER) {
                open(hwnd, &path);
            }
        }
        menu::EXIT => {
            let _ = unsafe { DestroyWindow(hwnd) };
        }
        menu::PREV => turn(hwnd, Reader::previous),
        menu::NEXT => turn(hwnd, Reader::next),
        menu::FIRST => turn(hwnd, |reader| reader.go_to(0)),
        menu::LAST => turn(hwnd, |reader| reader.go_to(usize::MAX)),
        menu::PREV_BOOK => open_neighbor(hwnd, false),
        menu::NEXT_BOOK => open_neighbor(hwnd, true),
        menu::LANG_EN => change_settings(hwnd, |s| s.lang = Some(Lang::En)),
        menu::LANG_JA => change_settings(hwnd, |s| s.lang = Some(Lang::Ja)),
        menu::FULLSCREEN => toggle_fullscreen(hwnd),
        menu::ONE_PAGE => change_settings(hwnd, |s| s.two_pages = false),
        menu::TWO_PAGES => change_settings(hwnd, |s| s.two_pages = true),
        menu::FIRST_ALONE => change_settings(hwnd, |s| s.first_alone = !s.first_alone),
        menu::RIGHT_TO_LEFT => change_settings(hwnd, |s| s.right_to_left = true),
        menu::LEFT_TO_RIGHT => change_settings(hwnd, |s| s.right_to_left = false),
        _ => {}
    }
}

fn pick(hwnd: HWND, lang: Lang, folder: bool) -> Result<PathBuf> {
    let t = lang.text();
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        if folder {
            dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        } else {
            let (images, all) = (HSTRING::from(t.images), HSTRING::from(t.all_files));
            dialog.SetFileTypes(&[
                COMDLG_FILTERSPEC {
                    pszName: PCWSTR(images.as_ptr()),
                    pszSpec: FILE_FILTER,
                },
                COMDLG_FILTERSPEC {
                    pszName: PCWSTR(all.as_ptr()),
                    pszSpec: w!("*.*"),
                },
            ])?;
        }
        dialog.Show(Some(hwnd))?;
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = PathBuf::from(std::ffi::OsString::from(HSTRING::from_wide(name.as_wide())));
        CoTaskMemFree(Some(name.0.cast()));
        Ok(path)
    }
}

fn dropped_path(drop: HDROP) -> PathBuf {
    unsafe {
        let mut name = vec![0; DragQueryFileW(drop, 0, None) as usize + 1];
        let len = DragQueryFileW(drop, 0, Some(&mut name)) as usize;
        DragFinish(drop);
        PathBuf::from(std::ffi::OsString::from(HSTRING::from_wide(&name[..len])))
    }
}

/// The default keys follow NeeView.
fn key(hwnd: HWND, key: VIRTUAL_KEY) {
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
    let ctrl = down(VK_CONTROL);
    let state = with_app(|app| (app.reader.settings.right_to_left, app.fullscreen.is_some()));
    let Some((right_to_left, fullscreen)) = state else {
        return;
    };
    let id = match key {
        VK_LEFT | VK_RIGHT => match ((key == VK_LEFT) == right_to_left, ctrl) {
            (true, false) => menu::NEXT,
            (true, true) => menu::LAST,
            (false, false) => menu::PREV,
            (false, true) => menu::FIRST,
        },
        VK_UP => menu::PREV_BOOK,
        VK_DOWN => menu::NEXT_BOOK,
        VK_F11 => menu::FULLSCREEN,
        VK_ESCAPE if fullscreen => menu::FULLSCREEN,
        VK_1 if ctrl => menu::ONE_PAGE,
        VK_2 if ctrl => menu::TWO_PAGES,
        VK_O if ctrl && down(VK_SHIFT) => menu::OPEN_FOLDER,
        VK_O if ctrl => menu::OPEN,
        _ => return,
    };
    command(hwnd, id);
}

fn mouse_pos(lparam: LPARAM) -> (f32, f32) {
    // The coordinates are signed: a captured mouse can be left of or above the window.
    (lparam.0 as i16 as f32, (lparam.0 >> 16) as i16 as f32)
}

fn mouse_moved(hwnd: HWND, x: f32, y: f32) {
    let state = with_app(|app| {
        let hovered = app.layout().slider.contains(x, y);
        let changed = std::mem::replace(&mut app.slider_hovered, hovered) != hovered;
        (changed && app.fullscreen.is_some(), app.dragging_slider)
    });
    let Some((slider_toggled, dragging)) = state else {
        return;
    };
    if slider_toggled {
        redraw(hwnd);
    }
    if dragging {
        drag_slider(hwnd, x);
    }
}

extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe { BeginPaint(hwnd, &mut ps) };
            let next = with_app(|app| {
                app.paint();
                app.bench_step()
            });
            let _ = unsafe { EndPaint(hwnd, &ps) };
            if next == Some(true) {
                command(hwnd, menu::NEXT);
            }
        }
        // Direct2D covers the whole client area, so erasing it would only flicker.
        WM_ERASEBKGND => return LRESULT(1),
        // A minimized window has no size worth decoding for.
        WM_SIZE if wparam.0 as u32 != SIZE_MINIMIZED => {
            with_app(App::resize);
        }
        WM_DPICHANGED => {
            let r = unsafe { *(lparam.0 as *const RECT) };
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = unsafe { SetWindowPos(hwnd, None, r.left, r.top, w, h, flags) };
            redraw(hwnd);
        }
        WM_LOADED => {
            with_app(|app| app.reader.receive());
            page_changed(hwnd);
        }
        WM_LISTED => {
            with_app(App::receive_listing);
            page_changed(hwnd);
        }
        WM_COMMAND => command(hwnd, wparam.0 as u32 & 0xffff),
        WM_KEYDOWN => key(hwnd, VIRTUAL_KEY(wparam.0 as u16)),
        WM_DROPFILES => open(hwnd, &dropped_path(HDROP(wparam.0 as *mut _))),
        WM_LBUTTONDOWN => {
            let (x, y) = mouse_pos(lparam);
            let on_slider = with_app(|app| {
                app.dragging_slider = app.is_slider_visible() && app.layout().slider.contains(x, y);
                app.dragging_slider
            });
            if on_slider == Some(true) {
                unsafe { SetCapture(hwnd) };
                drag_slider(hwnd, x);
            } else {
                command(hwnd, menu::NEXT);
            }
        }
        WM_MOUSEMOVE => {
            let (x, y) = mouse_pos(lparam);
            mouse_moved(hwnd, x, y);
        }
        WM_LBUTTONUP => {
            if with_app(|app| std::mem::take(&mut app.dragging_slider)) == Some(true) {
                let _ = unsafe { ReleaseCapture() };
                redraw(hwnd);
            }
        }
        WM_CAPTURECHANGED => {
            with_app(|app| app.dragging_slider = false);
        }
        WM_RBUTTONUP => command(hwnd, menu::PREV),
        WM_MOUSEWHEEL => {
            // Precision touchpads send fractions of a notch, so add them up.
            let delta = (wparam.0 >> 16) as i16 as i32;
            let notches = with_app(|app| {
                app.wheel += delta;
                let notches = app.wheel / WHEEL_DELTA as i32;
                app.wheel -= notches * WHEEL_DELTA as i32;
                notches
            });
            let notches = notches.unwrap_or(0);
            for _ in 0..notches.abs() {
                command(hwnd, if notches > 0 { menu::PREV } else { menu::NEXT });
            }
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}
