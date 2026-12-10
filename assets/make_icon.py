"""Draws the program icon: a terminal window with a prompt and an "SSH" badge.

Writes assets/icon.ico (16..256 px, used for the exe through build.rs) and
assets/icon.png (256 px, used for the window icon in main.rs).
Run from app/:  python assets/make_icon.py
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
SS = 4  # supersampling

FRAME = (58, 58, 58, 255)
BODY = (28, 28, 28, 255)
BAR = (45, 45, 45, 255)
ACCENT = (255, 131, 0, 255)
TEXT = (235, 235, 235, 255)
DOT = (110, 110, 110, 255)


def font(name, px):
    try:
        return ImageFont.truetype(name, px)
    except OSError:
        return ImageFont.load_default()


def draw(size):
    s = size * SS
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    small = size < 32

    m = round(s * (0.03 if small else 0.05))
    r = round(s * 0.14)
    box = (m, m, s - m, s - m)
    w = s - 2 * m
    d.rounded_rectangle(box, r, fill=BODY, outline=FRAME, width=max(SS, round(s * 0.025)))

    # title bar
    bar_h = round(w * (0.20 if small else 0.18))
    d.rounded_rectangle((m, m, s - m, m + bar_h + r), r, fill=BAR)
    d.rectangle((m, m + bar_h, s - m, m + bar_h + r), fill=BODY)
    d.line((m, m + bar_h, s - m, m + bar_h), fill=FRAME, width=max(SS, round(s * 0.012)))
    if not small:
        dr = round(w * 0.035)
        cy = m + bar_h // 2
        for i, col in enumerate((ACCENT, DOT, DOT)):
            cx = m + round(w * 0.11) + i * round(w * 0.10)
            d.ellipse((cx - dr, cy - dr, cx + dr, cy + dr), fill=col)

    # prompt ">_"
    top = m + bar_h
    lw = max(2 * SS, round(s * (0.075 if small else 0.06)))
    px = m + round(w * (0.16 if small else 0.13))
    py = top + round(w * (0.16 if small else 0.12))
    ch = round(w * (0.24 if small else 0.20))
    d.line((px, py, px + ch * 0.6, py + ch / 2, px, py + ch), fill=ACCENT, width=lw, joint="curve")
    ux = px + round(ch * 0.85)
    d.line((ux, py + ch, ux + round(ch * 0.75), py + ch), fill=TEXT, width=lw)

    # "SSH" badge
    if small:
        # too small for letters: an accent strip along the bottom says "remote"
        bh = round(w * 0.16)
        d.rounded_rectangle((px, s - m - round(w * 0.12) - bh, s - m - round(w * 0.12), s - m - round(w * 0.12)),
                            round(bh / 2), fill=ACCENT)
    else:
        f = font("C:/Windows/Fonts/segoeuib.ttf", round(w * 0.27))
        label = "SSH"
        l, t, rr, b = d.textbbox((0, 0), label, font=f)
        tw, th = rr - l, b - t
        padx, pady = round(w * 0.06), round(w * 0.045)
        bx1 = s - m - round(w * 0.08)
        by1 = s - m - round(w * 0.08)
        bx0 = bx1 - tw - 2 * padx
        by0 = by1 - th - 2 * pady
        d.rounded_rectangle((bx0, by0, bx1, by1), round(w * 0.06), fill=ACCENT)
        d.text((bx0 + padx - l, by0 + pady - t), label, font=f, fill=(20, 20, 20, 255))

    return img.resize((size, size), Image.LANCZOS)


def main():
    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    frames = [draw(n) for n in sizes]
    frames[-1].save(HERE / "icon.ico", sizes=[(n, n) for n in sizes], append_images=frames[:-1])
    frames[-1].save(HERE / "icon.png")
    preview = Image.new("RGBA", (sum(sizes) + 10 * len(sizes), 256), (240, 240, 240, 255))
    x = 0
    for f in frames:
        preview.paste(f, (x, 256 - f.height), f)
        x += f.width + 10
    preview.save(HERE.parent / "shots" / "icon_preview.png")


if __name__ == "__main__":
    main()
