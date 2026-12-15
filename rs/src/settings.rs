//! 设置界面：原生控件 + 即时生效（−/+），打开时常驻一张预览卡可直接拖动定位
#![allow(non_snake_case)]

use std::sync::atomic::{AtomicIsize, Ordering};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, GetStockObject, SetBkMode, SetTextColor, HBRUSH, HFONT, HDC, TRANSPARENT,
    WHITE_BRUSH,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::Win32::UI::WindowsAndMessaging::HMENU;

use crate::app;
use crate::config::{log, Config, APP_TITLE};
use crate::toast::{self, ToastStyle};
use crate::winutil;

static SETTINGS: AtomicIsize = AtomicIsize::new(0);
static PREVIEW: AtomicIsize = AtomicIsize::new(0);

const W: i32 = 600;
const H: i32 = 506;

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
    RowDef { key: "toast_gap", label: "条与条间距", step: 1, min: 0, max: 60, unit: " px", def: 0 },
];

const ID_MINUS: i32 = 300;
const ID_VALUE: i32 = 320;
const ID_PLUS: i32 = 340;
const ID_IGNORE_GROUP: i32 = 360;
const ID_IGNORE_MUTED: i32 = 361;
const ID_AUTOSTART: i32 = 362;
const ID_RESET_POS: i32 = 370;
const ID_TEST1: i32 = 371;
const ID_TEST3: i32 = 372;
const ID_CHECK_UPDATE: i32 = 373;
const ID_USE_PROXY: i32 = 374;
const ID_DRAG_MODE: i32 = 375;
const ID_SECTION: i32 = 400;

/// 是否处于「拖动定位」模式（用设置窗口自己的鼠标捕获，不受其他程序遮挡影响）
static DRAGGING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

const BS_AUTOCHECKBOX: u32 = 0x0000_0003;
const SS_CENTER: u32 = 0x0000_0001;

fn font(px: i32, weight: i32) -> HFONT {
    let family = winutil::to_wide("Microsoft YaHei UI");
    unsafe {
        CreateFontW(
            -px, 0, 0, 0, weight, 0, 0, 0,
            0x86, // GB2312_CHARSET
            0, 0,
            5, // CLEARTYPE_QUALITY
            0,
            PCWSTR(family.as_ptr()),
        )
    }
}

unsafe fn make(parent: HWND, class: &str, text: &str, style: u32, id: i32, x: i32, y: i32, w: i32, h: i32, f: HFONT) -> HWND {
    let cls = winutil::to_wide(class);
    let txt = winutil::to_wide(text);
    let h = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(cls.as_ptr()),
        PCWSTR(txt.as_ptr()),
        WINDOW_STYLE(style),
        x, y, w, h,
        parent,
        HMENU(id as isize as *mut _),
        None,
        None,
    )
    .unwrap_or_default();
    if !h.is_invalid() {
        SendMessageW(h, WM_SETFONT, WPARAM(f.0 as usize), LPARAM(1));
    }
    h
}

unsafe fn set_text(hwnd: HWND, id: i32, text: &str) {
    if let Ok(h) = GetDlgItem(hwnd, id) {
        let t = winutil::to_wide(text);
        let _ = SetWindowTextW(h, PCWSTR(t.as_ptr()));
    }
}

