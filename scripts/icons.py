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
assert sha256(source.read_bytes()).hexdigest() == '93889236506d3c76fd50cd935809baa3297406c2985fc47380a2d793ee342467'
original = Image.open(source).convert('L')


def point(p):
    return f'{p.x:.2f},{p.y:.2f}'


commands = []
for curve in potrace.Bitmap(np.array(original) < 128).trace(turdsize=16, opttolerance=0.65):
    commands.append('M' + point(curve.start_point))
    for s in curve:
        if s.is_corner:
            commands.append(f'L{point(s.c)} {point(s.end_point)}')
        else:
            commands.append(f'C{point(s.c1)} {point(s.c2)} {point(s.end_point)}')
    commands.append('Z')


def svg(path, color, background=''):
    text = ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1254 1254">\n'
            f'{background}<path fill="{color}" fill-rule="evenodd" d="' + '\n'.join(commands) + '"/>\n</svg>\n')
    path.write_text(text, encoding='utf8', newline='\n')
    return text


def render(text, n):
    data = resvg_py.svg_to_bytes(svg_string=text, width=n, height=n)
    return Image.open(BytesIO(data)).convert('RGBA')


for color in ('white', 'black'):
    mono = svg(brand / f'{color}.svg', color)
    render(mono, 1024).save(brand / f'{color}.png')
mask = np.array(render(mono, 1254).getchannel('A')) > 127
ref = np.array(original) > 127
iou = (mask & ref).sum() / (mask | ref).sum()
print('Path commands:', len(commands), 'mask IoU:', iou)
assert iou > .99
app = svg(assets / 'cosmos.svg', 'white', '<rect width="1254" height="1254" rx="252"/>\n')
icons = {}
for n in (16, 24, 32, 48, 64, 96, 128, 256, 512, 1024):
    icon = render(app, max(1024, n * 2)).resize((n, n), Image.Resampling.LANCZOS)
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