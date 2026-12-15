# -*- coding: utf-8 -*-
"""
微信消息监听（适配微信 4.x / 4.2.1.52，兼容 3.9）

要点：
1. 窗口定位不依赖 UIA 搜索，直接用 EnumWindows 按进程+类名找 HWND，
   这样窗口最小化、被遮挡时也能定位。
2. 只在需要时遍历，命中后缓存「会话列表」元素，减少对微信无障碍桥的压力
   （实测每次全树遍历 ~60 次 GetChildren，容易把 Qt 的 UIA 桥拖垮）。
3. 识别「无障碍桥无响应」状态：此时窗口元素退化为 Qt51514QWindowIcon 且无子节点，
   会给出明确提示，而不是静默失效。
"""
import ctypes
import json
import logging
import re
import time
import zlib
from pathlib import Path

import psutil
import pythoncom
import uiautomation as auto
import win32gui
import win32process
import win32ui
from PySide6.QtCore import QThread, Signal

from .config import data_dir
from . import wake

TIME_RE = re.compile(
    r"^(\d{1,2}:\d{2}"
    r"|\d{1,2}/\d{1,2}(/\d{1,2})?"
    r"|昨天|前天|星期[一二三四五六日天]"
    r"|\d{4}/\d{1,2}/\d{1,2}"
    r"|上午|下午)"
    r"(\s+\d{1,2}:\d{2})?$"
)
UNREAD_RE = re.compile(r"^\[(\d+)条\]$")
LEGACY_UNREAD_RE = re.compile(r"^\s*(?P<name>.+?)\s*(?P<n>\d+)\s*条新消息\s*$")
# 会话项里表示「已静音」的那一行
MUTED_MARK = "消息免打扰"
# 群消息预览的「发送者: 内容」（半角冒号 + 空格）
GROUP_SENDER_RE = re.compile(r"^([^:：]{1,8}):\s")
# 这些词开头的「xx: 」更像私聊正文，不是发送者昵称
NOT_SENDER_WORDS = {
    "注意", "提醒", "备注", "时间", "地点", "主题", "标题", "说明", "附件",
    "链接", "文件", "会议", "项目", "内容", "更新", "通知", "重要", "地址",
    "地址", "电话", "回复", "答案", "原因", "结果", "ps", "PS", "备注",
}

WX_CLASS = "Qt51514QWindowIcon"
WX_TITLE = "微信"
WX_PROVIDER_CLASS = "mmui::MainWindow"
CELL_CLASS = "mmui::ChatSessionCell"
LIST_CLASS = "mmui::XTableView"

AVATAR_DIR = data_dir() / "avatars"


# ---------------------------------------------------------------- 解析
def parse_cell(raw: str):
    """解析会话项名称 → dict"""
    if not raw:
        return None
    text = raw.replace("\r", "")
    lines = [ln.strip() for ln in text.split("\n") if ln.strip() != ""]
    if not lines:
        return None

    # 3.9 兜底：以「N条新消息」结尾
    if "条新消息" in text and not any(UNREAD_RE.match(ln) for ln in lines):
        m = LEGACY_UNREAD_RE.search(text.replace("\n", " ").strip())
        if m:
            head = [p.strip() for p in m.group("name").split("\n") if p.strip()]
            return {
                "contact": head[0] if head else "",
                "unread": int(m.group("n")),
                "message": head[1] if len(head) > 1 else "",
                "time": "",
                "draft": False,
                "muted": MUTED_MARK in text,
                "sender": None,
            }

    contact = lines[0]
    unread = 0
    time_str = ""
    msg_parts = []
    muted = False
    for ln in lines[1:]:
        mu = UNREAD_RE.match(ln)
        if mu:
            unread = int(mu.group(1))
            continue
        if ln == MUTED_MARK:
            muted = True
            continue
        if TIME_RE.match(ln):
            time_str = ln
            continue
        msg_parts.append(ln)

    message = " ".join(msg_parts).strip()
    draft = message.startswith("[草稿]")
    if draft:
        message = message.replace("[草稿]", "", 1).strip()

    # 群聊特征：微信把群消息预览写成「发送者: 内容」（半角冒号+空格）。
    # 中文输入法下私聊几乎不会出现这种写法，所以先按强特征判定，
    # 命中后会记进 known_groups，之后该会话即使没有前缀也不再提醒。
    sender = None
    m = GROUP_SENDER_RE.match(message)
    if m:
        cand = m.group(1).strip()
        if cand and cand != contact and cand not in NOT_SENDER_WORDS:
            sender = cand

    return {
        "contact": contact,
        "unread": unread,
        "message": message,
        "time": time_str,
        "draft": draft,
        "muted": muted,
        "sender": sender,
    }


