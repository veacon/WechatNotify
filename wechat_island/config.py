# -*- coding: utf-8 -*-
"""配置与路径管理"""
import json
import os
import sys
from pathlib import Path

APP_TITLE = "微信通知"
APP_ID = "WeChatIsland"


def resource_path(*parts) -> Path:
    """兼容 PyInstaller 单文件模式下的资源定位"""
    base = getattr(sys, "_MEIPASS", None)
    if base:
        return Path(base).joinpath(*parts)
    return Path(__file__).resolve().parent.joinpath(*parts)


def data_dir() -> Path:
    base = os.environ.get("APPDATA") or str(Path.home())
    d = Path(base) / APP_ID
    d.mkdir(parents=True, exist_ok=True)
    return d


CONFIG_PATH = data_dir() / "config.json"
LOG_PATH = data_dir() / "island.log"

DEFAULTS = {
    "poll_interval": 1.0,
    # 通知浮层位置：默认右上角；拖动预览卡后写入具体坐标 [x, y]
    "toast_pos": None,
    "toast_corner": "top_right",
    "toast_width": 360,
    "toast_height": 96,
    "toast_radius": 10,
    "toast_avatar_radius": 6,
    "toast_duration": 5,
    "toast_max_stack": 4,
    # 多条同时显示时卡片之间的垂直间距（按卡片本体算，不含阴影留白）
    "toast_gap": 6,
    "screen_index": 0,
    # 提示音以微信自己为准，本程序不额外发声
    "sound": False,
    "autostart": True,
    "ignore_keywords": ["服务号", "订阅号", "公众号", "微信团队", "微信支付", "折叠的聊天"],
    "max_queue": 6,
    # 群聊不提醒（微信会话项没有群聊标识，靠「发送者: 」前缀识别并记住）
    "ignore_groups": True,
    # 开了「消息免打扰」的会话不提醒（含有人@我）
    "ignore_muted": True,
    # 点击弹窗时只唤出微信界面（已取消「跳转到指定会话」）
    # 临时把微信 Qt 无障碍开关写成 1，让控件树物化（读得到联系人+内容）。
    # 非官方手段，会改微信进程内存里的 1 个字节，退出时恢复。
    "wake_accessibility": True,
    # 任务栏闪烁兜底：无障碍读不到（如微信收进托盘）时，仍提示「微信有新消息」
    "flash_fallback": True,
}


class Config:
    def __init__(self, path: Path = CONFIG_PATH):
        self.path = path
        self.data = dict(DEFAULTS)
        self._existed = self.path.exists()
        self.load()
        if not self._existed:
            self.save()

    def load(self):
        try:
            if self.path.exists():
                raw = json.loads(self.path.read_text(encoding="utf-8"))
                if isinstance(raw, dict):
                    self.data.update(raw)
        except Exception:
            pass
        return self.data

    def save(self):
        try:
            self.path.write_text(
                json.dumps(self.data, ensure_ascii=False, indent=2), encoding="utf-8"
            )
        except Exception:
            pass

    def __getitem__(self, k):
        return self.data.get(k, DEFAULTS.get(k))

    def get(self, k, default=None):
        return self.data.get(k, DEFAULTS.get(k, default))

    def __setitem__(self, k, v):
        self.data[k] = v

    def should_ignore(self, contact: str) -> bool:
        name = (contact or "").strip()
        for kw in self.get("ignore_keywords") or []:
            if kw and kw in name:
                return True
        return False
