# -*- coding: utf-8 -*-
"""验证「同一条消息不会被反复提醒」的判定逻辑"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from wechat_island.watcher import is_fresh

BASE = {"contact": "南华杜美琳", "index": 0, "unread": 1, "muted": False,
        "draft": False, "sender": None, "time": "10:07",
        "message": "嗯嗯  型"}


def row(**kw):
    r = dict(BASE)
    r.update(kw)
    return r


def run(name, seq, expect):
    """seq: [(row, 距今秒数)]，返回实际提醒序列，与 expect 比对"""
    prev = None
    last = -99.0
    fired = []
    for i, (r, dt) in enumerate(seq):
        now = 1000.0 + dt
        if is_fresh(r, prev, last, now):
            fired.append(i)
            last = now
        prev = r
    ok = fired == expect
    print(f"[{'OK' if ok else 'FAIL'}] {name}: 触发轮次={fired} 期望={expect}")
    return ok


def main():
    ok = True
    # 1. 首次读到未读会话：提醒一次
    ok &= run("首次读到未读", [(row(), 0)], [0])

    # 2. 同一内容被反复读到（红点抖动 1→0→1→1）：只第一次提醒
    ok &= run("红点抖动不重复",
              [(row(unread=1), 0), (row(unread=0), 1), (row(unread=1), 2),
               (row(unread=1), 3), (row(unread=0), 4), (row(unread=1), 300)],
              [0])

    # 3. 换了内容：再提醒
    ok &= run("内容变化提醒",
              [(row(unread=1), 0), (row(unread=1, message="在吗", time="10:09"), 5)],
              [0, 1])

    # 4. 同内容连发（unread 1→2，预览不变）：提醒
    ok &= run("同内容连发靠未读累加",
              [(row(unread=1), 0), (row(unread=2), 6)],
              [0, 1])

    # 5. 已读之后又来同内容（0→1，内容不变）：真实新消息该提醒吗？
    #    微信会把预览时间也刷新，这里按「时间变了」认出来
    ok &= run("已读后再来（时间变）",
              [(row(unread=0), 0), (row(unread=1, time="10:12"), 9)],
              [1])

    # 6. 1 秒内连弹两轮（真实抖动）：只弹一次
    ok &= run("1.2 秒冷却",
              [(row(unread=1), 0), (row(unread=1, message="新内容", time="10:13"), 0.5)],
              [0])

    print("全部通过" if ok else "有失败项")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())