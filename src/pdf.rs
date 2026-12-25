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
