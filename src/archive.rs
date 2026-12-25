//! Archives as a source of pages, including archives inside archives.

use crate::book::{Page, Source, is_archive, is_image, is_pdf, natural_path_cmp};
use crate::pdf;
use crate::sevenzip::{Archive, Sink};
use crate::temp::TempDir;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};

/// Deep enough for real books, and stops archives that contain themselves.
const MAX_DEPTH: u32 = 5;
/// No page comes close to this; a larger one is damaged or hostile.
const MAX_PAGE_BYTES: usize = 1 << 30;

/// An opened archive. All methods can be called from any thread.
pub struct Container {
    // Dropped before `temp`, because this keeps a file in that folder open.
    archive: Mutex<Archive>,
    /// Images, nested archives and PDFs, in reading order.
    entries: Vec<(String, u32)>,
    solid: Option<Solid>,
    temp: Arc<TempDir>,
    cancelled: Arc<AtomicBool>,
}

/// Reaching an item of a solid archive means unpacking everything before it. So the first
/// request unpacks the whole archive to files, in one pass, and requests wait for their item.
#[derive(Default)]
struct Solid {
    state: Mutex<SolidState>,
    changed: Condvar,
}

#[derive(Default)]
struct SolidState {
    started: bool,
    finished: bool,
    files: HashMap<u32, PathBuf>,
}

fn new_file(temp: &TempDir) -> (PathBuf, io::Result<File>) {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let path = temp.path().join(NEXT.fetch_add(1, Relaxed).to_string());
    let file = File::create(&path);
    (path, file)
}

/// Whether an entry holds pages of its own.
fn is_nested(path: &Path) -> bool {
    is_archive(path) || is_pdf(path)
}

impl Container {
    fn open(path: &Path, temp: &Arc<TempDir>, cancelled: &Arc<AtomicBool>) -> io::Result<Self> {
        let archive = Archive::open(path).map_err(io::Error::other)?;
        let mut entries: Vec<_> = archive
            .items
            .iter()
            .filter(|item| {
                let path = Path::new(&item.path);
                // macOS adds resource forks that look like images.
                (is_image(path) || is_nested(path)) && !item.path.starts_with("__MACOSX/")
            })
            .map(|item| (item.path.clone(), item.index))
            .collect();
        entries.sort_by(|a, b| natural_path_cmp(&a.0, &b.0));
        Ok(Self {
            solid: archive.solid.then(Solid::default),
            archive: Mutex::new(archive),
            entries,
            temp: temp.clone(),
            cancelled: cancelled.clone(),
        })
    }

    /// Reads one entry into memory.
    pub fn read(self: &Arc<Self>, index: u32) -> io::Result<Vec<u8>> {
        if self.solid.is_some() {
            return std::fs::read(self.unpacked(index)?);
        }
        let data = Arc::new(Mutex::new(Vec::new()));
        self.extract_one(index, Box::new(Memory(data.clone())))?;
        Ok(std::mem::take(&mut *data.lock().unwrap()))
    }

    /// Provides one entry as a file, which lives as long as the book.
    fn file(self: &Arc<Self>, index: u32) -> io::Result<PathBuf> {
        if self.solid.is_some() {
            return self.unpacked(index);
        }
        let (path, file) = new_file(&self.temp);
        self.extract_one(index, Box::new(file?))?;
        Ok(path)
    }

    fn extract_one(&self, index: u32, writer: Box<dyn Write + Send>) -> io::Result<()> {
        let mut sink = One { writer: Some(writer), ok: false, cancelled: &self.cancelled };
        let archive = self.archive.lock().unwrap();
        archive.extract(&[index], &mut sink).map_err(io::Error::other)?;
        if sink.ok { Ok(()) } else { Err(io::ErrorKind::InvalidData.into()) }
    }

    /// Waits until an entry of a solid archive has been unpacked.
    fn unpacked(self: &Arc<Self>, index: u32) -> io::Result<PathBuf> {
        let solid = self.solid.as_ref().unwrap();
        let mut state = solid.state.lock().unwrap();
        if !std::mem::replace(&mut state.started, true) {
            let this = self.clone();
            std::thread::spawn(move || this.unpack_all());
        }
        loop {
            if let Some(path) = state.files.get(&index) {
                return Ok(path.clone());
            }
            if state.finished {
                return Err(io::ErrorKind::InvalidData.into());
            }
            state = solid.changed.wait(state).unwrap();
        }
    }

    fn unpack_all(&self) {
        let solid = self.solid.as_ref().unwrap();
        let mut indices: Vec<u32> = self.entries.iter().map(|e| e.1).collect();
        indices.sort_unstable();
        let mut sink = All { container: self, solid, path: PathBuf::new() };
        // On an error, the pages unpacked so far stay readable.
        let _ = self.archive.lock().unwrap().extract(&indices, &mut sink);
        solid.state.lock().unwrap().finished = true;
        solid.changed.notify_all();
    }
}

struct Memory(Arc<Mutex<Vec<u8>>>);

impl Write for Memory {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut data = self.0.lock().unwrap();
        if data.len() + bytes.len() > MAX_PAGE_BYTES {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        data.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct One<'a> {
    writer: Option<Box<dyn Write + Send>>,
    ok: bool,
    cancelled: &'a AtomicBool,
}

impl Sink for One<'_> {
    fn begin(&mut self, _index: u32) -> io::Result<Box<dyn Write + Send>> {
        self.writer.take().ok_or_else(|| io::ErrorKind::Other.into())
    }

    fn end(&mut self, _index: u32, ok: bool) {
        self.ok = ok;
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Relaxed)
    }
}

