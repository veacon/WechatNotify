//! 热写微信 Qt 无障碍开关（QAccessible active 字节）
//!
//! 微信 4.x 的界面由内置 Qt 自绘。Qt 在每次无障碍查询前会看一个 active 字节：
//! 为 0 时 UIA 只能拿到窗口外壳（根节点 Qt51514QWindowIcon、无子节点），为 1 时
//! 才返回完整 mmui:: 控件树。这里只做「读 1 个字节、写 1 个字节」，
//! 不注入代码、不挂 DLL、不改文件；退出时按记录恢复原值。
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE,
};

/// 社区实测的版本兜底表
fn rva_by_version(ver: &str) -> Option<u32> {
    let v: u32 = match ver {
        "4.1.11.22" => 0x0A1E7DB8,
        "4.1.13.65" => 0x0AE2B0C8,
        "4.1.15.13" => 0x0B135C38,
        "4.1.15.53" => 0x0B3959D8,
        "4.2.1.52" => 0x0BB63EC8,
        _ => return None,
    };
    Some(v)
}

#[repr(C)]
struct MODULEENTRY32W {
    dw_size: u32,
    th32_module_id: u32,
    th32_process_id: u32,
    glblcnt_usage: u32,
    proccnt_usage: u32,
    mod_base_addr: *mut u8,
    mod_base_size: u32,
    h_module: *mut c_void,
    sz_module: [u16; 256],
    sz_exe_path: [u16; 260],
}

#[link(name = "kernel32")]
extern "system" {
    fn Module32FirstW(snap: HANDLE, entry: *mut MODULEENTRY32W) -> i32;
    fn Module32NextW(snap: HANDLE, entry: *mut MODULEENTRY32W) -> i32;
}

static LAST_TRY: Mutex<Option<Instant>> = Mutex::new(None);
static ORIGINAL: Mutex<Option<(u32, u32, u8)>> = Mutex::new(None); // (pid, rva, 原值)

fn cache_path() -> PathBuf {
    crate::config::data_dir().join("gate_cache.json")
}

struct Dll {
    pid: u32,
    path: String,
    base: usize,
}

