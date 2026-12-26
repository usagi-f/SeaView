//! The bookshelf panel: a folder tree, and the content of the selected folder.
//!
//! The state lives in a thread-local cell. Win32 calls that can send messages back to the panel
//! are made while it is not borrowed.

use crate::app;
use crate::i18n::Text;
use crate::settings::{data_file, read_data, write_data};
use crate::shelf::{self, Entry, History, Kind, Saved, Shelf, Sort, breadcrumbs};
use std::cell::RefCell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES, GetLogicalDrives,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, HSTRING, PCWSTR, PWSTR, Result, w};

const STATE_FILE: &str = "bookshelf.ini";
const HISTORY_FILE: &str = "history.txt";

/// Posted to the panel when a background thread has sent a `Reply`.
const WM_REPLY: u32 = WM_APP + 1;

/// Writes what has changed to the disk, once the user has stopped for a moment.
const TIMER_SAVE: usize = 1;
const SAVE_MS: u32 = 500;
/// Clears the list if the next folder takes long to read. Otherwise it changes without flicker.
const TIMER_CLEAR: usize = 2;
const CLEAR_MS: u32 = 150;

const ID_TREE: usize = 1;
const ID_LIST: usize = 2;
const ID_SEARCH: usize = 3;

// Sizes in units of 1/96 inch.
const CRUMB_ROW: i32 = 28;
const BUTTON_ROW: i32 = 30;
const SEARCH_ROW: i32 = 32;
const HEADER: i32 = CRUMB_ROW + BUTTON_ROW + SEARCH_ROW;
const BUTTON_WIDTH: i32 = 32;
const SPLITTER: i32 = 5;
const ROW: i32 = 24;
const DEFAULT_WIDTH: i32 = 360;
const DEFAULT_TREE_WIDTH: i32 = 140;
/// Lines up the icons in the tree, which has a small margin of its own, with the search box.
const TREE_MARGIN: i32 = 3;
const MIN_WIDTH: i32 = 200;

const fn rgb(r: u32, g: u32, b: u32) -> COLORREF {
    COLORREF(r | g << 8 | b << 16)
}

const BACKGROUND: COLORREF = rgb(32, 32, 32);
const LINE: COLORREF = rgb(56, 56, 56);
const FOREGROUND: COLORREF = rgb(240, 240, 240);
const SEPARATOR: COLORREF = rgb(160, 160, 160);
const DISABLED: COLORREF = rgb(96, 96, 96);
const ACCENT: COLORREF = rgb(64, 166, 242);
const SELECTED: COLORREF = rgb(64, 64, 64);
const CURRENT: COLORREF = rgb(28, 58, 82);
const MARK: COLORREF = rgb(255, 160, 32);
const READ: COLORREF = rgb(144, 238, 144);

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Home,
    Back,
    Forward,
    Up,
    Refresh,
}

const BUTTONS: [(Button, char); 5] = [
    (Button::Home, '\u{E80F}'),
    (Button::Back, '\u{E72B}'),
    (Button::Forward, '\u{E72A}'),
    (Button::Up, '\u{E74A}'),
    (Button::Refresh, '\u{E72C}'),
];

#[derive(Clone, Copy, PartialEq)]
enum Splitter {
    Tree,
    Panel,
}

/// Indices into the image list that Windows shares between all programs.
#[derive(Clone, Copy, Default)]
struct Icons {
    list: isize,
    folder: i32,
    archive: i32,
    pdf: i32,
    video: i32,
    image: i32,
    computer: i32,
}

struct Drive {
    label: String,
    path: PathBuf,
    icon: i32,
}

/// Sent by background threads, because any access to a drive can be slow.
enum Reply {
    /// Without entries if the folder cannot be read.
    Folder {
        request: u64,
        entries: Option<Vec<Entry>>,
    },
    Subfolders {
        node: usize,
        names: Vec<String>,
    },
    Icons(Icons),
    Drives(Vec<Drive>),
}

/// A folder in the tree. The items of the tree control hold indices to these.
struct Node {
    path: PathBuf,
    item: HTREEITEM,
    is_loaded: bool,
}

