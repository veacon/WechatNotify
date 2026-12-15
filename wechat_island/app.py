# -*- coding: utf-8 -*-
"""主程序：单实例、托盘、开机自启、与微信联动"""
import ctypes
import logging
import os
import sys
import threading
import time
from logging.handlers import RotatingFileHandler

import pythoncom
import psutil
import win32api
import win32con
import win32gui
import win32process

from PySide6.QtCore import QTimer, Qt
from PySide6.QtGui import QAction, QIcon
from PySide6.QtNetwork import QLocalServer, QLocalSocket
from PySide6.QtWidgets import QApplication, QMenu, QSystemTrayIcon

from .config import APP_TITLE, CONFIG_PATH, LOG_PATH, Config, resource_path
from .flash import FlashListener
from .toast import ToastCenter
from .watcher import WeChatWatcher, read_sessions
from . import wake

APP_KEY = "WeChatIsland.SingleInstance"

WX_CLASS_V4 = "Qt51514QWindowIcon"
WX_TITLES = {"微信", "Weixin", "WeChat"}


# ---------------------------------------------------------------- 日志
def setup_logging():
    fmt = logging.Formatter("%(asctime)s [%(levelname)s] %(message)s")
    handler = RotatingFileHandler(
        LOG_PATH, maxBytes=512 * 1024, backupCount=2, encoding="utf-8"
    )
    handler.setFormatter(fmt)
    root = logging.getLogger()
    root.setLevel(logging.INFO)
    root.addHandler(handler)


# ---------------------------------------------------------------- 微信联动
def find_wechat_hwnd():
    """定位微信主窗口句柄（含隐藏到托盘的窗口）"""
    from .watcher import find_wechat_hwnd as _find

    return _find()


def _is_foreground(hwnd) -> bool:
    return win32gui.GetForegroundWindow() == hwnd


def _wechat_running() -> bool:
    """微信客户端是否已经在跑（无论窗口是否收进托盘）"""
    try:
        for p in psutil.process_iter(["name"]):
            n = (p.info.get("name") or "").lower()
            if n.startswith("weixin") or n.startswith("wechat"):
                return True
    except Exception:
        pass
    return False


def activate_wechat():
    """把微信唤到最前。

    关键：只要微信进程还在跑，就绝不能 os.startfile 再启一次——那会开出
    新的登录窗口。正确姿势是走 Windows 已注册的 weixin:// 协议，让微信
    自己把已有实例恢复到前台（实测不新增进程、不弹登录页、不白屏）。
    只有确认微信真的没在运行时才去启动程序。
    """
    hwnd = find_wechat_hwnd()

    if not _wechat_running():
        logging.info("微信未运行，启动微信客户端")
        launch_wechat_process()
        return 0

    # 微信在跑：优先用协议唤回，这是最稳的（会把最小化/收托盘的主窗口还原）
    woke = False
    try:
        os.startfile("weixin://")
        woke = True
    except Exception as e:
        logging.warning("weixin:// 协议唤回失败: %s", e)

    time.sleep(0.6)
    hwnd = find_wechat_hwnd()
    if not hwnd:
        logging.warning("协议唤回后仍未找到微信窗口")
        return 0
    try:
        # 协议没完全还原时再补一刀
        if win32gui.IsIconic(hwnd):
            win32gui.ShowWindow(hwnd, win32con.SW_RESTORE)
        u = ctypes.windll.user32
        u.SwitchToThisWindow(hwnd, True)
        if not _is_foreground(hwnd):
            fg = win32gui.GetForegroundWindow()
            cur = win32api.GetCurrentThreadId()
            try:
                ftid = win32process.GetWindowThreadProcessId(fg)[0]
                u.AttachThreadInput(cur, ftid, True)
                u.SetForegroundWindow(hwnd)
                u.BringWindowToTop(hwnd)
                u.AttachThreadInput(cur, ftid, False)
            except Exception as e:
                logging.warning("抢前台失败: %s", e)
    except Exception as e:
        logging.warning("激活微信失败: %s", e)
    if woke:
        logging.info("已唤出微信界面")
    return hwnd


