$ErrorActionPreference = "Stop"

$runtimeDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$downloadsDir = Join-Path $runtimeDir "downloads"
$sourcesDir = Join-Path $runtimeDir "sources"

New-Item -ItemType Directory -Force -Path $downloadsDir | Out-Null
New-Item -ItemType Directory -Force -Path $sourcesDir | Out-Null

$items = @(
    @{
        Name = "busybox-1.38.0"
        Url = "https://busybox.net/downloads/busybox-1.38.0.tar.bz2"
        FallbackUrls = @("https://sources.buildroot.net/busybox/busybox-1.38.0.tar.bz2")
        Archive = "busybox-1.38.0.tar.bz2"
        Sha256 = "34F9EA6FF8636F2C9241153B9114EEFA9E65674A45318AE1EF95BB5F31C53BB2"
        Extracted = "busybox-1.38.0"
    },
    @{
        Name = "termux-proot-v5.1.107.78"
        Url = "https://github.com/termux/proot/archive/refs/tags/v5.1.107.78.tar.gz"
        Archive = "termux-proot-v5.1.107.78.tar.gz"
        Sha256 = "F3377BA49DCD833370420C34C5081B4C243ECBB85B2A9881A4F4586012599AFA"
        Extracted = "proot-5.1.107.78"
    },
    @{
        Name = "talloc-2.4.3"
        Url = "https://www.samba.org/ftp/talloc/talloc-2.4.3.tar.gz"
        Archive = "talloc-2.4.3.tar.gz"
        Sha256 = "DC46C40B9F46BB34DD97FE41F548B0E8B247B77A918576733C528E83ABD854DD"
        Extracted = "talloc-2.4.3"
    },
    @{
        Name = "bash-5.2.37"
        Url = "https://ftp.gnu.org/gnu/bash/bash-5.2.37.tar.gz"
        Archive = "bash-5.2.37.tar.gz"
        Sha256 = "9599B22ECD1D5787AD7D3B7BF0C59F312B3396D1E281175DD1F8A4014DA621FF"
        Extracted = "bash-5.2.37"
    }
)

foreach ($item in $items) {
    $archivePath = Join-Path $downloadsDir $item.Archive
    $temporaryPath = "$archivePath.download"
    $urls = @($item.Url)
    if ($item.FallbackUrls) { $urls += $item.FallbackUrls }
    $downloaded = $false
    foreach ($url in $urls) {
        Remove-Item -LiteralPath $temporaryPath -Force -ErrorAction SilentlyContinue
        Write-Host "Downloading $($item.Name) from $url"
        try {
            Invoke-WebRequest -Uri $url -OutFile $temporaryPath -TimeoutSec 45
            $downloaded = $true
            break
        } catch {
            Remove-Item -LiteralPath $temporaryPath -Force -ErrorAction SilentlyContinue
            Write-Warning "Download failed for $url : $($_.Exception.Message)"
        }
    }
    if (-not $downloaded) {
        throw "All source downloads failed for $($item.Name)"
    }

    # Only transport failures use the fallback. A checksum mismatch always stops
    # the build, and unverified/partial bytes never replace the pinned archive.
    try {
        $actualSha256 = (Get-FileHash -Algorithm SHA256 -Path $temporaryPath).Hash.ToUpperInvariant()
        if ($actualSha256 -ne $item.Sha256) {
            throw "$($item.Archive) SHA256 mismatch: $actualSha256"
        }
        Move-Item -LiteralPath $temporaryPath -Destination $archivePath -Force
    } finally {
        Remove-Item -LiteralPath $temporaryPath -Force -ErrorAction SilentlyContinue
    }

    $extractPath = Join-Path $sourcesDir $item.Extracted
    if (Test-Path $extractPath) {
        Remove-Item -LiteralPath $extractPath -Recurse -Force
    }

    tar -xf $archivePath -C $sourcesDir
    if ($LASTEXITCODE -ne 0) {
        throw "$($item.Archive) extraction failed with exit code $LASTEXITCODE"
    }
}
