# -*- coding: utf-8 -*-
"""热写微信的 Qt 无障碍开关（QAccessible active 字节）

微信 4.x 的界面由内置 Qt 自绘。Qt 在每次无障碍查询前会看一个 active 字节：
为 0 时 UIA 只能拿到窗口外壳（根节点 Qt51514QWindowIcon、无子节点），为 1 时
才返回完整 mmui:: 控件树。这个字节取值由微信自己管理，常见失效场景是：
等待期间没人查过、或客户端跑久了把桥收起来。此时只需把它热写成 1，
控件树立刻物化，**不需要重启微信**。

实现只做两件事：读 1 个字节、写 1 个字节。不注入代码、不挂 DLL、不改文件。
退出时按记录恢复原值。

风险（务必知晓）：这是飞岛等同类工具使用的非官方手段，会临时改动微信进程内存，
可能导致客户端异常、微信升级后地址失效，极端情况下触发账号风控。可用配置项
wake_accessibility 关闭。
"""
import ctypes
import json
import os
import re
import struct
import time
from ctypes import wintypes
from pathlib import Path

from .config import data_dir

CACHE_PATH = data_dir() / "gate_cache.json"

QACCESSIBLE_CORE = b"qt.accessibility.core"
# test rcx; jz …; cmp byte [rip+disp32], 0; jz …
GATE_PATTERN = re.compile(
    rb"\x48\x85\xc9\x0f\x84....\x80\x3d(?P<disp>.{4})\x00\x0f\x84", re.DOTALL
)
# 扫描失败时的版本兜底（社区实测值，命中就免扫描）
RVA_BY_VERSION = {
    "4.1.11.22": 0x0A1E7DB8,
    "4.1.13.65": 0x0AE2B0C8,
    "4.1.15.13": 0x0B135C38,
    "4.1.15.53": 0x0B3959D8,
    "4.2.1.52": 0x0BB63EC8,
}

IMAGE_SCN_MEM_EXECUTE = 0x20000000
IMAGE_SCN_MEM_WRITE = 0x80000000
TH32CS_SNAPMODULE = 0x00000008
TH32CS_SNAPMODULE32 = 0x00000010
PROCESS_ACCESS = 0x0400 | 0x0010 | 0x0020 | 0x0008  # QUERY|VM_READ|VM_WRITE|VM_OP
INVALID_HANDLE = ctypes.c_void_p(-1).value

_original = None      # 记录原值，退出时恢复
_last_try = 0.0


class MODULEENTRY32W(ctypes.Structure):
    _fields_ = [
        ("dwSize", ctypes.c_ulong),
        ("th32ModuleID", ctypes.c_ulong),
        ("th32ProcessID", ctypes.c_ulong),
        ("GlblcntUsage", ctypes.c_ulong),
        ("ProccntUsage", ctypes.c_ulong),
        ("modBaseAddr", ctypes.POINTER(ctypes.c_ubyte)),
        ("modBaseSize", ctypes.c_ulong),
        ("hModule", ctypes.c_void_p),
        ("szModule", ctypes.c_wchar * 256),
        ("szExePath", ctypes.c_wchar * 260),
    ]


# ------------------------------------------------------------------ PE 扫描
def _pe_sections(data: bytes):
    try:
        pe = struct.unpack_from("<I", data, 0x3C)[0]
        if data[pe:pe + 4] != b"PE\0\0":
            return []
        coff = pe + 4
        count = struct.unpack_from("<H", data, coff + 2)[0]
        opt_size = struct.unpack_from("<H", data, coff + 16)[0]
        off = coff + 20 + opt_size
        out = []
        for i in range(count):
            o = off + i * 40
            vsize, rva, rsize, rptr = struct.unpack_from("<IIII", data, o + 8)
            out.append(
                {
                    "rva": rva, "vsize": vsize, "raw_size": rsize, "raw_ptr": rptr,
                    "chars": struct.unpack_from("<I", data, o + 36)[0],
                }
            )
        return out
    except Exception:
        return []


