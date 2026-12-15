# -*- coding: utf-8 -*-
"""生成图标：深黑圆角底 + 新消息「1」气泡

主图标：黑底 + 红底白字 1（沿用红色角标，只把底换成黑色）
另出两种备选对比图，方便挑选。
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"
ASSETS.mkdir(exist_ok=True)

BG_BLACK = (142, 146, 152, 255)       # #8E9298 中性灰底
BADGE_RED = (250, 81, 81, 255)        # #FA5151
WECHAT_GREEN = (7, 193, 96, 255)      # #07C160
WHITE = (255, 255, 255, 255)
BLACK_TXT = (22, 22, 24, 255)

SIZE = 1024
SS = 2


def load_font(px):
    for name in ("msyhbd.ttc", "msyh.ttc", "segoeuib.ttf", "arialbd.ttf"):
        try:
            return ImageFont.truetype(name, px)
        except Exception:
            continue
    return ImageFont.load_default()


def draw_icon(size=SIZE, bg=BG_BLACK, badge=BADGE_RED, num=WHITE, ring=None):
    s = size * SS
    im = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)

    radius = int(s * 0.225)
    d.rounded_rectangle((0, 0, s - 1, s - 1), radius=radius, fill=bg)

    r = int(s * 0.255)
    cx, cy = int(s * 0.5), int(s * 0.5)
    if ring:
        g = s * 0.018
        d.ellipse((cx - r - g, cy - r - g, cx + r + g, cy + r + g), fill=ring)
    d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=badge)

    f = load_font(int(r * 1.35))
    text = "1"
    box = d.textbbox((0, 0), text, font=f)
    tw, th = box[2] - box[0], box[3] - box[1]
    d.text((cx - tw / 2 - box[0], cy - th / 2 - box[1]), text, font=f, fill=num)

    return im.resize((size, size), Image.LANCZOS)


VARIANTS = {
    "A-黑底红1": dict(bg=BG_BLACK, badge=BADGE_RED, num=WHITE),
    "B-黑底白圆黑1": dict(bg=BG_BLACK, badge=WHITE, num=BLACK_TXT),
    "C-黑底绿圆白1": dict(bg=BG_BLACK, badge=WECHAT_GREEN, num=WHITE),
}


def main():
    big = draw_icon(**VARIANTS["A-黑底红1"])
    big.save(ASSETS / "icon.png")
    sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
    big.save(ASSETS / "icon.ico", sizes=[(x, x) for x in sizes])
    print("已写入 icon.png / icon.ico", sizes)

    shots = ROOT / "screenshots"
    shots.mkdir(exist_ok=True)
    big.save(shots / "图标-新黑底.png")

    # 三版对比（含托盘实际大小）
    cell = 300
    pad = 24
    cols = len(VARIANTS)
    canvas = Image.new("RGB", (cols * cell + pad, cell + pad * 2 + 70), (245, 246, 248))
    dd = ImageDraw.Draw(canvas)
    f = load_font(22)
    for i, (name, kw) in enumerate(VARIANTS.items()):
        ic = draw_icon(256, **kw)
        x = pad // 2 + i * cell + (cell - pad - 200) // 2
        canvas.paste(ic.resize((200, 200), Image.LANCZOS), (x, pad), ic.resize((200, 200), Image.LANCZOS))
        small = ic.resize((32, 32), Image.LANCZOS)
        canvas.paste(small, (x + 84, pad + 210), small)
        dd.text((x + 20, pad + 250), name, font=f, fill=(40, 40, 44))
    canvas.save(shots / "图标-候选.png")
    print("对比图已保存")


if __name__ == "__main__":
    main()