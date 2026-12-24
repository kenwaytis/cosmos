"""Run from repo root with Pillow, numpy, potracer and resvg-py (build only)."""
from hashlib import sha256
from io import BytesIO
from pathlib import Path

import numpy as np
import potrace
import resvg_py
from PIL import Image, ImageDraw

assets = Path('assets')
brand = assets / 'brand'
source = brand / 'source.png'
assert sha256(source.read_bytes()).hexdigest() == '39831d6759dca863ca1c660a32823d31357a632b00cd536e28dcbcf2175828bb'
art = Image.open(source).convert('RGBA')
original = art.convert('L')


def point(p):
    return f'{p.x:.2f},{p.y:.2f}'


def trace(background):
    commands = []
    for curve in potrace.Bitmap(background).trace(turdsize=16, opttolerance=0.12):
        commands.append('M' + point(curve.start_point))
        for s in curve:
            if s.is_corner:
                commands.append(f'L{point(s.c)} {point(s.end_point)}')
            else:
                commands.append(f'C{point(s.c1)} {point(s.c2)} {point(s.end_point)}')
        commands.append('Z')
    return '\n'.join(commands)


mark = trace(np.array(original) < 128)
outline = trace(np.array(art.getchannel('A')) < 128)


def svg(path, color, background=''):
    text = ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">\n'
            f'{background}<path fill="{color}" fill-rule="evenodd" d="' + mark + '"/>\n</svg>\n')
    path.write_text(text, encoding='utf8', newline='\n')
    return text


def render(text, n):
    data = resvg_py.svg_to_bytes(svg_string=text, width=n, height=n)
    return Image.open(BytesIO(data)).convert('RGBA')


for color in ('white', 'black'):
    mono = svg(brand / f'{color}.svg', color)
    render(mono, 1024).save(brand / f'{color}.png')
mask = np.array(render(mono, 1024).getchannel('A')) > 127
ref = np.array(original) > 127
iou = (mask & ref).sum() / (mask | ref).sum()
print('mask IoU:', iou)
assert iou > .99
app = svg(assets / 'cosmos.svg', 'white', f'<path d="{outline}"/>\n')
assert np.mean(np.abs(np.asarray(render(app, 1024), dtype=float) - np.asarray(art))) < 2
icons = {}
for n in (16, 24, 32, 48, 64, 96, 128, 256, 512, 1024):
    icon = art.resize((n, n), Image.Resampling.LANCZOS)
    # Lanczos ringing can leave faint alpha at the corners of small frames.
    for x in (0, n - 1):
        for y in (0, n - 1):
            icon.putpixel((x, y), (0, 0, 0, 0))
    icons[n] = icon
    icon.save(assets / 'cosmos.png' if n == 512 else brand / f'{n}.png')
sizes = [(n, n) for n in icons if n <= 256]
ico = assets / 'cosmos.ico'
icons[256].save(ico, sizes=sizes, append_images=list(icons.values()))
actual = Image.open(ico).ico
assert actual.sizes() == set(sizes)
preview = Image.new('RGB', (780, 610), 'white')
draw = ImageDraw.Draw(preview)
draw.rectangle((0, 305, 780, 610), fill='#232429')
for y, ink in ((0, 'black'), (305, 'white')):
    x = 14
    for n, _ in sizes:
        icon = actual.getimage((n, n))
        assert icon.tobytes() == icons[n].tobytes()
        preview.paste(icon, (x, y + 138 - n // 2), icon)
        draw.text((x + n // 2, y + 282), str(n), anchor='mm', fill=ink)
        x += n + 14
preview.save(brand / 'preview.png')