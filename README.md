<p align="center">
  <img src="assets/brand/glyph_logo.svg" alt="GLYPH Logo" width="88" height="88" />
</p>

<h1 align="center">GLYPH</h1>

<p align="center">
  <strong>Your clipboard, refined.</strong><br/>
  Native Rust Windows clipboard manager — instant, private, encrypted, and lightweight.
</p>

<p align="center">
  <a href="https://github.com/KanzuXHorizon/glyph-clipboard/releases/latest"><img src="https://img.shields.io/github/v/release/KanzuXHorizon/glyph-clipboard?color=A8C0FF&label=release&style=flat-square" alt="Release" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2011%20%7C%2010-2563EB?style=flat-square" alt="Platform" />
  <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20iced%20%28tiny--skia%29-212329?style=flat-square" alt="Rust" />
  <img src="https://img.shields.io/badge/RAM-~12%20MiB-79E2FF?style=flat-square" alt="RAM" />
  <img src="https://img.shields.io/badge/license-MIT-green?style=flat-square" alt="MIT License" />
</p>

<p align="center">
  <a href="#-download--quick-start"><strong>Download v0.1.0</strong></a> ·
  <a href="#-showcase">Screenshots</a> ·
  <a href="#-why-glyph">Why GLYPH</a> ·
  <a href="#-keyboard-shortcuts">Shortcuts</a> ·
  <a href="#-security--privacy">Security</a>
</p>

---

## ✨ Why GLYPH?

Windows `Win + V` is simple, but basic. Electron/WebView2 clipboard managers feel heavy. **GLYPH** is a single-binary native Rust utility built to stay resident all day at **~11–13 MiB Private Bytes** with zero browser runtime, zero cloud sync, and encrypted local storage.

| Capability | GLYPH | Windows `Win + V` | Typical Electron / WebView2 App |
| :--- | :---: | :---: | :---: |
| **Runtime** | Single native Rust `.exe` (no console) | Built-in | Chromium / WebView2 |
| **Idle Private Bytes** | **~11–13 MiB** | Low | 80–250+ MiB |
| **Encryption at rest** | **DPAPI + AES-256-GCM + keyed BLAKE3** | OS default | Often plaintext SQLite |
| **Search** | Sub-millisecond Vietnamese-folded index + Tier 2 deep search | None | Basic |
| **Detached Preview Window** | **Native resizable multi-tab workspace** (full text, syntax, JSON, full-res images) | None | Usually embedded |
| **Smart Deduplication** | Reuses ID, bumps `copy_count`, keeps `created_at` & pinned order | Basic | Varies |
| **Drag & Drop Reordering** | **Manual order persisted in SQLite** (independent of timestamps) | None | Varies |
| **Cloud / Telemetry** | **Zero — 100% local offline** | Optional cloud sync | Varies |

---

## 📸 Showcase

<p align="center">
  <img src="docs/images/history-popup.png" alt="GLYPH History Popup" width="46%" />
  &nbsp;&nbsp;
  <img src="docs/images/pinned-manual.png" alt="GLYPH Pinned Manual Order" width="46%" />
</p>

<p align="center">
  <img src="docs/images/preview-workspace.png" alt="GLYPH Detached Preview Workspace (Full Vietnamese Text)" width="46%" />
  &nbsp;&nbsp;
  <img src="docs/images/preview-json.png" alt="GLYPH Multi-tab JSON Syntax Viewer" width="46%" />
</p>

<p align="center">
  <img src="docs/images/brand-sheet.png" alt="GLYPH Brand Kit" width="88%" />
</p>

---

## 🚀 Key Features

- **Instant `Win + V` Replacement** — Floating popup (`510 × 600` DIP) with **no taskbar tab** (`WS_EX_TOOLWINDOW`), auto-hides back to tray on focus loss, and intercepts `Win + V` cleanly without leaking Windows' native popup.
- **Native Multi-Window Preview Workspace (`Ctrl + O`)** — Separate resizable window (`800 × 600` default) with the GLYPH brand icon, multi-tab strip (up to 5 tabs), Always-on-Top pin toggle, **selectable read-only text** (`Ctrl+C` without entering Edit), and multi-line editing draft mode.
- **Rich Content Intelligence** —
  - **Code:** Syntax highlighting (Rust, Python, TypeScript, JS, JSON, etc.) + font zoom + wrap toggle.
  - **JSON:** Validation, pretty/compact copy, and syntax colors.
  - **Images:** Full-resolution clipboard `CF_DIB` viewer (`Fit`, `100%`, zoom `−/+`, `Copy original`, `Save image`).
  - **Links & Colors:** Safe URL scheme validation, tracking-param stripping, and HEX/RGB/HSL swatch actions.
