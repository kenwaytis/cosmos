# GPUI continuous corners

`Cargo.toml` patches three Apache-2.0 renderer crates from gpui-pre 0.3.16 (Zed snapshot `344bcda`). The copies contain the published build inputs, licenses and declared benches, not registry metadata or per-crate lockfiles. The only Cosmos changes inside the crates are in:

- [Linux / WGSL](gpui-pre-wgpu/src/shaders.wgsl)
- [Windows / HLSL](gpui-pre-d3d11/src/shaders.hlsl)
- [macOS / Metal](gpui-pre-apple/src/shaders.metal)

The same implicit superellipse is used for quad fills, strokes, image masks and sharp shadow edges. The existing soft shadow blur and dashed stroke spacing remain approximations. Radius `r` still determines the diagonal inset `(1 - 1/√2)r`. A cubic superellipse needs about `1.42r` along each straight edge for that inset. On short edges we cap the extent at half the smaller dimension and solve for the exponent that keeps the inset. At full radius we use GPUI's original circle/capsule path. No layout or hit testing changes are needed.

When upgrading GPUI, diff these shader files against the same version on crates.io, reapply the changes to all three new crates, and check `cargo tree --target all` for unused patches. Keep the nested `gpui-pre-apple/vendor` sources: the Metal build generates shader bindings from them. Recompile Windows shaders from the patched sources rather than reusing upstream `.cso` files. Check large and small panels, focus and drop borders, partially rounded bars, circles and capsules at multiple display scales on each native backend.
