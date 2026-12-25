use crate::core::domain::SemanticKind;

/// Deterministic semantic classifier for text clipboard entries.
/// Zero LLM, zero network calls.
pub fn classify_text(raw: &str) -> SemanticKind {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticKind::Unknown;
    }

    if is_hex_color(s) || is_rgb_color(s) {
        return SemanticKind::Color;
    }

    if looks_like_url(s) {
        return SemanticKind::Url;
    }

    if looks_like_email(s) {
        return SemanticKind::Email;
    }

    if looks_like_json(s) {
        return SemanticKind::Json;
    }

    if looks_like_windows_path(s) {
        return SemanticKind::Path;
    }

    if looks_like_code(s) {
        return SemanticKind::Code;
    }

    SemanticKind::PlainText
}

fn is_hex_color(s: &str) -> bool {
    let Some(hex) = s.strip_prefix('#') else {
        return false;
    };
    matches!(hex.len(), 3 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_rgb_color(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    (lower.starts_with("rgb(") || lower.starts_with("rgba(")) && lower.ends_with(')')
}

fn looks_like_url(s: &str) -> bool {
    !s.contains(char::is_whitespace)
        && (s.starts_with("https://") || s.starts_with("http://") || s.starts_with("ftp://"))
        && s.len() > 10
}

fn looks_like_email(s: &str) -> bool {
    if s.contains(char::is_whitespace) || s.len() > 254 {
        return false;
    }
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    !local.is_empty() && !domain.contains('@') && domain.contains('.') && !domain.ends_with('.')
}

fn looks_like_json(s: &str) -> bool {
    ((s.starts_with('{') && s.ends_with('}')) || (s.starts_with('[') && s.ends_with(']')))
        && (s.contains(':') || s.contains(','))
}

fn looks_like_windows_path(s: &str) -> bool {
    if s.contains('\n') || s.len() < 3 {
        return false;
    }
    let bytes = s.as_bytes();
    (bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/'))
        || s.starts_with("\\\\")
}

fn looks_like_code(s: &str) -> bool {
    const INDICATORS: &[&str] = &[
        "fn ", "pub fn ", "impl ", "struct ", "let mut ", "const ", "function ", "import ",
        "export ", "def ", "class ", "SELECT ", "cargo ", "npm ", "git ", "=>", "->",
    ];
    let hits = INDICATORS.iter().filter(|k| s.contains(**k)).count();
    hits >= 2 || (s.contains('\n') && hits >= 1)
}
