//! Direct2D drawing.

use crate::decode::Pixels;
use crate::layout::{Layout, Rect, fit};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::core::{Interface, Result, w};

pub struct Scene<'a> {
    pub layout: Layout,
    pub scale: f32,
    /// Shown in the middle of the window when there is no image.
    pub message: Option<&'a str>,
    /// Current page and page count.
    pub page: (usize, usize),
}

pub struct Renderer {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    format: Option<(f32, IDWriteTextFormat)>,
    device: Option<Device>,
}

/// Everything that is lost with the graphics device.
struct Device {
    target: ID2D1HwndRenderTarget,
    context: Option<ID2D1DeviceContext>,
    brush: ID2D1SolidColorBrush,
    image: Option<ID2D1Bitmap>,
}

const fn gray(v: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: v,
        g: v,
        b: v,
        a: 1.0,
    }
}

const BACKGROUND: D2D1_COLOR_F = gray(0.0);
const BAR: D2D1_COLOR_F = gray(0.13);
const TRACK: D2D1_COLOR_F = gray(0.35);
const TEXT: D2D1_COLOR_F = gray(0.85);
const ACCENT: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.25,
    g: 0.65,
    b: 0.95,
    a: 1.0,
};

fn rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.x + r.w,
        bottom: r.y + r.h,
    }
}

impl Renderer {
    pub fn new() -> Result<Self> {
        unsafe {
            Ok(Self {
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                dwrite: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                format: None,
                device: None,
            })
        }
    }

    /// Creates the device resources if needed. Returns whether they were created now,
    /// in which case the image has to be uploaded again.
    pub fn prepare(&mut self, hwnd: HWND, width: u32, height: u32) -> Result<bool> {
        if self.device.is_some() {
            return Ok(false);
        }
        unsafe {
            // 96 DPI makes one Direct2D unit equal one physical pixel.
            let target = self.d2d.CreateHwndRenderTarget(
                &D2D1_RENDER_TARGET_PROPERTIES {
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                },
                &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd,
                    pixelSize: D2D_SIZE_U { width, height },
                    presentOptions: D2D1_PRESENT_OPTIONS_NONE,
                },
            )?;
            let brush = target.CreateSolidColorBrush(&TEXT, None)?;
            self.device = Some(Device {
                context: target.cast().ok(),
                target,
                brush,
                image: None,
            });
        }
        Ok(true)
    }

    pub fn max_side(&self) -> Option<u32> {
        self.device
            .as_ref()
            .map(|d| unsafe { d.target.GetMaximumBitmapSize() })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if let Some(device) = &self.device
            && unsafe { device.target.Resize(&D2D_SIZE_U { width, height }) }.is_err()
        {
            self.device = None;
        }
    }

    pub fn set_image(&mut self, pixels: Option<&Pixels>) -> Result<()> {
        let Some(device) = &mut self.device else {
            return Ok(());
        };
        device.image = None;
        if let Some(p) = pixels {
            let properties = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let size = D2D_SIZE_U {
                width: p.width,
                height: p.height,
            };
            device.image = Some(unsafe {
                let data = p.data.as_ptr().cast();
                device
                    .target
                    .CreateBitmap(size, Some(data), p.width * 4, &properties)?
            });
        }
        Ok(())
    }

    /// Draws one frame. Returns false if the device was lost and a new frame is needed.
    pub fn draw(&mut self, scene: &Scene) -> Result<bool> {
        let format = self.text_format(scene.scale)?;
        let Some(device) = &self.device else {
            return Ok(false);
        };
        let target = &device.target;
        let layout = &scene.layout;
        unsafe {
            target.BeginDraw();
            target.Clear(Some(&BACKGROUND));

            if let Some(image) = &device.image {
                let size = image.GetPixelSize();
                let to = rect(fit((size.width, size.height), layout.image));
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
            if let Some(message) = scene.message {
                self.text(device, &format, message, layout.image);
            }

            device.brush.SetColor(&BAR);
            target.FillRectangle(&rect(layout.slider), &device.brush);
            let (index, count) = scene.page;
            if count > 0 {
                let x = layout.thumb_x(index, count);
                let track = layout.track;
                device.brush.SetColor(&TRACK);
                target.FillRectangle(&rect(track), &device.brush);
                device.brush.SetColor(&ACCENT);
                target.FillRectangle(
                    &rect(Rect {
                        w: x - track.x,
                        ..track
                    }),
                    &device.brush,
                );
                let radius = 6.0 * scene.scale;
                let thumb = D2D1_ELLIPSE {
                    point: windows_numerics::Vector2 {
                        x,
                        y: track.y + track.h / 2.0,
                    },
                    radiusX: radius,
                    radiusY: radius,
                };
                target.FillEllipse(&thumb, &device.brush);
                self.text(
                    device,
                    &format,
                    &format!("{} / {count}", index + 1),
                    layout.label,
                );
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

    fn text_format(&mut self, scale: f32) -> Result<IDWriteTextFormat> {
        if let Some((s, format)) = &self.format
            && *s == scale
        {
            return Ok(format.clone());
        }
        let format = unsafe {
            let format = self.dwrite.CreateTextFormat(
                w!("Yu Gothic UI"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                14.0 * scale,
                w!("ja-JP"),
            )?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format
        };
        self.format = Some((scale, format.clone()));
        Ok(format)
    }
}