def launch_wechat_process():
    """仅在微信确实没运行时调用，拉起客户端（可能会到登录页，属正常）"""
    for p in (
        r"C:\Program Files\Tencent\Weixin\Weixin.exe",
        r"C:\Program Files (x86)\Tencent\Weixin\Weixin.exe",
        r"C:\Program Files\Tencent\WeChat\WeChat.exe",
        r"C:\Program Files (x86)\Tencent\WeChat\WeChat.exe",
    ):
        if os.path.exists(p):
            try:
                os.startfile(p)
                return True
            except Exception:
                pass
    return False


def click_point(x, y):
    try:
        win32api.SetCursorPos((int(x), int(y)))
        time.sleep(0.12)
        win32api.mouse_event(win32con.MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0)
        time.sleep(0.05)
        win32api.mouse_event(win32con.MOUSEEVENTF_LEFTUP, 0, 0, 0, 0)
        return True
    except Exception as e:
        logging.warning("点击失败: %s", e)
        return False


# ---------------------------------------------------------------- 自启
def autostart_command() -> str:
    if getattr(sys, "frozen", False):
        return f'"{sys.executable}"'
    pyw = os.path.join(os.path.dirname(sys.executable), "pythonw.exe")
    exe = pyw if os.path.exists(pyw) else sys.executable
    entry = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "run.py")
    return f'"{exe}" "{entry}"'


def set_autostart(enabled: bool):
    import winreg

    key_path = r"Software\Microsoft\Windows\CurrentVersion\Run"
    try:
        with winreg.OpenKey(
            winreg.HKEY_CURRENT_USER, key_path, 0, winreg.KEY_SET_VALUE
        ) as k:
            if enabled:
                winreg.SetValueEx(k, "WeChatIsland", 0, winreg.REG_SZ, autostart_command())
            else:
                try:
                    winreg.DeleteValue(k, "WeChatIsland")
                except FileNotFoundError:
                    pass
        return True
    except Exception as e:
        logging.warning("设置自启失败: %s", e)
        return False


def is_autostart_enabled() -> bool:
    import winreg

    key_path = r"Software\Microsoft\Windows\CurrentVersion\Run"
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key_path) as k:
            winreg.QueryValueEx(k, "WeChatIsland")
            return True
    except Exception:
        return False


# ---------------------------------------------------------------- 应用
def promote_tray_icon() -> bool:
    """把本程序的托盘图标设为「始终显示」，避免 Windows 把它折叠进溢出区

    Windows 在 HKCU\\Control Panel\\NotifyIconSettings 下按程序记 IsPromoted，
    缺省是折叠。只在没有该值时写一次，不覆盖用户自己的选择。
    需要资源管理器重新加载托盘后才生效（重新登录即可）。
    """
    import winreg

    target = os.path.normcase(os.path.abspath(sys.executable))
    base = r"Control Panel\NotifyIconSettings"
    changed = False
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, base) as root:
            i = 0
            while True:
                try:
                    sub = winreg.EnumKey(root, i)
                except OSError:
                    break
                i += 1
                try:
                    with winreg.OpenKey(root, sub, 0, winreg.KEY_READ | winreg.KEY_SET_VALUE) as k:
                        try:
                            exe, _ = winreg.QueryValueEx(k, "ExecutablePath")
                        except FileNotFoundError:
                            continue
                        if os.path.normcase(os.path.abspath(exe)) != target:
                            continue
                        try:
                            winreg.QueryValueEx(k, "IsPromoted")
                        except FileNotFoundError:
                            winreg.SetValueEx(k, "IsPromoted", 0, winreg.REG_DWORD, 1)
                            changed = True
                except Exception:
                    continue
    except Exception as e:
        logging.warning("读取托盘图标设置失败: %s", e)
        return False
    return changed


