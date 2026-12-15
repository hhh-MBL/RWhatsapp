<#
.SYNOPSIS
    Package OxideZap Windows binaries and publish a new GitHub Release for all devices.
.EXAMPLE
    .\publish-release.ps1 -Version 0.2.0
#>
param(
    [Parameter(Mandatory = $true)]
    [string]$Version,

    [string]$Repo = "hhh-MBL/oxidezap-whatsapp",
    [string]$BundleDir = "C:\Users\almon\Documents\Codex\2026-12-09\che\outputs\OxideZap-WhatsApp",
    [string]$Notes = "Updated OxideZap WhatsApp Desktop release."
)

$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$tag = if ($Version.StartsWith("v")) { $Version } else { "v$Version" }
$zipName = "oxidezap-windows-x86_64.zip"
$zipPath = Join-Path $env:TEMP $zipName

if (Test-Path $zipPath) { Remove-Item -Force $zipPath }

$files = @(
    (Join-Path $BundleDir "oxidezap.exe"),
    (Join-Path $BundleDir "oxidezapd.exe"),
    (Join-Path $BundleDir "oxidezap-cli.exe")
)
$ofl = Join-Path $BundleDir "NotoColorEmoji-OFL.txt"
if (Test-Path $ofl) { $files += $ofl }

foreach ($f in $files) {
    if (-not (Test-Path $f)) { throw "Missing required file: $f" }
}

Write-Host "Packaging $zipName..."
Compress-Archive -Path $files -DestinationPath $zipPath -Force

# Retrieve GitHub token from Git Credential Manager for hhh-MBL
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
    "User-Agent"    = "oxidezap-publisher"
}

Write-Host "Creating GitHub Release $tag on $Repo..."
$body = @{
    tag_name   = $tag
    name       = "OxideZap $tag"
    body       = $Notes
    draft      = $false
    prerelease = $false
} | ConvertTo-Json

$release = Invoke-RestMethod -Method Post -Uri "https://api.github.com/repos/$Repo/releases" -Headers $headers -Body $body -ContentType "application/json"
$uploadUrl = ($release.upload_url -replace '\{\?name,label\}$', '') + "?name=$zipName"

Write-Host "Uploading $zipName..."
$uploadHeaders = @{
    "Authorization" = "Bearer $token"
    "Accept"        = "application/vnd.github+json"
    "User-Agent"    = "oxidezap-publisher"
    "Content-Type"  = "application/zip"
}
$asset = Invoke-RestMethod -Method Post -Uri $uploadUrl -Headers $uploadHeaders -InFile $zipPath

Write-Host "Published! Release URL: $($release.html_url)"
Write-Host "Asset URL: $($asset.browser_download_url)"