struct Panel {
    hwnd: HWND,
    tree: HWND,
    list: HWND,
    search: HWND,
    text: &'static Text,
    shelf: Shelf,
    history: History,
    saved: Saved,
    icons: Icons,
    nodes: Vec<Node>,
    quick_root: HTREEITEM,
    computer_root: HTREEITEM,
    /// The number of the newest request for the content of a folder.
    request: u64,
    /// The open book, and its page if that is a file.
    book: PathBuf,
    page: Option<PathBuf>,
    /// The folder that was just left upwards, to select it in the list.
    came_from: Option<PathBuf>,
    /// Whether the folder of the last session is being opened. It may be gone.
    is_restoring: bool,
    crumbs: Vec<(RECT, PathBuf)>,
    sort_button: RECT,
    /// The splitter that is being dragged, and how far right of the mouse its left edge is.
    dragging: Option<(Splitter, i32)>,
    has_changed: bool,
    /// Lines to add to the history file.
    new_history: String,
    font: HFONT,
    icon_font: HFONT,
    replies_tx: Sender<Reply>,
    replies_rx: Receiver<Reply>,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

fn with_panel<R>(f: impl FnOnce(&mut Panel) -> R) -> Option<R> {
    PANEL.with(|panel| panel.try_borrow_mut().ok()?.as_mut().map(f))
}

#[derive(Clone, Copy)]
struct Handles {
    panel: HWND,
    tree: HWND,
    list: HWND,
    search: HWND,
}

fn handles() -> Option<Handles> {
    with_panel(|p| Handles { panel: p.hwnd, tree: p.tree, list: p.list, search: p.search })
}

fn send(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    unsafe { SendMessageW(hwnd, msg, Some(WPARAM(wparam)), Some(LPARAM(lparam))) }.0
}

fn scale(hwnd: HWND, size: i32) -> i32 {
    size * unsafe { GetDpiForWindow(hwnd) }.max(96) as i32 / 96
}

fn invalidate(hwnd: HWND) {
    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
}

fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

// ---------------------------------------------------------------------------------------------
// Interface for the main window

pub fn create(parent: HWND, instance: HINSTANCE, text: &'static Text) -> Result<HWND> {
    unsafe {
        let classes = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES | ICC_TREEVIEW_CLASSES,
        };
        let _ = InitCommonControlsEx(&classes);
        let class = WNDCLASSW {
            lpfnWndProc: Some(panel_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("SeaViewBookshelf"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let child = |parent, class: PCWSTR, style: u32, id: usize| {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                None,
                WS_CHILD | WINDOW_STYLE(style),
                0,
                0,
                0,
                0,
                Some(parent),
                Some(HMENU(id as *mut _)),
                Some(instance),
                None,
            )
        };
        let visible = WS_VISIBLE.0;
        let hwnd = child(parent, class.lpszClassName, WS_CLIPCHILDREN.0, 0)?;
        let tree_style = TVS_HASBUTTONS | TVS_SHOWSELALWAYS | TVS_FULLROWSELECT | TVS_NOHSCROLL;
        let tree = child(hwnd, WC_TREEVIEWW, visible | tree_style, ID_TREE)?;
        let list_style = LVS_REPORT
            | LVS_OWNERDATA
            | LVS_NOCOLUMNHEADER
            | LVS_SINGLESEL
            | LVS_SHOWSELALWAYS
            | LVS_SHAREIMAGELISTS;
        let list = child(hwnd, WC_LISTVIEWW, visible | list_style, ID_LIST)?;
        let search = child(hwnd, w!("EDIT"), visible | ES_AUTOHSCROLL as u32, ID_SEARCH)?;

        for control in [tree, list] {
            // Dark scroll bars, where Windows has them.
            let _ = SetWindowTheme(control, w!("DarkMode_Explorer"), None);
        }
        send(tree, TVM_SETBKCOLOR, 0, BACKGROUND.0 as isize);
        send(tree, TVM_SETTEXTCOLOR, 0, FOREGROUND.0 as isize);
        send(
            tree,
            TVM_SETEXTENDEDSTYLE,
            TVS_EX_DOUBLEBUFFER as usize,
            TVS_EX_DOUBLEBUFFER as isize,
        );
        send(list, LVM_SETBKCOLOR, 0, BACKGROUND.0 as isize);
        let extended = LVS_EX_DOUBLEBUFFER | LVS_EX_FULLROWSELECT;
        send(list, LVM_SETEXTENDEDLISTVIEWSTYLE, extended as usize, extended as isize);
        let column = LVCOLUMNW { mask: LVCF_WIDTH, cx: 100, ..Default::default() };
        send(list, LVM_INSERTCOLUMNW, 0, &raw const column as isize);

        let (history, shorter) = History::parse(&read_data(HISTORY_FILE));
        if let Some(text) = shorter {
            write_data(HISTORY_FILE, &text);
        }
        let mut saved = Saved::parse(&read_data(STATE_FILE));
        saved.quick_access.get_or_insert_with(|| {
            [&FOLDERID_Downloads, &FOLDERID_Pictures].into_iter().filter_map(known_folder).collect()
        });
        let mut shelf = Shelf::default();
        shelf.set_sort(saved.sort);
        let (replies_tx, replies_rx) = channel();
        PANEL.set(Some(Panel {
            hwnd,
            tree,
            list,
            search,
            text,
            shelf,
            history,
            saved,
            icons: Icons::default(),
            nodes: Vec::new(),
            quick_root: HTREEITEM::default(),
            computer_root: HTREEITEM::default(),
            request: 0,
            book: PathBuf::new(),
            page: None,
            came_from: None,
            is_restoring: false,
            crumbs: Vec::new(),
            sort_button: RECT::default(),
            dragging: None,
            has_changed: false,
            new_history: String::new(),
            font: HFONT::default(),
            icon_font: HFONT::default(),
            replies_tx,
            replies_rx,
        }));
        update_scale();
        in_background(read_icons);
        Ok(hwnd)
    }
}

/// The width that the panel wants, in pixels, in a window of the given width. This also works
/// before the panel exists, so that the first page can be decoded at its final size.
pub fn width(window: HWND, window_width: i32) -> i32 {
    let wanted = with_panel(|p| p.saved.width);
    let wanted = wanted.unwrap_or_else(|| Saved::parse(&read_data(STATE_FILE)).width);
    scale(window, wanted.unwrap_or(DEFAULT_WIDTH)).min(window_width / 2)
}

/// Shows the folder of the last session, or else the home folder.
pub fn restore() {
    match with_panel(|p| p.saved.last.clone()).flatten() {
        Some(last) => {
            go_to(&last);
            with_panel(|p| p.is_restoring = true);
        }
        None => go_home(),
    }
}

fn go_home() {
    let home = with_panel(|p| p.saved.home.clone()).flatten();
    if let Some(home) = home.or_else(|| known_folder(&FOLDERID_Pictures)) {
        go_to(&home);
    }
}

/// Shows or hides the panel. Returns its window if it is shown and needs to be put in place.
pub fn show(is_shown: bool) -> Option<HWND> {
    let h = handles()?;
    let _ = unsafe { ShowWindow(h.panel, if is_shown { SW_SHOWNA } else { SW_HIDE }) };
    is_shown.then_some(h.panel)
}

pub fn destroy() {
    PANEL.set(None);
}

/// Marks a book as open, and as read. With `follow`, the panel goes to the folder that holds it.
pub fn book_opened(book: &Path, is_read: bool, follow: bool) {
    let result = with_panel(|p| {
        p.book = book.into();
        let parent = book.parent().filter(|parent| *parent != p.shelf.folder());
        let is_new = is_read && p.history.add(book);
        if is_new {
            p.new_history += &format!("{}\n", book.display());
        }
        (is_new, parent.map(Path::to_path_buf))
    });
    let Some((is_new, parent)) = result else { return };
    if is_new {
        write_later();
    }
    match parent {
        Some(parent) if follow => go_to(&parent),
        _ => show_current(),
    }
}

/// Marks the open page, if it is a file.
pub fn page_changed(page: Option<PathBuf>) {
    let is_listed = with_panel(|p| {
        let changed = p.page != page;
        p.page = page;
        changed && p.page.as_ref().is_some_and(|page| p.shelf.row_of(page).is_some())
    });
    // Otherwise leave the list alone, since the user may be looking around in it.
    if is_listed == Some(true) {
        show_current();
    }
}

/// See `Shelf::neighbor`.
pub fn neighbor(book: &Path, forward: bool) -> Option<Option<PathBuf>> {
    with_panel(|p| p.shelf.neighbor(book, forward)).flatten()
}

pub fn set_text(text: &'static Text) {
    with_panel(|p| p.text = text);
    let Some(h) = handles() else { return };
    let cue = to_wide(text.search);
    send(h.search, EM_SETCUEBANNER, 1, cue.as_ptr() as isize);
    let root = with_panel(|p| p.quick_root).unwrap_or_default();
    let mut label = to_wide(text.quick_access);
    let item = TVITEMW {
        mask: TVIF_TEXT,
        hItem: root,
        pszText: PWSTR(label.as_mut_ptr()),
        ..Default::default()
    };
    if root.0 != 0 {
        send(h.tree, TVM_SETITEMW, 0, &raw const item as isize);
    }
    invalidate(h.panel);
}

/// Creates the fonts and sizes for the current DPI.
pub fn update_scale() {
    let Some(h) = handles() else { return };
    let font = |face: PCWSTR, size: i32| unsafe {
        CreateFontW(
            -scale(h.panel, size),
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            face,
        )
    };
    let new = (font(w!("Yu Gothic UI"), 13), font(w!("Segoe MDL2 Assets"), 15));
    let old = with_panel(|p| {
        (std::mem::replace(&mut p.font, new.0), std::mem::replace(&mut p.icon_font, new.1))
    });
    for control in [h.tree, h.list, h.search] {
        send(control, WM_SETFONT, new.0.0 as usize, 1);
    }
    send(h.tree, TVM_SETITEMHEIGHT, scale(h.panel, ROW) as usize, 0);
    unsafe {
        // The height of the images sets the height of the rows. The icons are drawn by hand.
        let images = ImageList_Create(1, scale(h.panel, ROW), ILC_COLOR, 0, 0);
        let previous = send(h.list, LVM_SETIMAGELIST, LVSIL_SMALL as usize, images.0);
        if previous != 0 {
            let _ = ImageList_Destroy(Some(HIMAGELIST(previous)));
        }
        if let Some((font, icon_font)) = old {
            let _ = DeleteObject(font.into());
            let _ = DeleteObject(icon_font.into());
        }
    }
    arrange();
}

/// Whether a window is the panel or one of its controls.
pub fn contains(hwnd: HWND) -> bool {
    handles().is_some_and(|h| h.panel == hwnd || unsafe { IsChild(h.panel, hwnd) }.as_bool())
}

pub fn is_search(hwnd: HWND) -> bool {
    handles().is_some_and(|h| h.search == hwnd)
}

/// Handles keys that the controls do not handle in a useful way. Returns whether it did.
pub fn key(hwnd: HWND, key: VIRTUAL_KEY) -> bool {
    let Some(h) = handles() else { return false };
    if hwnd == h.search && matches!(key, VK_RETURN | VK_DOWN) {
        let _ = unsafe { SetFocus(Some(h.list)) };
        select_row(h.list, 0);
        return true;
    }
    if hwnd == h.list && key == VK_BACK {
        press(Button::Up);
        return true;
    }
    false
}

// ---------------------------------------------------------------------------------------------
// Background work

fn in_background(work: impl FnOnce() -> Reply + Send + 'static) {
    let target = with_panel(|p| (p.hwnd.0 as usize, p.replies_tx.clone()));
    let Some((hwnd, tx)) = target else { return };
    std::thread::spawn(move || {
        let _ = tx.send(work());
        let hwnd = HWND(hwnd as *mut _);
        let _ = unsafe { PostMessageW(Some(hwnd), WM_REPLY, WPARAM(0), LPARAM(0)) };
    });
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let text = String::from_utf16_lossy(path.as_wide());
        CoTaskMemFree(Some(path.0.cast()));
        Some(text.into())
    }
}

/// Asks Windows for the icon and the display name of a file, a folder or a drive.
fn file_info(
    path: &str,
    attributes: FILE_FLAGS_AND_ATTRIBUTES,
    by_type: bool,
) -> (isize, i32, String) {
    let mut info = SHFILEINFOW::default();
    let mut flags = SHGFI_SYSICONINDEX | SHGFI_SMALLICON | SHGFI_DISPLAYNAME;
    if by_type {
        // Look at the extension only, without touching the file.
        flags |= SHGFI_USEFILEATTRIBUTES;
    }
    let size = size_of::<SHFILEINFOW>() as u32;
    let list =
        unsafe { SHGetFileInfoW(&HSTRING::from(path), attributes, Some(&mut info), size, flags) };
    let length = info.szDisplayName.iter().position(|c| *c == 0).unwrap_or(0);
    let name = String::from_utf16_lossy(&info.szDisplayName[..length]);
    (list as isize, info.iIcon, name)
}

fn read_icons() -> Reply {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let icon = |name: &str| file_info(name, FILE_ATTRIBUTE_NORMAL, true).1;
    let (list, folder, _) = file_info("folder", FILE_ATTRIBUTE_DIRECTORY, true);
    let mut computer =
        SHSTOCKICONINFO { cbSize: size_of::<SHSTOCKICONINFO>() as u32, ..Default::default() };
    let _ = unsafe { SHGetStockIconInfo(SIID_DESKTOPPC, SHGSI_SYSICONINDEX, &mut computer) };
    Reply::Icons(Icons {
        list,
        folder,
        archive: icon("a.zip"),
        pdf: icon("a.pdf"),
        video: icon("a.mp4"),
        image: icon("a.jpg"),
        computer: computer.iSysImageIndex,
    })
}

/// Can take many seconds if a network drive does not answer.
fn read_drives() -> Reply {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mask = unsafe { GetLogicalDrives() };
    let drives = ('A'..='Z')
        .enumerate()
        .filter(|(bit, _)| mask & 1 << bit != 0)
        .map(|(_, letter)| {
            let root = format!("{letter}:\\");
            let (_, icon, name) = file_info(&root, FILE_ATTRIBUTE_NORMAL, false);
            let label = if name.is_empty() { format!("({letter}:)") } else { name };
            Drive { label, path: root.into(), icon }
        })
        .collect();
    Reply::Drives(drives)
}

fn receive_replies() {
    while let Some(Ok(reply)) = with_panel(|p| p.replies_rx.try_recv()) {
        match reply {
            Reply::Folder { request, entries } => {
                let mut is_gone = false;
                let is_newest = with_panel(|p| {
                    let is_newest = p.request == request;
                    if is_newest {
                        is_gone = std::mem::take(&mut p.is_restoring) && entries.is_none();
                        p.shelf.set_entries(entries.unwrap_or_default());
                    }
                    is_newest
                });
                if is_gone {
                    go_home();
                } else if is_newest == Some(true) {
                    list_changed();
                    show_current();
                }
            }
            Reply::Subfolders { node, names } => add_subfolders(node, names),
            Reply::Icons(icons) => {
                fill_tree(icons);
                in_background(read_drives);
            }
            Reply::Drives(drives) => add_drives(drives),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The list

/// Lists a folder.
fn go_to(folder: &Path) {
    with_panel(|p| {
        p.shelf.go_to(folder.into());
        p.came_from = None;
    });
    reload();
}

/// Reads the listed folder again.
fn reload() {
    let request = with_panel(|p| {
        p.request += 1;
        p.is_restoring = false;
        let folder = p.shelf.folder().to_path_buf();
        let has_moved = p.saved.last.as_ref() != Some(&folder);
        p.saved.last = Some(folder.clone());
        (p.request, folder, p.shelf.len() == 0, has_moved)
    });
    let Some((request, folder, is_new, has_moved)) = request else { return };
    in_background(move || Reply::Folder { request, entries: shelf::read_folder(&folder).ok() });
    if is_new && let Some(h) = handles() {
        let _ = unsafe { SetWindowTextW(h.search, None) };
        unsafe { SetTimer(Some(h.panel), TIMER_CLEAR, CLEAR_MS, None) };
        invalidate(h.panel);
    }
    if has_moved {
        save();
    }
}

/// Brings the control in line after the rows have changed.
fn list_changed() {
    let (Some(h), Some(count)) = (handles(), with_panel(|p| p.shelf.len())) else { return };
    // Fails if the timer is not running, which is fine.
    let _ = unsafe { KillTimer(Some(h.panel), TIMER_CLEAR) };
    send(h.list, LVM_SETITEMCOUNT, count, 0);
    // The selection is kept by row, so it would now be on something else.
    let none = LVITEMW { stateMask: LVIS_SELECTED, ..Default::default() };
    send(h.list, LVM_SETITEMSTATE, usize::MAX, &raw const none as isize);
    invalidate(h.list);
    invalidate(h.panel);
}

fn select_row(list: HWND, row: usize) {
    let state = LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0);
    let item = LVITEMW { state, stateMask: state, ..Default::default() };
    send(list, LVM_SETITEMSTATE, row, &raw const item as isize);
    send(list, LVM_ENSUREVISIBLE, row, 0);
}

/// Scrolls to the open book or page and selects it.
fn show_current() {
    let Some(h) = handles() else { return };
    let row = with_panel(|p| {
        let row = |path: &Option<PathBuf>| p.shelf.row_of(path.as_deref()?);
        let found = row(&p.came_from);
        let found = found.or_else(|| row(&p.page)).or_else(|| p.shelf.row_of(&p.book));
        if p.shelf.len() > 0 {
            p.came_from = None;
        }
        found
    });
    if let Some(Some(row)) = row {
        select_row(h.list, row);
    }
    invalidate(h.list);
}

fn open_row(row: i32) {
    if let Some(Some(path)) = with_panel(|p| p.shelf.path(usize::try_from(row).ok()?)) {
        app::open_from_shelf(&path);
    }
}

fn enter_row(row: i32) {
    let folder = with_panel(|p| {
        let row = usize::try_from(row).ok()?;
        p.shelf.get(row).filter(|entry| entry.kind == Kind::Folder)?;
        p.shelf.path(row)
    });
    if let Some(Some(folder)) = folder {
        go_to(&folder);
    }
}

fn set_sort(sort: Sort) {
    with_panel(|p| {
        p.shelf.set_sort(sort);
        p.saved.sort = sort;
    });
    save();
    list_changed();
    show_current();
}

fn save() {
    with_panel(|p| p.has_changed = true);
    write_later();
}

/// Writing at once would make the clicks and drags that cause it wait for the disk.
fn write_later() {
    if let Some(h) = handles() {
        unsafe { SetTimer(Some(h.panel), TIMER_SAVE, SAVE_MS, None) };
    }
}

/// Writes what has changed since the last time.
pub fn write_changes() {
    let changes = with_panel(|p| {
        let state = std::mem::take(&mut p.has_changed).then(|| p.saved.to_text());
        (state, std::mem::take(&mut p.new_history))
    });
    let Some((state, history)) = changes else { return };
    if let Some(text) = state {
        write_data(STATE_FILE, &text);
    }
    if !history.is_empty()
        && let Some(path) = data_file(HISTORY_FILE)
    {
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        // Best effort: without the file, the check marks last until the program ends.
        if let Ok(mut file) = std::fs::File::options().append(true).create(true).open(path) {
            let _ = file.write_all(history.as_bytes());
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The tree

/// Adds an item. Items without a path are headings.
fn add_item(
    parent: HTREEITEM,
    label: &str,
    icon: i32,
    path: Option<PathBuf>,
    expands: bool,
) -> HTREEITEM {
    let (Some(h), Some(node)) = (handles(), with_panel(|p| p.nodes.len())) else {
        return HTREEITEM::default();
    };
    let mut label = to_wide(label);
    let insert = TVINSERTSTRUCTW {
        hParent: parent,
        hInsertAfter: TVI_LAST,
        Anonymous: TVINSERTSTRUCTW_0 {
            item: TVITEMW {
                mask: TVIF_TEXT | TVIF_IMAGE | TVIF_SELECTEDIMAGE | TVIF_CHILDREN | TVIF_PARAM,
                pszText: PWSTR(label.as_mut_ptr()),
                iImage: icon,
                iSelectedImage: icon,
                cChildren: TVITEMEXW_CHILDREN(i32::from(expands)),
                lParam: LPARAM(if path.is_some() { node as isize } else { -1 }),
                ..Default::default()
            },
        },
    };
    let item = HTREEITEM(send(h.tree, TVM_INSERTITEMW, 0, &raw const insert as isize));
    if let Some(path) = path {
        with_panel(|p| p.nodes.push(Node { path, item, is_loaded: false }));
    }
    item
}

fn fill_tree(icons: Icons) {
    let Some(h) = handles() else { return };
    let text = with_panel(|p| {
        p.icons = icons;
        p.text
    });
    send(h.tree, TVM_SETIMAGELIST, TVSIL_NORMAL as usize, icons.list);
    let quick = add_item(TVI_ROOT, text.unwrap().quick_access, icons.folder, None, true);
    let computer = add_item(TVI_ROOT, "PC", icons.computer, None, true);
    with_panel(|p| (p.quick_root, p.computer_root) = (quick, computer));
    fill_quick_access();
    invalidate(h.list);
}

fn add_drives(drives: Vec<Drive>) {
    let (Some(h), Some(computer)) = (handles(), with_panel(|p| p.computer_root)) else { return };
    for Drive { label, path, icon } in drives {
        add_item(computer, &label, icon, Some(path), true);
    }
    expand(h.tree, computer);
}

fn expand(tree: HWND, item: HTREEITEM) {
    send(tree, TVM_EXPAND, TVE_EXPAND.0 as usize, item.0);
}

fn fill_quick_access() {
    let Some(h) = handles() else { return };
    let state = with_panel(|p| {
        (p.quick_root, p.icons.folder, p.saved.quick_access.clone().unwrap_or_default())
    });
    let Some((root, icon, paths)) = state else { return };
    loop {
        let child = send(h.tree, TVM_GETNEXTITEM, TVGN_CHILD as usize, root.0);
        if child == 0 {
            break;
        }
        send(h.tree, TVM_DELETEITEM, 0, child);
    }
    for path in paths {
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
        add_item(root, &name, icon, Some(path), true);
    }
    expand(h.tree, root);
}

fn node_path(node: isize) -> Option<PathBuf> {
    with_panel(|p| Some(p.nodes.get(usize::try_from(node).ok()?)?.path.clone())).flatten()
}

/// Starts reading the subfolders of a node the first time. Returns whether the node has to
/// stay closed until they arrive.
fn load_node(node: isize) -> bool {
    let path = with_panel(|p| {
        let node = p.nodes.get_mut(usize::try_from(node).ok()?)?;
        (!std::mem::replace(&mut node.is_loaded, true)).then(|| node.path.clone())
    });
    let Some(Some(path)) = path else { return false };
    let node = node as usize;
    in_background(move || Reply::Subfolders { node, names: shelf::read_subfolders(&path) });
    true
}

fn add_subfolders(node: usize, names: Vec<String>) {
    let Some(h) = handles() else { return };
    let state = with_panel(|p| {
        let node = &p.nodes[node];
        (node.item, node.path.clone(), p.icons.folder)
    });
    let Some((item, path, icon)) = state else { return };
    if item.0 == 0 {
        return;
    }
    if names.is_empty() {
        let item = TVITEMW {
            mask: TVIF_CHILDREN,
            hItem: item,
            cChildren: TVITEMEXW_CHILDREN(0),
            ..Default::default()
        };
        send(h.tree, TVM_SETITEMW, 0, &raw const item as isize);
        return;
    }
    // Adding many items one by one would repaint the tree each time.
    send(h.tree, WM_SETREDRAW, 0, 0);
    for name in names {
        add_item(item, &name, icon, Some(path.join(&name)), true);
    }
    send(h.tree, WM_SETREDRAW, 1, 0);
    expand(h.tree, item);
}

/// The node under the mouse.
fn node_at_cursor(tree: HWND) -> Option<isize> {
    let mut hit = TVHITTESTINFO::default();
    unsafe {
        GetCursorPos(&mut hit.pt).ok()?;
        let _ = ScreenToClient(tree, &mut hit.pt);
    }
    send(tree, TVM_HITTEST, 0, &raw mut hit as isize);
    if hit.hItem.0 == 0 || hit.flags.0 & TVHT_ONITEM.0 == 0 {
        return None;
    }
    Some(node_of(tree, hit.hItem))
}

fn selected_node(tree: HWND) -> Option<isize> {
    let item = send(tree, TVM_GETNEXTITEM, TVGN_CARET as usize, 0);
    (item != 0).then(|| node_of(tree, HTREEITEM(item)))
}

fn node_of(tree: HWND, item: HTREEITEM) -> isize {
    let mut item = TVITEMW { mask: TVIF_PARAM, hItem: item, ..Default::default() };
    send(tree, TVM_GETITEMW, 0, &raw mut item as isize);
    item.lParam.0
}

/// Shows the menu for a folder in the tree or in the list.
fn folder_menu(hwnd: HWND, folder: &Path) {
    const ENTER: usize = 1;
    const ADD: usize = 2;
    const REMOVE: usize = 3;
    const HOME: usize = 4;
    let state =
        with_panel(|p| (p.text, p.saved.quick_access.iter().flatten().any(|path| path == folder)));
    let Some((t, is_quick)) = state else { return };
    let quick = if is_quick { (REMOVE, t.remove_quick) } else { (ADD, t.add_quick) };
    let items = [(ENTER, t.enter_folder), quick, (HOME, t.set_home)];
    match choose(hwnd, &items, None, None) {
        Some(ENTER) => go_to(folder),
        Some(command) => {
            with_panel(|p| {
                let list = p.saved.quick_access.get_or_insert_default();
                match command {
                    ADD => list.push(folder.into()),
                    REMOVE => list.retain(|path| path != folder),
                    _ => p.saved.home = Some(folder.into()),
                }
            });
            save();
            if command != HOME {
                fill_quick_access();
            }
        }
        None => {}
    }
}

/// Lets the user pick from a menu, at a screen position or at the mouse.
fn choose(
    hwnd: HWND,
    items: &[(usize, &str)],
    checked: Option<usize>,
    at: Option<POINT>,
) -> Option<usize> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (id, label) in items {
            let flags = if checked == Some(*id) { MF_STRING | MF_CHECKED } else { MF_STRING };
            let _ = AppendMenuW(menu, flags, *id, &HSTRING::from(*label));
        }
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let at = at.unwrap_or(cursor);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, None, hwnd, None).0;
        let _ = DestroyMenu(menu);
        (chosen > 0).then_some(chosen as usize)
    }
}

// ---------------------------------------------------------------------------------------------
// The panel itself

fn client_size(hwnd: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut r) };
    (r.right, r.bottom)
}

/// The width of the tree, in pixels.
fn tree_width(p: &Panel, width: i32) -> i32 {
    let wanted = scale(p.hwnd, p.saved.tree_width.unwrap_or(DEFAULT_TREE_WIDTH));
    wanted.clamp(0, (width - scale(p.hwnd, 80)).max(0))
}

/// Puts the controls in place.
fn arrange() {
    let Some(h) = handles() else { return };
    let (width, height) = client_size(h.panel);
    let s = |size| scale(h.panel, size);
    let tree = with_panel(|p| tree_width(p, width)).unwrap_or(0);
    let rows = height - s(HEADER);
    let list_x = tree + s(SPLITTER);
    let list_width = (width - list_x - s(SPLITTER)).max(0);
    let (search_x, search_y) = (s(12), s(CRUMB_ROW + BUTTON_ROW + 7));
    // The list would paint itself for every change here instead of once at the end.
    send(h.list, WM_SETREDRAW, 0, 0);
    for (control, x, y, width, height) in [
        (h.tree, s(TREE_MARGIN), s(HEADER), tree - s(TREE_MARGIN), rows),
        (h.list, list_x, s(HEADER), list_width, rows),
        (h.search, search_x, search_y, width - search_x * 2, s(18)),
    ] {
        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
        let _ = unsafe { SetWindowPos(control, None, x, y, width.max(0), height.max(0), flags) };
    }
    let bar = unsafe { GetSystemMetrics(SM_CXVSCROLL) };
    send(h.list, LVM_SETCOLUMNWIDTH, 0, (list_width - bar).max(1) as isize);
    send(h.list, WM_SETREDRAW, 1, 0);
    invalidate(h.list);
    invalidate(h.panel);
}

fn fill(dc: HDC, rect: RECT, color: COLORREF) {
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(dc, &rect, brush);
        let _ = DeleteObject(brush.into());
    }
}

