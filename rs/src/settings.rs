//! 设置界面：GDI+ 全自绘，仿微信设置窗口（单页、无导航栏）
//! 白底 + 分组标题 + 分隔行 + 绿色开关，所有修改即时生效。

#![allow(non_snake_case)]

use std::sync::atomic::{AtomicI32, AtomicIsize, Ordering};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, DIB_USAGE, EndPaint,
    InvalidateRect, PAINTSTRUCT, StretchDIBits, UpdateWindow, HBRUSH, HDC, ROP_CODE,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::app;
use crate::config::{log, Config, APP_TITLE};
use crate::gdiplus::{self, Bitmap, Brush, Font, FontFamily, Path, Pen, RectF, StringFormat};
use crate::toast::{self, ToastStyle};
use crate::winutil;

static SETTINGS: AtomicIsize = AtomicIsize::new(0);
static PREVIEW: AtomicIsize = AtomicIsize::new(0);
static HOVER: AtomicI32 = AtomicI32::new(0);

const W: i32 = 580;
const H: i32 = 540;

const PX: f32 = 28.0; // 页面左右内边距
const LX: f32 = PX; // 左列左边界
const LW: f32 = 250.0; // 左列宽
const RX2: f32 = 302.0; // 右列左边界
const RW: f32 = W as f32 - PX - RX2; // 右列宽
const RIGHT: f32 = W as f32 - PX; // 右对齐基线

struct RowDef {
    key: &'static str,
    label: &'static str,
    step: i32,
    min: i32,
    max: i32,
    unit: &'static str,
    def: i32,
}

const ROWS: [RowDef; 7] = [
    RowDef { key: "toast_duration", label: "停留时间", step: 1, min: 1, max: 60, unit: " 秒", def: 5 },
    RowDef { key: "toast_width", label: "卡片宽度", step: 20, min: 240, max: 900, unit: " px", def: 320 },
    RowDef { key: "toast_height", label: "卡片高度", step: 4, min: 64, max: 260, unit: " px", def: 72 },
    RowDef { key: "toast_radius", label: "卡片圆角", step: 2, min: 0, max: 40, unit: " px", def: 16 },
    RowDef { key: "toast_avatar_radius", label: "头像圆角", step: 1, min: 0, max: 24, unit: " px", def: 7 },
    RowDef { key: "toast_max_stack", label: "最多条数", step: 1, min: 1, max: 12, unit: " 条", def: 4 },
    RowDef { key: "toast_gap", label: "条与条间距", step: 1, min: 0, max: 60, unit: " px", def: 11 },
];

const CORNERS: [(&str, &str); 4] = [
    ("top_left", "左上"),
    ("top_right", "右上"),
    ("bottom_left", "左下"),
    ("bottom_right", "右下"),
];

const ID_MINUS: i32 = 300;
const ID_PLUS: i32 = 340;
const ID_IGNORE_GROUP: i32 = 360;
const ID_IGNORE_MUTED: i32 = 361;
const ID_AUTOSTART: i32 = 362;
const ID_TEST1: i32 = 371;
const ID_TEST3: i32 = 372;
const ID_CHECK_UPDATE: i32 = 373;
const ID_USE_PROXY: i32 = 374;
const ID_CORNER: i32 = 380;
const ID_LINK: i32 = 390;

const PROJECT_URL: &str = "https://github.com/veacon/WechatNotify";

// ---- 配色（微信亮色）
const C_BG: u32 = 0xFFFFFFFF;
const C_TEXT: u32 = 0xFF1A1A1A;
const C_SUB: u32 = 0xFF9A9A9A;
const C_HAIR: u32 = 0xFFEDEDED;
const C_FILL: u32 = 0xFFF2F2F2;
const C_FILL_HI: u32 = 0xFFE8E8E8;
const C_GREEN: u32 = 0xFF07C160;
const C_GREEN_HI: u32 = 0xFF06AD56;
const C_GREEN_SOFT: u32 = 0xFFE8F8EE;
const C_SWITCH_OFF: u32 = 0xFFDDDDDD;
const C_ICON: u32 = 0xFF3A3A3A;