class IslandApp:
    def __init__(self, argv, app=None):
        self.cfg = Config()
        self.app = app or QApplication(argv)
        self.app.setQuitOnLastWindowClosed(False)
        self.app.setApplicationName(APP_TITLE)
        self.demo = "--demo" in argv

        icon_path = resource_path("assets", "icon.ico")
        if not icon_path.exists():
            icon_path = resource_path("assets", "icon.png")
        self.icon = QIcon(str(icon_path))
        if self.icon.isNull():
            from PySide6.QtGui import QPixmap

            png = resource_path("assets", "icon.png")
            if png.exists():
                self.icon = QIcon(QPixmap(str(png)))
        logging.info("托盘图标: %s null=%s", icon_path.name, self.icon.isNull())

        self.toast = ToastCenter(self.cfg)
        self.watcher = None
        self.flash = None
        self._readable = False
        self.last_content_at = 0.0
        self._dup_sig = {}        # contact -> 上次提醒的消息指纹
        self._dup_at = {}         # contact -> 上次提醒时间

        self.tray = QSystemTrayIcon(self.icon)
        self.tray.setToolTip(APP_TITLE)
        self._build_tray()

        self.toast.open_wechat.connect(self.on_open_wechat)
        self.toast.open_chat.connect(self.on_open_chat)
        self.toast.request_pause.connect(self.on_pause)
        self.toast.request_resume.connect(self.on_resume)
        self.toast.request_settings.connect(self.on_settings)
        self.toast.request_quit.connect(self.quit)

    def _build_tray(self):
        m = QMenu()
        a_open = QAction("打开微信", m)
        a_open.triggered.connect(self.on_open_wechat)
        m.addAction(a_open)

        a_show = QAction("重新显示最近提醒", m)
        a_show.triggered.connect(self.on_show)
        m.addAction(a_show)
        m.addSeparator()

        self.a_pause = QAction("暂停通知 30 分钟", m)
        self.a_pause.triggered.connect(lambda *_: self.on_pause(1800))
        m.addAction(self.a_pause)

        self.a_startup = QAction("开机自动启动", m)
        self.a_startup.setCheckable(True)
        self.a_startup.setChecked(is_autostart_enabled())
        self.a_startup.triggered.connect(self.on_toggle_autostart)
        m.addAction(self.a_startup)

        a_test = QAction("测试提醒", m)
        a_test.triggered.connect(self.on_test)
        m.addAction(a_test)

        a_settings = QAction("设置…", m)
        a_settings.triggered.connect(self.on_settings)
        m.addAction(a_settings)

        a_cfg = QAction("编辑配置文件", m)
        a_cfg.triggered.connect(self.on_edit_config)
        m.addAction(a_cfg)
        m.addSeparator()

        a_quit = QAction("退出", m)
        a_quit.triggered.connect(self.quit)
        m.addAction(a_quit)

        self.tray.setContextMenu(m)
        self.tray.activated.connect(self._tray_activated)
        self.tray.show()
        logging.info("托盘图标已显示，可见=%s", self.tray.isVisible())
        try:
            if promote_tray_icon():
                logging.info("已把托盘图标设为「始终显示」（重新登录后生效）")
        except Exception:
            pass

    def _tray_activated(self, reason):
        if reason == QSystemTrayIcon.Trigger:
            self.on_settings()          # 左键单击托盘图标：打开设置
        elif reason == QSystemTrayIcon.DoubleClick:
            self.on_open_wechat()

    # ---- 微信交互
    def on_open_wechat(self):
        threading.Thread(target=activate_wechat, daemon=True).start()

    def on_open_chat(self, data):
        """点通知：只把微信界面唤到前面，不再跳转/点击指定会话"""
        self.on_open_wechat()

    # ---- 菜单动作
    def on_show(self):
        """托盘再次打开：重播最近一条提醒，没有就唤出微信"""
        if self.toast.last_data:
            self.toast.push_message(self.toast.last_data)
        else:
            self.on_open_wechat()

    def on_test(self, count=1):
        """托盘「测试提醒」：走真实推送链路，验证弹窗与声音

        count>1 时连续推多条，用来检查多条同时显示的堆叠排布。
        """
        pool = [
            ("veacon/WechatNotify", "Github点个小星星，需要你的支持"),
            ("张三", "这是第 2 条测试消息"),
            ("李四", "这是第 3 条测试消息"),
            ("王五", "这是第 4 条测试消息"),
            ("赵六", "这是第 5 条测试消息"),
            ("孙七", "这是第 6 条测试消息"),
        ]
        for i in range(max(1, int(count))):
            contact, msg = pool[i % len(pool)]
            QTimer.singleShot(
                i * 380,
                lambda c=contact, m=msg: self._on_new_message(
                    {
                        "contact": c,
                        "message": m,
                        "time": time.strftime("%H:%M"),
                        "unread": 1,
                        "left": 0, "top": 0, "right": 0, "bottom": 0,
                    },
                    dedup=False,      # 测试卡允许重复弹
                ),
            )

    def on_pause(self, seconds=1800):
        if self.watcher:
            self.watcher.pause(seconds)
        self.toast.set_paused(True)
        self.a_pause.setText("恢复通知")
        try:
            self.a_pause.triggered.disconnect()
        except Exception:
            pass
        self.a_pause.triggered.connect(lambda *_: self.on_resume())

    def on_resume(self):
        if self.watcher:
            self.watcher.resume()
        self.toast.set_paused(False)
        self.a_pause.setText("暂停通知 30 分钟")
        try:
            self.a_pause.triggered.disconnect()
        except Exception:
            pass
        self.a_pause.triggered.connect(self.on_pause)

    def on_edit_config(self):
        CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
        if not CONFIG_PATH.exists():
            self.cfg.save()
        try:
            os.startfile(str(CONFIG_PATH))
        except Exception:
            logging.warning("打开配置文件失败")

    def on_settings(self):
        """打开设置界面（非模态：屏幕上的预览卡要能拖动）"""
        from .settings import SettingsDialog

        dlg = getattr(self, "_settings_dlg", None)
        if dlg is not None:
            dlg.show()
            dlg.raise_()
            dlg.activateWindow()
            return
        dlg = SettingsDialog(
            self.cfg,
            icon=self.icon,
            on_autostart=self._apply_autostart,
            on_test_multi=self.on_test,
        )
        dlg.finished.connect(self._on_settings_closed)
        self._settings_dlg = dlg
        dlg.show()
        dlg.raise_()
        dlg.activateWindow()
        logging.info("打开设置界面")

    def _on_settings_closed(self, *_):
        self._settings_dlg = None
        pos = self.cfg.get("toast_pos")
        logging.info(
            "设置界面已关闭: 停留%s秒 圆角%s 位置%s",
            self.cfg.get("toast_duration"),
            self.cfg.get("toast_radius"),
            f"自定义 {pos}" if pos else self.cfg.get("toast_corner"),
        )

    def _apply_autostart(self, enabled):
        set_autostart(enabled)
        self.cfg["autostart"] = enabled
        self.cfg.save()
        if hasattr(self, "a_startup"):
            self.a_startup.setChecked(bool(enabled))

    def on_toggle_autostart(self, checked):
        set_autostart(checked)
        self.cfg["autostart"] = checked
        self.cfg.save()

    # ---- 启动
    def start(self):
        if self.demo:
            self._demo()
            return
        self.watcher = WeChatWatcher(self.cfg)
        self.watcher.new_message.connect(self._on_new_message)
        self.watcher.stats.connect(self._on_stats)
        self.watcher.status_text.connect(self._on_status)
        self.watcher.start()

        if self.cfg.get("flash_fallback", True):
            self.flash = FlashListener()
            self.flash.flashed.connect(self._on_flash)
            self.flash.start()
            logging.info("任务栏闪烁监听已启动")

    def _on_stats(self, stats):
        self._readable = bool(stats.get("readable"))
        self.toast.set_stats(stats)

    def _on_flash(self, hwnd):
        """任务栏在闪、但界面读不到内容（例如微信收进了托盘）时的兜底提醒"""
        if not self.cfg.get("flash_fallback", True):
            return
        if self._readable:
            return                      # 能读到内容时走正常链路，不重复弹
        now = time.time()
        if now - self.last_content_at < 3:
            return
        if now - getattr(self, "_last_flash_toast", 0) < 2.5:
            return                      # 连续闪动合并成一次
        self._last_flash_toast = now
        logging.info("任务栏闪烁：微信有新消息（读不到内容，走兜底提醒）")
        self._on_new_message(
            {
                "contact": "微信",
                "message": "收到一条新消息，点一下打开微信",
                "time": time.strftime("%H:%M"),
                "unread": 0,
                "generic": True,
            }
        )

    def _on_status(self, text):
        logging.info("状态: %s", text)

    def _on_new_message(self, data, dedup=True):
        """收到一条提醒。dedup=True 时拦截「同一条消息重复上报」"""
        contact = data.get("contact") or ""
        sig = (
            contact,
            (data.get("message") or "").strip(),
            int(data.get("unread", 0) or 0),
        )
        now = time.time()
        if dedup:
            # 同一个人、同样的内容、同样的未读数，短时间内再报一次就是重复
            if self._dup_sig.get(contact) == sig and (now - self._dup_at.get(contact, 0.0)) < 90:
                logging.info("重复上报已忽略: %s | %s", contact, data.get("message"))
                return
        self._dup_sig[contact] = sig
        self._dup_at[contact] = now

        logging.info("新消息: %s | %s", contact, data.get("message"))
        if not data.get("generic"):
            self.last_content_at = now
        # 提示音交给微信自己播，本程序不再额外发声
        self.toast.push_message(data)

    def _demo(self):
        msgs = self._demo_messages()
        idx = {"i": 0}

        def tick():
            m = dict(msgs[idx["i"] % len(msgs)])
            idx["i"] += 1
            self._on_new_message(m, dedup=False)
            if idx["i"] < len(msgs):
                QTimer.singleShot(600, tick)

        QTimer.singleShot(500, tick)

    @staticmethod
    def _demo_messages():
        """演示数据：优先用微信里真实的会话和头像，否则用内置示例"""
        try:
            from .watcher import capture_avatar, find_wechat_hwnd, read_sessions

            hwnd = find_wechat_hwnd()
            if hwnd:
                pythoncom.CoInitialize()
                try:
                    rows, ok = read_sessions(hwnd)
                    img = None
                    out = []
                    for r in rows[:3]:
                        if not r.get("contact"):
                            continue
                        if img is None:
                            from .watcher import _grab_window

                            img = _grab_window(hwnd)
                        av = capture_avatar(hwnd, r, img=img)
                        out.append(
                            {
                                "contact": r["contact"],
                                "message": r.get("message") or "（新消息）",
                                "time": r.get("time") or time.strftime("%H:%M"),
                                "unread": r.get("unread") or 1,
                                "avatar": av,
                                "left": r["left"], "top": r["top"],
                                "right": r["right"], "bottom": r["bottom"],
                            }
                        )
                    if out:
                        return out
                finally:
                    pythoncom.CoUninitialize()
        except Exception as e:
            logging.warning("演示读取真实会话失败: %s", e)

        return [
            {"contact": "张三", "message": "在吗，那个图纸什么时候能出？", "time": "16:07", "unread": 1},
            {"contact": "项目讨论组", "message": "孙姐：这个版本的层高对不上，麻烦再看下", "time": "15:26", "unread": 12},
            {"contact": "李四", "message": "收到，我下午过去", "time": "12:29", "unread": 1},
        ]

    def quit(self):
        try:
            if self.watcher:
                self.watcher.stop()
                self.watcher.wait(1500)
            if self.flash:
                self.flash.stop()
                self.flash.wait(1500)
        except Exception:
            pass
        try:
            wake.restore_value()
        except Exception:
            pass
        self.tray.hide()
        self.app.quit()

    def exec(self):
        return self.app.exec()


