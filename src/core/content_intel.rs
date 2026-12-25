use crate::core::domain::SemanticKind;

/// Conservative code language detection (zero external crates).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeLanguage {
    Rust,
    Python,
    TypeScript,
    JavaScript,
    Json,
    Sql,
    Html,
    Css,
    PowerShell,
    Bash,
    PlainText,
}

impl CodeLanguage {
    pub fn label(self) -> &'static str {
        match self {
            CodeLanguage::Rust => "Rust",
            CodeLanguage::Python => "Python",
            CodeLanguage::TypeScript => "TypeScript",
            CodeLanguage::JavaScript => "JavaScript",
            CodeLanguage::Json => "JSON",
            CodeLanguage::Sql => "SQL",
            CodeLanguage::Html => "HTML",
            CodeLanguage::Css => "CSS",
            CodeLanguage::PowerShell => "PowerShell",
            CodeLanguage::Bash => "Bash",
            CodeLanguage::PlainText => "Text",
        }
    }
}

pub fn detect_language(text: &str) -> CodeLanguage {
    let s = text.trim();
    if (s.starts_with('{') && s.ends_with('}')) || (s.starts_with('[') && s.ends_with(']')) {
        if validate_and_analyze_json(s).is_ok() {
            return CodeLanguage::Json;
        }
    }
    if s.contains("pub fn ") || s.contains("fn ") && s.contains("->") || s.contains("let mut ") || s.contains("impl ") {
        return CodeLanguage::Rust;
    }
    if s.contains("def ") && s.contains(':') || (s.contains("import ") && s.contains("elif ")) {
        return CodeLanguage::Python;
    }
    if s.contains(": string") || s.contains(": number") || s.contains("interface ") {
        return CodeLanguage::TypeScript;
    }
    if s.contains("function ") || s.contains("const ") && s.contains("=>") {
        return CodeLanguage::JavaScript;
    }
    let upper = s.to_ascii_uppercase();
    if upper.contains("SELECT ") && upper.contains(" FROM ") {
        return CodeLanguage::Sql;
    }
    if s.contains("<!DOCTYPE") || (s.contains("<div") && s.contains("</div>")) {
        return CodeLanguage::Html;
    }
    if s.contains("Get-") || s.contains("Set-") || s.contains("$env:") {
        return CodeLanguage::PowerShell;
    }
    if s.starts_with("#!/bin/") {
        return CodeLanguage::Bash;
    }
    if s.contains('{') && s.contains(':') && (s.contains("color:") || s.contains("display:")) {
        return CodeLanguage::Css;
    }
    CodeLanguage::PlainText
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonSummary {
    pub pretty: String,
    pub compact: String,
    pub top_level_keys: Option<usize>,
    pub array_len: Option<usize>,
    pub max_depth: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonError {
    pub message: String,
    pub line: usize,
    pub col: usize,
}

/// Pure, zero-dependency JSON validator, analyzer, pretty-printer, and minifier.
pub fn validate_and_analyze_json(input: &str) -> Result<JsonSummary, JsonError> {
    let mut p = JsonParser {
        bytes: input.as_bytes(),
        pos: 0,
        line: 1,
        col: 1,
        max_depth: 0,
    };
    p.skip_ws();
    let val = p.parse_value(1)?;
    p.skip_ws();
    if p.pos < p.bytes.len() {
        return Err(p.err("unexpected trailing character"));
    }
    let (top_level_keys, array_len) = match &val {
        JVal::Obj(entries) => (Some(entries.len()), None),
        JVal::Arr(items) => (None, Some(items.len())),
        _ => (None, None),
    };
    let mut pretty = String::new();
    fmt_pretty(&val, 0, &mut pretty);
    let mut compact = String::new();
    fmt_compact(&val, &mut compact);
    Ok(JsonSummary {
        pretty,
        compact,
        top_level_keys,
        array_len,
        max_depth: p.max_depth,
    })
}

enum JVal {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<JVal>),
    Obj(Vec<(String, JVal)>),
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    line: usize,
    col: usize,
    max_depth: usize,
}

impl<'a> JsonParser<'a> {
    fn err(&self, msg: &str) -> JsonError {
        JsonError {
            message: msg.to_string(),
            line: self.line,
            col: self.col,
        }
    }
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }
    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        if b == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(b)
    }
    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.bump();
        }
    }
    fn parse_value(&mut self, depth: usize) -> Result<JVal, JsonError> {
        if depth > 64 {
            return Err(self.err("max nesting depth (64) exceeded"));
        }
        self.max_depth = self.max_depth.max(depth);
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_obj(depth),
            Some(b'[') => self.parse_arr(depth),
            Some(b'"') => self.parse_str_raw().map(JVal::Str),
            Some(b't') => self.expect_lit(b"true", JVal::Bool(true)),
            Some(b'f') => self.expect_lit(b"false", JVal::Bool(false)),
            Some(b'n') => self.expect_lit(b"null", JVal::Null),
            Some(b'-' | b'0'..=b'9') => self.parse_num().map(JVal::Num),
            Some(_) => Err(self.err("unexpected token")),
            None => Err(self.err("unexpected end of input")),
        }
    }
    fn expect_lit(&mut self, lit: &[u8], val: JVal) -> Result<JVal, JsonError> {
        for &b in lit {
            if self.bump() != Some(b) {
                return Err(self.err("invalid literal"));
            }
        }
        Ok(val)
    }
    fn parse_str_raw(&mut self) -> Result<String, JsonError> {
        let start = self.pos;
        if self.bump() != Some(b'"') {
            return Err(self.err("expected '\"'"));
        }
        while let Some(b) = self.bump() {
            if b == b'\\' {
                if self.bump().is_none() {
                    return Err(self.err("unterminated escape"));
                }
            } else if b == b'"' {
                let slice = &self.bytes[start..self.pos];
                return std::str::from_utf8(slice)
                    .map(|s| s.to_string())
                    .map_err(|_| self.err("invalid utf-8"));
            }
        }
        Err(self.err("unterminated string"))
    }
    fn parse_num(&mut self) -> Result<String, JsonError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.bump();
        }
        while matches!(self.peek(), Some(b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')) {
            self.bump();
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| self.err("bad number"))?;
        if s.is_empty() || s == "-" {
            return Err(self.err("invalid number"));
        }
        Ok(s.to_string())
    }
    fn parse_arr(&mut self, depth: usize) -> Result<JVal, JsonError> {
        self.bump();
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.bump();
            return Ok(JVal::Arr(items));
        }
        loop {
            items.push(self.parse_value(depth + 1)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.bump();
                }
                Some(b']') => {
                    self.bump();
                    return Ok(JVal::Arr(items));
                }
                _ => return Err(self.err("expected ',' or ']'")),
            }
        }
    }
    fn parse_obj(&mut self, depth: usize) -> Result<JVal, JsonError> {
        self.bump();
        self.skip_ws();
        let mut entries = Vec::new();
        if self.peek() == Some(b'}') {
            self.bump();
            return Ok(JVal::Obj(entries));
        }
        loop {
            self.skip_ws();
            let key = self.parse_str_raw()?;
            self.skip_ws();
            if self.bump() != Some(b':') {
                return Err(self.err("expected ':'"));
            }
            let val = self.parse_value(depth + 1)?;
            entries.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.bump();
                }
                Some(b'}') => {
                    self.bump();
                    return Ok(JVal::Obj(entries));
                }
                _ => return Err(self.err("expected ',' or '}'")),
            }
        }
    }
}