fn draw_text(dc: HDC, text: &str, mut rect: RECT, color: COLORREF, format: DRAW_TEXT_FORMAT) {
    let mut text: Vec<u16> = text.encode_utf16().collect();
    let format = format | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS;
    unsafe {
        SetTextColor(dc, color);
        DrawTextW(dc, &mut text, &mut rect, format);
    }
}

fn text_width(dc: HDC, text: &str) -> i32 {
    let text: Vec<u16> = text.encode_utf16().collect();
    let mut size = SIZE::default();
    let _ = unsafe { GetTextExtentPoint32W(dc, &text, &mut size) };
    size.cx
}

fn paint(p: &mut Panel, dc: HDC, width: i32) {
    let s = |size| scale(p.hwnd, size);
    unsafe {
        SetBkMode(dc, TRANSPARENT);
        SelectObject(dc, p.font.into());
    }

    // The path, with the end kept if it does not fit.
    let count = p.shelf.len().to_string();
    let count_width = text_width(dc, &count) + s(20);
    let row = RECT { left: 0, top: 0, right: width - s(8), bottom: s(CRUMB_ROW) };
    draw_text(dc, &count, row, FOREGROUND, DT_RIGHT);
    let separator = text_width(dc, "  ›  ");
    let crumbs = breadcrumbs(p.shelf.folder());
    let widths: Vec<i32> = crumbs.iter().map(|c| text_width(dc, &c.0) + separator).collect();
    let space = width - count_width - s(8);
    let mut first = 0;
    while first + 1 < crumbs.len() && widths[first..].iter().sum::<i32>() > space {
        first += 1;
    }
    p.crumbs.clear();
    let mut x = s(8);
    let last = p.shelf.folder().to_path_buf();
    for ((name, path), width) in crumbs.into_iter().zip(widths).skip(first) {
        let right = (x + width - separator).min(space);
        let rect = RECT { left: x, right, ..row };
        draw_text(dc, &name, rect, FOREGROUND, DT_LEFT);
        x += width;
        if path != last {
            draw_text(dc, "›", RECT { left: right, right: x, ..row }, SEPARATOR, DT_CENTER);
        }
        p.crumbs.push((rect, path));
    }

    let mut rect =
        RECT { left: s(4), top: s(CRUMB_ROW), right: 0, bottom: s(CRUMB_ROW + BUTTON_ROW) };
    let sort = Sort::ALL.iter().position(|sort| *sort == p.shelf.sort()).unwrap_or(0);
    let sort = p.text.sort_names[sort];
    let sort_width = text_width(dc, sort) + s(16);
    unsafe { SelectObject(dc, p.icon_font.into()) };
    for (button, icon) in BUTTONS {
        rect.right = rect.left + s(BUTTON_WIDTH);
        let is_enabled = match button {
            Button::Back => p.shelf.can_go_back(),
            Button::Forward => p.shelf.can_go_forward(),
            Button::Up => p.shelf.folder().parent().is_some(),
            Button::Home | Button::Refresh => true,
        };
        let color = if is_enabled { ACCENT } else { DISABLED };
        draw_text(dc, &icon.to_string(), rect, color, DT_CENTER);
        rect.left = rect.right;
    }
    unsafe { SelectObject(dc, p.font.into()) };
    rect.right = rect.left + sort_width;
    draw_text(dc, sort, rect, ACCENT, DT_CENTER);
    p.sort_button = rect;

    let top = s(CRUMB_ROW + BUTTON_ROW + 2);
    let frame = RECT { left: s(6), top, right: width - s(6), bottom: top + s(26) };
    fill(dc, frame, DISABLED);
    let inside = RECT {
        left: frame.left + 1,
        top: frame.top + 1,
        right: frame.right - 1,
        bottom: frame.bottom - 1,
    };
    fill(dc, inside, BACKGROUND);
}

