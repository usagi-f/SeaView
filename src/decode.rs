//! Image decoding with the Windows Imaging Component, on a worker thread.

use crate::layout::fit_size;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use windows::Win32::Foundation::{GENERIC_READ, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantToUInt16};
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::{HSTRING, Interface, Result, w};

/// Posted to the window when a decoded page is ready to be received.
pub const WM_DECODED: u32 = WM_APP + 1;

/// Premultiplied 32-bit BGRA pixels, scaled to the size at which they are shown.
pub struct Pixels {
    /// The upright size of the image itself.
    pub full_size: (u32, u32),
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

struct Request {
    id: u64,
    path: PathBuf,
    /// The area that the image has to fit in.
    area: (u32, u32),
}

pub struct Response {
    pub id: u64,
    pub result: Result<Pixels>,
}

pub struct Decoder {
    requests: Sender<Request>,
    responses: Receiver<Response>,
    last_id: u64,
}

impl Decoder {
    pub fn new(hwnd: HWND) -> Self {
        let (requests, request_rx) = channel::<Request>();
        let (response_tx, responses) = channel();
        let hwnd = hwnd.0 as usize;
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let factory: Result<IWICImagingFactory> =
                unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) };
            while let Ok(mut request) = request_rx.recv() {
                // While paging quickly only the newest page matters.
                while let Ok(newer) = request_rx.try_recv() {
                    request = newer;
                }
                let result = match &factory {
                    Ok(factory) => decode(factory, &request.path, request.area),
                    Err(error) => Err(error.clone()),
                };
                if response_tx
                    .send(Response {
                        id: request.id,
                        result,
                    })
                    .is_err()
                {
                    break;
                }
                unsafe {
                    let hwnd = HWND(hwnd as *mut _);
                    let _ = PostMessageW(Some(hwnd), WM_DECODED, WPARAM(0), LPARAM(0));
                }
            }
        });
        Self {
            requests,
            responses,
            last_id: 0,
        }
    }

    pub fn request(&mut self, path: &Path, area: (u32, u32)) {
        self.last_id += 1;
        let _ = self.requests.send(Request {
            id: self.last_id,
            path: path.into(),
            area,
        });
    }

    /// Makes any decode still in flight stale.
    pub fn cancel(&mut self) {
        self.last_id += 1;
    }

    /// Returns the newest page's result, dropping results of pages already left.
    pub fn receive(&self) -> Option<Result<Pixels>> {
        self.responses
            .try_iter()
            .find(|r| r.id == self.last_id)
            .map(|r| r.result)
    }
}

