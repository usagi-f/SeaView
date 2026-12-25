//! Dark colors for the parts of the window that Windows draws: the title bar and the menus.
//!
//! Windows has a documented way to darken the title bar only. For menus this uses the same
//! undocumented functions and messages as many other programs. Where they are missing, the
//! menus just stay light. The window keeps its standard frame in any case, so moving, snapping
//! and the window buttons work as always.

use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{
    DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ODS_FLAGS, ODS_HOTLIGHT, ODS_INACTIVE, ODS_NOACCEL, ODS_SELECTED,
};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, SystemParametersInfoForDpi};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCSTR, PWSTR, w};

/// Sent to draw the background of the menu bar.
pub const WM_UAHDRAWMENU: u32 = 0x91;
/// Sent to draw one item of the menu bar.
pub const WM_UAHDRAWMENUITEM: u32 = 0x92;

/// The first version of Windows 10 with dark menus, which is version 1809.
const FIRST_BUILD: u32 = 17763;

const BACKGROUND: COLORREF = COLORREF(0x202020);
const HOVERED: COLORREF = COLORREF(0x404040);
const TEXT: COLORREF = COLORREF(0xF0F0F0);
const INACTIVE_TEXT: COLORREF = COLORREF(0x909090);

#[repr(C)]
struct UahMenu {
    menu: HMENU,
    dc: HDC,
    flags: u32,
}

/// The start of the structure. The sizes of the item follow it.
#[repr(C)]
struct UahDrawMenuItem {
    draw: DRAWITEMSTRUCT,
    menu: UahMenu,
    position: i32,
}

/// Has Windows draw the menus of this program in dark colors. Call it before creating windows.
pub fn darken_menus() {
    type Function = unsafe extern "system" fn() -> isize;
    type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
    type FlushMenuThemes = unsafe extern "system" fn();
    const FORCE_DARK: i32 = 2;
    unsafe {
        let mut version = OSVERSIONINFOW {
            dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
            ..Default::default()
        };
        // Older versions have other functions under these numbers.
        if RtlGetVersion(&mut version).is_err() || version.dwBuildNumber < FIRST_BUILD {
            return;
        }
        let Ok(library) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
        else {
            return;
        };
        // These have numbers instead of names.
        let find = |number: usize| GetProcAddress(library, PCSTR(number as *const u8));
        if let (Some(set_mode), Some(flush)) = (find(135), find(136)) {
            std::mem::transmute::<Function, SetPreferredAppMode>(set_mode)(FORCE_DARK);
            std::mem::transmute::<Function, FlushMenuThemes>(flush)();
        }
    }
}

pub fn darken_title_bar(hwnd: HWND) {
    let dark = BOOL::from(true);
    let color = BACKGROUND;
    let size = size_of::<u32>() as u32;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast(),
            size,
        );
        // Windows 11 can also match the exact color of the rest of the window.
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, (&raw const color).cast(), size);
    }
}

fn fill(dc: HDC, rect: &RECT, color: COLORREF) {
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(dc, rect, brush);
        let _ = DeleteObject(brush.into());
    }
}

/// The menu bar in coordinates of the window, if there is one.
fn menu_bar(hwnd: HWND) -> Option<RECT> {
    unsafe {
        let mut info =
            MENUBARINFO { cbSize: size_of::<MENUBARINFO>() as u32, ..Default::default() };
        GetMenuBarInfo(hwnd, OBJID_MENU, 0, &mut info).ok()?;
        let mut window = RECT::default();
        GetWindowRect(hwnd, &mut window).ok()?;
        let bar = info.rcBar;
        Some(RECT {
            left: bar.left - window.left,
            top: bar.top - window.top,
            right: bar.right - window.left,
            bottom: bar.bottom - window.top,
        })
    }
}

/// Handles `WM_UAHDRAWMENU`.
pub fn draw_menu_bar(hwnd: HWND, lparam: LPARAM) {
    let menu = unsafe { &*(lparam.0 as *const UahMenu) };
    if let Some(bar) = menu_bar(hwnd) {
        fill(menu.dc, &bar, BACKGROUND);
    }
}

/// Handles `WM_UAHDRAWMENUITEM`.
pub fn draw_menu_item(hwnd: HWND, lparam: LPARAM) {
    let item = unsafe { &*(lparam.0 as *const UahDrawMenuItem) };
    let state = item.draw.itemState;
    let has = |flag: ODS_FLAGS| state.0 & flag.0 != 0;
    let dc = item.menu.dc;
    let mut rect = item.draw.rcItem;

    let mut text = [0; 128];
    let mut info = MENUITEMINFOW {
        cbSize: size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_STRING,
        dwTypeData: PWSTR(text.as_mut_ptr()),
        cch: text.len() as u32 - 1,
        ..Default::default()
    };
    let mut metrics =
        NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMenuItemInfoW(item.menu.menu, item.position as u32, true, &mut info);
        let _ = SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS.0,
            metrics.cbSize,
            Some((&raw mut metrics).cast()),
            0,
            GetDpiForWindow(hwnd),
        );
        let is_lit = has(ODS_HOTLIGHT) || has(ODS_SELECTED);
        fill(dc, &rect, if is_lit { HOVERED } else { BACKGROUND });
        // The underlines appear when the menu is used with the keyboard.
        let prefix = if has(ODS_NOACCEL) { DT_HIDEPREFIX } else { DRAW_TEXT_FORMAT(0) };
        let format = DT_CENTER | DT_SINGLELINE | DT_VCENTER | prefix;
        let font = CreateFontIndirectW(&metrics.lfMenuFont);
        let old = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, if has(ODS_INACTIVE) { INACTIVE_TEXT } else { TEXT });
        DrawTextW(dc, &mut text[..info.cch as usize], &mut rect, format);
        SelectObject(dc, old);
        let _ = DeleteObject(font.into());
    }
}

/// Paints over the light line that Windows draws between the menu bar and the content. Call it
/// after Windows has drawn the frame.
pub fn hide_menu_line(hwnd: HWND) {
    let Some(bar) = menu_bar(hwnd) else { return };
    let line = RECT { top: bar.bottom, bottom: bar.bottom + 1, ..bar };
    unsafe {
        let dc = GetWindowDC(Some(hwnd));
        fill(dc, &line, BACKGROUND);
        ReleaseDC(Some(hwnd), dc);
    }
}
