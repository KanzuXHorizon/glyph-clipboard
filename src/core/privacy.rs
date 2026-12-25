/// High-confidence secret detection gate run BEFORE persisting anything to disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretRule {
    PrivateKeyPem,
    AwsAccessKey,
    GitHubToken,
    OpenAiKey,
    SlackToken,
    BearerJwt,
    NumericOtp,
}

pub struct PrivacyDecision {
    pub allow_persist: bool,
    pub reason: Option<SecretRule>,
}

pub const DEFAULT_DENIED_APPS: &[&str] = &[
    "keepass.exe",
    "keepassxc.exe",
    "bitwarden.exe",
    "1password.exe",
    "lastpass.exe",
    "dashlane.exe",
];

pub fn is_app_denied(exe_name: &str, custom_deny_list: &[String]) -> bool {
    let lower = exe_name.to_ascii_lowercase();
    DEFAULT_DENIED_APPS.iter().any(|d| *d == lower)
        || custom_deny_list
            .iter()
            .any(|d| d.to_ascii_lowercase() == lower)
}

pub fn evaluate_text_sensitivity(text: &str, os_excluded: bool) -> PrivacyDecision {
    if os_excluded {
        return PrivacyDecision {
            allow_persist: false,
            reason: None,
        };
    }

    if let Some(rule) = detect_high_confidence_secret(text) {
        return PrivacyDecision {
            allow_persist: false,
            reason: Some(rule),
        };
    }

    PrivacyDecision {
        allow_persist: true,
        reason: None,
    }
}

pub fn detect_high_confidence_secret(text: &str) -> Option<SecretRule> {
    let trimmed = text.trim();

    if trimmed.contains("-----BEGIN") && trimmed.contains("PRIVATE KEY-----") {
        return Some(SecretRule::PrivateKeyPem);
    }
    if trimmed.contains("AKIA") && has_prefix_token(trimmed, "AKIA", 20) {
        return Some(SecretRule::AwsAccessKey);
    }
    if has_prefix_token(trimmed, "ghp_", 36)
        || has_prefix_token(trimmed, "github_pat_", 30)
    {
        return Some(SecretRule::GitHubToken);
    }
    if has_prefix_token(trimmed, "sk-", 32) {
        return Some(SecretRule::OpenAiKey);
    }
    if has_prefix_token(trimmed, "xoxb-", 24) || has_prefix_token(trimmed, "xoxp-", 24) {
        return Some(SecretRule::SlackToken);
    }
    if trimmed.starts_with("eyJ")
        && trimmed.split('.').count() == 3
        && trimmed.len() > 80
        && !trimmed.contains(char::is_whitespace)
    {
        return Some(SecretRule::BearerJwt);
    }
    // Standalone 6-digit OTP code (common clipboard leak)
    if trimmed.len() == 6 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Some(SecretRule::NumericOtp);
    }

    None
}

fn has_prefix_token(text: &str, prefix: &str, min_len: usize) -> bool {
    text.split_whitespace().any(|tok| {
        let clean = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-');
        clean.starts_with(prefix) && clean.len() >= min_len
    })
}

/// Optional clipboard auto-clear decision validated by OS clipboard sequence number.
/// P2 calls Windows `EmptyClipboard()` only when this returns `true`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipboardAutoClearPlan {
    pub recorded_sequence: u32,
    pub armed_at_ms: i64,
    pub ttl_ms: i64,
}

impl ClipboardAutoClearPlan {
    pub fn should_clear(&self, current_sequence: u32, now_ms: i64) -> bool {
        if current_sequence != self.recorded_sequence {
            // User copied something else; never clear the newer clipboard entry.
            return false;
        }
        now_ms.saturating_sub(self.armed_at_ms) >= self.ttl_ms
    }
}
