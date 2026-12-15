//! GDI+ 的最小 FFI 封装：只封装画卡片需要的那些函数。
//! 不引入额外 crate，直接用系统自带的 gdiplus.dll。
#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::ffi::c_void;
use std::ptr::null_mut;

pub type Status = i32;
pub const OK: Status = 0;

#[repr(C)]
pub struct GdiplusStartupInput {
    pub version: u32,
    pub callback: *const c_void,
    pub callback_ctx: *const c_void,
    pub suppress_bg_thread: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
}

#[repr(C)]
pub struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(token: *mut usize, input: *const GdiplusStartupInput, output: *mut c_void) -> Status;
    fn GdiplusShutdown(token: usize) -> ();

    fn GdipCreateBitmapFromScan0(w: i32, h: i32, stride: i32, format: i32, scan0: *mut u8, bitmap: *mut *mut c_void) -> Status;
    fn GdipGetImageGraphicsContext(image: *mut c_void, graphics: *mut *mut c_void) -> Status;
    fn GdipGetImageWidth(image: *mut c_void, w: *mut u32) -> Status;
    fn GdipGetImageHeight(image: *mut c_void, h: *mut u32) -> Status;
    fn GdipDisposeImage(image: *mut c_void) -> Status;
    fn GdipSaveImageToFile(image: *mut c_void, filename: *const u16, clsid: *const Guid, params: *const c_void) -> Status;
    fn GdipLoadImageFromFile(filename: *const u16, image: *mut *mut c_void) -> Status;

    fn GdipDeleteGraphics(g: *mut c_void) -> Status;
    fn GdipGraphicsClear(g: *mut c_void, color: u32) -> Status;
    fn GdipSetSmoothingMode(g: *mut c_void, mode: i32) -> Status;
    fn GdipSetTextRenderingHint(g: *mut c_void, hint: i32) -> Status;
    fn GdipSetInterpolationMode(g: *mut c_void, mode: i32) -> Status;
    fn GdipSetPixelOffsetMode(g: *mut c_void, mode: i32) -> Status;
    fn GdipSetCompositingMode(g: *mut c_void, mode: i32) -> Status;

    fn GdipCreateSolidFill(color: u32, brush: *mut *mut c_void) -> Status;
    fn GdipSetSolidFillColor(brush: *mut c_void, color: u32) -> Status;
    fn GdipDeleteBrush(brush: *mut c_void) -> Status;

    fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut *mut c_void) -> Status;
    fn GdipDeletePen(pen: *mut c_void) -> Status;

    fn GdipCreatePath(mode: i32, path: *mut *mut c_void) -> Status;
    fn GdipDeletePath(path: *mut c_void) -> Status;
    fn GdipAddPathArc(path: *mut c_void, x: f32, y: f32, w: f32, h: f32, start: f32, sweep: f32) -> Status;
    fn GdipAddPathLine(path: *mut c_void, x1: f32, y1: f32, x2: f32, y2: f32) -> Status;
    #[allow(dead_code)]
    fn GdipAddPathBezier(path: *mut c_void, x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32, x4: f32, y4: f32) -> Status;
    fn GdipStartPathFigure(path: *mut c_void) -> Status;
    fn GdipClosePathFigure(path: *mut c_void) -> Status;
    fn GdipFillPath(g: *mut c_void, brush: *mut c_void, path: *mut c_void) -> Status;
    fn GdipDrawPath(g: *mut c_void, pen: *mut c_void, path: *mut c_void) -> Status;
    fn GdipSetClipPath(g: *mut c_void, path: *mut c_void, mode: i32) -> Status;
    fn GdipResetClip(g: *mut c_void) -> Status;

    fn GdipCreateFontFamilyFromName(name: *const u16, collection: *mut c_void, family: *mut *mut c_void) -> Status;
    fn GdipDeleteFontFamily(family: *mut c_void) -> Status;
    fn GdipCreateFont(family: *mut c_void, size: f32, style: i32, unit: i32, font: *mut *mut c_void) -> Status;
    fn GdipDeleteFont(font: *mut c_void) -> Status;
    fn GdipCreateStringFormat(attrs: i32, language: u16, format: *mut *mut c_void) -> Status;
    fn GdipDeleteStringFormat(format: *mut c_void) -> Status;
    fn GdipSetStringFormatAlign(format: *mut c_void, align: i32) -> Status;
    fn GdipSetStringFormatLineAlign(format: *mut c_void, align: i32) -> Status;
    fn GdipSetStringFormatTrimming(format: *mut c_void, trimming: i32) -> Status;
    fn GdipSetStringFormatFlags(format: *mut c_void, flags: i32) -> Status;
    fn GdipDrawString(g: *mut c_void, s: *const u16, len: i32, font: *mut c_void, rect: *const RectF, format: *mut c_void, brush: *mut c_void) -> Status;
    fn GdipMeasureString(g: *mut c_void, s: *const u16, len: i32, font: *mut c_void, rect: *const RectF, format: *mut c_void, bounds: *mut RectF, fitted: *mut i32, lines: *mut i32) -> Status;

    fn GdipDrawImageRectRect(g: *mut c_void, image: *mut c_void, dx: f32, dy: f32, dw: f32, dh: f32,
                             sx: f32, sy: f32, sw: f32, sh: f32, unit: i32, attrs: *const c_void,
                             callback: *const c_void, cb_data: *const c_void) -> Status;
    fn GdipDrawImageRect(g: *mut c_void, image: *mut c_void, x: f32, y: f32, w: f32, h: f32) -> Status;
}

