# Embed the Windows SDK UIA interfaces so the deployed worker remains a single executable.
param([Parameter(Mandatory)][string]$OutputPath)
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
$framework = Join-Path $env:SystemRoot 'Microsoft.NET\Framework64\v4.0.30319'
$tools = Get-ItemPropertyValue 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Microsoft SDKs\NETFXSDK\4.8\WinSDK-NetFx40Tools-x64' InstallationFolder
$interop = Join-Path (Split-Path -Parent $OutputPath) 'NativeUI.dll'
& (Join-Path $tools 'TlbImp.exe') "$env:SystemRoot\System32\UIAutomationCore.dll" /namespace:NativeUI "/out:$interop" /silent
if ($LASTEXITCODE) { exit $LASTEXITCODE }
& "$framework\csc.exe" "/lib:$framework\WPF" "/link:$interop" "/out:$OutputPath" '@ui_automation.rsp'
exit $LASTEXITCODE