struct Fonts {
    title: Option<Font>,
    sec: Option<Font>,
    label: Option<Font>,
    value: Option<Font>,
    sub: Option<Font>,
    btn: Option<Font>,
    pill: Option<Font>,
    link: Option<Font>,
}

impl Fonts {
    fn new(fam: &FontFamily) -> Self {
        Self {
            title: gdiplus::make_font(fam, 16.0, true),
            sec: gdiplus::make_font(fam, 13.0, true),
            label: gdiplus::make_font(fam, 13.0, false),
            value: gdiplus::make_font(fam, 12.5, false),
            sub: gdiplus::make_font(fam, 11.5, false),
            btn: gdiplus::make_font(fam, 12.5, false),
            pill: gdiplus::make_font(fam, 12.0, false),
            link: gdiplus::make_font(fam, 12.5, false),
        }
    }
}

fn txt(g: &Bitmap, s: &str, f: &Option<Font>, r: RectF, align: i32, color: u32) {
    let (Some(f), Some(fmt), Some(br)) =
        (f.as_ref(), StringFormat::new(align, 1, 0), Brush::solid(color))
    else {
        return;
    };
    g.draw_text(s, f, r, &fmt, &br);
}

fn fill(g: &Bitmap, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
    if let (Some(p), Some(b)) = (Path::rounded_rect(x, y, w, h, r), Brush::solid(color)) {
        g.fill_path(&b, &p);
    }
}

fn stroke(g: &Bitmap, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32, width: f32) {
    if let (Some(p), Some(pen)) = (Path::rounded_rect(x, y, w, h, r), Pen::new(color, width)) {
        g.draw_path(&pen, &p);
    }
}

fn hair(g: &Bitmap, x1: f32, x2: f32, y: f32) {
    fill(g, x1, y, x2 - x1, 1.0, 0.0, C_HAIR);
}

// ---- 控件

/// 步进器：灰色圆角块，左 − 中值 右 +（符号为矢量，落在格心）
fn stepper(
    g: &Bitmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    hov_minus: bool,
    hov_plus: bool,
    f: &Fonts,
) {
    fill(g, x, y, w, h, 6.0, C_FILL);
    if hov_minus {
        fill(g, x, y, 26.0, h, 6.0, C_FILL_HI);
    }
    if hov_plus {
        fill(g, x + w - 26.0, y, 26.0, h, 6.0, C_FILL_HI);
    }
    fill(g, x + 26.0, y + 6.0, 1.0, h - 12.0, 0.0, 0xFFE3E3E3);
    fill(g, x + w - 27.0, y + 6.0, 1.0, h - 12.0, 0.0, 0xFFE3E3E3);

    let cy = y + h / 2.0;
    fill(g, x + 8.0, cy - 0.8, 10.0, 1.6, 0.8, C_ICON);
    let px = x + w - 13.0;
    fill(g, px - 5.0, cy - 0.8, 10.0, 1.6, 0.8, C_ICON);
    fill(g, px - 0.8, cy - 5.0, 1.6, 10.0, 0.8, C_ICON);

    txt(g, label, &f.value, RectF::new(x + 26.0, y, w - 52.0, h), 1, C_TEXT);
}
fn draw_switch(g: &Bitmap, x: f32, y: f32, on: bool) {
    let (w, h) = (38.0, 22.0);
    fill(g, x, y, w, h, h / 2.0, if on { C_GREEN } else { C_SWITCH_OFF });
    let kx = if on { x + w - 19.0 } else { x + 2.0 };
    fill(g, kx, y + 2.0, 18.0, 18.0, 9.0, 0xFFFFFFFF);
}

fn corner_pill(g: &Bitmap, x: f32, y: f32, w: f32, h: f32, label: &str, sel: bool, hov: bool, f: &Fonts) {
    if sel {
        fill(g, x, y, w, h, 6.0, C_GREEN_SOFT);
        stroke(g, x + 0.5, y + 0.5, w - 1.0, h - 1.0, 6.0, C_GREEN, 1.0);
        txt(g, label, &f.pill, RectF::new(x, y, w, h), 1, C_GREEN);
    } else {
        fill(g, x, y, w, h, 6.0, if hov { C_FILL_HI } else { C_FILL });
        txt(g, label, &f.pill, RectF::new(x, y, w, h), 1, C_ICON);
    }
}

