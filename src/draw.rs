//! Drawing in the units of Spotify's own styles ("CSS pixels"); `scale` turns them into pixels.
use crate::assets::*;
use windows::Win32::Graphics::Direct2D::{Common::*, *};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect { Rect { x, y, w, h } }

impl Rect {
    pub fn right(self) -> f32 { self.x + self.w }
    pub fn bottom(self) -> f32 { self.y + self.h }
    pub fn center(self) -> (f32, f32) { (self.x + self.w / 2.0, self.y + self.h / 2.0) }
    pub fn holds(self, x: f32, y: f32) -> bool { x >= self.x && x < self.right() && y >= self.y && y < self.bottom() }
    pub fn cut(self, by: Rect) -> Rect {
        let (x, y) = (self.x.max(by.x), self.y.max(by.y));
        rect(x, y, (self.right().min(by.right()) - x).max(0.0), (self.bottom().min(by.bottom()) - y).max(0.0))
    }
    pub fn grow(self, by: f32) -> Rect { rect(self.x - by, self.y - by, self.w + 2.0 * by, self.h + 2.0 * by) }
    pub fn around(center: (f32, f32), w: f32, h: f32) -> Rect { rect(center.0 - w / 2.0, center.1 - h / 2.0, w, h) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color(pub [u8; 3], pub f32);
impl From<[u8; 3]> for Color { fn from(c: [u8; 3]) -> Color { Color(c, 1.0) } }
impl Color {
    pub fn fade(self, by: f32) -> Color { Color(self.0, self.1 * by) }
    /// Somewhere between two colours.
    pub fn mix(self, to: Color, part: f32) -> Color { let at = |a: f32, b: f32| a + (b - a) * part; Color(std::array::from_fn(|i| at(self.0[i] as f32, to.0[i] as f32).round() as u8), at(self.1, to.1)) }
    pub fn d2d(self) -> D2D1_COLOR_F { D2D1_COLOR_F { r: self.0[0] as f32 / 255.0, g: self.0[1] as f32 / 255.0, b: self.0[2] as f32 / 255.0, a: self.1 } }
}
pub const WHITE: Color = Color([255; 3], 1.0);
pub const BLACK: Color = Color([0; 3], 1.0);
pub const AURA: f32 = 0.45; // how far the light around a round cover reaches, against its radius

#[derive(Clone, Copy, PartialEq)]
pub enum Shown { Yes, Waiting, Missing }

#[derive(Clone, Copy, PartialEq)]
pub enum Align { Left, Center, Right }

pub struct Draw<'a> { pub context: &'a ID2D1DeviceContext, pub assets: &'a Assets, pub scale: f32, brush: ID2D1SolidColorBrush, base: Matrix3x2, part: Option<Rect> }

fn f(r: Rect) -> D2D_RECT_F { D2D_RECT_F { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() } }

impl<'a> Draw<'a> {
    pub fn new(context: &'a ID2D1DeviceContext, assets: &'a Assets, scale: f32) -> windows::core::Result<Draw<'a>> {
        unsafe {
            let mut place = Matrix3x2::default();
            context.GetTransform(&mut place);
            let base = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: place.M31, M32: place.M32 };
            context.SetTransform(&base);
            context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            assets.frame.set(assets.frame.get() + 1);
            Ok(Draw { context, assets, scale, brush: context.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?, base, part: None })
        }
    }

    /// Only this part of the picture is drawn anew: what lies elsewhere needs no work.
    pub fn only(&mut self, part: Rect) { self.part = Some(part.grow(2.0)); }
    fn unseen(&self, area: Rect) -> bool { self.part.is_some_and(|p| { let both = p.cut(area); both.w <= 0.0 || both.h <= 0.0 }) }

    /// The nearest place on the pixel grid.
    pub fn snap(&self, v: f32) -> f32 { (v * self.scale).round() / self.scale }
    pub fn snapped(&self, r: Rect) -> Rect { let (x, y) = (self.snap(r.x), self.snap(r.y)); rect(x, y, self.snap(r.right()) - x, self.snap(r.bottom()) - y) }

