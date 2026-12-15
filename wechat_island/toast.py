# -*- coding: utf-8 -*-
"""右下角消息弹窗 —— 微信会话列表风格

- 白底圆角卡片，头像为微信真实头像（抓屏缓存）
- 姓名黑、消息灰、时间浅灰，未读红色角标，与微信会话列表一致
- 5 秒自动消失，多条自下而上堆叠，悬停暂停
"""
import os
import time
import zlib
from pathlib import Path

from PySide6.QtCore import (
    QEasingCurve,
    QObject,
    QPoint,
    QRectF,
    Qt,
    QTimer,
    QVariantAnimation,
    Signal,
)
from PySide6.QtGui import (
    QColor,
    QCursor,
    QFont,
    QFontMetrics,
    QPainter,
    QPainterPath,
    QPen,
    QPixmap,
    QRegion,
    QTextLayout,
    QTextOption,
)
from PySide6.QtWidgets import QApplication, QMenu, QWidget

M = 14                      # 阴影留白
RADIUS = 10.0
AVATAR = 48.0
AVATAR_RADIUS = 6.0

# 微信配色
C_BG = QColor(255, 255, 255)
C_BORDER = QColor(0, 0, 0, 18)
C_NAME = QColor("#191919")
C_MSG = QColor("#9A9A9F")
C_TIME = QColor("#B2B2B2")
C_RED = QColor("#FA5151")
C_GREEN = QColor("#07C160")
FALLBACK_COLORS = [
    "#4A90D9", "#7B68EE", "#E06666", "#D9A441", "#3FAE7A",
    "#4FB3C4", "#C76565", "#5B6EE1", "#2FA3A0", "#D9803F",
]

DEBUG = bool(os.environ.get("WXI_DEBUG"))


def dbg(*a):
    if DEBUG:
        print(f"[{time.strftime('%H:%M:%S')}]", *a, flush=True)


def font(size, weight=QFont.Normal):
    f = QFont("Microsoft YaHei UI")
    f.setPixelSize(int(size))
    f.setWeight(weight)
    f.setStyleStrategy(QFont.PreferAntialias)
    return f


