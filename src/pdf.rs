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
    use windows::Win32::Graphics::Imaging::*;
    #[test]
    fn variants() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            );
            for file in ["tests/fixtures/book.pdf", "debug/cairo.pdf"] {
                let d = Document::open(&std::path::absolute(file).unwrap(), None).unwrap();
                let pdf = d.pdf.lock().unwrap();
                for variant in 0..5 {
                    let page = pdf.GetPage(0).unwrap();
                    if variant & 1 != 0 {
                        page.PreparePageAsync().unwrap().join().unwrap();
                    }
                    let out = InMemoryRandomAccessStream::new().unwrap();
                    if variant == 4 {
                        page.RenderToStreamAsync(&out).unwrap().join().unwrap();
                    } else {
                        let o = PdfPageRenderOptions::new().unwrap();
                        o.SetDestinationWidth(200).unwrap();
                        o.SetDestinationHeight(300).unwrap();
                        if variant & 2 != 0 {
                            o.SetBitmapEncoderId(BitmapEncoder::BmpEncoderId().unwrap()).unwrap();
                        }
                        page.RenderWithOptionsToStreamAsync(&out, &o).unwrap().join().unwrap();
                    }
                    out.Seek(0).unwrap();
                    let st: IStream = CreateStreamOverRandomAccessStream(&out).unwrap();
                    let f = crate::decode::factory().unwrap();
                    let dec = f
                        .CreateDecoderFromStream(
                            &st,
                            std::ptr::null(),
                            WICDecodeMetadataCacheOnDemand,
                        )
                        .unwrap();
                    let fr = dec.GetFrame(0).unwrap();
                    let format = fr.GetPixelFormat().unwrap();
                    let c = f.CreateFormatConverter().unwrap();
                    c.Initialize(
                        &fr,
                        &GUID_WICPixelFormat32bppBGRA,
                        WICBitmapDitherTypeNone,
                        None,
                        0.0,
                        WICBitmapPaletteTypeCustom,
                    )
                    .unwrap();
                    let (mut w, mut h) = (0, 0);
                    fr.GetSize(&mut w, &mut h).unwrap();
                    let mut b = vec![0u8; (w * h * 4) as usize];
                    c.CopyPixels(std::ptr::null(), w * 4, &mut b).unwrap();
                    let at = |x: u32| {
                        let i = ((h / 2 * w + x) * 4) as usize;
                        b[i..i + 4].to_vec()
                    };
                    println!(
                        "DIAG {file} v{variant} {w}x{h} {format:?} {:?} {:?}",
                        at(w / 4),
                        at(w * 3 / 4)
                    );
                }
            }
        }
    }
}