def _off2rva(secs, off):
    for s in secs:
        if s["raw_ptr"] <= off < s["raw_ptr"] + s["raw_size"]:
            return s["rva"] + off - s["raw_ptr"]
    return None


def _sec_of(secs, rva):
    for s in secs:
        if s["rva"] <= rva < s["rva"] + max(s["vsize"], s["raw_size"]):
            return s
    return None


def _xrefs(data, secs, target):
    hits = []
    for s in secs:
        if not (s["chars"] & IMAGE_SCN_MEM_EXECUTE):
            continue
        raw = data[s["raw_ptr"]:min(len(data), s["raw_ptr"] + s["raw_size"])]
        for i in range(len(raw) - 7):
            if raw[i] == 0x8D and (raw[i + 1] & 0xC7) == 0x05:
                if s["rva"] + i + 6 + struct.unpack_from("<i", raw, i + 2)[0] == target:
                    hits.append(s["rva"] + i)
            if 0x40 <= raw[i] <= 0x4F and raw[i + 1] == 0x8D and (raw[i + 2] & 0xC7) == 0x05:
                if s["rva"] + i + 7 + struct.unpack_from("<i", raw, i + 3)[0] == target:
                    hits.append(s["rva"] + i)
    return hits


def _scan(dll_path: str):
    """在 Weixin.dll 里按特征定位 gate 字节的 RVA（约 10~30 秒，结果落盘缓存）"""
    try:
        with open(dll_path, "rb") as f:
            data = f.read()
    except OSError:
        return []
    secs = _pe_sections(data)
    if not secs:
        return []
    core = data.find(QACCESSIBLE_CORE)
    core_rva = _off2rva(secs, core) if core >= 0 else None
    near = _xrefs(data, secs, core_rva) if core_rva is not None else []
    found = []
    for m in GATE_PATTERN.finditer(data):
        mrva = _off2rva(secs, m.start())
        drva = _off2rva(secs, m.start("disp"))
        if mrva is None or drva is None:
            continue
        sec = _sec_of(secs, mrva)
        if not sec or not (sec["chars"] & IMAGE_SCN_MEM_EXECUTE):
            continue
        target = (drva - 2) + 7 + struct.unpack("<i", m.group("disp"))[0]
        tgt = _sec_of(secs, target)
        if not tgt or not (tgt["chars"] & IMAGE_SCN_MEM_WRITE):
            continue
        dist = min((abs(mrva - x) for x in near), default=0x7FFFFFFF)
        found.append((dist, target))
    found.sort(key=lambda x: x[0])
    close = [r for d, r in found if d <= 0x20000]
    return list(dict.fromkeys(close or [r for _d, r in found]))


def _identity(dll_path: str) -> str:
    try:
        st = os.stat(dll_path)
        return "%s|%d|%d" % (os.path.basename(os.path.dirname(dll_path)), st.st_size,
                             int(st.st_mtime))
    except OSError:
        return dll_path


def _load_cache():
    try:
        return json.loads(CACHE_PATH.read_text(encoding="utf-8"))
    except Exception:
        return {}


def _save_cache(data):
    try:
        CACHE_PATH.parent.mkdir(parents=True, exist_ok=True)
        CACHE_PATH.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8")
    except Exception:
        pass


def candidates(dll_path: str):
    """优先用上次生效/缓存过的地址，其次扫描，最后版本表兜底"""
    ident = _identity(dll_path)
    cache = _load_cache()
    out = []
    ent = cache.get(ident) or {}
    if isinstance(ent.get("verified"), int):
        out.append(ent["verified"])
    if isinstance(ent.get("candidates"), list):
        out += [int(x) for x in ent["candidates"]]
    else:
        found = _scan(dll_path)
        cache[ident] = {"candidates": found}
        _save_cache(cache)
        out += found
    fallback = RVA_BY_VERSION.get(os.path.basename(os.path.dirname(dll_path)))
    if fallback:
        out.append(fallback)
    return list(dict.fromkeys(out))


