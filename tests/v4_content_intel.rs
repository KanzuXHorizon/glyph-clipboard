use glyph::core::content_intel::{
    color_formats, detect_language, parse_url_info, safe_copy_notification_label,
    validate_and_analyze_json, CodeLanguage,
};
use glyph::core::domain::SemanticKind;

#[test]
fn language_detection_covers_core_languages() {
    assert_eq!(detect_language("pub fn search(q: &str) -> bool { true }"), CodeLanguage::Rust);
    assert_eq!(detect_language("def foo(x):\n    return x"), CodeLanguage::Python);
    assert_eq!(detect_language("interface User { id: string }"), CodeLanguage::TypeScript);
    assert_eq!(detect_language("SELECT id FROM clips"), CodeLanguage::Sql);
    assert_eq!(detect_language("{\"a\":1,\"b\":2}"), CodeLanguage::Json);
    assert_eq!(detect_language("Get-ItemProperty HKCU:\\Test"), CodeLanguage::PowerShell);
    assert_eq!(detect_language("#!/bin/bash\necho hi"), CodeLanguage::Bash);
}

#[test]
fn json_validator_analyzer_and_formatter() {
    let ok = validate_and_analyze_json("{\"a\":1,\"nested\":{\"arr\":[true,null,\"x\"]}}").expect("valid");
    assert_eq!(ok.top_level_keys, Some(2));
    assert_eq!(ok.max_depth, 4);
    assert!(ok.pretty.contains('\n'));
    assert_eq!(ok.compact, "{\"a\":1,\"nested\":{\"arr\":[true,null,\"x\"]}}");

    let err = validate_and_analyze_json("{\"a\": }").expect_err("invalid");
    assert_eq!(err.line, 1);
}

#[test]
fn url_parser_flags_unsafe_schemes() {
    let https = parse_url_info("https://example.com/a/b?x=1&y=2#h").expect("url");
    assert!(https.is_safe_open_scheme);
    assert_eq!(https.host, "example.com");
    assert_eq!(https.path, "/a/b");
    assert_eq!(https.query_param_count, 2);

    let bad = parse_url_info("javascript://alert(1)").expect("js");
    assert!(!bad.is_safe_open_scheme);
}

#[test]
fn color_formats_and_safe_copy_labels() {
    let (rgb, hsl) = color_formats("#91AFFF").expect("color");
    assert_eq!(rgb, "rgb(145, 175, 255)");
    assert!(hsl.starts_with("hsl("));

    assert_eq!(
        safe_copy_notification_label(SemanticKind::Color, "#91AFFF"),
        "Color copied: #91AFFF"
    );
    assert_eq!(
        safe_copy_notification_label(SemanticKind::Url, "https://secret.example/?token=abc"),
        "Link copied"
    );
    assert_eq!(
        safe_copy_notification_label(SemanticKind::Code, "pub fn x() -> i32 { 1 }"),
        "Copied: Rust code"
    );
}