# ---------------------------------------------------------------- 窗口
def wechat_windows() -> list:
    """按优先级列出微信主窗口候选（标题必须是「微信」，登录窗叫「Weixin」）"""
    cands = []

    def cb(h, _):
        try:
            if win32gui.GetClassName(h) != WX_CLASS:
                return True
            title = win32gui.GetWindowText(h)
            # 标题是 Weixin / WeChat 的是登录窗、图片窗等，不是聊天主窗口
            if title not in ("微信",):
                return True
            _, pid = win32process.GetWindowThreadProcessId(h)
            name = psutil.Process(pid).name().lower()
            if not (name.startswith("weixin") or name.startswith("wechat")):
                return True
            l, t, r, b = win32gui.GetWindowRect(h)
            w, hh = r - l, b - t
            if w <= 1 or hh <= 1:      # 真正退化的空壳窗口
                return True
            # 排序偏好：没被挪到 -32000 的、可见的、面积大的
            offscreen = 1 if l <= -9000 or t <= -9000 else 0
            cands.append((offscreen, 0 if win32gui.IsWindowVisible(h) else 1,
                          -(w * hh), h))
        except Exception:
            pass
        return True

    try:
        win32gui.EnumWindows(cb, None)
    except Exception:
        pass
    cands.sort()
    return [c[3] for c in cands]


def find_wechat_hwnd() -> int:
    """找微信主窗口句柄（含最小化到托盘的状态）

    关键：微信收进托盘时，Qt 会把主窗口移到 (-32000,-32000) 并缩成 160×28，
    但**控件树完好、照样能读到全部会话**。所以绝不能按尺寸过滤，否则会把
    真主窗口当成空壳丢掉，进而误判「微信在托盘读不到」。
    """
    wins = wechat_windows()
    return wins[0] if wins else 0


def _walk_find(node, pred, max_depth=22):
    stack = [(node, 0)]
    while stack:
        ctrl, d = stack.pop()
        if d > max_depth:
            continue
        try:
            if pred(ctrl):
                return ctrl
        except Exception:
            pass
        try:
            kids = ctrl.GetChildren()
        except Exception:
            continue
        for k in reversed(kids):
            stack.append((k, d + 1))
    return None


def get_session_table(hwnd: int, timeout=1.2):
    """拿到会话列表元素；返回 (table, provider_ok)"""
    try:
        root = auto.ControlFromHandle(hwnd)
    except Exception:
        return None, False
    try:
        cls = root.ClassName
    except Exception:
        cls = ""
    # 无障碍桥正常时，窗口元素类名是 mmui::MainWindow
    provider_ok = cls == WX_PROVIDER_CLASS

    table = _walk_find(
        root,
        lambda c: c.ClassName == LIST_CLASS and c.Name == "会话",
    )
    return table, provider_ok


def _rows_from(cells):
    rows = []
    for idx, cell in enumerate(cells):
        try:
            name = cell.Name or ""
            r = cell.BoundingRectangle
        except Exception:
            continue
        item = parse_cell(name)
        if not item:
            continue
        item.update(
            {
                "index": idx,
                "left": r.left,
                "top": r.top,
                "right": r.right,
                "bottom": r.bottom,
            }
        )
        rows.append(item)
    return rows


