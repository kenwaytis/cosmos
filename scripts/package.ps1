#Requires -Version 7.4
# Run after cargo build --locked --release. Include Linux hosts when cross-built.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
Push-Location $root
try {
    $out = (New-Item -ItemType Directory -Force target/dist).FullName
    $bundle = "$out/cosmos-windows-x64.zip"
    $files = @('target/release/cosmos.exe','target/release/cosmos-desktop.exe','config.example.toml','LICENSE','README.md','docs','assets','examples','.github/workflows/ci.yml')
    foreach ($file in $files) { if (!(Test-Path $file)) { throw "Missing $file" } }
    tar -a -cf $bundle -C target/release cosmos.exe cosmos-desktop.exe -C ../.. config.example.toml LICENSE README.md docs assets examples .github/workflows/ci.yml
    if ($LASTEXITCODE) { throw 'Windows archive failed' }
    $archives = @($bundle)
    foreach ($arch in 'x86_64','aarch64') {
        $dir = "target/$arch-unknown-linux-musl/release"
        if (Test-Path "$dir/cosmos") {
            $dest = "$out/cosmos-linux-$arch-musl.tar.gz"
            # Windows bsdtar omits the Linux executable bit. Emit explicit Unix modes.
            $gzip = [IO.Compression.GZipStream]::new([IO.File]::Create($dest), [IO.Compression.CompressionMode]::Compress)
            $writer = [System.Formats.Tar.TarWriter]::new($gzip)
            try {
                foreach ($name in 'cosmos','LICENSE','docs/architecture.md','config.example.toml') {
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
    $archives | ForEach-Object { $h = Get-FileHash $_; "$($h.Hash.ToLower())  $(Split-Path $_ -Leaf)" } | Set-Content -Encoding ascii "$out/SHA256SUMS"
    Get-Content "$out/SHA256SUMS"
} finally { Pop-Location }
