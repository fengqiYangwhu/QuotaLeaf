//! One native, demand-driven renderer shared by every popup and the taskbar.
//! Only device-independent resources survive a paint. No animation loop.
use super::*;
use paint::{mix, rgb};
use std::cell::Cell;
use windows::{
    core::{w, Result},
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        DirectWrite::*,
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    },
};
#[derive(Clone)]
struct Engine {
    factory: ID2D1Factory,
    noto: bool,
    write: IDWriteFactory,
    cap: ID2D1StrokeStyle,
    dotted: ID2D1StrokeStyle,
}
impl Engine {
    unsafe fn new() -> Result<Self> {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let mut fonts = None;
        let mut has = windows::Win32::Foundation::BOOL(0);
        if write.GetSystemFontCollection(&mut fonts, false).is_ok() {
            if let Some(fonts) = fonts {
                let _ = fonts.FindFamilyName(w!("Noto Sans SC"), &mut 0, &mut has);
            }
        }
        let style = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            dashCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 2.,
            ..Default::default()
        };
        let cap = factory.CreateStrokeStyle(&style, None)?;
        let dotted = factory.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                dashStyle: D2D1_DASH_STYLE_DOT,
                ..style
            },
            None,
        )?;
        Ok(Self {
            factory,
            noto: has.as_bool(),
            write,
            cap,
            dotted,
        })
    }
}
thread_local! {static ENGINE:RefCell<Option<Engine>>=const{RefCell::new(None)};}
pub fn release() {
    ENGINE.with(|engine| {
        engine.borrow_mut().take();
    });
}
struct Direct {
    e: Engine,
    rt: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    formats: RefCell<Vec<((i32, i32, bool, u8), IDWriteTextFormat)>>,
    failed: Cell<bool>,
}
fn color(c: u32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (c >> 16 & 255) as f32 / 255.,
        g: (c >> 8 & 255) as f32 / 255.,
        b: (c & 255) as f32 / 255.,
        a: 1.,
    }
}
fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}
impl Direct {
    unsafe fn begin(dc: HDC, width: i32, height: i32, e: Engine) -> Result<Self> {
        let rt = e
            .factory
            .CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                // Small static surfaces need no persistent D3D device or swap chain.
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.,
                dpiY: 96.,
                ..Default::default()
            })?;
        rt.BindDC(
            windows::Win32::Graphics::Gdi::HDC(dc),
            &windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
        )?;
        let brush = rt.CreateSolidColorBrush(&color(0), None)?;
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        rt.BeginDraw();
        Ok(Self {
            e,
            rt,
            brush,
            formats: Default::default(),
            failed: Cell::new(false),
        })
    }
    unsafe fn ink(&self, c: u32) -> &ID2D1SolidColorBrush {
        self.brush.SetColor(&color(c));
        &self.brush
    }
    unsafe fn gradient(
        &self,
        start: D2D_POINT_2F,
        end: D2D_POINT_2F,
        a: u32,
        b: u32,
    ) -> Result<ID2D1LinearGradientBrush> {
        let stops = self.rt.CreateGradientStopCollection(
            &[
                D2D1_GRADIENT_STOP {
                    position: 0.,
                    color: color(a),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.,
                    color: color(b),
                },
            ],
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )?;
        self.rt.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: start,
                endPoint: end,
            },
            None,
            &stops,
        )
    }
    unsafe fn format(
        &self,
        size: i32,
        weight: i32,
        center: bool,
        face: u8,
    ) -> Result<IDWriteTextFormat> {
        let key = (size, weight, center, face);
        if let Some((_, f)) = self.formats.borrow().iter().find(|(k, _)| *k == key) {
            return Ok(f.clone());
        }
        let name = match face {
            1 => w!("Segoe MDL2 Assets"),
            2 if self.e.noto => w!("Noto Sans SC"),
            2 => w!("Microsoft YaHei UI"),
            _ => w!("Segoe UI"),
        };
        let f = self.e.write.CreateTextFormat(
            name,
            None,
            DWRITE_FONT_WEIGHT(weight),
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size as f32,
            w!("zh-CN"),
        )?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        if center {
            f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?
        }
        let sign = self.e.write.CreateEllipsisTrimmingSign(&f)?;
        f.SetTrimming(
            &DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                ..Default::default()
            },
            &sign,
        )?;
        self.formats.borrow_mut().push((key, f.clone()));
        Ok(f)
    }
    unsafe fn ring(
        &self,
        x: f32,
        y: f32,
        r: f32,
        vals: [Option<f64>; 2],
        tones: [u32; 2],
        track: u32,
        marker: Option<u32>,
    ) -> Result<()> {
        let radius = |v: f32| D2D1_ELLIPSE {
            point: pt(x, y),
            radiusX: v,
            radiusY: v,
        };
        let stroke = (r * if r >= 32. { 0.154 } else { 0.18 }).max(1.5);
        for k in 0..2 {
            let rad = r * [0.85, 0.57][k];
            self.rt.DrawEllipse(
                &radius(rad),
                self.ink(track),
                stroke,
                vals[k].is_none().then_some(&self.e.dotted),
            );
            let Some(v) = vals[k] else { continue };
            if v <= 0. {
                continue;
            }
            let c = tones[k];
            let brush = self.gradient(
                pt(x - r, y - r),
                pt(x + r, y + r),
                mix(c, 0xffffff, 0.29),
                c,
            )?;
            if v >= 100. {
                self.rt.DrawEllipse(&radius(rad), &brush, stroke, None);
                continue;
            }
            let path = self.e.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            let a = std::f32::consts::TAU * (v as f32 / 100.);
            sink.BeginFigure(pt(x, y - rad), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: pt(x + rad * a.sin(), y - rad * a.cos()),
                size: D2D_SIZE_F {
                    width: rad,
                    height: rad,
                },
                rotationAngle: 0.,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if v > 50. {
                    D2D1_ARC_SIZE_LARGE
                } else {
                    D2D1_ARC_SIZE_SMALL
                },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            self.rt.DrawGeometry(&path, &brush, stroke, &self.e.cap);
        }
        if let Some(c) = marker {
            self.rt.FillEllipse(&radius(r * 0.16), self.ink(c))
        }
        Ok(())
    }
    unsafe fn leaf(&self, x: f32, y: f32, r: f32) -> Result<()> {
        let p = |u: f32, v: f32| pt(x + (u - 18.) * r / 16., y + (v - 18.) * r / 16.);
        let path = self.e.factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        let curve = |a, b, c, d, e, f| {
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: p(a, b),
                point2: p(c, d),
                point3: p(e, f),
            })
        };
        sink.BeginFigure(p(7., 29.), D2D1_FIGURE_BEGIN_FILLED);
        curve(-2., 19., 7., 6., 31., 2.);
        curve(33., 20., 26., 34., 9., 31.);
        curve(13., 23., 18., 18., 24., 12.);
        curve(16., 16., 10., 23., 7., 29.);
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        let brush = self.gradient(p(9., 8.), p(29., 27.), 0x35d7ac, 0x008269)?;
        self.rt.FillGeometry(&path, &brush, None);
        Ok(())
    }
}
pub struct Surface {
    dc: HDC,
    dpi: i32,
    direct: Option<Direct>,
}
impl Surface {
    /// Paint the complete scene again through GDI on device/driver failure.
    pub unsafe fn frame(dc: HDC, w: i32, h: i32, dpi: i32, mut paint: impl FnMut(&Self)) {
        let direct = ENGINE.with(|cell| {
            let mut cached = cell.borrow_mut();
            if cached.is_none() {
                *cached = Engine::new().ok()
            }
            cached
                .clone()
                .and_then(|eng| Direct::begin(dc, w, h, eng).ok())
        });
        let mut s = Self { dc, dpi, direct };
        paint(&s);
        if let Some(d) = s.direct.take() {
            let result = d.rt.EndDraw(None, None);
            if result.is_err() || d.failed.get() {
                drop(d);
                paint(&s)
            }
        }
    }
    fn px(&self, n: i32) -> i32 {
        (self.dpi * n + 48) / 96
    }
    pub unsafe fn rect(&self, x: i32, y: i32, w: i32, h: i32, r: i32, c: u32) {
        let (l, t, right, bottom, rad) = (
            self.px(x),
            self.px(y),
            self.px(x + w),
            self.px(y + h),
            self.px(r),
        );
        if let Some(d) = &self.direct {
            let rect = D2D_RECT_F {
                left: l as f32,
                top: t as f32,
                right: right.max(l + 1) as f32,
                bottom: bottom.max(t + 1) as f32,
            };
            d.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: rad as f32,
                    radiusY: rad as f32,
                },
                d.ink(c),
            );
            return;
        }
        let region = CreateRoundRectRgn(l, t, right + 1, bottom + 1, 2 * rad, 2 * rad);
        let brush = CreateSolidBrush(rgb(c));
        FillRgn(self.dc, region, brush);
        DeleteObject(region);
        DeleteObject(brush);
    }
    pub unsafe fn text(
        &self,
        x: i32,
        cy: i32,
        width: i32,
        size: i32,
        weight: i32,
        c: u32,
        center: bool,
        text: &str,
    ) {
        if text.is_empty() || width <= 0 {
            return;
        }
        let face = if text.starts_with(|x: char| ('\u{e700}'..='\u{efff}').contains(&x)) {
            1
        } else if text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) {
            2
        } else {
            0
        };
        let (l, t, right, bottom, z) = (
            self.px(x),
            self.px(cy - size),
            self.px(x + width),
            self.px(cy + size),
            self.px(size),
        );
        if let Some(d) = &self.direct {
            if let Ok(f) = d.format(z, weight, center, face) {
                let data: Vec<_> = text.encode_utf16().collect();
                if size >= 15
                    && text.ends_with('%')
                    && text[..text.len() - 1]
                        .chars()
                        .all(|c| c.is_ascii_digit() || c == '↓' || c == ' ')
                {
                    if let Ok(layout) = d.e.write.CreateTextLayout(
                        &data,
                        &f,
                        (right - l) as f32,
                        (bottom - t) as f32,
                    ) {
                        let set = |start, length, ratio: f32| {
                            let _ = layout.SetFontSize(
                                z as f32 * ratio,
                                DWRITE_TEXT_RANGE {
                                    startPosition: start,
                                    length,
                                },
                            );
                        };
                        set(data.len() as u32 - 1, 1, 0.66);
                        if text.starts_with('↓') {
                            set(0, 1, 0.75)
                        }
                        d.rt.DrawTextLayout(
                            pt(l as f32, t as f32),
                            &layout,
                            d.ink(c),
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        );
                        return;
                    }
                }
                d.rt.DrawText(
                    &data,
                    &f,
                    &D2D_RECT_F {
                        left: l as f32,
                        top: t as f32,
                        right: right as f32,
                        bottom: bottom as f32,
                    },
                    d.ink(c),
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            } else {
                d.failed.set(true)
            }
            return;
        }
        let font = CreateFontW(
            -z,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide(["Segoe UI", "Segoe MDL2 Assets", "Microsoft YaHei UI"][face as usize]).as_ptr(),
        );
        let old = SelectObject(self.dc, font);
        SetTextColor(self.dc, rgb(c));
        SetBkMode(self.dc, TRANSPARENT as i32);
        DrawTextW(
            self.dc,
            wide(text).as_ptr(),
            -1,
            &mut RECT {
                left: l,
                top: t,
                right,
                bottom,
            },
            DT_SINGLELINE
                | DT_NOPREFIX
                | DT_VCENTER
                | DT_END_ELLIPSIS
                | if center { DT_CENTER } else { 0 },
        );
        SelectObject(self.dc, old);
        DeleteObject(font);
    }
    pub unsafe fn measure(&self, txt: &str, size: i32, weight: i32) -> i32 {
        if let Some(d) = &self.direct {
            let face = if txt.is_ascii() { 0 } else { 2 };
            if let Ok(f) = d.format(self.px(size), weight, false, face) {
                let data: Vec<_> = txt.encode_utf16().collect();
                if let Ok(layout) = d.e.write.CreateTextLayout(&data, &f, 4096., 128.) {
                    let mut metrics = DWRITE_TEXT_METRICS::default();
                    if layout.GetMetrics(&mut metrics).is_ok() {
                        return (metrics.width * 96. / self.dpi as f32).ceil() as i32;
                    }
                }
            }
        }
        txt.encode_utf16().count() as i32 * size
    }
    pub unsafe fn leaf(&self, x: i32, y: i32, r: i32) {
        let (x, y, r) = (self.px(x), self.px(y), self.px(r));
        if let Some(d) = &self.direct {
            if d.leaf(x as f32, y as f32, r as f32).is_err() {
                d.failed.set(true)
            }
        } else {
            paint::brand(self.dc, x, y, r, 0xffffff, 0xdce6ed, 0x15ac83, 0x3284ef)
        }
    }
    pub unsafe fn rings(
        &self,
        x: i32,
        y: i32,
        r: i32,
        vals: [Option<f64>; 2],
        tones: [u32; 2],
        track: u32,
        bg: u32,
        marker: Option<u32>,
    ) {
        let (x, y, r) = (self.px(x), self.px(y), self.px(r));
        if let Some(d) = &self.direct {
            if d.ring(x as f32, y as f32, r as f32, vals, tones, track, marker)
                .is_err()
            {
                d.failed.set(true)
            }
        } else {
            widget::rings(self.dc, x, y, r, vals, tones, track, bg, marker)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_drawing_at_windows_scales() {
        unsafe {
            let screen = GetDC(null_mut());
            let dc = CreateCompatibleDC(screen);
            assert!(!dc.is_null());
            for dpi in [96, 120, 144, 192] {
                let side = dpi * 2;
                let bitmap = CreateCompatibleBitmap(screen, side, side);
                let old = SelectObject(dc, bitmap);
                let mut direct = false;
                Surface::frame(dc, side, side, dpi, |v| {
                    direct = v.direct.is_some();
                    v.rect(0, 0, 192, 192, 0, 0xffffff);
                    v.rect(8, 8, 176, 176, 18, 0x22262e);
                    v.leaf(96, 54, 14);
                    v.rings(
                        96,
                        54,
                        40,
                        [Some(82.), Some(55.)],
                        [0x00b080, 0x4488ff],
                        0x444444,
                        0x22262e,
                        None,
                    );
                    v.text(12, 124, 168, 21, 600, 0xffffff, true, "82%");
                    v.text(12, 155, 168, 13, 500, 0xffffff, true, "当前账号优先");
                });
                assert!(direct);
                assert_eq!(GetPixel(dc, 0, 0), rgb(0xffffff));
                assert_eq!(GetPixel(dc, dpi, dpi + 4), rgb(0x22262e));
                assert_ne!(GetPixel(dc, 96 * dpi / 96, 50 * dpi / 96), rgb(0x22262e));
                SelectObject(dc, old);
                DeleteObject(bitmap);
            }
            release();
            DeleteDC(dc);
            ReleaseDC(null_mut(), screen);
        }
    }
}
