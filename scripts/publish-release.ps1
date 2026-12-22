<#
.SYNOPSIS
    Build single-exe RWhatsapp-Setup.exe installer and publish a GitHub Release for all devices.
.EXAMPLE
    .\publish-release.ps1 -Version 0.2.0
#>
param(
    [Parameter(Mandatory = $true)]
    [string]$Version,

    [string]$Repo = "hhh-MBL/RWhatsapp",
    [string]$RepoDir = "C:\Users\almon\Documents\Codex\2026-12-09\che\work\rwhatsapp-client",
    [string]$BundleDir = "D:\AlmondPrivateVault\RWhatsapp",
    [string]$Notes = "Updated RWhatsapp Desktop release."
)

$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$tag = if ($Version.StartsWith("v")) { $Version } else { "v$Version" }
$verClean = $tag.TrimStart("v")

# 1. Package payload.zip for the embedded installer
$installerDir = Join-Path $RepoDir "installer"
$payloadZip = Join-Path $installerDir "payload.zip"
if (Test-Path $payloadZip) { Remove-Item -Force $payloadZip }

$files = @(
    (Join-Path $BundleDir "RWhatsapp.exe"),
    (Join-Path $BundleDir "RWhatsapp-daemon.exe"),
    (Join-Path $BundleDir "RWhatsapp-cli.exe")
)
$ofl = Join-Path $BundleDir "NotoColorEmoji-OFL.txt"
if (Test-Path $ofl) { $files += $ofl }

foreach ($f in $files) {
    if (-not (Test-Path $f)) { throw "Missing required file: $f" }
}

Write-Host "Packaging embedded payload.zip..."
Compress-Archive -Path $files -DestinationPath $payloadZip -Force

# 2. Sync version in installer/Cargo.toml and build RWhatsapp-Setup.exe
$instToml = Join-Path $installerDir "Cargo.toml"
$tomlText = Get-Content -Raw $instToml
$tomlText = $tomlText -replace '(?m)^version = "[^"]+"', "version = `"$verClean`""
Set-Content -Path $instToml -Value $tomlText -NoNewline

Write-Host "Building RWhatsapp-Setup.exe..."
cargo build --release --manifest-path $instToml
if ($LASTEXITCODE -ne 0) { throw "Failed to build RWhatsapp-Setup.exe" }

$setupBuilt = Join-Path $installerDir "target\release\RWhatsapp-Setup.exe"
$setupOut = Join-Path $BundleDir "RWhatsapp-Setup.exe"
Copy-Item -Force $setupBuilt $setupOut
Write-Host "Copied single-file installer to $setupOut"

# 3. Publish GitHub Release with RWhatsapp-Setup.exe
$owner = $Repo.Split("/")[0]
$credInput = "protocol=https`nhost=github.com`nusername=$owner`n"
$credOut = $credInput | git credential fill
$tokenLine = ($credOut | Where-Object { $_ -like "password=*" } | Select-Object -First 1)
if (-not $tokenLine) {
    throw "Could not retrieve GitHub credentials for $owner from Git Credential Manager."
}
$token = $tokenLine.Substring("password=".Length).Trim()

$headers = @{
    "Authorization" = "Bearer $token"
    "Accept"        = "application/vnd.github+json"
    "User-Agent"    = "rwhatsapp-publisher"
}

try {
    $existing = Invoke-RestMethod -Method Get -Uri "https://api.github.com/repos/$Repo/releases/tags/$tag" -Headers $headers
    if ($existing.id) {
        Write-Host "Replacing existing release $tag..."
        Invoke-RestMethod -Method Delete -Uri "https://api.github.com/repos/$Repo/releases/$($existing.id)" -Headers $headers | Out-Null
    }
} catch {}

Write-Host "Creating GitHub Release $tag on $Repo..."
$body = @{
    tag_name   = $tag
    name       = "RWhatsapp $tag"
    body       = $Notes
    draft      = $false
    prerelease = $false
} | ConvertTo-Json

$release = Invoke-RestMethod -Method Post -Uri "https://api.github.com/repos/$Repo/releases" -Headers $headers -Body $body -ContentType "application/json"
$uploadUrl = ($release.upload_url -replace '\{\?name,label\}$', '') + "?name=RWhatsapp-Setup.exe"

Write-Host "Uploading RWhatsapp-Setup.exe..."
$uploadHeaders = @{
    "Authorization" = "Bearer $token"
    "Accept"        = "application/vnd.github+json"
    "User-Agent"    = "rwhatsapp-publisher"
    "Content-Type"  = "application/octet-stream"
}
$asset = Invoke-RestMethod -Method Post -Uri $uploadUrl -Headers $uploadHeaders -InFile $setupOut

Write-Host "Published! Release URL: $($release.html_url)"
Write-Host "Installer URL: $($asset.browser_download_url)"
