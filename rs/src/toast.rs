//! 弹窗：一张卡一个分层窗口（WS_EX_LAYERED + UpdateLayeredWindow）
//! 计时统一由主循环 tick 驱动，窗口只负责绘制与交互
#![allow(non_snake_case)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBRUSH, HDC, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::card::{self, Card, CardStyle};
use crate::config::Config;
use crate::gdiplus::{Bitmap, FontFamily, GdiPlus};
use crate::winutil;

pub static GP: OnceLock<GdiPlus> = OnceLock::new();
pub static FAMILY: OnceLock<FontFamily> = OnceLock::new();

pub fn init_gdi() {
    let _ = GP.set(GdiPlus::new().expect("GDI+ 初始化失败"));
    let fam = FontFamily::named("Microsoft YaHei UI")
        .or_else(|| FontFamily::named("Microsoft YaHei"))
        .expect("找不到中文字体");
    let _ = FAMILY.set(fam);
}

pub fn family() -> &'static FontFamily {
    FAMILY.get().expect("字体未初始化")
}

pub const M: i32 = card::SHADOW;

#[derive(Clone, Copy)]
pub struct ToastStyle {
    pub width: i32,
    pub height: i32,
    pub radius: f32,
    pub avatar_radius: f32,
    pub duration: i32,
    pub theme: i32,
}

impl ToastStyle {
    pub fn from_cfg(cfg: &Config) -> Self {
        Self {
            width: cfg.width(),
            height: cfg.height(),
            radius: cfg.radius(),
            avatar_radius: cfg.avatar_radius(),
            duration: cfg.duration(),
            theme: 1, // 固定 macOS 风格
        }
    }
    pub fn win_w(&self) -> i32 { self.width + 2 * M }
    pub fn win_h(&self) -> i32 { self.height + 2 * M }
}

struct Anim {
    fx: f32,
    fy: f32,
    tx: f32,
    ty: f32,
    t0: Instant,
    dur: f32,
    fade_in: bool,
    close_after: bool,
}

pub struct ToastState {
    pub hwnd: HWND,
    pub card: Card,
    pub style: ToastStyle,
    pub hover: bool,
    pub closing: bool,
    pub expire_at: Option<Instant>,
    pub anim: Option<Anim>,
    pub preview: bool,
    pub drag_from: Option<POINT>,
    pub on_drag_end: Option<Box<dyn Fn(i32, i32)>>,
    pub x: i32,
    pub y: i32,
    pub alpha: u8,
    pub bitmap: Option<Bitmap>,
    /// 复用的分层窗口 DIB：每帧只改透明度/位置，不再重建 DC 与位图
    dc: isize,
    dib: isize,
    dib_bits: *mut std::ffi::c_void,
    dib_w: u32,
    dib_h: u32,
    dirty: bool,
}

impl Drop for ToastState {
    fn drop(&mut self) {
        unsafe {
            if self.dib != 0 {
                let _ = DeleteObject(HGDIOBJ(self.dib as *mut _));
            }
            if self.dc != 0 {
                let _ = DeleteDC(HDC(self.dc as *mut _));
            }
        }
    }
}

thread_local! {
    static ALL: RefCell<Vec<*mut ToastState>> = const { RefCell::new(Vec::new()) };
}

fn register_toast(state: *mut ToastState) {
    ALL.with(|a| a.borrow_mut().push(state));
}

fn unregister_toast(state: *mut ToastState) {
    ALL.with(|a| a.borrow_mut().retain(|p| *p != state));
}

pub fn each_toast<F: FnMut(&mut ToastState)>(mut f: F) {
    let ptrs: Vec<*mut ToastState> = ALL.with(|a| a.borrow().clone());
    for p in ptrs {
        if p.is_null() {
            continue;
        }
        unsafe { f(&mut *p) };
    }
}

pub fn state_of(hwnd: HWND) -> Option<&'static mut ToastState> {
    #[cfg(target_pointer_width = "64")]
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    #[cfg(target_pointer_width = "32")]
    let raw = unsafe { GetWindowLongW(hwnd, GWLP_USERDATA) } as isize;
    let p = raw as *mut ToastState;
    if p.is_null() { None } else { unsafe { Some(&mut *p) } }
}

pub fn work_area() -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as *mut std::ffi::c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    if r.right <= r.left || r.bottom <= r.top {
        r = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
    }
    r
}

unsafe extern "system" fn simple_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, m, w, l)
}