fn button(g: &Bitmap, x: f32, y: f32, w: f32, h: f32, label: &str, primary: bool, hov: bool, f: &Fonts) {
    let (bg, fg) = if primary {
        (if hov { C_GREEN_HI } else { C_GREEN }, 0xFFFFFFFF)
    } else {
        (if hov { C_FILL_HI } else { C_FILL }, C_ICON)
    };
    fill(g, x, y, w, h, 6.0, bg);
    txt(g, label, &f.btn, RectF::new(x, y, w, h), 1, fg);
}

// ---- 布局与命中

const LEFT_TOP: f32 = 104.0; // 左列第一行 y
const LEFT_ROW: f32 = 40.0;
const RIGHT_TOP: f32 = 104.0;
const SW_ROW: f32 = 52.0; // 开关行高
const UPD_TOP: f32 = 304.0;
const UPD_ROW: f32 = 46.0;

fn stepper_rect(i: usize) -> RectF {
    RectF::new(LX + LW - 104.0, LEFT_TOP + LEFT_ROW * i as f32 + 7.0, 104.0, 26.0)
}

/// 弹出位置药丸改成两行两列，靠左列右边缘
const PILL_W: f32 = 50.0;
const PILL_H: f32 = 26.0;
const PILL_GAP: f32 = 6.0;
const PILL_Y1: f32 = 390.0;
const PILL_ROW: f32 = 32.0;

fn pill_rect(i: usize) -> RectF {
    let x0 = LX + LW - (2.0 * PILL_W + PILL_GAP);
    RectF::new(
        x0 + (PILL_W + PILL_GAP) * (i % 2) as f32,
        PILL_Y1 + PILL_ROW * (i / 2) as f32,
        PILL_W,
        PILL_H,
    )
}

fn layout_hits() -> Vec<(i32, RectF)> {
    let mut v: Vec<(i32, RectF)> = Vec::new();
    for i in 0..ROWS.len() {
        let r = stepper_rect(i);
        v.push((ID_MINUS + i as i32, RectF::new(r.x, r.y, 26.0, r.h)));
        v.push((ID_PLUS + i as i32, RectF::new(r.x + r.w - 26.0, r.y, 26.0, r.h)));
    }
    for i in 0..4 {
        v.push((ID_CORNER + i as i32, pill_rect(i)));
    }
    // 提醒：整行可点
    let ids = [ID_IGNORE_GROUP, ID_IGNORE_MUTED, ID_AUTOSTART];
    for (i, id) in ids.iter().enumerate() {
        v.push((*id, RectF::new(RX2, RIGHT_TOP + SW_ROW * i as f32, RW, SW_ROW)));
    }
    // 测试与更新：整行可点
    let ids2 = [ID_TEST1, ID_TEST3, ID_CHECK_UPDATE, ID_USE_PROXY];
    for (i, id) in ids2.iter().enumerate() {
        v.push((*id, RectF::new(RX2, UPD_TOP + UPD_ROW * i as f32, RW, UPD_ROW)));
    }
    v.push((ID_LINK, RectF::new(RIGHT - 170.0, 16.0, 170.0, 24.0)));
    v
}

fn hit_test(x: i32, y: i32) -> i32 {
    let (fx, fy) = (x as f32, y as f32);
    for (id, r) in layout_hits() {
        if fx >= r.x && fx <= r.x + r.w && fy >= r.y && fy <= r.y + r.h {
            return id;
        }
    }
    0
}

// ---- 绘制

