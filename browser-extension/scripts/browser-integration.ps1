param(
    [Parameter(Mandatory=$true)][ValidateSet("Register","Unregister","Check")][string]$Action,
    [ValidateSet("Brave","Chrome","Edge","Firefox","All")][string]$Browser = "All",
    [string]$InstallDirectory = (Join-Path $env:LOCALAPPDATA "NexLoad")
)
$ErrorActionPreference = "Stop"
$InstallDirectory = [IO.Path]::GetFullPath($InstallDirectory)
$hostPath = Join-Path $InstallDirectory "nexload-native-host.exe"
$appPath = Join-Path $InstallDirectory "nexload.exe"
$chromiumManifest = Join-Path $InstallDirectory "nexload-host.json"
$firefoxManifest = Join-Path $InstallDirectory "nexload-host-firefox.json"
$id = "jmkikibijlpcmekananblcbclolgnmli"
$geckoId = "nexload@desktop.nexload"
$keys = @{
    Brave = "HKCU:\Software\Google\Chrome\NativeMessagingHosts\com.nexload.host"
    Chrome = "HKCU:\Software\Google\Chrome\NativeMessagingHosts\com.nexload.host"
    Edge = "HKCU:\Software\Microsoft\Edge\NativeMessagingHosts\com.nexload.host"
    Firefox = "HKCU:\Software\Mozilla\NativeMessagingHosts\com.nexload.host"
}
$names = if ($Browser -eq "All") { @("Brave","Chrome","Edge","Firefox") } else { @($Browser) }
if ($Action -eq "Register") {
    if (!(Test-Path -LiteralPath $hostPath -PathType Leaf) -or !(Test-Path -LiteralPath $appPath -PathType Leaf)) {
        throw "Install the release app and native host together first."
    }
    if ($hostPath -match '\\target\\') { throw "Target directory hosts cannot be registered." }
    $base = @{name="com.nexload.host";description="NexLoad native messaging host";path=$hostPath;type="stdio"}
    if (@($names | Where-Object { $_ -ne "Firefox" }).Count -gt 0) {
        $manifest = $base.Clone()
        $manifest.allowed_origins = @("chrome-extension://$id/")
        [IO.File]::WriteAllText($chromiumManifest,($manifest | ConvertTo-Json),[Text.UTF8Encoding]::new($false))
    }
    if ($names -contains "Firefox") {
        $manifest = $base.Clone()
        $manifest.allowed_extensions = @($geckoId)
        [IO.File]::WriteAllText($firefoxManifest,($manifest | ConvertTo-Json),[Text.UTF8Encoding]::new($false))
    }
    foreach ($name in $names) {
        $path = if ($name -eq "Firefox") { $firefoxManifest } else { $chromiumManifest }
        New-Item -Path $keys[$name] -Force | Out-Null
        Set-Item -LiteralPath $keys[$name] -Value $path
    }
} elseif ($Action -eq "Unregister") {
    foreach ($name in $names) {
        $path = if ($name -eq "Firefox") { $firefoxManifest } else { $chromiumManifest }
        if ((Test-Path -LiteralPath $keys[$name]) -and (Get-Item -LiteralPath $keys[$name]).GetValue("") -eq $path) {
            Remove-Item -LiteralPath $keys[$name]
        }
    }
} else {
    foreach ($name in $names) {
        $key = $keys[$name]
        $registered = if (Test-Path -LiteralPath $key) { (Get-Item -LiteralPath $key).GetValue("") } else { $null }
        $data = if ($registered -and (Test-Path -LiteralPath $registered -PathType Leaf)) {
            Get-Content -Raw -LiteralPath $registered | ConvertFrom-Json
        } else { $null }
        $expectedPath = if ($name -eq "Firefox") { $firefoxManifest } else { $chromiumManifest }
        $allowed = if ($name -eq "Firefox") { $data.allowed_extensions } else { $data.allowed_origins }
        $expectedId = if ($name -eq "Firefox") { $geckoId } else { "chrome-extension://$id/" }
        $ok = $registered -eq $expectedPath -and $data.path -eq $hostPath -and
            (Test-Path -LiteralPath $hostPath -PathType Leaf) -and (Test-Path -LiteralPath $appPath -PathType Leaf) -and
            $allowed -contains $expectedId -and $hostPath -notmatch '\\target\\'
        [PSCustomObject]@{Browser=$name;Status=if ($ok) {"OK"} else {"Mismatch or missing"};Registry=$key;Manifest=$registered;Host=$data.path;ExpectedId=$expectedId;Allowed=($allowed -join ", ")}
    }
}
