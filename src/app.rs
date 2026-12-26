//! The main window: a frame with the menu, which holds the bookshelf and the canvas.
//!
//! The canvas shows the pages and gets the input. Unless noted, `hwnd` is the canvas here.

mod input;

use crate::archive;
use crate::bench::Bench;
use crate::book::{Book, Page, Source, is_book, is_pdf, is_video, neighbor};
use crate::gesture::Touch;
use crate::i18n::Lang;
use crate::layout::{Layout, Rect, place};
use crate::loader::{Loader, WM_LOADED};
use crate::menu::{self, language};
use crate::panel;
use crate::reader::{Reader, Status};
use crate::render::{Renderer, Scene};
use crate::settings::Settings;
use crate::video::{Video, WM_VIDEO};
use crate::view::{Point, View};
use crate::{dark, pdf, sevenzip, temp};
use input::{Mouse, ZOOM_STEP};
use std::cell::RefCell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow, PAINTSTRUCT, RDW_ALLCHILDREN, RDW_UPDATENOW, RedrawWindow, UpdateWindow,
};
use windows::Win32::Media::MediaFoundation::{
    MF_MEDIA_ENGINE_EVENT, MF_MEDIA_ENGINE_EVENT_ENDED, MF_MEDIA_ENGINE_EVENT_ERROR,
    MF_MEDIA_ENGINE_EVENT_PAUSE, MF_MEDIA_ENGINE_EVENT_PLAYING,
};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

const FILE_FILTER: PCWSTR = w!(
    "*.bmp;*.dib;*.jpg;*.jpeg;*.jpe;*.jfif;*.gif;*.tif;*.tiff;*.png;*.ico;*.svg;*.svgz;*.pdf;*.zip;*.cbz;*.rar;*.cbr;*.7z;*.cb7;*.lzh;*.lha;*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm;*.mpg;*.mpeg;*.ts;*.m2ts"
);

/// Posted to the window when the thread that lists a book has sent something.
const WM_LISTED: u32 = WM_APP + 2;

const TIMER_HOLD: usize = 1;
const TIMER_SLIDESHOW: usize = 2;

/// Sent by the thread that lists a folder, an archive or a PDF.
enum Listed {
    Pages(Vec<Page>),
    Finished { ok: bool },
}