fn on_paint(hwnd: HWND) {
    let (width, height) = client_size(hwnd);
    let header = scale(hwnd, HEADER);
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        // Drawing the header to memory first avoids flicker.
        let memory = CreateCompatibleDC(Some(dc));
        let bitmap = CreateCompatibleBitmap(dc, width.max(1), header.max(1));
        let old = SelectObject(memory, bitmap.into());
        let all = RECT { left: 0, top: 0, right: width, bottom: header };
        fill(memory, all, BACKGROUND);
        with_panel(|p| paint(p, memory, width));
        let _ = BitBlt(dc, 0, 0, width, header, Some(memory), 0, 0, SRCCOPY);
        SelectObject(memory, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        // Only the splitters and the margin are left, since the controls are cut out.
        let margin = scale(hwnd, TREE_MARGIN);
        fill(dc, RECT { left: 0, top: header, right: margin, bottom: height }, BACKGROUND);
        fill(dc, RECT { left: margin, top: header, right: width, bottom: height }, LINE);
        let _ = EndPaint(hwnd, &ps);
    }
}

/// Draws one row of the list.
fn draw_row(list: HWND, draw: &NMCUSTOMDRAW) {
    let row = draw.dwItemSpec;
    let (dc, s) = (draw.hdc, |size| scale(list, size));
    let mut rect = RECT { left: LVIR_BOUNDS as i32, ..Default::default() };
    send(list, LVM_GETITEMRECT, row, &raw mut rect as isize);
    rect.right = client_size(list).0;
    let is_selected = send(list, LVM_GETITEMSTATE, row, LVIS_SELECTED.0 as isize) != 0;
    with_panel(|p| {
        let (Some(entry), Some(path)) = (p.shelf.get(row), p.shelf.path(row)) else { return };
        let is_current = path == p.book || p.page.as_ref() == Some(&path);
        let color = match (is_current, is_selected) {
            (true, _) => CURRENT,
            (_, true) => SELECTED,
            _ => BACKGROUND,
        };
        fill(dc, rect, color);
        if is_current {
            fill(dc, RECT { right: rect.left + s(3), ..rect }, MARK);
        }
        let icon = match entry.kind {
            Kind::Folder => p.icons.folder,
            Kind::Archive => p.icons.archive,
            Kind::Pdf => p.icons.pdf,
            Kind::Video => p.icons.video,
            Kind::Image => p.icons.image,
        };
        let size = unsafe { GetSystemMetrics(SM_CYSMICON) };
        if p.icons.list != 0 {
            let y = rect.top + (rect.bottom - rect.top - size) / 2;
            let x = rect.left + s(8);
            let _ = unsafe {
                ImageList_Draw(HIMAGELIST(p.icons.list), icon, dc, x, y, ILD_TRANSPARENT)
            };
        }
        let mut name = RECT { left: rect.left + s(14) + size, right: rect.right - s(6), ..rect };
        unsafe { SetBkMode(dc, TRANSPARENT) };
        if entry.kind != Kind::Image && p.history.contains(&path) {
            let mark = RECT { left: name.right - s(16), ..name };
            let old = unsafe { SelectObject(dc, p.icon_font.into()) };
            draw_text(dc, "\u{E73E}", mark, READ, DT_CENTER);
            unsafe { SelectObject(dc, old) };
            name.right = mark.left - s(4);
        }
        draw_text(dc, &entry.name, name, FOREGROUND, DT_LEFT);
    });
}

