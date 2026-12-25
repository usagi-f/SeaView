//! Listing the pages of a folder or an archive, and natural ordering.

use std::cmp::Ordering;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

const IMAGES: &[&str] = &[
    "bmp", "dib", "jpg", "jpeg", "jpe", "jfif", "gif", "tif", "tiff", "png", "ico", "svg", "svgz",
];
const VIDEOS: &[&str] =
    &["mp4", "m4v", "mov", "wmv", "avi", "mkv", "webm", "mpg", "mpeg", "ts", "m2ts"];
const ARCHIVES: &[&str] = &["zip", "cbz", "rar", "cbr", "7z", "cb7", "lzh", "lha"];

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

pub fn is_image(path: &Path) -> bool {
    has_extension(path, IMAGES)
}

pub fn is_archive(path: &Path) -> bool {
    has_extension(path, ARCHIVES)
}

pub fn is_pdf(path: &Path) -> bool {
    has_extension(path, &["pdf"])
}

/// These play only if Windows has the codecs.
pub fn is_video(path: &Path) -> bool {
    has_extension(path, VIDEOS)
}

/// Whether a file is a book of its own.
pub fn is_book(path: &Path) -> bool {
    is_archive(path) || is_pdf(path) || is_video(path)
}

pub fn is_svg(path: &Path) -> bool {
    has_extension(path, &["svg", "svgz"])
}

/// Compares paths folder by folder, so that a folder's content stays together.
pub fn natural_path_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.split('/'), b.split('/'));
    loop {
        match (x.next(), y.next()) {
            (Some(p), Some(q)) => match natural_cmp(p, q) {
                Ordering::Equal => {}
                order => return order,
            },
            (p, q) => return p.is_some().cmp(&q.is_some()),
        }
    }
}

/// Compares names so that digit runs are ordered by value ("2" before "10").
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a, b);
    loop {
        let (Some(cx), Some(cy)) = (x.chars().next(), y.chars().next()) else {
            // Equal apart from case or leading zeros: fall back to a total order.
            return x.len().cmp(&y.len()).then_with(|| a.cmp(b));
        };
        if cx.is_ascii_digit() && cy.is_ascii_digit() {
            let (nx, rx) = split_digits(x);
            let (ny, ry) = split_digits(y);
            let order = nx.len().cmp(&ny.len()).then_with(|| nx.cmp(ny));
            if order != Ordering::Equal {
                return order;
            }
            (x, y) = (rx, ry);
        } else {
            let order = cx.to_lowercase().cmp(cy.to_lowercase());
            if order != Ordering::Equal {
                return order;
            }
            (x, y) = (&x[cx.len_utf8()..], &y[cy.len_utf8()..]);
        }
    }
}

/// Splits off the leading digit run, without its leading zeros.
fn split_digits(s: &str) -> (&str, &str) {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    (s[..end].trim_start_matches('0'), &s[end..])
}

/// Where the bytes of a page come from.
#[derive(Clone)]
pub enum Source {
    File(PathBuf),
    #[cfg(windows)]
    Entry(Arc<crate::archive::Container>, u32),
    #[cfg(windows)]
    Pdf(Arc<crate::pdf::Document>, u32),
}

pub struct Page {
    pub name: String,
    pub source: Source,
}

/// The pages of one folder, archive or PDF. Those of an archive arrive while it is being listed.
#[derive(Default)]
pub struct Book {
    /// The folder or the file.
    pub location: PathBuf,
    pub pages: Vec<Page>,
    pub is_listing: bool,
    /// Tells the threads that work on this book to stop.
    pub cancel: Cancel,
}

/// A flag that turns on when the book is dropped.
#[derive(Default)]
pub struct Cancel(pub Arc<AtomicBool>);

impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

impl Book {
    /// Lists a folder, or the folder of an image. Also returns the page to start at.
    pub fn open_folder(path: &Path) -> io::Result<(Self, usize)> {
        let path = std::path::absolute(path)?;
        let is_dir = path.metadata()?.is_dir();
        let dir = if is_dir { path.as_path() } else { path.parent().unwrap_or(&path) };

        let page = |path: PathBuf| Page { name: file_name(&path), source: Source::File(path) };
        let mut pages = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            if is_image(&entry.path()) && !entry.file_type()?.is_dir() {
                pages.push(page(entry.path()));
            }
        }
        pages.sort_by(|a, b| natural_cmp(&a.name, &b.name));