struct App {
    /// The canvas.
    hwnd: HWND,
    reader: Reader,
    listed_tx: Sender<(u64, Listed)>,
    listed_rx: Receiver<(u64, Listed)>,
    renderer: Renderer,
    /// Identifies the pixels that the renderer holds: book, page, width and height.
    uploaded: Vec<(u64, usize, u32, u32)>,
    view: View,
    /// The book and the pages that `view` belongs to. Other pages start untouched.
    view_pages: (u64, Range<usize>),
    /// Where the loupe is, while it is open.
    loupe: Option<Point>,
    loupe_zoom: f32,
    mouse: Mouse,
    touch: Touch,
    /// The finger that drags the slider.
    touch_on_slider: Option<u32>,
    /// In fullscreen the slider appears while the mouse is over it.
    slider_hovered: bool,
    /// In fullscreen, a tap in the middle keeps the slider visible.
    slider_pinned: bool,
    slideshow: bool,
    video: Option<Video>,
    /// The window placement to go back to, while in fullscreen.
    fullscreen: Option<WINDOWPLACEMENT>,
    bench: Option<Bench>,
    /// The title that the window has now.
    title: String,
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
        dark::darken_menus();
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let frame_class = WNDCLASSW {
            lpfnWndProc: Some(frame_proc),
            // See build.rs. Builds without the icon use the default one.
            hIcon: LoadIconW(Some(instance), PCWSTR(1 as _)).unwrap_or_default(),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("SeaViewMain"),
            ..Default::default()
        };
        let canvas_class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(canvas_proc),
            lpszClassName: w!("SeaViewCanvas"),
            ..frame_class
        };
        if RegisterClassW(&frame_class) == 0 || RegisterClassW(&canvas_class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let frame = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            frame_class.lpszClassName,
            w!("SeaView"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            None,
            Some(menu::build(&settings, false)?),
            Some(instance),
            None,
        )?;
        dark::darken_title_bar(frame);
        let hwnd = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            canvas_class.lpszClassName,
            None,
            WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
            0,
            0,
            0,
            0,
            Some(frame),
            None,
            Some(instance),
            None,
        )?;

        let (listed_tx, listed_rx) = channel();
        APP.set(Some(App {
            hwnd,
            reader: Reader::new(Loader::new(hwnd), settings),
            listed_tx,
            listed_rx,
            renderer: Renderer::new()?,
            uploaded: Vec::new(),
            view: View::default(),
            view_pages: (0, 0..0),
            loupe: None,
            loupe_zoom: 2.0,
            mouse: Mouse::default(),
            touch: Touch::default(),
            touch_on_slider: None,
            slider_hovered: false,
            slider_pinned: false,
            slideshow: false,
            video: None,
            fullscreen: None,
            bench: report.map(Bench::new),
            title: String::new(),
        }));
        if settings.maximized {
            // This comes first, so that the first page is decoded at its final size.
            let _ = ShowWindow(frame, SW_SHOWMAXIMIZED);
        }
        arrange_children(frame);
        if let Some(path) = &path {
            open(hwnd, path, true);
        }
        // The bookshelf comes after the book, which is being decoded in the meantime. The viewer
        // also works without it, so carry on if this fails.
        let text = language(&settings).text();
        if panel::create(frame, instance, text).is_ok() {
            panel::set_text(text);
            arrange_children(frame);
            if path.is_some() {
                show_in_panel(true);
            } else {
                panel::restore();
            }
        }
        if !settings.maximized {
            let _ = ShowWindow(frame, SW_SHOWDEFAULT);
        }

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            if message.message == WM_KEYDOWN && panel::contains(message.hwnd) {
                let key = VIRTUAL_KEY(message.wParam.0 as u16);
                if panel::key(message.hwnd, key) || input::key_from_panel(hwnd, message.hwnd, key) {
                    continue;
                }
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        // Release COM objects before the thread's destructors run.
        APP.set(None);
        panel::destroy();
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

/// The main window that holds the canvas.
fn frame(hwnd: HWND) -> HWND {
    unsafe { GetAncestor(hwnd, GA_ROOT) }
}

/// Puts the bookshelf and the canvas side by side in the frame.
pub fn arrange_children(frame: HWND) {
    let state =
        with_app(|app| (app.hwnd, app.reader.settings.show_shelf && app.fullscreen.is_none()));
    let Some((canvas, show_panel)) = state else { return };
    let (width, height) = client_size(frame);
    let (width, height) = (width as i32, height as i32);
    let panel_width = if show_panel { panel::width(frame, width) } else { 0 };
    let panel = panel::show(show_panel);
    unsafe {
        // Both move at once and are painted once, so that the edge between them moves smoothly.
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS;
        let mut moves = BeginDeferWindowPos(2);
        if let Some(panel) = panel {
            moves = moves
                .and_then(|m| DeferWindowPos(m, panel, None, 0, 0, panel_width, height, flags));
        }
        moves = moves.and_then(|m| {
            DeferWindowPos(m, canvas, None, panel_width, 0, width - panel_width, height, flags)
        });
        let _ = moves.and_then(|m| EndDeferWindowPos(m));
        let _ = RedrawWindow(Some(frame), None, None, RDW_UPDATENOW | RDW_ALLCHILDREN);
        // A hidden bookshelf must not keep the keyboard.
        if !show_panel {
            let _ = SetFocus(Some(canvas));
        }
    }
}

/// Tells the viewer that the size of the image area starts or stops changing continuously.
pub fn set_resizing(is_resizing: bool) {
    with_app(|app| app.reader.set_resizing(is_resizing));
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
            // Time goes from left to right in every language.
            self.reader.settings.right_to_left && self.video.is_none(),
        )
    }

    fn resize(&mut self) {
        let (width, height) = client_size(self.hwnd);
        self.renderer.resize(width, height);
        let area = self.layout().image;
        self.reader.resize((area.w as u32, area.h as u32));
        self.change_view(|_, _, _| {});
    }

    fn places(&self) -> Vec<Rect> {
        let right_to_left = self.reader.settings.right_to_left;
        place(&self.reader.sizes(), self.layout().image, right_to_left)
    }

    /// The box around the pages, before the view is applied.
    fn content(&self) -> Rect {
        let places = self.places();
        let edge = |f: fn(&Rect) -> f32| places.iter().map(f);
        let (x, y) =
            (edge(|r| r.x).fold(f32::MAX, f32::min), edge(|r| r.y).fold(f32::MAX, f32::min));
        let right = edge(|r| r.x + r.w).fold(f32::MIN, f32::max);
        let bottom = edge(|r| r.y + r.h).fold(f32::MIN, f32::max);
        Rect { x, y, w: right - x, h: bottom - y }
    }

    fn overflows(&self) -> bool {
        !self.places().is_empty() && self.view.overflows(self.content(), self.layout().image)
    }

    /// Changes the view with a function that gets the view, the content and the image area.
    fn change_view(&mut self, f: impl FnOnce(&mut View, Rect, Rect)) {
        self.follow_pages();
        if self.places().is_empty() {
            return;
        }
        let (content, area) = (self.content(), self.layout().image);
        f(&mut self.view, content, area);
        self.view.clamp(content, area);
        self.view_changed();
    }

    fn set_loupe(&mut self, at: Option<Point>) {
        self.loupe = at.filter(|_| !self.places().is_empty());
        self.view_changed();
    }

    fn view_changed(&mut self) {
        let loupe_zoom = if self.loupe.is_some() { self.loupe_zoom } else { 1.0 };
        self.reader.set_zoom(self.view.zoom * loupe_zoom);
        redraw(self.hwnd);
    }

    /// Starts with an untouched view when other pages have come on screen.
    fn follow_pages(&mut self) {
        let pages = (self.reader.book_id(), self.reader.shown());
        if self.view_pages != pages {
            self.view_pages = pages;
            self.view = View::default();
            self.loupe = None;
        }
    }

    fn receive_listing(&mut self) {
        while let Ok((book, listed)) = self.listed_rx.try_recv() {
            match listed {
                Listed::Pages(pages) => self.reader.add_pages(book, pages),
                Listed::Finished { ok } => self.reader.finish_listing(book, ok),
            }
        }
    }

    /// The file of the current page, unless that is in an archive.
    fn file(&self) -> Option<PathBuf> {
        match &self.reader.book().pages.get(self.reader.current())?.source {
            Source::File(path) => Some(path.clone()),
            _ => None,
        }
    }

    fn title(&self) -> String {
        let book = self.reader.book();
        match book.pages.get(self.reader.current()) {
            Some(page) => {
                let location = book.location.file_name().unwrap_or_default().to_string_lossy();
                format!("{} - {location} - SeaView", page.name)
            }
            None if self.reader.status == Status::Video => {
                let name = book.location.file_name().unwrap_or_default().to_string_lossy();
                format!("{name} - SeaView")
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

    /// The page to mark on the slider, the page count, and the text next to the slider.
    fn position(&self) -> (usize, usize, String) {
        if let Some(video) = &self.video {
            return video.position();
        }
        let (shown, count) = (self.reader.shown(), self.reader.count());
        if !self.reader.is_settled() {
            let page = self.reader.current();
            return (page, count, format!("{} / {count}", page + 1));
        }
        // The slider reaches its end with the last page, also when that is on a spread.
        let marked = if shown.end == count { count - 1 } else { shown.start };
        if shown.len() > 1 {
            (marked, count, format!("{}-{} / {count}", shown.start + 1, shown.end))
        } else {
            (marked, count, format!("{} / {count}", shown.end))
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
        self.follow_pages();
        let t = language(&self.reader.settings).text();
        let message = match self.reader.status {
            Status::Empty => Some(t.hint),
            Status::Loading => Some(t.loading),
            Status::Pages | Status::Video => None,
            Status::Broken => Some(t.decode_failed),
            Status::NoImages => Some(t.no_images),
            Status::OpenFailed => Some(t.open_failed),
            Status::No7z => Some(t.no_7z),
            Status::VideoFailed => Some(t.video_failed),
        };
        let layout = self.layout();
        let mut view = self.view;
        if let Some(at) = self.loupe {
            view.zoom_at(at, self.loupe_zoom, layout.image);
        }
        let show_slider = self.is_slider_visible();
        if let Some(video) = &mut self.video {
            // The slider is drawn on the canvas, so the video has to make room for it.
            let bottom = if show_slider { layout.slider.y } else { layout.image.h };
            let (right, bottom) = (layout.image.w as i32, bottom as i32);
            video.put(RECT { left: 0, top: 0, right, bottom });
        }
        let (marked, count, label) = self.position();
        let scene = Scene {
            layout,
            scale: dpi_scale(self.hwnd),
            message,
            places: &self.places(),
            matrix: view.matrix(layout.image),
            show_slider,
            is_shelf_open: self.reader.settings.show_shelf,
            page: (marked, count),
            label: &label,
        };
        if let Ok(false) = self.renderer.draw(&scene) {
            redraw(self.hwnd);
        }
    }

    fn is_slider_visible(&self) -> bool {
        self.fullscreen.is_none()
            || self.slider_hovered
            || self.slider_pinned
            || self.mouse.is_on_slider()
            || self.touch_on_slider.is_some()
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
        } else if matches!(reader.status, Status::Empty | Status::Loading | Status::Pages) {
            return false;
        } else {
            bench.page_shown(0..0, false);
        }
        let failed = self.bench.take().is_some_and(|mut bench| bench.finish().is_err());
        unsafe { PostQuitMessage(i32::from(failed)) };
        false
    }
}

/// Opens something that was clicked in the bookshelf, which then keeps its place.
pub fn open_from_shelf(path: &Path) {
    if let Some(hwnd) = with_app(|app| app.hwnd) {
        open(hwnd, path, false);
        let _ = unsafe { SetFocus(Some(hwnd)) };
    }
}

/// Opens a book or an image. With `follow`, the bookshelf goes to where it is.
fn open(hwnd: HWND, path: &Path, follow: bool) {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
    if !follow {
        // Another image of the open folder does not need the folder to be read again.
        let found = with_app(|app| app.reader.go_to_file(&path)).flatten();
        if let Some(has_moved) = found {
            turn(hwnd, |_| has_moved);
            return;
        }
    }
    close_video(hwnd);
    if is_video(&path) && path.is_file() {
        open_video(hwnd, path);
        page_changed(hwnd);
        show_in_panel(follow);
        return;
    }
    with_app(|app| {
        if path.is_dir() || is_book(&path) {
            open_listed(app, path);
            return;
        }
        match Book::open_folder(&path) {
            Ok((book, start)) => app.reader.open(book, start, Status::NoImages),
            // Keep the location, so that the next and previous book can still be found.
            Err(_) => {
                let book = Book { location: path, ..Book::default() };
                app.reader.open(book, 0, Status::OpenFailed);
            }
        }
    });
    page_changed(hwnd);
    show_in_panel(follow);
}

fn open_video(hwnd: HWND, path: PathBuf) {
    let id = with_app(|app| {
        let book = Book { location: path.clone(), ..Book::default() };
        app.reader.open(book, 0, Status::Video);
        app.reader.book_id() as isize
    });
    let Some(id) = id else { return };
    let video = Video::open(hwnd, &path, id);
    with_app(|app| match video {
        Ok(video) => app.video = Some(video),
        Err(_) => app.reader.status = Status::VideoFailed,
    });
}

fn close_video(hwnd: HWND) {
    // Dropped outside, because closing its window sends messages.
    let video = with_app(|app| app.video.take()).flatten();
    if video.is_some() {
        drop(video);
        keep_awake();
        redraw(hwnd);
    }
}

/// Something has happened in the video with the given ID.
fn video_event(hwnd: HWND, event: MF_MEDIA_ENGINE_EVENT, id: isize) {
    if with_app(|app| app.video.as_ref().is_some_and(|v| v.id == id)) != Some(true) {
        return;
    }
    match event {
        MF_MEDIA_ENGINE_EVENT_ERROR => {
            close_video(hwnd);
            with_app(|app| app.reader.status = Status::VideoFailed);
        }
        MF_MEDIA_ENGINE_EVENT_PLAYING
        | MF_MEDIA_ENGINE_EVENT_PAUSE
        | MF_MEDIA_ENGINE_EVENT_ENDED => keep_awake(),
        _ => {}
    }
    // The time next to the slider may have changed.
    redraw(hwnd);
}

/// Runs `f` on the video. Returns whether there is one.
fn with_video(hwnd: HWND, f: impl FnOnce(&mut Video)) -> bool {
    let done = with_app(|app| app.video.as_mut().map(f).is_some()) == Some(true);
    if done {
        redraw(hwnd);
    }
    done
}

/// Keeps the screen on while something plays, since nobody touches the mouse or the keyboard.
fn keep_awake() {
    let is_playing =
        with_app(|app| app.slideshow || app.video.as_ref().is_some_and(Video::is_playing));
    let state = if is_playing == Some(true) {
        ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    unsafe { SetThreadExecutionState(state) };
}

/// Marks the open book in the bookshelf.
fn show_in_panel(follow: bool) {
    let state = with_app(|app| {
        let location = app.reader.book().location.clone();
        let is_read = match app.reader.status {
            Status::Video => true,
            // Most folders only hold other folders, so wait for the first page.
            Status::Loading => app.reader.count() > 0 || is_book(&location),
            _ => app.reader.count() > 0,
        };
        (location, is_read, app.file())
    });
    if let Some((location, is_read, file)) = state {
        panel::book_opened(&location, is_read, follow);
        panel::page_changed(file);
    }
}

/// Opens a folder, an archive or a PDF. Its pages arrive from a background thread.
fn open_listed(app: &mut App, path: PathBuf) {
    let is_folder = path.is_dir();
    let is_available = is_folder || is_pdf(&path) || sevenzip::is_available();
    let book = Book { location: path.clone(), is_listing: is_available, ..Book::default() };
    if !is_available {
        app.reader.open(book, 0, Status::No7z);
        return;
    }
    let cancelled = book.cancel.0.clone();
    app.reader.open(book, 0, Status::Loading);

    let (id, tx) = (app.reader.book_id(), app.listed_tx.clone());
    let hwnd = app.hwnd.0 as usize;
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let send = |listed| {
            let _ = tx.send((id, listed));
            let hwnd = HWND(hwnd as *mut _);
            let _ = unsafe { PostMessageW(Some(hwnd), WM_LISTED, WPARAM(0), LPARAM(0)) };
        };
        let mut emit = |pages| send(Listed::Pages(pages));
        let ok = if is_folder {
            Book::open_folder(&path).map(|(book, _)| emit(book.pages)).is_ok()
        } else if is_pdf(&path) {
            pdf::list(&path, None, "").map(emit).is_ok()
        } else {
            archive::list(&path, &cancelled, &mut emit).is_ok()
        };
        send(Listed::Finished { ok });
    });
}

fn page_changed(hwnd: HWND) {
    let changed = with_app(|app| {
        let title = app.title();
        (title != app.title).then(|| app.title.clone_from(&title))?;
        Some(title)
    });
    if let Some(Some(title)) = changed {
        let _ = unsafe { SetWindowTextW(frame(hwnd), &HSTRING::from(title)) };
    }
    redraw(hwnd);
}

/// Moves within the book and updates the window if that led to another page.
fn turn(hwnd: HWND, f: impl FnOnce(&mut Reader) -> bool) {
    if with_app(|app| f(&mut app.reader)) == Some(true) {
        page_changed(hwnd);
        // Paint the page before the bookshelf. A benchmark turns pages while painting.
        if with_app(|app| app.bench.is_none()) == Some(true) {
            let _ = unsafe { UpdateWindow(hwnd) };
        }
        panel::page_changed(with_app(|app| app.file()).flatten());
        // Every page gets its full time, no matter how the reader got there.
        restart_slideshow_timer(hwnd);
    }
}

fn drag_slider(hwnd: HWND, x: f32) {
    if let Some(layout) = with_app(|app| app.layout()) {
        if with_video(hwnd, |video| video.go_to(layout.page_at(x, video.position().1))) {
            return;
        }
        turn(hwnd, |reader| reader.go_to(layout.page_at(x, reader.count())));
    }
}

fn open_neighbor(hwnd: HWND, forward: bool) {
    let location = with_app(|app| app.reader.book().location.clone()).unwrap_or_default();
    let listed = panel::neighbor(&location, forward);
    if let Some(path) = listed.unwrap_or_else(|| neighbor(&location, forward)) {
        open(hwnd, &path, true);
    }
}

fn change_settings(hwnd: HWND, f: impl FnOnce(&mut Settings)) {
    let changed = with_app(|app| {
        app.reader.change_settings(f);
        app.reader.settings.save();
        app.fullscreen.is_some()
    });
    // In fullscreen there is no menu. It is built again on the way back.
    if changed == Some(false) {
        rebuild_menu(hwnd);
    }
    restart_slideshow_timer(hwnd);
    page_changed(hwnd);
}

fn rebuild_menu(hwnd: HWND) {
    if let Some((settings, slideshow)) = with_app(|app| (app.reader.settings, app.slideshow)) {
        menu::replace(frame(hwnd), Some((&settings, slideshow)));
    }
}

fn restart_slideshow_timer(hwnd: HWND) {
    let seconds = with_app(|app| app.slideshow.then_some(app.reader.settings.slideshow_seconds));
    if let Some(Some(seconds)) = seconds {
        unsafe { SetTimer(Some(hwnd), TIMER_SLIDESHOW, seconds * 1000, None) };
    }
}

fn toggle_slideshow(hwnd: HWND) {
    let state = with_app(|app| {
        app.slideshow = !app.slideshow && app.reader.count() > 0;
        (app.slideshow, app.fullscreen.is_some())
    });
    let Some((running, fullscreen)) = state else { return };
    unsafe {
        if running {
            restart_slideshow_timer(hwnd);
        } else {
            let _ = KillTimer(Some(hwnd), TIMER_SLIDESHOW);
        }
    }
    keep_awake();
    if !fullscreen {
        rebuild_menu(hwnd);
    }
}

fn advance_slideshow(hwnd: HWND) {
    let at_end = with_app(|app| {
        let is_busy = app.mouse.is_pressed() || app.touch.is_active();
        if is_busy || !app.reader.is_settled() {
            return None;
        }
        let is_last = app.reader.shown().end == app.reader.count();
        Some(is_last && !app.reader.book().is_listing)
    });
    match at_end.flatten() {
        Some(true) => toggle_slideshow(hwnd),
        Some(false) => command(hwnd, menu::NEXT),
        // Try again after another interval.
        None => {}
    }
}

/// Remembers whether the frame is maximized, for the next start.
fn save_maximized(frame: HWND) {
    let mut placement =
        WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    if unsafe { GetWindowPlacement(frame, &mut placement) }.is_err() {
        return;
    }
    with_app(|app| {
        // In fullscreen, what counts is the window that it would go back to.
        let placement = app.fullscreen.unwrap_or(placement);
        let is_minimized = placement.showCmd == SW_SHOWMINIMIZED.0 as u32;
        let maximized = placement.showCmd == SW_SHOWMAXIMIZED.0 as u32
            || (is_minimized && placement.flags.contains(WPF_RESTORETOMAXIMIZED));
        if app.reader.settings.maximized != maximized {
            app.reader.settings.maximized = maximized;
            app.reader.settings.save();
        }
    });
}

/// Takes the frame.
fn enter_fullscreen(hwnd: HWND) {
    let mut placement =
        WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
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
        let _ = SetWindowPos(hwnd, Some(HWND_TOP), r.left, r.top, width, height, SWP_FRAMECHANGED);
    }
}

