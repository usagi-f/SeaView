//! The main window: input, menus and page state.

use crate::bench::Bench;
use crate::decode::{Decoder, Pixels, WM_DECODED};
use crate::folder::Book;
use crate::i18n::Lang;
use crate::layout::{Layout, fit_size};
use crate::render::{Renderer, Scene};
use crate::settings;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

const CMD_OPEN: u32 = 100;
const CMD_OPEN_FOLDER: u32 = 101;
const CMD_EXIT: u32 = 102;
const CMD_PREV: u32 = 200;
const CMD_NEXT: u32 = 201;
const CMD_FIRST: u32 = 202;
const CMD_LAST: u32 = 203;
const CMD_LANG_EN: u32 = 300;
const CMD_LANG_JA: u32 = 301;

const IMAGE_FILTER: PCWSTR =
    w!("*.bmp;*.dib;*.jpg;*.jpeg;*.jpe;*.jfif;*.gif;*.tif;*.tiff;*.png;*.ico");

enum Page {
    /// Nothing opened yet.
    Empty,
    Loading,
    Shown(Pixels),
    /// The current page could not be decoded.
    Broken,
    NoImages,
    OpenFailed,
}

struct App {
    hwnd: HWND,
    lang: Lang,
    book: Book,
    page: Page,
    renderer: Renderer,
    decoder: Decoder,
    dragging_slider: bool,
    wheel: i32,
    bench: Option<Bench>,
    /// A benchmarked page is ready but has not been drawn yet.
    bench_pending: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `f` on the app. Win32 calls that send messages back to the window must be made
/// outside of `f`; such nested messages find the app borrowed and are skipped here.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|app| app.try_borrow_mut().ok()?.as_mut().map(f))
}

pub fn run() -> Result<()> {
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

        let lang =
            settings::load_lang().unwrap_or_else(|| Lang::from_langid(GetUserDefaultUILanguage()));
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
            Some(build_menu(lang)?),
            Some(instance),
            None,
        )?;

        let app = App {
            hwnd,
            lang,
            book: Book::default(),
            page: Page::Empty,
            renderer: Renderer::new()?,
            decoder: Decoder::new(hwnd),
            dragging_slider: false,
            wheel: 0,
            bench: report.map(Bench::new),
            bench_pending: false,
        };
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
    }
    Ok(())
}