# ------------------------------------------------------------------ 进程侧
def _iter_modules(pid):
    k32 = ctypes.windll.kernel32
    k32.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
    snap = k32.CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid)
    if ctypes.cast(snap, ctypes.c_void_p).value == INVALID_HANDLE:
        return
    try:
        e = MODULEENTRY32W()
        e.dwSize = ctypes.sizeof(e)
        ok = k32.Module32FirstW(snap, ctypes.byref(e))
        while ok:
            base = ctypes.cast(e.modBaseAddr, ctypes.c_void_p).value or 0
            yield base, e.szModule, e.szExePath
            ok = k32.Module32NextW(snap, ctypes.byref(e))
    finally:
        k32.CloseHandle(snap)


def _wechat_target():
    """返回 (pid, dll 路径, 模块基址)"""
    import psutil

    for p in psutil.process_iter(["pid", "name"]):
        name = (p.info.get("name") or "").lower()
        if not (name.startswith("weixin") or name.startswith("wechat")):
            continue
        pid = p.info["pid"]
        try:
            for base, mod, path in _iter_modules(pid):
                if mod.lower() in ("weixin.dll", "wechatwin.dll"):
                    return pid, path, base
        except Exception:
            continue
    return None, None, None


def _open(pid):
    k32 = ctypes.windll.kernel32
    k32.OpenProcess.restype = wintypes.HANDLE
    return k32.OpenProcess(PROCESS_ACCESS, False, pid)


def _read_byte(h, addr):
    k32 = ctypes.windll.kernel32
    buf = (ctypes.c_ubyte * 1)()
    got = ctypes.c_size_t(0)
    ok = k32.ReadProcessMemory(wintypes.HANDLE(h), ctypes.c_void_p(addr), buf, 1,
                               ctypes.byref(got))
    return int(buf[0]) if ok and got.value == 1 else None


def _write_byte(h, addr, value):
    k32 = ctypes.windll.kernel32
    buf = (ctypes.c_ubyte * 1)(value & 0xFF)
    done = ctypes.c_size_t(0)
    ok = k32.WriteProcessMemory(wintypes.HANDLE(h), ctypes.c_void_p(addr), buf, 1,
                                ctypes.byref(done))
    return bool(ok and done.value == 1)


# ------------------------------------------------------------------ 对外
def is_active() -> bool:
    """读当前字节（不改动）"""
    pid, dll, base = _wechat_target()
    if not pid:
        return False
    h = _open(pid)
    if not h:
        return False
    try:
        for rva in candidates(dll)[:1]:
            return _read_byte(h, base + rva) == 1
    finally:
        ctypes.windll.kernel32.CloseHandle(h)
    return False


def activate(force=False) -> bool:
    """把 gate 字节写成 1，让控件树物化。成功返回 True。"""
    global _original, _last_try
    now = time.time()
    if not force and now - _last_try < 5:
        return False
    _last_try = now

    pid, dll, base = _wechat_target()
    if not pid or not dll:
        return False
    h = _open(pid)
    if not h:
        return False
    ok = False
    try:
        for rva in candidates(dll)[:3]:
            addr = base + rva
            cur = _read_byte(h, addr)
            if cur is None:
                continue
            if _original is None:
                _original = (pid, rva, cur)
            if cur == 1:
                ok = True
                break
            if _write_byte(h, addr, 1) and _read_byte(h, addr) == 1:
                ok = True
                ident = _identity(dll)
                cache = _load_cache()
                cache.setdefault(ident, {})["verified"] = rva
                _save_cache(cache)
                break
    finally:
        ctypes.windll.kernel32.CloseHandle(h)
    return ok


def restore_value():
    """恢复为启动时读到的原值（找不到进程就算了）"""
    global _original
    if not _original:
        return False
    pid, rva, val = _original
    ok = False
    try:
        h = _open(pid)
        if h:
            try:
                _p, _d, base = _wechat_target()
                if base:
                    ok = _write_byte(h, base + rva, val)
            finally:
                ctypes.windll.kernel32.CloseHandle(h)
    except Exception:
        pass
    _original = None
    return ok