fn press(button: Button) {
    let changed = match button {
        Button::Home => {
            go_home();
            return;
        }
        Button::Up => {
            let state = with_panel(|p| {
                let folder = p.shelf.folder().to_path_buf();
                Some((folder.parent()?.to_path_buf(), folder))
            });
            if let Some(Some((parent, folder))) = state {
                go_to(&parent);
                with_panel(|p| p.came_from = Some(folder));
            }
            return;
        }
        Button::Back => with_panel(|p| p.shelf.go_back()),
        Button::Forward => with_panel(|p| p.shelf.go_forward()),
        Button::Refresh => Some(true),
    };
    if changed == Some(true) {
        reload();
    }
}

fn clicked(hwnd: HWND, x: i32, y: i32) {
    let s = |size| scale(hwnd, size);
    let at = POINT { x, y };
    let hit = |rect: &RECT| unsafe { PtInRect(rect, at) }.as_bool();
    if y < s(CRUMB_ROW) {
        let folder =
            with_panel(|p| p.crumbs.iter().find(|c| hit(&c.0)).map(|c| c.1.clone())).flatten();
        if let Some(folder) = folder {
            go_to(&folder);
        }
    } else if y < s(CRUMB_ROW + BUTTON_ROW) {
        let index = (x - s(4)).div_euclid(s(BUTTON_WIDTH));
        if let Some((button, _)) = usize::try_from(index).ok().and_then(|i| BUTTONS.get(i)) {
            press(*button);
            return;
        }
        let state = with_panel(|p| (p.sort_button, p.text.sort_names, p.shelf.sort()));
        let Some((rect, names, current)) = state else { return };
        if hit(&rect) {
            let mut corner = POINT { x: rect.left, y: rect.bottom };
            let _ = unsafe { ClientToScreen(hwnd, &mut corner) };
            let items: Vec<_> = (1..).zip(names).collect();
            let checked = Sort::ALL.iter().position(|sort| *sort == current).map(|i| i + 1);
            if let Some(chosen) = choose(hwnd, &items, checked, Some(corner)) {
                set_sort(Sort::ALL[chosen - 1]);
            }
        }
    }
}