unsafe fn refresh(hwnd: HWND) {
    let cfg = Config::load();
    for (i, r) in ROWS.iter().enumerate() {
        let v = cfg.i32_of(r.key, r.def);
        set_text(hwnd, ID_VALUE + i as i32, &format!("{}{}", v, r.unit));
    }
    let states = [
        (ID_IGNORE_GROUP, cfg.ignore_groups()),
        (ID_IGNORE_MUTED, cfg.ignore_muted()),
        (ID_AUTOSTART, winutil::is_autostart_enabled()),
        (ID_USE_PROXY, cfg.use_proxy()),
    ];
    for (id, on) in states {
        if let Ok(h) = GetDlgItem(hwnd, id) {
            let want = if on { 1u32 } else { 0u32 };
            SendMessageW(h, BM_SETCHECK, WPARAM(want as usize), LPARAM(0));
        }
    }
}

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
        st.on_drag_end = Some(Box::new(|x: i32, y: i32| {
            let mut c = Config::load();
            c.set_toast_pos(Some((x, y)));
            log(&format!("弹出位置改为 ({}, {})", x, y));
        }));
        if let Some((x, y)) = cfg.toast_pos() {
            st.x = x;
            st.y = y;
            st.apply_pos();
        }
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
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(cls_name.as_ptr()),
        PCWSTR(title.as_ptr()),
        WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
        x, y, W, H,
        None, None, hinstance, None,
    )
    .unwrap_or_default();
    if hwnd.is_invalid() {
        log("设置窗口创建失败");
        return;
    }
    SETTINGS.store(hwnd.0 as isize, Ordering::Relaxed);

    let f_title = font(26, 700);
    let f_sub = font(12, 400);
    let f_sec = font(12, 700);
    let f_text = font(14, 400);
    let f_plus = font(18, 400);
    let f_act = font(14, 400);

    // ---- 顶部标题区
    make(hwnd, "Static", "", WS_CHILD.0 | WS_VISIBLE.0, 0, 0, 0, 0, 0, f_sub);
    make(hwnd, "Static", "微信通知", WS_CHILD.0 | WS_VISIBLE.0, 0, 24, 12, 200, 40, f_title);
    make(hwnd, "Static", "veacon/WechatNotify", WS_CHILD.0 | WS_VISIBLE.0, 0, 26, 52, 200, 18, f_sub);
    make(hwnd, "Static", "Github点个小星星，需要你的支持", WS_CHILD.0 | WS_VISIBLE.0, 0, 310, 52, 266, 18, f_sub);
    make(hwnd, "Static", "", WS_CHILD.0 | WS_VISIBLE.0 | 0x0000_0012, 0, 24, 78, 552, 2, f_sub);

    // ---- 左列：外观（− 值 + 三件套）
    make(hwnd, "Static", "外观", WS_CHILD.0 | WS_VISIBLE.0, ID_SECTION, 24, 92, 120, 18, f_sec);
    for (i, r) in ROWS.iter().enumerate() {
        let y = 116 + i as i32 * 34;
        make(hwnd, "Static", r.label, WS_CHILD.0 | WS_VISIBLE.0, 0, 24, y + 3, 88, 22, f_text);
        make(hwnd, "Button", "−", WS_CHILD.0 | WS_VISIBLE.0, ID_MINUS + i as i32, 114, y, 28, 27, f_plus);
        make(hwnd, "Static", "", WS_CHILD.0 | WS_VISIBLE.0 | SS_CENTER, ID_VALUE + i as i32, 144, y + 3, 66, 22, f_text);
        make(hwnd, "Button", "+", WS_CHILD.0 | WS_VISIBLE.0, ID_PLUS + i as i32, 212, y, 28, 27, f_plus);
    }

    // ---- 右列：提醒行为
    make(hwnd, "Static", "提醒行为", WS_CHILD.0 | WS_VISIBLE.0, ID_SECTION + 1, 312, 92, 120, 18, f_sec);
    make(hwnd, "Button", "忽略群聊通知", WS_CHILD.0 | WS_VISIBLE.0 | BS_AUTOCHECKBOX, ID_IGNORE_GROUP, 314, 116, 256, 24, f_act);
    make(hwnd, "Button", "忽略消息免打扰", WS_CHILD.0 | WS_VISIBLE.0 | BS_AUTOCHECKBOX, ID_IGNORE_MUTED, 314, 146, 256, 24, f_act);
    make(hwnd, "Button", "开机自动启动", WS_CHILD.0 | WS_VISIBLE.0 | BS_AUTOCHECKBOX, ID_AUTOSTART, 314, 176, 256, 24, f_act);
    make(hwnd, "Button", "加速下载（ghfast.top）", WS_CHILD.0 | WS_VISIBLE.0 | BS_AUTOCHECKBOX, ID_USE_PROXY, 314, 206, 256, 24, f_act);

    // ---- 右列：弹出位置
    make(hwnd, "Static", "弹出位置", WS_CHILD.0 | WS_VISIBLE.0, ID_SECTION + 2, 312, 242, 120, 18, f_sec);
    make(hwnd, "Button", "拖动定位", WS_CHILD.0 | WS_VISIBLE.0, ID_DRAG_MODE, 312, 264, 124, 30, f_text);
    make(hwnd, "Button", "重置位置", WS_CHILD.0 | WS_VISIBLE.0, ID_RESET_POS, 444, 264, 124, 30, f_text);
    make(hwnd, "Static", "点「拖动定位」，移动鼠标即可摆放", WS_CHILD.0 | WS_VISIBLE.0, 0, 314, 298, 260, 18, f_sub);

    // ---- 右列：测试与更新
    make(hwnd, "Static", "测试与更新", WS_CHILD.0 | WS_VISIBLE.0, ID_SECTION + 3, 312, 326, 120, 18, f_sec);
    make(hwnd, "Button", "发送 1 条", WS_CHILD.0 | WS_VISIBLE.0, ID_TEST1, 312, 348, 124, 30, f_text);
    make(hwnd, "Button", "发送 3 条", WS_CHILD.0 | WS_VISIBLE.0, ID_TEST3, 444, 348, 124, 30, f_text);
    make(hwnd, "Button", "检测更新", WS_CHILD.0 | WS_VISIBLE.0, ID_CHECK_UPDATE, 312, 386, 256, 30, f_text);

    // ---- 底部
    make(hwnd, "Static", "", WS_CHILD.0 | WS_VISIBLE.0 | 0x0000_0012, 0, 24, 432, 552, 2, f_sub);
    make(hwnd, "Static", "所有修改即时生效，无需保存", WS_CHILD.0 | WS_VISIBLE.0 | SS_CENTER, 0, 24, 440, 552, 20, f_sub);

    refresh(hwnd);
    let _ = ShowWindow(hwnd, SW_SHOW);

    ensure_preview();
}

