use crate::core::domain::SemanticKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransformKind {
    TrimWhitespace,
    Uppercase,
    Lowercase,
    PathToPosix,
    PathToWindows,
    StripUrlTracking,
    HexToRgb,
}

impl TransformKind {
    pub fn label(self) -> &'static str {
        match self {
            TransformKind::TrimWhitespace => "Remove surrounding whitespace",
            TransformKind::Uppercase => "Uppercase",
            TransformKind::Lowercase => "Lowercase",
            TransformKind::PathToPosix => "Convert to forward slashes",
            TransformKind::PathToWindows => "Convert to Windows path",
            TransformKind::StripUrlTracking => "Remove tracking parameters",
            TransformKind::HexToRgb => "Copy as RGB",
        }
    }
}

/// Returns contextually relevant transforms for the selected item's semantic kind.
pub fn actions_for_kind(kind: SemanticKind) -> Vec<TransformKind> {
    match kind {
        SemanticKind::Url => vec![TransformKind::StripUrlTracking, TransformKind::TrimWhitespace],
        SemanticKind::Path => vec![TransformKind::PathToPosix, TransformKind::PathToWindows],
        SemanticKind::Color => vec![TransformKind::HexToRgb, TransformKind::Uppercase],
        _ => vec![
            TransformKind::TrimWhitespace,
            TransformKind::Uppercase,
            TransformKind::Lowercase,
        ],
    }
}

/// Deterministic, offline text transforms (zero external crates).
pub fn apply_transform(kind: TransformKind, input: &str) -> String {
    match kind {
        TransformKind::TrimWhitespace => input.trim().to_string(),
        TransformKind::Uppercase => input.to_uppercase(),
        TransformKind::Lowercase => input.to_lowercase(),
        TransformKind::PathToPosix => input.replace('\\', "/"),
        TransformKind::PathToWindows => input.replace('/', "\\"),
        TransformKind::StripUrlTracking => strip_url_tracking_params(input),
        TransformKind::HexToRgb => hex_to_rgb_string(input).unwrap_or_else(|| input.to_string()),
    }
}

fn strip_url_tracking_params(raw: &str) -> String {
    const TRACKING_PREFIXES: &[&str] = &[
        "utm_", "fbclid", "gclid", "mc_cid", "mc_eid", "ref_src", "igshid",
    ];
    const SIGNED_KEYS: &[&str] = &[
        "x-amz-signature",
        "x-amz-credential",
        "signature",
        "sig",
        "token",
        "sv",
        "sas",
        "auth",
    ];
    let trimmed = raw.trim();
    let (base_and_query, frag) = match trimmed.split_once('#') {
        Some((l, r)) => (l, Some(r)),
        None => (trimmed, None),
    };
    let Some((base, query)) = base_and_query.split_once('?') else {
        return trimmed.to_string();
    };
    // Refuse to mutate signed or auth-bearing URLs to prevent breaking signatures.
    let is_signed = query.split('&').any(|pair| {
        let key = pair.split('=').next().unwrap_or("").to_ascii_lowercase();
        SIGNED_KEYS.iter().any(|s| *s == key)
    });
    if is_signed {
        return trimmed.to_string();
    }
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or("").to_ascii_lowercase();
            !key.is_empty() && !TRACKING_PREFIXES.iter().any(|p| key.starts_with(p))
        })
        .collect();
    let mut out = if kept.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{}", kept.join("&"))
    };
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    out
}

fn hex_to_rgb_string(raw: &str) -> Option<String> {
    let hex = raw.trim().strip_prefix('#')?;
    let (r, g, b) = match hex.len() {
        3 => (
            u8::from_str_radix(&hex[0..1], 16).ok()? * 17,
            u8::from_str_radix(&hex[1..2], 16).ok()? * 17,
            u8::from_str_radix(&hex[2..3], 16).ok()? * 17,
        ),
        6 => (
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
        ),
        _ => return None,
    };
    Some(format!("rgb({r}, {g}, {b})"))
}
