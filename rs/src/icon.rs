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

    // 黑色圆角方形底
    let bg = Path::rounded_rect(0.0, 0.0, s, s, s * 0.225)?;
    let ink = Brush::solid(argb(255, 18, 18, 20))?;
    bmp.fill_path(&ink, &bg);

    // 中间白色通知卡片
    let cw = s * 0.62;
    let ch = s * 0.42;
    let cx = (s - cw) / 2.0;
    let cy = (s - ch) / 2.0;
    let card = Path::rounded_rect(cx, cy, cw, ch, s * 0.105)?;
    let white = Brush::solid(argb(255, 255, 255, 255))?;
    bmp.fill_path(&white, &card);

    // 卡片左侧头像方块（挖空成底色）
    let av = s * 0.135;
    let ax = cx + s * 0.055;
    let ay = cy + (ch - av) / 2.0;
    let avp = Path::rounded_rect(ax, ay, av, av, av * 0.30)?;
    bmp.fill_path(&ink, &avp);

    // 卡片右侧两行文字线（16px 太小，省略）
    if s >= 24.0 {
        let t = (s * 0.028).max(1.0);
        let lx = ax + av + s * 0.048;
        let l1 = cw * 0.42;
        let l2 = cw * 0.32;
        let y1 = cy + ch * 0.34 - t / 2.0;
        let y2 = cy + ch * 0.66 - t / 2.0;
        if let Some(p) = Path::rounded_rect(lx, y1, l1, t, t / 2.0) {
            bmp.fill_path(&ink, &p);
        }
        if let Some(p) = Path::rounded_rect(lx, y2, l2, t, t / 2.0) {
            bmp.fill_path(&ink, &p);
        }
    }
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