class Toast(QWidget):
    dismissed = Signal(object)
    activated = Signal(dict)
    pause_requested = Signal(int)
    quit_requested = Signal()

    def __init__(self, cfg, data):
        super().__init__(
            None,
            Qt.FramelessWindowHint
            | Qt.WindowStaysOnTopHint
            | Qt.Tool
            | Qt.NoDropShadowWindowHint,
        )
        self.setAttribute(Qt.WA_TranslucentBackground, True)
        self.setAttribute(Qt.WA_ShowWithoutActivating, True)
        self.setCursor(Qt.PointingHandCursor)
        self.setWindowTitle("WeChatToast")

        self.cfg = cfg
        self.data = dict(data)
        self.bw = int(cfg.get("toast_width", 360))
        self.bh = self._fit_height(int(cfg.get("toast_height", 96)))
        self.radius = float(cfg.get("toast_radius", 10) or 10)
        self.avatar_radius = float(cfg.get("toast_avatar_radius", 6) or 6)
        self.resize(self.bw + 2 * M, self.bh + 2 * M)
        self._px = None
        self._ty = None

        self._index = 0
        self._hover = False
        self._closing = False
        self.duration = max(1, int(cfg.get("toast_duration", 5)))
        self._avatar = None
        self._load_avatar()

        self._anim = QVariantAnimation(self)
        self._anim.setDuration(260)
        self._anim.setEasingCurve(QEasingCurve.OutCubic)
        self._anim.valueChanged.connect(self._on_anim)

        self._timer = QTimer(self)
        self._timer.setSingleShot(True)
        self._timer.timeout.connect(self.dismiss)

        self._build_mask()

    # ---------------------------------------------------------- 尺寸
    def _measure_lines(self, text, width, max_lines=2):
        """按当前字体测量文本会占几行（最多 max_lines）"""
        opt = QTextOption()
        opt.setWrapMode(QTextOption.WrapAtWordBoundaryOrAnywhere)
        layout = QTextLayout(text, font(13))
        layout.setTextOption(opt)
        n = 0
        layout.beginLayout()
        while n < max_lines:
            line = layout.createLine()
            if not line.isValid():
                break
            line.setLineWidth(width)
            n += 1
        layout.endLayout()
        return n

    def _fit_height(self, base):
        """消息占两行时把卡片加高，避免第二行被下边缘切掉"""
        msg = (self.data.get("message") or "").strip()
        width = self.bw - 2 * 14 - AVATAR - 12
        try:
            lines = self._measure_lines(msg, width)
        except Exception:
            lines = 1
        return base + (22 if lines >= 2 else 0)

    # ---------------------------------------------------------- 头像
    def _load_avatar(self):
        path = self.data.get("avatar")
        if path and Path(path).exists():
            pm = QPixmap(str(path))
            if not pm.isNull():
                self._avatar = pm

    def _build_mask(self):
        path = QPainterPath()
        path.addRoundedRect(
            QRectF(0, 0, self.bw + 2 * M, self.bh + 2 * M), self.radius, self.radius
        )
        self.setMask(QRegion(path.toFillPolygon().toPolygon()))

    def update_data(self, data):
        self.data.update(data)
        if data.get("avatar"):
            self._load_avatar()
        self.update()
        if not self._hover:
            self._timer.start(self.duration * 1000)

    # ---------------------------------------------------------- 位置
    def _screen(self):
        screens = QApplication.screens()
        idx = int(self.cfg.get("screen_index", 0) or 0)
        scr = screens[idx] if 0 <= idx < len(screens) else QApplication.primaryScreen()
        return scr.availableGeometry()

    def _at_top(self):
        """堆叠方向：有自定义位置时按它落在屏幕上下半区判断，否则看角落配置"""
        pos = self.cfg.get("toast_pos")
        scr = self._screen()
        if isinstance(pos, (list, tuple)) and len(pos) == 2:
            return int(pos[1]) < scr.top() + scr.height() / 2
        return str(self.cfg.get("toast_corner", "top_right")).startswith("top")

    def right_x(self):
        avail = self._screen()
        # 减去阴影留白，让卡片本体（不是窗口）距右边真的只有 4px
        return int(avail.right() - 4 - self.bw - M)

    def base_pos(self):
        """卡片左上角坐标：优先用拖动设置的 toast_pos，否则贴角落"""
        scr = self._screen()
        pos = self.cfg.get("toast_pos")
        if isinstance(pos, (list, tuple)) and len(pos) == 2:
            x = int(pos[0])
            y = int(pos[1])
            x = max(scr.left(), min(x, scr.right() - (self.bw + 2 * M)))
            y = max(scr.top(), min(y, scr.bottom() - self.total_h()))
            return x, y
        if self._at_top():
            return self.right_x(), scr.top() + 4 - M
        return self.right_x(), scr.bottom() - 4 - self.bh - M

    def total_h(self):
        return self.bh + 2 * M

    def move_to(self, y, animate=True, x=None):
        """按绝对坐标摆放（x 省略时沿用当前/默认横坐标）"""
        self._ty = int(y)
        if x is None:
            x = self._px if self._px is not None else self.base_pos()[0]
        self._px = int(x)
        target = QPoint(self._px, self._ty)
        if animate:
            self._slide(target)
        else:
            self.move(target)

    def _slide(self, target):
        self._from = self.pos()
        self._to = target
        self._anim.stop()
        self._anim.setDuration(260)
        self._anim.setStartValue(0.0)
        self._anim.setEndValue(1.0)
        self._anim.start()

    def _on_anim(self, v):
        v = float(v)
        x = self._from.x() + (self._to.x() - self._from.x()) * v
        y = self._from.y() + (self._to.y() - self._from.y()) * v
        self.move(int(x), int(y))
        self.setWindowOpacity(max(0.0, min(1.0, v)))
        self.update()

    def show_toast(self):
        bx, by = self.base_pos()
        if self._px is None:
            self._px = bx
        if self._ty is None:
            self._ty = by
        target = QPoint(int(self._px), int(self._ty))
        self.move(target + QPoint(46, 0))
        self.setWindowOpacity(0.0)
        self.show()
        self._slide(target)
        dbg("SHOW", self.data.get("contact"), "pos", self._px, self._ty)
        if not self._hover:
            self._timer.start(self.duration * 1000)

    def dismiss(self):
        if self._closing:
            return
        self._closing = True
        dbg("DISMISS", self.data.get("contact"))
        self._timer.stop()
        self._anim.stop()
        self._from = self.pos()
        self._to = self.pos() + QPoint(60, 0)
        self._anim.setDuration(200)
        self._anim.setStartValue(0.0)
        self._anim.setEndValue(1.0)
        self._anim.finished.connect(self._finish_close)
        self._anim.start()
        # 兜底：动画被打断（例如弹出模态窗口）时也保证关掉，不留在屏幕上
        QTimer.singleShot(450, self._force_close)

    def _force_close(self):
        if not self._closing:
            return
        try:
            if self.isVisible():
                self._finish_close()
        except RuntimeError:
            pass

    def _finish_close(self):
        try:
            self._anim.finished.disconnect()
        except Exception:
            pass
        try:
            self._anim.stop()
        except Exception:
            pass
        self.hide()
        if getattr(self, "_done", False):
            return
        self._done = True
        self.dismissed.emit(self)
        self.deleteLater()

    # ---------------------------------------------------------- 绘制
    def paintEvent(self, _):
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing, True)
        p.setRenderHint(QPainter.TextAntialiasing, True)
        p.setRenderHint(QPainter.SmoothPixmapTransform, True)

        body = QRectF(M, M, self.bw, self.bh)

        # 柔和阴影
        for i in range(M, 0, -1):
            sh = QPainterPath()
            sh.addRoundedRect(
                body.adjusted(-i * 0.5, -i * 0.2, i * 0.5, i * 0.7),
                self.radius + i * 0.4, self.radius + i * 0.4,
            )
            p.fillPath(sh, QColor(15, 15, 25, 6))

        card = QPainterPath()
        card.addRoundedRect(body, self.radius, self.radius)
        p.fillPath(card, C_BG)
        p.setPen(QPen(C_BORDER, 1.0))
        p.setBrush(Qt.NoBrush)
        p.drawPath(card)

        d = self.data
        contact = (d.get("contact") or "微信").strip()
        message = (d.get("message") or "").strip() or "[新消息]"
        time_str = d.get("time") or ""
        unread = int(d.get("unread", 0) or 0)

        pad = 14.0
        ax = body.left() + pad
        ay = body.top() + (self.bh - AVATAR) / 2.0
        self._draw_avatar(p, QRectF(ax, ay, AVATAR, AVATAR), contact)

        # 未读角标（微信红）
        if unread > 0:
            txt = str(unread) if unread < 100 else "99+"
            f = font(10, QFont.Bold)
            fm = QFontMetrics(f)
            bwd = max(18.0, fm.horizontalAdvance(txt) + 10.0)
            badge = QRectF(ax + AVATAR - bwd / 2 - 4, ay - 6, bwd, 18)
            p.setBrush(C_RED)
            p.setPen(QPen(QColor(255, 255, 255), 1.5))
            p.drawRoundedRect(badge, 9, 9)
            p.setPen(QColor(255, 255, 255))
            p.setFont(f)
            p.drawText(badge, Qt.AlignCenter, txt)

        tx = ax + AVATAR + 12
        right = body.right() - pad

        # 姓名
        p.setPen(C_NAME)
        p.setFont(font(15, QFont.DemiBold))
        fm = QFontMetrics(p.font())
        name_w = right - tx - 58
        p.drawText(
            QRectF(tx, body.top() + 20, name_w, 22),
            Qt.AlignVCenter | Qt.AlignLeft,
            fm.elidedText(contact, Qt.ElideRight, int(name_w)),
        )

        # 右侧：时间 / 悬停显示关闭
        if self._hover:
            p.setPen(QColor("#BFBFBF"))
            p.setFont(font(16))
            p.drawText(QRectF(right - 16, body.top() + 21, 16, 18), Qt.AlignCenter, "×")
        elif time_str:
            p.setPen(C_TIME)
            p.setFont(font(12))
            p.drawText(
                QRectF(right - 56, body.top() + 22, 56, 18),
                Qt.AlignRight | Qt.AlignVCenter, time_str,
            )

        # 消息预览
        p.setPen(C_MSG)
        p.setFont(font(13))
        self._draw_wrapped(p, message, tx, body.top() + 47, right - tx, 2)

    def _draw_avatar(self, p, rect, contact):
        path = QPainterPath()
        path.addRoundedRect(rect, self.avatar_radius, self.avatar_radius)
        p.save()
        p.setClipPath(path)
        if self._avatar and not self._avatar.isNull():
            pm = self._avatar.scaled(
                int(rect.width()), int(rect.height()),
                Qt.KeepAspectRatioByExpanding, Qt.SmoothTransformation,
            )
            p.drawPixmap(rect.topLeft(), pm)
        else:
            if contact in ("微信", "WeChat"):
                color = C_GREEN
            else:
                color = QColor(FALLBACK_COLORS[zlib.crc32(contact.encode()) % len(FALLBACK_COLORS)])
            p.fillRect(rect, color)
            p.setPen(QColor(255, 255, 255, 235))
            p.setFont(font(19, QFont.DemiBold))
            p.drawText(rect, Qt.AlignCenter, self._initial(contact))
        p.restore()

    def _draw_wrapped(self, p, text, x, y, w, max_lines):
        opt = QTextOption()
        opt.setWrapMode(QTextOption.WrapAtWordBoundaryOrAnywhere)

        def layout_of(s):
            lay = QTextLayout(s, p.font())
            lay.setTextOption(opt)
            lay.beginLayout()
            ls = []
            while len(ls) < max_lines:
                line = lay.createLine()
                if not line.isValid():
                    break
                line.setLineWidth(w)
                ls.append(line)
            lay.endLayout()
            return lay, ls

        layout, lines = layout_of(text)
        # 被截断时补省略号，再按缩短后的文本重排一次
        consumed = sum(line.textLength() for line in lines)
        if lines and consumed < len(text):
            cut = text[: max(0, consumed - 1)].rstrip()
            layout, lines = layout_of(cut + "…")

        line_h = QFontMetrics(p.font()).height() + 2
        for i, line in enumerate(lines):
            line.draw(p, QPoint(x, y + i * line_h))

    @staticmethod
    def _initial(contact):
        for ch in contact:
            if "\u4e00" <= ch <= "\u9fff":
                return ch
        for ch in contact:
            if ch.strip():
                return ch.upper()
        return "微"

    # ---------------------------------------------------------- 交互
    def enterEvent(self, e):
        self._hover = True
        self._timer.stop()
        self.update()
        super().enterEvent(e)

    def leaveEvent(self, e):
        self._hover = False
        if not self._closing:
            self._timer.start(self.duration * 1000)
        self.update()
        super().leaveEvent(e)

    def mousePressEvent(self, e):
        if e.button() == Qt.LeftButton:
            pos = e.position()
            if self._hover and pos.x() >= self.bw + M - 24 and pos.y() <= M + 40:
                self.dismiss()
                return
            self.activated.emit(dict(self.data))
            self.dismiss()
        super().mousePressEvent(e)

    def contextMenuEvent(self, e):
        menu = QMenu()
        menu.setStyleSheet(
            "QMenu{background:#FFFFFF;color:#191919;border:1px solid #E6E6E6;padding:6px;}"
            "QMenu::item{padding:6px 22px;border-radius:4px;}"
            "QMenu::item:selected{background:#F2F2F2;}"
        )
        a_open = menu.addAction("打开微信")
        a_pause = menu.addAction("暂停通知 30 分钟")
        menu.addSeparator()
        a_quit = menu.addAction("退出")
        act = menu.exec(QCursor.pos())
        if act == a_open:
            self.activated.emit(dict(self.data))
            self.dismiss()
        elif act == a_pause:
            self.pause_requested.emit(1800)
            self.dismiss()
        elif act == a_quit:
            self.quit_requested.emit()


