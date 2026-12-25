//! Image decoding with the Windows Imaging Component.

use crate::book::Source;
use crate::layout::Fit;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantToUInt16};
use windows::Win32::System::Com::*;
use windows::core::{HSTRING, Interface, Result, w};

/// Premultiplied 32-bit BGRA pixels, scaled to the size at which they are shown.
pub struct Pixels {
    /// The upright size of the image itself.
    pub full_size: (u32, u32),
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

pub fn factory() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// Decodes one page at the size at which it is shown.
///
/// Asking for the final size up front is much faster than scaling later, because the JPEG
/// decoder can skip most of its work, and it keeps memory use independent of the image size.
pub fn decode(factory: &IWICImagingFactory, source: &Source, fit: Fit) -> Result<Pixels> {
    // Declared first, so that it outlives the decoder that reads from it.
    let bytes;
    unsafe {
        let decoder = match source {
            Source::File(path) => factory.CreateDecoderFromFilename(
                &HSTRING::from(path.as_path()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )?,
            Source::Entry(container, index) => {
                bytes = container.read(*index)?;
                let stream = factory.CreateStream()?;
                stream.InitializeFromMemory(&bytes)?;
                factory.CreateDecoderFromStream(
                    &stream,
                    std::ptr::null(),
                    WICDecodeMetadataCacheOnDemand,
                )?
            }
        };
        let frame = best_frame(&decoder)?;
        let orientation = orientation(&frame);
        // Turned by 90 or 270 degrees, so width and height swap places.
        let sideways = orientation.0 & WICBitmapTransformRotate90.0 != 0;
        let turn = |(w, h): (u32, u32)| if sideways { (h, w) } else { (w, h) };

        let mut stored = (0, 0);
        frame.GetSize(&mut stored.0, &mut stored.1)?;
        let full_size = turn(stored);
        let (width, height) = fit.page_size(full_size);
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
    use std::path::Path;

    fn decode_fixture(name: &str, area: (u32, u32)) -> Result<Pixels> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures");
        let source = Source::File(dir.join(name));
        decode(
            &factory()?,
            &source,
            Fit {
                area,
                two_pages: false,
            },
        )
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
