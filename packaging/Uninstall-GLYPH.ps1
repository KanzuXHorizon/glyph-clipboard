param(
    [switch]$RemoveData
)
$ErrorActionPreference = "Stop"

Stop-Process -Name glyph -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 300

$installDir = Join-Path $env:LOCALAPPDATA "Programs\GLYPH"
if (Test-Path $installDir) {
    Remove-Item -Recurse -Force $installDir
    Write-Host "Removed $installDir"
}

$shortcutPath = Join-Path ([Environment]::GetFolderPath("StartMenu")) "Programs\GLYPH.lnk"
if (Test-Path $shortcutPath) {
    Remove-Item -Force $shortcutPath
    Write-Host "Removed shortcut $shortcutPath"
}

$runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
if (Get-ItemProperty -Path $runKey -Name "GLYPH" -ErrorAction SilentlyContinue) {
    Remove-ItemProperty -Path $runKey -Name "GLYPH"
    Write-Host "Removed HKCU Run autostart entry."
}

if ($RemoveData) {
    $dataDir = Join-Path $env:LOCALAPPDATA "glyph-clipboard"
    if (Test-Path $dataDir) {
        Remove-Item -Recurse -Force $dataDir
        Write-Host "Removed user clipboard database: $dataDir"
    }
} else {
    Write-Host "Preserved encrypted user data in %LOCALAPPDATA%\glyph-clipboard (pass -RemoveData to delete)."
}

Write-Host "GLYPH uninstalled."
