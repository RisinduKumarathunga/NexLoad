param([Parameter(Mandatory=$true)][ValidateSet("Register","Unregister","Check")][string]$Action)
$ErrorActionPreference = "Stop"
& (Join-Path $PSScriptRoot "browser-integration.ps1") -Action $Action
