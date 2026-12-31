# Embed the Windows SDK UIA interfaces so the deployed worker remains a single executable.
param([Parameter(Mandatory)][string]$OutputPath)
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
$framework = Join-Path $env:SystemRoot 'Microsoft.NET\Framework64\v4.0.30319'
$tools = $null
try {
    $tools = Get-ItemPropertyValue 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Microsoft SDKs\NETFXSDK\4.8\WinSDK-NetFx40Tools-x64' InstallationFolder
} catch {
    $tools = $null
}
$interop = $null
if ($tools) {
    $tlbImp = Join-Path $tools 'TlbImp.exe'
    if (Test-Path -LiteralPath $tlbImp) {
        $interop = Join-Path (Split-Path -Parent $OutputPath) 'NativeUI.dll'
        & $tlbImp "$env:SystemRoot\System32\UIAutomationCore.dll" /namespace:UIAutomationClient "/out:$interop" /silent
        if ($LASTEXITCODE) { exit $LASTEXITCODE }
    }
}
if (-not $interop) {
    $candidates = @()
    $sdkBin = 'C:\Program Files (x86)\Windows Kits\10\bin'
    if (Test-Path -LiteralPath $sdkBin) {
        $candidates += Get-ChildItem -LiteralPath $sdkBin -Recurse -Filter 'Interop.UIAutomationClient.dll' -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match '\\x64\\' } |
            Sort-Object FullName -Descending |
            Select-Object -ExpandProperty FullName
    }
    $candidates += 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\Extensions\TestPlatform\Interop.UIAutomationClient.dll'
    $interop = $candidates | Where-Object { $_ -and (Test-Path -LiteralPath $_) } | Select-Object -First 1
    if (-not $interop) {
        throw 'TlbImp.exe and Interop.UIAutomationClient.dll are both unavailable'
    }
}
& "$framework\csc.exe" "/lib:$framework\WPF" "/link:$interop" "/out:$OutputPath" '@ui_automation.rsp'
exit $LASTEXITCODE