fn paint(hwnd: HWND) {
    let Some(_gp) = gdiplus::GdiPlus::new() else { return };
    let mut rect = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rect);
    }
    let (w, h) = ((rect.right - rect.left).max(1) as u32, (rect.bottom - rect.top).max(1) as u32);
    let Some(mut bmp) = Bitmap::new_rgb(w, h) else { return };
    let cfg = Config::load();
    let hover = HOVER.load(Ordering::Relaxed);

    fill(&bmp, 0.0, 0.0, w as f32, h as f32, 0.0, C_BG);

    let Some(fam) = FontFamily::named("Microsoft YaHei UI") else { return };
    let f = Fonts::new(&fam);

    txt(&bmp, APP_TITLE, &f.title, RectF::new(LX, 14.0, 260.0, 28.0), 0, C_TEXT);
    let link_rect = RectF::new(RIGHT - 170.0, 16.0, 170.0, 24.0);
    let link_color = if hover == ID_LINK { C_GREEN_HI } else { C_GREEN };
    txt(&bmp, "veacon/WechatNotify", &f.link, link_rect, 2, link_color);
    if let (Some(lf), Some(fmt)) = (f.link.as_ref(), StringFormat::new(2, 1, 0)) {
        let m = bmp.measure_text("veacon/WechatNotify", lf, link_rect, &fmt);
        if m.w > 1.0 {
            fill(&bmp, RIGHT - m.w, 36.0, m.w, 1.0, 0.0, link_color);
        }
    }
    txt(
        &bmp,
        &format!("Github点个小星星，需要你的支持  ·  v{}", winutil::ver_str()),
        &f.sub,
        RectF::new(LX, 42.0, 460.0, 18.0),
        0,
        C_SUB,
    );
    hair(&bmp, LX, RIGHT, 72.0);

    // ---- 左列：外观
    txt(&bmp, "外观", &f.sec, RectF::new(LX, 78.0, 120.0, 22.0), 0, C_TEXT);
    for (i, r) in ROWS.iter().enumerate() {
        let top = LEFT_TOP + LEFT_ROW * i as f32;
        let v = cfg.i32_of(r.key, r.def);
        txt(&bmp, r.label, &f.label, RectF::new(LX, top, LW - 112.0, LEFT_ROW), 0, C_TEXT);
        let sr = stepper_rect(i);
        stepper(
            &bmp,
            sr.x,
            sr.y,
            sr.w,
            sr.h,
            &format!("{}{}", v, r.unit),
            hover == ID_MINUS + i as i32,
            hover == ID_PLUS + i as i32,
            &f,
        );
        hair(&bmp, LX, LX + LW, top + LEFT_ROW);
    }
    // 弹出位置：标签单独一行，药丸两行两列
    let top = LEFT_TOP + LEFT_ROW * ROWS.len() as f32;
    txt(&bmp, "弹出位置", &f.label, RectF::new(LX, top, 120.0, 28.0), 0, C_TEXT);
    let cur = cfg.corner();
    let sel = CORNERS.iter().position(|(k, _)| *k == cur).unwrap_or(1);
    for i in 0..4 {
        let pr = pill_rect(i);
        corner_pill(
            &bmp,
            pr.x,
            pr.y,
            pr.w,
            pr.h,
            CORNERS[i].1,
            i == sel,
            hover == ID_CORNER + i as i32,
            &f,
        );
    }

    // ---- 右列：提醒
    txt(&bmp, "提醒", &f.sec, RectF::new(RX2, 78.0, 120.0, 22.0), 0, C_TEXT);
    let rows: [(&str, &str, bool); 3] = [
        ("忽略群聊通知", "群聊消息不弹窗", cfg.ignore_groups()),
        ("忽略消息免打扰", "免打扰会话不弹窗", cfg.ignore_muted()),
        ("开机自动启动", "登录 Windows 后自动运行", winutil::is_autostart_enabled()),
    ];
    for (i, (label, sub, on)) in rows.iter().enumerate() {
        let top = RIGHT_TOP + SW_ROW * i as f32;
        txt(&bmp, label, &f.label, RectF::new(RX2, top + 8.0, 220.0, 20.0), 0, C_TEXT);
        txt(&bmp, sub, &f.sub, RectF::new(RX2, top + 28.0, 220.0, 18.0), 0, C_SUB);
        draw_switch(&bmp, RIGHT - 38.0, top + 15.0, *on);
        hair(&bmp, RX2, RIGHT, top + SW_ROW);
    }

    // ---- 右列：测试与更新
    txt(&bmp, "测试与更新", &f.sec, RectF::new(RX2, 280.0, 160.0, 20.0), 0, C_TEXT);
    let items: [(&str, &str); 4] = [
        ("测试消息（1 条）", "弹出一条示例卡片"),
        ("测试消息（3 条）", "查看多条消息的堆叠"),
        ("检测更新", "从 GitHub 获取最新版本"),
        ("加速下载", "国内网络走 ghfast.top 镜像"),
    ];
    for (i, (label, sub)) in items.iter().enumerate() {
        let top = UPD_TOP + UPD_ROW * i as f32;
        txt(&bmp, label, &f.label, RectF::new(RX2, top + 6.0, 200.0, 20.0), 0, C_TEXT);
        txt(&bmp, sub, &f.sub, RectF::new(RX2, top + 25.0, 220.0, 16.0), 0, C_SUB);
        match i {
            0 => button(&bmp, RIGHT - 76.0, top + 10.0, 76.0, 26.0, "发送", false, hover == ID_TEST1, &f),
            1 => button(&bmp, RIGHT - 76.0, top + 10.0, 76.0, 26.0, "发送", false, hover == ID_TEST3, &f),
            2 => button(&bmp, RIGHT - 76.0, top + 10.0, 76.0, 26.0, "检查", true, hover == ID_CHECK_UPDATE, &f),
            _ => draw_switch(&bmp, RIGHT - 38.0, top + 12.0, cfg.use_proxy()),
        }
        hair(&bmp, RX2, RIGHT, top + UPD_ROW);
    }

    txt(
        &bmp,
        "所有修改即时生效，无需保存",
        &f.sub,
        RectF::new(LX, 500.0, 400.0, 20.0),
        0,
        C_SUB,
    );

    for px in bmp.pixels.chunks_exact_mut(4) {
        px[3] = 255;
    }

    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc: HDC = BeginPaint(hwnd, &mut ps);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        StretchDIBits(
            hdc,
            0, 0, w as i32, h as i32,
            0, 0, w as i32, h as i32,
            Some(bmp.pixels.as_ptr() as *const std::ffi::c_void),
            &bmi,
            DIB_USAGE(0),
            ROP_CODE(0x00CC0020),
        );
        let _ = EndPaint(hwnd, &ps);
    }
}