def read_sessions(hwnd: int, state=None):
    """读取当前可见会话，返回 (sessions, provider_ok)

    state 传入调用方持有的 dict 即可复用已定位的列表元素，
    避免每次轮询都从根节点深度遍历（这是把 Qt 无障碍桥拖垮的主因）。
    """
    table = None
    provider_ok = True
    if isinstance(state, dict):
        table = state.get("table")
        if table is not None:
            try:
                cells = table.GetChildren()
            except Exception:
                cells = None
            if cells:
                return _rows_from(cells), True
            # 缓存元素失效（微信重绘/切页），清掉重新定位
            state["table"] = None
            table = None

    table, provider_ok = get_session_table(hwnd)
    if isinstance(state, dict) and table is not None:
        state["table"] = table
    if table is None:
        return [], provider_ok
    try:
        cells = table.GetChildren()
    except Exception:
        return [], provider_ok
    return _rows_from(cells), provider_ok


# ---------------------------------------------------------------- 群聊记录
def should_notify(cfg, row: dict, groups) -> bool:
    """这条会话变动要不要弹通知（群聊 / 免打扰 / 忽略名单都拦掉）"""
    contact = row.get("contact") or ""
    if cfg.should_ignore(contact):
        return False
    if cfg.get("ignore_muted", True) and row.get("muted"):
        return False
    if cfg.get("ignore_groups", True) and contact in groups:
        return False
    return True


def is_fresh(row: dict, prev, last_notify_at=0.0, now=None, cooldown=1.2) -> bool:
    """这条会话是不是真的来了新消息

    只认三种信号：会话预览的文字变了、预览时间变了、未读数在「非零」基础上累加。
    微信在窗口还原 / 控件树重建的瞬间会把未读红点读成 0 再读回 1，
    旧逻辑把「0 -> 非0」也当成新消息，于是同一条消息会反复弹。
    这里不再把 unread 从 0 变正数当作新消息，内容没变就不提醒。
    """
    if prev is None:
        return row.get("unread", 0) > 0 and row.get("index", 0) <= 3

    msg_a = (row.get("message") or "").strip()
    msg_b = (prev.get("message") or "").strip()
    t_a = (row.get("time") or "").strip()
    t_b = (prev.get("time") or "").strip()

    msg_changed = msg_a != msg_b
    time_changed = bool(t_a and t_b and t_a != t_b)
    # 未读在非零基础上继续涨，说明同一个人又发了一条（哪怕内容一样）
    grew = (row.get("unread", 0) > prev.get("unread", 0)
            and prev.get("unread", 0) > 0)

    fresh = row.get("unread", 0) > 0 and (msg_changed or time_changed or grew)
    if fresh and now is not None and (now - last_notify_at) < cooldown:
        return False          # 同一轮读数抖动造成的重复，直接吞掉
    return fresh


GROUPS_PATH = data_dir() / "known_groups.json"


def load_known_groups() -> set:
    try:
        raw = json.loads(GROUPS_PATH.read_text(encoding="utf-8"))
        if isinstance(raw, list):
            return {str(x) for x in raw if x}
    except Exception:
        pass
    return set()


def save_known_groups(names) -> None:
    try:
        GROUPS_PATH.write_text(
            json.dumps(sorted(set(names)), ensure_ascii=False, indent=2),
            encoding="utf-8",
        )
    except Exception:
        pass


# ---------------------------------------------------------------- 头像
def avatar_path(contact: str) -> Path:
    key = zlib.crc32((contact or "").encode("utf-8")) & 0xFFFFFFFF
    return AVATAR_DIR / f"{key:08x}.png"


def _is_topmost_of(hwnd: int, x: int, y: int) -> bool:
    """判断该坐标最上层窗口是否属于微信（避免抓到遮挡窗口的画面）"""
    try:
        top = win32gui.WindowFromPoint((int(x), int(y)))
        if not top:
            return False
        root = win32gui.GetAncestor(top, 2)
        return root == hwnd
    except Exception:
        return False


