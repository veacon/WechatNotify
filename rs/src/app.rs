//! 主程序：隐藏主窗口 + 托盘 + 定时 tick + 菜单
#![allow(non_snake_case)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(uperiod: u32) -> u32;
}
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::card::Card;
use crate::config::{log, timestamp, Config, APP_TITLE};
use crate::icon;
use crate::toast::{self, work_area, Manager, ToastStyle};
use crate::winutil;

pub const WM_TRAY: u32 = WM_APP + 10;
const TIMER_TICK: usize = 1;

const CMD_OPEN: usize = 100;
const CMD_SHOW: usize = 101;
const CMD_PAUSE: usize = 102;
const CMD_AUTOSTART: usize = 103;
const CMD_TEST: usize = 104;
const CMD_SETTINGS: usize = 105;
const CMD_EDIT_CFG: usize = 106;
const CMD_QUIT: usize = 107;
const CMD_TEST3: usize = 108;

pub struct App {
    pub cfg: Rc<RefCell<Config>>,
    pub manager: Manager,
    pub hwnd: HWND,
    pub tray_icon: HICON,
    pending_test: VecDeque<(Instant, Card)>,
    pub paused_until: Option<Instant>,
}

thread_local! {
    static APP: RefCell<Option<Box<App>>> = const { RefCell::new(None) };
}

pub fn with_app<F: FnOnce(&mut App)>(f: F) {
    APP.with(|a| {
        let mut b = a.borrow_mut();
        if let Some(app) = b.as_mut() {
            f(app);
        }
    });
}

fn register_main_class() -> bool {
    static REG: OnceLock<bool> = OnceLock::new();
    *REG.get_or_init(|| {
        let cls = winutil::to_wide("WeChatNotifyMain");
        let wc = WNDCLASSW {
            style: WNDCLASS_STYLES(0),
            lpfnWndProc: Some(main_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: unsafe { GetModuleHandleW(PCWSTR::null()).unwrap_or_default().into() },
            hIcon: HICON::default(),
            hCursor: HCURSOR::default(),
            hbrBackground: HBRUSH::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: PCWSTR(cls.as_ptr()),
        };
        unsafe { RegisterClassW(&wc) != 0 }
    })
}

use windows::Win32::System::LibraryLoader::GetModuleHandleW;

pub fn run(cfg: Rc<RefCell<Config>>, run_test: bool, open_settings: bool) -> i32 {
    register_main_class();
    let hinstance = unsafe { GetModuleHandleW(PCWSTR::null()).unwrap_or_default() };
    let cls = winutil::to_wide("WeChatNotifyMain");
    let title = winutil::to_wide(APP_TITLE);
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0), PCWSTR(cls.as_ptr()), PCWSTR(title.as_ptr()),
            WS_OVERLAPPED, 0, 0, 0, 0,
            HWND::default(), HMENU::default(), HINSTANCE::from(hinstance), None,
        )
    };
    let Ok(hwnd) = hwnd else {
        log("创建主窗口失败");
        return 1;
    };

    let tray = icon::tray_icon();
    let manager = Manager::new(cfg.clone());
    APP.with(|a| {
        *a.borrow_mut() = Some(Box::new(App {
            cfg: cfg.clone(),
            manager,
            hwnd,
            tray_icon: tray.as_ref().map(|h| *h).unwrap_or_default(),
            pending_test: VecDeque::new(),
            paused_until: None,
        }));
    });

    add_tray(hwnd, tray.as_ref().map(|h| *h).unwrap_or_default());
    unsafe {
        // 1ms 定时器精度：否则系统按 15.6ms 对齐，动画帧间隔会在 16/31ms 之间跳
    let _ = timeBeginPeriod(1);
    SetTimer(hwnd, TIMER_TICK, 8, None);
    }
    log("微信通知已启动");

    if run_test {
        test_messages(3);
    }
    if open_settings {
        crate::settings::open();
    }

    // 启动监听线程
    crate::watcher::start();

    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    0
}

