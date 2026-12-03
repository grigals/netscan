"""Draws the README pictures and the GIF from the program's own --screenshot mode.

Only made-up devices are shown (--demo). Needs Pillow and a build in app/target/debug.
"""
import pathlib
import subprocess
import tempfile

from PIL import Image, ImageChops, ImageDraw, ImageFilter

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


def desktop():
    """A calm, dark desktop with a few soft spots of light."""
    img = Image.new("RGB", SIZE, (15, 19, 36))
    for (x, y, r), colour in (((200, 820, 420), (44, 62, 128)), ((1300, 640, 460), (58, 52, 118)), ((760, 60, 300), (24, 34, 70))):
        spot = Image.new("L", SIZE, 0)
        ImageDraw.Draw(spot).ellipse((x - r, y - r // 2, x + r, y + r // 2), fill=200)
        img.paste(Image.new("RGB", SIZE, colour), mask=spot.filter(ImageFilter.GaussianBlur(150)))
    return img.convert("RGBA")


def framed(window):
    canvas = desktop()
    at = ((SIZE[0] - window.width) // 2, (SIZE[1] - window.height) // 2)
    shadow = Image.new("L", SIZE, 0)
    shadow.paste(window.getchannel("A").point(lambda a: a * 120 // 255), (at[0], at[1] + 18))
    canvas.paste((3, 5, 14, 255), mask=shadow.filter(ImageFilter.GaussianBlur(28)))
    canvas.alpha_composite(window, at)
    return canvas


def themes(light, dark):
    """Two windows, one above the other."""
    canvas = desktop()
    width, height = 980, round(light.height * 980 / light.width)
    for img, at in ((light, (50, 60)), (dark, (SIZE[0] - width - 50, SIZE[1] - height - 60))):
        small = img.resize((width, height), Image.LANCZOS)
        shadow = Image.new("L", SIZE, 0)
        shadow.paste(small.getchannel("A").point(lambda a: a * 130 // 255), (at[0], at[1] + 16))
        canvas.paste((3, 5, 14, 255), mask=shadow.filter(ImageFilter.GaussianBlur(26)))
        canvas.alpha_composite(small, at)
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


dark = shot("dark", "--dark")
light = shot("light")
device = framed(shot("device", "--dark", "--dialog", "properties"))
mini = framed(shot("mini", "--dark", "--dialog", "mini"))
save(framed(dark), "list.png")
save(device, "device.png")
save(mini, "mini.png")
save(framed(shot("look", "--dark", "--dialog", "look")), "settings.png")
save(themes(light, dark), "themes.png")
typed = [framed(shot(f"type{n}", "--dark", "--type", "sensor"[:n])) for n in (2, 4, 6)]
gif([(framed(dark), 1800), *((t, 350) for t in typed[:2]), (typed[2], 1300), (device, 2400), (mini, 2400)])
