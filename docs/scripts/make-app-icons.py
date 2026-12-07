"""Draws the installed app's icons from the favicon's design.

    python3 docs/scripts/make-app-icons.py

Needs Pillow (pip install pillow). Writes docs/static/img/app/:

- icon-192.png, icon-512.png: the favicon (a rounded blue square with four
  discs) on a transparent background, for browsers and Android launchers that
  show the icon as it is.
- icon-maskable-512.png: blue to every edge with the discs inside the middle
  80%, for Android launchers that cut icons into their own shape (circle,
  squircle, teardrop). See https://web.dev/articles/maskable-icon.
- apple-touch-icon.png (180x180): the same full-bleed design. iOS rounds the
  corners itself and shows any transparency as black.

The PNGs are committed, so the site's build does not need Python.
"""

from pathlib import Path

from PIL import Image, ImageDraw

OUT = Path(__file__).resolve().parent.parent / "static" / "img" / "app"
SS = 4  # draw at 4x and scale down, for smooth edges

BLUE = "#1d4ed8"
WHITE = "#ffffff"
RED, RED_EDGE = "#e5383b", "#b3202a"
YELLOW, YELLOW_EDGE = "#f6c431", "#c99a12"


def disc(d, cx, cy, r, fill, edge, edge_w):
    d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=edge or fill)
    if edge:
        r2 = r - edge_w
        d.ellipse((cx - r2, cy - r2, cx + r2, cy + r2), fill=fill)


def draw(size, full_bleed):
    """The favicon's 64-unit design, scaled to `size` pixels."""
    n = size * SS
    img = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    if full_bleed:
        # Background to the edges; discs pulled into the maskable safe zone
        # (a circle of radius 40% around the centre).
        d.rectangle((0, 0, n, n), fill=BLUE)
        u = n / 64 * 0.78
        off = (n - 64 * u) / 2
    else:
        u = n / 64
        off = 0
        d.rounded_rectangle(
            (2 * u, 2 * u, 62 * u, 62 * u), radius=14 * u, fill=BLUE
        )

    def at(x):
        return off + x * u

    r, w = 10.5 * u, 2 * u
    disc(d, at(20), at(20), r, WHITE, None, 0)
    disc(d, at(44), at(20), r, RED, RED_EDGE, w)
    disc(d, at(20), at(44), r, YELLOW, YELLOW_EDGE, w)
    disc(d, at(44), at(44), r, RED, RED_EDGE, w)
    img = img.resize((size, size), Image.LANCZOS)
    if full_bleed:
        img = img.convert("RGB")
    return img


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    draw(192, False).save(OUT / "icon-192.png", optimize=True)
    draw(512, False).save(OUT / "icon-512.png", optimize=True)
    draw(512, True).save(OUT / "icon-maskable-512.png", optimize=True)
    draw(180, True).save(OUT / "apple-touch-icon.png", optimize=True)
    for p in sorted(OUT.glob("*.png")):
        print(p.relative_to(OUT.parent.parent.parent.parent), p.stat().st_size)


if __name__ == "__main__":
    main()