/// The splitter at a position, and how far to the right its edge is from there.
fn splitter_at(hwnd: HWND, x: i32, y: i32) -> Option<(Splitter, i32)> {
    let (width, _) = client_size(hwnd);
    let s = |size| scale(hwnd, size);
    if x >= width - s(SPLITTER) {
        return Some((Splitter::Panel, width - x));
    }
    let tree = with_panel(|p| tree_width(p, width))?;
    (y >= s(HEADER) && (tree..tree + s(SPLITTER)).contains(&x))
        .then_some((Splitter::Tree, tree - x))
}

fn drag_splitter(hwnd: HWND, splitter: Splitter, x: i32) {
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as i32;
    let size = x * 96 / dpi;
    match splitter {
        Splitter::Panel => {
            with_panel(|p| p.saved.width = Some(size.max(MIN_WIDTH)));
            app::arrange_children(unsafe { GetAncestor(hwnd, GA_ROOT) });
        }
        Splitter::Tree => {
            with_panel(|p| p.saved.tree_width = Some(size.max(0)));
            arrange();
            let flags = RDW_UPDATENOW | RDW_ALLCHILDREN;
            let _ = unsafe { RedrawWindow(Some(hwnd), None, None, flags) };
        }
    }
}

fn on_notify(hwnd: HWND, lparam: LPARAM) -> isize {
    let header = unsafe { &*(lparam.0 as *const NMHDR) };
    let is_tree = header.idFrom == ID_TREE;
    match header.code {
        NM_CUSTOMDRAW if is_tree => {
            let draw = unsafe { &mut *(lparam.0 as *mut NMTVCUSTOMDRAW) };
            if draw.nmcd.dwDrawStage == CDDS_PREPAINT {
                return CDRF_NOTIFYITEMDRAW as isize;
            }
            if draw.nmcd.dwDrawStage == CDDS_ITEMPREPAINT {
                let is_selected = draw.nmcd.uItemState.contains(CDIS_SELECTED);
                draw.clrText = FOREGROUND;
                draw.clrTextBk = if is_selected { SELECTED } else { BACKGROUND };
            }
        }
        NM_CUSTOMDRAW => {
            let draw = unsafe { &*(lparam.0 as *const NMLVCUSTOMDRAW) };
            if draw.nmcd.dwDrawStage == CDDS_PREPAINT {
                return CDRF_NOTIFYITEMDRAW as isize;
            }
            if draw.nmcd.dwDrawStage == CDDS_ITEMPREPAINT {
                draw_row(header.hwndFrom, &draw.nmcd);
                return CDRF_SKIPDEFAULT as isize;
            }
        }
        // The rows are drawn above. This is for screen readers and other tools.
        LVN_GETDISPINFOW => {
            let item = unsafe { &mut (*(lparam.0 as *mut NMLVDISPINFOW)).item };
            if item.mask.contains(LVIF_TEXT) && item.cchTextMax > 0 {
                let name = with_panel(|p| Some(p.shelf.get(item.iItem as usize)?.name.clone()));
                let name = to_wide(&name.flatten().unwrap_or_default());
                let length = name.len().min(item.cchTextMax as usize);
                unsafe {
                    std::ptr::copy_nonoverlapping(name.as_ptr(), item.pszText.0, length);
                    *item.pszText.0.add(length - 1) = 0;
                }
            }
        }
        // Going back to the selected folder. A click on another one arrives as TVN_SELCHANGED.
        NM_CLICK if is_tree => {
            let node = node_at_cursor(header.hwndFrom);
            if node.is_some() && node == selected_node(header.hwndFrom) {
                node.and_then(node_path).inspect(|path| go_to(path));
            }
        }
        NM_RCLICK if is_tree => {
            if let Some(path) = node_at_cursor(header.hwndFrom).and_then(node_path) {
                folder_menu(hwnd, &path);
            }
            return 1;
        }
        TVN_SELCHANGEDW => {
            let change = unsafe { &*(lparam.0 as *const NMTREEVIEWW) };
            if matches!(change.action, TVC_BYKEYBOARD | TVC_BYMOUSE)
                && let Some(path) = node_path(change.itemNew.lParam.0)
            {
                go_to(&path);
            }
        }
        TVN_DELETEITEMW => {
            let change = unsafe { &*(lparam.0 as *const NMTREEVIEWW) };
            with_panel(|p| {
                let node = usize::try_from(change.itemOld.lParam.0).ok()?;
                p.nodes.get_mut(node)?.item = HTREEITEM::default();
                Some(())
            });
        }
        TVN_ITEMEXPANDINGW => {
            let change = unsafe { &*(lparam.0 as *const NMTREEVIEWW) };
            let is_opening = change.action == TVE_EXPAND;
            return isize::from(is_opening && load_node(change.itemNew.lParam.0));
        }
        NM_CLICK | NM_RCLICK | NM_DBLCLK if !is_tree => {
            let row = unsafe { (*(lparam.0 as *const NMITEMACTIVATE)).iItem };
            match header.code {
                NM_CLICK => open_row(row),
                NM_DBLCLK => enter_row(row),
                _ => {
                    let entry = with_panel(|p| {
                        let row = usize::try_from(row).ok()?;
                        Some((p.shelf.get(row)?.kind, p.shelf.path(row)?))
                    });
                    if let Some(Some((Kind::Folder, path))) = entry {
                        folder_menu(hwnd, &path);
                    }
                }
            }
        }
        NM_RETURN if !is_tree => {
            let next = LVNI_SELECTED as isize;
            open_row(send(header.hwndFrom, LVM_GETNEXTITEM, usize::MAX, next) as i32);
        }
        _ => {}
    }
    0
}