fn build_menu(lang: Lang) -> Result<HMENU> {
    let t = lang.text();
    unsafe {
        let popup = |items: &[(u32, &str)]| -> Result<HMENU> {
            let menu = CreatePopupMenu()?;
            for (id, label) in items {
                if *id == 0 {
                    AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
                } else {
                    AppendMenuW(menu, MF_STRING, *id as usize, &HSTRING::from(*label))?;
                }
            }
            Ok(menu)
        };
        let file = popup(&[
            (CMD_OPEN, t.open),
            (CMD_OPEN_FOLDER, t.open_folder),
            (0, ""),
            (CMD_EXIT, t.exit),
        ])?;
        let jump = popup(&[
            (CMD_PREV, t.prev),
            (CMD_NEXT, t.next),
            (0, ""),
            (CMD_FIRST, t.first),
            (CMD_LAST, t.last),
        ])?;
        // Language names stay in their own language so that they can always be found.
        let option = popup(&[(CMD_LANG_EN, "English"), (CMD_LANG_JA, "日本語")])?;
        let current = if lang == Lang::Ja {
            CMD_LANG_JA
        } else {
            CMD_LANG_EN
        };
        CheckMenuRadioItem(option, CMD_LANG_EN, CMD_LANG_JA, current, MF_BYCOMMAND.0)?;

        let bar = CreateMenu()?;
        for (menu, label) in [(file, t.file), (jump, t.jump), (option, t.option)] {
            AppendMenuW(bar, MF_POPUP, menu.0 as usize, &HSTRING::from(label))?;
        }
        Ok(bar)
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

fn layout(hwnd: HWND) -> Layout {
    let (width, height) = client_size(hwnd);
    Layout::new(width as f32, height as f32, dpi_scale(hwnd))
}

fn redraw(hwnd: HWND) {
    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
}

impl App {
    fn image_area(&self) -> (u32, u32) {
        let area = layout(self.hwnd).image;
        (area.w as u32, area.h as u32)
    }

    /// Decodes the page again if it was scaled for another window size.
    /// Until that is done, the old pixels are stretched to the new size.
    fn rescale(&mut self) {
        let area = self.image_area();
        let stale = match &self.page {
            Page::Shown(p) => fit_size(p.full_size, area) != (p.width, p.height),
            Page::Loading => true,
            _ => false,
        };
        if stale && let Some(path) = self.book.current() {
            self.decoder.request(path, area);
        }
    }

    fn load_current(&mut self) {
        let area = self.image_area();
        match self.book.current() {
            Some(path) => {
                self.decoder.request(path, area);
                if let Some(bench) = &mut self.bench {
                    bench.page_requested();
                }
                // Keep showing the previous page until the next is ready, to avoid flicker.
                if !matches!(self.page, Page::Shown(_)) {
                    self.page = Page::Loading;
                }
            }
            None => self.set_page(Page::NoImages),
        }
    }

    fn set_page(&mut self, page: Page) {
        self.page = page;
        self.upload();
    }

    fn upload(&mut self) {
        let pixels = if let Page::Shown(p) = &self.page {
            Some(p)
        } else {
            None
        };
        if self.renderer.set_image(pixels).is_err() {
            self.page = Page::Broken;
        }
    }

    fn title(&self) -> String {
        match self.book.current().and_then(Path::file_name) {
            Some(name) => format!("{} - SeaView", name.to_string_lossy()),
            None => "SeaView".into(),
        }
    }

    fn paint(&mut self) {
        let (width, height) = client_size(self.hwnd);
        match self.renderer.prepare(self.hwnd, width, height) {
            Ok(true) => self.upload(),
            Ok(false) => {}
            Err(_) => return,
        }
        let t = self.lang.text();
        let message = match self.page {
            Page::Empty => Some(t.hint),
            Page::Loading => Some(t.loading),
            Page::Shown(_) => None,
            Page::Broken => Some(t.decode_failed),
            Page::NoImages => Some(t.no_images),
            Page::OpenFailed => Some(t.open_failed),
        };
        let scene = Scene {
            layout: layout(self.hwnd),
            scale: dpi_scale(self.hwnd),
            message,
            page: (self.book.index(), self.book.len()),
        };
        if let Ok(false) = self.renderer.draw(&scene) {
            redraw(self.hwnd);
        }
    }

    /// Advances the benchmark after a frame. Returns whether to turn the page.
    fn bench_step(&mut self) -> bool {
        // Without any page to show there is nothing to wait for.
        let nothing_to_show = matches!(self.page, Page::NoImages | Page::OpenFailed);
        if !std::mem::take(&mut self.bench_pending) && !nothing_to_show {
            return false;
        }
        let Some(bench) = &mut self.bench else {
            return false;
        };
        bench.page_shown(matches!(self.page, Page::Shown(_)));
        if self.book.index() + 1 < self.book.len() {
            return true;
        }
        let failed = bench.finish().is_err();
        unsafe { PostQuitMessage(i32::from(failed)) };
        false
    }
}

fn open(hwnd: HWND, path: &Path) {
    with_app(|app| {
        app.decoder.cancel();
        match Book::open(path) {
            Ok(book) => {
                app.book = book;
                app.set_page(Page::Loading);
                app.load_current();
            }
            Err(_) => {
                app.book = Book::default();
                app.set_page(Page::OpenFailed);
            }
        }
    });
    page_changed(hwnd);
}

fn page_changed(hwnd: HWND) {
    if let Some(title) = with_app(|app| app.title()) {
        let _ = unsafe { SetWindowTextW(hwnd, &HSTRING::from(title)) };
    }
    redraw(hwnd);
}

/// Moves within the book and starts loading if the page changed.
fn turn(hwnd: HWND, f: impl FnOnce(&mut Book) -> bool) {
    let changed = with_app(|app| {
        let changed = f(&mut app.book);
        if changed {
            app.load_current();
        }
        changed
    });
    if changed == Some(true) {
        page_changed(hwnd);
    }
}

fn command(hwnd: HWND, id: u32) {
    match id {
        CMD_OPEN | CMD_OPEN_FOLDER => {
            let lang = with_app(|app| app.lang).unwrap_or(Lang::En);
            // An error here is almost always the user cancelling the dialog.
            if let Ok(path) = pick(hwnd, lang, id == CMD_OPEN_FOLDER) {
                open(hwnd, &path);
            }
        }
        CMD_EXIT => {
            let _ = unsafe { DestroyWindow(hwnd) };
        }
        CMD_PREV => turn(hwnd, |book| book.step(-1)),
        CMD_NEXT => turn(hwnd, |book| book.step(1)),
        CMD_FIRST => turn(hwnd, |book| book.go_to(0)),
        CMD_LAST => turn(hwnd, |book| book.go_to(usize::MAX)),
        CMD_LANG_EN | CMD_LANG_JA => {
            let lang = if id == CMD_LANG_JA {
                Lang::Ja
            } else {
                Lang::En
            };
            with_app(|app| app.lang = lang);
            settings::save_lang(lang);
            if let Ok(menu) = build_menu(lang) {
                unsafe {
                    let old = GetMenu(hwnd);
                    let _ = SetMenu(hwnd, Some(menu));
                    let _ = DestroyMenu(old);
                }
            }
            redraw(hwnd);
        }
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
                    pszSpec: IMAGE_FILTER,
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

/// Default keys follow NeeView, which reads right to left: Left is the next page.
fn key(hwnd: HWND, key: VIRTUAL_KEY) {
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
    let ctrl = down(VK_CONTROL);
    let id = match key {
        VK_LEFT if ctrl => CMD_LAST,
        VK_RIGHT if ctrl => CMD_FIRST,
        VK_LEFT => CMD_NEXT,
        VK_RIGHT => CMD_PREV,
        VK_O if ctrl && down(VK_SHIFT) => CMD_OPEN_FOLDER,
        VK_O if ctrl => CMD_OPEN,
        _ => return,
    };
    command(hwnd, id);
}

fn mouse_pos(lparam: LPARAM) -> (f32, f32) {
    // The coordinates are signed: a captured mouse can be left of or above the window.
    (lparam.0 as i16 as f32, (lparam.0 >> 16) as i16 as f32)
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
                command(hwnd, CMD_NEXT);
            }
        }
        // Direct2D covers the whole client area, so erasing it would only flicker.
        WM_ERASEBKGND => return LRESULT(1),
        WM_SIZE => {
            let (width, height) = client_size(hwnd);
            // A minimized window has no size worth decoding for.
            if wparam.0 as u32 != SIZE_MINIMIZED {
                with_app(|app| {
                    app.renderer.resize(width, height);
                    app.rescale();
                });
            }
        }
        WM_DPICHANGED => {
            let r = unsafe { *(lparam.0 as *const RECT) };
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = unsafe { SetWindowPos(hwnd, None, r.left, r.top, w, h, flags) };
            redraw(hwnd);
        }
        WM_DECODED => {
            let received = with_app(|app| {
                let Some(result) = app.decoder.receive() else {
                    return false;
                };
                app.set_page(result.map_or(Page::Broken, Page::Shown));
                // The window may have been resized while this page was decoded.
                app.rescale();
                app.bench_pending = app.bench.is_some();
                true
            });
            if received == Some(true) {
                redraw(hwnd);
            }
        }
        WM_COMMAND => command(hwnd, wparam.0 as u32 & 0xffff),
        WM_KEYDOWN => key(hwnd, VIRTUAL_KEY(wparam.0 as u16)),
        WM_DROPFILES => open(hwnd, &dropped_path(HDROP(wparam.0 as *mut _))),
        WM_LBUTTONDOWN => {
            let (x, y) = mouse_pos(lparam);
            let layout = layout(hwnd);
            if layout.slider.contains(x, y) {
                with_app(|app| app.dragging_slider = true);
                unsafe { SetCapture(hwnd) };
                turn(hwnd, |book| book.go_to(layout.page_at(x, book.len())));
            } else {
                command(hwnd, CMD_NEXT);
            }
        }
        WM_MOUSEMOVE => {
            if with_app(|app| app.dragging_slider) == Some(true) {
                let layout = layout(hwnd);
                let (x, _) = mouse_pos(lparam);
                turn(hwnd, |book| book.go_to(layout.page_at(x, book.len())));
            }
        }
        WM_LBUTTONUP => {
            if with_app(|app| std::mem::take(&mut app.dragging_slider)) == Some(true) {
                let _ = unsafe { ReleaseCapture() };
            }
        }
        WM_CAPTURECHANGED => {
            with_app(|app| app.dragging_slider = false);
        }
        WM_RBUTTONUP => command(hwnd, CMD_PREV),
        WM_MOUSEWHEEL => {
            // Precision touchpads send fractions of a notch, so add them up.
            let delta = (wparam.0 >> 16) as i16 as i32;
            let notches = with_app(|app| {
                app.wheel += delta;
                let notches = app.wheel / WHEEL_DELTA as i32;
                app.wheel -= notches * WHEEL_DELTA as i32;
                notches
            });
            turn(hwnd, |book| book.step(-notches.unwrap_or(0) as isize));
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}
