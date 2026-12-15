# -*- coding: utf-8 -*-
"""确定性验证：群聊 / 免打扰 / 忽略名单的过滤规则"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from wechat_island.watcher import parse_cell, should_notify


class FakeCfg:
    def __init__(self, **kw):
        self.data = {
            "ignore_keywords": ["服务号", "订阅号", "公众号", "微信团队", "微信支付", "折叠的聊天"],
            "ignore_groups": True,
            "ignore_muted": True,
        }
        self.data.update(kw)

    def get(self, k, d=None):
        return self.data.get(k, d)

    def should_ignore(self, contact):
        name = (contact or "").strip()
        return any(kw and kw in name for kw in self.data["ignore_keywords"])


def row(raw, index=0):
    d = parse_cell(raw)
    d["index"] = index
    return d


CASES = [
    # (会话原始文本, 期望是否提醒, 已识别群集合, 说明)
    ("Z李温馨\n那挺近的\n星期五\n", True, set(), "普通私聊"),
    ("2026湖南文润工作群\n[1条] \n文润富哥: 好的\n09:00\n消息免打扰\n", False, set(), "免打扰群"),
    ("瓜\n就是冷\n08:49\n消息免打扰\n", False, set(), "免打扰群（无发送者前缀）"),
    ("4403\n有些人扛不住冷买秋裤了\n昨天 17:52\n消息免打扰\n", False, set(), "免打扰会话"),
    ("技术群\n张三: 收到\n昨天 09:12\n", True, set(), "首次出现：此刻还未学习进 groups"),
    ("技术群\n张三: 收到\n昨天 09:12\n", False, {"技术群"}, "已学习后：filter 拦掉"),
    ("项目组A\n张三: 收到\n昨天 09:12\n", False, {"项目组A"}, "已记住的群"),
    ("文润夏宇\n注意: 下午三点开会\n昨天 17:20\n", True, set(), "私聊正文有冒号，不能误判"),
    ("张忠宝\n还没下班呀\n昨天 18:47\n", True, set(), "普通私聊2"),
    ("公众号\n请叫我卡哥: 100多的89代品牌SFF主机\n08:56\n", False, set(), "公众号走忽略名单"),
]


def main():
    ok = 0
    for raw, expect, groups, note in CASES:
        r = row(raw)
        got = should_notify(FakeCfg(), r, groups)
        good = got == expect
        ok += good
        print(f"{'✓' if good else '✗'} {r['contact'][:14]:<16} 提醒={got!s:<5} 期望={expect!s:<5} {note}")
    print(f"\n通过 {ok}/{len(CASES)}")


if __name__ == "__main__":
    main()