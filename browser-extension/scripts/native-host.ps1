param(
    [Parameter(Mandatory = $true)]
    [ValidateSet("Register", "Unregister")]
    [string]$Action,
    [string]$HostDirectory = (Join-Path $PSScriptRoot "../../src-tauri/target/release")
)
$ErrorActionPreference = "Stop"
$hostName = "com.nexload.host"
$extensionId = "jmkikibijlpcmekananblcbclolgnmli"
$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot "../.."))
$manifestDir = Join-Path $root ".native-host-test"
$manifestPath = Join-Path $manifestDir "chromium-host.json"
$keys = @(
    "HKCU:\Software\Google\Chrome\NativeMessagingHosts\$hostName",
    "HKCU:\Software\Microsoft\Edge\NativeMessagingHosts\$hostName"
)
if ($Action -eq "Register") {
    $hostExe = [System.IO.Path]::GetFullPath((Join-Path $HostDirectory "nexload-native-host.exe"))
    $appExe = Join-Path ([System.IO.Path]::GetDirectoryName($hostExe)) "nexload.exe"
    if (!(Test-Path -LiteralPath $hostExe -PathType Leaf) -or !(Test-Path -LiteralPath $appExe -PathType Leaf)) {
        throw "Build both binaries first with cargo build --manifest-path src-tauri/Cargo.toml --bins."
    }
    foreach ($key in $keys) {
        if (Test-Path -LiteralPath $key) {
            $existing = (Get-Item -LiteralPath $key).GetValue("")
            if ($existing -ne $manifestPath) { throw "Refusing to replace an existing registration at $key" }
        }
    }
    [System.IO.Directory]::CreateDirectory($manifestDir) | Out-Null
    $manifest = @{
        name = $hostName
        description = "NexLoad development native host"
        path = $hostExe
        type = "stdio"
        allowed_origins = @("chrome-extension://$extensionId/")
    } | ConvertTo-Json -Depth 4
    [System.IO.File]::WriteAllText($manifestPath, $manifest, [System.Text.UTF8Encoding]::new($false))
    foreach ($key in $keys) {
        New-Item -Path $key -Force | Out-Null
        Set-Item -LiteralPath $key -Value $manifestPath
    }
    Write-Output "Registered Chrome and Edge for extension $extensionId."
} else {
    foreach ($key in $keys) {
        if (Test-Path -LiteralPath $key) {
            $existing = (Get-Item -LiteralPath $key).GetValue("")
            if ($existing -eq $manifestPath) { Remove-Item -LiteralPath $key }
            else { Write-Warning "Leaving registration owned by another installation: $key" }
        }
    }
    if (Test-Path -LiteralPath $manifestPath -PathType Leaf) { Remove-Item -LiteralPath $manifestPath }
    Write-Output "Removed this workspace's test registrations."
}
