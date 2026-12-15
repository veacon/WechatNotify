# -*- coding: utf-8 -*-
"""设置界面：停留时间、卡片尺寸、间距、圆角、拖动定位、提醒范围

- 全部改动**即时生效**，没有保存/取消按钮；关掉窗口就是完成
- 数值用「− / +」按钮调，不用难看的上下小箭头
- 打开设置时屏幕上有一张**常驻预览卡**（就是真实弹窗的样子），
  直接拖动它即可设定通知位置，改参数会实时重绘它
"""
import time

from PySide6.QtCore import Qt, QTimer
from PySide6.QtWidgets import (
    QAbstractSpinBox,
    QCheckBox,
    QDialog,
    QFormLayout,
    QGroupBox,
    QHBoxLayout,
    QLabel,
    QPushButton,
    QSpinBox,
    QVBoxLayout,
    QWidget,
)

FIELDS = {
    "toast_duration": ("停留时间", 1, 60, " 秒"),
    "toast_width": ("卡片长度", 280, 560, " px"),
    "toast_height": ("卡片高度", 64, 160, " px"),
    "toast_radius": ("卡片圆角", 0, 28, " px"),
    "toast_avatar_radius": ("头像圆角", 0, 24, " px"),
    "toast_max_stack": ("最多同时显示", 1, 6, " 条"),
    "toast_gap": ("多条之间间距", 0, 40, " px"),
}

SAMPLE = {
    "contact": "veacon/WechatNotify",
    "message": "Github点个小星星，需要你的支持",
    "time": "",
    "unread": 1,
}

BTN_QSS = """
QPushButton{background:#F2F3F5;border:none;border-radius:6px;color:#3A3A3F;
            font-size:15px;font-weight:600;}
QPushButton:hover{background:#E7E9EC;}
QPushButton:pressed{background:#DCDEE2;}
"""

SPIN_QSS = """
QSpinBox{border:1px solid #E3E4E8;border-radius:6px;background:#FFFFFF;
         padding:2px 4px;color:#191919;}
"""