fn register_class() -> bool {
    static REG: OnceLock<bool> = OnceLock::new();
    *REG.get_or_init(|| {
        let cls = winutil::to_wide("WeChatNotifyToast");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: unsafe { GetModuleHandleW(PCWSTR::null()).unwrap_or_default().into() },
            hIcon: HICON::default(),
            hCursor: unsafe { LoadCursorW(None, IDC_HAND).unwrap_or_default() },
            hbrBackground: HBRUSH::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: PCWSTR(cls.as_ptr()),
        };
        let ok = unsafe { RegisterClassW(&wc) != 0 };
        if !ok {
            crate::config::log(&format!("RegisterClassW toast 失败 {:?}", std::io::Error::last_os_error()));
        }
        ok
    })
}

#[link(name = "user32")]
extern "system" {
    fn CreateWindowExW(
        ex: u32, class: *const u16, name: *const u16, style: u32,
        x: i32, y: i32, w: i32, h: i32,
        parent: isize, menu: isize, inst: isize, param: *const std::ffi::c_void,
    ) -> isize;
}

pub fn create_toast(card: Card, style: ToastStyle, preview: bool) -> Option<&'static mut ToastState> {
    register_class();
    let rect = work_area();
    let w = style.win_w();
    let h = style.win_h();
    let corner = crate::config::Config::load().corner();
    let x = if corner.ends_with("left") { rect.left + 4 } else { rect.right - w - 4 };
    let y = if corner.starts_with("top") { rect.top + 4 } else { rect.bottom - h - 4 };

    let st = Box::new(ToastState {
        hwnd: HWND::default(),
        card,
        style,
        hover: false,
        closing: false,
        expire_at: if preview { None } else { Some(Instant::now() + Duration::from_secs(style.duration.max(1) as u64)) },
        anim: None,
        preview,
        drag_from: None,
        on_drag_end: None,
        x,
        y,
        alpha: 255,
        bitmap: None,
        dc: 0,
        dib: 0,
        dib_bits: std::ptr::null_mut(),
        dib_w: 0,
        dib_h: 0,
        dirty: true,
    });
    let ptr = Box::into_raw(st);

    let cls = winutil::to_wide("WeChatNotifyToast");
    let title = winutil::to_wide(if preview { "WeChatToastPreview" } else { "WeChatToast" });
    let hinstance = unsafe { GetModuleHandleW(PCWSTR::null()).unwrap_or_default() };
    let raw = unsafe {
        CreateWindowExW(
            0x00080000 | 0x00000080 | 0x08000000 | 0x00000008, // LAYERED|TOOLWINDOW|NOACTIVATE|TOPMOST
            cls.as_ptr(),
            title.as_ptr(),
            0x80000000, // WS_POPUP
            x, y, w, h,
            0, 0, hinstance.0 as isize,
            ptr as *const std::ffi::c_void,
        )
    };
    if raw == 0 {
        crate::config::log(&format!("CreateWindowExW raw 失败 err={:?} 参数 x={} y={} w={} h={}",
            unsafe { windows::Win32::Foundation::GetLastError() }, x, y, w, h));
        unsafe { drop(Box::from_raw(ptr)) };
        return None;
    }
    let hwnd = HWND(raw as *mut std::ffi::c_void);
    unsafe {
        #[cfg(target_pointer_width = "64")]
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
        #[cfg(target_pointer_width = "32")]
        SetWindowLongW(hwnd, GWLP_USERDATA, ptr as i32);
        (*ptr).hwnd = hwnd;
    }
    register_toast(ptr);
    unsafe { &mut *ptr }.into()
}

impl ToastState {
    pub fn reset_expire(&mut self) {
        if self.preview || self.closing {
            return;
        }
        self.expire_at = Some(Instant::now() + Duration::from_secs(self.style.duration.max(1) as u64));
    }

    pub fn draw(&mut self) {
        let style = CardStyle {
            width: self.style.width,
            height: self.style.height,
            radius: self.style.radius,
            avatar_radius: self.style.avatar_radius,
            theme: self.style.theme,
        };
        if let Some(bmp) = card::render(family(), style, &self.card, self.hover) {
            self.bitmap = Some(bmp);
            self.dirty = true;
        }
        self.present();
    }

    /// 配置改动后按新尺寸重新排版并重绘
    pub fn relayout(&mut self) {
        self.hwnd_size();
        self.draw();
    }