fn fmt_pretty(v: &JVal, indent: usize, out: &mut String) {
    match v {
        JVal::Null => out.push_str("null"),
        JVal::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JVal::Num(n) | JVal::Str(n) => out.push_str(n),
        JVal::Arr(items) if items.is_empty() => out.push_str("[]"),
        JVal::Arr(items) => {
            out.push_str("[\n");
            for (i, it) in items.iter().enumerate() {
                for _ in 0..(indent + 2) {
                    out.push(' ');
                }
                fmt_pretty(it, indent + 2, out);
                if i + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            for _ in 0..indent {
                out.push(' ');
            }
            out.push(']');
        }
        JVal::Obj(entries) if entries.is_empty() => out.push_str("{}"),
        JVal::Obj(entries) => {
            out.push_str("{\n");
            for (i, (k, val)) in entries.iter().enumerate() {
                for _ in 0..(indent + 2) {
                    out.push(' ');
                }
                out.push_str(k);
                out.push_str(": ");
                fmt_pretty(val, indent + 2, out);
                if i + 1 < entries.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            for _ in 0..indent {
                out.push(' ');
            }
            out.push('}');
        }
    }
}

fn fmt_compact(v: &JVal, out: &mut String) {
    match v {
        JVal::Null => out.push_str("null"),
        JVal::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JVal::Num(n) | JVal::Str(n) => out.push_str(n),
        JVal::Arr(items) => {
            out.push('[');
            for (i, it) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                fmt_compact(it, out);
            }
            out.push(']');
        }
        JVal::Obj(entries) => {
            out.push('{');
            for (i, (k, val)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(k);
                out.push(':');
                fmt_compact(val, out);
            }
            out.push('}');
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlInfo {
    pub scheme: String,
    pub host: String,
    pub path: String,
    pub query_param_count: usize,
    pub is_safe_open_scheme: bool,
}

pub fn parse_url_info(raw: &str) -> Option<UrlInfo> {
    let s = raw.trim();
    let (scheme, rest) = s.split_once("://")?;
    let scheme_lower = scheme.to_ascii_lowercase();
    let is_safe_open_scheme = matches!(scheme_lower.as_str(), "https" | "http");
    let (before_frag, _) = rest.split_once('#').unwrap_or((rest, ""));
    let (before_query, query) = before_frag.split_once('?').unwrap_or((before_frag, ""));
    let (host, path) = match before_query.find('/') {
        Some(idx) => (&before_query[..idx], &before_query[idx..]),
        None => (before_query, "/"),
    };
    let query_param_count = if query.is_empty() {
        0
    } else {
        query.split('&').filter(|p| !p.is_empty()).count()
    };
    Some(UrlInfo {
        scheme: scheme_lower,
        host: host.to_string(),
        path: path.to_string(),
        query_param_count,
        is_safe_open_scheme,
    })
}

/// Converts `#RGB` or `#RRGGBB` to `(hsl_string, rgb_string)`.
pub fn color_formats(raw: &str) -> Option<(String, String)> {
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
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) / 2.0;
    let (h, s) = if (max - min).abs() < f32::EPSILON {
        (0.0, 0.0)
    } else {
        let d = max - min;
        let sat = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
        let hue = if (max - rf).abs() < f32::EPSILON {
            ((gf - bf) / d + if gf < bf { 6.0 } else { 0.0 }) * 60.0
        } else if (max - gf).abs() < f32::EPSILON {
            ((bf - rf) / d + 2.0) * 60.0
        } else {
            ((rf - gf) / d + 4.0) * 60.0
        };
        (hue, sat)
    };
    Some((
        format!("rgb({r}, {g}, {b})"),
        format!("hsl({:.0}, {:.0}%, {:.0}%)", h, s * 100.0, l * 100.0),
    ))
}

/// Safe, human-readable notification label for a copied item (never exposes secrets).
pub fn safe_copy_notification_label(kind: SemanticKind, preview: &str) -> String {
    match kind {
        SemanticKind::Color => format!("Color copied: {}", preview.trim()),
        SemanticKind::Url => "Link copied".into(),
        SemanticKind::Image => "Image copied".into(),
        SemanticKind::Json => "JSON copied".into(),
        SemanticKind::Code => {
            let lang = detect_language(preview);
            if lang != CodeLanguage::PlainText {
                format!("Copied: {} code", lang.label())
            } else {
                "Code copied".into()
            }
        }
        SemanticKind::Path => "Path copied".into(),
        SemanticKind::Files => "File list copied".into(),
        SemanticKind::Email => "Email copied".into(),
        SemanticKind::PlainText | SemanticKind::Unknown => {
            let mut chars = preview.trim().chars();
            let head: String = chars.by_ref().take(28).collect();
            if head.is_empty() {
                "Item copied".into()
            } else if chars.next().is_some() {
                format!("Copied: {head}…")
            } else {
                format!("Copied: {head}")
            }
        }
    }
}
