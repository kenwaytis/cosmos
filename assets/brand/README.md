# Cosmos artwork

![Black Cosmos logo](128.png)

The black Cosmos logo was designed by [@zxwgood](https://github.com/zxwgood) and introduced in [88ddf1e](https://github.com/kenwaytis/cosmos/commit/88ddf1ead771e1f1471e5b875c20877c3a747a9a).

Use the black tile for all appearances. Keep `source.png` byte-for-byte: its alpha channel defines the rounded outline. Raster icons are resized directly from it; the SVG traces the outline and white mark separately. From the repository root, in an isolated Python 3.12 environment:

```sh
python -m pip install pillow==13.0.0 numpy==2.5.5 potracer==0.0.4 resvg-py==0.6.0
python scripts/icons.py
```

Review `preview.png` at 100%. It uses the decoded ICO frames. The 512px output is `../cosmos.png` (Desktop and README); the other sizes are named by width here. The transparent monochrome marks share the same traced path. No Python dependencies are needed at runtime.