def _grab_window(hwnd: int):
    """用 PrintWindow 抓取整个微信窗口（即使被其他窗口遮挡也能拿到真实画面）"""
    import ctypes

    from PIL import Image

    l, t, r, b = win32gui.GetWindowRect(hwnd)
    w, h = r - l, b - t
    if w <= 0 or h <= 0:
        return None
    hdc = win32gui.GetWindowDC(hwnd)
    mfc = win32ui.CreateDCFromHandle(hdc)
    mem = mfc.CreateCompatibleDC()
    bmp = win32ui.CreateBitmap()
    ok = False
    try:
        bmp.CreateCompatibleBitmap(mfc, w, h)
        mem.SelectObject(bmp)
        # 2 = PW_RENDERFULLCONTENT，Qt 自绘窗口必须带这个标志
        ok = bool(ctypes.windll.user32.PrintWindow(hwnd, mem.GetSafeHdc(), 2))
        info = bmp.GetInfo()
        bits = bmp.GetBitmapBits(True)
        img = Image.frombuffer(
            "RGBA", (info["bmWidth"], info["bmHeight"]), bits, "raw", "BGRA", 0, 1
        ).convert("RGB")
    finally:
        win32gui.DeleteObject(bmp.GetHandle())
        mem.DeleteDC()
        mfc.DeleteDC()
        win32gui.ReleaseDC(hwnd, hdc)
    if not ok:
        return None
    return img


def _rounded_mask(size: int, radius: int):
    """圆角蒙版，用于裁掉微信头像圆角处透出的背景色"""
    from PIL import Image, ImageDraw

    mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(mask).rounded_rectangle(
        (0, 0, size - 1, size - 1), radius=radius, fill=255
    )
    return mask


def capture_avatar(hwnd: int, cell: dict, img=None) -> str:
    """从微信窗口画面中抠出会话头像并缓存，成功返回路径

    img 可传入已抓好的窗口截图，批量处理多条消息时避免重复抓屏。
    """
    contact = cell.get("contact") or ""
    if not contact:
        return ""
    path = avatar_path(contact)
    if path.exists():
        return str(path)

    left, top, right, bottom = cell["left"], cell["top"], cell["right"], cell["bottom"]
    row_h = bottom - top
    if row_h <= 20:
        return ""

    try:
        from PIL import Image

        if img is None:
            img = _grab_window(hwnd)
        if img is None:
            return ""

        wl, wt, wr, wb = win32gui.GetWindowRect(hwnd)
        # 行被窗口边缘截断（例如列表最后一行只露出一半）时不抓，避免抓到黑边
        visible_h = min(bottom, wb) - max(top, wt)
        if visible_h < row_h * 0.85:
            return ""

        x0 = max(0, left - wl)
        y0 = max(0, top - wt)
        # 只取行首 64px 窄条（再宽就会把姓名文字算进来）
        strip = img.crop((x0, y0, min(img.width, x0 + 64), min(img.height, y0 + row_h)))
        box = _detect_square(strip)
        if not box:
            # 兜底：微信 4.x 行高 73 时头像 44×44、左边距 12、垂直居中
            sc = row_h / 73.0
            s = max(20, round(44 * sc))
            bx = round(12 * sc)
            by = round((strip.height - s) / 2)
            box = (bx, by, min(strip.width, bx + s), by + s)
        crop = strip.crop(box)
        if crop.width < 20 or crop.height < 20:
            return ""
        crop = crop.resize((96, 96), Image.LANCZOS).convert("RGBA")
        crop.putalpha(_rounded_mask(96, 12))
        AVATAR_DIR.mkdir(parents=True, exist_ok=True)
        crop.save(path)
        return str(path)
    except Exception:
        return ""


