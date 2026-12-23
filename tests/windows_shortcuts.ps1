# Run only on a disposable Windows runner, never over a user's installation.
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_ACTIONS -ne 'true') {
    throw 'Requires a disposable GitHub-hosted runner'
}
$version = (cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json).packages[0].version
$setup = Resolve-Path "target/dist/v$version/cosmos-windows-x64-setup.exe"
$dir = Join-Path $env:RUNNER_TEMP 'Cosmos installation'
$links = @('Programs','DesktopDirectory') | ForEach-Object {
    Join-Path ([Environment]::GetFolderPath($_)) 'Cosmos.lnk'
}
foreach ($path in @($dir) + $links) {
    if (Test-Path -LiteralPath $path) { throw "Already exists: $path" }
}
$process = Start-Process -FilePath $setup.Path -Wait -PassThru -ArgumentList @(
    '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-', '/TASKS=desktopicon', "/DIR=`"$dir`""
)
if ($process.ExitCode) { throw "Setup failed: $($process.ExitCode)" }
$hash = (Get-FileHash assets/cosmos.ico).Hash
$icon = Join-Path $dir "cosmos-$hash.ico"
if ((Get-FileHash -LiteralPath $icon).Hash -ne $hash) { throw 'Different installed artwork' }
$shell = New-Object -ComObject Shell.Application
$wsh = New-Object -ComObject WScript.Shell
foreach ($path in $links) {
    $file = Get-Item -LiteralPath $path
    $item = $shell.NameSpace($file.DirectoryName).ParseName($file.Name)
    $link = $wsh.CreateShortcut($path)
    if ($item.ExtendedProperty('System.AppUserModel.ID') -cne 'io.github.kenwaytis.Cosmos' -or
        $link.TargetPath -ne "$dir\cosmos-desktop.exe" -or
        $link.IconLocation -ne "$icon,0") { throw "Incorrect shortcut identity or icon: $path" }
    Write-Host "Verified $path -> $($link.IconLocation)"
}