    fn paint(&self, color: Color) -> &ID2D1SolidColorBrush { unsafe { self.brush.SetColor(&color.d2d()); } &self.brush }

    pub fn fill(&self, area: Rect, radius: f32, color: Color) {
        if self.unseen(area) { return; }
        let area = self.snapped(area);
        unsafe {
            if radius > 0.0 { self.context.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: f(area), radiusX: radius, radiusY: radius }, self.paint(color)); }
            else { self.context.FillRectangle(&f(area), self.paint(color)); }
        }
    }

    /// A bar with round ends that may stand between two pixels: for what moves.
    pub fn bar(&self, area: Rect, color: Color) {
        let radius = area.w.min(area.h) / 2.0;
        unsafe { self.context.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: f(area), radiusX: radius, radiusY: radius }, self.paint(color)); }
    }

    pub fn border(&self, area: Rect, radius: f32, width: f32, color: Color) {
        if self.unseen(area) { return; }
        let inner = self.snapped(area).grow(-width / 2.0);
        unsafe { self.context.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: f(inner), radiusX: radius, radiusY: radius }, self.paint(color), width, None); }
    }

    pub fn circle(&self, center: (f32, f32), radius: f32, color: Color) {
        unsafe { self.context.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: center.0, Y: center.1 }, radiusX: radius, radiusY: radius }, self.paint(color)); }
    }

    /// A small triangle that points down or up, `half` its width.
    pub fn triangle(&self, center: (f32, f32), half: f32, down: bool, color: Color) {
        let (x, y, high) = (center.0, center.1, if down { half / 2.0 } else { -half / 2.0 });
        let _ = (|| -> windows::core::Result<()> { unsafe {
            let shape = self.context.GetFactory()?.CreatePathGeometry()?;
            let pen = shape.Open()?;
            pen.BeginFigure(Vector2 { X: x - half, Y: y - high }, D2D1_FIGURE_BEGIN_FILLED);
            pen.AddLines(&[Vector2 { X: x + half, Y: y - high }, Vector2 { X: x, Y: y + high }]);
            pen.EndFigure(D2D1_FIGURE_END_CLOSED);
            pen.Close()?;
            self.context.FillGeometry(&shape, self.paint(color), None);
            Ok(())
        } })();
    }

    pub fn line(&self, from: (f32, f32), to: (f32, f32), width: f32, color: Color) {
        unsafe { self.context.DrawLine(Vector2 { X: from.0, Y: from.1 }, Vector2 { X: to.0, Y: to.1 }, self.paint(color), width, None); }
    }

    /// A line through all the points with round ends and corners.
    pub fn stroke(&self, points: &[(f32, f32)], width: f32, color: Color) {
        if points.len() < 2 { return; }
        let _ = (|| -> windows::core::Result<()> { unsafe {
            let factory = self.context.GetFactory()?;
            let shape = factory.CreatePathGeometry()?;
            let pen = shape.Open()?;
            let at = |p: &(f32, f32)| Vector2 { X: p.0, Y: p.1 };
            pen.BeginFigure(at(&points[0]), D2D1_FIGURE_BEGIN_HOLLOW);
            pen.AddLines(&points[1..].iter().map(at).collect::<Vec<_>>());
            pen.EndFigure(D2D1_FIGURE_END_OPEN);
            pen.Close()?;
            let round = factory.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0, ..Default::default() }, None)?;
            self.context.DrawGeometry(&shape, self.paint(color), width, &round);
            Ok(())
        } })();
    }

    /// One line of text in the middle of the area's height, with dots at the end if it is too long. Returns its width.
    pub fn text(&self, text: &str, style: Style, area: Rect, color: Color) -> f32 { self.text_at(text, style, area, color, Align::Left) }

    pub fn text_at(&self, text: &str, style: Style, area: Rect, color: Color, side: Align) -> f32 {
        let Ok(layout) = self.assets.layout(text, style, area.w, None) else { return 0.0 };
        let mut size = DWRITE_TEXT_METRICS::default();
        unsafe { let _ = layout.GetMetrics(&mut size); }
        let width = size.width.min(area.w);
        let x = match side { Align::Left => area.x, Align::Center => area.x + (area.w - width) / 2.0, Align::Right => area.right() - width };
        let (up, down) = style.face.reach();
        let above = up * style.size(); // the base line lies on whole pixels
        let top = self.snap(area.y + (area.h - (up + down) * style.size()) / 2.0 + above) - above;
        if !self.unseen(rect(x, area.y, width, area.h).grow(style.size())) { self.put(&layout, x, top, color); }
        width
    }

    pub fn width(&self, text: &str, style: Style) -> f32 { self.assets.width(text, style) }

    /// Text in several lines. Returns its height.
    pub fn paragraph(&self, text: &str, style: Style, line: f32, x: f32, y: f32, width: f32, color: Color) -> f32 {
        let Ok(layout) = self.assets.layout(text, style, width, Some(line)) else { return line };
        let mut size = DWRITE_TEXT_METRICS::default();
        unsafe { let _ = layout.GetMetrics(&mut size); }
        let high = size.lineCount.max(1) as f32 * line;
        if color.1 > 0.0 && !self.unseen(rect(x, y, width, high).grow(line)) { self.put(&layout, x, self.snap(y), color); }
        high
    }

    /// The light around words: `text-shadow: 0 0 12px`.
    #[allow(clippy::too_many_arguments)]
    pub fn glow(&self, text: &str, style: Style, line: f32, x: f32, y: f32, width: f32, color: Color) {
        let Ok(layout) = self.assets.layout(text, style, width, Some(line)) else { return };
        let _ = (|| -> windows::core::Result<()> { unsafe {
            let words = self.context.CreateCommandList()?;
            let window = self.context.GetTarget()?;
            self.context.SetTarget(&words);
            self.put(&layout, x, self.snap(y), color);
            self.context.SetTarget(&window);
            words.Close()?;
            let blur = self.context.CreateEffect(&CLSID_D2D1GaussianBlur)?;
            blur.SetInput(0, &words, true);
            blur.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &(6.0 * self.scale).to_le_bytes())?;
            let mut place = Matrix3x2::default();
            self.context.GetTransform(&mut place);
            self.context.SetTransform(&Matrix3x2::identity()); // the words were noted with their place already
            self.context.DrawImage(&blur.GetOutput()?, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            self.context.SetTransform(&place);
            Ok(())
        } })();
    }

    fn put(&self, layout: &IDWriteTextLayout, x: f32, y: f32, color: Color) {
        unsafe { self.context.DrawTextLayout(Vector2 { X: x, Y: y }, layout, self.paint(color), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_NO_SNAP); }
    }

    /// An icon by its name in assets/spotify/icons.txt, `size` units high.
    pub fn icon(&self, name: &str, center: (f32, f32), size: f32, color: Color) {
        if self.unseen(Rect::around(center, size, size).grow(size / 2.0)) { return; }
        let Some(icon) = self.assets.icons.get(name) else { return };
        let [x, y, w, h] = icon.area;
        let zoom = size / w.max(h);
        let (left, top) = (self.snap(center.0 - w * zoom / 2.0), self.snap(center.1 - h * zoom / 2.0));
        self.moved(Matrix3x2 { M11: zoom, M12: 0.0, M21: 0.0, M22: zoom, M31: left - x * zoom, M32: top - y * zoom }, || {
            for shape in &icon.shapes { unsafe { if icon.stroke > 0.0 { self.context.DrawGeometry(shape, self.paint(color), icon.stroke, None); } else { self.context.FillGeometry(shape, self.paint(color), None); } } }
        });
    }

    fn moved(&self, by: Matrix3x2, paint: impl FnOnce()) {
        unsafe {
            let mut old = Matrix3x2::default();
            self.context.GetTransform(&mut old);
            self.context.SetTransform(&(by * old));
            paint();
            self.context.SetTransform(&old);
        }
    }

    /// A picture by its address. Until it is there, its address is noted in `wanted`.
    pub fn image(&self, address: &str, area: Rect, radius: f32) -> Shown {
        if address.is_empty() { return Shown::Missing; }
        let area = self.snapped(area);
        let key: PictureKey = (address.to_string(), (area.w * self.scale).round() as u32, (area.h * self.scale).round() as u32);
        if key.1 == 0 || key.2 == 0 { return Shown::Missing; }
        let mut pictures = self.assets.pictures.borrow_mut();
        let entry = pictures.entry(key.clone()).or_insert_with(|| { self.assets.wanted.borrow_mut().push(key.clone()); (Picture::Asked, 0) });
        entry.1 = self.assets.frame.get();
        unsafe {
            if let Picture::Pixels(pixels) = &entry.0 {
                let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
                let made = self.context.CreateBitmap(D2D_SIZE_U { width: key.1, height: key.2 }, Some(pixels.as_ptr() as _), key.1 * 4, &D2D1_BITMAP_PROPERTIES1 { pixelFormat: format, dpiX: 96.0, dpiY: 96.0, ..Default::default() });
                entry.0 = made.map_or(Picture::Missing, Picture::Ready);
            }
            let bitmap = match &entry.0 { Picture::Ready(bitmap) => bitmap, Picture::Missing => return Shown::Missing, _ => return Shown::Waiting };
            if self.unseen(area) { return Shown::Yes; }
            let small = 1.0 / self.scale;
            let place = Matrix3x2 { M11: small, M12: 0.0, M21: 0.0, M22: small, M31: area.x, M32: area.y };
            let Ok(brush) = self.context.CreateBitmapBrush(bitmap, Some(&D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR }), Some(&D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: place })) else { return Shown::Missing };
            if radius > 0.0 { self.context.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: f(area), radiusX: radius, radiusY: radius }, &brush); } else { self.context.FillRectangle(&f(area), &brush); }
        }
        Shown::Yes
    }

    /// Draws only inside of the area.
    pub fn clipped(&self, area: Rect, paint: impl FnOnce()) {
        unsafe {
            self.context.PushAxisAlignedClip(&f(self.snapped(area)), D2D1_ANTIALIAS_MODE_ALIASED);
            paint();
            self.context.PopAxisAlignedClip();
        }
    }

    /// Colours that flow into each other from left to right.
    pub fn across(&self, area: Rect, colors: &[Color]) {
        if self.unseen(area) { return; }
        let stops: Vec<D2D1_GRADIENT_STOP> = colors.iter().enumerate().map(|(n, c)| D2D1_GRADIENT_STOP { position: n as f32 / (colors.len() - 1) as f32, color: c.d2d() }).collect();
        unsafe {
            let made = self.context.cast::<ID2D1RenderTarget>().and_then(|t| t.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP))
                .and_then(|stops| self.context.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: area.x, Y: 0.0 }, endPoint: Vector2 { X: area.right(), Y: 0.0 } }, None, &stops));
            if let Ok(brush) = made { self.context.FillRectangle(&f(self.snapped(area)), &brush); }
        }
    }

    /// Draws inside of the area and lets the picture fade at its upper and lower edge (or left and right, with `across`).
    pub fn faded(&self, area: Rect, before: f32, after: f32, across: bool, paint: impl FnOnce()) {
        if self.unseen(area) { return self.clipped(area, paint); }
        unsafe {
            let long = if across { area.w } else { area.h };
            let stop = |position: f32, a: f32| D2D1_GRADIENT_STOP { position: position.clamp(0.0, 1.0), color: D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a } };
            let stops = [stop(0.0, if before > 0.0 { 0.0 } else { 1.0 }), stop(before / long, 1.0), stop(1.0 - after / long, 1.0), stop(1.0, if after > 0.0 { 0.0 } else { 1.0 })];
            let made = self.context.cast::<ID2D1RenderTarget>().and_then(|t| t.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)).and_then(|stops| {
                let end = if across { Vector2 { X: area.right(), Y: 0.0 } } else { Vector2 { X: 0.0, Y: area.bottom() } };
                self.context.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: area.x, Y: area.y }, endPoint: Vector2 { X: if across { end.X } else { area.x }, Y: if across { area.y } else { end.Y } } }, None, &stops)
            });
            let Ok(brush) = made else { return self.clipped(area, paint) };
            let parameters = D2D1_LAYER_PARAMETERS1 { contentBounds: f(self.snapped(area)), maskAntialiasMode: D2D1_ANTIALIAS_MODE_ALIASED, maskTransform: Matrix3x2::identity(), opacity: 1.0, opacityBrush: std::mem::ManuallyDrop::new(Some(brush.cast().unwrap())), ..Default::default() };
            self.context.PushLayer(&parameters, None);
            paint();
            self.context.PopLayer();
            drop(std::mem::ManuallyDrop::into_inner(parameters.opacityBrush));
        }
    }

    /// The light around the round cover, seen only outside of the circle: strongest at its edge, from there it fades to nothing.
    pub fn halo(&self, center: (f32, f32), radius: f32, color: Color) {
        let reach = radius * (1.0 + AURA);
        let stop = |r: f32, a: f32| D2D1_GRADIENT_STOP { position: r / reach, color: Color(color.0, color.1 * a).d2d() };
        let thin = 0.5 / self.scale;
        let mut stops = vec![stop(0.0, 0.0), stop(radius - thin, 0.0)];
        stops.extend((0..=32).map(|i| { let t = i as f32 / 32.0; stop(radius + thin + (reach - radius - thin) * t, 0.9 * (1.0 - t) * (1.0 - t)) }));
        unsafe {
            let made = self.context.cast::<ID2D1RenderTarget>().and_then(|t| t.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)).and_then(|stops|
                self.context.CreateRadialGradientBrush(&D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: Vector2 { X: center.0, Y: center.1 }, radiusX: reach, radiusY: reach, ..Default::default() }, None, &stops));
            if let Ok(brush) = made { self.context.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: center.0, Y: center.1 }, radiusX: reach, radiusY: reach }, &brush); }
        }
    }

    /// Light that falls on glass: strongest at the mouse, weak far from it; and the edge, which shines beside the mouse. On a bright button the glass is dark instead, and clear at the mouse.
    pub fn glass(&self, area: Rect, radius: f32, at: (f32, f32), on: f32, light: Color, bright: bool) {
        let reach = area.w.min(area.h) * 1.3;
        let beam = |near: Color, far: Color| unsafe {
            let stops = [(0.0, near), (1.0, far)].map(|(position, color)| D2D1_GRADIENT_STOP { position, color: color.fade(on).d2d() });
            let stops = self.context.cast::<ID2D1RenderTarget>()?.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            self.context.CreateRadialGradientBrush(&D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: Vector2 { X: at.0, Y: at.1 }, radiusX: reach, radiusY: reach, ..Default::default() }, None, &stops)
        };
        let round = |area: Rect| D2D1_ROUNDED_RECT { rect: f(area), radiusX: radius, radiusY: radius };
        let (inside, edge) = if bright { (beam(BLACK.fade(0.0), BLACK.fade(0.2)), beam(WHITE, BLACK.fade(0.12))) } else { (beam(light.fade(0.3), light.fade(0.07)), beam(light.fade(0.95), light.fade(0.15))) };
        unsafe {
            if let Ok(brush) = inside { self.context.FillRoundedRectangle(&round(area), &brush); }
            if let Ok(brush) = edge { self.context.DrawRoundedRectangle(&round(area.grow(-0.7)), &brush, 1.4, None); }
        }
    }

    pub fn finish(self) { unsafe { self.context.SetTransform(&self.base); } self.assets.tidy(); }
}
