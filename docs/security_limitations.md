# GLYPH security & privacy limitations

Option A protects persisted clipboard records and blobs at rest using a Windows DPAPI-protected 256-bit random master key, domain-separated `AES-256-GCM` authenticated encryption, and keyed `BLAKE3` deduplication. Vault items use a separate cryptographic key domain and are excluded from normal search indexes, previews, diagnostics, and exports.

This model reduces casual disk inspection and accidental leakage. It does **not** guarantee absolute secrecy against every threat.

## Known limitations

1. **RAM exposure:** decrypted plaintext exists in process memory while items are indexed (capped at 256 B per History item), previewed, pasted, or stored in `Ephemeral` mode. Memory zeroization on drop reduces lifetime but cannot stop live memory scraping.
2. **Windows pagefile and hibernation:** the OS may page active process memory to `pagefile.sys` or `hiberfil.sys` unless system-level encryption (such as BitLocker) is enabled.
3. **Crash dumps:** unhandled crashes or Windows Error Reporting dumps may capture in-memory plaintext. GLYPH must disable raw clipboard logging and avoid shipping diagnostic dumps containing heap snapshots.
4. **Same-user malware:** DPAPI binds keys to the current Windows user account. Any malicious process running under the same user context can call DPAPI or read clipboard events directly.
5. **SSD deletion and wear leveling:** overwriting or deleting files on an SSD does not guarantee immediate physical erasure of flash cells due to wear leveling, TRIM timing, and snapshots/backups.
6. **Standard SQLite metadata:** under Option A, SQLite tables are not full-database encrypted. Structural metadata (IDs, timestamps, byte lengths, retention class, keyed hashes) remains readable in `glyph.db`, while payload blobs, search projections (`search_proj_enc`), source app names, window titles, and MIME strings are encrypted.
7. **Windows Hello scope:** Windows Hello authentication for Vault is planned for P6/V1.1 only if it provides genuine cryptographic key binding (`KeyCredentialManager` or equivalent), not a cosmetic UI prompt.
8. **Windows Clipboard History boundary:** while Windows built-in `EnableClipboardHistory` remains enabled (before explicit P3 takeover), Windows records clipboard items independently outside GLYPH's privacy boundary.
9. **Current Vault key boundary:** in P1/P2, `VaultKey` is held in memory only when explicitly unlocked via passphrase and zeroized on lock/drop. It is not wrapped under the normal History DPAPI key. Independent Vault UI/unlock persistence is deferred to P6/V1.1.
