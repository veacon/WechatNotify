//! 从微信窗口画面里抠出会话头像（PrintWindow + 自绘圆角），缓存成 PNG
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::UI::Accessibility::IUIAutomationElement;
#[link(name = "user32")]
extern "system" {
    fn PrintWindow(hwnd: HWND, hdc: windows::Win32::Graphics::Gdi::HDC, flags: u32) -> windows::Win32::Foundation::BOOL;
}

/// 抓窗口画面 → (宽, 高, BGRA 自上而下)
pub fn grab_window(hwnd: HWND) -> Option<(usize, usize, Vec<u8>)> {
    let (l, t, r, b) = crate::winutil::window_rect(hwnd);
    let w = r - l;
    let h = b - t;
    if w <= 0 || h <= 0 {
        return None;
    }
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return None;
        }
        let mem = CreateCompatibleDC(screen);
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // 负高度 = 自上而下
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let dib = match CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(d) => d,
            Err(_) => {
                let _ = DeleteDC(mem);
                ReleaseDC(None, screen);
                return None;
            }
        };
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(dib.0));
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            return None;
        }
        let old = SelectObject(mem, HGDIOBJ(dib.0));
        let _ = PrintWindow(hwnd, mem, 2); // PW_RENDERFULLCONTENT
        let buf = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
        SelectObject(mem, old);
        let _ = DeleteObject(HGDIOBJ(dib.0));
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        Some((w as usize, h as usize, buf))
    }
}

#[inline]
fn px(bits: &[u8], stride: usize, x: usize, y: usize) -> (u8, u8, u8) {
    let i = y * stride + x * 4;
    (bits[i + 2], bits[i + 1], bits[i])
}

fn diff(a: (u8, u8, u8), b: (u8, u8, u8)) -> i32 {
    (a.0 as i32 - b.0 as i32).abs()
        + (a.1 as i32 - b.1 as i32).abs()
        + (a.2 as i32 - b.2 as i32).abs()
}

/// 在行左侧窄条里定位头像方框，返回 (bx, by, size)
fn detect_square(
    bits: &[u8],
    stride: usize,
    x0: usize,
    y0: usize,
    sw: usize,
    sh: usize,
) -> Option<(usize, usize, usize)> {
    if sw < 8 || sh < 8 {
        return None;
    }
    // 背景色 = 出现最多的颜色（粗采样）
    let mut counts: std::collections::HashMap<(u8, u8, u8), u32> = std::collections::HashMap::new();
    let mut y = 0;
    while y < sh {
        let mut x = 0;
        while x < sw {
            *counts.entry(px(bits, stride, x0 + x, y0 + y)).or_insert(0) += 1;
            x += 3;
        }
        y += 3;
    }
    let bg = counts.iter().max_by_key(|(_, c)| **c).map(|(k, _)| *k)?;
    let is_fg = |c: (u8, u8, u8)| diff(c, bg) > 30;

    // 1) 最左非背景列
    let mut minx = None;
    for x in 0..sw {
        let mut hit = false;
        for y in 0..sh {
            if is_fg(px(bits, stride, x0 + x, y0 + y)) {
                hit = true;
                break;
            }
        }
        if hit {
            minx = Some(x);
            break;
        }
    }
    let minx = minx?;

    // 2) 往右 2px 取包含行中心的连续前景段
    let probe = (minx + 2).min(sw - 1);
    let mid = sh / 2;
    let mut ys: Vec<usize> = Vec::new();
    for y in 0..sh {
        if is_fg(px(bits, stride, x0 + probe, y0 + y)) {
            ys.push(y);
        }
    }
    let (mut a, mut b) = (0usize, 0usize);
    let mut size = 0usize;
    if !ys.is_empty() {
        if ys.binary_search(&mid).is_ok() {
            let mut lo = mid;
            let mut hi = mid;
            while lo > 0 && ys.binary_search(&(lo - 1)).is_ok() {
                lo -= 1;
            }
            while hi + 1 < sh && ys.binary_search(&(hi + 1)).is_ok() {
                hi += 1;
            }
            a = lo;
            b = hi;
            size = b - a + 1;
        } else {
            let mut runs: Vec<(usize, usize)> = Vec::new();
            let mut start = ys[0];
            let mut prev = ys[0];
            for &y in &ys[1..] {
                if y == prev + 1 {
                    prev = y;
                } else {
                    runs.push((start, prev));
                    start = y;
                    prev = y;
                }
            }
            runs.push((start, prev));
            let best = runs.iter().max_by_key(|(s, e)| e - s)?;
            a = best.0;
            b = best.1;
            size = b - a + 1;
        }
    }
    if size < 24 {
        return None;
    }
    let y0b = a.min(sh - size);
    let x1 = (minx + size).min(sw);
    Some((minx, y0b, x1 - minx))
}

