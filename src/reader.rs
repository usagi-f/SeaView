//! The reading state: which pages are shown, which are being loaded, and moving between them.

use crate::book::{Book, Page, Source};
use crate::decode::Pixels;
use crate::layout::{Fit, is_wide};
use crate::loader::{Job, Key, Loaded, Loader};
use crate::settings::Settings;
use crate::spread::{self, Anchor};
use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

/// What the middle of the window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Nothing opened yet.
    Empty,
    Loading,
    Pages,
    /// The current page could not be decoded.
    Broken,
    NoImages,
    OpenFailed,
    /// Archives need 7z.dll, which is missing.
    No7z,
    /// The book is a video, which covers the image area.
    Video,
    VideoFailed,
}

pub struct Reader {
    pub status: Status,
    // `book` comes before `loader`: dropping it lets the loader's threads finish early.
    book: Book,
    book_id: u64,
    anchor: Anchor,
    /// The pages on screen. They stay there until the ones at `anchor` are ready.
    shown: Range<usize>,
    cache: HashMap<usize, Loaded>,
    loader: Loader,
    pub settings: Settings,
    fit: Fit,
    /// How many times the pages on screen are magnified, rounded up to a power of two.
    detail: u32,
    /// While the window is being resized, pages are not decoded again for every size.
    is_resizing: bool,
}

impl Reader {
    pub fn new(loader: Loader, settings: Settings) -> Self {
        Self {
            status: Status::Empty,
            book: Book::default(),
            book_id: 0,
            anchor: Anchor::StartingAt(0),
            shown: 0..0,
            cache: HashMap::new(),
            loader,
            settings,
            fit: Fit { area: (0, 0), two_pages: settings.two_pages, enlarge: settings.enlarge },
            detail: 1,
            is_resizing: false,
        }
    }

    pub fn book(&self) -> &Book {
        &self.book
    }

    pub fn book_id(&self) -> u64 {
        self.book_id
    }

    pub fn count(&self) -> usize {
        self.book.pages.len()
    }

    pub fn shown(&self) -> Range<usize> {
        self.shown.clone()
    }

    /// Whether the pages on screen are the ones that the reader went to.
    pub fn is_settled(&self) -> bool {
        !self.shown.is_empty() && self.anchor == Anchor::StartingAt(self.shown.start)
    }

    /// The page that the reader is at, even if it is not on screen yet.
    pub fn current(&self) -> usize {
        let (Anchor::StartingAt(page) | Anchor::EndingAt(page)) = self.anchor;
        page
    }

    /// The decoded pages on screen, and the sizes at which they are shown.
    pub fn pixels(&self) -> impl Iterator<Item = (usize, &Pixels)> {
        self.shown
            .clone()
            .filter_map(|page| Some((page, self.cache.get(&page)?.result.as_ref().ok()?)))
    }

    pub fn sizes(&self) -> Vec<(u32, u32)> {
        self.pixels().map(|(_, p)| self.fit.page_size(p.full_size)).collect()
    }

    pub fn open(&mut self, book: Book, start: usize, status: Status) {
        self.book_id += 1;
        self.book = book;
        self.anchor = Anchor::StartingAt(start);
        self.shown = 0..0;
        self.cache.clear();
        self.status = status;
        self.refresh();
    }

    pub fn add_pages(&mut self, book_id: u64, pages: Vec<Page>) {
        if book_id == self.book_id {
            self.book.pages.extend(pages);
            self.refresh();
        }
    }

    pub fn finish_listing(&mut self, book_id: u64, ok: bool) {
        if book_id == self.book_id {
            self.book.is_listing = false;
            if self.count() == 0 {
                self.status = if ok { Status::NoImages } else { Status::OpenFailed };
            }
        }
    }

    pub fn receive(&mut self) {
        for loaded in self.loader.take() {
            if loaded.key.book == self.book_id {
                self.cache.insert(loaded.key.page, loaded);
            }
        }
        self.refresh();
    }

    pub fn resize(&mut self, area: (u32, u32)) {
        self.fit.area = area;
        self.refresh();
    }

    pub fn set_resizing(&mut self, is_resizing: bool) {
        self.is_resizing = is_resizing;
        self.refresh();
    }

    /// Has the pages on screen decoded with enough pixels for this zoom.
    pub fn set_zoom(&mut self, zoom: f32) {
        // An almost unnoticeable zoom is not worth decoding everything again.
        let detail = ((zoom - 0.05).ceil().max(1.0) as u32).next_power_of_two();
        if self.detail != detail {
            self.detail = detail;
            self.refresh();
        }
    }

    /// How far turned pages may be magnified to fit the window. Without enlarging, this ends at
    /// their original size.
    pub fn max_fit_zoom(&self) -> f32 {
        if self.settings.enlarge {
            return f32::INFINITY;
        }
        let ratio = |(_, p): (usize, &Pixels)| {
            p.full_size.0 as f32 / self.fit.page_size(p.full_size).0 as f32
        };
        self.pixels().map(ratio).fold(1.0, f32::max)
    }