class PreviewToast(Toast):
    """设置界面里用的常驻预览卡：不自动消失，可直接拖动来设定弹出位置"""

    moved = Signal(int, int)      # 拖动结束后的左上角坐标

    def __init__(self, cfg, data):
        super().__init__(cfg, data)
        self.duration = 10 ** 6       # 实质不自动关闭
        self.setCursor(Qt.SizeAllCursor)
        self.setWindowTitle("WeChatToastPreview")
        self.setToolTip("拖到想要的位置后松手")
        self._drag = None
        self._moved_after = False

    # 常驻：任何会启动计时的地方都压掉
    def _start_timer(self, *_):
        pass

    def enterEvent(self, e):
        self._hover = True
        self.update()

    def leaveEvent(self, e):
        self._hover = False
        self.update()

    def mousePressEvent(self, e):
        if e.button() == Qt.LeftButton:
            self._drag = e.globalPosition().toPoint() - self.pos()
            self._moved_after = False
            e.accept()
            return
        e.ignore()

    def mouseMoveEvent(self, e):
        if self._drag is None:
            return
        p = e.globalPosition().toPoint() - self._drag
        scr = self._screen()
        # 允许拖到任意位置，但别整个丢到屏幕外
        x = max(scr.left() - 20, min(p.x(), scr.right() - 60))
        y = max(scr.top() - 20, min(p.y(), scr.bottom() - 40))
        self.move(x, y)
        self._moved_after = True

    def mouseReleaseEvent(self, e):
        if self._drag is None:
            return
        self._drag = None
        e.accept()
        if self._moved_after:
            self.moved.emit(self.x(), self.y())

    def contextMenuEvent(self, e):
        e.ignore()

    def show_preview(self):
        x, y = self.base_pos()
        self._px, self._ty = x, y
        self.move(x, y)
        self.show()
        self.setWindowOpacity(1.0)
        self.raise_()