// ---- 常量
pub const PIXEL_FORMAT_32BPP_PARGB: i32 = 0x000E200B;
pub const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026200A;
pub const PIXEL_FORMAT_32BPP_RGB: i32 = 0x00022009;
pub const UNIT_PIXEL: i32 = 2;
pub const SMOOTHING_ANTIALIAS: i32 = 4;
pub const TEXT_RENDER_ANTIALIAS: i32 = 4;
pub const INTERP_HIGH_QUALITY_BICUBIC: i32 = 7;
pub const PIXEL_OFFSET_HALF: i32 = 2;
pub const FILL_MODE_ALTERNATE: i32 = 0;
pub const FONT_STYLE_REGULAR: i32 = 0;
pub const FONT_STYLE_BOLD: i32 = 1;
pub const STRING_ALIGN_NEAR: i32 = 0;
pub const STRING_ALIGN_CENTER: i32 = 1;
pub const STRING_ALIGN_FAR: i32 = 2;
pub const STRING_LINE_ALIGN_NEAR: i32 = 0;
pub const STRING_LINE_ALIGN_CENTER: i32 = 1;
pub const STRING_TRIMMING_ELLIPSIS_WORD: i32 = 3;
pub const STRING_FORMAT_NO_WRAP: i32 = 0x00001000;

pub fn argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

pub struct GdiPlus {
    token: usize,
}

impl GdiPlus {
    pub fn new() -> Option<Self> {
        let input = GdiplusStartupInput {
            version: 1,
            callback: null_mut(),
            callback_ctx: null_mut(),
            suppress_bg_thread: 0,
        };
        let mut token = 0usize;
        let st = unsafe { GdiplusStartup(&mut token, &input, null_mut()) };
        if st == OK { Some(Self { token }) } else { None }
    }
}

impl Drop for GdiPlus {
    fn drop(&mut self) {
        unsafe { GdiplusShutdown(self.token) };
    }
}

/// 一条 GDI+ 路径（圆角矩形等）
pub struct Path(pub *mut c_void);

impl Path {
    pub fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Self> {
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        let mut p: *mut c_void = null_mut();
        if unsafe { GdipCreatePath(FILL_MODE_ALTERNATE, &mut p) } != OK {
            return None;
        }
        if r <= 0.5 {
            unsafe {
                GdipAddPathLine(p, x, y, x + w, y);
                GdipAddPathLine(p, x + w, y, x + w, y + h);
                GdipAddPathLine(p, x + w, y + h, x, y + h);
                GdipAddPathLine(p, x, y + h, x, y);
                GdipClosePathFigure(p);
            }
            return Some(Self(p));
        }
        let d = r * 2.0;
        let _ = d;
        // 用四次贝塞尔画圆角（squircle 风格）：曲线比正圆弧更外扩，观感更圆润顺滑
        const K: f32 = 0.44; // 越小于 0.5523 越饱满
        let k = r * K;
        let (l, t, rr, b) = (x, y, x + w, y + h);
        unsafe {
            GdipAddPathLine(p, l + r, t, rr - r, t);
            // 右上角
            GdipAddPathBezier(p, rr - r, t, rr - k, t, rr, t + r - k, rr, t + r);
            GdipAddPathLine(p, rr, t + r, rr, b - r);
            // 右下角
            GdipAddPathBezier(p, rr, b - r, rr, b - k, rr - r + k, b, rr - r, b);
            GdipAddPathLine(p, rr - r, b, l + r, b);
            // 左下角
            GdipAddPathBezier(p, l + r, b, l + k, b, l, b - r + k, l, b - r);
            GdipAddPathLine(p, l, b - r, l, t + r);
            // 左上角
            GdipAddPathBezier(p, l, t + r, l, t + k, l + r - k, t, l + r, t);
            GdipClosePathFigure(p);
        }
        Some(Self(p))
    }
}