// ---- 预览卡

unsafe fn ensure_preview() {
    let cur = PREVIEW.load(Ordering::Relaxed);
    if cur != 0 && IsWindow(HWND(cur as *mut _)).as_bool() {
        return;
    }
    let cfg = Config::load();
    let style = ToastStyle::from_cfg(&cfg);
    let card = crate::card::Card {
        contact: "veacon/WechatNotify".into(),
        message: "Github点个小星星，需要你的支持".into(),
        time: "预览".into(),
        unread: 1,
        avatar: None,
    };
    if let Some(st) = toast::create_toast(card, style, true) {
        st.show();
        PREVIEW.store(st.hwnd.0 as isize, Ordering::Relaxed);
    }
}

unsafe fn drop_preview() {
    let h = PREVIEW.swap(0, Ordering::Relaxed);
    if h != 0 {
        let hwnd = HWND(h as *mut _);
        if IsWindow(hwnd).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }
}

pub fn open() {
    unsafe {
        let cur = SETTINGS.load(Ordering::Relaxed);
        if cur != 0 {
            let hwnd = HWND(cur as *mut _);
            if IsWindow(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
                let _ = InvalidateRect(hwnd, None, false);
                ensure_preview();
                return;
            }
        }
        build();
    }
}

unsafe fn build() {
    let cls_name = winutil::to_wide("WeChatNotifySettings");
    let hinstance =
        windows::Win32::System::LibraryLoader::GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
    let wc = WNDCLASSW {
        style: WNDCLASS_STYLES(0),
        lpfnWndProc: Some(settings_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance.into(),
        hIcon: crate::icon::tray_icon().unwrap_or_default(),
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        hbrBackground: HBRUSH(6 as isize as *mut _), // COLOR_WINDOW+1
        lpszMenuName: PCWSTR::null(),
        lpszClassName: PCWSTR(cls_name.as_ptr()),
    };
    let _ = RegisterClassW(&wc);

    let scr = toast::work_area();
    let x = scr.left + ((scr.right - scr.left) - W) / 2;
    let y = scr.top + ((scr.bottom - scr.top) - H) / 2;
    let title = winutil::to_wide(APP_TITLE);
    let dw = W + 16;
    let dh = H + 39;
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(cls_name.as_ptr()),
        PCWSTR(title.as_ptr()),
        WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
        x, y, dw, dh,
        None, None, hinstance, None,
    )
    .unwrap_or_default();
    if hwnd.is_invalid() {
        log("设置窗口创建失败");
        return;
    }
    // WM_NCCREATE 自己返回了 1，标题不会自动落地，这里补一次
    let _ = SetWindowTextW(hwnd, PCWSTR(title.as_ptr()));
    SETTINGS.store(hwnd.0 as isize, Ordering::Relaxed);
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = UpdateWindow(hwnd);
    ensure_preview();
}