    pub fn hwnd_size(&mut self) {
        unsafe {
            let _ = SetWindowPos(
                self.hwnd, HWND_TOPMOST, self.x, self.y,
                self.style.win_w(), self.style.win_h(),
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }

    pub fn apply_pos(&mut self) {
        // UpdateLayeredWindow 会同时搬动窗口，不必再单独 SetWindowPos（两处都做会让位置和内容不同步，看着像抖）
        self.present();
    }

    pub fn show(&mut self) {
        self.draw();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
    }

    pub fn slide_in(&mut self, from_dx: i32) {
        self.apply_pos();
        let (x, y) = (self.x, self.y);
        self.alpha = 0;
        self.anim = Some(Anim {
            fx: (x + from_dx) as f32,
            fy: y as f32,
            tx: x as f32,
            ty: y as f32,
            t0: Instant::now(),
            dur: 280.0,
            fade_in: true,
            close_after: false,
        });
        self.present();
    }

    pub fn move_to(&mut self, x: i32, y: i32, animate: bool) {
        // 目标位置没变就别重启动画，否则每帧重排会让卡片抖动/闪烁
        if self.x == x && self.y == y {
            if self.anim.is_none() {
                return;
            }
            if let Some(a) = &self.anim {
                if a.tx as i32 == x && a.ty as i32 == y && !a.close_after {
                    return;
                }
            }
        }
        self.x = x;
        self.y = y;
        if animate {
            let (cx, cy) = (current_x(self), current_y(self));
            self.anim = Some(Anim {
                fx: cx as f32,
                fy: cy as f32,
                tx: x as f32,
                ty: y as f32,
                t0: Instant::now(),
                dur: 220.0,
                fade_in: false,
                close_after: false,
            });
        } else {
            self.anim = None;
            // 取消动画时必须把透明度补满，否则淡入中途被打断会永久半透明（看起来一闪一闪）
            if !self.closing {
                self.alpha = 255;
            }
            self.apply_pos();
        }
    }

    pub fn dismiss(&mut self) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.expire_at = None;
        let (x, y) = (current_x(self), current_y(self));
        self.anim = Some(Anim {
            fx: x as f32,
            fy: y as f32,
            tx: (x + 60) as f32,
            ty: y as f32,
            t0: Instant::now(),
            dur: 220.0,
            fade_in: false,
            close_after: true,
        });
        // 立刻推一帧，避免第一帧要等到下一个 timer 才动
        self.present();
    }

    /// 主循环每帧调用：推进动画，返回是否请求销毁
    pub fn step(&mut self) -> bool {
        let Some(a) = &self.anim else { return false };
        let t = (a.t0.elapsed().as_secs_f32() * 1000.0 / a.dur).clamp(0.0, 1.0);
        let e = ease_out_cubic(t);
        let (nx, ny) = (
            (a.fx + (a.tx - a.fx) * e).round() as i32,
            (a.fy + (a.ty - a.fy) * e).round() as i32,
        );
        // 透明度也走缓动，线性淡入会有一下「突然冒出来」的顿感
        self.alpha = if a.fade_in {
            (e * 255.0) as u8
        } else if a.close_after {
            ((1.0 - e) * 255.0) as u8
        } else {
            255
        };
        let done = t >= 1.0;
        let close_after = a.close_after;
        self.x = nx;
        self.y = ny;
        self.present();
        if done {
            self.anim = None;
            if close_after {
                return true;
            }
        }
        false
    }

    fn present(&mut self) {
        let Some(bmp) = &self.bitmap else { return };
        unsafe {
            // 尺寸变了才重建 DIB，其余帧只复用
            if self.dib == 0 || self.dib_w != bmp.width || self.dib_h != bmp.height {
                if self.dib != 0 {
                    let _ = DeleteObject(HGDIOBJ(self.dib as *mut _));
                    self.dib = 0;
                }
                if self.dc != 0 {
                    let _ = DeleteDC(HDC(self.dc as *mut _));
                    self.dc = 0;
                }
                let screen = GetDC(None);
                let mem = CreateCompatibleDC(screen);
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: bmp.width as i32,
                        biHeight: -(bmp.height as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
                let hbmp = CreateDIBSection(mem, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                    .unwrap_or_default();
                ReleaseDC(None, screen);
                if hbmp.0.is_null() || bits.is_null() {
                    let _ = DeleteDC(mem);
                    return;
                }
                SelectObject(mem, HGDIOBJ(hbmp.0));
                self.dc = mem.0 as isize;
                self.dib = hbmp.0 as isize;
                self.dib_bits = bits;
                self.dib_w = bmp.width;
                self.dib_h = bmp.height;
                self.dirty = true;
            }
            if self.dirty {
                // GDI+ 在预乘位图上画出的就是预乘数据，可直接给 UpdateLayeredWindow
                std::ptr::copy_nonoverlapping(
                    bmp.pixels.as_ptr(),
                    self.dib_bits as *mut u8,
                    bmp.pixels.len(),
                );
                self.dirty = false;
            }
            let screen = GetDC(None);
            let mut pt_dst = POINT { x: self.x, y: self.y };
            let size = SIZE { cx: self.dib_w as i32, cy: self.dib_h as i32 };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: 0,
                BlendFlags: 0,
                SourceConstantAlpha: self.alpha,
                AlphaFormat: 1,
            };
            let _ = UpdateLayeredWindow(
                self.hwnd,
                screen,
                Some(&pt_dst),
                Some(&size),
                HDC(self.dc as *mut _),
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            ReleaseDC(None, screen);
        }
    }
}

fn current_x(st: &ToastState) -> i32 {
    if let Some(a) = &st.anim {
        let t = (a.t0.elapsed().as_secs_f32() * 1000.0 / a.dur).clamp(0.0, 1.0);
        return (a.fx + (a.tx - a.fx) * ease_out_cubic(t)).round() as i32;
    }
    st.x
}

fn current_y(st: &ToastState) -> i32 {
    if let Some(a) = &st.anim {
        let t = (a.t0.elapsed().as_secs_f32() * 1000.0 / a.dur).clamp(0.0, 1.0);
        return (a.fy + (a.ty - a.fy) * ease_out_cubic(t)).round() as i32;
    }
    st.y
}

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

pub fn destroy_toast(hwnd: HWND) {
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCCREATE => LRESULT(1),
        WM_MOUSEMOVE => {
            if let Some(st) = state_of(hwnd) {
                if st.preview {
                    if let Some(from) = st.drag_from {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        st.move_to(pt.x - from.x, pt.y - from.y, false);
                        return LRESULT(0);
                    }
                }
                if !st.hover {
                    st.hover = true;
                    st.expire_at = None;
                    st.draw();
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                }
            }
            LRESULT(0)
        }
        // 0x02A3 = WM_MOUSELEAVE。这里不能用 windows 常量名：
        // 该名字在本作用域解析不到常量时会被当成"变量绑定模式"，匹配一切消息，
        // 把后面的 WM_LBUTTONDOWN / WM_LBUTTONUP / WM_CLOSE 全变成死代码（点击无反应）。
        0x02A3 => {
            if let Some(st) = state_of(hwnd) {
                st.hover = false;
                st.reset_expire();
                st.draw();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if let Some(st) = state_of(hwnd) {
                if st.preview {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    st.drag_from = Some(POINT { x: pt.x - st.x, y: pt.y - st.y });
                    let _ = SetCapture(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if let Some(st) = state_of(hwnd) {
                if st.preview {
                    let _ = ReleaseCapture();
                    let was_drag = st.drag_from.is_some();
                    st.drag_from = None;
                    if was_drag {
                        if let Some(cb) = &st.on_drag_end {
                            cb(st.x, st.y);
                        }
                    }
                } else {
                    crate::config::log("卡片抬起：唤出微信");
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let lx = pt.x - st.x;
                    let ly = pt.y - st.y;
                    // 悬停时右上角的 × 只关闭，不打开微信
                    let on_close = st.hover && lx >= st.style.win_w() - M - 26 && ly <= M + 40;
                    if !on_close {
                        crate::app::open_wechat_async();
                    }
                    st.dismiss();
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            if let Some(st) = state_of(hwnd) {
                if !st.preview {
                    crate::app::toast_context_menu(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            #[cfg(target_pointer_width = "64")]
            let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
            #[cfg(target_pointer_width = "32")]
            let raw = unsafe { GetWindowLongW(hwnd, GWLP_USERDATA) } as isize;
            let p = raw as *mut ToastState;
            if !p.is_null() {
                unregister_toast(p);
                unsafe {
                    #[cfg(target_pointer_width = "64")]
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    #[cfg(target_pointer_width = "32")]
                    SetWindowLongW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(p));
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ---------------------------------------------------------------- 堆叠管理
pub struct Manager {
    pub cfg: Rc<RefCell<Config>>,
    pub pending: VecDeque<Card>,
    pub last: Option<Card>,
    pub paused_until: Option<Instant>,
}

impl Manager {
    pub fn new(cfg: Rc<RefCell<Config>>) -> Self {
        Self { cfg, pending: VecDeque::new(), last: None, paused_until: None }
    }

    pub fn paused(&self) -> bool {
        self.paused_until.map(|t| Instant::now() < t).unwrap_or(false)
    }

    fn limit(&self) -> usize {
        self.cfg.borrow().max_stack().max(1) as usize
    }

    fn active(&self) -> usize {
        let mut n = 0;
        each_toast(|t| {
            if !t.closing && !t.preview {
                n += 1;
            }
        });
        n
    }

    pub fn push(&mut self, card: Card) {
        self.last = Some(card.clone());
        if self.paused() {
            return;
        }
        if self.active() >= self.limit() {
            self.pending.push_back(card);
            let cap = self.limit() * 3;
            while self.pending.len() > cap {
                self.pending.pop_front();
            }
            return;
        }
        self.spawn(card);
    }

    fn spawn(&mut self, card: Card) {
        let style = ToastStyle::from_cfg(&self.cfg.borrow());
        let Some(st) = create_toast(card.clone(), style, false) else {
            crate::config::log(&format!("create_toast 失败 {}", card.contact));
            return;
        };
        crate::config::log(&format!("spawn {} @({},{})", card.contact, st.x, st.y));
        self.place(false);
        let (tx, ty) = (st.x, st.y);
        st.x = tx + 46;
        st.apply_pos();
        st.show();
        st.move_to(tx, ty, false);
        st.slide_in(46);
    }

    /// 贴在配置的角落，纵向堆叠（步进 = 卡片高度 + gap）
    pub fn place(&mut self, animate: bool) {
        let (corner, gap) = {
            let cfg = self.cfg.borrow();
            (cfg.corner(), cfg.gap())
        };
        let scr = work_area();
        let at_top = corner.starts_with("top");
        let at_left = corner.ends_with("left");

        let mut list: Vec<*mut ToastState> = Vec::new();
        let mut preview: Option<*mut ToastState> = None;
        let mut preview_h = 0;
        each_toast(|t| {
            if t.preview && !t.closing {
                // 设置界面打开时预览卡常驻，真实卡片往下让位，避免互相盖住
                preview = Some(t as *mut ToastState);
                preview_h = t.style.height + gap;
            }
            if !t.closing && !t.preview {
                list.push(t as *mut ToastState);
            }
        });

        // 预览卡跟着角落走
        if let Some(p) = preview {
            let st = unsafe { &mut *p };
            let (w, h) = (st.style.win_w(), st.style.win_h());
            let x = if at_left { scr.left + 4 } else { scr.right - w - 4 };
            let y = if at_top { scr.top + 4 } else { scr.bottom - h - 4 };
            st.move_to(x, y, animate);
        }

        if list.is_empty() {
            return;
        }

        let first_w = unsafe { (*list[0]).style.win_w() };
        let base_x = if at_left { scr.left + 4 } else { scr.right - first_w - 4 };

        let n = list.len() as i32;
        for (i, p) in list.iter().enumerate() {
            let st = unsafe { &mut **p };
            let i = i as i32;
            let (x, y) = if at_top {
                (base_x, scr.top + 4 + preview_h + i * (st.style.height + gap))
            } else {
                (
                    base_x,
                    scr.bottom - 4 - preview_h - st.style.win_h() - (n - 1 - i) * (st.style.height + gap),
                )
            };
            st.move_to(x, y, animate);
        }
    }

    /// 主循环每 33ms 调一次：推进动画、处理到期、补位
    pub fn tick(&mut self) {
        let now = Instant::now();
        let mut to_destroy: Vec<HWND> = Vec::new();
        each_toast(|st| {
            if st.step() {
                to_destroy.push(st.hwnd);
            }
            if let Some(exp) = st.expire_at {
                if now >= exp && !st.closing && !st.hover {
                    st.dismiss();
                }
            }
        });
        let had = !to_destroy.is_empty();
        for h in to_destroy {
            destroy_toast(h);
        }
        if had {
            self.place(true);
        }
        // 前面有空位就补上排队的消息
        while !self.pending.is_empty() && self.active() < self.limit() {
            if let Some(card) = self.pending.pop_front() {
                self.spawn(card);
            }
        }
        if !self.pending.is_empty() {
            // 队列里还有卡但暂时没位置：只排一次版，别每帧重排
            if !had {
                self.place(true);
            }
        }
    }
}