struct All<'a> {
    container: &'a Container,
    solid: &'a Solid,
    path: PathBuf,
}

impl Sink for All<'_> {
    fn begin(&mut self, _index: u32) -> io::Result<Box<dyn Write + Send>> {
        let (path, file) = new_file(&self.container.temp);
        self.path = path;
        Ok(Box::new(file?))
    }

    fn end(&mut self, index: u32, ok: bool) {
        if ok {
            let path = std::mem::take(&mut self.path);
            self.solid.state.lock().unwrap().files.insert(index, path);
            self.solid.changed.notify_all();
        }
    }

    fn is_cancelled(&self) -> bool {
        self.container.cancelled.load(Relaxed)
    }
}

/// Lists the pages of an archive in reading order. Nested archives and PDFs take the place of their
/// file. `emit` receives pages in batches, as soon as they are known.
pub fn list(
    path: &Path,
    cancelled: &Arc<AtomicBool>,
    emit: &mut dyn FnMut(Vec<Page>),
) -> io::Result<()> {
    let temp = Arc::new(TempDir::new()?);
    let container = Arc::new(Container::open(path, &temp, cancelled)?);
    list_container(&container, "", 1, emit);
    Ok(())
}

fn list_container(
    container: &Arc<Container>,
    prefix: &str,
    depth: u32,
    emit: &mut dyn FnMut(Vec<Page>),
) {
    let mut batch = Vec::new();
    for (path, index) in &container.entries {
        let name = format!("{prefix}{path}");
        if !is_nested(Path::new(path)) {
            batch.push(Page { name, source: Source::Entry(container.clone(), *index) });
            continue;
        }
        if depth == MAX_DEPTH || container.cancelled.load(Relaxed) {
            continue;
        }
        if !batch.is_empty() {
            emit(std::mem::take(&mut batch));
        }
        // A damaged nested file must not hide the rest of the book.
        let Ok(file) = container.file(*index) else { continue };
        let prefix = format!("{name}/");
        if is_pdf(Path::new(path)) {
            pdf::list(&file, Some(container.temp.clone()), &prefix)
                .into_iter()
                .for_each(&mut *emit);
        } else if let Ok(nested) = Container::open(&file, &container.temp, &container.cancelled) {
            list_container(&Arc::new(nested), &prefix, depth + 1, emit);
        }
    }
    if !batch.is_empty() {
        emit(batch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures").join(name)
    }

    fn pages(name: &str) -> io::Result<Vec<Page>> {
        let mut pages = Vec::new();
        list(&fixture(name), &Arc::default(), &mut |batch| pages.extend(batch))?;
        Ok(pages)
    }

    fn names(pages: &[Page]) -> Vec<&str> {
        pages.iter().map(|p| p.name.as_str()).collect()
    }

    fn read(page: &Page) -> io::Result<Vec<u8>> {
        let Source::Entry(container, index) = &page.source else { panic!("not an entry") };
        container.read(*index)
    }

    #[test]
    fn reads_every_archive_format() {
        let expected = std::fs::read(fixture("basic.png")).unwrap();
        for name in ["book.zip", "book.7z", "book.rar", "book.lzh", "zip-inside.cbr"] {
            let pages = pages(name).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(names(&pages), ["1.png", "2.png", "10.png", "sub/3.png"], "{name}");
            // Backwards, which is the hard direction for a solid archive.
            for page in pages.iter().rev() {
                assert!(read(page).unwrap() == expected, "{name}: {}", page.name);
            }
        }
    }

    #[test]
    fn expands_nested_archives_in_place() {
        let expected = std::fs::read(fixture("basic.png")).unwrap();
        for name in ["nested.zip", "nested.7z"] {
            let pages = pages(name).unwrap();
            assert_eq!(
                names(&pages),
                [
                    "a.png",
                    "b.7z/1.png",
                    "b.7z/2.png",
                    "b.7z/10.png",
                    "b.7z/sub/3.png",
                    "c.cbz/d.zip/1.png",
                    "c.cbz/d.zip/2.png",
                    "c.cbz/d.zip/10.png",
                    "c.cbz/d.zip/sub/3.png",
                    "z.png",
                ],
                "{name}"
            );
            for page in &pages {
                assert!(read(page).unwrap() == expected, "{name}: {}", page.name);
            }
        }
    }

    #[test]
    fn expands_pdfs_in_place() {
        let pages = pages("mixed.zip").unwrap();
        assert_eq!(names(&pages), ["1.svg", "2.pdf/1", "2.pdf/2", "2.pdf/3", "3.png"]);
        let Source::Pdf(document, index) = &pages[2].source else { panic!("not a PDF page") };
        let fit = crate::layout::Fit { area: (300, 300), two_pages: false, enlarge: false };
        let page = document.render(*index, fit, 1).unwrap();
        assert_eq!(page.full_size, (8192, 4096));
    }

    #[test]
    fn reports_broken_archives() {
        assert!(pages("broken.zip").is_err());
        assert!(pages("basic.png").is_err());
        assert!(pages("missing.zip").is_err());
    }

    #[test]
    fn removes_temporary_files() {
        let pages = pages("book.7z").unwrap();
        read(&pages[0]).unwrap();
        let Source::Entry(container, _) = &pages[0].source else { panic!() };
        let dir = container.temp.path().to_path_buf();
        assert!(dir.exists());
        drop(pages);
        // The unpacking thread may hold on to the folder for a moment.
        for _ in 0..100 {
            if !dir.exists() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("{} was left behind", dir.display());
    }
}
