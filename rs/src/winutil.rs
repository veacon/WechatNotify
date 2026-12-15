//! Win32 杂项：找微信窗口、进程名、自启、单实例、唤回
#![allow(non_snake_case)]

use std::ffi::c_void;
use windows::core::{PCWSTR, HSTRING};
use windows::Win32::Foundation::{BOOL, CloseHandle, HANDLE, HWND, LPARAM, RECT};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_DWORD, REG_SZ,
};
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, SetForegroundWindow,
    ShowWindow, SwitchToThisWindow, SW_RESTORE, SW_SHOW,
};

/// 对外展示的版本号：去掉 semver 末尾的 .0，1.0.0 -> 1.0
pub fn ver_str() -> &'static str {
    let mut s = env!("CARGO_PKG_VERSION");
    while let Some(p) = s.strip_suffix(".0") {
        if !p.contains('.') {
            break;
        }
        s = p;
    }
    s
}

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub fn hwnd_is_window(h: HWND) -> bool {
    unsafe { IsWindow(h).as_bool() }
}

pub fn window_class(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    from_wide(&buf[..n.max(0) as usize])
}

pub fn window_text(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut buf) };
    from_wide(&buf[..n.max(0) as usize])
}

pub fn window_rect(h: HWND) -> (i32, i32, i32, i32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    (r.left, r.top, r.right, r.bottom)
}

pub fn is_iconic(h: HWND) -> bool {
    unsafe { IsIconic(h).as_bool() }
}

pub fn is_visible(h: HWND) -> bool {
    unsafe { IsWindowVisible(h).as_bool() }
}

pub fn process_name_of(h: HWND) -> String {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    if pid == 0 {
        return String::new();
    }
    unsafe {
        let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = [0u16; 512];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(proc, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut size);
        let _ = CloseHandle(proc);
        if ok.is_err() {
            return String::new();
        }
        let full = from_wide(&buf[..size as usize]);
        full.rsplit('\\').next().unwrap_or("").to_lowercase()
    }
}

const WX_CLASS_V4: &str = "Qt51514QWindowIcon";

#[derive(Clone, Copy)]
struct Cand {
    hwnd: HWND,
    offscreen: i32,
    hidden: i32,
    area: i32,
}

/// 找微信主窗口（标题恰好是「微信」，进程名 weixin/wechat）
pub fn find_wechat_hwnd() -> HWND {
    let mut cands: Vec<Cand> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut cands as *mut Vec<Cand> as isize));
    }
    cands.sort_by_key(|c| (c.offscreen, c.hidden, -c.area));
    cands.first().map(|c| c.hwnd).unwrap_or(HWND::default())
}

unsafe extern "system" fn enum_cb(h: HWND, lparam: LPARAM) -> BOOL {
    let cands = &mut *(lparam.0 as *mut Vec<Cand>);
    if window_class(h) != WX_CLASS_V4 {
        return BOOL(1);
    }
    if window_text(h) != "微信" {
        return BOOL(1);
    }
    let name = process_name_of(h);
    if !(name.starts_with("weixin") || name.starts_with("wechat")) {
        return BOOL(1);
    }
    let (l, t, r, b) = window_rect(h);
    let (w, hh) = (r - l, b - t);
    if w <= 1 || hh <= 1 {
        return BOOL(1);
    }
    cands.push(Cand {
        hwnd: h,
        offscreen: if l <= -9000 || t <= -9000 { 1 } else { 0 },
        hidden: if is_visible(h) { 0 } else { 1 },
        area: w * hh,
    });
    BOOL(1)
}

/// 微信进程是否在跑
pub fn wechat_running() -> bool {
    // 用找窗口 + 已知进程名双重判断：微信可能收进托盘（窗口还在），也可能刚启动
    if !find_wechat_hwnd().0.is_null() {
        return true;
    }
    let mut found = false;
    unsafe {
        let _ = EnumWindows(Some(probe_cb), LPARAM(&mut found as *mut bool as isize));
    }
    found
}

unsafe extern "system" fn probe_cb(h: HWND, lparam: LPARAM) -> BOOL {
    let found = &mut *(lparam.0 as *mut bool);
    let name = process_name_of(h);
    if name.starts_with("weixin") || name.starts_with("wechat") {
        *found = true;
        return BOOL(0);
    }
    BOOL(1)
}

