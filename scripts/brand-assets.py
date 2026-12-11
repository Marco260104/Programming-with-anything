"""Build the app icon and the light/dark logo variants from the brand sources.

Sources (transparent, black artwork):
  brand/Logotipo.png   the mark
  brand/Logotipo2.png  the wordmark with the "WITH ANYTHING" slogan

Usage: python scripts/brand-assets.py
"""
import pathlib
from PIL import Image, ImageDraw, ImageOps

ROOT = pathlib.Path(__file__).resolve().parent.parent
BRAND, ASSETS = ROOT / "brand", ROOT / "assets"
PAGE = (0x17, 0x17, 0x17, 255)  # --page in the dark theme


def clean(path):
    """Drop faint edge noise in the alpha channel and crop to the artwork."""
    image = Image.open(path).convert("RGBA")
    alpha = image.getchannel("A").point(lambda a: 0 if a < 24 else a)
    image.putalpha(alpha)
    return image.crop(alpha.getbbox())


def recolor(image, rgb):
    solid = Image.new("RGBA", image.size, rgb + (255,))
    solid.putalpha(image.getchannel("A"))
    return solid


def pad(image, ratio):
    side = int(max(image.size) * (1 + ratio * 2))
    canvas = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    canvas.paste(image, ((side - image.width) // 2, (side - image.height) // 2), image)
    return canvas


mark, wordmark = clean(BRAND / "Logotipo.png"), clean(BRAND / "Logotipo2.png")
ASSETS.mkdir(exist_ok=True)

# README and docs: black artwork for light backgrounds, white for dark ones.
recolor(mark, (0x17, 0x17, 0x17)).save(BRAND / "logo-mark.png", optimize=True)
recolor(mark, (0xF4, 0xF4, 0xF5)).save(BRAND / "logo-mark-white.png", optimize=True)
recolor(wordmark, (0x17, 0x17, 0x17)).save(BRAND / "wordmark.png", optimize=True)
recolor(wordmark, (0xF4, 0xF4, 0xF5)).save(BRAND / "wordmark-white.png", optimize=True)

# In-app artwork (dark theme ink and light theme ink).
for name, rgb in (("mark-dark.png", (0xF4, 0xF4, 0xF5)), ("mark-light.png", (0x18, 0x18, 0x1B))):
    art = recolor(mark, rgb)
    art.thumbnail((256, 256), Image.LANCZOS)
    art.save(ASSETS / name, optimize=True)
for name, rgb in (("wordmark-dark.png", (0xF4, 0xF4, 0xF5)), ("wordmark-light.png", (0x18, 0x18, 0x1B))):
    art = recolor(wordmark, rgb)
    art.thumbnail((1200, 400), Image.LANCZOS)
    art.save(ASSETS / name, optimize=True)

# App icon: the white mark on a rounded dark tile, readable on any taskbar.
size = 1024
tile = Image.new("RGBA", (size, size), (0, 0, 0, 0))
ImageDraw.Draw(tile).rounded_rectangle((0, 0, size - 1, size - 1), radius=int(size * 0.22), fill=PAGE)
art = pad(recolor(mark, (0xF4, 0xF4, 0xF5)), 0.0)
art = art.resize((int(size * 0.66),) * 2, Image.LANCZOS)
tile.paste(art, ((size - art.width) // 2, (size - art.height) // 2), art)
tile.save(ASSETS / "icon.png", optimize=True)
tile.save(ASSETS / "icon.ico", sizes=[(16, 16), (20, 20), (24, 24), (32, 32), (40, 40), (48, 48), (64, 64), (128, 128), (256, 256)])
print("brand assets written")
