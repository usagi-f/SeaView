//! PDF files as a source of pages, with the renderer that is part of Windows.

use crate::book::{Page, Source};
use crate::layout::{Fit, vector_size};
use crate::temp::TempDir;
use std::path::Path;
use std::sync::{Arc, Mutex};
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Graphics::Imaging::BitmapEncoder;
use windows::Storage::FileAccessMode;
use windows::Storage::Streams::{IRandomAccessStream, InMemoryRandomAccessStream};
use windows::Win32::System::Com::IStream;
use windows::Win32::System::WinRT::{
    CreateRandomAccessStreamOnFile, CreateStreamOverRandomAccessStream,
};
use windows::core::{HSTRING, Result};

/// An opened PDF. All methods can be called from any thread.
pub struct Document {
    /// Renders one page at a time.
    pdf: Mutex<PdfDocument>,
    /// The folder that the file is in, if it was unpacked from an archive.
    _temp: Option<Arc<TempDir>>,
}

/// One page as a bitmap file.
pub struct Rendered {
    pub full_size: (u32, u32),
    pub stream: IStream,
}

impl Document {
    fn open(path: &Path, temp: Option<Arc<TempDir>>) -> Result<Self> {
        let path = HSTRING::from(path);
        let stream: IRandomAccessStream =
            unsafe { CreateRandomAccessStreamOnFile(&path, FileAccessMode::Read.0 as u32)? };
        let pdf = PdfDocument::LoadFromStreamAsync(&stream)?.join()?;
        Ok(Self { pdf: Mutex::new(pdf), _temp: temp })
    }

    /// Renders one page at the size at which it is shown, or `detail` times that size.
    pub fn render(&self, index: u32, fit: Fit, detail: u32) -> Result<Rendered> {
        let pdf = self.pdf.lock().unwrap();
        let page = pdf.GetPage(index)?;
        let size = page.Size()?;
        let full_size = vector_size(size.Width, size.Height);
        let (width, height) = fit.decode_size(full_size, detail);

        let options = PdfPageRenderOptions::new()?;
        options.SetDestinationWidth(width)?;
        options.SetDestinationHeight(height)?;
        // The default is PNG, which takes much longer to write.
        options.SetBitmapEncoderId(BitmapEncoder::BmpEncoderId()?)?;
        let output = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&output, &options)?.join()?;
        output.Seek(0)?;
        let stream = unsafe { CreateStreamOverRandomAccessStream(&output)? };
        Ok(Rendered { full_size, stream })
    }
}

/// Lists the pages of a PDF. `prefix` goes in front of their names.
pub fn list(path: &Path, temp: Option<Arc<TempDir>>, prefix: &str) -> Result<Vec<Page>> {
    let document = Arc::new(Document::open(path, temp)?);
    let count = document.pdf.lock().unwrap().PageCount()?;
    let page = |index: u32| Page {
        name: format!("{prefix}{}", index + 1),
        source: Source::Pdf(document.clone(), index),
    };
    Ok((0..count).map(page).collect())
}

#[cfg(test)]
mod diag {
    use super::*;
    use windows::Win32::System::Com::*;
    fn init() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    }
    fn show(name: &str, page: &Page, area: (u32, u32), detail: u32) {
        let fit = Fit { area, two_pages: false, enlarge: true };
        let p =
            crate::decode::decode(&crate::decode::factory().unwrap(), &page.source, fit, detail)
                .unwrap();
        let at = |x: u32| {
            let i = ((p.height / 2 * p.width + x) * 4) as usize;
            p.data[i..i + 4].to_vec()
        };
        println!(
            "DIAG {name} {}x{} {:?} {:?}",
            p.width,
            p.height,
            at(p.width / 4),
            at(p.width * 3 / 4)
        );
    }
    #[test]
    fn variants() {
        init();
        let open = || {
            init();
            list(&std::path::absolute("tests/fixtures/book.pdf").unwrap(), None, "").unwrap()
        };
        let same = open();
        show("same thread small", &same[0], (200, 300), 1);
        show("same thread 624x562", &same[0], (624, 562), 1);
        show("same thread third page", &same[2], (624, 562), 1);
        show("same thread detail", &same[0], (624, 562), 4);
        let other = std::thread::spawn(open).join().unwrap();
        show("opened elsewhere", &other[0], (624, 562), 1);
        let other = &std::thread::spawn(open).join().unwrap();
        std::thread::scope(|s| {
            for (i, page) in other.iter().enumerate() {
                s.spawn(move || {
                    init();
                    show(&format!("rendered elsewhere {i}"), page, (624, 562), 1)
                });
            }
        });
    }
}
