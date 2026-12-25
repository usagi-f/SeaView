//! Command IDs and the menu bar.

use crate::i18n::Lang;
use crate::settings::Settings;
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result};

pub const OPEN: u32 = 100;
pub const OPEN_FOLDER: u32 = 101;
pub const EXIT: u32 = 102;
pub const PREV: u32 = 200;
pub const NEXT: u32 = 201;
pub const FIRST: u32 = 202;
pub const LAST: u32 = 203;
pub const PREV_BOOK: u32 = 204;
pub const NEXT_BOOK: u32 = 205;
pub const PREV_ONE: u32 = 206;
pub const NEXT_ONE: u32 = 207;
pub const LANG_EN: u32 = 300;
pub const LANG_JA: u32 = 301;
pub const FULLSCREEN: u32 = 400;
pub const BOOKSHELF: u32 = 407;
pub const SLIDESHOW: u32 = 401;
pub const ZOOM_IN: u32 = 402;
pub const ZOOM_OUT: u32 = 403;
pub const ROTATE_LEFT: u32 = 404;
pub const ROTATE_RIGHT: u32 = 405;
pub const RESET_VIEW: u32 = 406;
pub const ENLARGE: u32 = 408;
/// The first of the commands for `INTERVALS`.
pub const INTERVAL: u32 = 410;
/// The slideshow intervals to choose from, in seconds.
pub const INTERVALS: [u32; 5] = [2, 3, 5, 10, 30];
pub const ONE_PAGE: u32 = 500;
pub const TWO_PAGES: u32 = 501;
pub const FIRST_ALONE: u32 = 502;
pub const RIGHT_TO_LEFT: u32 = 503;
pub const LEFT_TO_RIGHT: u32 = 504;

pub fn language(settings: &Settings) -> Lang {
    let system = || Lang::from_langid(unsafe { GetUserDefaultUILanguage() });
    settings.lang.unwrap_or_else(system)
}

/// Creates a menu from command IDs and labels. An ID of 0 is a separator.
fn popup(items: &[(u32, &str)]) -> Result<HMENU> {
    unsafe {
        let menu = CreatePopupMenu()?;
        for (id, label) in items {
            if *id == 0 {
                AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
            } else {
                AppendMenuW(menu, MF_STRING, *id as usize, &HSTRING::from(*label))?;
            }
        }
        Ok(menu)
    }
}

/// Marks one of two neighboring items as the current choice.
fn choose(menu: HMENU, first: u32, second: u32, is_second: bool) -> Result<()> {
    let current = if is_second { second } else { first };
    unsafe { CheckMenuRadioItem(menu, first, second, current, MF_BYCOMMAND.0) }
}

pub fn build(settings: &Settings, slideshow: bool) -> Result<HMENU> {
    let lang = language(settings);
    let t = lang.text();
    // The keys that turn pages follow the reading direction.
    let (left, right) = if lang == Lang::Ja { ("←", "→") } else { ("Left", "Right") };
    let (next, prev) = if settings.right_to_left { (left, right) } else { (right, left) };

    let file = popup(&[(OPEN, t.open), (OPEN_FOLDER, t.open_folder), (0, ""), (EXIT, t.exit)])?;
    let labels = INTERVALS.map(|seconds| format!("{seconds} {}", t.seconds));
    let items: Vec<_> = (INTERVAL..).zip(labels.iter().map(String::as_str)).collect();
    let interval = popup(&items)?;
    let view = popup(&[
        (BOOKSHELF, t.bookshelf),
        (FULLSCREEN, t.fullscreen),
        (0, ""),
        (ZOOM_IN, t.zoom_in),
        (ZOOM_OUT, t.zoom_out),
        (ROTATE_LEFT, t.rotate_left),
        (ROTATE_RIGHT, t.rotate_right),
        (RESET_VIEW, t.reset_view),
        (ENLARGE, t.enlarge),
        (0, ""),
        (SLIDESHOW, t.slideshow),
    ])?;
    unsafe {
        AppendMenuW(view, MF_POPUP, interval.0 as usize, &HSTRING::from(t.interval))?;
        for (id, seconds) in (INTERVAL..).zip(INTERVALS) {
            if seconds == settings.slideshow_seconds {
                CheckMenuItem(interval, id, MF_CHECKED.0);
            }
        }
        if settings.enlarge {
            CheckMenuItem(view, ENLARGE, MF_CHECKED.0);
        }
        if settings.show_shelf {
            CheckMenuItem(view, BOOKSHELF, MF_CHECKED.0);
        }
        if slideshow {
            CheckMenuItem(view, SLIDESHOW, MF_CHECKED.0);
        }
    }
    let jump = popup(&[
        (PREV, &format!("{}\t{prev}", t.prev)),
        (NEXT, &format!("{}\t{next}", t.next)),
        (PREV_ONE, &format!("{}\tShift+{prev}", t.prev_one)),
        (NEXT_ONE, &format!("{}\tShift+{next}", t.next_one)),
        (0, ""),
        (FIRST, &format!("{}\tCtrl+{prev}", t.first)),
        (LAST, &format!("{}\tCtrl+{next}", t.last)),
        (0, ""),
        (PREV_BOOK, t.prev_book),
        (NEXT_BOOK, t.next_book),
    ])?;
    let page = popup(&[
        (ONE_PAGE, t.one_page),
        (TWO_PAGES, t.two_pages),
        (0, ""),
        (RIGHT_TO_LEFT, t.right_to_left),
        (LEFT_TO_RIGHT, t.left_to_right),
        (0, ""),
        (FIRST_ALONE, t.first_alone),
    ])?;
    choose(page, ONE_PAGE, TWO_PAGES, settings.two_pages)?;
    choose(page, RIGHT_TO_LEFT, LEFT_TO_RIGHT, !settings.right_to_left)?;
    if settings.first_alone {
        unsafe { CheckMenuItem(page, FIRST_ALONE, MF_CHECKED.0) };
    }
    // Language names stay in their own language so that they can always be found.
    let option = popup(&[(LANG_EN, "English"), (LANG_JA, "日本語")])?;
    choose(option, LANG_EN, LANG_JA, lang == Lang::Ja)?;

    unsafe {
        let bar = CreateMenu()?;
        for (menu, label) in
            [(file, t.file), (view, t.view), (jump, t.jump), (page, t.page), (option, t.option)]
        {
            AppendMenuW(bar, MF_POPUP, menu.0 as usize, &HSTRING::from(label))?;
        }
        Ok(bar)
    }
}

/// Replaces the menu bar of a window, or removes it. The flag tells if a slideshow runs.
pub fn replace(hwnd: windows::Win32::Foundation::HWND, settings: Option<(&Settings, bool)>) {
    let menu = settings.and_then(|(settings, slideshow)| build(settings, slideshow).ok());
    unsafe {
        let old = GetMenu(hwnd);
        let _ = SetMenu(hwnd, menu);
        if !old.is_invalid() {
            let _ = DestroyMenu(old);
        }
    }
}
