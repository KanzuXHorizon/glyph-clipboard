GLYPH v0.1.0 — Your clipboard, refined.
Native Rust · Local only · Encrypted (DPAPI + AES-256-GCM) · No WebView2 / Electron

QUICK START
1. Run `glyph.exe` directly (portable) OR run `powershell -ExecutionPolicy Bypass -File Install-GLYPH.ps1`.
   To start with Windows: `Install-GLYPH.ps1 -Autostart`
2. Press `Win + V` to toggle the floating popup (no taskbar tab).
   Double-click (or click) the GLYPH icon in the system tray to open/focus the popup.
3. Closing the popup (`X` or `Esc`) hides it to the tray; GLYPH stays running in the background.
   Right-click the tray icon -> `Exit GLYPH` to quit completely.

KEYBOARD SHORTCUTS
- Up / Down     Navigate items
- Enter         Copy & Paste (in Win+V mode)
- Shift+Enter   Paste as plain text
- Ctrl+Enter    Copy only
- Ctrl+O        Open Preview Workspace (separate resizable window, full text/image)
- Ctrl+P        Pin / unpin item
- Shift+F10     Open context menu
- Ctrl+1..4     Switch tabs (History, Pinned, Snippets, Vault)
- Ctrl+,        Open Settings
- Esc           Close overlay, or hide popup to tray

PRIVACY & LIMITATIONS
- All data is stored locally under `%LOCALAPPDATA%\glyph-clipboard` and encrypted with AES-256-GCM.
- No cloud sync, no telemetry, no browser runtime.
- `EnableClipboardHistory` in Windows Registry is NOT modified automatically.
- To uninstall: run `Uninstall-GLYPH.ps1` (add `-RemoveData` to delete your encrypted history DB).