/// Takes the frame.
fn leave_fullscreen(hwnd: HWND, placement: &WINDOWPLACEMENT) {
    with_app(|app| {
        app.fullscreen = None;
        app.slider_pinned = false;
    });
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(hwnd, GWL_STYLE, style | WS_OVERLAPPEDWINDOW.0 as isize);
        rebuild_menu(hwnd);
        let _ = SetWindowPlacement(hwnd, placement);
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED;
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, flags);
    }
}

fn toggle_fullscreen(hwnd: HWND) {
    match with_app(|app| app.fullscreen) {
        Some(Some(placement)) => leave_fullscreen(frame(hwnd), &placement),
        Some(None) => enter_fullscreen(frame(hwnd)),
        None => return,
    }
    arrange_children(frame(hwnd));
    // The client size can stay the same, in which case no WM_SIZE has done this.
    with_app(App::resize);
    redraw(hwnd);
}

fn command(hwnd: HWND, id: u32) {
    match id {
        menu::OPEN | menu::OPEN_FOLDER => {
            let lang = with_app(|app| language(&app.reader.settings)).unwrap_or(Lang::En);
            // An error here is almost always the user cancelling the dialog.
            if let Ok(path) = pick(frame(hwnd), lang, id == menu::OPEN_FOLDER) {
                open(hwnd, &path, true);
            }
        }
        menu::EXIT => {
            let _ = unsafe { DestroyWindow(frame(hwnd)) };
        }
        menu::PREV => turn(hwnd, Reader::previous),
        menu::NEXT => turn(hwnd, Reader::next),
        menu::PREV_ONE => turn(hwnd, |reader| reader.shift(false)),
        menu::NEXT_ONE => turn(hwnd, |reader| reader.shift(true)),
        menu::FIRST => turn(hwnd, |reader| reader.go_to(0)),
        menu::LAST => turn(hwnd, |reader| reader.go_to(usize::MAX)),
        menu::PREV_BOOK => open_neighbor(hwnd, false),
        menu::NEXT_BOOK => open_neighbor(hwnd, true),
        menu::LANG_EN | menu::LANG_JA => {
            let lang = if id == menu::LANG_JA { Lang::Ja } else { Lang::En };
            change_settings(hwnd, |s| s.lang = Some(lang));
            panel::set_text(lang.text());
        }
        menu::ENLARGE => change_settings(hwnd, |s| s.enlarge = !s.enlarge),
        menu::BOOKSHELF => {
            change_settings(hwnd, |s| s.show_shelf = !s.show_shelf);
            arrange_children(frame(hwnd));
        }
        menu::FULLSCREEN => toggle_fullscreen(hwnd),
        menu::SLIDESHOW => toggle_slideshow(hwnd),
        menu::ZOOM_IN | menu::ZOOM_OUT => {
            let factor = if id == menu::ZOOM_IN { ZOOM_STEP } else { 1.0 / ZOOM_STEP };
            with_app(|app| {
                app.change_view(|view, _, area| {
                    let center = (area.x + area.w / 2.0, area.y + area.h / 2.0);
                    view.zoom_at(center, factor, area);
                })
            });
        }
        menu::ROTATE_LEFT | menu::ROTATE_RIGHT => {
            with_app(|app| {
                let max_zoom = app.reader.max_fit_zoom();
                app.change_view(|view, content, area| {
                    view.quarter_turn(id == menu::ROTATE_RIGHT, content, area, max_zoom);
                })
            });
        }
        menu::RESET_VIEW => {
            with_app(|app| app.change_view(|view, _, _| *view = View::default()));
        }
        menu::ONE_PAGE => change_settings(hwnd, |s| s.two_pages = false),
        menu::TWO_PAGES => change_settings(hwnd, |s| s.two_pages = true),
        menu::FIRST_ALONE => change_settings(hwnd, |s| s.first_alone = !s.first_alone),
        menu::RIGHT_TO_LEFT => change_settings(hwnd, |s| s.right_to_left = true),
        menu::LEFT_TO_RIGHT => change_settings(hwnd, |s| s.right_to_left = false),
        id if (menu::INTERVAL..).zip(menu::INTERVALS).any(|(i, _)| i == id) => {
            let seconds = menu::INTERVALS[(id - menu::INTERVAL) as usize];
            change_settings(hwnd, |s| s.slideshow_seconds = seconds);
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
                COMDLG_FILTERSPEC { pszName: PCWSTR(images.as_ptr()), pszSpec: FILE_FILTER },
                COMDLG_FILTERSPEC { pszName: PCWSTR(all.as_ptr()), pszSpec: w!("*.*") },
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

extern "system" fn frame_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let canvas = with_app(|app| app.hwnd);
    match (msg, canvas) {
        (dark::WM_UAHDRAWMENU, _) => dark::draw_menu_bar(hwnd, lparam),
        (dark::WM_UAHDRAWMENUITEM, _) => dark::draw_menu_item(hwnd, lparam),
        (WM_NCPAINT | WM_NCACTIVATE, _) => {
            let result = unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
            dark::hide_menu_line(hwnd);
            return result;
        }
        // The children cover the whole client area.
        (WM_ERASEBKGND, _) => return LRESULT(1),
        (WM_ENTERSIZEMOVE, _) => set_resizing(true),
        (WM_EXITSIZEMOVE, _) => set_resizing(false),
        // A minimized window has no size worth decoding for.
        (WM_SIZE, _) if wparam.0 as u32 != SIZE_MINIMIZED => arrange_children(hwnd),
        (WM_DPICHANGED, _) => {
            let r = unsafe { *(lparam.0 as *const RECT) };
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            panel::update_scale();
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = unsafe { SetWindowPos(hwnd, None, r.left, r.top, w, h, flags) };
            arrange_children(hwnd);
        }
        (WM_SETFOCUS, Some(canvas)) => {
            let _ = unsafe { SetFocus(Some(canvas)) };
        }
        (WM_COMMAND, Some(canvas)) => command(canvas, wparam.0 as u32 & 0xffff),
        (WM_DROPFILES, Some(canvas)) => {
            open(canvas, &dropped_path(HDROP(wparam.0 as *mut _)), true);
        }
        // Windows ends the program after this message, without closing the window first.
        (WM_ENDSESSION, _) if wparam.0 != 0 => {
            save_maximized(hwnd);
            panel::write_changes();
        }
        (WM_DESTROY, _) => {
            save_maximized(hwnd);
            unsafe { PostQuitMessage(0) };
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

extern "system" fn canvas_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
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
        WM_SIZE => {
            with_app(App::resize);
        }
        WM_LOADED => {
            with_app(|app| app.reader.receive());
            page_changed(hwnd);
        }
        WM_VIDEO => video_event(hwnd, MF_MEDIA_ENGINE_EVENT(wparam.0 as i32), lparam.0),
        WM_LISTED => {
            let count = || with_app(|app| app.reader.count()).unwrap_or(0);
            let was_empty = count() == 0;
            with_app(App::receive_listing);
            page_changed(hwnd);
            if was_empty && count() > 0 {
                show_in_panel(false);
            }
        }
        WM_KEYDOWN => input::key(hwnd, VIRTUAL_KEY(wparam.0 as u16)),
        WM_DROPFILES => open(hwnd, &dropped_path(HDROP(wparam.0 as *mut _)), true),
        WM_LBUTTONDOWN | WM_MBUTTONDOWN => input::button_down(hwnd, lparam, msg == WM_LBUTTONDOWN),
        WM_MOUSEMOVE => input::mouse_moved(hwnd, wparam, lparam),
        WM_LBUTTONUP | WM_MBUTTONUP => input::button_up(hwnd, msg == WM_LBUTTONUP),
        WM_CAPTURECHANGED => input::capture_lost(hwnd),
        WM_RBUTTONDOWN => input::right_down(),
        WM_RBUTTONUP => input::right_up(hwnd),
        WM_MOUSEWHEEL => input::wheel(hwnd, wparam, lparam),
        WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP | WM_POINTERCAPTURECHANGED
            if input::pointer(hwnd, msg, wparam, lparam) => {}
        WM_TIMER if wparam.0 == TIMER_HOLD => input::held(hwnd),
        WM_TIMER if wparam.0 == TIMER_SLIDESHOW => advance_slideshow(hwnd),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}
