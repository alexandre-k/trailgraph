#!/usr/bin/env python3
"""Render the web and Android app icons from icons/icon.webp (requires Pillow).

The source is a 2048 px painting of a rounded tile on a dark backdrop. Two crops of it are used:
the whole tile (frame included) for icons shown as-is, and the map inside the frame for icons the
platform masks itself (Android adaptive / round launcher icons, Apple touch icon, maskable PWA icon).

Run from anywhere: python3 scripts/generate-app-icons.py
"""

from pathlib import Path

from PIL import Image, ImageDraw

ROOT_DIR = Path(__file__).resolve().parent.parent
SOURCE_ICON_PATH = ROOT_DIR / "icons" / "icon.webp"
WEB_ICON_DIR = ROOT_DIR / "web" / "icons"
ANDROID_RES_DIR = ROOT_DIR / "android" / "app" / "src" / "main" / "res"

# Boxes in source pixels: the tile with its frame, and the map inside the frame.
TILE_BOX = (282, 282, 1766, 1766)
MAP_BOX = (345, 345, 1703, 1703)
# Corner radius of the tile as a fraction of its side.
TILE_CORNER_RADIUS_RATIO = 0.2
# Dark navy along the edge of the map crop; the backdrop of masked icons.
ICON_BACKGROUND_HEX = "#172535"
# Share of the 108 dp adaptive canvas the map fills (the launcher mask shows about 72 dp).
ADAPTIVE_MAP_RATIO = 76 / 108
# Share of a maskable PWA icon the map fills (the maskable safe zone is the central 80 % circle).
MASKABLE_MAP_RATIO = 0.86

# Android density folder → (legacy launcher side, adaptive foreground side) in pixels.
ANDROID_DENSITY_SIZES = {
    "mdpi": (48, 108),
    "hdpi": (72, 162),
    "xhdpi": (96, 216),
    "xxhdpi": (144, 324),
    "xxxhdpi": (192, 432),
}


def resize_square(image: Image.Image, side: int) -> Image.Image:
    return image.resize((side, side), Image.Resampling.LANCZOS)


def render_rounded_tile(tile_image: Image.Image, side: int) -> Image.Image:
    """The tile scaled to `side`, with transparent corners outside its rounded frame."""
    supersample_side = side * 4
    corner_mask = Image.new("L", (supersample_side, supersample_side), 0)
    ImageDraw.Draw(corner_mask).rounded_rectangle(
        (0, 0, supersample_side - 1, supersample_side - 1),
        radius=round(supersample_side * TILE_CORNER_RADIUS_RATIO),
        fill=255,
    )
    rounded_icon = resize_square(tile_image, side).convert("RGBA")
    rounded_icon.putalpha(resize_square(corner_mask, side))
    return rounded_icon


def render_round_map(map_image: Image.Image, side: int) -> Image.Image:
    """The map scaled to `side`, cut to a circle."""
    supersample_side = side * 4
    circle_mask = Image.new("L", (supersample_side, supersample_side), 0)
    ImageDraw.Draw(circle_mask).ellipse((0, 0, supersample_side - 1, supersample_side - 1), fill=255)
    round_icon = resize_square(map_image, side).convert("RGBA")
    round_icon.putalpha(resize_square(circle_mask, side))
    return round_icon


def render_centered_map(map_image: Image.Image, side: int, map_ratio: float, background) -> Image.Image:
    """The map scaled to `map_ratio` of `side`, centred on `background` (a colour or transparent)."""
    canvas = Image.new("RGBA", (side, side), background)
    map_side = round(side * map_ratio)
    offset = (side - map_side) // 2
    canvas.paste(resize_square(map_image, map_side).convert("RGBA"), (offset, offset))
    return canvas


def save_png(image: Image.Image, path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    image.save(path, "PNG", optimize=True)
    print(f"wrote {path.relative_to(ROOT_DIR)}")


def generate_web_icons(tile_image: Image.Image, map_image: Image.Image) -> None:
    save_png(render_rounded_tile(tile_image, 32), WEB_ICON_DIR / "favicon-32.png")
    save_png(render_rounded_tile(tile_image, 192), WEB_ICON_DIR / "icon-192.png")
    save_png(render_rounded_tile(tile_image, 512), WEB_ICON_DIR / "icon-512.png")
    save_png(
        render_centered_map(map_image, 512, MASKABLE_MAP_RATIO, ICON_BACKGROUND_HEX),
        WEB_ICON_DIR / "icon-maskable-512.png",
    )
    # iOS rounds the corners itself and wants an opaque square.
    save_png(resize_square(map_image, 180), WEB_ICON_DIR / "apple-touch-icon.png")


def generate_android_icons(tile_image: Image.Image, map_image: Image.Image) -> None:
    for density, (launcher_side, foreground_side) in ANDROID_DENSITY_SIZES.items():
        mipmap_dir = ANDROID_RES_DIR / f"mipmap-{density}"
        save_png(render_rounded_tile(tile_image, launcher_side), mipmap_dir / "ic_launcher.png")
        save_png(render_round_map(map_image, launcher_side), mipmap_dir / "ic_launcher_round.png")
        save_png(
            render_centered_map(map_image, foreground_side, ADAPTIVE_MAP_RATIO, (0, 0, 0, 0)),
            mipmap_dir / "ic_launcher_foreground.png",
        )
    background_color_path = ANDROID_RES_DIR / "values" / "ic_launcher_background.xml"
    background_color_path.write_text(
        '<?xml version="1.0" encoding="utf-8"?>\n'
        "<resources>\n"
        f'    <color name="ic_launcher_background">{ICON_BACKGROUND_HEX.upper()}</color>\n'
        "</resources>\n",
        encoding="utf-8",
    )
    print(f"wrote {background_color_path.relative_to(ROOT_DIR)}")


def main() -> None:
    source_image = Image.open(SOURCE_ICON_PATH).convert("RGB")
    tile_image = source_image.crop(TILE_BOX)
    map_image = source_image.crop(MAP_BOX)
    generate_web_icons(tile_image, map_image)
    generate_android_icons(tile_image, map_image)


if __name__ == "__main__":
    main()