def _detect_square(img):
    """在行截图左侧窄条中定位头像方框。

    注意：未读角标压在头像右上角，会让「所有非背景像素的外接框」被撑大。
    头像左边缘不会被角标覆盖，所以用最左列非背景像素的竖直跨度定边长。
    """
    w, h = img.size
    px = img.load()
    # 取行内最常见的颜色当作背景
    from collections import Counter

    samples = Counter()
    for x in range(0, w, 3):
        for y in range(0, h, 3):
            samples[px[x, y]] += 1
    if not samples:
        return None
    bg = samples.most_common(1)[0][0]

    def is_fg(c):
        return abs(c[0] - bg[0]) + abs(c[1] - bg[1]) + abs(c[2] - bg[2]) > 30

    # 1) 找最左的非背景列
    minx = None
    for x in range(w):
        if any(is_fg(px[x, y]) for y in range(h)):
            minx = x
            break
    if minx is None:
        return None

    # 2) 在该列（往右 2px 避开抗锯齿边缘）取包含行中心的连续前景段
    s = 0
    y0 = 0
    probe = min(w - 1, minx + 2)
    mid = h // 2
    ys = [y for y in range(h) if is_fg(px[probe, y])]
    if ys:
        # 从行中心向上/下扩展出连续段
        if mid in ys:
            a = b = mid
            while a - 1 in ys:
                a -= 1
            while b + 1 in ys:
                b += 1
        else:
            # 中心处不是前景（例如窄图标），取最长连续段
            runs, cur = [], [ys[0]]
            for y in ys[1:]:
                if y == cur[-1] + 1:
                    cur.append(y)
                else:
                    runs.append(cur)
                    cur = [y]
            runs.append(cur)
            cur = max(runs, key=len)
            a, b = cur[0], cur[-1]
        y0, s = a, b - a + 1

    if s < 24:
        return None
    y0 = max(0, min(y0, h - s))
    x1 = min(w, minx + s)
    return (minx, y0, x1, y0 + s)