    pub fn change_settings(&mut self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.settings);
        self.fit.two_pages = self.settings.two_pages;
        self.fit.enlarge = self.settings.enlarge;
        self.refresh();
    }

    /// Shows the pages at the anchor if they are ready, and requests what is missing.
    fn refresh(&mut self) {
        let count = self.count();
        if count == 0 {
            self.loader.set_jobs(Vec::new());
            return;
        }
        let options = spread::Options {
            two_pages: self.settings.two_pages,
            first_alone: self.settings.first_alone,
        };
        // A page that cannot be decoded gets the message area for itself.
        let wide = |page: usize| {
            let loaded = self.cache.get(&page)?;
            Some(loaded.result.as_ref().map_or(true, |p| is_wide(p.full_size)))
        };
        let ready = spread::resolve(self.anchor, count, options, wide)
            .ok()
            .filter(|range| range.clone().all(|page| self.cache.contains_key(&page)));
        if let Some(range) = ready {
            self.anchor = Anchor::StartingAt(range.start);
            let broken = range.clone().any(|page| self.cache[&page].result.is_err());
            self.status = if broken { Status::Broken } else { Status::Pages };
            if self.shown != range {
                self.shown = range;
                // Other pages start without magnification.
                self.detail = 1;
            }
        } else if self.shown.is_empty() {
            self.status = Status::Loading;
        }

        // Without a window size there is nothing to scale the pages to.
        if self.fit.area.0 == 0 || self.fit.area.1 == 0 {
            return;
        }
        let wanted = spread::wanted(self.anchor, count, options.two_pages);
        self.cache.retain(|page, _| wanted.contains(page) || self.shown.contains(page));
        let detail = |page: usize| if self.shown.contains(&page) { self.detail } else { 1 };
        let is_current = |page: &usize| match self.cache.get(page).map(|l| &l.result) {
            Some(Ok(_)) if self.is_resizing => true,
            // Pages scaled for another window size are used until the new ones are ready.
            Some(Ok(p)) => {
                let wanted = self.fit.decode_size(p.full_size, detail(*page));
                // After zooming out, the pages on screen may keep their extra pixels.
                let keep_extra = self.shown.contains(page) && p.width > wanted.0;
                (p.width, p.height) == wanted || keep_extra
            }
            Some(Err(_)) => true,
            None => false,
        };
        let job = |page: usize| Job {
            key: Key { book: self.book_id, page, fit: self.fit, detail: detail(page) },
            source: self.book.pages[page].source.clone(),
        };
        self.loader.set_jobs(wanted.into_iter().filter(|p| !is_current(p)).map(job).collect());
    }

    fn move_to(&mut self, anchor: Anchor) -> bool {
        if self.anchor == anchor {
            return false;
        }
        self.anchor = anchor;
        self.refresh();
        true
    }

    fn step(&self) -> usize {
        if self.settings.two_pages { 2 } else { 1 }
    }

    // The methods below return whether the reader went to another page.

    pub fn next(&mut self) -> bool {
        // While the current pages are still loading, assume that they are a full spread.
        let next = match self.anchor {
            _ if self.is_settled() => self.shown.end,
            Anchor::StartingAt(page) => page + self.step(),
            Anchor::EndingAt(page) => page + 1,
        };
        next < self.count() && self.move_to(Anchor::StartingAt(next))
    }

    pub fn previous(&mut self) -> bool {
        let previous = match self.anchor {
            Anchor::StartingAt(page) => page.checked_sub(1),
            Anchor::EndingAt(page) => page.checked_sub(self.step()),
        };
        previous.is_some_and(|page| self.move_to(Anchor::EndingAt(page)))
    }

    /// Goes to the page with this file. Returns `None` if it is not in the book.
    pub fn go_to_file(&mut self, path: &Path) -> Option<bool> {
        let is_it = |page: &Page| matches!(&page.source, Source::File(file) if file == path);
        let page = self.book.pages.iter().position(is_it)?;
        Some(self.move_to(Anchor::StartingAt(page)))
    }

    /// Moves by a single page even in a two-page spread, which changes the pages that are paired.
    pub fn shift(&mut self, forward: bool) -> bool {
        let page = spread::shifted(self.anchor, self.count(), self.settings.two_pages, forward);
        page.is_some_and(|page| self.move_to(Anchor::StartingAt(page)))
    }

    pub fn go_to(&mut self, page: usize) -> bool {
        let last = self.count().saturating_sub(1);
        if page < last || last == 0 {
            return self.move_to(Anchor::StartingAt(page.min(last)));
        }
        // End on a full spread, unless it is already there.
        let is_there = self.is_settled() && self.shown.end > last;
        !is_there && self.move_to(Anchor::EndingAt(last))
    }
}
