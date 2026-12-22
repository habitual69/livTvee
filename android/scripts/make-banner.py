"""Draws the Android TV launcher banner (16:9) and the legacy launcher icons.

The mark matches the desktop app icon (assets/icon): a dark tile, a blue TV and a red live dot.
Run from the repo root:  python android/scripts/make-banner.py   (needs Pillow)
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

RES = Path(__file__).resolve().parents[1] / "app" / "src" / "main" / "res"
FONT = RES / "font" / "inter_bold.ttf"
BLUE = (64, 156, 255)
RED = (255, 69, 58)
TILE = (28, 29, 38)
SS = 4  # supersampling for smooth edges


def tv_mark(d: ImageDraw.ImageDraw, cx: float, cy: float, s: float) -> None:
    """The TV glyph centred on (cx, cy), `s` wide."""
    w = s * 0.12  # stroke
    bw, bh = s, s * 0.70
    top = cy - bh * 0.5 + s * 0.12
    d.rounded_rectangle([cx - bw / 2, top, cx + bw / 2, top + bh], radius=s * 0.17, outline=BLUE, width=round(w))
    for sx in (-1, 1):  # antennae
        d.line([(cx + sx * s * 0.21, top - s * 0.25), (cx, top - s * 0.03)], fill=BLUE, width=round(w))
        ex, ey = cx + sx * s * 0.21, top - s * 0.25
        d.ellipse([ex - w / 2, ey - w / 2, ex + w / 2, ey + w / 2], fill=BLUE)
    r = s * 0.10
    dy = top + bh * 0.5
    d.ellipse([cx - r, dy - r, cx + r, dy + r], fill=RED)


def tile(size: int) -> Image.Image:
    """The app icon: the mark on a rounded dark tile, darker in its lower half."""
    S = size * SS
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    rad = S * 0.24
    d.rounded_rectangle([0, 0, S - 1, S - 1], radius=rad, fill=TILE)
    shade = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(shade).rounded_rectangle([0, 0, S - 1, S - 1], radius=rad, fill=(0, 0, 0, 70))
    shade.paste((0, 0, 0, 0), (0, 0, S, S // 2))
    img = Image.alpha_composite(img, shade)
    tv_mark(ImageDraw.Draw(img), S / 2, S / 2, S * 0.56)
    return img.resize((size, size), Image.LANCZOS)


def banner(w: int, h: int) -> Image.Image:
    W, H = w * SS, h * SS
    # A dark left-to-right base, then a soft blue glow behind the mark, as on the desktop backdrops.
    base = Image.linear_gradient("L").rotate(90).resize((W, H))
    img = Image.composite(Image.new("RGB", (W, H), (12, 12, 16)), Image.new("RGB", (W, H), (30, 36, 51)), base)
    glow = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    ImageDraw.Draw(glow).ellipse([W * 0.02, -H * 0.2, W * 0.55, H * 1.2], fill=(30, 78, 150, 120))
    glow = glow.filter(ImageFilter.GaussianBlur(H * 0.22))
    img = Image.alpha_composite(img.convert("RGBA"), glow)

    t = round(H * 0.50)
    ic = tile(t // SS * SS if t % SS == 0 else t).resize((t, t), Image.LANCZOS)
    x0 = round(W * 0.09)
    img.alpha_composite(ic, (x0, (H - t) // 2))

    d = ImageDraw.Draw(img)
    font = ImageFont.truetype(str(FONT), round(H * 0.25))
    text = "livTvee"
    tb = d.textbbox((0, 0), text, font=font)
    tx = x0 + t + round(W * 0.055)
    ty = (H - (tb[3] - tb[1])) / 2 - tb[1]
    d.text((tx, ty), text, font=font, fill=(245, 245, 247))
    return img.convert("RGB").resize((w, h), Image.LANCZOS)


def main() -> None:
    banners = {"drawable-mdpi": (160, 90), "drawable-hdpi": (240, 135), "drawable-xhdpi": (320, 180),
               "drawable-xxhdpi": (480, 270), "drawable-xxxhdpi": (640, 360)}
    for folder, (w, h) in banners.items():
        (RES / folder).mkdir(exist_ok=True)
        banner(w, h).save(RES / folder / "banner.png", optimize=True)
    for folder, px in {"mipmap-mdpi": 48, "mipmap-hdpi": 72, "mipmap-xhdpi": 96, "mipmap-xxhdpi": 144, "mipmap-xxxhdpi": 192}.items():
        (RES / folder).mkdir(exist_ok=True)
        tile(px).save(RES / folder / "ic_launcher.png", optimize=True)


if __name__ == "__main__":
    main()