impl Drop for Path {
    fn drop(&mut self) {
        unsafe { GdipDeletePath(self.0) };
    }
}

pub struct Brush(pub *mut c_void);

impl Brush {
    pub fn solid(color: u32) -> Option<Self> {
        let mut b: *mut c_void = null_mut();
        if unsafe { GdipCreateSolidFill(color, &mut b) } != OK { None } else { Some(Self(b)) }
    }
    pub fn set_color(&self, color: u32) {
        unsafe { GdipSetSolidFillColor(self.0, color) };
    }
}

impl Drop for Brush {
    fn drop(&mut self) {
        unsafe { GdipDeleteBrush(self.0) };
    }
}

pub struct Pen(pub *mut c_void);

impl Pen {
    pub fn new(color: u32, width: f32) -> Option<Self> {
        let mut p: *mut c_void = null_mut();
        if unsafe { GdipCreatePen1(color, width, UNIT_PIXEL, &mut p) } != OK { None } else { Some(Self(p)) }
    }
}

impl Drop for Pen {
    fn drop(&mut self) {
        unsafe { GdipDeletePen(self.0) };
    }
}

pub struct Font(pub *mut c_void);
pub struct FontFamily(pub *mut c_void);

impl FontFamily {
    pub fn named(name: &str) -> Option<Self> {
        let w = to_wide(name);
        let mut f: *mut c_void = null_mut();
        if unsafe { GdipCreateFontFamilyFromName(w.as_ptr(), null_mut(), &mut f) } != OK || f.is_null() {
            None
        } else {
            Some(Self(f))
        }
    }
}

impl Drop for FontFamily {
    fn drop(&mut self) {
        unsafe { GdipDeleteFontFamily(self.0) };
    }
}

// GDI+ 对象只在主线程使用；字体家族放全局静态里需要这两个标记
unsafe impl Send for FontFamily {}
unsafe impl Sync for FontFamily {}
unsafe impl Send for GdiPlus {}
unsafe impl Sync for GdiPlus {}

pub struct StringFormat(pub *mut c_void);

impl StringFormat {
    pub fn new(align: i32, line_align: i32, trimming: i32) -> Option<Self> {
        let mut f: *mut c_void = null_mut();
        if unsafe { GdipCreateStringFormat(0, 0, &mut f) } != OK {
            return None;
        }
        unsafe {
            GdipSetStringFormatAlign(f, align);
            GdipSetStringFormatLineAlign(f, line_align);
            GdipSetStringFormatTrimming(f, trimming);
            GdipSetStringFormatFlags(f, 0x00004000); // NoClip，避免描边被裁掉
        }
        Some(Self(f))
    }
}

impl Drop for StringFormat {
    fn drop(&mut self) {
        unsafe { GdipDeleteStringFormat(self.0) };
    }
}

pub struct Image(pub *mut c_void);

impl Image {
    pub fn from_file(path: &str) -> Option<Self> {
        let w = to_wide(path);
        let mut img: *mut c_void = null_mut();
        if unsafe { GdipLoadImageFromFile(w.as_ptr(), &mut img) } != OK || img.is_null() {
            None
        } else {
            Some(Self(img))
        }
    }
    pub fn size(&self) -> (u32, u32) {
        let (mut w, mut h) = (0u32, 0u32);
        unsafe {
            GdipGetImageWidth(self.0, &mut w);
            GdipGetImageHeight(self.0, &mut h);
        }
        (w, h)
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        unsafe { GdipDisposeImage(self.0) };
    }
}