/// 把微信唤到最前：先走 weixin:// 协议让已有实例自己还原，避免再开一个登录窗
pub fn activate_wechat() {
    let running = wechat_running();
    if !running {
        launch_wechat();
        return;
    }
    unsafe {
        let verb = to_wide("open");
        let target = to_wide("weixin://");
        ShellExecuteW(None, PCWSTR(verb.as_ptr()), PCWSTR(target.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOW);
    }
    std::thread::sleep(std::time::Duration::from_millis(500));

    let h = find_wechat_hwnd();
    if h.0.is_null() {
        return;
    }
    unsafe {
        if is_iconic(h) {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        SwitchToThisWindow(h, BOOL(1));
        if GetForegroundWindow() != h {
            let _ = SetForegroundWindow(h);
            let _ = BringWindowToTop(h);
        }
    }
}

fn launch_wechat() {
    for p in [
        r"C:\Program Files\Tencent\Weixin\Weixin.exe",
        r"C:\Program Files (x86)\Tencent\Weixin\Weixin.exe",
        r"C:\Program Files\Tencent\WeChat\WeChat.exe",
        r"C:\Program Files (x86)\Tencent\WeChat\WeChat.exe",
    ] {
        if std::path::Path::new(p).exists() {
            let verb = to_wide("open");
            let file = to_wide(p);
            unsafe {
                ShellExecuteW(None, PCWSTR(verb.as_ptr()), PCWSTR(file.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOW);
            }
            return;
        }
    }
}

// ---------------------------------------------------------------- 自启
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "WeChatIsland";

fn open_run_key(write: bool) -> Option<HKEY> {
    let path = to_wide(RUN_KEY);
    let mut key = HKEY::default();
    let access = if write { KEY_SET_VALUE } else { KEY_READ };
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()), 0, access, &mut key) };
    if rc.is_ok() { Some(key) } else { None }
}

pub fn set_autostart(enabled: bool) -> bool {
    let Some(key) = open_run_key(true) else { return false };
    let name = to_wide(RUN_VALUE);
    let ok = unsafe {
        if enabled {
            let exe = std::env::current_exe().unwrap_or_default();
            let cmd = format!("\"{}\"", exe.display());
            let data = cmd.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
            RegSetValueExW(key, PCWSTR(name.as_ptr()), 0, REG_SZ, Some(std::slice::from_raw_parts(
                data.as_ptr() as *const u8, data.len() * 2))).is_ok()
        } else {
            let _ = RegDeleteValueW(key, PCWSTR(name.as_ptr()));
            true
        }
    };
    unsafe { let _ = RegCloseKey(key); };
    ok
}

pub fn is_autostart_enabled() -> bool {
    let Some(key) = open_run_key(false) else { return false };
    let name = to_wide(RUN_VALUE);
    let mut ty = REG_SZ;
    let mut size = 0u32;
    let rc = unsafe { RegQueryValueExW(key, PCWSTR(name.as_ptr()), None, Some(&mut ty), None, Some(&mut size)) };
    unsafe { let _ = RegCloseKey(key); };
    rc.is_ok() && size > 0
}

// ---------------------------------------------------------------- 单实例
pub fn acquire_mutex() -> Option<HANDLE> {
    let name = to_wide("WeChatNotify.SingleInstance");
    unsafe {
        let h = CreateMutexW(None, true, PCWSTR(name.as_ptr())).ok()?;
        Some(h)
    }
}

pub fn already_running() -> bool {
    // ERROR_ALREADY_EXISTS = 183
    unsafe {
        let name = to_wide("WeChatNotify.SingleInstance");
        let h = CreateMutexW(None, true, PCWSTR(name.as_ptr()));
        match h {
            Ok(handle) => {
                let err = windows::Win32::Foundation::GetLastError();
                if err.0 == 183 {
                    let _ = CloseHandle(handle);
                    true
                } else {
                    // 保持句柄存活到进程结束（故意泄漏）
                    false
                }
            }
            Err(_) => false,
        }
    }
}

pub fn open_path(path: &str) -> bool {
    let verb = to_wide("open");
    let file = to_wide(path);
    let h = unsafe {
        ShellExecuteW(None, PCWSTR(verb.as_ptr()), PCWSTR(file.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOW)
    };
    h.0 as isize > 32
}

pub fn hstring(s: &str) -> HSTRING {
    HSTRING::from(s)
}

#[allow(dead_code)]
pub fn null_ptr() -> *mut c_void {
    std::ptr::null_mut()
}