        let mut start = 0;
        if !is_dir {
            // Windows file names are case-insensitive, so the given name may differ in case.
            let name = file_name(&path).to_lowercase();
            start = pages.iter().position(|p| p.name.to_lowercase() == name).unwrap_or_else(|| {
                // Not a known extension, but the user asked for it: let the decoder decide.
                pages.insert(0, page(path.clone()));
                0
            });
        }
        Ok((Self { location: dir.into(), pages, ..Self::default() }, start))
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Finds the folder or archive before or after `location` in the folder that holds it.
pub fn neighbor(location: &Path, forward: bool) -> Option<PathBuf> {
    let current = file_name(location);
    std::fs::read_dir(location.parent()?)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() || is_book(path))
        .map(|path| (file_name(&path), path))
        .filter(|(name, _)| {
            let wanted = if forward { Ordering::Greater } else { Ordering::Less };
            natural_cmp(name, &current) == wanted
        })
        .min_by(|a, b| {
            let order = natural_cmp(&a.0, &b.0);
            if forward { order } else { order.reverse() }
        })
        .map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_numbers_by_value() {
        let mut names = vec!["p10.png", "P2.png", "p1.png", "p02.png", "a.png", "p1b.png"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, ["a.png", "p1.png", "p1b.png", "P2.png", "p02.png", "p10.png"]);
    }

    #[test]
    fn handles_numbers_longer_than_any_integer_type() {
        let big = "9".repeat(60);
        assert_eq!(natural_cmp(&big, &format!("1{big}")), Ordering::Less);
    }

    #[test]
    fn orders_paths_folder_by_folder() {
        let mut paths = vec!["b/1", "a b/1", "a/10", "a/2", "a"];
        paths.sort_by(|a, b| natural_path_cmp(a, b));
        assert_eq!(paths, ["a", "a/2", "a/10", "a b/1", "b/1"]);
    }

    #[test]
    fn extensions_ignore_case() {
        assert!(is_image(Path::new("a.JPG")));
        assert!(!is_image(Path::new("a.txt")));
        assert!(!is_image(Path::new("png")));
        assert!(is_archive(Path::new("a.b.CBZ")));
        assert!(!is_archive(Path::new("a.png")));
    }

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("seaview-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lists_a_folder() {
        let dir = test_dir("list");
        std::fs::create_dir_all(dir.join("folder.png")).unwrap();
        for name in ["10.png", "2.PNG", "1.jpg", "notes.txt", "other.dat"] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        let open = |path: &Path| {
            let (book, start) = Book::open_folder(path).unwrap();
            assert_eq!(book.location, dir);
            (book.pages.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), start)
        };
        let names = ["1.jpg", "2.PNG", "10.png"].map(String::from).to_vec();
        assert_eq!(open(&dir), (names.clone(), 0));
        assert_eq!(open(&dir.join("2.PNG")), (names, 1));
        let (names, start) = open(&dir.join("other.dat"));
        assert_eq!((names.len(), names[start].as_str()), (4, "other.dat"));
        assert!(Book::open_folder(&dir.join("missing.png")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn finds_neighboring_books() {
        let dir = test_dir("neighbor");
        std::fs::create_dir_all(dir.join("vol 2")).unwrap();
        for name in ["vol 1.zip", "vol 10.CBZ", "vol 3.txt"] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        let next = |name: &str, forward| neighbor(&dir.join(name), forward);
        assert_eq!(next("vol 1.zip", true), Some(dir.join("vol 2")));
        assert_eq!(next("vol 2", true), Some(dir.join("vol 10.CBZ")));
        assert_eq!(next("vol 10.CBZ", true), None);
        assert_eq!(next("vol 10.CBZ", false), Some(dir.join("vol 2")));
        assert_eq!(next("vol 1.zip", false), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
