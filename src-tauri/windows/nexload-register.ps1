param([Parameter(Mandatory = $true)][ValidateSet("Register", "Unregister")][string]$Action)
$ErrorActionPreference = "Stop"
$manifestPath = Join-Path $PSScriptRoot "nexload-host.json"
$hostPath = Join-Path $PSScriptRoot "nexload-native-host.exe"
$appPath = Join-Path $PSScriptRoot "nexload.exe"
$keys = @(
    "HKCU:\Software\Google\Chrome\NativeMessagingHosts\com.nexload.host",
    "HKCU:\Software\Microsoft\Edge\NativeMessagingHosts\com.nexload.host"
)
if ($Action -eq "Register") {
    if (!(Test-Path -LiteralPath $hostPath -PathType Leaf) -or !(Test-Path -LiteralPath $appPath -PathType Leaf)) {
        throw "NexLoad and its native host must be installed together."
    }
    $manifest = @{
        name = "com.nexload.host"
        description = "NexLoad native messaging host"
        path = $hostPath
        type = "stdio"
        allowed_origins = @("chrome-extension://jmkikibijlpcmekananblcbclolgnmli/")
    } | ConvertTo-Json -Depth 4
    [System.IO.File]::WriteAllText($manifestPath, $manifest, [System.Text.UTF8Encoding]::new($false))
    foreach ($key in $keys) {
        New-Item -Path $key -Force | Out-Null
        Set-Item -LiteralPath $key -Value $manifestPath
    }
} else {
    foreach ($key in $keys) {
        if ((Test-Path -LiteralPath $key) -and (Get-Item -LiteralPath $key).GetValue("") -eq $manifestPath) {
            Remove-Item -LiteralPath $key
        }
    }
    if (Test-Path -LiteralPath $manifestPath -PathType Leaf) { Remove-Item -LiteralPath $manifestPath }
}