class SettingsDialog(QDialog):
    def __init__(self, cfg, icon=None, on_autostart=None, on_test_multi=None, parent=None):
        super().__init__(parent)
        self.cfg = cfg
        self._on_autostart = on_autostart
        self._on_test_multi = on_test_multi
        self._preview = None
        self._loading = True
        self._dragged = False

        self.setWindowTitle("微信通知 · 设置")
        self.setWindowModality(Qt.NonModal)
        self.setWindowFlag(Qt.WindowContextHelpButtonHint, False)
        if icon is not None and not icon.isNull():
            self.setWindowIcon(icon)

        root = QVBoxLayout(self)
        root.setContentsMargins(14, 12, 14, 10)
        root.setSpacing(9)

        # ---- 外观
        box_look = QGroupBox("弹窗外观")
        form = QFormLayout(box_look)
        form.setContentsMargins(10, 14, 10, 10)
        form.setLabelAlignment(Qt.AlignRight | Qt.AlignVCenter)
        form.setHorizontalSpacing(10)
        form.setVerticalSpacing(6)

        self.sp = {}
        for key, (label, lo, hi, unit) in FIELDS.items():
            form.addRow(label, self._make_stepper(key, lo, hi, unit))

        # 位置：拖动预览卡得到
        pos_row = QHBoxLayout()
        pos_row.setSpacing(6)
        self.lbl_pos = QLabel()
        self.lbl_pos.setStyleSheet("color:#5A5A5F;")
        pos_row.addWidget(self.lbl_pos, 1)
        btn_reset = QPushButton("重置")
        btn_reset.setToolTip("重置到屏幕右上角")
        btn_reset.setFixedHeight(24)
        btn_reset.clicked.connect(self._reset_pos)
        pos_row.addWidget(btn_reset)
        wrap = QVBoxLayout()
        wrap.setSpacing(3)
        wrap.addLayout(pos_row)
        tip = QLabel("屏幕上的预览卡可直接拖动，松手即生效")
        tip.setStyleSheet("color:#8A8A8F;font-size:12px;")
        wrap.addWidget(tip)
        form.addRow("弹出位置", wrap)

        # 测试：一次弹出多条
        test_row = QHBoxLayout()
        test_row.setSpacing(8)
        self.btn_multi = QPushButton("发送 3 条测试消息")
        self.btn_multi.setToolTip("按当前参数连续弹出 3 条，检查堆叠与间距")
        self.btn_multi.clicked.connect(self._test_multi)
        test_row.addWidget(self.btn_multi)
        test_row.addStretch(1)
        form.addRow("测试效果", test_row)

        root.addWidget(box_look)

        # ---- 提醒范围
        box_scope = QGroupBox("提醒范围")
        v = QVBoxLayout(box_scope)
        v.setContentsMargins(10, 14, 10, 10)
        v.setSpacing(5)
        self.ck_groups = QCheckBox("不提醒群聊")
        self.ck_groups.setChecked(bool(self.cfg.get("ignore_groups", True)))
        self.ck_groups.setToolTip(
            "微信会话项没有群聊标识，程序靠「发送者: 内容」前缀识别，\n"
            "识别到的群会记进 known_groups.json，之后不再提醒。"
        )
        self.ck_groups.toggled.connect(self._apply_live)
        v.addWidget(self.ck_groups)

        self.ck_muted = QCheckBox("不提醒「消息免打扰」的会话")
        self.ck_muted.setChecked(bool(self.cfg.get("ignore_muted", True)))
        self.ck_muted.toggled.connect(self._apply_live)
        v.addWidget(self.ck_muted)

        root.addWidget(box_scope)

        # ---- 其它
        box_misc = QGroupBox("其它")
        v2 = QVBoxLayout(box_misc)
        v2.setContentsMargins(10, 14, 10, 10)
        self.ck_auto = QCheckBox("开机自动启动")
        self.ck_auto.setChecked(bool(self.cfg.get("autostart", True)))
        self.ck_auto.toggled.connect(self._apply_live)
        v2.addWidget(self.ck_auto)
        root.addWidget(box_misc)

        hint = QLabel("改动即时生效，关掉这个窗口就行。")
        hint.setStyleSheet("color:#8A8A8F;font-size:12px;")
        root.addWidget(hint)

        self._rebuild_timer = QTimer(self)
        self._rebuild_timer.setSingleShot(True)
        self._rebuild_timer.timeout.connect(self._rebuild_preview)

        self._loading = False
        self._update_pos_label()
        self.adjustSize()

    # ---------------------------------------------------------- 数值行
    def _make_stepper(self, key, lo, hi, unit):
        row = QWidget()
        h = QHBoxLayout(row)
        h.setContentsMargins(0, 0, 0, 0)
        h.setSpacing(5)

        minus = QPushButton("−")
        minus.setFixedSize(26, 24)
        minus.setStyleSheet(BTN_QSS)
        minus.setCursor(Qt.PointingHandCursor)

        sb = QSpinBox()
        sb.setRange(lo, hi)
        sb.setSuffix(unit)
        sb.setValue(int(self.cfg.get(key, lo) or lo))
        sb.setButtonSymbols(QAbstractSpinBox.NoButtons)
        sb.setAlignment(Qt.AlignCenter)
        sb.setFixedWidth(86)
        sb.setFixedHeight(24)
        sb.setStyleSheet(SPIN_QSS)

        plus = QPushButton("+")
        plus.setFixedSize(26, 24)
        plus.setStyleSheet(BTN_QSS)
        plus.setCursor(Qt.PointingHandCursor)

        minus.clicked.connect(sb.stepDown)
        plus.clicked.connect(sb.stepUp)
        sb.valueChanged.connect(self._on_value_changed)

        h.addWidget(minus)
        h.addWidget(sb)
        h.addWidget(plus)
        h.addStretch(1)
        self.sp[key] = sb
        return row

    def _on_value_changed(self, *_):
        if self._loading:
            return
        self._apply_live()
        self._rebuild_timer.start(160)

    def _apply_live(self, *_):
        if self._loading:
            return
        self._collect()
        self.cfg.save()
        if self._on_autostart:
            self._on_autostart(bool(self.cfg.get("autostart", True)))

    def _collect(self):
        for key, sb in self.sp.items():
            self.cfg[key] = int(sb.value())
        self.cfg["ignore_groups"] = bool(self.ck_groups.isChecked())
        self.cfg["ignore_muted"] = bool(self.ck_muted.isChecked())
        self.cfg["autostart"] = bool(self.ck_auto.isChecked())

    # ---------------------------------------------------------- 预览卡
    def showEvent(self, e):
        super().showEvent(e)
        if self._preview is None:
            QTimer.singleShot(60, self._rebuild_preview)

    def _rebuild_preview(self):
        from .toast import PreviewToast

        old = self._preview
        pos = None
        if old is not None and self._dragged:
            pos = (old.x(), old.y())
        self._destroy_preview()
        t = PreviewToast(self.cfg, dict(SAMPLE, time=time.strftime("%H:%M")))
        t.moved.connect(self._on_preview_moved)
        if pos is not None:
            self.cfg["toast_pos"] = [int(pos[0]), int(pos[1])]
            self.cfg.save()
        t.show_preview()
        self._preview = t
        self._update_pos_label()
        self.raise_()
        self.activateWindow()

    def _destroy_preview(self):
        if self._preview is None:
            return
        try:
            self._preview.hide()
            self._preview.deleteLater()
        except RuntimeError:
            pass
        self._preview = None

    def _on_preview_moved(self, x, y):
        self._dragged = True
        self.cfg["toast_pos"] = [int(x), int(y)]
        self.cfg.save()
        self._update_pos_label()

    def _reset_pos(self):
        self._dragged = False
        self.cfg["toast_pos"] = None
        self.cfg["toast_corner"] = "top_right"
        self.cfg.save()
        self._destroy_preview()
        self._rebuild_preview()

    def _update_pos_label(self):
        pos = self.cfg.get("toast_pos")
        if isinstance(pos, (list, tuple)) and len(pos) == 2:
            self.lbl_pos.setText(f"位置：x={int(pos[0])}, y={int(pos[1])}")
        else:
            corner = "右下角" if str(self.cfg.get("toast_corner", "")).startswith("bottom") else "右上角"
            self.lbl_pos.setText(f"屏幕{corner}（拖预览卡可改）")

    # ---------------------------------------------------------- 动作
    def _test_multi(self):
        self._apply_live()
        self.btn_multi.setEnabled(False)
        QTimer.singleShot(1600, lambda: self.btn_multi.setEnabled(True))
        if self._on_test_multi:
            self._on_test_multi(3)

    def closeEvent(self, e):
        self._destroy_preview()
        try:
            self.cfg.save()
        except Exception:
            pass
        super().closeEvent(e)