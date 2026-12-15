//! 托盘图标：程序化绘制（灰底 + 红「1」），不依赖 ico 资源
#![allow(non_snake_case)]

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

use crate::gdiplus::*;

pub fn render_icon_png(size: u32, path: &str) -> bool {
    let Some(bmp) = render_bitmap(size) else { return false };
    bmp.save_png(path)
}

fn render_bitmap(size: u32) -> Option<Bitmap> {
    let s = size as f32;
    let bmp = Bitmap::new(size, size)?;

    // 灰底圆角方块
    let bg = Path::rounded_rect(0.0, 0.0, s, s, s * 0.22)?;
    let bg_brush = Brush::solid(argb(255, 142, 146, 152))?;
    bmp.fill_path(&bg_brush, &bg);

    // 中间红色圆形气泡
    let d = s * 0.60;
    let cx = (s - d) / 2.0;
    let cy = (s - d) / 2.0;
    let circle = Path::rounded_rect(cx, cy, d, d, d / 2.0)?;
    let red = Brush::solid(argb(255, 250, 81, 81))?;
    bmp.fill_path(&red, &circle);

    // 白色「1」
    let fam = FontFamily::named("Microsoft YaHei UI")
        .or_else(|| FontFamily::named("Arial"))?;
    let font = make_font(&fam, s * 0.42, true)?;
    let fmt = StringFormat::new(STRING_ALIGN_CENTER, STRING_LINE_ALIGN_CENTER, 0)?;
    let white = Brush::solid(argb(255, 255, 255, 255))?;
    bmp.draw_text("1", &font, RectF::new(cx, cy - s * 0.03, d, d), &fmt, &white);
    Some(bmp)
}

/// 把位图转成 HICON（托盘/窗口图标用）
pub fn bitmap_to_hicon(bmp: &Bitmap) -> Option<HICON> {
    let w = bmp.width as i32;
    let h = bmp.height as i32;
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(screen);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbmp = CreateDIBSection(mem, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok();
        let Some(hbmp) = hbmp else {
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            return None;
        };
        if !bits.is_null() {
            std::ptr::copy_nonoverlapping(bmp.pixels.as_ptr(), bits as *mut u8, bmp.pixels.len());
        }
        let _ = SelectObject(mem, HGDIOBJ(hbmp.0));
        let mask = CreateBitmap(w, h, 1, 1, None);
        let mut info = ICONINFO {
            fIcon: windows::Win32::Foundation::BOOL(1),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: hbmp,
        };
        let icon = CreateIconIndirect(&mut info).ok();
        let _ = DeleteObject(HGDIOBJ(mask.0));
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        icon
    }
}

pub fn tray_icon() -> Option<HICON> {
    let bmp = render_bitmap(32)?;
    bitmap_to_hicon(&bmp)
}

#[allow(dead_code)]
pub fn _hwnd_unused(h: HWND) -> bool {
    h.0.is_null()
}