"""Draw the app icon (Night shift: red bead stack on black) and the GitHub
social preview. Usage: python scripts/make_icons.py   (needs Pillow)"""
import pathlib
from PIL import Image, ImageDraw, ImageFont

root = pathlib.Path(__file__).resolve().parent.parent
BG, BORDER, RED, RED_HI, TEXT, MUTED = "#141414", "#2E2E31", "#E5343D", "#FF6B72", "#EDEDED", "#A3A3A8"


def icon(size=1024):
    s = size / 256
    im = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle([10 * s, 10 * s, 246 * s, 246 * s], radius=40 * s, fill=BG, outline=BORDER, width=max(1, round(3 * s)))
    # Nozzle (bright red dot) over seven printed beads, widest at the bottom.
    d.ellipse([116 * s, 32 * s, 140 * s, 56 * s], fill=RED_HI)
    for i in range(7):
        y = 66 + i * 18.5
        half = 36 + i * 6.0
        d.rounded_rectangle([(128 - half) * s, y * s, (128 + half) * s, (y + 13) * s], radius=6.5 * s, fill=RED)
    return im


big = icon(1024)
big.save(root / "assets/icon_1024.png")
small = big.resize((256, 256), Image.LANCZOS)
small.save(root / "assets/icon.png")
small.save(root / "docs/images/icon.png")
big.save(root / "assets/mantis.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])

# Social preview: 1280 x 640, icon + title + a crop of the main screenshot.
fonts = root / "assets/fonts"
title = ImageFont.truetype(str(fonts / "BarlowSemiCondensed-Bold.ttf"), 104)
sub = ImageFont.truetype(str(fonts / "Barlow-Regular.ttf"), 36)
sp = Image.new("RGB", (1280, 640), BG)
d = ImageDraw.Draw(sp)
sp.paste(icon(150), (88, 66), icon(150))
d.text((268, 66), "Mantis Pre-Check", font=title, fill=TEXT)
d.text((272, 184), "Print speed and extruder speed from the CAD model", font=sub, fill=MUTED)
shot = Image.open(root / "docs/images/main.png").convert("RGB")
shot = shot.resize((1000, 625), Image.LANCZOS).crop((0, 0, 1000, 370))
d.rectangle([139, 269, 1141, 640], outline=BORDER, width=1)
sp.paste(shot, (140, 270))
sp.save(root / "docs/images/social-preview.png")
print("icons and social preview written")
