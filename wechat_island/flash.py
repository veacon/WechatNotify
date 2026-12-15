# -*- coding: utf-8 -*-
"""任务栏闪烁监听（HSHELL_FLASH）

微信收到消息、而窗口不在前台时，会把任务栏图标闪一下。这个事件由系统通过
RegisterShellHookWindow 广播，不依赖无障碍接口，所以**微信收进托盘时也能收到**。
代价是事件里没有会话名和内容，只能做「微信有新消息」这种无内容提醒。

本模块只监听，不触碰微信本身。
"""
import ctypes
from ctypes import wintypes

import psutil
from PySide6.QtCore import QThread, Signal

HSHELL_FLASH = 0x8006
WM_QUIT = 0x0012
HWND_MESSAGE = -3

WNDPROC = ctypes.WINFUNCTYPE(
    ctypes.c_ssize_t, wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM
)


class WNDCLASSW(ctypes.Structure):
    _fields_ = [
        ("style", wintypes.UINT),
        ("lpfnWndProc", WNDPROC),
        ("cbClsExtra", ctypes.c_int),
        ("cbWndExtra", ctypes.c_int),
        ("hInstance", wintypes.HINSTANCE),
        ("hIcon", wintypes.HICON),
        ("hCursor", wintypes.HANDLE),
        ("hbrBackground", wintypes.HBRUSH),
        ("lpszMenuName", wintypes.LPCWSTR),
        ("lpszClassName", wintypes.LPCWSTR),
    ]


def _is_wechat_window(hwnd) -> bool:
    try:
        pid = wintypes.DWORD()
        ctypes.windll.user32.GetWindowThreadProcessId(
            wintypes.HWND(hwnd), ctypes.byref(pid)
        )
        if not pid.value:
            return False
        name = (psutil.Process(pid.value).name() or "").lower()
        return name.startswith("weixin") or name.startswith("wechat")
    except Exception:
        return False


class FlashListener(QThread):
    """收到微信任务栏闪烁时发 flashed 信号（带窗口句柄）"""

    flashed = Signal(int)

    def __init__(self, parent=None):
        super().__init__(parent)
        self._running = True
        self._hwnd = 0
        self._tid = 0
        self._wndproc = None

    def stop(self):
        self._running = False
        try:
            if self._tid:
                ctypes.windll.user32.PostThreadMessageW(self._tid, WM_QUIT, 0, 0)
        except Exception:
            pass

    def run(self):
        user32 = ctypes.windll.user32
        kernel32 = ctypes.windll.kernel32
        user32.RegisterWindowMessageW.restype = wintypes.UINT
        kernel32.GetModuleHandleW.restype = wintypes.HMODULE
        kernel32.GetModuleHandleW.argtypes = [wintypes.LPCWSTR]
        user32.CreateWindowExW.restype = wintypes.HWND
        user32.CreateWindowExW.argtypes = [
            wintypes.DWORD, wintypes.LPCWSTR, wintypes.LPCWSTR, wintypes.DWORD,
            ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int,
            wintypes.HWND, wintypes.HMENU, wintypes.HINSTANCE, wintypes.LPVOID,
        ]
        user32.RegisterClassW.argtypes = [ctypes.POINTER(WNDCLASSW)]
        user32.RegisterShellHookWindow.argtypes = [wintypes.HWND]
        user32.GetMessageW.argtypes = [ctypes.POINTER(wintypes.MSG), wintypes.HWND,
                                       wintypes.UINT, wintypes.UINT]
        user32.DispatchMessageW.argtypes = [ctypes.POINTER(wintypes.MSG)]
        user32.DefWindowProcW.restype = ctypes.c_ssize_t
        user32.DefWindowProcW.argtypes = [
            wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM,
        ]

        self._tid = kernel32.GetCurrentThreadId()
        shell_msg = user32.RegisterWindowMessageW("SHELLHOOK")
        self._shell_msg = shell_msg

        def _proc(hwnd, msg, wparam, lparam):
            try:
                if msg == shell_msg and wparam == HSHELL_FLASH:
                    if _is_wechat_window(lparam):
                        self.flashed.emit(int(lparam))
                    return 0
            except Exception:
                pass
            return user32.DefWindowProcW(hwnd, msg, wparam, lparam)

        self._wndproc = WNDPROC(_proc)
        cls = "WXIFlashSink"
        wc = WNDCLASSW()
        wc.lpfnWndProc = self._wndproc
        wc.lpszClassName = cls
        wc.hInstance = kernel32.GetModuleHandleW(None)
        try:
            user32.RegisterClassW(ctypes.byref(wc))
            self._hwnd = user32.CreateWindowExW(
                0, cls, "WXIFlashSink", 0, 0, 0, 0, 0,
                ctypes.c_void_p(-3), None, wc.hInstance, None,   # HWND_MESSAGE
            )
            if not self._hwnd:
                return
            if not user32.RegisterShellHookWindow(self._hwnd):
                return
        except Exception:
            return

        msg = wintypes.MSG()
        while self._running:
            r = user32.GetMessageW(ctypes.byref(msg), None, 0, 0)
            if r <= 0:
                break
            user32.TranslateMessage(ctypes.byref(msg))
            user32.DispatchMessageW(ctypes.byref(msg))

        try:
            user32.DeregisterShellHookWindow(wintypes.HWND(self._hwnd))
            user32.DestroyWindow(wintypes.HWND(self._hwnd))
        except Exception:
            pass