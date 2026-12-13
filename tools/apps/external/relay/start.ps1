param(
    [Parameter(Mandatory = $true)]
    [string] $Binary,
    [string] $Config,
    [string] $BindAddress = '0.0.0.0:37197'
)

# Starts a native relay with a reusable private registration key on Windows.
$ErrorActionPreference = 'Stop'
if (-not $PSBoundParameters.ContainsKey('Config')) {
    $Config = Join-Path $PSScriptRoot 'relay.env'
}
$relayBinary = (Resolve-Path -LiteralPath $Binary).Path
if (-not (Test-Path -LiteralPath $relayBinary -PathType Leaf)) {
    throw 'The relay binary must be an executable file for this computer.'
}
if (-not (Test-Path -LiteralPath $Config)) {
    $relayRandom = [System.Security.Cryptography.RandomNumberGenerator]::Create()
    try {
        $relayBytes = New-Object byte[] 32
        $relayRandom.GetBytes($relayBytes)
        $relayToken = ([System.BitConverter]::ToString($relayBytes)).Replace('-', '').ToLowerInvariant()
    } finally {
        $relayRandom.Dispose()
    }
    $relayText = "OPERIT_RELAY_BIND=$BindAddress`nOPERIT_RELAY_TOKEN=$relayToken`n"
    $relayStream = [System.IO.File]::Open($Config, [System.IO.FileMode]::CreateNew)
    try {
        $relayContent = [System.Text.Encoding]::UTF8.GetBytes($relayText)
        $relayStream.Write($relayContent, 0, $relayContent.Length)
    } finally {
        $relayStream.Dispose()
    }
    $relayAcl = New-Object System.Security.AccessControl.FileSecurity
    $relayAcl.SetAccessRuleProtection($true, $false)
    $relayUser = [System.Security.Principal.WindowsIdentity]::GetCurrent().User
    $relayAcl.SetOwner($relayUser)
    $relayRule = New-Object System.Security.AccessControl.FileSystemAccessRule($relayUser, 'FullControl', 'Allow')
    $relayAcl.AddAccessRule($relayRule)
    Set-Acl -LiteralPath $Config -AclObject $relayAcl
}
$relayValues = @{}
foreach ($relayLine in [System.IO.File]::ReadAllLines((Resolve-Path -LiteralPath $Config).Path)) {
    if ([string]::IsNullOrWhiteSpace($relayLine)) { continue }
    $relayParts = $relayLine.Split('=', 2)
    if ($relayParts.Count -ne 2 -or $relayParts[0] -notin @('OPERIT_RELAY_BIND', 'OPERIT_RELAY_TOKEN', 'OPERIT_RELAY_ADMIN_TOKEN', 'OPERIT_RELAY_STUN_BIND', 'OPERIT_RELAY_STUN_URLS')) {
        throw 'Invalid relay.env entry; expected a documented OPERIT_RELAY setting.'
    }
    if ($relayValues.ContainsKey($relayParts[0])) { throw 'Duplicate relay.env entry.' }
    $relayValues.Add($relayParts[0], $relayParts[1])
}
if (-not $relayValues.ContainsKey('OPERIT_RELAY_BIND') -or -not $relayValues.ContainsKey('OPERIT_RELAY_TOKEN')) {
    throw 'relay.env must contain OPERIT_RELAY_BIND and OPERIT_RELAY_TOKEN (server access token).'
}
$relayPrevious = @{}
try {
    # Use the file-owned server credential without inheriting retired token-list settings.
    foreach ($relayName in @('OPERIT_RELAY_TOKEN', 'OPERIT_RELAY_TOKENS', 'OPERIT_RELAY_ADMIN_TOKEN')) {
        $relayPrevious[$relayName] = [Environment]::GetEnvironmentVariable($relayName, 'Process')
        [Environment]::SetEnvironmentVariable($relayName, $null, 'Process')
    }
    foreach ($relayName in $relayValues.Keys) {
        if (-not $relayPrevious.ContainsKey($relayName)) {
            $relayPrevious[$relayName] = [Environment]::GetEnvironmentVariable($relayName, 'Process')
        }
        [Environment]::SetEnvironmentVariable($relayName, $relayValues[$relayName], 'Process')
    }
    Write-Host "Relay registration settings: $Config"
    if ($relayValues.ContainsKey('OPERIT_RELAY_ADMIN_TOKEN')) { Write-Host 'Web console: /admin (use HTTPS or localhost)' }
    Write-Host 'Keep this window running. Press Ctrl+C to stop.'
    & $relayBinary
    if ($LASTEXITCODE -ne 0) { throw "Relay exited with code $LASTEXITCODE" }
} finally {
    foreach ($relayName in $relayPrevious.Keys) {
        [Environment]::SetEnvironmentVariable($relayName, $relayPrevious[$relayName], 'Process')
    }
}
