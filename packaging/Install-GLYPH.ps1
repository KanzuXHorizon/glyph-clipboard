param(
    [switch]$Autostart
)
$ErrorActionPreference = "Stop"

$srcExe = Join-Path $PSScriptRoot "glyph.exe"
if (-not (Test-Path $srcExe)) {
    throw "glyph.exe not found beside Install-GLYPH.ps1."
}

$installDir = Join-Path $env:LOCALAPPDATA "Programs\GLYPH"
$dstExe = Join-Path $installDir "glyph.exe"

Stop-Process -Name glyph -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 300

New-Item -ItemType Directory -Path $installDir -Force | Out-Null
Copy-Item -Path $srcExe -Destination $dstExe -Force

# Start Menu shortcut
$startMenu = [Environment]::GetFolderPath("StartMenu")
$shortcutPath = Join-Path $startMenu "Programs\GLYPH.lnk"
$ws = New-Object -ComObject WScript.Shell
$sc = $ws.CreateShortcut($shortcutPath)
$sc.TargetPath = $dstExe
$sc.WorkingDirectory = $installDir
$sc.IconLocation = "$dstExe,0"
$sc.Description = "GLYPH — Native Windows Clipboard Manager"
$sc.Save()

# Opt-in autostart (only if -Autostart is explicitly passed)
if ($Autostart) {
    $runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
    Set-ItemProperty -Path $runKey -Name "GLYPH" -Value "`"$dstExe`""
    Write-Host "Autostart enabled in HKCU Run."
} else {
    Write-Host "Autostart NOT enabled (pass -Autostart to start GLYPH at Windows sign-in)."
}

# Disable Windows native Win+V Clipboard History (Win+; Emoji Picker remains enabled).
$cbKey = "HKCU:\Software\Microsoft\Clipboard"
if (-not (Test-Path $cbKey)) {
    New-Item -Path $cbKey -Force | Out-Null
}
$dataDir = Join-Path $env:LOCALAPPDATA "glyph-clipboard"
New-Item -ItemType Directory -Path $dataDir -Force | Out-Null
$backupFile = Join-Path $dataDir "clipboard_takeover_backup.txt"
if (-not (Test-Path $backupFile)) {
    $prev = (Get-ItemProperty -Path $cbKey -Name "EnableClipboardHistory" -ErrorAction SilentlyContinue).EnableClipboardHistory
    if ($null -eq $prev) { "ABSENT" | Set-Content $backupFile } else { "$prev" | Set-Content $backupFile }
}
Set-ItemProperty -Path $cbKey -Name "EnableClipboardHistory" -Value 0 -Type DWord

Write-Host "Installed GLYPH to: $dstExe"
Write-Host "Start Menu shortcut: $shortcutPath"
Write-Host "Windows native Win+V Clipboard History disabled (Win+; Emoji Picker stays enabled)."
