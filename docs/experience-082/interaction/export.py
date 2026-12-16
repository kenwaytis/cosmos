"""Generate the portable review copy from the live lab. Requires Pillow for thumbnails."""
import base64
from hashlib import sha256
import html
from io import BytesIO
import json
from pathlib import Path
import re
from PIL import Image

OUT = Path(__file__).resolve().parent
ROOT = OUT.parent

def b64(body):
    return base64.b64encode(body).decode()

def thumb(file):
    buffer = BytesIO()
    with Image.open(file) as image:
        image.thumbnail((600, 338), Image.Resampling.LANCZOS)
        image.save(buffer, 'WEBP', quality=84)
    return 'data:image/webp;base64,' + b64(buffer.getvalue())

previews = {p.stem: thumb(p) for p in sorted((OUT / 'previews').glob('*.webp'))}
assert len(previews) == 20
hashes = []

def script(m):
    text = (ROOT/m[1]).read_text()
    if m[1]=='interaction/actions.js':
        text = 'const offlinePreviews='+json.dumps(previews)+';\n'+text
        text = text.replace('interaction/previews/${k}${dark ? "-dark" : ""}.webp', '${offlinePreviews[k+(dark?"-dark":"")]}')
        text = text.replace('href="interaction.html?', 'href="?')
    text = text.replace('assets/lake.webp','data:image/webp;base64,'+b64((ROOT/'assets/lake.webp').read_bytes()))
    text = text.replace('assets/cosmos.svg',logo).replace('</script',r'<\/script')
    hashes.append("'sha256-"+b64(sha256(text.encode()).digest())+"'")
    return '<script>'+text+'</script>'

logo='data:image/svg+xml;base64,'+b64((ROOT/'assets/cosmos.svg').read_bytes())
page=(ROOT/'interaction.html').read_text().replace('assets/cosmos.svg',logo)
page=re.sub(r'<link rel="stylesheet" href="([^"]+)" />',lambda m:'<style>'+(ROOT/m[1]).read_text()+'</style>',page)
page=re.sub(r'<script src="([^"]+)"></script>',script,page)
page=page.replace("default-src 'self' file:; style-src 'self' 'unsafe-inline' file:; img-src 'self' file:","default-src 'none'; script-src "+' '.join(hashes)+"; style-src 'unsafe-inline'; img-src")
notices='\n'.join((ROOT/'assets'/p).read_text() for p in ('NOTICES.txt','LICENSE-MPL'))
page=page.rstrip().removesuffix('</html>').rstrip().removesuffix('</body>') + ('<pre hidden>'+html.escape(notices)+'</pre></body></html>')
(OUT/'index.html').write_text(page)
