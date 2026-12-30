"""Draws the README pictures and the GIF from the program's own --screenshot mode.

Only made-up devices are shown (--demo). Needs Pillow and a build in app/target/debug.
"""
import pathlib
import subprocess
import tempfile

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

ROOT = pathlib.Path(__file__).resolve().parents[1]
EXE = ROOT / "app" / "target" / "debug" / "netscan.exe"
DOCS = ROOT / "docs"
SIZE = (1440, 860)
TMP = pathlib.Path(tempfile.mkdtemp())


def shot(name, *args):
    path = TMP / f"{name}.png"
    subprocess.run([str(EXE), "--screenshot", str(path), "--demo", *args], check=True, timeout=90)
    img = Image.open(path).convert("RGBA")
    big = Image.new("L", (img.width * 4, img.height * 4), 0)
    ImageDraw.Draw(big).rounded_rectangle((0, 0, big.width - 1, big.height - 1), 40, fill=255)
    img.putalpha(big.resize(img.size, Image.LANCZOS))
    return img


# The app's colour (teal); the backdrop is tinted with it, so each app's pictures feel its own.
ACCENT = (18, 163, 153)


def mix(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


def desktop(dark=True):
    """A plain, calm backdrop: a soft diagonal gradient and one faint glow of the app's colour."""
    top, bottom = ((30, 40, 44), (14, 19, 22)) if dark else ((236, 243, 242), (214, 228, 226))
    w, h = SIZE
    ramp = Image.linear_gradient("L").resize((w * 2, h * 2)).rotate(-30, resample=Image.BICUBIC)
    img = Image.composite(Image.new("RGB", SIZE, bottom), Image.new("RGB", SIZE, top), ramp.crop((w // 2, h // 2, w // 2 + w, h // 2 + h)))
    glow = Image.new("L", SIZE, 0)
    ImageDraw.Draw(glow).ellipse((-300, -420, 900, 420), fill=90 if dark else 70)
    img.paste(Image.new("RGB", SIZE, mix(top, ACCENT, 0.35 if dark else 0.25)), mask=glow.filter(ImageFilter.GaussianBlur(180)))
    return img.convert("RGBA")


def drop_shadow(canvas, window, at, dark):
    shadow = Image.new("L", SIZE, 0)
    shadow.paste(window.getchannel("A").point(lambda a: a * (130 if dark else 70) // 255), (at[0], at[1] + 14))
    canvas.paste((0, 0, 0, 255) if dark else (20, 40, 40, 255), mask=shadow.filter(ImageFilter.GaussianBlur(26)))
    canvas.alpha_composite(window, at)


def framed(window, dark=False):
    canvas = desktop(dark)
    drop_shadow(canvas, window, ((SIZE[0] - window.width) // 2, (SIZE[1] - window.height) // 2), dark)
    return canvas


def toast(canvas):
    """The Windows message for a new device, drawn with the words of win::announce: a real
    one can only be had by photographing the screen."""
    card = Image.new("RGBA", (430, 132), (0, 0, 0, 0))
    draw = ImageDraw.Draw(card)
    draw.rounded_rectangle((0, 0, 429, 131), 12, fill=(249, 249, 249, 255), outline=(214, 214, 214, 255))
    fonts = pathlib.Path("C:/Windows/Fonts")
    bold = ImageFont.truetype(str(fonts / "seguisb.ttf"), 17)
    plain = ImageFont.truetype(str(fonts / "segoeui.ttf"), 16)
    icon = Image.open(ROOT / "app/assets/icon/colour/png/icon-128.png").convert("RGBA")
    card.alpha_composite(icon.resize((20, 20), Image.LANCZOS), (18, 14))
    draw.text((46, 14), "NetScan", font=plain, fill=(96, 96, 96))
    draw.text((18, 46), "New device on your network", font=bold, fill=(24, 24, 24))
    draw.text((18, 74), "HomeWizard B.V.", font=plain, fill=(70, 70, 70))
    draw.text((18, 98), "192.168.1.31  5C-2F-AF-00-00-1F", font=plain, fill=(70, 70, 70))
    drop_shadow(canvas, card, (SIZE[0] - card.width - 40, SIZE[1] - card.height - 40), False)
    return canvas


def themes(light, dark):
    """Two windows, one above the other, on the light backdrop."""
    canvas = desktop(dark=False)
    width, height = 980, round(light.height * 980 / light.width)
    for img, at, on_dark in ((light, (50, 60), False), (dark, (SIZE[0] - width - 50, SIZE[1] - height - 60), True)):
        drop_shadow(canvas, img.resize((width, height), Image.LANCZOS), at, on_dark)
    return canvas


def save(img, name):
    img.convert("RGB").save(DOCS / name, optimize=True)


def colours(scenes):
    """A palette in which the few bright pixels (states, accent) count as much as the rest."""
    size = scenes[0].size
    sheet = Image.new("RGB", (size[0], size[1] * 2))
    for i, s in enumerate(scenes):
        sheet.paste(s.resize((size[0], size[1] // len(scenes))), (0, i * size[1] // len(scenes)))
    bright = [p for s in scenes for p in s.getdata() if max(p) > 110 and max(p) - min(p) > 70]
    rest = Image.new("RGB", size)
    rest.putdata([bright[i % len(bright)] for i in range(size[0] * size[1])])
    sheet.paste(rest, (0, size[1]))
    return sheet.quantize(256, method=Image.Quantize.MEDIANCUT)


def gif(scenes):
    """Holds each scene, and fades into the next one."""
    size = (1000, round(1000 * SIZE[1] / SIZE[0]))
    small = [s.convert("RGB").resize(size, Image.LANCZOS) for s, _ in scenes]
    frames, times = [], []
    for i, (_, hold) in enumerate(scenes):
        after = small[(i + 1) % len(small)]
        frames.append(small[i])
        times.append(hold)
        if hold > 1000 and ImageChops.difference(small[i], after).getbbox():
            for k in (1, 2, 3):
                frames.append(Image.blend(small[i], after, k / 4))
                times.append(60)
    palette = colours(small)
    frames = [f.quantize(palette=palette, dither=Image.Dither.NONE) for f in frames]
    frames[0].save(DOCS / "demo.gif", save_all=True, append_images=frames[1:], duration=times, loop=0, optimize=True)


light = shot("light")
device = framed(shot("device", "--dialog", "properties"))
mini = framed(shot("mini", "--dialog", "mini"))
net_map = framed(shot("map", "--dialog", "maptree"))
issue = framed(shot("issue", "--dialog", "issue"))
new = toast(framed(shot("new", "--dialog", "new")))
save(framed(light), "list.png")
save(net_map, "map.png")
save(issue, "issues.png")
save(new, "new-device.png")
save(device, "device.png")
save(mini, "mini.png")
save(framed(shot("look", "--dialog", "look")), "settings.png")
save(themes(light, shot("dark", "--dark")), "themes.png")
typed = [framed(shot(f"type{n}", "--type", "sensor"[:n])) for n in (2, 4, 6)]
gif([(framed(light), 1800), *((t, 350) for t in typed[:2]), (typed[2], 1300), (device, 2400), (net_map, 2400), (mini, 2400)])
