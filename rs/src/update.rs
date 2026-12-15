//! 检测更新：用系统 WinINet 请求 GitHub 最新 Release，不引第三方 HTTP 库
#![allow(non_snake_case)]

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, MAX_PATH};
use windows::Win32::Networking::WinInet::{
    InternetOpenUrlW, InternetOpenW, InternetReadFile, INTERNET_FLAG_NO_CACHE_WRITE,
    INTERNET_FLAG_RELOAD, INTERNET_FLAG_SECURE, INTERNET_OPEN_TYPE_PRECONFIG,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, MB_ICONINFORMATION, MB_OK, MB_YESNO, SW_SHOWNORMAL,
};

use crate::config::log;
use crate::winutil;

const API: &str = "https://api.github.com/repos/veacon/WechatNotify/releases/latest";
const RELEASES: &str = "https://github.com/veacon/WechatNotify/releases/latest";
/// 直连失败时依次尝试的加速前缀
const FALLBACK_PROXIES: [&str; 4] = [
    "",
    "https://ghfast.top/",
    "https://gh-proxy.com/",
    "https://ghproxy.net/",
];

fn wide(s: &str) -> Vec<u16> {
    winutil::to_wide(s)
}

unsafe fn http_get(url: &str) -> Option<String> {
    let agent = InternetOpenW(
        PCWSTR(wide("WechatNotify").as_ptr()),
        INTERNET_OPEN_TYPE_PRECONFIG.0,
        PCWSTR::null(),
        PCWSTR::null(),
        0,
    );
    if agent.is_null() {
        return None;
    }
    let u = wide(url);
    let flags = INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_SECURE;
    let req = InternetOpenUrlW(
        agent as *const _,
        PCWSTR(u.as_ptr()),
        None,
        flags,
        0,
    );
    if req.is_null() {
        let _ = windows::Win32::Networking::WinInet::InternetCloseHandle(agent as *const _);
        return None;
    }
    let mut out: Vec<u8> = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let mut got = 0u32;
        let ok = InternetReadFile(
            req as *const _,
            buf.as_mut_ptr() as *mut _,
            buf.len() as u32,
            &mut got,
        );
        if ok.is_err() || got == 0 {
            break;
        }
        out.extend_from_slice(&buf[..got as usize]);
        if out.len() > 512 * 1024 {
            break;
        }
    }
    let _ = windows::Win32::Networking::WinInet::InternetCloseHandle(req as *const _);
    let _ = windows::Win32::Networking::WinInet::InternetCloseHandle(agent as *const _);
    String::from_utf8(out).ok()
}

/// 从 JSON 里抠出 "tag_name":"vX.Y.Z"
fn parse_tag(body: &str) -> Option<String> {
    let key = "\"tag_name\"";
    let i = body.find(key)?;
    let rest = &body[i + key.len()..];
    let colon = rest.find(':')?;
    let rest = &rest[colon + 1..];
    let start = rest.find('"')? + 1;
    let rest = &rest[start..];
    let end = rest.find('"')?;
    let tag = rest[..end].trim().to_string();
    (!tag.is_empty()).then_some(tag)
}

fn ver_tuple(v: &str) -> Vec<u32> {
    v.trim_start_matches(['v', 'V'])
        .split('.')
        .map(|p| p.parse::<u32>().unwrap_or(0))
        .collect()
}

fn newer(remote: &str, local: &str) -> bool {
    let a = ver_tuple(remote);
    let b = ver_tuple(local);
    for i in 0..a.len().max(b.len()) {
        let x = *a.get(i).unwrap_or(&0);
        let y = *b.get(i).unwrap_or(&0);
        if x != y {
            return x > y;
        }
    }
    false
}

/// 后台线程检测更新，结果用 MessageBox 提示
pub fn check(hwnd: HWND) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static BUSY: AtomicBool = AtomicBool::new(false);
    // 连点只跑一次，避免多个对话框叠在一起
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let owner_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let owner = windows::Win32::Foundation::HWND(owner_raw as *mut _);
        let local = crate::winutil::ver_str();
        let cfg = crate::config::Config::load();
        // 先按设置里的加速前缀试，再走直连与备用镜像
        let mut order: Vec<String> = Vec::new();
        if cfg.use_proxy() {
            order.push(cfg.proxy_prefix());
        }
        for p in FALLBACK_PROXIES {
            let s = p.to_string();
            if !order.contains(&s) {
                order.push(s);
            }
        }
        let mut tag: Option<String> = None;
        for p in &order {
            let url = format!("{}{}", p, API);
            if let Some(body) = unsafe { http_get(&url) } {
                if let Some(t) = parse_tag(&body) {
                    log(&format!(
                        "检测更新：命中前缀「{}」",
                        if p.is_empty() { "直连" } else { p }
                    ));
                    tag = Some(t);
                    break;
                }
            }
        }
        let Some(tag) = tag else {
            log("检测更新失败：直连与加速前缀均失败");
            unsafe {
                let t = wide("无法连接 GitHub（直连与加速前缀都失败），请检查网络后重试。");
                let c = wide("检测更新");
                MessageBoxW(owner, PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), MB_OK | MB_ICONINFORMATION);
            }
            BUSY.store(false, Ordering::SeqCst);
            return;
        };
        log(&format!("检测更新：本地 {} 远端 {}", local, tag));
        unsafe {
            if newer(&tag, local) {
                let t = wide(&format!(
                    "发现新版本 {}（当前 {}）。\n\n是否打开下载页面？",
                    tag, local
                ));
                let c = wide("发现新版本");
                let r = MessageBoxW(owner, PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), MB_YESNO | MB_ICONINFORMATION);
                if r == windows::Win32::UI::WindowsAndMessaging::IDYES {
                    let prefix = if cfg.use_proxy() { cfg.proxy_prefix() } else { String::new() };
                    let full = format!("{}{}", prefix, RELEASES);
                    let url = wide(&full);
                    let op = wide("open");
                    ShellExecuteW(None, PCWSTR(op.as_ptr()), PCWSTR(url.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
                }
            } else {
                let t = wide(&format!("已是最新版本 {}。", local));
                let c = wide("检测更新");
                MessageBoxW(owner, PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), MB_OK | MB_ICONINFORMATION);
            }
        }
        BUSY.store(false, Ordering::SeqCst);
        let _ = MAX_PATH;
    });
}