class ToastCenter(QObject):
    open_chat = Signal(dict)
    open_wechat = Signal()
    request_pause = Signal(int)
    request_resume = Signal()
    request_settings = Signal()
    request_quit = Signal()

    def __init__(self, cfg):
        super().__init__()
        self.cfg = cfg
        self.toasts = []
        self.pending = []          # 超过「最多同时显示」时排队，等前面自然消失再上
        self.last_data = None

    def _limit(self):
        return max(1, int(self.cfg.get("toast_max_stack", 4)))

    def _active(self):
        return [t for t in self.toasts if not t._closing]

    def push_message(self, data):
        self.last_data = dict(data)
        # 每条消息都单独占一张卡（同一个人连发也各自停满自己的时长，
        # 不会被后来的消息顶掉）
        # 已经在显示的数量到顶了：排队，不抢掉正在显示的卡（否则它的停留时间就废了）
        if len(self._active()) >= self._limit():
            self.pending.append(dict(data))
            if len(self.pending) > self._limit() * 3:
                self.pending.pop(0)      # 积压太多就丢掉最旧的，别无限堆
            return
        self._spawn(data)

    def _spawn(self, data):
        t = Toast(self.cfg, data)
        t.activated.connect(self.open_chat)
        t.dismissed.connect(self._on_dismissed)
        t.pause_requested.connect(self.request_pause)
        t.quit_requested.connect(self.request_quit)
        self.toasts.append(t)
        self._place()
        t.show_toast()
        self._relayout()

    def _drain(self):
        """前面有空位了，把排队的消息依次放出来"""
        while self.pending:
            if len(self._active()) >= self._limit():
                break
            self._spawn(self.pending.pop(0))

    def _on_dismissed(self, toast):
        if toast in self.toasts:
            self.toasts.remove(toast)
        self._relayout()
        self._drain()

    def _trim(self):
        limit = self._limit()
        while len(self.toasts) > limit:
            old = self.toasts[0]
            old.dismiss()
            self.toasts.remove(old)

    def _at_top(self):
        """堆叠方向：自定义位置落在屏幕上半区就往上堆，否则看角落配置"""
        screens = QApplication.screens()
        idx = int(self.cfg.get("screen_index", 0) or 0)
        scr = screens[idx] if 0 <= idx < len(screens) else QApplication.primaryScreen()
        avail = scr.availableGeometry()
        pos = self.cfg.get("toast_pos")
        if isinstance(pos, (list, tuple)) and len(pos) == 2:
            return int(pos[1]) < avail.top() + avail.height() / 2
        return str(self.cfg.get("toast_corner", "top_right")).startswith("top")

    def _place(self):
        """按配置贴右上角（自上而下）或右下角（自下而上）堆叠

        间距按「卡片本体」算：窗口比卡片高 2*M（阴影留白），
        只有用 bh 步进，看到的缝隙才等于设置的间距。
        """
        at_top = self._at_top()
        gap = max(0, int(self.cfg.get("toast_gap", 6) or 0))
        seq = self.toasts if at_top else list(reversed(self.toasts))
        cur = None
        for t in seq:
            if t._closing:
                continue
            if cur is None:
                bx, by = t.base_pos()
                # 上堆：游标是卡片体顶边；下堆：游标是卡片体底边
                cur = (by + M) if at_top else (by + M + t.bh)
            t._px = int(bx)
            if at_top:
                t._ty = int(cur - M)
                cur += t.bh + gap
            else:
                t._ty = int(cur - t.bh - M)
                cur -= t.bh + gap

    def _relayout(self):
        for t in self.toasts:
            if not t._closing and t._ty is not None:
                t.move_to(t._ty)

    def set_stats(self, stats):
        pass

    def set_paused(self, paused):
        if paused:
            for t in list(self.toasts):
                t.dismiss()

    def notify_paused(self):
        self.push_message(
            {"contact": "微信提醒", "message": "已暂停通知 30 分钟", "time": "", "unread": 0}
        )
