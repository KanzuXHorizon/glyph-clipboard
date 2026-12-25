/// Cryptographic capability boundary for Windows Hello Vault unlocking.
/// Scheduled for P6 / V1.1 after live Windows Hello verification.
/// Do NOT ship a cosmetic prompt that ignores cryptographic key binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultAuthBackend {
    /// Passphrase-derived key (Argon2id) independent of Windows installation.
    Passphrase,
    /// Windows Hello key-bound credential (requires KeyCredentialManager check in P6).
    WindowsHelloKeyBound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelloCapability {
    pub supported: bool,
    pub hardware_backed: bool,
    pub can_bind_key: bool,
}

/// Auto-lock trigger sources for Vault key zeroization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultLockReason {
    Manual,
    InactivityTimeout,
    WindowsSessionLock,
    AppExit,
}

pub trait VaultAuthProvider {
    fn hello_capability(&self) -> HelloCapability;
}
