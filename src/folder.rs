//! Folder listing, natural ordering and page navigation.

use std::cmp::Ordering;
use std::io;
use std::path::{Path, PathBuf};

const EXTENSIONS: &[&str] = &[
    "bmp", "dib", "jpg", "jpeg", "jpe", "jfif", "gif", "tif", "tiff", "png", "ico",
];

pub fn is_supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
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

/// The images of one folder and the page being shown.
#[derive(Debug, Default)]
pub struct Book {
    pages: Vec<PathBuf>,
    index: usize,
}

impl Book {
    /// Opens a folder at its first page, or the folder of an image at that image.
    pub fn open(path: &Path) -> io::Result<Self> {
        let path = std::path::absolute(path)?;
        let is_dir = path.metadata()?.is_dir();
        let dir = if is_dir {
            path.as_path()
        } else {
            path.parent().unwrap_or(&path)
        };

        let mut pages = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let page = entry.path();
            if is_supported(&page) && !entry.file_type()?.is_dir() {
                pages.push((entry.file_name().to_string_lossy().into_owned(), page));
            }
        }
        pages.sort_by(|a, b| natural_cmp(&a.0, &b.0));
        let mut pages: Vec<PathBuf> = pages.into_iter().map(|p| p.1).collect();

        let mut index = 0;
        if !is_dir {
            // Windows file names are case-insensitive, so the given name may differ in case.
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            let same = |p: &PathBuf| {
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase()
                    == name
            };
            index = pages.iter().position(same).unwrap_or_else(|| {
                // Not a known extension, but the user asked for it: let the decoder decide.
                pages.insert(0, path.clone());
                0
            });
        }
        Ok(Self { pages, index })
    }

    pub fn len(&self) -> usize {
        self.pages.len()
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn current(&self) -> Option<&Path> {
        self.pages.get(self.index).map(PathBuf::as_path)
    }

    /// Moves to a page, clamped to the book. Returns whether the page changed.
    pub fn go_to(&mut self, index: usize) -> bool {
        let index = index.min(self.pages.len().saturating_sub(1));
        std::mem::replace(&mut self.index, index) != index
    }

    pub fn step(&mut self, delta: isize) -> bool {
        self.go_to(self.index.saturating_add_signed(delta))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_numbers_by_value() {
        let mut names = vec!["p10.png", "P2.png", "p1.png", "p02.png", "a.png", "p1b.png"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            ["a.png", "p1.png", "p1b.png", "P2.png", "p02.png", "p10.png"]
        );
    }

    #[test]
    fn handles_numbers_longer_than_any_integer_type() {
        let big = "9".repeat(60);
        assert_eq!(natural_cmp(&big, &format!("1{big}")), Ordering::Less);
    }

    #[test]
    fn supported_extensions_ignore_case() {
        assert!(is_supported(Path::new("a.JPG")));
        assert!(!is_supported(Path::new("a.txt")));
        assert!(!is_supported(Path::new("png")));
    }

    #[test]
    fn opens_and_navigates_a_folder() {
        let dir = std::env::temp_dir().join(format!("seaview-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("folder.png")).unwrap();
        for name in ["10.png", "2.PNG", "1.jpg", "notes.txt", "other.dat"] {
            std::fs::write(dir.join(name), b"").unwrap();
        }

        let mut book = Book::open(&dir).unwrap();
        assert_eq!((book.len(), book.index()), (3, 0));
        assert!(!book.step(-1));
        assert!(book.step(1));
        assert!(book.current().unwrap().ends_with("2.PNG"));
        assert!(book.go_to(99));
        assert_eq!(book.index(), 2);
        assert!(!book.step(1));

        assert_eq!(Book::open(&dir.join("2.PNG")).unwrap().index(), 1);
        let odd = Book::open(&dir.join("other.dat")).unwrap();
        assert_eq!((odd.len(), odd.index()), (4, 0));
        assert!(Book::open(&dir.join("missing.png")).is_err());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn empty_book_is_safe() {
        let mut book = Book::default();
        assert!(book.current().is_none());
        assert!(!book.step(1));
        assert!(!book.go_to(5));
    }
}
