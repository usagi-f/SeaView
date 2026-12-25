//! PDF files as a source of pages, with the renderer that is part of Windows.

use crate::book::{Page, Source};
use crate::layout::{Fit, vector_size};
use crate::temp::TempDir;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Graphics::Imaging::BitmapEncoder;
use windows::Storage::FileAccessMode;
use windows::Storage::Streams::{IRandomAccessStream, InMemoryRandomAccessStream};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, IStream};
use windows::Win32::System::WinRT::{
    CreateRandomAccessStreamOnFile, CreateStreamOverRandomAccessStream,
};
use windows::core::{HSTRING, Result};

/// An opened PDF. It lives on a thread of its own, because pages come out blank when they are
/// rendered on another thread than the one that opened the file. The thread ends with this.
pub struct Document {
    requests: Sender<Request>,
}

struct Request {
    index: u32,
    fit: Fit,
    detail: u32,
    reply: Sender<Result<((u32, u32), InMemoryRandomAccessStream)>>,
}

/// One page as a bitmap file.
pub struct Rendered {
    pub full_size: (u32, u32),
    pub stream: IStream,
}

impl Document {
    /// Opens a PDF and counts its pages. `temp` is the folder that the file is in, if it was
    /// unpacked from an archive.
    fn open(path: &Path, temp: Option<Arc<TempDir>>) -> Result<(Self, u32)> {
        let path = HSTRING::from(path);
        let (requests, received) = channel();
        let (opened_tx, opened_rx) = channel();
        std::thread::spawn(move || {
            // Declared first, so that the folder is deleted after the file has been closed.
            let _temp = temp;
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            match open(&path) {
                Ok((pdf, count)) => {
                    let _ = opened_tx.send(Ok(count));
                    serve(&pdf, &received);
                }
                Err(error) => {
                    let _ = opened_tx.send(Err(error));
                }
            }
        });
        let count = opened_rx.recv().map_err(|_| E_FAIL)??;
        Ok((Self { requests }, count))
    }

    /// Renders one page at the size at which it is shown, or `detail` times that size.
    pub fn render(&self, index: u32, fit: Fit, detail: u32) -> Result<Rendered> {
        let (reply, result) = channel();
        self.requests.send(Request { index, fit, detail, reply }).map_err(|_| E_FAIL)?;
        let (full_size, stream) = result.recv().map_err(|_| E_FAIL)??;
        let stream = unsafe { CreateStreamOverRandomAccessStream(&stream)? };
        Ok(Rendered { full_size, stream })
    }
}

fn open(path: &HSTRING) -> Result<(PdfDocument, u32)> {
    let stream: IRandomAccessStream =
        unsafe { CreateRandomAccessStreamOnFile(path, FileAccessMode::Read.0 as u32)? };
    let pdf = PdfDocument::LoadFromStreamAsync(&stream)?.join()?;
    let count = pdf.PageCount()?;
    Ok((pdf, count))
}

/// Renders pages until the document is dropped.
fn serve(pdf: &PdfDocument, requests: &Receiver<Request>) {
    for Request { index, fit, detail, reply } in requests {
        let _ = reply.send(render(pdf, index, fit, detail));
    }
}

fn render(
    pdf: &PdfDocument,
    index: u32,
    fit: Fit,
    detail: u32,
) -> Result<((u32, u32), InMemoryRandomAccessStream)> {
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
    Ok((full_size, output))
}

/// Lists the pages of a PDF. `prefix` goes in front of their names.
pub fn list(path: &Path, temp: Option<Arc<TempDir>>, prefix: &str) -> Result<Vec<Page>> {
    let (document, count) = Document::open(path, temp)?;
    let document = Arc::new(document);
    let page = |index: u32| Page {
        name: format!("{prefix}{}", index + 1),
        source: Source::Pdf(document.clone(), index),
    };
    Ok((0..count).map(page).collect())
}