fn search_changed(search: HWND) {
    let mut text = [0; 256];
    let length = unsafe { GetWindowTextW(search, &mut text) } as usize;
    let text = String::from_utf16_lossy(&text[..length]);
    // Going to another folder has already cleared the search.
    if with_panel(|p| p.shelf.set_search(&text)) == Some(true) {
        list_changed();
    }
}

extern "system" fn panel_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
    match msg {
        WM_PAINT => on_paint(hwnd),
        WM_ERASEBKGND => return LRESULT(1),
        WM_SIZE => arrange(),
        WM_REPLY => receive_replies(),
        WM_TIMER if wparam.0 == TIMER_SAVE => {
            let _ = unsafe { KillTimer(Some(hwnd), TIMER_SAVE) };
            write_changes();
        }
        WM_TIMER if wparam.0 == TIMER_CLEAR => list_changed(),
        WM_DESTROY => write_changes(),
        WM_NOTIFY => return LRESULT(on_notify(hwnd, lparam)),
        WM_COMMAND if wparam.0 == ID_SEARCH | (EN_CHANGE as usize) << 16 => {
            search_changed(HWND(lparam.0 as *mut _));
        }
        WM_CTLCOLOREDIT => {
            let dc = HDC(wparam.0 as *mut _);
            unsafe {
                SetTextColor(dc, FOREGROUND);
                SetBkColor(dc, BACKGROUND);
                // A stock brush that takes its color from the device context.
                SetDCBrushColor(dc, BACKGROUND);
                return LRESULT(GetStockObject(DC_BRUSH).0 as isize);
            }
        }
        WM_LBUTTONDOWN => {
            let splitter = splitter_at(hwnd, x, y);
            with_panel(|p| p.dragging = splitter);
            if splitter.is_some() {
                app::set_resizing(true);
                unsafe { SetCapture(hwnd) };
            } else {
                clicked(hwnd, x, y);
            }
        }
        WM_MOUSEMOVE => {
            let dragging = with_panel(|p| p.dragging).flatten();
            if dragging.or_else(|| splitter_at(hwnd, x, y)).is_some()
                && let Ok(cursor) = unsafe { LoadCursorW(None, IDC_SIZEWE) }
            {
                unsafe { SetCursor(Some(cursor)) };
            }
            if let Some((splitter, distance)) = dragging {
                drag_splitter(hwnd, splitter, x + distance);
            }
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            if with_panel(|p| p.dragging.take()).flatten().is_some() {
                let _ = unsafe { ReleaseCapture() };
                app::set_resizing(false);
                save();
            }
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}
