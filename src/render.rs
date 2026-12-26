//! Direct2D drawing.

use crate::decode::Pixels;
use crate::layout::{Layout, Rect};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::core::{Interface, PCWSTR, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

pub struct Scene<'a> {
    pub layout: Layout,
    pub scale: f32,
    /// Shown in the middle of the window when there is no image.
    pub message: Option<&'a str>,
    /// Where each uploaded page goes.
    pub places: &'a [Rect],
    /// Moves, zooms and turns the pages, see `View::matrix`.
    pub matrix: [f32; 6],
    pub show_slider: bool,
    pub is_shelf_open: bool,
    /// Current page and page count.
    pub page: (usize, usize),
    pub label: &'a str,
}

pub struct Renderer {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    /// The formats for text and for icons, at the given scale.
    formats: Option<(f32, IDWriteTextFormat, IDWriteTextFormat)>,
    device: Option<Device>,
}

/// Everything that is lost with the graphics device.
struct Device {
    target: ID2D1HwndRenderTarget,
    context: Option<ID2D1DeviceContext>,
    brush: ID2D1SolidColorBrush,
    images: Vec<ID2D1Bitmap>,
}

const fn gray(v: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: v, g: v, b: v, a: 1.0 }
}

const BACKGROUND: D2D1_COLOR_F = gray(0.0);
const BAR: D2D1_COLOR_F = gray(0.13);
const TRACK: D2D1_COLOR_F = gray(0.35);
const TEXT: D2D1_COLOR_F = gray(0.85);
const ACCENT: D2D1_COLOR_F = D2D1_COLOR_F { r: 0.25, g: 0.65, b: 0.95, a: 1.0 };

fn rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }
}

impl Renderer {
    pub fn new() -> Result<Self> {
        unsafe {
            Ok(Self {
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                dwrite: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                formats: None,
                device: None,
            })
        }
    }

    /// Creates the device resources if needed. Returns whether they were created now,
    /// in which case the pages have to be uploaded again.
    pub fn prepare(&mut self, hwnd: HWND, width: u32, height: u32) -> Result<bool> {
        if self.device.is_some() {
            return Ok(false);
        }
        unsafe {
            // 96 DPI makes one Direct2D unit equal one physical pixel.
            let target = self.d2d.CreateHwndRenderTarget(
                &D2D1_RENDER_TARGET_PROPERTIES { dpiX: 96.0, dpiY: 96.0, ..Default::default() },
                &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd,
                    pixelSize: D2D_SIZE_U { width, height },
                    // Waiting for the display would block all input for up to a whole frame.
                    // Windows composes the screen, so nothing tears without it.
                    presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
                },
            )?;
            let brush = target.CreateSolidColorBrush(&TEXT, None)?;
            self.device =
                Some(Device { context: target.cast().ok(), target, brush, images: Vec::new() });
        }
        Ok(true)
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if let Some(device) = &self.device
            && unsafe { device.target.Resize(&D2D_SIZE_U { width, height }) }.is_err()
        {
            self.device = None;
        }
    }

    /// Replaces the pages that are drawn.
    pub fn set_images(&mut self, pages: &[&Pixels]) -> Result<()> {
        let Some(device) = &mut self.device else {
            return Ok(());
        };
        device.images.clear();
        let properties = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        for p in pages {
            let size = D2D_SIZE_U { width: p.width, height: p.height };
            let data = p.data.as_ptr().cast();
            device.images.push(unsafe {
                device.target.CreateBitmap(size, Some(data), p.width * 4, &properties)?
            });
        }
        Ok(())
    }

    /// Draws one frame. Returns false if the device was lost and a new frame is needed.
    pub fn draw(&mut self, scene: &Scene) -> Result<bool> {
        let (format, icons) = self.text_formats(scene.scale)?;
        let Some(device) = &self.device else {
            return Ok(false);
        };
        let target = &device.target;
        let layout = &scene.layout;
        unsafe {
            target.BeginDraw();
            target.Clear(Some(&BACKGROUND));

            let [m11, m12, m21, m22, m31, m32] = scene.matrix;
            target.SetTransform(&Matrix3x2 { m11, m12, m21, m22, m31, m32 });
            for (image, place) in device.images.iter().zip(scene.places) {
                let to = rect(*place);
                match &device.context {
                    Some(context) => context.DrawBitmap(
                        image,
                        Some(&to),
                        1.0,
                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                        None,
                        None,
                    ),
                    None => target.DrawBitmap(
                        image,
                        Some(&to),
                        1.0,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        None,
                    ),
                }
            }
            target.SetTransform(&Matrix3x2 { m11: 1.0, m22: 1.0, ..Default::default() });
            if let Some(message) = scene.message {
                self.text(device, &format, message, layout.image);
            }

            if scene.show_slider {
                self.slider(device, &format, scene);
                if layout.shelf_button.w > 0.0 {
                    // The "close pane" and "open pane" icons.
                    let icon = if scene.is_shelf_open { "\u{E89F}" } else { "\u{E8A0}" };
                    self.text(device, &icons, icon, layout.shelf_button);
                }
            }

            if let Err(error) = target.EndDraw(None, None) {
                self.device = None;
                return if error.code() == windows::Win32::Foundation::D2DERR_RECREATE_TARGET {
                    Ok(false)
                } else {
                    Err(error)
                };
            }
        }
        Ok(true)
    }

    unsafe fn slider(&self, device: &Device, format: &IDWriteTextFormat, scene: &Scene) {
        let (target, brush, layout) = (&device.target, &device.brush, &scene.layout);
        let (index, count) = scene.page;
        unsafe {
            brush.SetColor(&BAR);
            target.FillRectangle(&rect(layout.slider), brush);
            if count == 0 {
                return;
            }
            let track = layout.track;
            brush.SetColor(&TRACK);
            target.FillRectangle(&rect(track), brush);
            brush.SetColor(&ACCENT);
            target.FillRectangle(&rect(layout.read_part(index, count)), brush);
            let radius = 6.0 * scene.scale;
            let thumb = D2D1_ELLIPSE {
                point: Vector2 { x: layout.thumb_x(index, count), y: track.y + track.h / 2.0 },
                radiusX: radius,
                radiusY: radius,
            };
            target.FillEllipse(&thumb, brush);
            self.text(device, format, scene.label, layout.label);
        }
    }

    unsafe fn text(&self, device: &Device, format: &IDWriteTextFormat, text: &str, area: Rect) {
        let text: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            device.brush.SetColor(&TEXT);
            device.target.DrawText(
                &text,
                format,
                &rect(area),
                &device.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    fn text_formats(&mut self, scale: f32) -> Result<(IDWriteTextFormat, IDWriteTextFormat)> {
        if let Some((s, text, icons)) = &self.formats
            && *s == scale
        {
            return Ok((text.clone(), icons.clone()));
        }
        let create = |font: PCWSTR, size: f32| -> Result<IDWriteTextFormat> {
            unsafe {
                let format = self.dwrite.CreateTextFormat(
                    font,
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size * scale,
                    w!("ja-JP"),
                )?;
                format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                Ok(format)
            }
        };
        let text = create(w!("Yu Gothic UI"), 14.0)?;
        let icons = create(w!("Segoe MDL2 Assets"), 16.0)?;
        self.formats = Some((scale, text.clone(), icons.clone()));
        Ok((text, icons))
    }
}
