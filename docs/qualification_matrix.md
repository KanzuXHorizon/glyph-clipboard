# GLYPH qualification matrix

Status reflects actual verification performed on this machine (`rustc 1.96.0`, `cargo 1.96.0`). Unexecuted interactive desktop tests are explicitly marked **NOT RUN**.

| Check | Status | Notes |
| --- | --- | --- |
| Automated unit & integration tests | PASS (`31/31`) | P1–P6 suites green with `--features ui` |
| `wgpu` removed from dependency tree | PASS | `cargo tree -i wgpu --all-features` returns none |
| Privacy canary (DB/WAL/blobs/backups) | PASS (automated) | Zero plaintext occurrences found |
| Hybrid storage `10K` / `50K` index build | PASS (measured) | `22.8 ms` (10K), `108.5 ms` (50K) at `16 KiB` |
| Option A DPAPI + AES-GCM + Argon2id wrap | PASS (automated) | Wrong passphrase and tamper rejected |
| Registry untouched (`EnableClipboardHistory=1`) | PASS (verified) | Zero persistent writes made |
| 100× live `Win + V` interception | NOT RUN | Requires interactive desktop |
| Paste matrix (Notepad/VS Code/Edge/Terminal/Explorer) | NOT RUN | Requires interactive desktop |
| Elevated-window UIPI manual-paste fallback | NOT RUN | Requires interactive Admin window |
| Vietnamese IME (Telex / VNI) | NOT RUN | Requires interactive desktop |
| DPI 100% / 125% / 150% / 200% & multi-monitor | NOT RUN | Primary screen measured at 100% |
| Dark/Light/HC screenshot visual review | NOT RUN | Headless shell environment |
| Explorer restart & session lock live test | NOT RUN | `TaskbarCreated` handler compiled |
| 1,000 popup lifecycle leak test | NOT RUN | Requires interactive desktop |
| 24-hour idle stability run | NOT RUN | Exceeds session window |
| Installer / uninstaller packaging | NOT RUN | Unsigned portable `glyph.exe` built |
