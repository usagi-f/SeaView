//! The state of the bookshelf: the folder that is listed, its order, and what has been read.

use crate::book::{is_archive, is_image, is_pdf, is_video, natural_cmp};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Folder,
    Archive,
    Pdf,
    Video,
    Image,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    pub modified: SystemTime,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    NameUp,
    NameDown,
    DateUp,
    DateDown,
}

impl Sort {
    pub const ALL: [Self; 4] = [Self::NameUp, Self::NameDown, Self::DateUp, Self::DateDown];

    fn code(self) -> &'static str {
        match self {
            Self::NameUp => "name",
            Self::NameDown => "name-desc",
            Self::DateUp => "date",
            Self::DateDown => "date-desc",
        }
    }

    /// Folders always come first. The name decides between equal dates.
    fn compare(self, a: &Entry, b: &Entry) -> Ordering {
        let folders_first = (a.kind != Kind::Folder).cmp(&(b.kind != Kind::Folder));
        let by_name = || natural_cmp(&a.name, &b.name);
        folders_first.then_with(|| match self {
            Self::NameUp => by_name(),
            Self::NameDown => by_name().reverse(),
            Self::DateUp => a.modified.cmp(&b.modified).then_with(by_name),
            Self::DateDown => b.modified.cmp(&a.modified).then_with(by_name),
        })
    }
}

#[cfg(windows)]
fn is_hidden(metadata: &std::fs::Metadata) -> bool {
    const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
    std::os::windows::fs::MetadataExt::file_attributes(metadata) & HIDDEN_OR_SYSTEM != 0
}

#[cfg(not(windows))]
fn is_hidden(_: &std::fs::Metadata) -> bool {
    false
}

/// Reads what the bookshelf shows of a folder. This can be slow, for example on a network drive.
pub fn read_folder(path: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(path)?.flatten() {
        let Ok(metadata) = entry.metadata() else { continue };
        let path = entry.path();
        // Links do not say what they lead to, so look at the target.
        let is_folder = metadata.is_dir() || (metadata.is_symlink() && path.is_dir());
        let kind = match () {
            _ if is_hidden(&metadata) => continue,
            _ if is_folder => Kind::Folder,
            _ if is_archive(&path) => Kind::Archive,
            _ if is_pdf(&path) => Kind::Pdf,
            _ if is_video(&path) => Kind::Video,
            _ if is_image(&path) => Kind::Image,
            _ => continue,
        };
        entries.push(Entry {
            name: entry.file_name().to_string_lossy().into_owned(),
            kind,
            modified: metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
        });
    }
    Ok(entries)
}

/// The names of the folders inside a folder, in natural order.
pub fn read_subfolders(path: &Path) -> Vec<String> {
    let entries = read_folder(path).unwrap_or_default();
    let mut names: Vec<_> =
        entries.into_iter().filter(|e| e.kind == Kind::Folder).map(|e| e.name).collect();
    names.sort_by(|a, b| natural_cmp(a, b));
    names
}

#[derive(Default)]
pub struct Shelf {
    folder: PathBuf,
    entries: Vec<Entry>,
    /// Indices of the entries that match the search, in display order.
    visible: Vec<usize>,
    sort: Sort,
    search: String,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
}

impl Shelf {
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn sort(&self) -> Sort {
        self.sort
    }

    pub fn len(&self) -> usize {
        self.visible.len()
    }

    pub fn get(&self, row: usize) -> Option<&Entry> {
        self.entries.get(*self.visible.get(row)?)
    }

    pub fn path(&self, row: usize) -> Option<PathBuf> {
        Some(self.folder.join(&self.get(row)?.name))
    }

    /// The row of a file or folder, if it is listed.
    pub fn row_of(&self, path: &Path) -> Option<usize> {
        if path.parent()? != self.folder {
            return None;
        }
        let name = path.file_name()?.to_string_lossy();
        (0..self.len()).find(|row| self.get(*row).is_some_and(|e| e.name == name))
    }

