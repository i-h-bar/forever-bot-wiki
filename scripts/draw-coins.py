#!/usr/bin/env python3
"""Draws the bot's original coin emojis (gold, silver, copper) as 64x64 PNGs.

Each coin is a shaded disc with a darker rim, a faint inner ring and a highlight,
drawn at 256 px and downsampled for smooth edges. Needs Pillow.

    python3 -I scripts/draw-coins.py
"""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

BIG, SIZE = 256, 64
OUT = Path(__file__).resolve().parent.parent / "crates" / "adapter-discord" / "assets"

COINS = {
    "gold": ("#E8B923", "#8A6510", "#FFF0A0"),
    "silver": ("#C9CED6", "#6E7480", "#FFFFFF"),
    "copper": ("#C46A2B", "#6E3410", "#F0A070"),
}


def coin(base: str, rim: str, highlight: str) -> Image.Image:
    img = Image.new("RGBA", (BIG, BIG), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    pad, rim_w = 8, 12  # 12 px at 256 = 3 px at 64
    d.ellipse([pad, pad, BIG - pad, BIG - pad], fill=rim)
    d.ellipse([pad + rim_w, pad + rim_w, BIG - pad - rim_w, BIG - pad - rim_w], fill=base)
    inner_box = [pad + rim_w, pad + rim_w, BIG - pad - rim_w, BIG - pad - rim_w]
    face = Image.new("L", (BIG, BIG), 0)
    ImageDraw.Draw(face).ellipse(inner_box, fill=255)
    # Soft highlight towards the upper left, kept inside the face.
    glow = Image.new("RGBA", (BIG, BIG), highlight + "00")
    ImageDraw.Draw(glow).ellipse([62, 50, 150, 118], fill=highlight + "C0")
    glow = glow.filter(ImageFilter.GaussianBlur(14))
    glow.putalpha(Image.composite(glow.getchannel("A"), face, face))
    img = Image.alpha_composite(img, glow)
    # Faint inner ring, like a minted edge.
    ring_layer = Image.new("RGBA", (BIG, BIG), (0, 0, 0, 0))
    ring = 40
    ImageDraw.Draw(ring_layer).ellipse([ring, ring, BIG - ring, BIG - ring], outline=rim + "90", width=5)
    img = Image.alpha_composite(img, ring_layer)
    return img.resize((SIZE, SIZE), Image.LANCZOS)


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    for name, colours in COINS.items():
        path = OUT / f"coin_{name}.png"
        coin(*colours).save(path, optimize=True)
        print(f"wrote {path.name} ({path.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