fn apply_bump(idx: usize, delta: i32) {
    let r = &ROWS[idx];
    let mut cfg = Config::load();
    let cur = cfg.i32_of(r.key, r.def);
    let v = (cur + delta * r.step).clamp(r.min, r.max);
    cfg.set_i32(r.key, v);
    app::restyle();
}

unsafe fn on_command(hwnd: HWND, id: i32) {
    if (ID_MINUS..ID_MINUS + 20).contains(&id) {
        apply_bump((id - ID_MINUS) as usize, -1);
        refresh(hwnd);
        return;
    }
    if (ID_PLUS..ID_PLUS + 20).contains(&id) {
        apply_bump((id - ID_PLUS) as usize, 1);
        refresh(hwnd);
        return;
    }
    match id {
        ID_IGNORE_GROUP => {
            let mut cfg = Config::load();
            let v = cfg.ignore_groups();
            cfg.set_bool("ignore_groups", !v);
            app::reload_cfg();
            refresh(hwnd);
        }
        ID_IGNORE_MUTED => {
            let mut cfg = Config::load();
            let v = cfg.ignore_muted();
            cfg.set_bool("ignore_muted", !v);
            app::reload_cfg();
            refresh(hwnd);
        }
        ID_AUTOSTART => {
            let on = winutil::is_autostart_enabled();
            winutil::set_autostart(!on);
            refresh(hwnd);
        }
        ID_RESET_POS => {
            let mut cfg = Config::load();
            cfg.set_toast_pos(None);
            let c = PREVIEW.load(Ordering::Relaxed);
            if c != 0 {
                let h = HWND(c as *mut _);
                if IsWindow(h).as_bool() {
                    let scr = toast::work_area();
                    let st = toast::state_of(h);
                    if let Some(st) = st {
                        let (x, y) = (scr.right - st.style.win_w() - 4, scr.top + 4);
                        st.move_to(x, y, true);
                    }
                }
            }
            app::restyle();
            log("弹出位置已重置为右上角");
        }
        ID_TEST1 => app::test_messages(1),
        ID_TEST3 => app::test_messages(3),
        ID_CHECK_UPDATE => crate::update::check(hwnd),
        ID_DRAG_MODE => {
            // 用自己的鼠标捕获来拖动预览卡：别的程序遮挡卡片也照样能拖
            ensure_preview();
            let c = PREVIEW.load(Ordering::Relaxed);
            if c == 0 {
                log("预览卡不可用，无法拖动定位");
                return;
            }
            DRAGGING.store(true, std::sync::atomic::Ordering::Relaxed);
            SetCapture(hwnd);
            log("进入拖动定位模式");
        }
        ID_USE_PROXY => {
            let mut cfg = Config::load();
            let v = cfg.use_proxy();
            cfg.set_bool("use_gh_proxy", !v);
            refresh(hwnd);
        }
        _ => {}
    }
}

unsafe extern "system" fn settings_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCCREATE => LRESULT(1),
        0x0138 => {
            // 静态文本：白底 + 透明背景；分组标题用次级灰
            let hdc = HDC(wparam.0 as *mut _);
            let _ = SetBkMode(hdc, TRANSPARENT);
            let ctl = HWND(lparam.0 as *mut _);
            let id = GetDlgCtrlID(ctl);
            if (ID_SECTION..ID_SECTION + 10).contains(&id) {
                let _ = SetTextColor(hdc, COLORREF(0x008C8C92));
            } else if (ID_VALUE..ID_VALUE + 20).contains(&id) {
                let _ = SetTextColor(hdc, COLORREF(0x00202020));
            }
            let brush = GetStockObject(WHITE_BRUSH);
            LRESULT(brush.0 as isize)
        }
        0x0135 => {
            // 按钮/复选框默认着色
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            on_command(hwnd, id);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if DRAGGING.load(std::sync::atomic::Ordering::Relaxed) {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let c = PREVIEW.load(Ordering::Relaxed);
                if c != 0 {
                    let ph = HWND(c as *mut _);
                    if let Some(st) = toast::state_of(ph) {
                        let scr = toast::work_area();
                        let nx = (pt.x - st.style.win_w() / 2)
                            .clamp(scr.left, (scr.right - st.style.win_w()).max(scr.left));
                        let ny = (pt.y - st.style.win_h() / 2)
                            .clamp(scr.top, (scr.bottom - st.style.win_h()).max(scr.top));
                        st.move_to(nx, ny, false);
                    }
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONUP => {
            if DRAGGING.load(std::sync::atomic::Ordering::Relaxed) {
                DRAGGING.store(false, std::sync::atomic::Ordering::Relaxed);
                let _ = ReleaseCapture();
                let c = PREVIEW.load(Ordering::Relaxed);
                if c != 0 {
                    let ph = HWND(c as *mut _);
                    if let Some(st) = toast::state_of(ph) {
                        let (x, y) = (st.x, st.y);
                        let mut cfg = Config::load();
                        cfg.set_toast_pos(Some((x, y)));
                        log(&format!("弹出位置设为 ({}, {})", x, y));
                    }
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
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