    /// Goes to a folder and remembers the way back. The entries have to be set afterwards.
    pub fn go_to(&mut self, folder: PathBuf) {
        if self.folder != folder {
            let previous = std::mem::replace(&mut self.folder, folder);
            if !previous.as_os_str().is_empty() {
                self.back.push(previous);
            }
            self.forward.clear();
            self.clear();
        }
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    pub fn go_back(&mut self) -> bool {
        let Some(folder) = self.back.pop() else { return false };
        self.forward.push(std::mem::replace(&mut self.folder, folder));
        self.clear();
        true
    }

    pub fn go_forward(&mut self) -> bool {
        let Some(folder) = self.forward.pop() else { return false };
        self.back.push(std::mem::replace(&mut self.folder, folder));
        self.clear();
        true
    }

    fn clear(&mut self) {
        self.search.clear();
        self.set_entries(Vec::new());
    }

    pub fn set_entries(&mut self, entries: Vec<Entry>) {
        self.entries = entries;
        self.update();
    }

    pub fn set_sort(&mut self, sort: Sort) {
        self.sort = sort;
        self.update();
    }

    /// Shows only names that contain every word, regardless of case. Returns whether the search
    /// has changed.
    pub fn set_search(&mut self, search: &str) -> bool {
        let search = search.to_lowercase();
        if self.search == search {
            return false;
        }
        self.search = search;
        self.update();
        true
    }

    fn update(&mut self) {
        let words: Vec<&str> = self.search.split_whitespace().collect();
        let matches = |entry: &Entry| {
            words.is_empty() || {
                let name = entry.name.to_lowercase();
                words.iter().all(|word| name.contains(word))
            }
        };
        self.visible = (0..self.entries.len()).filter(|i| matches(&self.entries[*i])).collect();
        self.visible.sort_by(|a, b| self.sort.compare(&self.entries[*a], &self.entries[*b]));
    }

    /// The folder or archive listed before or after `book`. The outer `None` means that the
    /// book is not in this list, so that its neighbors have to be found in another way.
    pub fn neighbor(&self, book: &Path, forward: bool) -> Option<Option<PathBuf>> {
        let row = self.row_of(book)?;
        let is_book = |row: &usize| self.get(*row).is_some_and(|e| e.kind != Kind::Image);
        let found = if forward {
            (row + 1..self.len()).find(is_book)
        } else {
            (0..row).rev().find(is_book)
        };
        Some(found.and_then(|row| self.path(row)))
    }
}

/// The folders from the drive down to `folder`, with the names to show for them.
pub fn breadcrumbs(folder: &Path) -> Vec<(String, PathBuf)> {
    let mut crumbs: Vec<_> = folder
        .ancestors()
        .filter(|path| !path.as_os_str().is_empty())
        .map(|path| {
            let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
            (name.trim_end_matches('\\').to_string(), path.to_path_buf())
        })
        .collect();
    crumbs.reverse();
    crumbs
}

/// Remembers which books have been opened.
#[derive(Default)]
pub struct History(HashSet<String>);

impl History {
    /// More lines than this are cut when the file is read.
    const LIMIT: usize = 5000;

    fn key(path: &Path) -> String {
        path.to_string_lossy().to_lowercase()
    }

    /// Reads one path per line, the newest last. Also returns a shorter text to store
    /// instead, if the text has become too long.
    pub fn parse(text: &str) -> (Self, Option<String>) {
        let lines: Vec<&str> = text.lines().collect();
        let kept = &lines[lines.len().saturating_sub(Self::LIMIT)..];
        let history = Self(kept.iter().map(|line| line.to_lowercase()).collect());
        let shorter = (kept.len() < lines.len()).then(|| kept.join("\n") + "\n");
        (history, shorter)
    }

