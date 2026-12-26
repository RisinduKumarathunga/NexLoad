param(
    [Parameter(Mandatory=$true)][ValidateSet("Register","Unregister","Check")][string]$Action,
    [ValidateSet("Brave","Chrome","Edge","All")][string]$Browser = "All",
    [string]$InstallDirectory = (Join-Path $env:LOCALAPPDATA "NexLoad")
)
$ErrorActionPreference = "Stop"
$hostPath = Join-Path $InstallDirectory "nexload-native-host.exe"
$appPath = Join-Path $InstallDirectory "nexload.exe"
$manifestPath = Join-Path $InstallDirectory "nexload-host.json"
$id = "jmkikibijlpcmekananblcbclolgnmli"
$keys = @{
    Brave = "HKCU:\Software\Google\Chrome\NativeMessagingHosts\com.nexload.host"
    Chrome = "HKCU:\Software\Google\Chrome\NativeMessagingHosts\com.nexload.host"
    Edge = "HKCU:\Software\Microsoft\Edge\NativeMessagingHosts\com.nexload.host"
}
$names = if ($Browser -eq "All") { @("Brave","Chrome","Edge") } else { @($Browser) }
if ($Action -eq "Register") {
    if ((!(Test-Path -LiteralPath $hostPath -PathType Leaf)) -or (!(Test-Path -LiteralPath $appPath -PathType Leaf))) { throw "Install the release app first." }
    if ([IO.Path]::GetFullPath($hostPath) -match '\\target\\') { throw "Target directory hosts cannot be registered." }
    $manifest = @{name="com.nexload.host";description="NexLoad native messaging host";path=$hostPath;type="stdio";allowed_origins=@("chrome-extension://$id/")} | ConvertTo-Json
    [IO.File]::WriteAllText($manifestPath,$manifest,[Text.UTF8Encoding]::new($false))
    foreach ($name in $names) {
        New-Item -Path $keys[$name] -Force | Out-Null
        Set-Item -LiteralPath $keys[$name] -Value $manifestPath
    }
} elseif ($Action -eq "Unregister") {
    foreach ($name in $names) {
        if ((Test-Path -LiteralPath $keys[$name]) -and (Get-Item -LiteralPath $keys[$name]).GetValue("") -eq $manifestPath) {
            Remove-Item -LiteralPath $keys[$name]
        }
    }
} else {
    foreach ($name in $names) {
        $key = $keys[$name]
        $registered = if (Test-Path -LiteralPath $key) { (Get-Item -LiteralPath $key).GetValue("") } else { $null }
        $data = if ($registered -and (Test-Path -LiteralPath $registered)) { Get-Content -Raw -LiteralPath $registered | ConvertFrom-Json } else { $null }
        [PSCustomObject]@{Browser=$name; Registry=$key; Manifest=$registered; Host=$data.path; HostExists=[bool]($data.path -and (Test-Path -LiteralPath $data.path)); RegistryNote=if ($name -eq "Brave") { "Brave uses Chrome registration on this installation" } else { "" }; ExpectedOrigin="chrome-extension://$id/"; AllowedOrigins=($data.allowed_origins -join ", ")}
    }
}