/// 一块 GDI+ 位图（32bpp，预乘 alpha），可以直接喂给 UpdateLayeredWindow
pub struct Bitmap {
    pub image: *mut c_void,
    pub graphics: *mut c_void,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Bitmap {
    pub fn new(w: u32, h: u32) -> Option<Self> {
        Self::new_with_format(w, h, PIXEL_FORMAT_32BPP_PARGB)
    }

    /// 不透明位图（32bppRGB）：文字/图片画在这上面 alpha 不会被吞掉
    pub fn new_rgb(w: u32, h: u32) -> Option<Self> {
        Self::new_with_format(w, h, PIXEL_FORMAT_32BPP_RGB)
    }

    fn new_with_format(w: u32, h: u32, format: i32) -> Option<Self> {
        let stride = (w * 4) as i32;
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let mut img: *mut c_void = null_mut();
        let st = unsafe {
            GdipCreateBitmapFromScan0(w as i32, h as i32, stride, format,
                                      pixels.as_mut_ptr(), &mut img)
        };
        if st != OK || img.is_null() {
            return None;
        }
        let mut g: *mut c_void = null_mut();
        if unsafe { GdipGetImageGraphicsContext(img, &mut g) } != OK {
            unsafe { GdipDisposeImage(img) };
            return None;
        }
        unsafe {
            GdipSetSmoothingMode(g, SMOOTHING_ANTIALIAS);
            GdipSetTextRenderingHint(g, TEXT_RENDER_ANTIALIAS);
            GdipSetInterpolationMode(g, INTERP_HIGH_QUALITY_BICUBIC);
            GdipSetPixelOffsetMode(g, PIXEL_OFFSET_HALF);
            GdipGraphicsClear(g, 0);
        }
        Some(Self { image: img, graphics: g, width: w, height: h, pixels })
    }

    /// 把内容（不透明 RGB）与蒙版（alpha）合成为一张预乘位图
    pub fn compose(content: &Bitmap, mask: &Bitmap) -> Option<Bitmap> {
        if content.width != mask.width || content.height != mask.height {
            return None;
        }
        let w = content.width;
        let h = content.height;
        let mut out = Bitmap::new(w, h)?;
        for i in (0..out.pixels.len()).step_by(4) {
            let a = mask.pixels[i + 3] as u32;
            if a == 0 {
                out.pixels[i] = 0;
                out.pixels[i + 1] = 0;
                out.pixels[i + 2] = 0;
                out.pixels[i + 3] = 0;
                continue;
            }
            out.pixels[i] = ((content.pixels[i] as u32 * a + 127) / 255) as u8;
            out.pixels[i + 1] = ((content.pixels[i + 1] as u32 * a + 127) / 255) as u8;
            out.pixels[i + 2] = ((content.pixels[i + 2] as u32 * a + 127) / 255) as u8;
            out.pixels[i + 3] = a as u8;
        }
        Some(out)
    }

    /// 高质量缩放（超采样降采样用）
    pub fn scale_to(&self, w: u32, h: u32) -> Option<Bitmap> {
        let out = Bitmap::new(w, h)?;
        unsafe {
            GdipDrawImageRect(out.graphics, self.image, 0.0, 0.0, w as f32, h as f32);
        }
        Some(out)
    }

    pub fn g(&self) -> *mut c_void {
        self.graphics
    }

    pub fn fill_path(&self, brush: &Brush, path: &Path) -> bool {
        unsafe { GdipFillPath(self.graphics, brush.0, path.0) == OK }
    }

    pub fn draw_path(&self, pen: &Pen, path: &Path) -> bool {
        unsafe { GdipDrawPath(self.graphics, pen.0, path.0) == OK }
    }

    pub fn clip_path(&self, path: &Path) -> bool {
        unsafe { GdipSetClipPath(self.graphics, path.0, 1) == OK }
    }

    pub fn reset_clip(&self) {
        unsafe { GdipResetClip(self.graphics) };
    }

    pub fn draw_image_cover(&self, img: &Image, dx: f32, dy: f32, dw: f32, dh: f32) -> bool {
        let (sw, sh) = img.size();
        if sw == 0 || sh == 0 {
            return false;
        }
        // 等比填满（KeepAspectRatioByExpanding 的裁剪版）
        let scale = (dw / sw as f32).max(dh / sh as f32);
        let cw = dw / scale;
        let ch = dh / scale;
        let sx = (sw as f32 - cw) / 2.0;
        let sy = (sh as f32 - ch) / 2.0;
        unsafe {
            GdipDrawImageRectRect(self.graphics, img.0, dx, dy, dw, dh, sx, sy, cw, ch,
                                  UNIT_PIXEL, null_mut(), null_mut(), null_mut()) == OK
        }
    }

    pub fn draw_text(&self, text: &str, font: &Font, rect: RectF, fmt: &StringFormat, brush: &Brush) -> bool {
        let w = to_wide(text);
        let len = w.len() as i32 - 1;
        unsafe {
            GdipDrawString(self.graphics, w.as_ptr(), len, font.0, &rect, fmt.0, brush.0) == OK
        }
    }

    pub fn measure_text(&self, text: &str, font: &Font, rect: RectF, fmt: &StringFormat) -> RectF {
        let w = to_wide(text);
        let len = w.len() as i32 - 1;
        let mut bounds = RectF::default();
        let mut fitted = 0i32;
        let mut lines = 0i32;
        unsafe {
            GdipMeasureString(self.graphics, w.as_ptr(), len, font.0, &rect, fmt.0,
                              &mut bounds, &mut fitted, &mut lines);
        }
        bounds
    }

    /// 保存直通 alpha 的 PNG：GDI+ 在预乘位图上输出的是预乘数据，
    /// 直接存会把文字存暗，这里反预乘一次，供预览检查用
    pub fn save_png_straight(&self, path: &str) -> bool {
        let w = self.width as usize;
        let h = self.height as usize;
        let mut straight = vec![0u8; w * h * 4];
        for i in (0..self.pixels.len()).step_by(4) {
            let a = self.pixels[i + 3] as u32;
            if a == 0 {
                continue;
            }
            straight[i] = ((self.pixels[i] as u32 * 255 + a / 2) / a).min(255) as u8;
            straight[i + 1] = ((self.pixels[i + 1] as u32 * 255 + a / 2) / a).min(255) as u8;
            straight[i + 2] = ((self.pixels[i + 2] as u32 * 255 + a / 2) / a).min(255) as u8;
            straight[i + 3] = a as u8;
        }
        let stride = (w * 4) as i32;
        let mut img: *mut c_void = std::ptr::null_mut();
        let st = unsafe {
            GdipCreateBitmapFromScan0(w as i32, h as i32, stride, PIXEL_FORMAT_32BPP_ARGB,
                                      straight.as_mut_ptr(), &mut img)
        };
        if st != OK || img.is_null() {
            return false;
        }
        let clsid = Guid {
            data1: 0x557CF406,
            data2: 0x1A04,
            data3: 0x11D3,
            data4: [0x9A, 0x73, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E],
        };
        let wp = to_wide(path);
        let ok = unsafe { GdipSaveImageToFile(img, wp.as_ptr(), &clsid, null_mut()) == OK };
        unsafe { GdipDisposeImage(img) };
        ok
    }

    pub fn save_png(&self, path: &str) -> bool {
        let clsid = Guid {
            data1: 0x557CF406,
            data2: 0x1A04,
            data3: 0x11D3,
            data4: [0x9A, 0x73, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E],
        };
        let w = to_wide(path);
        unsafe { GdipSaveImageToFile(self.image, w.as_ptr(), &clsid, null_mut()) == OK }
    }
}

/// 把一块直通 alpha 的 BGRA 像素直接存成 PNG（头像缓存用）
pub fn save_bgra_png(path: &str, w: u32, h: u32, bgra: &mut [u8]) -> bool {
    let stride = (w * 4) as i32;
    let mut img: *mut c_void = null_mut();
    let st = unsafe {
        GdipCreateBitmapFromScan0(w as i32, h as i32, stride, PIXEL_FORMAT_32BPP_ARGB,
                                  bgra.as_mut_ptr(), &mut img)
    };
    if st != OK || img.is_null() {
        return false;
    }
    let clsid = Guid {
        data1: 0x557CF406,
        data2: 0x1A04,
        data3: 0x11D3,
        data4: [0x9A, 0x73, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E],
    };
    let wp = to_wide(path);
    let ok = unsafe { GdipSaveImageToFile(img, wp.as_ptr(), &clsid, null_mut()) == OK };
    unsafe { GdipDisposeImage(img) };
    ok
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            if !self.graphics.is_null() {
                GdipDeleteGraphics(self.graphics);
            }
            if !self.image.is_null() {
                GdipDisposeImage(self.image);
            }
        }
    }
}

pub fn make_font(family: &FontFamily, size: f32, bold: bool) -> Option<Font> {
    let mut f: *mut c_void = null_mut();
    let style = if bold { FONT_STYLE_BOLD } else { FONT_STYLE_REGULAR };
    if unsafe { GdipCreateFont(family.0, size, style, UNIT_PIXEL, &mut f) } != OK {
        None
    } else {
        Some(Font(f))
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        unsafe { GdipDeleteFont(self.0) };
    }
}

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}