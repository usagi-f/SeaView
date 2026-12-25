//! SVG rendering. Windows has an SVG renderer too, but that one leaves out text.

use crate::layout::{Fit, vector_size};
use resvg::tiny_skia::{Color, Pixmap, Transform};
use resvg::usvg::{FontdbResolver, ImageHrefResolver, Options, Resolvers, Tree};
use std::sync::LazyLock;

/// Whether a file holds an SVG, going by its first bytes. No other image format that SeaView
/// reads starts like a text or like gzip.
pub fn is_svg(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    bytes.starts_with(&[0x1F, 0x8B]) || bytes.trim_ascii_start().starts_with(b"<")
}

pub struct Rendered {
    pub full_size: (u32, u32),
    pub width: u32,
    pub height: u32,
    /// Opaque 32-bit BGRA pixels.
    pub data: Vec<u8>,
}

/// Renders an SVG on white, like a browser does. Returns `None` if it is damaged.
pub fn render(bytes: &[u8], fit: Fit, detail: u32) -> Option<Rendered> {
    // Finds the installed fonts when the first text needs them, and then keeps the list.
    static FONTS: LazyLock<FontdbResolver> = LazyLock::new(FontdbResolver::system);
    let resolvers = Resolvers {
        image_href: ImageHrefResolver {
            // An image from elsewhere must not make SeaView open files or network shares.
            resolve_string: Box::new(|_, _, _| None),
            ..Default::default()
        },
        font: &*FONTS,
    };
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let tree = Tree::from_data(bytes, &Options::default(), &resolvers).ok()?;

    let size = tree.size();
    let full_size = vector_size(size.width(), size.height());
    let (width, height) = fit.decode_size(full_size, detail);
    let mut pixmap = Pixmap::new(width, height)?;
    pixmap.fill(Color::WHITE);
    let scale = Transform::from_scale(width as f32 / size.width(), height as f32 / size.height());
    resvg::render(&tree, scale, &mut pixmap.as_mut());

    let mut data = pixmap.take();
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Rendered { full_size, width, height, data })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIT: Fit = Fit { area: (200, 200), two_pages: false, enlarge: false };

    fn pixel(p: &Rendered, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * p.width + x) * 4) as usize;
        p.data[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn fills_the_area_on_white() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">
            <rect width="10" height="10" fill="red"/></svg>"#;
        let p = render(svg, FIT, 1).unwrap();
        assert_eq!((p.width, p.height), (200, 100));
        assert_eq!(pixel(&p, 50, 50), [0, 0, 255, 255]);
        assert_eq!(pixel(&p, 150, 50), [255; 4]);
        // Zooming in gives more pixels, not larger ones.
        assert_eq!(render(svg, FIT, 4).unwrap().width, 800);
    }

    #[test]
    fn draws_text() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
            <text x="0" y="80" font-size="80" font-family="Yu Gothic, sans-serif">AB</text></svg>"#;
        let p = render(svg.as_bytes(), FIT, 1).unwrap();
        let dark = p.data.as_chunks::<4>().0.iter().filter(|c| c[0] < 64).count();
        assert!(dark > 500, "only {dark} dark pixels");
    }

    #[test]
    fn recognizes_svg_files() {
        assert!(is_svg(b"\xEF\xBB\xBF\r\n<?xml version=\"1.0\"?><svg/>"));
        assert!(is_svg(&[0x1F, 0x8B, 8]));
        assert!(!is_svg(b"\x89PNG") && !is_svg(b"BM<") && !is_svg(b""));
    }

    #[test]
    fn rejects_damaged_files() {
        assert!(render(b"<svg", FIT, 1).is_none());
        assert!(render(b"", FIT, 1).is_none());
    }
}