# ---------------------------------------------------------------- 监听线程
class WeChatWatcher(QThread):
    new_message = Signal(dict)
    stats = Signal(dict)
    status_text = Signal(str)

    def __init__(self, config, parent=None):
        super().__init__(parent)
        self.cfg = config
        self._running = True
        self._paused_until = 0.0
        self._prev = {}
        self._primed = False
        self._hwnd = 0
        self._provider_dead_since = 0.0
        self._last_status = ""
        self._state = {}          # 缓存的会话列表元素，避免反复深度遍历拖垮无障碍桥
        self._retry_at = 0.0      # 定位失败后的退避时间点
        self._retry_gap = 2.0
        self._av_fail = {}        # 头像补抓失败计数，避免每轮重复抓屏
        self._groups = load_known_groups()   # 已识别为群的会话（持久化）
        self._grp_hits = {}       # 群特征命中次数，两次才确认
        self._last_notify = {}    # contact -> 上次提醒时间，防同一轮读抖动重复弹

    # ---- 控制
    def stop(self):
        self._running = False

    def pause(self, seconds=1800):
        self._paused_until = time.time() + seconds
        self.status_text.emit(f"已暂停 {seconds // 60} 分钟")

    def resume(self):
        self._paused_until = 0.0
        self.status_text.emit("已恢复")

    @property
    def paused(self):
        return time.time() < self._paused_until

    def _status(self, text):
        if text != self._last_status:
            self._last_status = text
            self.status_text.emit(text)

    # ---- 主循环
    def run(self):
        pythoncom.CoInitialize()
        auto.SetGlobalSearchTimeout(0.6)
        try:
            while self._running:
                start = time.time()
                try:
                    self._tick()
                except Exception as e:
                    self._status(f"读取失败：{type(e).__name__}")
                interval = float(self.cfg.get("poll_interval", 1.0) or 1.0)
                time.sleep(max(0.2, interval - (time.time() - start)))
        finally:
            try:
                pythoncom.CoUninitialize()
            except Exception:
                pass

    def _tick(self):
        hwnd = self._hwnd or find_wechat_hwnd()
        if not hwnd or not win32gui.IsWindow(hwnd):
            self._hwnd = 0
            self._status("等待微信启动…")
            self.stats.emit({"connected": False, "readable": False, "total": 0})
            self._prev = {}
            self._primed = False
            return
        self._hwnd = hwnd

        # 定位失败后退避，别每秒重走整棵树（会把 Qt 无障碍桥拖垮）
        if time.time() < self._retry_at:
            return

        rows, provider_ok = read_sessions(hwnd, self._state)
        if not provider_ok:
            # 控件树没物化：先尝试热写微信的 Qt 无障碍开关，救回来就不用重启微信
            self._state = {}
            if self.cfg.get("wake_accessibility", True):
                if wake.activate():
                    self._status("已自动唤醒微信界面接口")
                    self._retry_at = 0.0
                    self._provider_dead_since = 0.0
                    return
            if not self._provider_dead_since:
                self._provider_dead_since = time.time()
            self._status("微信界面接口未响应，正在重试")
            self.stats.emit({"connected": True, "readable": False, "total": 0})
            self._retry_at = time.time() + self._retry_gap
            self._retry_gap = min(self._retry_gap * 1.5, 20.0)
            return

        self._provider_dead_since = 0.0
        if not rows:
            # 窗口从托盘还原/最小化的瞬间 Qt 会短暂重建树，这里补读一次；
            # 同时看看是不是有别的微信窗口（如独立聊天窗）才带着会话列表
            self._state = {}
            for alt in wechat_windows():
                if alt == hwnd:
                    continue
                t, _ok = get_session_table(alt)
                if t is not None:
                    self._hwnd = hwnd = alt
                    self._state = {}
                    break
            time.sleep(0.35)
            rows, provider_ok = read_sessions(hwnd, self._state)

        if not rows:
            # 正常情况托盘态也能读到；读不到一般是列表还没渲染好
            self._status("暂未读到会话列表")
            self.stats.emit({"connected": True, "readable": False, "total": 0})
            self._state = {}
            self._retry_at = time.time() + 2.0
            return

        if self._retry_gap != 2.0:
            self._retry_gap = 2.0
            self._retry_at = 0.0

        total = sum(r["unread"] for r in rows)
        self.stats.emit(
            {"connected": True, "readable": True, "total": total,
             "sessions": len(rows), "flavor": "4.x"}
        )

        if not self._primed:
            self._prev = {r["contact"]: r for r in rows}
            self._primed = True
            self._last_status = "已连接微信"
            self.status_text.emit("已连接微信")
            return

        if self.paused:
            self._prev = {r["contact"]: r for r in rows}
            return

        # PrintWindow 能抓到遮挡窗口的真实画面，只有最小化时才是黑的
        grabbable = not win32gui.IsIconic(hwnd)
        shared_img = None

        for row in rows:
            contact = row["contact"]

            # 群聊学习：会话预览出现「发送者: 内容」时累计计数，
            # 同一会话累计两次（或名字里带「群」）才认定是群——
            # 避免把「注意: 下午三点开会」这类私聊正文误判成群而漏提醒。
            if (self.cfg.get("ignore_groups", True) and row.get("sender")
                    and not self.cfg.should_ignore(contact)):
                hits = self._grp_hits.get(contact, 0) + 1
                self._grp_hits[contact] = hits
                if (contact not in self._groups
                        and (hits >= 2 or "群" in contact)):
                    self._groups.add(contact)
                    save_known_groups(self._groups)
                    logging.info("识别为群聊，不再提醒: %s（发送者 %s）",
                                 contact, row["sender"])

            prev = self._prev.get(contact)
            if row["draft"]:
                continue
            fresh = is_fresh(row, prev, self._last_notify.get(contact, 0.0), time.time())

            if not fresh or not should_notify(self.cfg, row, self._groups):
                continue
            self._last_notify[contact] = time.time()

            event = dict(row)
            # 头像：从窗口画面抠取并长期缓存
            if grabbable:
                if shared_img is None and not avatar_path(contact).exists():
                    shared_img = _grab_window(hwnd)
                p = capture_avatar(hwnd, row, img=shared_img)
                if p:
                    event["avatar"] = p
            if not event.get("avatar") and avatar_path(contact).exists():
                event["avatar"] = str(avatar_path(contact))
            self.new_message.emit(event)

        # 补抓头像：托盘/最小化期间抓不到画面，等窗口可见时按轮次慢慢补齐
        # 连续失败两次的联系人就不再重试，避免每轮都白抓一次屏
        if grabbable and not self.paused:
            for row in rows:
                contact = row["contact"]
                if not contact or self.cfg.should_ignore(contact):
                    continue
                if avatar_path(contact).exists():
                    continue
                if self._av_fail.get(contact, 0) >= 2:
                    continue
                if shared_img is None:
                    shared_img = _grab_window(hwnd)
                if capture_avatar(hwnd, row, img=shared_img):
                    self._av_fail.pop(contact, None)
                else:
                    self._av_fail[contact] = self._av_fail.get(contact, 0) + 1
                break

        self._prev = {r["contact"]: r for r in rows}
