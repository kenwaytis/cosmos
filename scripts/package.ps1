#Requires -Version 7.4
# Run after cargo build --locked --release. Opt into a fresh Linux cross-build with -BuildLinux.
param([string]$TargetDir = 'target', [string]$Iscc = 'ISCC.exe', [switch]$BuildLinux)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
Push-Location $root
try {
    $target = (Resolve-Path $TargetDir).Path
    $version = (& "$target/release/cosmos.exe" --version) -creplace '^cosmos ', ''
    if ($LASTEXITCODE -or ![semver]::TryParse($version, [ref]$null)) { throw 'Invalid Cosmos build' }
    $manifest = (cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json).packages | Where-Object name -eq 'cosmos-agent'
    if ($LASTEXITCODE -or $version -cne $manifest.version) { throw 'Cargo/build mismatch' }
    if ($env:GITHUB_REF_TYPE -eq 'tag' -and $env:GITHUB_REF_NAME -cne "v$version") { throw 'Tag/version mismatch' }
    foreach ($exe in 'cosmos.exe','cosmos-desktop.exe') {
        $info = (Get-Item "$target/release/$exe").VersionInfo
        if ($info.ProductVersion -cne $version) { throw "Version mismatch: $exe" }
    }
    $numeric = $info.FileMajorPart,$info.FileMinorPart,$info.FileBuildPart,$info.FilePrivatePart -join '.'
    $out = (New-Item -ItemType Directory -Force "$target/dist/v$version").FullName
    $bundle = "$out/cosmos-windows-x64.zip"
    # Do not recursively include working directories: they can contain private files.
    $files = @(
        'config.example.toml','LICENSE','README.md','RELEASE.md','docs/metrics.png','docs/metrics-context.png','docs/metrics-performance.png','docs/metrics-usage.png','docs/metrics-dark.png','docs/messages-light.png','docs/messages-dark.png','docs/architecture.md','docs/guide.zh.md',
        'docs/runtime.md','docs/personal-home.png','docs/cosmos-chat.png','docs/pa-083/tasks.png','docs/pa-083/narrow.png','docs/pa-083/purpose.gif','docs/pa-083/states.png','docs/runtime/agent-center.png','docs/runtime/conversation.png','docs/runtime/dark.png','docs/runtime/dark-links.png','docs/runtime/cove-links.png','scripts/runtime-smoke.py',
        'docs/themes.md','docs/theme-v1.schema.json',
        'docs/themes/appearance.png','docs/themes/contrast.png','docs/themes/cosmos-dark.png','docs/themes/cosmos-light.png',
        'docs/themes/cove.png','docs/themes/dawn.png','docs/themes/diagnostic.png','docs/themes/fallback.png',
        'docs/themes/frost.png','docs/themes/gallery.png','docs/themes/graphite.png','docs/themes/history.png',
        'docs/themes/input-selection.png','docs/themes/kiln.png','docs/themes/live-anchor.png','docs/themes/markdown-selection.png',
        'docs/themes/metrics-panel.png','docs/themes/midnight.png','docs/themes/ocean.png','docs/themes/parchment.png',
        'docs/themes/plum.png','docs/themes/preview.png','docs/themes/question.png','docs/themes/repaired.png',
        'docs/themes/streaming.png','docs/themes/tidal.png','docs/themes/tool.png','docs/themes/tree.png',
        'docs/extensions.md','docs/verification.md','docs/LICENSE-LUCIDE','docs/session.png',
        'docs/conversation-tree.png','docs/image-session.png','docs/timeline.png','docs/dispatch.png','docs/ssh-deploy.png','docs/ssh-session.png','docs/night.png','assets/LICENSE-BLOBATAR','assets/cosmos.png',
        'assets/cosmos.svg','assets/cosmos.ico','assets/cosmos.rc','examples/brief.rs','.github/workflows/ci.yml'
    )
    foreach ($file in $files) { if (!(Test-Path $file -PathType Leaf)) { throw "Missing $file" } }
    tar -a -cf $bundle -C "$target/release" cosmos.exe cosmos-desktop.exe -C $root @files
    if ($LASTEXITCODE) { throw 'Windows archive failed' }
    & $Iscc /Q "/DVersion=$version" "/DNumericVersion=$numeric" "/DBin=$target/release" "/O$out" scripts/cosmos.iss
    $setup = "$out/cosmos-windows-x64-setup.exe"
    if ($LASTEXITCODE -or !(Test-Path $setup)) { throw 'Setup build failed' }
    $archives = @($bundle, $setup)
    if ($BuildLinux) {
        cargo zigbuild --locked --release --target-dir $target --no-default-features --bin cosmos --target x86_64-unknown-linux-musl --target aarch64-unknown-linux-musl
        if ($LASTEXITCODE) { throw 'Linux cross-build failed' }
        foreach ($arch in 'x86_64','aarch64') {
            $dir = "$target/$arch-unknown-linux-musl/release"
            $dest = "$out/cosmos-linux-$arch-musl.tar.gz"
            # Windows bsdtar omits the Linux executable bit. Emit explicit Unix modes.
            $gzip = [IO.Compression.GZipStream]::new([IO.File]::Create($dest), [IO.Compression.CompressionMode]::Compress)
            $writer = [System.Formats.Tar.TarWriter]::new($gzip)
            try {
                foreach ($name in 'cosmos','LICENSE','docs/architecture.md','docs/guide.zh.md','docs/runtime.md','config.example.toml') {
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
