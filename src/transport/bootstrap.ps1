& {
# One ASCII block for Windows PowerShell -Command -. ReadLine consumes data,
# never commands. The native relay inherits the original SSH handles directly.
$ErrorActionPreference = 'Stop'
function Send($text) { [Console]::WriteLine([string]$text) }
function Fail($text) { Send $text; exit 1 }
function PrivateDirectory($path) {
    $dir = [IO.Directory]::CreateDirectory($path)
    if ($dir.Attributes -band [IO.FileAttributes]::ReparsePoint) { Fail 'windows-private' }
    # PowerShell 7 parents can pass an incompatible module path to Windows
    # PowerShell 5.1. Use the framework directly for both ACLs and hashes.
    $acl = $dir.GetAccessControl()
    $sid = [Security.Principal.SecurityIdentifier]
    $trusted = @([Security.Principal.WindowsIdentity]::GetCurrent().User.Value, 'S-1-5-18', 'S-1-5-32-544')
    if ($acl.GetOwner($sid).Value -notin $trusted) { Fail 'windows-private' }
    foreach ($rule in $acl.GetAccessRules($true, $true, $sid)) {
        if ($rule.AccessControlType -eq 'Allow' -and $rule.IdentityReference.Value -notin $trusted) { Fail 'windows-private' }
    }
    return $dir.FullName
}
function Digest($file) {
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        $stream = [IO.File]::OpenRead($file)
        try { return [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '') }
        finally { $stream.Dispose() }
    } finally { $sha.Dispose() }
}
function Compatible($file) {
    $info = & $file __host-info
    return ($LASTEXITCODE -eq 0 -and $info -ceq "cosmos $version $protocol")
}
function Valid($file, $hash) {
    if (![IO.File]::Exists($file)) { return $false }
    if ([IO.File]::GetAttributes($file) -band [IO.FileAttributes]::ReparsePoint) { return $false }
    return ((Digest $file) -eq $hash -and (Compatible $file))
}
function Relay($file, $action = '__managed-connect') {
    Send $action
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $file
    $start.Arguments = switch ($mode) {
        'probe' { '__host-manager' }
        'apply' { '__host-manager --update' }
        default { $action }
    }
    $start.UseShellExecute = $false
    $relay = [Diagnostics.Process]::Start($start)
    $relay.WaitForExit()
    exit $relay.ExitCode
}
try {
    Send 'cosmos-ssh-1'
    Send "Windows $env:PROCESSOR_ARCHITECTURE"
    if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') { exit 1 }
    if ($Host.UI.ReadLine() -cnotmatch '^x86_64 ([0-9]+\.[0-9]+\.[0-9]+[-+.a-zA-Z0-9]*) ([0-9]+) (release|[a-f0-9]{64})(?: (relay|probe|apply))?$') { exit 1 }
    $mode = $Matches[4]
    $version, $protocol, $source = $Matches[1], $Matches[2], $Matches[3]
    $profileDir = if ($env:COSMOS_HOME) { $env:COSMOS_HOME } else { [IO.Path]::Combine($HOME, '.cosmos') }
    $env:COSMOS_HOME = PrivateDirectory $profileDir
    $hostsDir = PrivateDirectory ([IO.Path]::Combine($env:COSMOS_HOME, 'hosts'))
    $root = PrivateDirectory ([IO.Path]::Combine($hostsDir, 'x86_64'))
    $prefix = if ($source -eq 'release') { "v$version-" } else { "dev-$version-" }
    foreach ($dir in [IO.Directory]::EnumerateDirectories($root, "$prefix*")) {
        $hash = [IO.Path]::GetFileName($dir).Substring($prefix.Length)
        if ($hash -cnotmatch '^[a-f0-9]{64}$' -or ($source -ne 'release' -and $source -ne $hash)) { continue }
        $file = [IO.Path]::Combine((PrivateDirectory $dir), 'cosmos.exe')
        if (Valid $file $hash) { Relay $file }
    }
    # Plain connect keeps a compatible old daemon available during staging.
    if ($mode -eq 'relay' -and $source -eq 'release' -and ![IO.File]::Exists([IO.Path]::Combine($root,'active'))) {
        foreach ($old in '0.8.0','0.7.3','0.7.2') {
            foreach ($dir in [IO.Directory]::EnumerateDirectories($root, "v$old-*")) {
                $hash = [IO.Path]::GetFileName($dir).Substring($old.Length + 2)
                if ($hash -cnotmatch '^[a-f0-9]{64}$') { continue }
                $file = [IO.Path]::Combine((PrivateDirectory $dir), 'cosmos.exe')
                if (![IO.File]::Exists($file) -or ([IO.File]::GetAttributes($file) -band [IO.FileAttributes]::ReparsePoint)) { continue }
                if ((Digest $file) -eq $hash -and (& $file __host-info) -ceq "cosmos $old $protocol" -and $LASTEXITCODE -eq 0) { Relay $file 'connect' }
            }
        }
    }
    Send 'need'
    if ($Host.UI.ReadLine() -cnotmatch '^([1-9][0-9]{0,8}) ([a-f0-9]{64})$') { Fail 'corrupt' }
    $left, $hash = [int]$Matches[1], $Matches[2]
    if ($left -gt 128MB -or ($source -ne 'release' -and $source -ne $hash)) { Fail 'corrupt' }
    $dir = PrivateDirectory ([IO.Path]::Combine($root, "$prefix$hash"))
    $file = [IO.Path]::Combine($dir, 'cosmos.exe')
    $tmp = [IO.Path]::Combine($dir, ('.upload-' + [Guid]::NewGuid() + '.exe'))
    try {
        $out = [IO.File]::Open($tmp, 'CreateNew', 'Write', 'None')
        try {
            Send 'upload'
            while ($left -gt 0) {
                $line = $Host.UI.ReadLine()
                if (!$line -or $line.Length -gt 32768) { Fail 'corrupt' }
                $bytes = [Convert]::FromBase64String($line)
                if (!$bytes.Length -or $bytes.Length -gt $left) { Fail 'corrupt' }
                $out.Write($bytes, 0, $bytes.Length)
                $left -= $bytes.Length
            }
        } finally { $out.Dispose() }
        if ((Digest $tmp) -ne $hash) { Fail 'corrupt' }
        if (!(Compatible $tmp)) { Fail 'incompatible' }
        try {
            if ([IO.File]::Exists($file)) { [IO.File]::Replace($tmp, $file, [NullString]::Value) }
            else { [IO.File]::Move($tmp, $file) }
        } catch {
            # A concurrent client may have installed and started this same build.
            if (!(Valid $file $hash)) { throw }
        }
    } finally { [IO.File]::Delete($tmp) }
    Relay $file
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
}