fn add_tray(hwnd: HWND, icon: HICON) {
    let mut nid = NOTIFYICONDATAW::default();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = icon;
    let tip: Vec<u16> = APP_TITLE.encode_utf16().collect();
    for (i, c) in tip.iter().take(127).enumerate() {
        nid.szTip[i] = *c;
    }
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

fn remove_tray(hwnd: HWND) {
    let mut nid = NOTIFYICONDATAW::default();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

fn update_tray_tip(hwnd: HWND, text: &str) {
    let mut nid = NOTIFYICONDATAW::default();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_TIP;
    for (i, c) in text.encode_utf16().take(127).enumerate() {
        nid.szTip[i] = c;
    }
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

pub fn open_wechat_async() {
    std::thread::spawn(|| {
        winutil::activate_wechat();
        log("已唤出微信界面");
    });
}

pub fn toast_context_menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let a = winutil::to_wide("打开微信");
        let b = winutil::to_wide("暂停通知 30 分钟");
        let c = winutil::to_wide("设置…");
        let d = winutil::to_wide("退出");
        let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN, PCWSTR(a.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, CMD_PAUSE, PCWSTR(b.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_SETTINGS, PCWSTR(c.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT, PCWSTR(d.as_ptr()));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu, TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN,
            pt.x, pt.y, 0, hwnd, None,
        );
        let _ = DestroyMenu(menu);
        handle_cmd(cmd.0 as usize);
    }
}

fn show_tray_menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let items: Vec<(usize, &str)> = vec![
            (CMD_OPEN, "打开微信"),
            (CMD_SHOW, "重新显示最近提醒"),
        ];
        for (id, text) in &items {
            let w = winutil::to_wide(text);
            let _ = AppendMenuW(menu, MF_STRING, *id, PCWSTR(w.as_ptr()));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        let paused = with_paused();
        let pause_text = if paused { "恢复通知" } else { "暂停通知 30 分钟" };
        let w = winutil::to_wide(pause_text);
        let _ = AppendMenuW(menu, MF_STRING, CMD_PAUSE, PCWSTR(w.as_ptr()));

        let auto = winutil::is_autostart_enabled();
        let w = winutil::to_wide("开机自动启动");
        let flags = if auto { MF_STRING | MF_CHECKED } else { MF_STRING };
        let _ = AppendMenuW(menu, flags, CMD_AUTOSTART, PCWSTR(w.as_ptr()));

        let w = winutil::to_wide("测试提醒");
        let _ = AppendMenuW(menu, MF_STRING, CMD_TEST, PCWSTR(w.as_ptr()));
        let w = winutil::to_wide("测试 3 条");
        let _ = AppendMenuW(menu, MF_STRING, CMD_TEST3, PCWSTR(w.as_ptr()));
        let w = winutil::to_wide("设置…");
        let _ = AppendMenuW(menu, MF_STRING, CMD_SETTINGS, PCWSTR(w.as_ptr()));
        let w = winutil::to_wide("编辑配置文件");
        let _ = AppendMenuW(menu, MF_STRING, CMD_EDIT_CFG, PCWSTR(w.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let w = winutil::to_wide("退出");
        let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT, PCWSTR(w.as_ptr()));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        // 托盘菜单必须让窗口先到前台，否则点菜单外部关不掉
        let cmd = TrackPopupMenu(
            menu, TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN,
            pt.x, pt.y, 0, hwnd, None,
        );
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        handle_cmd(cmd.0 as usize);
    }
}

fn with_paused() -> bool {
    let mut paused = false;
    with_app(|app| {
        paused = app.paused_until.map(|t| Instant::now() < t).unwrap_or(false);
    });
    paused
}

pub fn handle_cmd(cmd: usize) {
    match cmd {
        CMD_OPEN => {
            open_wechat_async();
        }
        CMD_SHOW => {
            with_app(|app| {
                if let Some(card) = app.manager.last.clone() {
                    app.manager.push(card);
                } else {
                    open_wechat_async();
                }
            });
        }
        CMD_PAUSE => {
            with_app(|app| {
                let now = Instant::now();
                let paused = app.paused_until.map(|t| now < t).unwrap_or(false);
                if paused {
                    app.paused_until = None;
                    app.manager.paused_until = None;
                    crate::watcher::set_paused(None);
                    log("已恢复通知");
                } else {
                    let until = now + Duration::from_secs(1800);
                    app.paused_until = Some(until);
                    app.manager.paused_until = Some(until);
                    crate::watcher::set_paused(Some(1800));
                    log("已暂停通知 30 分钟");
                }
            });
        }
        CMD_AUTOSTART => {
            let auto = winutil::is_autostart_enabled();
            winutil::set_autostart(!auto);
            with_app(|app| {
                app.cfg.borrow_mut().set_bool("autostart", !auto);
            });
        }
        CMD_TEST => test_messages(1),
        CMD_TEST3 => test_messages(3),
        CMD_SETTINGS => crate::settings::open(),
        CMD_EDIT_CFG => {
            let p = crate::config::data_dir().join("config.json");
            winutil::open_path(&p.display().to_string());
        }
        CMD_QUIT => {
            with_app(|app| {
                remove_tray(app.hwnd);
            });
            crate::wake::restore();
            unsafe {
                PostQuitMessage(0);
            }
        }
        _ => {}
    }
}

pub fn test_messages(count: usize) {
    let pool: Vec<(&str, &str)> = vec![
        ("veacon/WechatNotify", "Github点个小星星，需要你的支持"),
        ("张三", "这是第 2 条测试消息"),
        ("李四", "这是第 3 条测试消息"),
        ("王五", "这是第 4 条测试消息"),
        ("赵六", "这是第 5 条测试消息"),
        ("孙七", "这是第 6 条测试消息"),
    ];
    with_app(|app| {
        let now = Instant::now();
        for i in 0..count.max(1) {
            let (c, m) = pool[i % pool.len()];
            let card = Card {
                contact: c.to_string(),
                message: m.to_string(),
                time: timestamp()[0..5].to_string(),
                unread: 1,
                avatar: None,
            };
            app.pending_test.push_back((now + Duration::from_millis(380 * i as u64), card));
        }
    });
}

fn tick() {
    with_app(|app| {
        let now = Instant::now();
        while let Some((at, card)) = app.pending_test.front().cloned() {
            if now >= at {
                app.pending_test.pop_front();
                app.manager.push(card);
            } else {
                break;
            }
        }
        for card in crate::watcher::poll_incoming() {
            app.manager.push(card);
        }
        app.manager.tick();
    });
}

unsafe extern "system" fn main_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam.0 == TIMER_TICK {
                tick();
                if let Some(app) = APP.with(|a| a.borrow().as_ref().map(|x| x.hwnd)) {
                    let _ = app;
                }
            }
            LRESULT(0)
        }
        WM_TRAY => {
            let event = lparam.0 as u32;
            match event {
                WM_LBUTTONUP => crate::settings::open(),
                WM_LBUTTONDBLCLK => open_wechat_async(),
                WM_RBUTTONUP => show_tray_menu(hwnd),
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as usize;
            handle_cmd(id);
            LRESULT(0)
        }
        WM_DESTROY => {
            remove_tray(hwnd);
            crate::wake::restore();
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// 判断屏幕是否纵向够放 n 张卡
pub fn fits(n: i32, h: i32, gap: i32) -> bool {
    let r = work_area();
    n * (h + gap) <= (r.bottom - r.top)
}
/// 设置改动后：所有在屏的卡片（含预览卡）按新尺寸/圆角/间距立刻重排
/// 设置里直接改磁盘配置后，把内存里的配置同步回来
pub fn reload_cfg() {
    with_app(|app| {
        *app.cfg.borrow_mut() = Config::load();
    });
}

pub fn restyle() {
    with_app(|app| {
        // 设置界面是直接改磁盘上的 config，这里必须先把它读回内存，
        // 否则内存里还是旧值，改完要重启才生效
        *app.cfg.borrow_mut() = Config::load();
        let style = ToastStyle::from_cfg(&app.cfg.borrow());
        toast::each_toast(|t| {
            t.style = style;
            t.relayout();
        });
        app.manager.place(true);
    });
}