fn find_weixin_pids() -> Vec<u32> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut e = PROCESSENTRY32W::default();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                let name = String::from_utf16_lossy(
                    &e.szExeFile[..e.szExeFile.iter().position(|c| *c == 0).unwrap_or(0)],
                )
                .to_lowercase();
                if name.starts_with("weixin") || name.starts_with("wechat") {
                    out.push(e.th32ProcessID);
                }
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn modules_of(pid: u32) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid)
        else {
            return out;
        };
        let mut e = MODULEENTRY32W {
            dw_size: size_of::<MODULEENTRY32W>() as u32,
            th32_module_id: 0,
            th32_process_id: 0,
            glblcnt_usage: 0,
            proccnt_usage: 0,
            mod_base_addr: std::ptr::null_mut(),
            mod_base_size: 0,
            h_module: std::ptr::null_mut(),
            sz_module: [0; 256],
            sz_exe_path: [0; 260],
        };
        if Module32FirstW(snap, &mut e) != 0 {
            loop {
                let name = String::from_utf16_lossy(
                    &e.sz_module[..e.sz_module.iter().position(|c| *c == 0).unwrap_or(0)],
                );
                let path = String::from_utf16_lossy(
                    &e.sz_exe_path[..e.sz_exe_path.iter().position(|c| *c == 0).unwrap_or(0)],
                );
                out.push((format!("{}|{}", name, path), e.mod_base_addr as usize));
                if Module32NextW(snap, &mut e) == 0 {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn target() -> Option<Dll> {
    for pid in find_weixin_pids() {
        for (key, base) in modules_of(pid) {
            let (name, path) = key.split_once('|')?;
            if name.eq_ignore_ascii_case("Weixin.dll") || name.eq_ignore_ascii_case("WeChatWin.dll")
            {
                return Some(Dll {
                    pid,
                    path: path.to_string(),
                    base,
                });
            }
        }
    }
    None
}

fn identity(dll: &Dll) -> String {
    let ver = PathBuf::from(&dll.path)
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let (size, mtime) = std::fs::metadata(&dll.path)
        .map(|m| {
            let t = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (m.len(), t)
        })
        .unwrap_or((0, 0));
    format!("{}|{}|{}", ver, size, mtime)
}

fn cached_rva(ident: &str) -> Option<u32> {
    let raw = std::fs::read_to_string(cache_path()).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    v.get(ident)?.get("verified")?.as_u64().map(|n| n as u32)
}

fn save_verified(ident: &str, rva: u32) {
    let mut v: serde_json::Value = std::fs::read_to_string(cache_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    if let Some(o) = v.as_object_mut() {
        let mut ent = o
            .get(ident)
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        ent["verified"] = serde_json::json!(rva);
        o.insert(ident.to_string(), ent);
    }
    if let Ok(s) = serde_json::to_string_pretty(&v) {
        let _ = std::fs::write(cache_path(), s);
    }
}

fn read_byte(h: HANDLE, addr: usize) -> Option<u8> {
    let mut buf = [0u8; 1];
    let mut got = 0usize;
    unsafe {
        ReadProcessMemory(h, addr as *const c_void, buf.as_mut_ptr() as *mut c_void, 1, Some(&mut got))
            .ok()?;
    }
    (got == 1).then_some(buf[0])
}

fn write_byte(h: HANDLE, addr: usize, value: u8) -> bool {
    let buf = [value];
    let mut done = 0usize;
    unsafe {
        WriteProcessMemory(h, addr as *const c_void, buf.as_ptr() as *const c_void, 1, Some(&mut done))
            .is_ok()
            && done == 1
    }
}

/// 把 gate 字节写成 1，让控件树物化。5 秒内不重复尝试。
pub fn activate(force: bool) -> bool {
    if !force {
        if let Ok(mut t) = LAST_TRY.lock() {
            if let Some(last) = *t {
                if last.elapsed() < Duration::from_secs(5) {
                    return false;
                }
            }
            *t = Some(Instant::now());
        }
    }
    let Some(dll) = target() else {
        return false;
    };
    let ident = identity(&dll);
    let mut candidates: Vec<u32> = Vec::new();
    if let Some(r) = cached_rva(&ident) {
        candidates.push(r);
    }
    let ver = PathBuf::from(&dll.path)
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if let Some(r) = rva_by_version(&ver) {
        candidates.push(r);
    }
    candidates.dedup();
    if candidates.is_empty() {
        return false;
    }
    let Ok(h) = (unsafe {
        OpenProcess(
            PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_VM_OPERATION,
            false,
            dll.pid,
        )
    }) else {
        return false;
    };
    let mut ok = false;
    for rva in candidates {
        let addr = dll.base + rva as usize;
        let Some(cur) = read_byte(h, addr) else { continue };
        if let Ok(mut o) = ORIGINAL.lock() {
            if o.is_none() {
                *o = Some((dll.pid, rva, cur));
            }
        }
        if cur == 1 {
            ok = true;
            break;
        }
        if write_byte(h, addr, 1) && read_byte(h, addr) == Some(1) {
            save_verified(&ident, rva);
            ok = true;
            break;
        }
    }
    let _ = unsafe { CloseHandle(h) };
    ok
}

/// 退出时恢复原值
pub fn restore() {
    let orig = ORIGINAL.lock().ok().and_then(|mut o| o.take());
    let Some((pid, rva, val)) = orig else { return };
    let Some(dll) = target() else { return };
    if dll.pid != pid {
        return;
    }
    let Ok(h) = (unsafe {
        OpenProcess(
            PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_VM_OPERATION,
            false,
            pid,
        )
    }) else {
        return;
    };
    let _ = write_byte(h, dll.base + rva as usize, val);
    let _ = unsafe { CloseHandle(h) };
}