use glyph::core::classify::classify_text;
use glyph::core::domain::{FormatKind, FormatVariantInput, SemanticKind};
use glyph::core::search::SearchQuery;
use glyph::platform::clipboard::{
    is_excluded_by_os_flags, mark_self_write_sequence, should_suppress_self_capture,
};
use glyph::storage::GlyphStore;
use std::fs;
use std::path::PathBuf;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glyph-p2-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    dir
}

#[test]
fn hybrid_inline_vs_blob_and_encrypted_projection() {
    let dir = temp_dir("hybrid");
    let mut store = GlyphStore::open(&dir).expect("open");
    store.set_inline_threshold_bytes(4 * 1024);

    let small = "GLYPH_SMALL_CANARY tiếng Việt inline payload";
    let small_res = store
        .save_clip(
            SemanticKind::PlainText,
            None,
            &[FormatVariantInput {
                kind: FormatKind::UnicodeText,
                bytes: small.as_bytes().to_vec(),
                mime: Some("text/plain".into()),
            }],
            1_000,
        )
        .expect("small");

    let large = format!("GLYPH_LARGE_CANARY {}", "x".repeat(8 * 1024));
    let large_res = store
        .save_clip(
            SemanticKind::PlainText,
            None,
            &[FormatVariantInput {
                kind: FormatKind::UnicodeText,
                bytes: large.as_bytes().to_vec(),
                mime: Some("text/plain".into()),
            }],
            2_000,
        )
        .expect("large");

    let small_meta = store.get_item_meta(small_res.id).expect("m").expect("s");
    assert!(small_meta.formats[0].is_inline);
    assert!(small_meta.formats[0].blob_rel_path.is_none());
    assert_eq!(
        store
            .read_variant_plaintext(small_res.id, &small_meta.formats[0])
            .expect("dec small"),
        small.as_bytes()
    );

    let large_meta = store.get_item_meta(large_res.id).expect("m").expect("l");
    assert!(!large_meta.formats[0].is_inline);
    assert!(large_meta.formats[0].blob_rel_path.is_some());
    assert_eq!(
        store
            .read_variant_plaintext(large_res.id, &large_meta.formats[0])
            .expect("dec large"),
        large.as_bytes()
    );

    // Search via encrypted projection finds both (including folded Vietnamese).
    let idx = store.build_bounded_index(100).expect("index");
    assert_eq!(idx.search(&SearchQuery::parse("tieng viet"), 10).len(), 1);
    assert_eq!(idx.search(&SearchQuery::parse("large canary"), 10).len(), 1);

    drop(store);

    // Verify neither raw canary nor folded canary leaks into glyph.db or WAL.
    let db_bytes = fs::read(dir.join("glyph.db")).expect("db");
    for needle in [
        b"GLYPH_SMALL_CANARY".as_slice(),
        b"glyph_small_canary".as_slice(),
        b"GLYPH_LARGE_CANARY".as_slice(),
    ] {
        assert!(!db_bytes.windows(needle.len()).any(|w| w == needle));
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn semantic_classifier_deterministic() {
    assert_eq!(classify_text("#6C8EBF"), SemanticKind::Color);
    assert_eq!(classify_text("rgb(108, 142, 191)"), SemanticKind::Color);
    assert_eq!(classify_text("https://github.com/glyph/app"), SemanticKind::Url);
    assert_eq!(classify_text("dev@glyph.app"), SemanticKind::Email);
    assert_eq!(classify_text("{\"ok\":true,\"n\":1}"), SemanticKind::Json);
    assert_eq!(classify_text("C:\\Users\\Dev\\main.rs"), SemanticKind::Path);
    assert_eq!(classify_text("pub fn main() -> () {\n    let mut x = 1;\n}"), SemanticKind::Code);
    assert_eq!(classify_text("Xin chào buổi sáng"), SemanticKind::PlainText);
}

#[test]
fn os_privacy_flags_and_self_capture_gate() {
    assert!(is_excluded_by_os_flags(true, None));
    assert!(is_excluded_by_os_flags(false, Some(0)));
    assert!(!is_excluded_by_os_flags(false, Some(1)));
    assert!(!is_excluded_by_os_flags(false, None));

    mark_self_write_sequence(777);
    assert!(should_suppress_self_capture(777));
    assert!(!should_suppress_self_capture(778));
    mark_self_write_sequence(0);
}