fn apply_bump(idx: usize, delta: i32) {
    if idx >= ROWS.len() { return; }
    let r = &ROWS[idx];
    let mut cfg = Config::load();
    let cur = cfg.i32_of(r.key, r.def);
    let v = (cur + delta * r.step).clamp(r.min, r.max);
    if v != cur {
        cfg.set_i32(r.key, v);
        app::restyle();
    }
}

unsafe fn dispatch(hwnd: HWND, id: i32) {
    if id == ID_LINK {
        if winutil::open_path(PROJECT_URL) {
            log("已在浏览器打开项目主页");
        }
        return;
    }
    if (ID_CORNER..ID_CORNER + 4).contains(&id) {
        let key = CORNERS[(id - ID_CORNER) as usize].0;
        let mut cfg = Config::load();
        cfg.set_str("toast_corner", key);
        app::restyle();
        log(&format!("弹出位置改为 {}", key));
        let _ = InvalidateRect(hwnd, None, false);
        return;
    }
    if (ID_MINUS..ID_MINUS + 20).contains(&id) {
        apply_bump((id - ID_MINUS) as usize, -1);
        let _ = InvalidateRect(hwnd, None, false);
        return;
    }
    if (ID_PLUS..ID_PLUS + 20).contains(&id) {
        apply_bump((id - ID_PLUS) as usize, 1);
        let _ = InvalidateRect(hwnd, None, false);
        return;
    }
    match id {
        ID_IGNORE_GROUP => {
            let mut cfg = Config::load();
            let v = cfg.ignore_groups();
            cfg.set_bool("ignore_groups", !v);
            app::reload_cfg();
        }
        ID_IGNORE_MUTED => {
            let mut cfg = Config::load();
            let v = cfg.ignore_muted();
            cfg.set_bool("ignore_muted", !v);
            app::reload_cfg();
        }
        ID_AUTOSTART => {
            let on = winutil::is_autostart_enabled();
            winutil::set_autostart(!on);
        }
        ID_USE_PROXY => {
            let mut cfg = Config::load();
            let v = cfg.use_proxy();
            cfg.set_bool("use_gh_proxy", !v);
            app::reload_cfg();
        }
        ID_TEST1 => app::test_messages(1),
        ID_TEST3 => app::test_messages(3),
        ID_CHECK_UPDATE => crate::update::check(hwnd),
        _ => return,
    }
    let _ = InvalidateRect(hwnd, None, false);
}

unsafe extern "system" fn settings_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCCREATE => LRESULT(1),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let id = hit_test(x, y);
            if id != HOVER.load(Ordering::Relaxed) {
                HOVER.store(id, Ordering::Relaxed);
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if HOVER.load(Ordering::Relaxed) != 0 {
                if let Ok(cur) = LoadCursorW(None, IDC_HAND) {
                    let _ = SetCursor(cur);
                }
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let id = hit_test(x, y);
            if id != 0 {
                dispatch(hwnd, id);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            drop_preview();
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            SETTINGS.store(0, Ordering::Relaxed);
            drop_preview();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// 让外部（托盘菜单）也能刷新面板
#[allow(dead_code)]
pub fn repaint() {
    let h = SETTINGS.load(Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let hwnd = HWND(h as *mut _);
            if IsWindow(hwnd).as_bool() {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    }
}