/// Decodes one image at the size at which it fits the area.
///
/// Asking for the final size up front is much faster than scaling later, because the JPEG
/// decoder can skip most of its work, and it keeps memory use independent of the image size.
pub fn decode(factory: &IWICImagingFactory, path: &Path, area: (u32, u32)) -> Result<Pixels> {
    unsafe {
        let decoder = factory.CreateDecoderFromFilename(
            &HSTRING::from(path),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = best_frame(&decoder)?;
        let orientation = orientation(&frame);
        // Turned by 90 or 270 degrees, so width and height swap places.
        let sideways = orientation.0 & WICBitmapTransformRotate90.0 != 0;
        let turn = |(w, h): (u32, u32)| if sideways { (h, w) } else { (w, h) };

        let mut stored = (0, 0);
        frame.GetSize(&mut stored.0, &mut stored.1)?;
        let full_size = turn(stored);
        let (width, height) = fit_size(full_size, area);
        let scaled = turn((width, height));

        let mut source: IWICBitmapSource = frame.cast()?;
        if scaled != stored {
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(&source, scaled.0, scaled.1, WICBitmapInterpolationModeFant)?;
            source = scaler.cast()?;
        }

        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &source,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        source = converter.cast()?;

        if orientation != WICBitmapTransformRotate0 {
            // Rotating reads pixels out of order, which is slow without a decoded copy.
            let cached = factory.CreateBitmapFromSource(&source, WICBitmapCacheOnLoad)?;
            let rotator = factory.CreateBitmapFlipRotator()?;
            rotator.Initialize(&cached, orientation)?;
            source = rotator.cast()?;
        }

        let stride = width as usize * 4;
        let mut data = vec![0; stride * height as usize];
        source.CopyPixels(std::ptr::null(), stride as u32, &mut data)?;
        Ok(Pixels {
            full_size,
            width,
            height,
            data,
        })
    }
}

/// Icons hold one image per size, so take the largest. Other formats use the first frame.
unsafe fn best_frame(decoder: &IWICBitmapDecoder) -> Result<IWICBitmapFrameDecode> {
    unsafe {
        let mut best = decoder.GetFrame(0)?;
        if decoder.GetContainerFormat()? == GUID_ContainerFormatIco {
            let mut best_area = 0;
            for i in 0..decoder.GetFrameCount()? {
                let frame = decoder.GetFrame(i)?;
                let (mut w, mut h) = (0, 0);
                frame.GetSize(&mut w, &mut h)?;
                // On equal sizes the later entry is usually the one with more colors.
                if w as u64 * h as u64 >= best_area {
                    best_area = w as u64 * h as u64;
                    best = frame;
                }
            }
        }
        Ok(best)
    }
}

/// Reads the EXIF orientation as the transform that makes the image upright.
unsafe fn orientation(frame: &IWICBitmapFrameDecode) -> WICBitmapTransformOptions {
    let read = || unsafe {
        let mut value = PROPVARIANT::default();
        frame
            .GetMetadataQueryReader()?
            .GetMetadataByName(w!("System.Photo.Orientation"), &mut value)?;
        PropVariantToUInt16(&value)
    };
    let flip = WICBitmapTransformFlipHorizontal.0;
    WICBitmapTransformOptions(match read().unwrap_or(1) {
        2 => flip,
        3 => WICBitmapTransformRotate180.0,
        4 => WICBitmapTransformFlipVertical.0,
        5 => WICBitmapTransformRotate270.0 | flip,
        6 => WICBitmapTransformRotate90.0,
        7 => WICBitmapTransformRotate90.0 | flip,
        8 => WICBitmapTransformRotate270.0,
        _ => WICBitmapTransformRotate0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_fixture(name: &str, area: (u32, u32)) -> Result<Pixels> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join("fixtures");
            decode(&factory, &dir.join(name), area)
        }
    }

    /// Checks one pixel (BGRA), allowing for lossy compression.
    fn assert_pixel(p: &Pixels, x: u32, y: u32, expected: [u8; 4], name: &str) {
        let at = ((y * p.width + x) * 4) as usize;
        let actual = &p.data[at..at + 4];
        let close = actual.iter().zip(expected).all(|(a, e)| a.abs_diff(e) <= 6);
        assert!(close, "{name}: {actual:?} != {expected:?} at {x},{y}");
    }

    const RED: [u8; 4] = [0, 0, 255, 255];
    const BLUE: [u8; 4] = [255, 0, 0, 255];

    #[test]
    fn decodes_every_format_upright() {
        for name in [
            "basic.png",
            "basic.bmp",
            "basic.gif",
            "basic.tiff",
            "basic.jpg",
            "exif6.jpg",
        ] {
            let p = decode_fixture(name, (800, 600)).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!((p.width, p.height), (40, 20), "{name}");
            assert_pixel(&p, 5, 10, RED, name);
            assert_pixel(&p, 35, 10, BLUE, name);
        }
    }

    #[test]
    fn takes_the_largest_icon() {
        let p = decode_fixture("sizes.ico", (800, 600)).unwrap();
        assert_eq!((p.width, p.height), (48, 48));
        assert_pixel(&p, 24, 24, RED, "sizes.ico");
    }

    #[test]
    fn premultiplies_alpha() {
        let p = decode_fixture("alpha.png", (800, 600)).unwrap();
        assert_pixel(&p, 1, 1, [0, 0, 128, 128], "alpha.png");
    }

    #[test]
    fn scales_down_to_the_area() {
        for name in ["basic.png", "exif6.jpg"] {
            let p = decode_fixture(name, (10, 100)).unwrap();
            assert_eq!((p.width, p.height), (10, 5), "{name}");
            assert_eq!(p.full_size, (40, 20), "{name}");
            assert_pixel(&p, 1, 2, RED, name);
            assert_pixel(&p, 8, 2, BLUE, name);
        }
    }

    #[test]
    fn reports_broken_files() {
        assert!(decode_fixture("broken.png", (800, 600)).is_err());
        assert!(decode_fixture("missing.png", (800, 600)).is_err());
    }
}