- **Smart Clipboard Engine** — Separates `created_at`, `last_copied_at`, `last_used_at`, `copy_count`, and `manual_order`. Re-copying an existing item brings it to the top of *Recent* without duplicating or scrambling *Pinned*.
- **Persistent Drag & Drop + Snippets** — Reorder *Pinned*, *Snippets*, or *History* (in *Manual order* mode) with drag handles, insertion indicator, keyboard `↑`/`↓` fallback, and atomic SQLite persistence.
- **Resident System Tray Lifecycle** — Closing the popup (`X` or `Esc`) hides it to the tray; clipboard capture and `Win + V` remain active until you pick `Exit GLYPH`. Click or double-click the tray icon to reopen.

---

## 📦 Download & Quick Start

### Option 1 — One-Click Installer (Recommended)
1. Download **`GLYPH-Setup-v0.1.0.exe`** from the [Releases](https://github.com/KanzuXHorizon/glyph-clipboard/releases/latest) page.
2. Double-click it (or run `GLYPH-Setup-v0.1.0.exe --silent`). It will:
   - Install to `%LOCALAPPDATA%\Programs\GLYPH\glyph.exe` (no admin required)
   - Enable **Start with Windows** (silent tray launch via `--background`)
   - Disable Windows native **`Win + V`** history (while keeping **`Win + ;`** Emoji Picker enabled)
   - Add a **Start Menu shortcut** and register in **Windows Settings → Installed Apps** for clean uninstall
   - Start GLYPH immediately in your system tray

### Option 2 — Portable ZIP
Download **`glyph-v0.1.0-win64-portable.zip`**, extract anywhere, and run `glyph.exe` directly (or `Install-GLYPH.ps1 -Autostart`).

You can toggle **Start with Windows** and **Replace Windows Win + V** anytime inside **GLYPH Settings → Windows Integration**.

---

## ⌨️ Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Win + V` | Toggle floating clipboard popup (no taskbar tab) |
| `↑` / `↓` | Navigate items (auto-scrolls selection into view) |
| `Enter` | Copy & paste to original window |
| `Shift + Enter` | Paste as plain text |
| `Ctrl + Enter` | Copy only (keep popup open) |
| `Ctrl + O` | Open item in detached Preview Workspace |
| `Ctrl + P` | Pin / unpin selected item |
| `Shift + F10` | Open context menu |
| `Ctrl + 1..4` | Switch tabs (`History`, `Pinned`, `Snippets`, `Vault`) |
| `Ctrl + ,` | Open Settings |
| `Esc` | Close overlay, or hide popup to tray |

---

## 🔐 Security & Privacy

- **Option A Encryption:** Random 256-bit master key protected by Windows DPAPI (`CryptProtectData`); all payloads, source window titles, MIME types, and search projections are encrypted with **AES-256-GCM**.
- **No Plaintext FTS5:** Search uses a bounded in-memory projection (Vietnamese diacritic folding) + cancellable Tier 2 deep search over decrypted chunks.
- **Independent Vault Domain:** Separate Argon2id key wrapping domain excluded from normal history, previews, and search.
- **OS Privacy Flags & Secret Gate:** Honors `ExcludeClipboardContentFromMonitorProcessing` and `CanIncludeInClipboardHistory = 0`, plus built-in secret/token detection.
- **Honest Threat Model:** Protects data at rest against casual disk inspection and other OS users. Cannot defend against malware already running as your same Windows user, RAM dumps, or pagefile forensics while unlocked.

---

## 🛠️ Build from Source

Requires Rust (`stable` toolchain) on Windows:

```powershell
git clone https://github.com/KanzuXHorizon/glyph-clipboard.git
cd glyph-clipboard
cargo test --features ui
cargo build --release --features ui
```

The release binary is produced at `target/release/glyph.exe` (`tiny-skia` software renderer only — no `wgpu`, WebView2, or Electron).

---

## 📄 License

Released under the [MIT License](LICENSE). © 2026 [KanzuXHorizon](https://github.com/KanzuXHorizon).