    /// Returns whether the path is new.
    pub fn add(&mut self, path: &Path) -> bool {
        self.0.insert(Self::key(path))
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.0.contains(&Self::key(path))
    }
}

/// What the bookshelf keeps between sessions, apart from the history.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Saved {
    pub home: Option<PathBuf>,
    /// The folder that was listed last.
    pub last: Option<PathBuf>,
    pub quick_access: Option<Vec<PathBuf>>,
    pub sort: Sort,
    /// Widths in units of 1/96 inch.
    pub width: Option<i32>,
    pub tree_width: Option<i32>,
}

impl Saved {
    pub fn parse(text: &str) -> Self {
        let mut saved = Self::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match key {
                "home" => saved.home = Some(value.into()),
                "last" => saved.last = Some(value.into()),
                // The empty line makes a list that was emptied on purpose stay empty.
                "quick" => {
                    let list = saved.quick_access.get_or_insert_default();
                    if !value.is_empty() {
                        list.push(value.into());
                    }
                }
                "sort" => {
                    let sort = Sort::ALL.into_iter().find(|sort| sort.code() == value);
                    saved.sort = sort.unwrap_or_default();
                }
                "width" => saved.width = value.parse().ok(),
                "tree_width" => saved.tree_width = value.parse().ok(),
                _ => {}
            }
        }
        saved
    }

    pub fn to_text(&self) -> String {
        let mut text = format!("sort={}\n", self.sort.code());
        for (key, path) in [("home", &self.home), ("last", &self.last)] {
            if let Some(path) = path {
                text += &format!("{key}={}\n", path.display());
            }
        }
        if let Some(list) = &self.quick_access {
            text += "quick=\n";
            for path in list {
                text += &format!("quick={}\n", path.display());
            }
        }
        for (key, value) in [("width", self.width), ("tree_width", self.tree_width)] {
            if let Some(value) = value {
                text += &format!("{key}={value}\n");
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn entry(name: &str, kind: Kind, age: u64) -> Entry {
        let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1000 - age);
        Entry { name: name.into(), kind, modified }
    }

    fn shelf() -> Shelf {
        let mut shelf = Shelf::default();
        shelf.go_to("/books".into());
        shelf.set_entries(vec![
            entry("Vol 10.zip", Kind::Archive, 1),
            entry("cover.png", Kind::Image, 2),
            entry("Vol 2.zip", Kind::Archive, 3),
            entry("extras", Kind::Folder, 5),
            entry("drafts", Kind::Folder, 4),
        ]);
        shelf
    }

    fn names(shelf: &Shelf) -> Vec<&str> {
        (0..shelf.len()).map(|row| shelf.get(row).unwrap().name.as_str()).collect()
    }

    #[test]
    fn sorts_with_folders_first() {
        let mut shelf = shelf();
        let up = ["drafts", "extras", "cover.png", "Vol 2.zip", "Vol 10.zip"];
        assert_eq!(names(&shelf), up);
        shelf.set_sort(Sort::NameDown);
        assert_eq!(names(&shelf), ["extras", "drafts", "Vol 10.zip", "Vol 2.zip", "cover.png"]);
        shelf.set_sort(Sort::DateDown);
        assert_eq!(names(&shelf), ["drafts", "extras", "Vol 10.zip", "cover.png", "Vol 2.zip"]);
        shelf.set_sort(Sort::DateUp);
        assert_eq!(names(&shelf), ["extras", "drafts", "Vol 2.zip", "cover.png", "Vol 10.zip"]);
    }

    #[test]
    fn search_needs_every_word() {
        let mut shelf = shelf();
        shelf.set_search("VOL zip");
        assert_eq!(names(&shelf), ["Vol 2.zip", "Vol 10.zip"]);
        shelf.set_search("vol 10");
        assert_eq!(names(&shelf), ["Vol 10.zip"]);
        shelf.set_search(" ");
        assert_eq!(shelf.len(), 5);
    }

    #[test]
    fn neighbors_follow_the_displayed_order() {
        let mut shelf = shelf();
        shelf.set_sort(Sort::DateDown);
        let next = |name: &str, forward| shelf.neighbor(&Path::new("/books").join(name), forward);
        // The image between the two archives is not a book.
        assert_eq!(next("Vol 10.zip", true), Some(Some("/books/Vol 2.zip".into())));
        assert_eq!(next("Vol 2.zip", false), Some(Some("/books/Vol 10.zip".into())));
        assert_eq!(next("Vol 2.zip", true), Some(None));
        assert_eq!(next("missing", true), None);
        assert_eq!(shelf.neighbor(Path::new("/other/Vol 2.zip"), true), None);
    }

    #[test]
    fn goes_back_and_forward() {
        let mut shelf = shelf();
        assert!(!shelf.can_go_back() && !shelf.go_back());
        shelf.set_search("vol");
        shelf.go_to("/books/extras".into());
        assert_eq!(shelf.len(), 0);
        shelf.go_to("/music".into());
        assert!(shelf.go_back() && shelf.go_back());
        assert_eq!(shelf.folder(), Path::new("/books"));
        assert!(shelf.go_forward());
        assert_eq!(shelf.folder(), Path::new("/books/extras"));
        // Going somewhere else drops the way forward.
        shelf.go_to("/films".into());
        assert!(!shelf.can_go_forward() && shelf.can_go_back());
    }

    #[test]
    fn splits_a_path_into_breadcrumbs() {
        let crumbs = breadcrumbs(Path::new("/books/extras"));
        let names: Vec<_> = crumbs.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(names.last(), Some(&"extras"));
        assert_eq!(crumbs[1].1, Path::new("/books"));
        assert_eq!(crumbs.len(), 3);
    }

    #[test]
    fn history_ignores_case_and_stays_short() {
        let (mut history, shorter) = History::parse("C:\\Books\\One.zip\n");
        assert!(shorter.is_none());
        assert!(history.contains(Path::new("c:\\books\\one.ZIP")));
        assert!(!history.add(Path::new("C:\\books\\one.zip")));
        assert!(history.add(Path::new("D:\\two.zip")));

        let long: String = (0..History::LIMIT + 1).map(|i| format!("{i}\n")).collect();
        let (history, shorter) = History::parse(&long);
        assert_eq!(shorter.unwrap().lines().next(), Some("1"));
        assert!(!history.contains(Path::new("0")));
    }

    #[test]
    fn saved_state_round_trips() {
        let saved = Saved {
            home: Some("C:\\Books".into()),
            last: Some("C:\\Books\\海".into()),
            quick_access: Some(vec!["D:\\a=b".into(), "E:\\日本語".into()]),
            sort: Sort::DateDown,
            width: Some(400),
            tree_width: Some(150),
        };
        assert_eq!(Saved::parse(&saved.to_text()), saved);
        let emptied = Saved { quick_access: Some(vec![]), ..Saved::default() };
        assert_eq!(Saved::parse(&emptied.to_text()), emptied);
        assert_eq!(Saved::parse(""), Saved::default());
    }

    #[test]
    fn reads_a_folder() {
        let dir = std::env::temp_dir().join(format!("seaview-shelf-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("b 10")).unwrap();
        std::fs::create_dir_all(dir.join("b 9")).unwrap();
        for name in ["a.zip", "a.png", "a.txt"] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        let mut found: Vec<_> =
            read_folder(&dir).unwrap().into_iter().map(|e| (e.kind, e.name)).collect();
        found.sort();
        let expected = [
            (Kind::Folder, "b 10"),
            (Kind::Folder, "b 9"),
            (Kind::Archive, "a.zip"),
            (Kind::Image, "a.png"),
        ];
        assert_eq!(found, expected.map(|(kind, name)| (kind, name.to_string())));
        assert_eq!(read_subfolders(&dir), ["b 9", "b 10"]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(read_folder(&dir).is_err());
    }
}