# ---------------------------------------------------------------- 单实例
def acquire_single_instance(on_second_launch=None):
    """返回 (是否为主实例, server)。必须在 QApplication 创建之后调用。"""
    sock = QLocalSocket()
    sock.connectToServer(APP_KEY)
    if sock.waitForConnected(300):
        sock.write(b"show")
        sock.flush()
        sock.waitForBytesWritten(200)
        sock.disconnectFromServer()
        return False, None

    QLocalServer.removeServer(APP_KEY)
    server = QLocalServer()
    server.listen(APP_KEY)

    def _on_new_conn():
        while server.hasPendingConnections():
            c = server.nextPendingConnection()
            if c:
                c.readAll()
                c.disconnectFromServer()
        if on_second_launch:
            on_second_launch()

    server.newConnection.connect(_on_new_conn)
    globals()["_server"] = server
    return True, server


def main(argv=None):
    argv = argv or sys.argv
    setup_logging()

    app = QApplication(argv)
    app.setApplicationName(APP_TITLE)

    holder = {}

    def on_second_launch():
        obj = holder.get("app")
        if obj:
            obj.on_show()

    is_primary, _server = acquire_single_instance(on_second_launch)
    if not is_primary:
        logging.info("已有实例在运行，通知其前台显示后退出")
        return 0

    island_app = IslandApp(argv, app)
    holder["app"] = island_app
    island_app.start()
    if "--settings" in argv:
        # 调试用：启动后自动打开设置界面
        QTimer.singleShot(1200, island_app.on_settings)
    return island_app.exec()
