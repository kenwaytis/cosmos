#Requires -Version 7.4
# Run after cargo build --locked --release. Include Linux hosts when cross-built.
param([string]$TargetDir = 'target', [string]$Iscc = 'ISCC.exe')
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
Push-Location $root
try {
    $target = (Resolve-Path $TargetDir).Path
    $out = (New-Item -ItemType Directory -Force "$target/dist").FullName
    $bundle = "$out/cosmos-windows-x64.zip"
    # Do not recursively include working directories: they can contain private files.
    $files = @(
        'config.example.toml','LICENSE','README.md','RELEASE.md','docs/metrics.png','docs/metrics-context.png','docs/metrics-performance.png','docs/metrics-usage.png','docs/metrics-dark.png','docs/messages-light.png','docs/messages-dark.png','docs/architecture.md','docs/guide.zh.md',
        'docs/themes.md','docs/theme-v1.schema.json',
        'docs/themes/appearance.png','docs/themes/contrast.png','docs/themes/cosmos-dark.png','docs/themes/cosmos-light.png',
        'docs/themes/cove.png','docs/themes/dawn.png','docs/themes/diagnostic.png','docs/themes/fallback.png',
        'docs/themes/frost.png','docs/themes/gallery.png','docs/themes/graphite.png','docs/themes/history.png',
        'docs/themes/input-selection.png','docs/themes/kiln.png','docs/themes/live-anchor.png','docs/themes/markdown-selection.png',
        'docs/themes/metrics-panel.png','docs/themes/midnight.png','docs/themes/ocean.png','docs/themes/parchment.png',
        'docs/themes/plum.png','docs/themes/preview.png','docs/themes/question.png','docs/themes/repaired.png',
        'docs/themes/streaming.png','docs/themes/tidal.png','docs/themes/tool.png','docs/themes/tree.png',
        'docs/extensions.md','docs/verification.md','docs/LICENSE-LUCIDE','docs/session.png',
        'docs/conversation-tree.png','docs/image-session.png','docs/timeline.png','docs/dispatch.png','docs/ssh-deploy.png','docs/ssh-session.png','docs/night.png','assets/cosmos.png',
        'assets/cosmos.svg','assets/cosmos.ico','assets/cosmos.rc','examples/brief.rs','.github/workflows/ci.yml'
    )
    foreach ($file in $files) { if (!(Test-Path $file -PathType Leaf)) { throw "Missing $file" } }
    tar -a -cf $bundle -C "$target/release" cosmos.exe cosmos-desktop.exe -C $root @files
    if ($LASTEXITCODE) { throw 'Windows archive failed' }
    $version = (& "$target/release/cosmos.exe" --version) -replace '^cosmos ', ''
    if ($LASTEXITCODE -or $version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid Cosmos build' }
    if ($env:GITHUB_REF_TYPE -eq 'tag' -and $env:GITHUB_REF_NAME -ne "v$version") { throw 'Tag/version mismatch' }
    & $Iscc /Q "/DVersion=$version" "/DBin=$target/release" "/O$out" scripts/cosmos.iss
    $setup = "$out/cosmos-windows-x64-setup.exe"
    if ($LASTEXITCODE -or !(Test-Path $setup)) { throw 'Setup build failed' }
    $archives = @($bundle, $setup)
    foreach ($arch in 'x86_64','aarch64') {
        $dir = "$target/$arch-unknown-linux-musl/release"
        if (Test-Path "$dir/cosmos") {
            $dest = "$out/cosmos-linux-$arch-musl.tar.gz"
            # Windows bsdtar omits the Linux executable bit. Emit explicit Unix modes.
            $gzip = [IO.Compression.GZipStream]::new([IO.File]::Create($dest), [IO.Compression.CompressionMode]::Compress)
            $writer = [System.Formats.Tar.TarWriter]::new($gzip)
            try {
                foreach ($name in 'cosmos','LICENSE','docs/architecture.md','docs/guide.zh.md','config.example.toml') {
                    $path = if ($name -eq 'cosmos') { "$dir/cosmos" } else { $name }
                    $entry = [System.Formats.Tar.UstarTarEntry]::new([System.Formats.Tar.TarEntryType]::RegularFile, $name)
                    $entry.Mode = if ($name -eq 'cosmos') { [System.IO.UnixFileMode]493 } else { [System.IO.UnixFileMode]420 }
                    $entry.DataStream = [IO.File]::OpenRead((Resolve-Path $path).Path)
                    try { $writer.WriteEntry($entry) } finally { $entry.DataStream.Dispose() }
                }
            } finally { $writer.Dispose(); $gzip.Dispose() }
            $archives += $dest
        }
    }
    $lines = $archives | ForEach-Object { $h = Get-FileHash $_; "$($h.Hash.ToLower())  $(Split-Path $_ -Leaf)" }
    [IO.File]::WriteAllText("$out/SHA256SUMS", ($lines -join "`n") + "`n", [Text.Encoding]::ASCII)
    Get-Content "$out/SHA256SUMS"
} finally { Pop-Location }
