# -*- coding: utf-8 -*-
"""离屏渲染设置界面（含右侧内嵌预览），用于检查排版"""
import sys

from PySide6.QtCore import QTimer
from PySide6.QtWidgets import QApplication

from wechat_island.config import Config
from wechat_island.settings import SettingsDialog


def main():
    app = QApplication(sys.argv)
    cfg = Config()
    dlg = SettingsDialog(cfg)
    dlg.show()

    def shot():
        pm = dlg.grab()
        out = r"C:\Users\Administrator\DoubaoWork\chats\2026-12-11\new-chat-4\wechat-island\screenshots\设置-内嵌预览.png"
        pm.save(out)
        print("已保存", pm.size())
        app.quit()

    QTimer.singleShot(1500, shot)
    app.exec()


if __name__ == "__main__":
    main()