fn resize_area(
    bits: &[u8],
    stride: usize,
    sx: usize,
    sy: usize,
    sw: usize,
    sh: usize,
    dst: usize,
) -> Vec<u8> {
    let mut out = vec![0u8; dst * dst * 4];
    for j in 0..dst {
        let y0 = sy + j * sh / dst;
        let y1 = (sy + (j + 1) * sh / dst).max(y0 + 1).min(sy + sh);
        for i in 0..dst {
            let x0 = sx + i * sw / dst;
            let x1 = (sx + (i + 1) * sw / dst).max(x0 + 1).min(sx + sw);
            let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let c = px(bits, stride, x, y);
                    r += c.0 as u32;
                    g += c.1 as u32;
                    b += c.2 as u32;
                    n += 1;
                }
            }
            if n == 0 {
                continue;
            }
            let o = (j * dst + i) * 4;
            out[o] = (b / n) as u8;
            out[o + 1] = (g / n) as u8;
            out[o + 2] = (r / n) as u8;
            out[o + 3] = 255;
        }
    }
    out
}

/// 圆角 alpha
fn round_alpha(bgra: &mut [u8], size: usize, radius: f32) {
    let r = radius.min(size as f32 / 2.0);
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let cx = fx.clamp(r, size as f32 - r);
            let cy = fy.clamp(r, size as f32 - r);
            let d = ((fx - cx) * (fx - cx) + (fy - cy) * (fy - cy)).sqrt();
            let a = if d <= r - 0.5 {
                1.0
            } else if d >= r + 0.5 {
                0.0
            } else {
                (r + 0.5 - d).clamp(0.0, 1.0)
            };
            let i = (y * size + x) * 4 + 3;
            bgra[i] = (bgra[i] as f32 * a) as u8;
        }
    }
}

pub fn avatar_path(contact: &str) -> std::path::PathBuf {
    let dir = crate::config::data_dir().join("avatars");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("{:08x}.png", crate::card::crc32(contact)))
}

/// 抠出某个会话行的头像，返回缓存 PNG 路径
pub fn grab(cell: &IUIAutomationElement, contact: &str) -> Option<String> {
    if contact.is_empty() {
        return None;
    }
    let path = avatar_path(contact);
    if path.exists() {
        return Some(path.display().to_string());
    }
    let rect = unsafe { cell.CurrentBoundingRectangle().ok()? };
    let row_h = (rect.bottom - rect.top) as usize;
    if row_h <= 20 {
        return None;
    }
    let hwnd = crate::winutil::find_wechat_hwnd();
    if hwnd.0.is_null() {
        return None;
    }
    let (wl, wt, _, wb) = crate::winutil::window_rect(hwnd);
    let visible_h = rect.bottom.min(wb) - rect.top.max(wt);
    if (visible_h as f32) < row_h as f32 * 0.85 {
        return None; // 行被窗口截断，避免抓到黑边
    }
    let (w, h, bits) = grab_window(hwnd)?;
    let stride = w * 4;
    let x0 = (rect.left - wl).max(0) as usize;
    let y0 = (rect.top - wt).max(0) as usize;
    if x0 >= w || y0 >= h {
        return None;
    }
    let sh = row_h.min(h - y0);
    let sw = 64usize.min(w - x0);
    let (bx, by, bs) = match detect_square(&bits, stride, x0, y0, sw, sh) {
        Some(v) => v,
        None => {
            // 兜底：微信 4.x 行高 73 → 头像 44、左边距 12、垂直居中
            let sc = row_h as f32 / 73.0;
            let s = ((44.0 * sc).round() as usize).max(20).min(sh);
            let bxx = ((12.0 * sc).round() as usize).min(sw.saturating_sub(s));
            let byy = (sh - s) / 2;
            (bxx, byy, s)
        }
    };
    if bs < 20 {
        return None;
    }
    let mut small = resize_area(&bits, stride, x0 + bx, y0 + by, bs, bs, 96);
    round_alpha(&mut small, 96, 12.0);
    if crate::gdiplus::save_bgra_png(&path.display().to_string(), 96, 96, &mut small) {
        Some(path.display().to_string())
    } else {
        None
    }
}